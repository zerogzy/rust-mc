//! 枪、配件、打印机的模型：用到才读，贴图在后台解码，传进显存后一直留着。
//! `Paint` 收集一帧里要画的东西，交给 gfx::models。

use geo::{AnimSet, Model};
use gfx::{FxDraw, FxVertex, MobInstance, ModelDraw, ModelFrame, ModelTexture, ModelUploads, ModelVertex, Rows};
use glam::{Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::data::{self, Cond, Ctx, Show};
use super::stack::Build;

pub struct Look {
    pub model: Arc<Model>,
    pub anims: Arc<AnimSet>,
    pub first: u32,
    pub texture: u32,
    /// 贴图在资源里的路径（界面里 CPU 画的时候要）。
    pub path: Option<String>,
    /// 默认姿势下每根骨头的矩阵。
    pub rest: Vec<Mat4>,
    /// 自己的方块从来不画的骨头（挂点、枪口、手、镜片）。
    pub blank: Vec<bool>,
    pub scope: Option<u16>,
    pub pip: Option<u16>,
    pub reticle: Option<u16>,
    pub arms: [Option<u16>; 2],
    pub camera: Option<u16>,
    pub eject: Option<u16>,
    /// 枪口（子弹从这出）、火光的位置。
    pub muzzles: Vec<u16>,
    pub flashes: Vec<u16>,
    /// `_cb_` 挂点：能装什么（后缀）；`_ca_`：自己用哪头装上去。
    hosts: Vec<(String, u16)>,
    plugs: Vec<(String, u16)>,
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
    match assets::extra(path).or_else(|| assets::extra(&format!("{path}.png"))) {
        Some(bytes) => rayon::spawn(move || {
            if let Ok(t) = assets::decode_png(bytes) {
                up.lock().unwrap().textures.push((id, ModelTexture { width: t.width, height: t.height, pixels: t.pixels }));
            }
        }),
        None => eprintln!("枪械：没有贴图 {path}"),
    }
    id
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

/// 玩家皮肤（开始时放进来）。
pub fn skin() -> u32 {
    texture_of("#skin", || ModelTexture { width: 1, height: 1, pixels: vec![255; 4] })
}

pub fn white() -> u32 {
    texture_of("#white", || ModelTexture { width: 1, height: 1, pixels: vec![255; 4] })
}

/// 有立体模型的物品（枪、配件、弹药……）。
pub fn solid(name: &str) -> bool {
    assets::extra(&format!("guns/geo/{name}.json")).is_some()
}

pub fn look(name: &str) -> Option<Arc<Look>> {
    if let Some(l) = SHOP.lock().unwrap().looks.get(name) {
        return l.clone();
    }
    let l = load(name).map(Arc::new);
    SHOP.lock().unwrap().looks.insert(name.to_string(), l.clone());
    l
}

/// WarBorn 的护甲、背包、望远镜：模型在 warborn/geo，动画在 warborn/anim，贴图在 warborn/textures。
pub fn warborn(geo: &str, anim: Option<&str>, tex: &str) -> Option<Arc<Look>> {
    look(&format!("warborn:{geo}|{}|{tex}", anim.unwrap_or("")))
}

fn load(name: &str) -> Option<Look> {
    if let Some(key) = name.strip_prefix("warborn:") {
        let mut it = key.split('|');
        let (geo, anim, tex) = (it.next()?, it.next()?, it.next()?);
        let model = Arc::new(Model::parse(assets::extra(&format!("warborn/geo/{geo}.json"))?).inspect_err(|e| eprintln!("WarBorn：模型 {geo} 读不了：{e}")).ok()?);
        let anims = assets::extra(&format!("warborn/anim/{anim}.json")).and_then(|j| AnimSet::parse(j, &model).ok()).unwrap_or_default();
        return Some(finish(name, model, anims, Some(format!("warborn/textures/{tex}.png"))));
    }
    let model = match Model::parse(assets::extra(&format!("guns/geo/{name}.json"))?) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            eprintln!("枪械：模型 {name} 读不了：{e}");
            return None;
        }
    };
    let set = |n: &str| assets::extra(&format!("guns/anim/{n}.json")).and_then(|j| AnimSet::parse(j, &model).ok()).unwrap_or_default();
    let mut anims = set(name);
    if let Some(g) = data::named(name).and_then(|d| d.gun.as_ref()) {
        if g.pistol {
            anims.fallback(&set("pistol"));
        }
        anims.fallback(&set("common"));
    }
    let path = match name {
        "left_arm" | "right_arm" => None,
        n if n.ends_with("_shell") => None,
        "printer" | "workstation" => Some(format!("guns/textures/block/{name}.png")),
        _ => Some(format!("guns/textures/item/{name}.png")),
    };
    Some(finish(name, model, anims, path))
}

/// 顶点传上去，算好默认姿势和特殊骨头。
fn finish(name: &str, model: Arc<Model>, anims: AnimSet, path: Option<String>) -> Look {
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
    let find = |n: &str| model.find(n).filter(|&b| model.bones[b as usize].cube.is_some());
    let list = |names: &[&str]| names.iter().filter_map(|n| find(n)).collect::<Vec<_>>();
    let ends = |prefix: &str| {
        let all = model.bones.iter().enumerate().filter(|(_, b)| b.cube.is_some());
        all.filter_map(|(i, b)| b.name.strip_prefix(prefix).map(|s| (s.to_string(), i as u16))).collect::<Vec<_>>()
    };
    const BLANK: [&str; 12] = ["leftarm", "rightarm", "reticle", "scope", "scopepip", "muzzle", "muzzle2", "muzzle3", "muzzleflash", "muzzleflash2", "muzzleflash3", "muzzleflashalt"];
    let arms = name.ends_with("_arm") || name.starts_with("warborn:");
    Look {
        blank: model.bones.iter().map(|b| !arms && (b.name.starts_with('_') || BLANK.contains(&b.name.as_str()))).collect(),
        scope: find("scope"),
        pip: find("scopepip"),
        reticle: find("reticle"),
        arms: [find("rightarm"), find("leftarm")],
        camera: model.find("_camera_"),
        eject: model.find("_shelleject_"),
        muzzles: list(&["muzzle", "muzzle2"]),
        flashes: list(&["muzzleflash", "muzzleflash2", "muzzleflash3", "muzzleflashalt"]),
        hosts: ends("_cb_"),
        plugs: ends("_ca_"),
        texture: path.as_deref().map_or(0, texture),
        path,
        anims: Arc::new(anims),
        first,
        rest,
        model,
    }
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

/// 装好配件的整件东西里的一块。
pub struct Piece<'a> {
    /// "/" 是枪自己，配件是 "//名字/名字"。
    pub path: String,
    pub look: Arc<Look>,
    pub build: &'a Build,
    /// 每根骨头 → 整件东西的模型坐标。
    pub mats: Vec<Mat4>,
    /// 默认姿势（瞄准时对准用，不跟着动作晃）。
    pub still: Mat4,
}

/// 把枪和配件拼起来。mats：枪自己每根骨头现在的矩阵。
pub fn assemble(b: &Build, look: Arc<Look>, mats: Vec<Mat4>) -> Vec<Piece<'_>> {
    fn go<'a>(out: &mut Vec<Piece<'a>>, host: usize) {
        let b = out[host].build;
        for p in &b.parts {
            let Some(l) = self::look(p.name()) else { continue };
            let h = &out[host];
            let Some((plug, slot)) = l.plugs.iter().find_map(|(s, i)| h.look.hosts.iter().find(|x| x.0 == *s).map(|x| (*i, x.1))) else { continue };
            let join = h.look.anchor(slot) * l.anchor(plug).inverse();
            let at = h.mats[slot as usize] * join;
            let base = if h.path == "/" { "/" } else { &h.path };
            let piece = Piece { path: format!("{base}/{}", p.name()), mats: l.rest.iter().map(|m| at * *m).collect(), still: h.still * join, look: l, build: p };
            out.push(piece);
            go(out, out.len() - 1);
        }
    }
    let mut out = vec![Piece { path: "/".into(), look, build: b, mats, still: Mat4::IDENTITY }];
    go(&mut out, 0);
    out
}

/// 装上去以后某个镜片骨头在整件东西里的位置（按路径排）。
pub fn bones<'a>(pieces: &'a [Piece], pick: impl Fn(&Look) -> Option<u16>) -> Vec<(&'a str, Mat4)> {
    let mut v: Vec<_> = pieces.iter().filter_map(|p| pick(&p.look).map(|b| (p.path.as_str(), p.still * p.look.anchor(b)))).collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

/// 物品摆放（ItemTransform.apply，不含最后的 −0.5）。
pub fn place(s: &Show, left: bool) -> Mat4 {
    let [r, t, k] = *s;
    let f = if left { -1.0 } else { 1.0 };
    let r = Vec3::new(r.x, r.y * f, r.z * f) * (std::f32::consts::PI / 180.0);
    Mat4::from_translation(Vec3::new(t.x * f, t.y, t.z) / 16.0) * Mat4::from_quat(glam::Quat::from_euler(glam::EulerRot::XYZ, r.x, r.y, r.z)) * Mat4::from_scale(k)
}

/// GeoItemRenderer：物品坐标 → 模型坐标。
pub const CENTER: Vec3 = Vec3::new(0.5, 0.51, 0.5);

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

    /// 整件东西：枪 + 配件 + 会发亮的零件。hot：路径是这些的标成绿的。
    pub fn whole(&mut self, layer: Layer, pieces: &[Piece], c: &Ctx, root: &Mat4, light: [f32; 2], hot: Option<&dyn Fn(&str) -> bool>) {
        let skin = pieces[0].build.skin().map(texture);
        for p in pieces {
            let hidden = hidden(p, c);
            let mut show: Vec<bool> = hidden.iter().zip(&p.look.blank).map(|(h, b)| !h && !b).collect();
            let tex = if p.path == "/" { skin.unwrap_or(p.look.texture) } else { p.look.texture };
            let hot = hot.is_some_and(|f| f(&p.path));
            let tint = if hot { [0.0, 1.0, 0.0, 0.0] } else { [1.0, 1.0, 1.0, 0.0] };
            let glows = p.build.def().gun.as_ref().map_or(&[][..], |g| &g.glows);
            if layer != Layer::Shadow && glows.iter().any(|g| g.texture.is_none()) {
                // 发亮的骨头连同孩子单独画一遍，不受光照
                let mut on = vec![false; show.len()];
                for (i, b) in p.look.model.bones.iter().enumerate() {
                    on[i] = glows.iter().any(|g| g.texture.is_none() && g.bone == b.name) || b.parent.is_some_and(|q| on[q as usize]);
                }
                let lit: Vec<bool> = show.iter().zip(&on).map(|(a, b)| *a && *b).collect();
                if lit.contains(&true) {
                    self.piece(layer, &p.look, tex, root, &p.mats, &lit, [1.0, 1.0], tint, true);
                    show.iter_mut().zip(on).for_each(|(a, b)| *a &= !b);
                }
            }
            self.piece(layer, &p.look, tex, root, &p.mats, &show, light, tint, hot);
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

/// 藏起来的骨头（连同孩子）。
pub fn hidden(p: &Piece, c: &Ctx) -> Vec<bool> {
    let parts = &p.build.def().feats.parts;
    let c = Ctx { item: p.build, ..*c };
    let mut v = vec![false; p.look.model.bones.len()];
    for (i, b) in p.look.model.bones.iter().enumerate() {
        v[i] = b.parent.is_some_and(|q| v[q as usize]) || parts.get(&b.name).is_some_and(|w: &Cond| !w.test(&c));
    }
    v
}

pub fn vert(pos: Vec4, uv: [f32; 2], color: [f32; 4], depth: bool) -> FxVertex {
    FxVertex { pos: pos.to_array(), uv: [uv[0], uv[1], 0.0, 0.0], color, flags: depth as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每把枪和配件的模型都读得出来，贴图都在，配件都装得上去。
    #[test]
    fn everything_has_a_model() {
        let mut lost = Vec::new();
        for d in &data::data().defs {
            let solid = solid(&d.name);
            if d.gun.is_none() && d.part.is_none() && !solid {
                continue;
            }
            let Some(l) = look(&d.name) else {
                lost.push(format!("{}：没有模型", d.name));
                continue;
            };
            assert!(assets::extra(&format!("guns/textures/item/{}.png", d.name)).is_some(), "{} 没有贴图", d.name);
            let Some(g) = &d.gun else { continue };
            for want in ["animation.model.fire", "animation.model.draw"] {
                assert!(l.anims.get(want).is_some() || d.feats.modes.iter().all(|m| m.fire_clips.iter().all(|c| c.name != want)), "{} 没有 {want}", d.name);
            }
            for s in &g.steps {
                if l.anims.get(&s.clip).is_none() {
                    lost.push(format!("{}：没有动作 {}", d.name, s.clip));
                }
            }
            let b = super::super::stack::fresh(d.id);
            let n = b.walk().len();
            let pieces = assemble(&b, l.clone(), l.rest.clone());
            if pieces.len() != n + 1 {
                lost.push(format!("{}：{} 件配件只装上 {}", d.name, n, pieces.len() - 1));
            }
            if b.can_aim() && bones(&pieces, |l| l.scope).is_empty() && bones(&pieces, |l| l.pip).is_empty() {
                lost.push(format!("{}：没有瞄准点", d.name));
            }
        }
        println!("{}", lost.join("\n"));
    }
}
