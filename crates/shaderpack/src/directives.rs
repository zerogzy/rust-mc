//! 源码里的约定：`DRAWBUFFERS` 注释和各种常量。
//! 照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/{parsing/*,properties/Pack*Directives.java,properties/ProgramDirectives.java}。

use std::collections::{BTreeMap, BTreeSet};

/// 一个片元输出写到哪里。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Target {
    /// colortexN
    Color(u32),
    /// 阴影程序的 shadowcolorN
    ShadowColor(u32),
    /// `final` 直接写屏幕
    Screen,
}

/// 一个程序自己的约定。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directives {
    /// `DRAWBUFFERS`、`RENDERTARGETS` 写的编号，没写是 `[0]`
    pub draw_buffers: Vec<u32>,
    /// 这个程序跑之前要生成 mipmap 的缓冲（`const bool colortex3MipmapEnabled = true;`）
    pub mipmapped: BTreeSet<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BufferDirectives {
    /// 例如 `RGBA16F`；没写是 `RGBA`
    pub format: String,
    pub clear: bool,
    /// 没写是 `None`：colortex0 用雾的颜色，colortex1 用白色，其余用 0
    pub clear_color: Option<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SamplingDirectives {
    pub mipmap: bool,
    pub nearest: bool,
    /// `shadowHardwareFilteringN`，只对深度有意义
    pub hardware_filtering: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShadowDirectives {
    pub resolution: u32,
    /// 写了 `shadowMapFov` 才有
    pub fov: Option<f32>,
    pub distance: f32,
    pub distance_render_mul: f32,
    pub entity_distance_mul: f32,
    pub voxel_distance: f32,
    pub interval_size: f32,
    pub near_plane: f32,
    pub far_plane: f32,
    /// shadowtex0、shadowtex1
    pub depth: [SamplingDirectives; 2],
    pub color: Vec<SamplingDirectives>,
    pub color_buffers: Vec<BufferDirectives>,
}

/// 整个包（一个维度）的约定。
#[derive(Clone, Debug, PartialEq)]
pub struct PackDirectives {
    pub noise_resolution: u32,
    pub sun_path_rotation: f32,
    pub ambient_occlusion_level: f32,
    pub wetness_half_life: f32,
    pub dryness_half_life: f32,
    pub eye_brightness_half_life: f32,
    pub center_depth_half_life: f32,
    /// 只列源码里提到过的；没提到的用 `BufferDirectives::default()`，取的时候用 [`PackDirectives::buffer`]
    pub buffers: BTreeMap<u32, BufferDirectives>,
    pub shadow: ShadowDirectives,
}

impl PackDirectives {
    /// 没提到的缓冲给默认值。
    pub fn buffer(&self, index: u32) -> BufferDirectives {
        self.buffers.get(&index).cloned().unwrap_or_default()
    }
}

impl Default for BufferDirectives {
    fn default() -> Self {
        BufferDirectives { format: "RGBA".into(), clear: true, clear_color: None }
    }
}

impl PackDirectives {
    pub fn new() -> PackDirectives {
        PackDirectives {
            noise_resolution: 256,
            sun_path_rotation: 0.0,
            ambient_occlusion_level: 1.0,
            wetness_half_life: 600.0,
            dryness_half_life: 200.0,
            eye_brightness_half_life: 10.0,
            center_depth_half_life: 1.0,
            buffers: BTreeMap::new(),
            shadow: ShadowDirectives {
                resolution: 1024,
                fov: None,
                distance: 160.0,
                distance_render_mul: -1.0,
                entity_distance_mul: 1.0,
                voxel_distance: 0.0,
                interval_size: 2.0,
                near_plane: -100.05,
                far_plane: 156.0,
                depth: [SamplingDirectives::default(); 2],
                color: vec![SamplingDirectives::default(); 8],
                color_buffers: vec![BufferDirectives { clear_color: Some([1.0; 4]), ..Default::default() }; 8],
            },
        }
    }
}

impl Default for PackDirectives {
    fn default() -> Self {
        Self::new()
    }
}

/// 颜色缓冲的老名字，下标是编号。
const LEGACY: &[&str] = &["gcolor", "gdepth", "gnormal", "composite", "gaux1", "gaux2", "gaux3", "gaux4"];

/// 颜色缓冲的个数上限。
pub const MAX_COLOR_BUFFERS: u32 = 32;

/// `colortex5`、`gaux2` → 编号。
pub fn buffer_index(name: &str) -> Option<u32> {
    let i = match LEGACY.iter().position(|l| *l == name) {
        Some(i) => i as u32,
        None => name.strip_prefix("colortex")?.parse().ok()?,
    };
    (i < MAX_COLOR_BUFFERS).then_some(i)
}

/// 认得的内部格式（InternalTextureFormat.java）。`R3_G3_B2` 这类老格式也认，建图像时要换成别的。
pub const FORMATS: &str = " RGBA R8 RG8 RGB8 RGBA8 R8_SNORM RG8_SNORM RGB8_SNORM RGBA8_SNORM R16 RG16 RGB16 RGBA16 R16_SNORM RG16_SNORM \
    RGB16_SNORM RGBA16_SNORM R16F RG16F RGB16F RGBA16F R32F RG32F RGB32F RGBA32F R8I RG8I RGB8I RGBA8I R8UI RG8UI RGB8UI RGBA8UI R16I RG16I \
    RGB16I RGBA16I R16UI RG16UI RGB16UI RGBA16UI R32I RG32I RGB32I RGBA32I R32UI RG32UI RGB32UI RGBA32UI RGBA2 RGBA4 R3_G3_B2 RGB5_A1 RGB565 \
    RGB10_A2 RGB10_A2UI R11F_G11F_B10F RGB9_E5 ";

/// 认得就给出大写的名字。
pub fn format(name: &str) -> Option<String> {
    let n = name.to_uppercase();
    (!n.contains(' ') && FORMATS.contains(&format!(" {n} "))).then_some(n)
}

/// 一行 `const <类型> <名字> = <值>;`（ConstDirectiveParser.java）。
pub(crate) struct Const<'a> {
    pub ty: &'a str,
    pub name: &'a str,
    pub value: &'a str,
}

pub(crate) fn constants(text: &str) -> impl Iterator<Item = Const<'_>> {
    text.lines().filter_map(|l| {
        let l = l.trim().strip_prefix("const")?;
        let t = l.trim_start();
        let ty = ["int", "float", "vec2", "ivec3", "vec4", "bool"].into_iter().find(|ty| t.starts_with(ty))?;
        let rest = &t[ty.len()..];
        if l.len() == t.len() || !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let (name, value) = rest.split_once('=')?;
        let name = name.trim();
        let word = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        word.then_some(Const { ty, name, value: value.split_once(';')?.0.trim() })
    })
}

/// `/* KEY:值 */` 的最后一处（CommentDirectiveParser.java）。
fn comment<'a>(text: &'a str, key: &str) -> Option<(usize, &'a str)> {
    let at = text.rfind(key)?;
    if !text[..at].trim_end().ends_with("/*") {
        return None;
    }
    let rest = &text[at + key.len()..];
    Some((at, rest[..rest.find("*/")?].trim()))
}

impl Directives {
    /// `text` 是预处理过、留着注释的片元着色器。
    pub(crate) fn parse(text: &str, warn: &mut dyn FnMut(String)) -> Directives {
        let a = comment(text, "DRAWBUFFERS:");
        let b = comment(text, "RENDERTARGETS:");
        let draw_buffers = match (a, b) {
            (Some((i, v)), b) if b.is_none_or(|b| b.0 < i) => v.chars().map(|c| c.to_digit(10)).collect::<Option<Vec<_>>>().ok_or(v),
            (_, Some((_, v))) => v.split(',').map(|s| s.trim().parse().ok().filter(|i| *i < MAX_COLOR_BUFFERS)).collect::<Option<Vec<_>>>().ok_or(v),
            _ => Ok(vec![0]),
        };
        let draw_buffers = draw_buffers.unwrap_or_else(|v| {
            warn(format!("渲染目标的编号认不出：{v}"));
            vec![0]
        });
        let mut mipmapped = BTreeSet::new();
        for c in constants(text).filter(|c| c.ty == "bool") {
            if let Some(i) = c.name.strip_suffix("MipmapEnabled").and_then(buffer_index) {
                match c.value {
                    "true" => drop(mipmapped.insert(i)),
                    "false" => drop(mipmapped.remove(&i)),
                    v => warn(format!("{} 的值 {v} 不是 true 或 false", c.name)),
                }
            }
        }
        Directives { draw_buffers, mipmapped }
    }
}

impl PackDirectives {
    /// 收一个程序的片元着色器里的约定，后收的盖掉先收的。
    pub(crate) fn accept(&mut self, text: &str, warn: &mut dyn FnMut(String)) {
        for c in constants(text) {
            if self.constant(&c).is_none() {
                warn(format!("{} 的值 {} 认不出", c.name, c.value));
            }
        }
    }

    /// 名字不认识的不管；名字认识、值不对给 `None`。类型对不上的当不认识（照 DispatchingDirectiveHolder）。
    fn constant(&mut self, c: &Const) -> Option<()> {
        let float = |v: &str| v.trim_end_matches(['f', 'F']).parse::<f32>().ok();
        let vec4 = |v: &str| {
            let v = v.strip_prefix("vec4")?.trim().strip_prefix('(')?.strip_suffix(')')?;
            let p = v.split(',').map(|x| float(x.trim())).collect::<Option<Vec<_>>>()?;
            <[f32; 4]>::try_from(p).ok()
        };
        let s = &mut self.shadow;
        match (c.ty, c.name) {
            ("int", "shadowMapResolution") => s.resolution = c.value.parse().ok()?,
            ("int", "noiseTextureResolution") => self.noise_resolution = c.value.parse().ok()?,
            ("float", n) => {
                let to = match n {
                    "shadowMapFov" => {
                        s.fov = Some(float(c.value)?);
                        return Some(());
                    }
                    "ambientOcclusionLevel" => {
                        self.ambient_occlusion_level = float(c.value)?.clamp(0.0, 1.0);
                        return Some(());
                    }
                    "shadowDistance" => &mut s.distance,
                    "shadowNearPlane" => &mut s.near_plane,
                    "shadowFarPlane" => &mut s.far_plane,
                    "voxelDistance" => &mut s.voxel_distance,
                    "entityShadowDistanceMul" => &mut s.entity_distance_mul,
                    "shadowDistanceRenderMul" => &mut s.distance_render_mul,
                    "shadowIntervalSize" => &mut s.interval_size,
                    "sunPathRotation" => &mut self.sun_path_rotation,
                    // drynessHalflife 写进 wetness：Iris 就是这样，照搬（design.md D3）
                    "wetnessHalflife" | "drynessHalflife" => &mut self.wetness_half_life,
                    "eyeBrightnessHalflife" => &mut self.eye_brightness_half_life,
                    "centerDepthHalflife" => &mut self.center_depth_half_life,
                    _ => return Some(()),
                };
                *to = float(c.value)?;
            }
            ("bool", n) => {
                let v = || c.value.parse::<bool>().ok();
                if let Some(i) = n.strip_suffix("Clear").and_then(buffer_index) {
                    self.buffers.entry(i).or_default().clear = v()?;
                } else if let Some(b) = n.strip_suffix("Clear").and_then(shadow_color).and_then(|i| s.color_buffers.get_mut(i)) {
                    b.clear = v()?;
                } else {
                    return s.sampling(n, v);
                }
            }
            ("int", n) => {
                let Some(n) = n.strip_suffix("Format") else { return Some(()) };
                if let Some(i) = buffer_index(n) {
                    self.buffers.entry(i).or_default().format = format(c.value)?;
                } else if let Some(b) = shadow_color(n).and_then(|i| s.color_buffers.get_mut(i)) {
                    b.format = format(c.value)?;
                }
            }
            ("vec4", n) => {
                let Some(n) = n.strip_suffix("ClearColor") else { return Some(()) };
                if let Some(i) = buffer_index(n) {
                    self.buffers.entry(i).or_default().clear_color = Some(vec4(c.value)?);
                } else if let Some(b) = shadow_color(n).and_then(|i| s.color_buffers.get_mut(i)) {
                    b.clear_color = Some(vec4(c.value)?);
                }
            }
            _ => {}
        }
        Some(())
    }
}

/// `shadowcolor3` → 3。
fn shadow_color(name: &str) -> Option<usize> {
    name.strip_prefix("shadowcolor")?.parse().ok()
}

impl ShadowDirectives {
    fn sampling(&mut self, name: &str, v: impl Fn() -> Option<bool>) -> Option<()> {
        let all = 0..usize::MAX;
        let index = |s: &str| s.parse::<usize>().ok().map(|i| i..i.saturating_add(1));
        // 设哪几张、设什么：0 mipmap、1 最近点、2 硬件比较
        let (range, color, what) = match name {
            "shadowHardwareFiltering" => (all, false, 2),
            "generateShadowMipmap" => (all, false, 0),
            "shadowtexMipmap" => (0..1, false, 0),
            "shadowtexNearest" => (0..1, false, 1),
            "generateShadowColorMipmap" => (all, true, 0),
            n => {
                let mid = |a: &str, b: &str| n.strip_prefix(a).and_then(|n| n.strip_suffix(b)).and_then(index);
                if let Some(r) = mid("shadowHardwareFiltering", "") {
                    (r, false, 2)
                } else if let Some(r) = mid("shadowtex", "Mipmap") {
                    (r, false, 0)
                } else if let Some(r) = mid("shadowtex", "Nearest").or_else(|| mid("shadow", "MinMagNearest")) {
                    (r, false, 1)
                } else if let Some(r) = mid("shadowcolor", "Mipmap").or_else(|| mid("shadowColor", "Mipmap")) {
                    (r, true, 0)
                } else if let Some(r) = mid("shadowcolor", "Nearest").or_else(|| mid("shadowColor", "Nearest")).or_else(|| mid("shadowColor", "MinMagNearest")) {
                    (r, true, 1)
                } else {
                    return Some(());
                }
            }
        };
        let v = v()?;
        let list = if color { &mut self.color[..] } else { &mut self.depth[..] };
        for (i, s) in list.iter_mut().enumerate() {
            if range.contains(&i) {
                *[&mut s.mipmap, &mut s.nearest, &mut s.hardware_filtering][what] = v;
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_constants() {
        let mut d = PackDirectives::new();
        let mut warnings = Vec::new();
        let text = "const bool shadowHardwareFiltering = true;\n const bool shadowtex1Nearest = true;\nconst bool shadowcolor2Mipmap = true;
const bool generateShadowMipmap = maybe;\nconst int shadowcolor1Format = RGBA16F;\nconst vec4 shadowcolor0ClearColor = vec4(0);
const float shadowDistance = 64.0f;\nconst int gaux1Format = r11f_g11f_b10f;\nconstint colortex0Format = R8;";
        d.accept(text, &mut |w| warnings.push(w));
        assert!(d.shadow.depth.iter().all(|s| s.hardware_filtering && !s.mipmap));
        assert_eq!([d.shadow.depth[0].nearest, d.shadow.depth[1].nearest], [false, true]);
        assert!(d.shadow.color[2].mipmap && !d.shadow.color[1].mipmap);
        assert_eq!(d.shadow.color_buffers[1].format, "RGBA16F");
        assert_eq!((d.shadow.distance, d.buffer(4).format.as_str()), (64.0, "R11F_G11F_B10F"));
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(!d.buffers.contains_key(&0));
    }

    #[test]
    fn draw_buffers() {
        let p = |t: &str| Directives::parse(t, &mut |_| {}).draw_buffers;
        assert_eq!(p("// DRAWBUFFERS:12\n"), [0]);
        assert_eq!(p("/* DRAWBUFFERS:12\n*/ /*RENDERTARGETS:4 , 31*/"), [4, 31]);
        assert_eq!(p("/* RENDERTARGETS: 32 */"), [0]);
    }
}
