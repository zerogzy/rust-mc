//! 原版模型文件（models/*.json）的解析和烘成四边形。规则照 26.3 的 FaceBakery、FaceInfo、BlockMath。

use glam::{Mat3, Vec3};
use serde_json::Value;
use std::collections::HashMap;
use world::blocks::{DIR_NAMES, DIR_VEC};
use world::visual::{Display, NONE};

pub fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

fn dir_of(s: &str) -> Option<usize> {
    DIR_NAMES.iter().position(|d| *d == s)
}

struct TexRef {
    /// 以 # 开头 = 引用别的键。
    name: String,
    force: bool,
}

struct Face {
    tex: String,
    uv: Option<[f32; 4]>,
    rot: u32,
    tint: i32,
    cull: Option<usize>,
}

pub struct Element {
    from: Vec3,
    to: Vec3,
    rot: Option<(Vec3, Mat3)>,
    shade: Option<usize>,
    emit: u32,
    faces: Vec<(usize, Face)>,
}

/// 任意四边形（OBJ 模型由导出脚本烘好写成 "quads"）：4 个点、4 个 uv（都是 0..16），贴图（# 开头 = 贴图键）。
pub struct FreeQuad {
    pos: [Vec3; 4],
    uv: [[f32; 2]; 4],
    tex: String,
    /// 固定染色（"c": 0xRRGGBB，沉浸工程 OBJ 回调按组染的色）：FIXED_TINT | rgb；-1 = 不染。
    tint: i32,
}

/// tint 带这一位 = 低 24 位直接是 RGB，不按方块颜色表查。
pub const FIXED_TINT: i32 = 1 << 30;

#[derive(Default)]
pub struct RawModel {
    pub parent: Option<String>,
    textures: HashMap<String, TexRef>,
    elements: Option<Vec<Element>>,
    quads: Option<Vec<FreeQuad>>,
    pub ao: Option<bool>,
    pub side_light: Option<bool>,
    display: HashMap<String, Display>,
}

/// 模型 `name` 是模组 jar 里的（命名空间不是 `minecraft`）。
pub fn from_mod_jar(name: &str) -> bool {
    name.contains(':')
}

/// 照 26.3 `Identifier.parse` 的字符规则看一个名字（模型、贴图）合不合法：在第一个 `:` 断开，没有 `:` 的命名空间是
/// `minecraft`。本项目内部的记号（`|k` 切段、`#k` 切块）不合法。
pub fn valid_id(s: &str) -> bool {
    let (ns, path) = match s.find(':') {
        Some(0) => ("minecraft", &s[1..]),
        Some(i) => (&s[..i], &s[i + 1..]),
        None => ("minecraft", s),
    };
    world::id::valid_namespace(ns) && world::id::valid_path(path)
}

/// 缺失贴图在贴图表里的名字（26.3 `MissingTextureAtlasSprite`，`minecraft:missingno`）。
pub const MISSING: &str = "missingno";

/// 26.3 的缺失模型（`ModelBakery.MissingModels`，`minecraft:builtin/missing`），去掉命名空间：缺失贴图的方块。
pub const MISSING_MODEL: &str = "builtin/missing";

/// 26.3 `MissingTextureAtlasSprite` 的图：16×16，左上、右下黑，右上、左下品红（0xF800F8）。
pub fn missing_image() -> crate::Rgba {
    let pixels = (0..16 * 16).flat_map(|i| if (i % 16 < 8) == (i / 16 < 8) { [0, 0, 0, 255] } else { [0xF8, 0, 0xF8, 255] }).collect();
    crate::Rgba { width: 16, height: 16, pixels }
}

impl RawModel {
    pub fn texture_keys(&self) -> impl Iterator<Item = &String> {
        self.textures.keys()
    }
}

pub fn vec3(v: &Value) -> Option<[f32; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32])
}

pub fn parse(v: &Value) -> RawModel {
    let mut m = RawModel { parent: v["parent"].as_str().map(|s| strip(s).to_string()), ..Default::default() };
    m.ao = v["ambientocclusion"].as_bool();
    m.side_light = v["gui_light"].as_str().map(|s| s == "side");
    for (k, t) in v["textures"].as_object().into_iter().flatten() {
        let (name, force) = match t {
            Value::String(s) => (s.as_str(), false),
            o => (o["sprite"].as_str().unwrap_or(""), o["force_translucent"].as_bool().unwrap_or(false)),
        };
        m.textures.insert(k.clone(), TexRef { name: strip(name).to_string(), force });
    }
    for (k, d) in v["display"].as_object().into_iter().flatten() {
        let c = |v: [f32; 3], m: f32| v.map(|x| x.clamp(-m, m));
        m.display.insert(
            k.clone(),
            Display {
                rot: vec3(&d["rotation"]).unwrap_or([0.0; 3]),
                trans: c(vec3(&d["translation"]).unwrap_or([0.0; 3]), 80.0),
                scale: c(vec3(&d["scale"]).unwrap_or([1.0; 3]), 4.0),
            },
        );
    }
    if let Some(list) = v["quads"].as_array() {
        let p = |a: &Value| -> [f32; 2] { [a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32] };
        m.quads = Some(
            list.iter()
                .map(|q| FreeQuad {
                    pos: std::array::from_fn(|i| Vec3::from(vec3(&q["v"][i]).unwrap_or([0.0; 3])) / 16.0),
                    uv: std::array::from_fn(|i| p(&q["uv"][i]).map(|x| x / 16.0)),
                    tex: q["t"].as_str().unwrap_or("").to_string(),
                    tint: q["c"].as_u64().map_or(-1, |c| FIXED_TINT | (c as i32 & 0xFF_FFFF)),
                })
                .collect(),
        );
    }
    let Some(list) = v["elements"].as_array() else { return m };
    let mut out = Vec::new();
    for e in list {
        let (Some(from), Some(to)) = (vec3(&e["from"]), vec3(&e["to"])) else { continue };
        let rot = e["rotation"].is_object().then(|| {
            let r = &e["rotation"];
            let origin = Vec3::from(vec3(&r["origin"]).unwrap_or([8.0; 3])) / 16.0;
            let f = |k: &str| r[k].as_f64().unwrap_or(0.0).to_radians() as f32;
            let mut mat = match r["axis"].as_str() {
                Some("x") => Mat3::from_rotation_x(f("angle")),
                Some("y") => Mat3::from_rotation_y(f("angle")),
                Some("z") => Mat3::from_rotation_z(f("angle")),
                _ => Mat3::from_rotation_z(f("z")) * Mat3::from_rotation_y(f("y")) * Mat3::from_rotation_x(f("x")),
            };
            if r["rescale"].as_bool() == Some(true) {
                let s = |c: Vec3| 1.0 / c.abs().max_element();
                mat *= Mat3::from_diagonal(Vec3::new(s(mat.x_axis), s(mat.y_axis), s(mat.z_axis)));
            }
            (origin, mat)
        });
        let mut faces = Vec::new();
        for (k, f) in e["faces"].as_object().into_iter().flatten() {
            let Some(d) = dir_of(k) else { continue };
            let uv = f["uv"].as_array().filter(|a| a.len() == 4).map(|a| std::array::from_fn(|i| a[i].as_f64().unwrap_or(0.0) as f32));
            faces.push((
                d,
                Face {
                    tex: f["texture"].as_str().unwrap_or("").trim_start_matches('#').to_string(),
                    uv,
                    rot: (f["rotation"].as_i64().unwrap_or(0) / 90).rem_euclid(4) as u32,
                    tint: f["tintindex"].as_i64().unwrap_or(-1) as i32,
                    cull: f["cullface"].as_str().and_then(dir_of),
                },
            ));
        }
        out.push(Element {
            from: Vec3::from(from) / 16.0,
            to: Vec3::from(to) / 16.0,
            rot,
            shade: e["shade_direction_override"].as_str().and_then(dir_of),
            emit: e["light_emission"].as_i64().unwrap_or(0) as u32,
            faces,
        });
    }
    m.elements = Some(out);
    m
}

#[derive(Default)]
pub struct Models(pub HashMap<String, RawModel>);

impl RawModel {
    /// 第一个不合法的引用（父模型、贴图名；`#` 开头的贴图键引用不算）。26.3 里这样的模型解析失败，当作找不到。
    pub fn bad_ref(&self) -> Option<&str> {
        let parent = self.parent.as_deref().filter(|p| !p.starts_with("builtin/"));
        let tex = self.textures.values().map(|t| t.name.as_str()).filter(|n| !n.starts_with('#'));
        parent.into_iter().chain(tex).find(|n| !valid_id(n))
    }
}

impl Models {
    /// 自己、父模型、父模型的父模型……
    pub fn chain<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a RawModel> {
        let mut cur = self.0.get(name);
        let mut n = 0;
        std::iter::from_fn(move || {
            let m = cur?;
            n += 1;
            cur = m.parent.as_deref().filter(|_| n < 32).and_then(|p| self.0.get(p));
            Some(m)
        })
    }

    /// 平面物品（贴图直接挤出厚度）。
    pub fn generated(&self, name: &str) -> bool {
        self.chain(name).any(|m| m.parent.as_deref() == Some("builtin/generated"))
    }

    /// 贴图键 → (贴图名, 强制半透明)。
    pub fn texture(&self, name: &str, key: &str) -> Option<(String, bool)> {
        let mut key = key.to_string();
        for _ in 0..16 {
            let t = self.chain(name).find_map(|m| m.textures.get(&key))?;
            match t.name.strip_prefix('#') {
                Some(k) => key = k.to_string(),
                None => return Some((t.name.clone(), t.force)),
            }
        }
        None
    }

    /// 模组 jar 的模型 `name` 烘焙时引用不到的贴图（照 26.3 `MaterialBaker.logMissingTextures` / `TextureSlots`）：面的贴图键
    /// 引用不到的写 `#键`；引用到原版命名空间、`tex` 里没有的贴图写完整名。模组命名空间找不到的贴图读的时候已经写过警告，不算在
    /// 这里。去重、排序。原版命名空间的模型返回空的。
    pub fn missing_refs(&self, name: &str, tex: &HashMap<String, Tex>) -> Vec<String> {
        if !from_mod_jar(name) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let faces = self.chain(name).find_map(|m| m.elements.as_ref()).into_iter().flatten().flat_map(|e| e.faces.iter().map(|f| &f.1.tex));
        let quads = self.chain(name).find_map(|m| m.quads.as_ref()).into_iter().flatten().filter_map(|q| q.tex.strip_prefix('#'));
        for k in faces.map(String::as_str).chain(quads) {
            match self.texture(name, k) {
                None => out.push(format!("#{k}")),
                Some((t, _)) if !from_mod_jar(&t) && !tex.contains_key(&t) => out.push(format!("minecraft:{t}")),
                Some(_) => {}
            }
        }
        out.sort();
        out.dedup();
        out
    }


    pub fn display(&self, name: &str, k: &str) -> Option<Display> {
        self.chain(name).find_map(|m| m.display.get(k).copied())
    }
}

/// 一张贴图放在哪一层、哪些像素透明。
pub struct Tex {
    /// 图在数组里的编号（带 BIG 位）和占整层的比例。
    pub layer: u32,
    pub scale: [f32; 2],
    pub w: u32,
    pub h: u32,
    pub frames: u32,
    /// 每个像素的透明度（所有帧竖着排）。
    pub alpha: Vec<u8>,
}

impl Tex {
    /// 模型面的 uv（0～16，可以左右、上下颠倒）盖住的区域里有没有（全透明, 半透明）像素：
    /// 取四个值里的最小和最大（原版 `FaceBakery.computeMaterialTransparency`）。
    fn face_transparency(&self, uv: [f32; 4]) -> (bool, bool) {
        self.transparency(uv[0].min(uv[2]) / 16.0, uv[1].min(uv[3]) / 16.0, uv[0].max(uv[2]) / 16.0, uv[1].max(uv[3]) / 16.0)
    }

    /// uv 矩形里有没有（全透明, 半透明）像素。取整照原版 `SpriteContents.computeTransparency`：
    /// 下界 floor、上界 ceil，不加容差；区间是空的一个像素也不看（算不透明，`NativeImage.computeTransparency`）；
    /// 超出贴图的部分截掉（26.3 这时烘焙失败，见 vanilla-parity design.md D9）。
    fn transparency(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> (bool, bool) {
        let at = |a: f32, n: u32| (a.max(0.0) as u32).min(n);
        let (x0, y0) = (at((u0 * self.w as f32).floor(), self.w), at((v0 * self.h as f32).floor(), self.h));
        let (x1, y1) = (at((u1 * self.w as f32).ceil(), self.w), at((v1 * self.h as f32).ceil(), self.h));
        let (mut none, mut half) = (false, false);
        for f in 0..self.frames {
            for y in y0..y1 {
                for x in x0..x1 {
                    let a = self.alpha[((f * self.h + y) * self.w + x) as usize];
                    none |= a == 0;
                    half |= a != 0 && a != 255;
                }
            }
        }
        (none, half)
    }
}

/// 原版 FaceInfo 的顶点顺序：每个朝向 4 个角，各轴取 min(0) 还是 max(1)。
const CORNERS: [[[u8; 3]; 4]; 6] = [
    [[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]],
    [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]],
    [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
    [[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]],
    [[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]],
    [[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]],
];

fn default_uv(a: Vec3, b: Vec3, d: usize) -> [f32; 4] {
    let (a, b) = (a * 16.0, b * 16.0);
    match d {
        3 => [a.x, 16.0 - b.z, b.x, 16.0 - a.z],
        2 => [a.x, a.z, b.x, b.z],
        5 => [16.0 - b.x, 16.0 - b.y, 16.0 - a.x, 16.0 - a.y],
        4 => [a.x, 16.0 - b.y, b.x, 16.0 - a.y],
        1 => [a.z, 16.0 - b.y, b.z, 16.0 - a.y],
        _ => [16.0 - b.z, 16.0 - b.y, 16.0 - a.z, 16.0 - a.y],
    }
}

pub fn nearest_dir(n: Vec3) -> Option<usize> {
    if !n.is_finite() {
        return None;
    }
    // 原版的顺序：下 上 北 南 西 东，一样近时取先出现的。
    let mut best = None;
    let mut k = 0.0;
    for d in [3usize, 2, 5, 4, 1, 0] {
        let p = n.dot(Vec3::from(DIR_VEC[d].map(|v| v as f32)));
        if p > k {
            (k, best) = (p, Some(d));
        }
    }
    best
}

/// 原版 BlockMath.VANILLA_UV_TRANSFORM_LOCAL_TO_GLOBAL。
fn uv_frame(d: usize) -> Mat3 {
    use std::f32::consts::{FRAC_PI_2, PI};
    match d {
        4 => Mat3::IDENTITY,
        0 => Mat3::from_rotation_y(FRAC_PI_2),
        1 => Mat3::from_rotation_y(-FRAC_PI_2),
        5 => Mat3::from_rotation_y(PI),
        2 => Mat3::from_rotation_x(-FRAC_PI_2),
        _ => Mat3::from_rotation_x(FRAC_PI_2),
    }
}

/// 模型烘焙结果（还没和具体方块的染色、明暗设置结合）。
pub struct ModelQuad {
    pub pos: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
    pub layer: u32,
    pub dir: usize,
    pub cull: u8,
    pub tint: i32,
    /// 明暗按哪个朝向算，7 = 用真实法线。
    pub shade: u32,
    pub emit: u32,
    pub cutout: bool,
    pub translucent: bool,
    /// 元素的 from 比 to 大（里外翻过来的盒子）：原版画物品剔除背面，这种盒子只露出边缘，当描边用。
    pub inside_out: bool,
}

/// 把 90° 旋转后的坐标吸附到 1/4096 格，去掉浮点误差。
fn snap(v: f32) -> f32 {
    let r = (v * 4096.0).round() / 4096.0;
    if (r - v).abs() < 1e-4 { r } else { v }
}

pub fn bake(models: &Models, tex: &HashMap<String, Tex>, name: &str, x: i32, y: i32, uvlock: bool) -> Vec<ModelQuad> {
    let mut out = Vec::new();
    let m = Mat3::from_rotation_y(-(y as f32).to_radians()) * Mat3::from_rotation_x(-(x as f32).to_radians());
    let turned = x != 0 || y != 0;
    // 面画在哪一层：按这个面 uv 盖住的像素有没有透明的（原版 `FaceBakery.computeMaterialTransparency`），
    // 不读 render_type（26.3 和 NeoForge 都不读）
    let layer_of = |none: bool, half: bool, force: bool| (none && !half && !force, half || force);
    if let Some(quads) = models.chain(name).find_map(|m| m.quads.as_ref()) {
        free_quads(models, tex, name, quads, m, turned, &mut out);
    }
    let Some(elements) = models.chain(name).find_map(|m| m.elements.as_ref()) else { return out };
    for e in elements {
        for (d, f) in &e.faces {
            let d = *d;
            // 模组 jar 的模型：贴图键引用不到、贴图文件找不到的，用缺失贴图（26.3 照样画出来）。原版命名空间的（原版、
            // 老模块、材质包）照旧不画这个面，不改现有的画面
            let from_mod = from_mod_jar(name);
            let (tname, force) = match models.texture(name, &f.tex) {
                Some(t) => t,
                None if from_mod => (MISSING.to_string(), false),
                None => continue,
            };
            let Some(t) = tex.get(&tname).or_else(|| if from_mod { tex.get(MISSING) } else { None }) else { continue };
            // 厚度为 0 的轴上，侧边那几个面没有面积。
            let size = e.to - e.from;
            if (0..3).any(|a| DIR_VEC[d][a] == 0 && size[a].abs() < 1e-6) {
                continue;
            }
            let uv = f.uv.unwrap_or_else(|| default_uv(e.from, e.to, d));
            let (none, half) = t.face_transparency(uv);
            let uvm = (uvlock && turned).then(|| {
                let action = m * uv_frame(d);
                let side = nearest_dir(action * Vec3::Z).unwrap_or(d);
                (uv_frame(side).transpose() * action).transpose()
            });
            let mut pos = [Vec3::ZERO; 4];
            let mut tc = [[0f32; 2]; 4];
            for i in 0..4 {
                let c = CORNERS[d][i];
                let mut p = Vec3::from_array(std::array::from_fn(|a| if c[a] == 1 { e.to[a] } else { e.from[a] }));
                if let Some((o, r)) = &e.rot {
                    p = *r * (p - o) + o;
                }
                if turned {
                    p = m * (p - 0.5) + 0.5;
                }
                pos[i] = p.map(snap);
                let k = (i as u32 + f.rot) % 4;
                let mut u = (if k < 2 { uv[0] } else { uv[2] }) / 16.0;
                let mut v = (if k == 0 || k == 3 { uv[1] } else { uv[3] }) / 16.0;
                if let Some(um) = &uvm {
                    let q = *um * Vec3::new(u - 0.5, v - 0.5, 0.0);
                    (u, v) = (snap(q.x + 0.5), snap(q.y + 0.5));
                }
                tc[i] = [u * t.scale[0], v * t.scale[1]];
            }
            let face = nearest_dir((pos[1] - pos[0]).cross(pos[2] - pos[0]));
            let dir = face.unwrap_or(2);
            if e.rot.is_none() && face.is_some() {
                // recalculateWinding：转过的面把起始角换回标准位置。
                let lo = pos.iter().copied().reduce(|a, b| a.min(b)).unwrap();
                let hi = pos.iter().copied().reduce(|a, b| a.max(b)).unwrap();
                for i in 0..4 {
                    let c = CORNERS[dir][i];
                    let want = Vec3::from_array(std::array::from_fn(|a| if c[a] == 1 { hi[a] } else { lo[a] }));
                    if let Some(j) = (i..4).find(|&j| pos[j].abs_diff_eq(want, 1e-5)) {
                        pos.swap(i, j);
                        tc.swap(i, j);
                    }
                }
            }
            let (cutout, translucent) = layer_of(none, half, force);
            let cull = f.cull.map_or(NONE, |c| if turned { nearest_dir(m * Vec3::from(DIR_VEC[c].map(|v| v as f32))).unwrap_or(c) as u8 } else { c as u8 });
            out.push(ModelQuad {
                pos: pos.map(|p| p.to_array()),
                uv: tc,
                layer: t.layer,
                dir,
                cull,
                tint: f.tint,
                shade: e.shade.map_or(7, |s| s as u32),
                emit: e.emit,
                cutout,
                translucent,
                inside_out: (0..3).any(|a| e.from[a] > e.to[a]),
            });
        }
    }
    out
}

/// OBJ 烘好的任意四边形：只转方块状态的 x / y，明暗按真实法线，不剔除。
fn free_quads(models: &Models, tex: &HashMap<String, Tex>, name: &str, quads: &[FreeQuad], m: Mat3, turned: bool, out: &mut Vec<ModelQuad>) {
    for q in quads {
        let (tname, force) = match q.tex.strip_prefix('#') {
            Some(k) => match models.texture(name, k) {
                Some(t) => t,
                None => continue,
            },
            None => (q.tex.clone(), false),
        };
        let Some(t) = tex.get(&tname) else { continue };
        let pos = q.pos.map(|p| if turned { m * (p - 0.5) + 0.5 } else { p });
        let Some(dir) = nearest_dir((pos[1] - pos[0]).cross(pos[2] - pos[0])).or_else(|| nearest_dir((pos[2] - pos[0]).cross(pos[3] - pos[0]))) else { continue };
        let (u0, u1) = q.uv.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c[0]), a.1.max(c[0])));
        let (v0, v1) = q.uv.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c[1]), a.1.max(c[1])));
        let (none, half) = t.transparency(u0.clamp(0.0, 1.0), v0.clamp(0.0, 1.0), u1.clamp(0.0, 1.0), v1.clamp(0.0, 1.0));
        out.push(ModelQuad {
            pos: pos.map(|p| p.to_array()),
            uv: q.uv.map(|c| [c[0] * t.scale[0], c[1] * t.scale[1]]),
            layer: t.layer,
            dir,
            cull: NONE,
            tint: q.tint,
            shade: 7,
            emit: 0,
            cutout: none && !half && !force,
            translucent: half || force,
            inside_out: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Tex;

    /// 16×16、`frames` 帧的贴图，全不透明，`holes` 里的 (帧, x, y) 设成给的透明度。
    fn tex(frames: u32, holes: &[(u32, u32, u32, u8)]) -> Tex {
        let mut alpha = vec![255u8; (16 * 16 * frames) as usize];
        for &(f, x, y, a) in holes {
            alpha[((f * 16 + y) * 16 + x) as usize] = a;
        }
        Tex { layer: 0, scale: [1.0, 1.0], w: 16, h: 16, frames, alpha }
    }

    /// uv 不在像素边界上：下界 floor、上界 ceil，只盖住一部分的像素也算。
    #[test]
    fn transparency_floor_ceil() {
        let t = tex(1, &[(0, 2, 0, 0)]);
        assert_eq!(t.face_transparency([2.5, 0.0, 3.5, 1.0]), (true, false), "下界 2.5 取 floor 盖住第 2 列");
        let t = tex(1, &[(0, 4, 0, 0)]);
        assert_eq!(t.face_transparency([2.5, 0.0, 4.5, 1.0]), (true, false), "上界 4.5 取 ceil 盖住第 4 列");
        assert_eq!(t.face_transparency([0.0, 0.0, 4.00001, 1.0]), (true, false), "上界刚过 4 也盖住第 4 列，不加容差");
        assert_eq!(t.face_transparency([0.0, 0.0, 4.0, 1.0]), (false, false), "上界正好 4 不盖住第 4 列");
        let t = tex(1, &[(0, 0, 3, 128)]);
        assert_eq!(t.face_transparency([0.0, 2.5, 1.0, 3.5]), (false, true), "v 方向同样 floor、ceil");
    }

    /// uv 宽或高为 0、落在像素边界上：一个像素也不看，算不透明（`NativeImage.computeTransparency` 的循环不进）。
    #[test]
    fn transparency_empty_range() {
        let t = tex(1, &[(0, 0, 0, 0), (0, 4, 0, 0), (0, 15, 15, 128)]);
        assert_eq!(t.face_transparency([0.0, 0.0, 0.0, 0.0]), (false, false));
        assert_eq!(t.face_transparency([4.0, 0.0, 4.0, 16.0]), (false, false));
        assert_eq!(t.face_transparency([0.0, 16.0, 16.0, 16.0]), (false, false));
        assert_eq!(t.face_transparency([16.0, 0.0, 16.0, 16.0]), (false, false));
        assert_eq!(t.face_transparency([4.5, 0.0, 4.5, 1.0]), (true, false), "不在边界上的 0 宽：floor、ceil 盖住第 4 列");
    }

    /// uv 左右、上下颠倒时取最小和最大。
    #[test]
    fn transparency_reversed_uv() {
        let t = tex(1, &[(0, 5, 6, 0)]);
        assert_eq!(t.face_transparency([8.0, 8.0, 4.0, 4.0]), (true, false));
        assert_eq!(t.face_transparency([8.0, 4.0, 4.0, 8.0]), (true, false));
        assert_eq!(t.face_transparency([4.0, 8.0, 8.0, 4.0]), (true, false));
        assert_eq!(t.face_transparency([16.0, 16.0, 8.0, 8.0]), (false, false), "没盖住 (5,6)");
    }

    /// 动画贴图只有第二帧有半透明像素也算半透明。
    #[test]
    fn transparency_second_frame() {
        let t = tex(2, &[(1, 7, 7, 128)]);
        assert_eq!(t.face_transparency([0.0, 0.0, 16.0, 16.0]), (false, true));
        assert_eq!(t.face_transparency([6.0, 6.0, 8.0, 8.0]), (false, true));
        assert_eq!(t.face_transparency([0.0, 0.0, 4.0, 4.0]), (false, false));
    }
}
