//! 程序清单：名字、阶段、回退链。
//! 照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/{loading/ProgramId,loading/ProgramArrayId,programs/ProgramSet}.java。

use crate::directives::{Directives, PackDirectives};
use crate::include::Text;
use crate::Error;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum Stage {
    Vertex,
    TessControl,
    TessEval,
    Geometry,
    Fragment,
    Compute,
}

/// 一个程序。`stages` 里的源码展开过 include、改过选项，还没预处理。
#[derive(Clone, Debug)]
pub struct Program {
    /// 例如 `gbuffers_terrain`、`composite7`
    pub name: String,
    /// 所在目录，根目录是空串；例如 `world-1`
    pub dir: String,
    /// `program.<名字>.enabled` 和当前预设都没有关掉它
    pub enabled: bool,
    /// include 出错的阶段是 `Err`
    pub stages: BTreeMap<Stage, Result<Text, Error>>,
    /// 计算着色器：后缀（空串、`_a`～`_z`）→ 源码，不在 `stages` 里。跑的先后就是这个次序
    pub compute: BTreeMap<String, Result<Text, Error>>,
    pub directives: Directives,
}

impl Program {
    /// `world-1/composite7`；根目录的没有前缀。
    pub fn path(&self) -> String {
        if self.dir.is_empty() { self.name.clone() } else { format!("{}/{}", self.dir, self.name) }
    }
}

/// 一个目录（根目录或维度目录）里的全部程序。
#[derive(Clone, Debug)]
pub struct ProgramSet {
    pub dir: String,
    /// 包括关掉的
    pub programs: BTreeMap<String, Program>,
    pub directives: PackDirectives,
}

/// 单独的程序：名字、回退到谁（ProgramId.java）。
const SINGLE: &[(&str, &str)] = &[
    ("shadow", ""),
    ("shadow_solid", "shadow"),
    ("shadow_cutout", "shadow"),
    ("shadow_water", "shadow"),
    ("shadow_entities", "shadow"),
    ("shadow_lightning", "shadow_entities"),
    ("shadow_block", "shadow"),
    ("gbuffers_basic", ""),
    ("gbuffers_line", "gbuffers_basic"),
    ("gbuffers_textured", "gbuffers_basic"),
    ("gbuffers_textured_lit", "gbuffers_textured"),
    ("gbuffers_skybasic", "gbuffers_basic"),
    ("gbuffers_skytextured", "gbuffers_textured"),
    ("gbuffers_clouds", "gbuffers_textured"),
    ("gbuffers_terrain", "gbuffers_textured_lit"),
    ("gbuffers_terrain_solid", "gbuffers_terrain"),
    ("gbuffers_terrain_cutout", "gbuffers_terrain"),
    ("gbuffers_damagedblock", "gbuffers_terrain"),
    ("gbuffers_block", "gbuffers_terrain"),
    ("gbuffers_block_translucent", "gbuffers_block"),
    ("gbuffers_beaconbeam", "gbuffers_textured"),
    ("gbuffers_item", "gbuffers_textured_lit"),
    ("gbuffers_entities", "gbuffers_textured_lit"),
    ("gbuffers_entities_translucent", "gbuffers_entities"),
    ("gbuffers_lightning", "gbuffers_entities"),
    ("gbuffers_particles", "gbuffers_textured_lit"),
    ("gbuffers_particles_translucent", "gbuffers_particles"),
    ("gbuffers_entities_glowing", "gbuffers_entities"),
    ("gbuffers_armor_glint", "gbuffers_textured"),
    ("gbuffers_spidereyes", "gbuffers_textured"),
    ("gbuffers_hand", "gbuffers_textured_lit"),
    ("gbuffers_weather", "gbuffers_textured_lit"),
    ("gbuffers_water", "gbuffers_terrain"),
    ("gbuffers_hand_water", "gbuffers_hand"),
    ("dh_terrain", ""),
    ("dh_water", "dh_terrain"),
    ("dh_generic", "dh_terrain"),
    ("dh_shadow", ""),
    ("final", ""),
];

/// 可以带编号 0～99 的，按运行的先后（ProgramArrayId.java）。
pub const ARRAYS: &[&str] = &["setup", "begin", "shadowcomp", "prepare", "deferred", "composite"];

/// `composite7` → (`composite`, 7)。
pub fn numbered(name: &str) -> Option<(&'static str, u32)> {
    ARRAYS.iter().find_map(|a| {
        let n = name.strip_prefix(a)?;
        let i = if n.is_empty() { 0 } else { n.parse().ok().filter(|i: &u32| (1..100).contains(i) && i.to_string() == n)? };
        Some((*a, i))
    })
}

/// 回退链上的下一个。
pub fn fallback(name: &str) -> Option<&'static str> {
    SINGLE.iter().find(|s| s.0 == name).map(|s| s.1).filter(|n| !n.is_empty())
}

/// 是不是程序的名字。
pub fn known(name: &str) -> bool {
    SINGLE.iter().any(|s| s.0 == name) || numbered(name).is_some()
}

/// 源码里约定常量的收集次序，后面的盖掉前面的（ProgramSet.locateDirectives）。`setup` 只有计算着色器，不收。
fn directive_order(name: &str) -> Option<(usize, u32)> {
    if let Some(i) = SINGLE.iter().position(|s| s.0 == name) {
        return Some((3, i as u32));
    }
    let (a, i) = numbered(name)?;
    let group = match a {
        "shadowcomp" => 0,
        "begin" => 1,
        "prepare" => 2,
        "deferred" => 4,
        "composite" => 5,
        _ => return None,
    };
    Some((group, i))
}

const EXTENSIONS: &[(&str, Stage)] = &[
    (".vsh", Stage::Vertex),
    (".fsh", Stage::Fragment),
    (".gsh", Stage::Geometry),
    (".tcs", Stage::TessControl),
    (".tes", Stage::TessEval),
    (".csh", Stage::Compute),
];

/// 只有片元着色器的程序用的顶点着色器（ProgramSet.readProgramSource）。
const DEFAULT_VERTEX: &str = "#version 120
varying vec4 irs_texCoords[3];
varying vec4 irs_Color;
void main() {
	gl_Position = ftransform();
	irs_texCoords[0] = gl_TextureMatrix[0] * gl_MultiTexCoord0;
	irs_texCoords[1] = gl_TextureMatrix[1] * gl_MultiTexCoord1;
	irs_texCoords[2] = gl_TextureMatrix[1] * gl_MultiTexCoord2;
	irs_Color = gl_Color;
}
";

/// 文件是哪个程序的哪个阶段：目录、程序名、阶段、计算着色器的后缀。
pub(crate) fn split(path: &str) -> Option<(&str, &str, Stage, &str)> {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, stage) = EXTENSIONS.iter().find_map(|(e, s)| Some((file.strip_suffix(e)?, *s)))?;
    if known(stem) {
        return Some((dir, stem, stage, ""));
    }
    let (name, letter) = stem.split_at_checked(stem.len().checked_sub(2)?)?;
    let b = letter.as_bytes();
    (stage == Stage::Compute && known(name) && b[0] == b'_' && b[1].is_ascii_lowercase()).then_some((dir, name, stage, letter))
}

impl ProgramSet {
    /// 一个目录的程序。`files` 是展开 include 用的源码（已改过选项），`disabled` 是关掉的程序的路径。
    pub(crate) fn build(
        dir: &str,
        files: &std::collections::HashMap<String, Vec<String>>,
        disabled: &std::collections::BTreeSet<String>,
        defines: &[(String, String)],
        warnings: &mut Vec<String>,
    ) -> ProgramSet {
        use rayon::prelude::*;
        let mut names: BTreeMap<&str, Vec<(Stage, &str, &String)>> = BTreeMap::new();
        for path in files.keys() {
            if let Some((d, name, stage, suffix)) = split(path)
                && d == dir
            {
                names.entry(name).or_default().push((stage, suffix, path));
            }
        }
        // 每个程序：它自己，和片元着色器留着注释的预处理结果
        let mut built: Vec<(Program, String, Vec<String>)> = names
            .into_par_iter()
            .map(|(name, mut list)| {
                list.sort();
                let mut p = Program {
                    name: name.into(),
                    dir: dir.into(),
                    enabled: true,
                    stages: BTreeMap::new(),
                    compute: BTreeMap::new(),
                    directives: Directives::default(),
                };
                p.enabled = !disabled.contains(&p.path());
                for (stage, suffix, path) in list {
                    if stage == Stage::Compute {
                        if disabled.contains(&format!("{}{suffix}", p.path())) && !suffix.is_empty() {
                            continue;
                        }
                        p.compute.insert(suffix.into(), crate::include::expand(path, files));
                        continue;
                    }
                    p.stages.entry(stage).or_insert_with(|| crate::include::expand(path, files));
                }
                if p.stages.contains_key(&Stage::Fragment) {
                    let builtin = || Ok(Text::new("内置的顶点着色器", DEFAULT_VERTEX));
                    p.stages.entry(Stage::Vertex).or_insert_with(builtin);
                }
                // 预处理出错的在翻译时报，这里按没有约定算
                let text = match p.stages.get(&Stage::Fragment) {
                    Some(Ok(t)) => crate::pp::with_comments(t, defines).unwrap_or_default(),
                    _ => String::new(),
                };
                let mut w = Vec::new();
                p.directives = Directives::parse(&text, &mut |m| w.push(m));
                (p, text, w)
            })
            .collect();
        built.sort_by_key(|b| directive_order(&b.0.name));
        let mut out = ProgramSet { dir: dir.into(), programs: BTreeMap::new(), directives: PackDirectives::new() };
        for (p, text, w) in built {
            let mut w = w;
            if p.enabled && directive_order(&p.name).is_some() {
                out.directives.accept(&text, &mut |m| w.push(m));
            }
            warnings.extend(w.into_iter().map(|m| format!("{}：{m}", p.path())));
            out.programs.insert(p.name.clone(), p);
        }
        out
    }

    /// 名字正好是它、没被关掉、顶点和片元都有（或有计算着色器）的程序。
    pub fn get(&self, name: &str) -> Option<&Program> {
        self.programs.get(name).filter(|p| {
            p.enabled && (!p.compute.is_empty() || [Stage::Vertex, Stage::Fragment].iter().all(|s| p.stages.contains_key(s)))
        })
    }

    /// 没有就照回退链往回找，例如 `gbuffers_water` → `gbuffers_terrain` → `gbuffers_textured_lit` → …
    pub fn resolve(&self, name: &str) -> Option<&Program> {
        let mut name = name;
        loop {
            if let Some(p) = self.get(name) {
                return Some(p);
            }
            name = SINGLE.iter().find(|s| s.0 == name)?.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(split("world-1/composite12.fsh"), Some(("world-1", "composite12", Stage::Fragment, "")));
        assert_eq!(split("shadow_c.csh"), Some(("", "shadow", Stage::Compute, "_c")));
        for no in ["composite01.fsh", "composite0.fsh", "composite_a.fsh", "composite_ab.csh", "final1.fsh", "x.txt", "é.csh", "composite.glsl"] {
            assert_eq!(split(no), None, "{no}");
        }
        // 回退链都指向存在的程序，不成环
        for (n, _) in SINGLE {
            let mut n = *n;
            let mut steps = 0;
            while !n.is_empty() {
                n = SINGLE.iter().find(|s| s.0 == n).unwrap().1;
                steps += 1;
                assert!(steps < 10);
            }
        }
    }
}
