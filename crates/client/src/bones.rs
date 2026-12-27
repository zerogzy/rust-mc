//! 骨骼模型：枪、打印机和模组的 GeckoLib 模型都用它。用到才读，贴图在后台解码，传进显存后一直留着。
//! `Paint` 收集一帧里要画的东西，交给 gfx::models。

use geo::{AnimSet, Model};
use gfx::{FxDraw, FxVertex, MobInstance, ModelDraw, ModelFrame, ModelTexture, ModelUploads, ModelVertex, Rows};
use glam::{Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

pub struct Look {
    pub model: Arc<Model>,
    pub anims: Arc<AnimSet>,
    pub first: u32,
    pub texture: u32,
    /// 贴图在资源里的路径（界面里 CPU 画的时候要）。
    pub path: Option<String>,
    /// 默认姿势下每根骨头的矩阵。
    pub rest: Vec<Mat4>,
}

#[derive(Default)]
struct Shop {
    looks: HashMap<String, Option<Arc<Look>>>,
    textures: HashMap<String, u32>,
    quads: u32,
    uploads: Arc<Mutex<ModelUploads>>,
}

static SHOP: LazyLock<Mutex<Shop>> = LazyLock::new(Default::default);

pub fn uploads() -> Arc<Mutex<ModelUploads>> {
    SHOP.lock().unwrap().uploads.clone()
}

/// 贴图编号。第一次问的时候开始在后台解码，好了之前画出来是空的。
pub fn texture(path: &str) -> u32 {
    let mut s = SHOP.lock().unwrap();
    if let Some(&i) = s.textures.get(path) {
        return i;
    }
    let id = s.textures.len() as u32;
    s.textures.insert(path.to_string(), id);
    let up = s.uploads.clone();
    drop(s);
    match file(path).or_else(|| file(&format!("{path}.png"))) {
        Some(bytes) => rayon::spawn(move || {
            if let Ok(t) = assets::decode_png(&bytes) {
                up.lock().unwrap().textures.push((id, ModelTexture { width: t.width, height: t.height, pixels: t.pixels }));
            }
        }),
        None => eprintln!("骨骼模型：没有贴图 {path}"),
    }
    id
}

/// 模型的贴图文件：`<命名空间>:<路径>` 从模组的资源里读，别的从叠加包里读。
pub fn file(path: &str) -> Option<std::borrow::Cow<'static, [u8]>> {
    match path.split_once(':') {
        Some((ns, p)) => modjar::get().read(ns, &format!("assets/{ns}/{p}")).map(Into::into),
        None => assets::extra(path).map(Into::into),
    }
}

/// 模组的 GeckoLib 模型（mod-geo-models）。
pub fn modded(m: &modapi::client::geo_model::GeoModel) -> Option<Arc<Look>> {
    let name = m.name();
    if let Some(l) = SHOP.lock().unwrap().looks.get(&name) {
        return l.clone();
    }
    let l = m.data().map(|d| Arc::new(finish(d.model.clone(), d.anims.clone(), Some(m.texture().to_owned()))));
    SHOP.lock().unwrap().looks.insert(name, l.clone());
    l
}

/// 已经在内存里的贴图（玩家皮肤、纯白）。
pub fn texture_of(name: &str, make: impl FnOnce() -> ModelTexture) -> u32 {
    let mut s = SHOP.lock().unwrap();
    if let Some(&i) = s.textures.get(name) {
        return i;
    }
    let id = s.textures.len() as u32;
    s.textures.insert(name.to_string(), id);
    s.uploads.lock().unwrap().textures.push((id, make()));
    id
}

/// 模组画手用的皮肤，[`set_skin`] 换。
static SKIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// 换自己的皮肤。放进来的贴图不能改，一张皮肤占一个编号，`name` 区分它们。
pub fn set_skin(name: &str, make: impl FnOnce() -> ModelTexture) {
    SKIN.store(texture_of(&format!("#skin:{name}"), make), std::sync::atomic::Ordering::Relaxed);
}

/// 自己的皮肤。
pub fn skin() -> u32 {
    match SKIN.load(std::sync::atomic::Ordering::Relaxed) {
        u32::MAX => white(),
        id => id,
    }
}

pub fn white() -> u32 {
    texture_of("#white", || ModelTexture { width: 1, height: 1, pixels: vec![255; 4] })
}

/// 顶点传上去，算好默认姿势。
pub fn finish(model: Arc<Model>, anims: Arc<AnimSet>, path: Option<String>) -> Look {
    let mut first = 0;
    {
        let mut s = SHOP.lock().unwrap();
        std::mem::swap(&mut first, &mut s.quads);
        s.quads = first + model.vertices.len() as u32 / 4;
        let mut bone = vec![0u8; model.vertices.len()];
        for (i, b) in model.bones.iter().enumerate() {
            bone[b.first as usize * 4..(b.first + b.quads) as usize * 4].fill(i as u8);
        }
        let i8s = |n: Vec3| n.to_array().map(|v| (v * 127.0).round() as i8);
        let verts = model.vertices.iter().zip(bone).map(|(v, bone)| ModelVertex { pos: (v.pos * 16.0).to_array(), uv: v.uv, normal: i8s(v.normal), bone });
        s.uploads.lock().unwrap().vertices.extend(verts);
    }
    let mut rest = Vec::new();
    for b in &model.bones {
        let m = geo::Pose::rest(b.rot).matrix(b.pivot);
        rest.push(b.parent.map_or(m, |p| rest[p as usize] * m));
    }
    Look { texture: path.as_deref().map_or(0, texture), path, anims, first, rest, model }
}

impl Look {
    fn cube(&self, b: u16) -> &geo::Cube {
        self.model.bones[b as usize].cube.as_ref().unwrap()
    }
    /// 一根骨头第一块方块的挂点矩阵（还没乘骨头自己的姿势）。
    pub fn anchor(&self, b: u16) -> Mat4 {
        self.cube(b).anchor()
    }
    pub fn corner(&self, b: u16) -> Vec3 {
        self.cube(b).corner()
    }
    pub fn center(&self, b: u16) -> Vec3 {
        self.cube(b).center()
    }
    /// 骨头 b 的第一块方块按自己的轴转好以后（顶点还是绝对坐标）。
    pub fn turn(&self, b: u16) -> Mat4 {
        self.cube(b).turn
    }
    pub fn south(&self, b: u16) -> [Vec3; 4] {
        self.cube(b).south()
    }
    /// 枪口位姿：方块转好、挪到骨头的轴上。
    pub fn muzzle(&self, b: u16) -> Mat4 {
        self.turn(b) * Mat4::from_translation(self.model.bones[b as usize].pivot / 16.0)
    }
}

fn rows(m: &Mat4) -> Rows {
    let t = m.transpose().to_cols_array_2d();
    [t[0], t[1], t[2]]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    World,
    Hands,
    Shadow,
    Panel,
}

/// 一帧里要画的。
#[derive(Default)]
pub struct Paint {
    pub f: ModelFrame,
}

impl Paint {
    /// 画一块。root：整件东西 → 画的坐标（世界里是相对相机，界面里随便）。
    #[allow(clippy::too_many_arguments)]
    pub fn piece(&mut self, layer: Layer, look: &Look, texture: u32, root: &Mat4, mats: &[Mat4], show: &[bool], light: [f32; 2], tint: [f32; 4], glow: bool) {
        let first = self.f.bones.len() as u32;
        self.f.bones.extend(mats.iter().zip(show).map(|(m, s)| if *s { rows(m) } else { [[0.0; 4]; 3] }));
        let instance = self.f.instances.len() as u32;
        self.f.instances.push(MobInstance { root: rows(root), uv: [0.0; 2], light, tint, info: [first, glow as u32, 0, 0] });
        let d = ModelDraw { texture, first_quad: look.first, quads: look.model.vertices.len() as u32 / 4, instance };
        match layer {
            Layer::World => self.f.world.push(d),
            Layer::Hands => self.f.hands.push(d),
            Layer::Shadow => self.f.casters.push(d),
            Layer::Panel => self.f.panel.push(d),
        }
    }

    /// 从第 first 件开始，手上画的东西都在镜片那里开个洞。矩阵：画的坐标 → 镜片坐标。
    pub fn hole(&mut self, first: usize, near: Mat4, far: Mat4, round: bool) {
        let at = self.f.bones.len() as u32 + 1;
        self.f.bones.extend([rows(&near), rows(&far)]);
        for i in &mut self.f.instances[first..] {
            (i.info[2], i.info[3]) = (at, round as u32);
        }
    }

    /// 一串四边形特效：已经投影好的顶点。
    pub fn fx(&mut self, texture: u32, mask: Option<u32>, add: bool, quads: &[FxVertex]) {
        let d = FxDraw { texture, mask: mask.unwrap_or(texture), add, first_quad: self.f.fx_vertices.len() as u32 / 4, quads: quads.len() as u32 / 4 };
        self.f.fx_vertices.extend_from_slice(quads);
        if let Some(l) = self.f.fx.last_mut()
            && l.texture == d.texture
            && l.mask == d.mask
            && l.add == d.add
        {
            l.quads += d.quads;
            return;
        }
        self.f.fx.push(d);
    }

    /// 界面底图（在模型下面）。
    pub fn back(&mut self, texture: u32, add: bool, quads: &[FxVertex]) {
        let d = FxDraw { texture, mask: texture, add, first_quad: self.f.fx_vertices.len() as u32 / 4, quads: quads.len() as u32 / 4 };
        self.f.fx_vertices.extend_from_slice(quads);
        self.f.panel_back.push(d);
    }
}

pub fn vert(pos: Vec4, uv: [f32; 2], color: [f32; 4], depth: bool) -> FxVertex {
    FxVertex { pos: pos.to_array(), uv: [uv[0], uv[1], 0.0, 0.0], color, flags: depth as u32 }
}
