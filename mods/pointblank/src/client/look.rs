//! 枪、配件、打印机的模型：用到才读。这里是枪自己的骨头和拼装，画交给 [`ModelCanvas`]。

use crate::file;
use crate::geo::{AnimSet, Cube, GeoModel, Model, Pose};
use modapi::client::models::{Light, ModelCanvas, ModelDraw, QuadVertex};
pub use modapi::client::models::{ModelLayer as Layer, ModelTexture as Texture};
use modapi::{Mat4, Vec3};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::data::{self, Cond, Ctx, Show};
use crate::stack::Build;

pub struct Look {
    geo: GeoModel,
    pub model: Arc<Model>,
    pub anims: Arc<AnimSet>,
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

impl Look {
    fn cube(&self, b: u16) -> &Cube {
        self.model.bones[b as usize].cube.as_ref().expect("挑出来的骨头都有方块")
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

/// 按路径的一张贴图：`pointblank:textures/…png`。
pub fn texture(path: &str) -> Texture<'_> {
    Texture::Path(path)
}

pub fn skin() -> Texture<'static> {
    Texture::Skin
}

pub fn white() -> Texture<'static> {
    Texture::White
}

pub fn vert(pos: glam::Vec4, uv: [f32; 2], color: [f32; 4], depth: bool) -> QuadVertex {
    QuadVertex { pos: pos.to_array(), uv: [uv[0], uv[1], 0.0, 0.0], color, flags: depth as u32 }
}

/// 画板，加上按 [`Look`] 画。
pub struct Paint<'a>(pub &'a mut dyn ModelCanvas);

impl Paint<'_> {
    /// 画一块。root：整件东西 → 画的坐标（世界里是相对相机，界面里是界面像素）。
    #[allow(clippy::too_many_arguments)]
    pub fn piece(&mut self, layer: Layer, look: &Look, texture: Texture, root: &Mat4, mats: &[Mat4], show: &[bool], light: Light, tint: [f32; 4], glow: bool) {
        self.0.model(&ModelDraw { layer, model: &look.geo, texture, root: *root, bones: mats, shown: show, light, tint, glow });
    }

    pub fn mark(&self) -> usize {
        self.0.mark()
    }

    /// 从第 first 件开始，手上画的东西都在镜片那里开个洞。矩阵：画的坐标 → 镜片坐标。
    pub fn hole(&mut self, first: usize, near: Mat4, far: Mat4, round: bool) {
        self.0.hole(first, near, far, round);
    }

    /// 一串四边形特效：已经投影好的顶点。
    pub fn fx(&mut self, texture: Texture, mask: Option<&str>, add: bool, quads: &[QuadVertex]) {
        self.0.quads(texture, mask, add, quads);
    }

    /// 界面底图（在模型下面）。
    pub fn back(&mut self, texture: Texture, add: bool, quads: &[QuadVertex]) {
        self.0.back(texture, add, quads);
    }
}

static LOOKS: LazyLock<Mutex<HashMap<String, Option<Arc<Look>>>>> = LazyLock::new(Default::default);

/// 有立体模型的物品（枪、配件、弹药……）。
pub fn solid(name: &str) -> bool {
    file(&format!("assets/pointblank/geo/{name}.json")).is_some()
}

pub fn look(name: &str) -> Option<Arc<Look>> {
    if let Some(l) = LOOKS.lock().unwrap().get(name) {
        return l.clone();
    }
    let l = load(name).map(Arc::new);
    LOOKS.lock().unwrap().insert(name.to_string(), l.clone());
    l
}

fn load(name: &str) -> Option<Look> {
    if !solid(name) {
        return None;
    }
    let dir = if matches!(name, "printer" | "workstation") { "block" } else { "item" };
    let geo = GeoModel::new(&format!("pointblank:geo/{name}.json"), None, &format!("pointblank:textures/{dir}/{name}.png"));
    let model = geo.data()?.model.clone();
    let set = |n: &str| file(&format!("assets/pointblank/animations/{n}.json")).and_then(|j| AnimSet::parse(j, &model).ok()).unwrap_or_default();
    let mut anims = set(name);
    if let Some(g) = data::named(name).and_then(|d| d.gun.as_ref()) {
        if g.pistol {
            anims.fallback(&set("pistol"));
        }
        anims.fallback(&set("common"));
    }
    Some(finish(name, geo, model, Arc::new(anims)))
}

/// 特殊的骨头。
fn finish(name: &str, geo: GeoModel, model: Arc<Model>, anims: Arc<AnimSet>) -> Look {
    let mut rest: Vec<Mat4> = Vec::new();
    for b in &model.bones {
        let m = Pose::rest(b.rot).matrix(b.pivot);
        rest.push(b.parent.map_or(m, |p| rest[p as usize] * m));
    }
    let find = |n: &str| model.find(n).filter(|&b| model.bones[b as usize].cube.is_some());
    let list = |names: &[&str]| names.iter().filter_map(|n| find(n)).collect::<Vec<_>>();
    let ends = |prefix: &str| {
        let all = model.bones.iter().enumerate().filter(|(_, b)| b.cube.is_some());
        all.filter_map(|(i, b)| b.name.strip_prefix(prefix).map(|s| (s.to_string(), i as u16))).collect::<Vec<_>>()
    };
    const BLANK: [&str; 12] = ["leftarm", "rightarm", "reticle", "scope", "scopepip", "muzzle", "muzzle2", "muzzle3", "muzzleflash", "muzzleflash2", "muzzleflash3", "muzzleflashalt"];
    let arms = name.ends_with("_arm");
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
        geo,
        anims,
        rest,
        model,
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

/// 整件东西：枪 + 配件 + 会发亮的零件。hot：路径是这些的标成绿的。
#[allow(clippy::too_many_arguments)]
pub fn whole(paint: &mut Paint, layer: Layer, pieces: &[Piece], c: &Ctx, root: &Mat4, light: Light, hot: Option<&dyn Fn(&str) -> bool>) {
    let skin = pieces[0].build.skin().map(texture);
    for p in pieces {
        let hidden = hidden(p, c);
        let mut show: Vec<bool> = hidden.iter().zip(&p.look.blank).map(|(h, b)| !h && !b).collect();
        let tex = if p.path == "/" { skin.unwrap_or(Texture::Own) } else { Texture::Own };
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
                paint.piece(layer, &p.look, tex, root, &p.mats, &lit, [1.0, 1.0], tint, true);
                show.iter_mut().zip(on).for_each(|(a, b)| *a &= !b);
            }
        }
        paint.piece(layer, &p.look, tex, root, &p.mats, &show, light, tint, hot);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 每把枪和配件的模型都读得出来，贴图都在，配件都装得上去。
    #[test]
    fn everything_has_a_model() {
        crate::testkit::install();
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
            assert!(file(&format!("assets/pointblank/textures/item/{}.png", d.name)).is_some(), "{} 没有贴图", d.name);
            let Some(g) = &d.gun else { continue };
            for want in ["animation.model.fire", "animation.model.draw"] {
                assert!(l.anims.get(want).is_some() || d.feats.modes.iter().all(|m| m.fire_clips.iter().all(|c| c.name != want)), "{} 没有 {want}", d.name);
            }
            for s in &g.steps {
                if l.anims.get(&s.clip).is_none() {
                    lost.push(format!("{}：没有动作 {}", d.name, s.clip));
                }
            }
            let b = crate::stack::fresh(d.id);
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
