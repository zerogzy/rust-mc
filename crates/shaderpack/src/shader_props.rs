//! `shaders.properties` 读成结构化的数据。
//! 照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/properties/ShaderProperties.java。
//! 改动：布尔开关收在一张表里；认不出的键记警告；写错的混合方式不让整个包读不进。

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudSetting {
    Off,
    Fast,
    Fancy,
}

/// `shadow.culling`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowCulling {
    /// `false`：只按距离剔除
    Distance,
    /// `true`
    Advanced,
    /// `reversed`、`safe_zone`
    SafeZone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleOrdering {
    Before,
    Mixed,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extent {
    /// 屏幕尺寸的几倍（写的数带小数点）
    Relative(f32),
    Pixels(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum CompareFunc {
    Never,
    Less,
    Equal,
    LEqual,
    Greater,
    NotEqual,
    GEqual,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlphaTest {
    pub func: CompareFunc,
    pub reference: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    OneMinusDstColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
    SrcAlphaSaturate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendMode {
    pub src: BlendFactor,
    pub dst: BlendFactor,
    pub src_alpha: BlendFactor,
    pub dst_alpha: BlendFactor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextureDim {
    D1,
    D2,
    D3,
    Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Texture {
    /// 包里的 PNG。`blur`、`clamp` 来自旁边的 `.mcmeta`
    Png { path: String, blur: bool, clamp: bool },
    /// 包里的原始数据。`format` 是内部格式，`pixel_format`、`pixel_type` 是文件里的排法，名字照 OpenGL 去掉 `GL_`
    Raw { path: String, dim: TextureDim, format: String, size: [u32; 3], pixel_format: String, pixel_type: String, blur: bool, clamp: bool },
    /// 游戏的资源，例如 `minecraft:textures/block/stone.png`
    Resource(String),
    /// `minecraft:dynamic/lightmap_1`、`minecraft:dynamic/light_map_1`：游戏的光照图
    LightMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextureStage {
    Setup,
    Begin,
    ShadowComp,
    Prepare,
    Gbuffers,
    Deferred,
    Composite,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageTexture {
    pub stage: TextureStage,
    pub sampler: String,
    pub texture: Texture,
}

/// `uniform.<类型>.<名字> = 表达式` 或 `variable.…`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomDef {
    pub ty: String,
    pub name: String,
    pub expr: String,
    /// `uniform.` 是真，`variable.`（只给别的表达式用）是假
    pub is_uniform: bool,
}

/// `image.<名字> = <采样器名> <格式> <内部格式> <类型> <清不清> <相对不相对> <尺寸…>`（ImageInformation.java）。
#[derive(Clone, Debug, PartialEq)]
pub struct CustomImage {
    /// 当贴图采样时的名字；写 `none` 的没有
    pub sampler: Option<String>,
    /// 1、2、3 维
    pub dim: u32,
    /// 内部格式，大写，例如 `R8UI`
    pub format: String,
    /// 每帧开头清成 0
    pub clear: bool,
    /// 宽、高、深；相对的是画面的几倍，只有二维的有
    pub size: ImageSize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageSize {
    Pixels([u32; 3]),
    Relative([f32; 2]),
}

impl ImageSize {
    /// 画面这么大时是多大（CustomImage.java）。
    pub fn pixels(self, screen: [u32; 2]) -> [u32; 3] {
        match self {
            ImageSize::Pixels(p) => p,
            ImageSize::Relative(k) => {
                let [w, h] = [0, 1].map(|i| ((screen[i] as f32 * k[i]) as u32).max(1));
                [w, h, 1]
            }
        }
    }
}

/// `bufferObject.<编号> = <字节数> [<相对不相对> <x> <y>]`（ShaderStorageInfo.java）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BufferObject {
    pub bytes: u64,
    /// 再乘画面的几倍宽、几倍高（按像素取整）
    pub relative: Option<[f32; 2]>,
}

impl BufferObject {
    pub fn size(&self, screen: [u32; 2]) -> u64 {
        let k = self.relative.map_or(1, |k| [0, 1].map(|i| ((screen[i] as f32 * k[i]) as u64).max(1)).iter().product());
        self.bytes.saturating_mul(k)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderProperties {
    /// 写了的布尔开关，键照原名，例如 `oldLighting`、`sun`、`shadowTranslucent`、`dhShadow.enabled`
    pub flags: BTreeMap<String, bool>,
    pub clouds: Option<CloudSetting>,
    pub dh_clouds: Option<CloudSetting>,
    pub shadow_culling: Option<ShadowCulling>,
    pub particles: Option<ParticleOrdering>,
    /// `weather = 画不画 [画不画粒子]`
    pub weather: Option<(bool, Option<bool>)>,
    pub fallback_tex: Option<i32>,
    /// 程序 → 缩放、x 偏移、y 偏移
    pub scale: BTreeMap<String, [f32; 3]>,
    /// 缓冲名（`colortex3` 一类，老名字已换成新的）→ 宽、高
    pub buffer_size: BTreeMap<String, [Extent; 2]>,
    /// `off` 是 `Always`
    pub alpha_test: BTreeMap<String, AlphaTest>,
    /// `None` 是关掉混合
    pub blend: BTreeMap<String, Option<BlendMode>>,
    /// 程序 → colortex 编号 → 混合
    pub buffer_blend: BTreeMap<String, BTreeMap<u32, Option<BlendMode>>>,
    /// 程序（可带目录，例如 `world-1/final`）→ 条件，还没求值
    pub program_enabled: BTreeMap<String, String>,
    /// 程序 → 缓冲名 → 翻不翻
    pub flip: BTreeMap<String, BTreeMap<String, bool>>,
    pub noise_texture: Option<Texture>,
    pub textures: Vec<StageTexture>,
    pub custom_textures: BTreeMap<String, Texture>,
    pub images: BTreeMap<String, CustomImage>,
    pub buffer_objects: BTreeMap<u32, BufferObject>,
    /// 要从文件给初值的：编号 → 原文，不支持
    pub filled_buffers: BTreeMap<u32, String>,
    /// 名字 → 原文，不支持
    pub indirect: BTreeMap<String, String>,
    pub features_required: Vec<String>,
    pub features_optional: Vec<String>,
    pub sliders: Vec<String>,
    pub profiles: Vec<(String, Vec<String>)>,
    /// 主屏；没写是 `None`，等于只有 `*`
    pub screen: Option<Vec<String>>,
    pub screen_columns: Option<u32>,
    pub screens: BTreeMap<String, Vec<String>>,
    pub screens_columns: BTreeMap<String, u32>,
    pub custom: Vec<CustomDef>,
}

/// 布尔开关的名单。
const FLAGS: &[&str] = &[
    "oldHandLight", "dynamicHandLight", "oldLighting", "shadowTerrain", "shadowTranslucent", "shadowEntities", "shadowPlayer",
    "shadowBlockEntities", "shadowLightBlockEntities", "underwaterOverlay", "sun", "moon", "stars", "sky", "vignette", "backFace.solid",
    "backFace.cutout", "backFace.cutoutMipped", "backFace.translucent", "rain.depth", "allowConcurrentCompute", "beacon.beam.depth",
    "separateAo", "breaksAnisotropy", "voxelizeLightBlocks", "separateEntityDraws", "frustum.culling", "endFlashShadows",
    "occlusion.culling", "shadow.enabled", "skipAllRendering", "dhShadow.enabled", "particles.before.deferred", "prepareBeforeShadow",
    "supportsColorCorrection",
];

const NOT_BOOL: &str = "要写 true 或 false";

fn boolean(v: &str) -> Result<bool, String> {
    match v {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(NOT_BOOL.into()),
    }
}

fn float(v: &str) -> Result<f32, String> {
    v.trim_end_matches(['f', 'F']).parse().map_err(|_| format!("{v} 不是数"))
}

impl CompareFunc {
    fn parse(s: &str) -> Option<CompareFunc> {
        Some(match s {
            "NEVER" => CompareFunc::Never,
            "LESS" => CompareFunc::Less,
            "EQUAL" => CompareFunc::Equal,
            "LEQUAL" => CompareFunc::LEqual,
            "GREATER" => CompareFunc::Greater,
            "NOTEQUAL" => CompareFunc::NotEqual,
            "GEQUAL" => CompareFunc::GEqual,
            "ALWAYS" | "GL_ALWAYS" => CompareFunc::Always,
            _ => return None,
        })
    }
}

impl BlendFactor {
    fn parse(s: &str) -> Option<BlendFactor> {
        Some(match s {
            "ZERO" => BlendFactor::Zero,
            "ONE" => BlendFactor::One,
            "SRC_COLOR" => BlendFactor::SrcColor,
            "ONE_MINUS_SRC_COLOR" => BlendFactor::OneMinusSrcColor,
            "DST_COLOR" => BlendFactor::DstColor,
            "ONE_MINUS_DST_COLOR" => BlendFactor::OneMinusDstColor,
            "SRC_ALPHA" => BlendFactor::SrcAlpha,
            "ONE_MINUS_SRC_ALPHA" => BlendFactor::OneMinusSrcAlpha,
            "DST_ALPHA" => BlendFactor::DstAlpha,
            "ONE_MINUS_DST_ALPHA" => BlendFactor::OneMinusDstAlpha,
            "SRC_ALPHA_SATURATE" => BlendFactor::SrcAlphaSaturate,
            _ => return None,
        })
    }
}

fn blend(v: &str) -> Result<Option<BlendMode>, String> {
    if v == "off" {
        return Ok(None);
    }
    let f = v.split_whitespace().map(|s| BlendFactor::parse(s).ok_or_else(|| format!("不认识的混合因子 {s}"))).collect::<Result<Vec<_>, _>>()?;
    match f[..] {
        [src, dst, src_alpha, dst_alpha] => Ok(Some(BlendMode { src, dst, src_alpha, dst_alpha })),
        _ => Err("要写 off 或四个混合因子".into()),
    }
}

/// 贴图的来源。读旁边的 `.mcmeta`，文件不在包里算错。
fn texture(v: &str, source: &crate::Source) -> Result<Texture, String> {
    let p: Vec<&str> = v.split_whitespace().collect();
    let raw = p.len() > 1;
    let Some(name) = p.first() else { return Err("没有写贴图".into()) };
    if !raw && name.contains(':') {
        return Ok(match *name {
            "minecraft:dynamic/lightmap_1" | "minecraft:dynamic/light_map_1" => Texture::LightMap,
            n => Texture::Resource(n.into()),
        });
    }
    let path = name.strip_prefix('/').unwrap_or(name).to_string();
    if source.get(&path).is_none() {
        return Err("包里没有这个文件".into());
    }
    let (mut blur, mut clamp) = (raw, raw);
    if let Some(meta) = source.text(&format!("{path}.mcmeta")) {
        let meta: serde_json::Value = serde_json::from_str(&meta).map_err(|e| format!(".mcmeta 读不出：{e}"))?;
        blur = meta["texture"]["blur"].as_bool().unwrap_or(blur);
        clamp = meta["texture"]["clamp"].as_bool().unwrap_or(clamp);
    }
    if !raw {
        return Ok(Texture::Png { path, blur, clamp });
    }
    let dims = match p.len() {
        6 => 1,
        7 => 2,
        8 => 3,
        _ => return Err("原始数据的贴图要写 6～8 段".into()),
    };
    let dim = match p[1].to_uppercase().as_str() {
        "TEXTURE_1D" => TextureDim::D1,
        "TEXTURE_2D" => TextureDim::D2,
        "TEXTURE_3D" => TextureDim::D3,
        "TEXTURE_RECTANGLE" => TextureDim::Rect,
        t => return Err(format!("不认识的贴图种类 {t}")),
    };
    let format = crate::directives::format(p[2]).ok_or_else(|| format!("不认识的格式 {}", p[2]))?;
    let mut size = [0; 3];
    for i in 0..dims {
        size[i] = p[3 + i].parse().map_err(|_| format!("尺寸 {} 不是整数", p[3 + i]))?;
    }
    let (pixel_format, pixel_type) = (p[3 + dims].to_uppercase(), p[4 + dims].to_uppercase());
    let base = pixel_format.strip_suffix("_INTEGER").unwrap_or(&pixel_format);
    if !["RED", "RG", "RGB", "BGR", "RGBA", "BGRA"].contains(&base) {
        return Err(format!("不认识的像素排法 {pixel_format}"));
    }
    let known = ["BYTE", "SHORT", "INT", "HALF_FLOAT", "FLOAT", "UNSIGNED_BYTE", "UNSIGNED_SHORT", "UNSIGNED_INT"];
    if !known.iter().any(|k| pixel_type.starts_with(k)) {
        return Err(format!("不认识的像素类型 {pixel_type}"));
    }
    Ok(Texture::Raw { path, dim, format, size, pixel_format, pixel_type, blur, clamp })
}

impl ShaderProperties {
    /// `original` 是文件原文（选项界面的键不看条件），`processed` 是预处理过的。
    pub(crate) fn parse(original: &str, processed: &str, source: &crate::Source, warnings: &mut Vec<String>) -> ShaderProperties {
        let mut out = ShaderProperties::default();
        for (k, v) in crate::props::parse(processed) {
            if let Err(e) = out.directive(&k, v.trim_end(), source) {
                warnings.push(format!("shaders.properties 的 {k} = {v}：{e}"));
            }
        }
        for (k, v) in crate::props::parse(original) {
            if let Err(e) = out.menu(&k, &v) {
                warnings.push(format!("shaders.properties 的 {k} = {v}：{e}"));
            }
        }
        out
    }

    /// 不看条件的键。
    fn menu(&mut self, k: &str, v: &str) -> Result<(), String> {
        let list = || v.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let int = || v.trim().parse().map_err(|_| "要写整数".to_string());
        if let Some(n) = k.strip_prefix("profile.") {
            self.profiles.push((n.into(), list()));
        } else if k == "iris.features.required" {
            self.features_required = list();
        } else if k == "iris.features.optional" {
            self.features_optional = list();
        } else if k == "sliders" {
            self.sliders = list();
        } else if k == "screen" {
            self.screen = Some(list());
        } else if k == "screen.columns" {
            self.screen_columns = Some(int()?);
        } else if let Some(n) = k.strip_prefix("screen.") {
            match n.strip_suffix(".columns") {
                Some(n) => drop(self.screens_columns.insert(n.into(), int()?)),
                None => drop(self.screens.insert(n.into(), list())),
            }
        }
        Ok(())
    }

    fn directive(&mut self, k: &str, v: &str, source: &crate::Source) -> Result<(), String> {
        let words: Vec<&str> = v.split_whitespace().collect();
        if FLAGS.contains(&k) {
            let b = boolean(v)?;
            self.flags.insert(k.into(), b);
            if k == "separateEntityDraws" {
                self.particles = Some(ParticleOrdering::Mixed);
            } else if k == "particles.before.deferred" && b && self.particles.is_none() {
                self.particles = Some(ParticleOrdering::Before);
            }
            return Ok(());
        }
        // 界面用的键在 menu 里
        if ["iris.features.required", "iris.features.optional", "sliders", "screen"].contains(&k) || k.starts_with("screen.") || k.starts_with("profile.") {
            return Ok(());
        }
        match k {
            "clouds" => {
                self.clouds = Some(match v {
                    "off" => CloudSetting::Off,
                    "fast" => CloudSetting::Fast,
                    "fancy" => CloudSetting::Fancy,
                    _ => return Err("要写 off、fast 或 fancy".into()),
                })
            }
            "dhClouds" => {
                self.dh_clouds = Some(match v {
                    "off" => CloudSetting::Off,
                    "on" | "fancy" => CloudSetting::Fancy,
                    _ => return Err("要写 off 或 on".into()),
                })
            }
            "shadow.culling" => {
                self.shadow_culling = Some(match v {
                    "false" => ShadowCulling::Distance,
                    "true" => ShadowCulling::Advanced,
                    "reversed" | "safe_zone" => ShadowCulling::SafeZone,
                    _ => return Err("要写 true、false 或 reversed".into()),
                })
            }
            "particles.ordering" => {
                self.particles = Some(match v.to_lowercase().as_str() {
                    "before" => ParticleOrdering::Before,
                    "mixed" => ParticleOrdering::Mixed,
                    "after" => ParticleOrdering::After,
                    _ => return Err("要写 before、mixed 或 after".into()),
                })
            }
            "weather" => self.weather = words.first().map(|w| (*w == "true", words.get(1).map(|w| *w == "true"))),
            "fallbackTex" => self.fallback_tex = Some(v.parse().map_err(|_| "要写整数")?),
            "texture.noise" => self.noise_texture = Some(texture(v, source)?),
            // OptiFine 的 `version.<游戏版本> = <最低的 OptiFine 版本>`，和 Iris 一样不管
            _ if k.starts_with("version.") => {}
            _ => {
                let Some((head, rest)) = k.split_once('.') else { return Err("不认识的键".into()) };
                return self.prefixed(head, rest, v, &words, source);
            }
        }
        Ok(())
    }

    fn prefixed(&mut self, head: &str, rest: &str, v: &str, words: &[&str], source: &crate::Source) -> Result<(), String> {
        let name = rest.to_string();
        // 颜色缓冲的老名字换成新的
        let buffer = |n: &str| crate::directives::buffer_index(n).map(|i| format!("colortex{i}")).ok_or_else(|| format!("不认识的缓冲 {n}"));
        match head {
            "scale" => {
                let f = words.iter().map(|w| float(w)).collect::<Result<Vec<_>, _>>()?;
                let v = match f[..] {
                    [s] => [s, 0.0, 0.0],
                    [s, x, y, ..] => [s, x, y],
                    _ => return Err("要写缩放，或者缩放和两个偏移".into()),
                };
                self.scale.insert(name, v);
            }
            "size" => {
                let n = rest.strip_prefix("buffer.").ok_or("不认识的键")?;
                let one = |s: &str| -> Result<Extent, String> {
                    Ok(if s.contains('.') { Extent::Relative(float(s)?) } else { Extent::Pixels(s.parse().map_err(|_| format!("{s} 不是整数"))?) })
                };
                let [w, h] = words[..] else { return Err("要写宽和高".into()) };
                self.buffer_size.insert(buffer(n)?, [one(w)?, one(h)?]);
            }
            "alphaTest" => {
                let t = match words[..] {
                    ["off" | "false"] => AlphaTest { func: CompareFunc::Always, reference: 0.0 },
                    [f, r, ..] => AlphaTest { func: CompareFunc::parse(f).ok_or_else(|| format!("不认识的比较方式 {f}"))?, reference: float(r)? },
                    _ => return Err("要写 off，或者比较方式和参考值".into()),
                };
                self.alpha_test.insert(name, t);
            }
            "blend" => match rest.split_once('.') {
                Some((p, b)) => {
                    let i = crate::directives::buffer_index(b).ok_or_else(|| format!("不认识的缓冲 {b}"))?;
                    self.buffer_blend.entry(p.into()).or_default().insert(i, blend(v)?);
                }
                None => drop(self.blend.insert(name, blend(v)?)),
            },
            "program" => {
                let p = rest.strip_suffix(".enabled").ok_or("不认识的键")?;
                self.program_enabled.insert(p.into(), v.into());
                if !crate::programs::known(p.rsplit('/').next().unwrap_or(p)) {
                    return Err("没有这样的程序名".into());
                }
            }
            "flip" => {
                let (p, b) = rest.split_once('.').ok_or("要写成 flip.<程序>.<缓冲>")?;
                self.flip.entry(p.into()).or_default().insert(buffer(b)?, boolean(v)?);
            }
            "texture" => {
                let (stage, sampler) = rest.split_once('.').ok_or("要写成 texture.<阶段>.<采样器>")?;
                let stage = match stage {
                    "setup" => TextureStage::Setup,
                    "begin" => TextureStage::Begin,
                    "shadowcomp" => TextureStage::ShadowComp,
                    "prepare" => TextureStage::Prepare,
                    "gbuffers" => TextureStage::Gbuffers,
                    "deferred" => TextureStage::Deferred,
                    "composite" => TextureStage::Composite,
                    s => return Err(format!("不认识的阶段 {s}")),
                };
                let sampler = sampler.split('.').next().unwrap_or(sampler).to_string();
                self.textures.push(StageTexture { stage, sampler, texture: texture(v, source)? });
            }
            "customTexture" => drop(self.custom_textures.insert(name, texture(v, source)?)),
            "image" if self.images.len() >= 16 => return Err("自定义图像最多 16 个".into()),
            "image" => drop(self.images.insert(name, custom_image(v)?)),
            "bufferObject" => {
                let n = rest.parse::<u32>().map_err(|_| "SSBO 的编号不是数")?;
                if n > 12 {
                    return Err("SSBO 的编号最大是 12".into());
                }
                let parts: Vec<&str> = v.split_whitespace().collect();
                let bytes = parts.first().and_then(|s| s.parse::<i64>().ok()).ok_or("SSBO 的大小不是数")?;
                // 写 0 的是关掉这个
                if bytes < 1 {
                    return Ok(());
                }
                let relative = match parts.as_slice() {
                    [_] => None,
                    [_, _] => return Ok(drop(self.filled_buffers.insert(n, v.into()))),
                    [_, on, x, y, ..] => {
                        let k = [float(x)?, float(y)?];
                        if *on == "true" && !k.iter().all(|k| k.is_finite() && *k > 0.0) {
                            return Err("SSBO 的相对尺寸要大于 0".into());
                        }
                        (*on == "true").then_some(k)
                    }
                    _ => return Err("要写成 bufferObject.<编号> = <字节数> [<相对> <x> <y>]".into()),
                };
                self.buffer_objects.insert(n, BufferObject { bytes: bytes as u64, relative });
            }
            "indirect" => drop(self.indirect.insert(name, v.into())),
            "uniform" | "variable" => {
                let Some((ty, n)) = rest.split_once('.').filter(|(_, n)| !n.contains('.')) else {
                    return Err("要写成 <uniform 或 variable>.<类型>.<名字>".into());
                };
                self.custom.push(CustomDef { ty: ty.into(), name: n.into(), expr: v.into(), is_uniform: head == "uniform" });
            }
            _ => return Err("不认识的键".into()),
        }
        Ok(())
    }

    /// 开关写了什么，没写给 `default`。
    pub fn flag(&self, name: &str, default: bool) -> bool {
        self.flags.get(name).copied().unwrap_or(default)
    }
}

fn custom_image(v: &str) -> Result<CustomImage, String> {
    let p: Vec<&str> = v.split_whitespace().collect();
    let [sampler, _, format, _, clear, relative, size @ ..] = p.as_slice() else {
        return Err("要写成 image.<名字> = <采样器> <格式> <内部格式> <类型> <清> <相对> <尺寸>".into());
    };
    let format = format.to_ascii_uppercase();
    if !crate::directives::FORMATS.split_whitespace().any(|f| f == format) {
        return Err(format!("不认识的格式 {format}"));
    }
    let (dim, size) = if *relative == "true" {
        let [w, h, ..] = size else { return Err("相对尺寸要写宽和高".into()) };
        (2, ImageSize::Relative([float(w)?, float(h)?]))
    } else {
        let mut out = [1; 3];
        if size.is_empty() || size.len() > 3 {
            return Err("尺寸要写 1 到 3 个数".into());
        }
        for (o, s) in out.iter_mut().zip(size) {
            *o = s.parse().ok().filter(|n| *n > 0).ok_or_else(|| format!("尺寸 {s} 不是正整数"))?;
        }
        (size.len() as u32, ImageSize::Pixels(out))
    };
    let sampler = Some(sampler.to_string()).filter(|s| s != "none");
    Ok(CustomImage { sampler, dim, format, clear: *clear == "true", size })
}

/// `program.X.enabled` 的条件（BooleanParser.java）：`&&` 比 `||` 先算，写错的当真。
pub(crate) fn condition(s: &str, value: &dyn Fn(&str) -> bool) -> bool {
    let mut toks: Vec<&str> = Vec::new();
    let mut rest = s.trim();
    while let Some(c) = rest.chars().next() {
        let n = match c {
            '!' | '(' | ')' => 1,
            '&' | '|' => rest.chars().take(2).map(char::len_utf8).sum(),
            _ => rest.find(['!', '(', ')', '&', '|', ' ']).unwrap_or(rest.len()),
        };
        toks.push(&rest[..n]);
        rest = rest[n..].trim_start();
    }
    fn or(t: &mut std::slice::Iter<&str>, v: &dyn Fn(&str) -> bool) -> Option<bool> {
        let mut l = and(t, v)?;
        while t.as_slice().first().is_some_and(|x| x.starts_with('|')) {
            t.next();
            l |= and(t, v)?;
        }
        Some(l)
    }
    fn and(t: &mut std::slice::Iter<&str>, v: &dyn Fn(&str) -> bool) -> Option<bool> {
        let mut l = one(t, v)?;
        while t.as_slice().first().is_some_and(|x| x.starts_with('&')) {
            t.next();
            l &= one(t, v)?;
        }
        Some(l)
    }
    fn one(t: &mut std::slice::Iter<&str>, v: &dyn Fn(&str) -> bool) -> Option<bool> {
        let mut not = false;
        loop {
            let r = match *t.next()? {
                "!" => {
                    not = !not;
                    continue;
                }
                "(" => {
                    let r = or(t, v)?;
                    (*t.next()? == ")").then_some(r)?
                }
                "true" | "1" => true,
                "false" | "0" => false,
                x if x.starts_with(['&', '|', ')']) => return None,
                x => v(x),
            };
            return Some(r != not);
        }
    }
    // 括号套得太深的不递归下去
    if toks.iter().filter(|t| **t == "(").count() > 200 {
        return true;
    }
    let mut it = toks.iter();
    or(&mut it, value).filter(|_| it.as_slice().is_empty()).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions() {
        let v = |n: &str| n == "T";
        for (s, want) in [
            ("T", true),
            ("F", false),
            ("!F&&T", true),
            ("F || T && F", false),
            ("T || F && F", true),
            ("!(T && F) && !!T", true),
            ("(F||T)&&(F)", false),
            ("true && 0", false),
            // 写错的当真
            ("F &&", true),
            ("(F", true),
            ("", true),
        ] {
            assert_eq!(condition(s, &v), want, "{s}");
        }
    }

    #[test]
    fn wrong_lines_only_warn() {
        let text = "blend.composite = ONE\nblend.composite1 = ONE ZERO ONE NOPE\nalphaTest.final = BIG 1\nsun = maybe
scale.composite = a\nsize.buffer.colortex40 = 1 1\ntexture.composite.gaux1 = x.bin TEXTURE_2D RGBA8 1 1 RGBA\nprogram.program.composite9.enabled = false
flip.composite.gaux2 = false\nparticles.before.deferred = true\nweather = false true\n";
        let mut w = Vec::new();
        let p = ShaderProperties::parse(text, text, &crate::Source::from_files("t", [("x.bin", "a")]), &mut w);
        assert_eq!(w.len(), 8, "{w:#?}");
        assert!(p.blend.is_empty() && p.alpha_test.is_empty() && p.textures.is_empty());
        assert_eq!(p.flip["composite"]["colortex5"], false);
        assert_eq!((p.particles, p.weather), (Some(ParticleOrdering::Before), Some((false, Some(true)))));
    }
}
