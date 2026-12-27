//! 读包的总入口。照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/ShaderPack.java。

use crate::env::FEATURES;
use crate::expr::CustomUniforms;
use crate::options::{self, Profile, Screen};
use crate::{Env, IdMaps, Languages, OptionSet, ProgramSet, Result, ShaderProperties, Source};
use crate::{include, pp, programs};
use std::collections::{BTreeMap, BTreeSet};

pub struct Pack {
    pub name: String,
    pub env: Env,
    pub options: OptionSet,
    /// 按 `shaders.properties` 里的次序
    pub profiles: Vec<Profile>,
    /// 选项的值正好对上的预设
    pub current_profile: Option<String>,
    /// 主屏的键是空串
    pub screens: BTreeMap<String, Screen>,
    pub properties: ShaderProperties,
    pub ids: IdMaps,
    pub lang: Languages,
    /// 目录名 → 程序，根目录是空串
    pub sets: BTreeMap<String, ProgramSet>,
    /// 维度 id → 目录名；`*` 是其余的维度
    pub dimensions: BTreeMap<String, String>,
    /// 读得进但这个版本不支持的：自定义图像、SSBO、要求的特性等，每条一句话
    pub unsupported: Vec<String>,
    /// 不影响使用的问题，每条一句话
    pub warnings: Vec<String>,
    pub(crate) source_hash: [u8; 32],
    /// 翻译时用的全部环境宏
    pub(crate) defines: Vec<(String, String)>,
}

impl Pack {
    /// `changed` 是选项名 → 值（布尔写 `true`、`false`），一般来自 [`crate::options::read_config`]。
    /// 不认识的选项和不合法的布尔值忽略。
    pub fn load(source: &Source, changed: &BTreeMap<String, String>, env: &Env) -> Result<Pack> {
        let mut warnings = Vec::new();
        let mut defines = env.defines();
        let none = OptionSet::default();
        // 读一个 properties；预处理出错的当没有
        let read = |name: &str, defines: &[(String, String)], options: &OptionSet, warnings: &mut Vec<String>| -> Option<String> {
            pp::properties(name, &source.latin1(name)?, defines, options).map_err(|e| warnings.push(e.0)).ok()
        };

        let mut dimensions = BTreeMap::new();
        let full = |n: &str| if n.contains(':') || n == "*" { n.to_string() } else { format!("minecraft:{n}") };
        for (k, v) in crate::props::parse(&read("dimension.properties", &defines, &none, &mut warnings).unwrap_or_default()) {
            match k.strip_prefix("dimension.") {
                Some(dir) => dimensions.extend(v.split_whitespace().map(|id| (full(id), dir.to_string()))),
                None => warnings.push(format!("dimension.properties 的 {k}：不认识的键")),
            }
        }
        if dimensions.is_empty() {
            for (dir, ids) in [("world0", &["minecraft:overworld", "*"][..]), ("world-1", &["minecraft:the_nether"]), ("world1", &["minecraft:the_end"])] {
                if source.has_dir(dir) {
                    dimensions.extend(ids.iter().map(|id| (id.to_string(), dir.to_string())));
                }
            }
        }
        let mut dirs: BTreeSet<&str> = dimensions.values().map(|s| s.as_str()).filter(|d| source.has_dir(d)).collect();
        dirs.insert("");

        // 程序的文件和它们包含的文件，在这里面认选项、改选项
        let starts = source.paths().filter(|p| programs::split(p).is_some_and(|s| dirs.contains(s.0))).map(str::to_string);
        let mut files = include::reachable(starts, &|p| source.text(p));
        let sorted: BTreeMap<String, Vec<String>> = files.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let (mut options, w) = OptionSet::find(&sorted);
        warnings.extend(w);
        for (k, v) in changed {
            options.set(k, v);
        }
        options.apply(&mut files);

        let feature = |name: &str| FEATURES.iter().find(|f| f.0.eq_ignore_ascii_case(name)).map(|f| env.supports(f));
        let mut with_features = defines.clone();
        with_features.extend(FEATURES.iter().filter(|f| env.supports(f)).map(|f| (format!("IRIS_FEATURE_{}", f.0), String::new())));
        let original = source.latin1("shaders.properties").unwrap_or_default();
        let processed = read("shaders.properties", &with_features, &options, &mut warnings).unwrap_or_default();
        let mut properties = ShaderProperties::parse(&original, &processed, source, &mut warnings);

        let mut unsupported = Vec::new();
        for f in &properties.features_required {
            match feature(f) {
                Some(true) => {}
                Some(false) => unsupported.push(format!("包要求的特性 {f}")),
                None => unsupported.push(format!("包要求的特性 {f}（不认识）")),
            }
        }
        if !env.storage {
            unsupported.extend(properties.images.keys().map(|n| format!("自定义图像 image.{n}")));
            unsupported.extend(properties.buffer_objects.keys().map(|n| format!("SSBO bufferObject.{n}")));
            // 用到的程序翻译时报「没有声明」
            properties.images.clear();
            properties.buffer_objects.clear();
        }
        unsupported.extend(properties.filled_buffers.keys().map(|n| format!("从文件给初值的 SSBO bufferObject.{n}")));
        unsupported.extend(properties.indirect.keys().map(|n| format!("间接派发 indirect.{n}")));
        if properties.flag("supportsColorCorrection", false) {
            let spaces = ["SRGB", "DCI_P3", "DISPLAY_P3", "REC2020", "ADOBE_RGB"];
            defines.extend(spaces.iter().enumerate().map(|(i, s)| (format!("COLOR_SPACE_{s}"), i.to_string())));
        }
        defines.extend(properties.features_optional.iter().filter(|f| feature(f) == Some(true)).map(|f| (format!("IRIS_FEATURE_{f}"), String::new())));

        let profiles = options::profiles(&properties.profiles, &options, &mut warnings)?;
        let current_profile = options::current_profile(&profiles, &options);
        let screens = options::screens(&properties, &options, &mut warnings);
        let mut disabled: BTreeSet<String> = BTreeSet::new();
        disabled.extend(profiles.iter().filter(|p| Some(&p.name) == current_profile.as_ref()).flat_map(|p| p.disabled_programs.iter().cloned()));
        for (program, cond) in &properties.program_enabled {
            // 不是选项的名字当真（OptionValues.getBooleanValueOrDefault）
            let value = |n: &str| !options.defs.contains_key(n) || options.flag(n);
            if !crate::shader_props::condition(cond, &value) {
                disabled.insert(program.clone());
            }
        }

        let sets = dirs.iter().map(|d| (d.to_string(), ProgramSet::build(d, &files, &disabled, &defines, &mut warnings))).collect();

        let mut ids = IdMaps::default();
        if let Some(t) = read("block.properties", &defines, &options, &mut warnings) {
            ids.parse_blocks(&t, &mut warnings);
        }
        for (kind, to) in [("item", &mut ids.items), ("entity", &mut ids.entities), ("particle", &mut ids.particles)] {
            if let Some(t) = read(&format!("{kind}.properties"), &defines, &options, &mut warnings) {
                *to = IdMaps::parse_simple(kind, &t, &mut warnings);
            }
        }
        // 只为了警告；用的时候每次给新的
        CustomUniforms::compile(&properties.custom, &mut warnings);

        Ok(Pack {
            name: source.name.clone(),
            env: env.clone(),
            options,
            profiles,
            current_profile,
            screens,
            properties,
            ids,
            lang: Languages::load(source),
            sets,
            dimensions,
            unsupported,
            warnings,
            source_hash: source.hash(),
            defines,
        })
    }

    /// 维度用的程序。
    pub fn dimension(&self, id: &str) -> Option<&ProgramSet> {
        let dir = |id: &str| self.dimensions.get(id).and_then(|d| self.sets.get(d));
        dir(id).or_else(|| dir("*")).or_else(|| self.sets.get(""))
    }

    /// 新的求值器；自定义 uniform 有随时间变的状态，所以每次给新的。
    pub fn custom_uniforms(&self) -> CustomUniforms {
        CustomUniforms::compile(&self.properties.custom, &mut Vec::new())
    }
}
