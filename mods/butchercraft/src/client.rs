//! 画面：肉钩上挂着的、屠宰台上摆着的一步步的样子，绞肉机，动物头，身上的衣服。

use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::baked::{BakedRegistrar, StandaloneModel, WorldQuad, WorldTexture};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::render::{ItemDisplayContext, Light, PartPose, WorldGraphics};
use modapi::client::worn::{WornCtx, WornRegistrar};
use modapi::dir::*;
use modapi::{Registrar, reg};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::blocks::{K, kind};
use crate::grinder::Mill;
use crate::items::wear;
use crate::station::Station;
use crate::table::{NS, TABLE, cut, own};

// ---------------- 盒子模型 ----------------

/// 贴图偏移 u v，起点 x y z，大小 w h d，往外胀多少，镜像；后面可能还有一段 [`Net`]。
type RawCube = Vec<serde_json::Value>;

#[derive(Deserialize)]
struct RawModel {
    tex: [f32; 2],
    parts: Vec<(String, String, [f32; 3], [f32; 3], Vec<RawCube>)>,
}

#[derive(Deserialize)]
struct Raw {
    boxes: HashMap<String, RawModel>,
    /// `models/` 下单独的方块模型。
    alone: Vec<String>,
}

static RAW: LazyLock<Raw> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../tables/boxes.json")).expect("tables/boxes.json 是自己导出的"));

struct Cube {
    from: Vec3,
    size: Vec3,
    grow: Vec3,
    mirror: bool,
    /// 贴图上展开的那张网：左上角、宽高深。26.3 重画过的贴图上和盒子的大小不一样。
    uv: [f32; 2],
    net: [f32; 3],
}

struct Part {
    name: String,
    parent: Option<usize>,
    pivot: Vec3,
    /// 弧度。
    rot: Vec3,
    cubes: Vec<Cube>,
}

pub struct Boxes {
    tex: [f32; 2],
    parts: Vec<Part>,
}

static BOXES: LazyLock<HashMap<&'static str, Boxes>> = LazyLock::new(|| {
    let num = |v: &serde_json::Value| v.as_f64().expect("是个数") as f32;
    let cube = |c: &RawCube| {
        let f = |i: usize| num(&c[i]);
        let mut to = Cube {
            from: Vec3::new(f(2), f(3), f(4)),
            size: Vec3::new(f(5), f(6), f(7)),
            grow: Vec3::from(std::array::from_fn::<f32, 3, _>(|k| num(&c[8][k]))),
            mirror: c[9].as_bool().unwrap_or(false),
            uv: [f(0), f(1)],
            net: [f(5), f(6), f(7)],
        };
        if let Some(n) = c.get(10) {
            to.uv = [num(&n[0]), num(&n[1])];
            to.net = [num(&n[2]), num(&n[3]), num(&n[4])];
        }
        to
    };
    let model = |m: &'static RawModel| {
        let parts = m.parts.iter().map(|(name, parent, pivot, rot, cubes)| Part {
            name: name.clone(),
            parent: m.parts.iter().position(|p| p.0 == *parent),
            pivot: Vec3::from(*pivot),
            rot: Vec3::from(*rot),
            cubes: cubes.iter().map(cube).collect(),
        });
        Boxes { tex: m.tex, parts: parts.collect() }
    };
    RAW.boxes.iter().map(|(k, m)| (k.as_str(), model(m))).collect()
});

pub fn boxes(name: &str) -> Option<&'static Boxes> {
    BOXES.get(name)
}

/// ModelPart.translateAndRotate：平移（像素 / 16），再 rotationZYX。
fn local(pivot: Vec3, rot: Vec3) -> Mat4 {
    Mat4::from_translation(pivot / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, rot.z, rot.y, rot.x))
}

impl Boxes {
    /// 每个部件的矩阵：顶层的由 `top` 给（None = 不画，连子部件），子部件照自己的摆放挂在上面。
    fn draw(&self, g: &mut dyn WorldGraphics, texture: WorldTexture, light: Light, top: &dyn Fn(&str, Mat4) -> Option<Mat4>) {
        let mut mats: Vec<Option<Mat4>> = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            let own = local(p.pivot, p.rot);
            let m = match p.parent {
                None => top(&p.name, own),
                Some(i) => mats[i].map(|m| m * own),
            };
            mats.push(m);
            let Some(m) = m else { continue };
            for c in &p.cubes {
                for (corners, uv) in c.faces(&m, self.tex) {
                    g.face(&WorldQuad { corners, uv, texture: Some(texture), color: [1.0; 4], light: Some(light), translucent: false });
                }
            }
        }
    }
}

impl Cube {
    /// 六个面（顶点顺序和 UV 照 ModelPart.Cube 的构造函数）。
    fn faces(&self, m: &Mat4, tex: [f32; 2]) -> [([Vec3; 4], [[f32; 2]; 4]); 6] {
        let (a, b) = (self.from - self.grow, self.from + self.size + self.grow);
        let (x0, x1) = if self.mirror { (b.x, a.x) } else { (a.x, b.x) };
        let p = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z) / 16.0);
        let (v7, v, v1, v2) = (p(x0, a.y, a.z), p(x1, a.y, a.z), p(x1, b.y, a.z), p(x0, b.y, a.z));
        let (v3, v4, v5, v6) = (p(x0, a.y, b.z), p(x1, a.y, b.z), p(x1, b.y, b.z), p(x0, b.y, b.z));
        let ([u, w0], [w, h, d]) = (self.uv, self.net);
        let (f4, f5, f6, f7, f8, f9) = (u, u + d, u + d + w, u + d + w + w, u + d + w + d, u + d + w + d + w);
        let (f10, f11, f12) = (w0, w0 + d, w0 + d + h);
        // 网是 0 大小的：整个盒子取一个像素
        let dot = self.net == [0.0; 3];
        [
            ([v4, v3, v7, v], [f5, f10, f6, f11]),
            ([v1, v2, v6, v5], [f6, f11, f7, f10]),
            ([v7, v3, v6, v2], [f4, f11, f5, f12]),
            ([v, v7, v2, v1], [f5, f11, f6, f12]),
            ([v4, v, v1, v5], [f6, f11, f8, f12]),
            ([v3, v4, v5, v6], [f8, f11, f9, f12]),
        ]
        .map(|(mut q, uv)| {
            let [ua, va, ub, vb] = if dot { [u, w0, u + 1.0, w0 + 1.0] } else { uv };
            let at = |u: f32, v: f32| [u / tex[0], v / tex[1]];
            // Polygon：0 → (u2, v1)，1 → (u1, v1)，2 → (u1, v2)，3 → (u2, v2)；镜像时顶点倒序
            let mut t = [at(ub, va), at(ua, va), at(ua, vb), at(ub, vb)];
            if self.mirror {
                q.reverse();
                t.reverse();
            }
            (q, t)
        })
    }
}

// ---------------- 矩阵 ----------------

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// Direction.getRotation()：朝上的东西转到朝 `facing`。
fn aim(f: usize) -> Mat4 {
    let z = match f {
        N => 180f32,
        W => 90.0,
        E => -90.0,
        _ => 0.0,
    };
    Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_rotation_z(z.to_radians())
}

/// RenderUtil.createQuaternion（角度）。
fn turn([x, y, z]: [f32; 3]) -> Mat4 {
    let half = |a: f32| (a.to_radians() * 0.5).sin_cos();
    let ((f, g), (h, i), (j, k)) = (half(x), half(y), half(z));
    Mat4::from_quat(Quat::from_xyzw(f * i * k + g * h * j, g * h * k - f * i * j, f * h * k + g * i * j, g * i * k - f * h * j))
}

// ---------------- 方块实体 ----------------

/// MeatHookRenderer / ButcherBlockRenderer：这一步的模型，工具晃着；拿纸点过就只画肉。
fn station(g: &mut dyn WorldGraphics, models: &HashMap<&'static str, StandaloneModel>, c: &BlockEntityRenderCtx) {
    let hook = kind(c.state) == K::Hook;
    let Some(r) = c.items.first().cloned().flatten().and_then(|s| cut(hook, s.id)) else { return };
    let d = c.data::<Station>().cloned().unwrap_or_default();
    let step = &r.steps[(d.stage as usize).min(r.steps.len() - 1)];
    let time = (c.game_time as f32 + c.partial_tick) * 3.0;
    let at = c.pose * shift(0.5, if hook { -1.0 } else { 1.0 }, 0.5) * aim(facing_of(c.state)) * turn([-90.0, 0.0, 0.0]) * shift(-0.5, 0.0, -0.5);
    for s in &step.shown {
        let [loc, rot, scale] = s.2.map(|a| a.map(|f| f.at(time)));
        let off = |k: usize| s.2[k].map(|f| f.2);
        let loc = Mat4::from_translation(Vec3::from(loc) / 16.0);
        if s.0 {
            if let Some(m) = models.get(s.1.as_str()) {
                g.standalone(*m, at * loc * turn(rot) * Mat4::from_scale(Vec3::from(scale) + 1.0), c.light);
            }
        } else if !d.hidden
            && let Some(i) = s.item()
        {
            let ro = off(1);
            let m = at * Mat4::from_translation(Vec3::from(off(0))) * loc * turn(std::array::from_fn(|k| ro[k] + rot[k])) * Mat4::from_scale(Vec3::from(scale));
            g.item(&i, ItemDisplayContext::None, m, c.light);
        }
    }
}

/// GrinderRenderer：摇把跟着摇了几下转，料、刀头、肠衣按掉在地上的样子摆。
fn grinder(g: &mut dyn WorldGraphics, handle: Option<StandaloneModel>, c: &BlockEntityRenderCtx) {
    let d = c.data::<Mill>().cloned().unwrap_or_default();
    let (n, max) = (d.grinds as f32, d.max as f32);
    let dir = aim(facing_of(c.state));
    if let Some(h) = handle {
        let r = if max == 0.0 { 1.0 } else { 360.0 / (max + 1.0) };
        let m = c.pose * shift(0.5, 0.23, 0.5) * dir * turn([0.0, 0.0, 180.0]) * shift(0.0, 0.34, 0.0) * turn([0.0, n * r, 0.0]) * shift(-0.5, 0.0, -0.05);
        g.standalone(h, m, c.light);
    }
    let t = if max == 0.0 { 1.0 } else { -0.3 / max };
    let at = c.pose * shift(0.5, -1.0, 0.5) * dir * turn([-90.0, 0.0, 0.0]) * shift(-0.5, 0.0, -0.5);
    let put = [([0.5, 1.5 + n * t, 0.175], [0.0, 90.0, 0.0], 1.0), ([0.5, 1.22, 0.925], [90.0, 0.0, 0.0], 1.0), ([0.5, 1.11, 0.9 - n * t], [0.0, 90.0, 0.0], 2.1)];
    for (s, (pos, rot, z)) in c.items.iter().zip(put) {
        if let Some(s) = s {
            let m = at * Mat4::from_translation(Vec3::from(pos)) * turn(rot) * Mat4::from_scale(Vec3::new(1.0, 1.0, z));
            g.item(s, ItemDisplayContext::Ground, m, c.light);
        }
    }
}

/// 动物头 `<种类>_head` 的模型和贴图。活的用原版生物的贴图，骷髅的用模组自己的。
fn head_look(ty: &str) -> (String, String) {
    if let Some(colour) = ty.strip_prefix("rabbit_").filter(|c| *c != "skull") {
        let file = if colour == "splotched" { "white_splotched" } else { colour };
        return ("RabbitHeadModel".into(), format!("entity/rabbit/rabbit_{file}"));
    }
    let (animal, skull) = ty.strip_suffix("_skull").map_or((ty, false), |a| (a, true));
    let cap = animal[..1].to_ascii_uppercase() + &animal[1..];
    if skull {
        return (format!("{cap}SkullHeadModel"), format!("{NS}entity/{animal}"));
    }
    // 26.3 有几种气候样子的，用平常的那张
    let file = if matches!(animal, "cow" | "pig" | "chicken") { format!("{animal}_temperate") } else { animal.to_owned() };
    (format!("{cap}HeadModel"), format!("entity/{animal}/{file}"))
}

/// SkullBlockRenderer。
fn head(g: &mut dyn WorldGraphics, look: &HashMap<String, (&'static Boxes, WorldTexture)>, c: &BlockEntityRenderCtx) {
    let name = reg().block(c.state).name.trim_start_matches(NS);
    let Some((m, tex)) = look.get(name.trim_end_matches("_wall")) else { return };
    let (at, deg) = match reg().get(c.state, "rotation") {
        Some(r) => (shift(0.5, 0.0, 0.5), r.parse::<f32>().unwrap_or(0.0) * 22.5),
        None => {
            let f = facing_of(c.state);
            let d = vec(f).as_vec3() * 0.25;
            // convertToSegment(facing.getOpposite())
            let deg = match f {
                S => 180.0,
                W => 270.0,
                N => 0.0,
                _ => 90.0,
            };
            (shift(0.5 - d.x, 0.25, 0.5 - d.z), deg)
        }
    };
    let root = c.pose * at * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let yaw = f32::to_radians(deg);
    let pivot = m.parts.iter().find(|p| p.name == "head").map_or(Vec3::ZERO, |p| p.pivot);
    m.draw(g, *tex, c.light, &|part, own| Some(root * if part == "head" { local(pivot, Vec3::new(0.0, yaw, 0.0)) } else { own }));
}

// ---------------- 衣服 ----------------

/// ButcherCraftArmorItem → HumanoidArmorLayer：哪个格子露哪几块照 setPartVisibility；头套还把身子那块也画出来。
fn worn(g: &mut dyn WorldGraphics, look: &HashMap<&'static str, (usize, bool, &'static Boxes, WorldTexture)>, ctx: &WornCtx) {
    for (k, s) in ctx.armor.iter().enumerate() {
        let Some(&(slot, hood, m, tex)) = s.clone().and_then(|s| look.get(own(&s)?)).filter(|l| l.0 == k) else { continue };
        let q = ctx.model;
        m.draw(g, tex, ctx.light, &|part, _| {
            let (pose, shown): (&PartPose, bool) = match part {
                "head" | "hat" => (&q.head, slot == 3 && ctx.head),
                "body" => (&q.body, (slot == 1 || slot == 2 || hood) && ctx.body),
                "right_arm" => (&q.right_arm, slot == 2 && ctx.body),
                "left_arm" => (&q.left_arm, slot == 2 && ctx.body),
                "right_leg" => (&q.right_leg, slot <= 1 && ctx.body),
                "left_leg" => (&q.left_leg, slot <= 1 && ctx.body),
                _ => return None,
            };
            shown.then(|| ctx.pose * local(Vec3::new(pose.x, pose.y, pose.z), Vec3::new(pose.x_rot, pose.y_rot, pose.z_rot)))
        });
    }
}

pub fn register(r: &mut Registrar) {
    let models: HashMap<&'static str, StandaloneModel> = RAW.alone.iter().map(|n| (n.as_str(), r.register_standalone_model(&format!("{NS}{n}")))).collect();
    let handle = models.get("meathook/grinder_handle").copied();
    let to = models.clone();
    r.register_block_entity_renderer("butchercraft:meat_hook", move |g, c| station(g, &to, c));
    r.register_block_entity_renderer("butchercraft:butcher_block", move |g, c| station(g, &models, c));
    r.register_block_entity_renderer("butchercraft:grinder", move |g, c| grinder(g, handle, c));

    let mut heads = HashMap::new();
    for row in TABLE.blocks.iter().filter(|b| b.is("AnimalHeadBlock")) {
        let (model, tex) = head_look(row.name.trim_end_matches("_head"));
        if let Some(m) = boxes(&model) {
            heads.insert(row.name.clone(), (m, r.register_world_texture(&tex)));
        }
    }
    r.register_block_entity_renderer("butchercraft:animal_head", move |g, c| head(g, &heads, c));

    let mut clothes = HashMap::new();
    for it in &TABLE.items {
        if let Some(w) = wear(&it.name)
            && let Some(m) = boxes(&format!("BcArmor.{}", w.model))
        {
            clothes.insert(it.name.as_str(), (w.slot, w.hood, m, r.register_world_texture(&format!("{NS}models/armor/{}", w.texture))));
        }
    }
    r.register_worn_layer(move |g, ctx| worn(g, &clothes, ctx));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每种头、每件衣服的盒子模型都在表里；贴图在自带的资源里（原版生物的在官方 jar 里）。
    #[test]
    fn 头和衣服的模型贴图都有() {
        let has = |t: &str| t.strip_prefix(NS).is_none_or(|p| crate::RESOURCES.iter().any(|f| f.0 == format!("assets/butchercraft/textures/{p}.png")));
        let mut heads = 0;
        for row in TABLE.blocks.iter().filter(|b| b.is("AnimalHeadBlock")) {
            let (m, t) = head_look(row.name.trim_end_matches("_head"));
            assert!(boxes(&m).is_some(), "{} 的模型 {m} 不在表里", row.name);
            assert!(has(&t), "{} 的贴图 {t} 没有", row.name);
            heads += 1;
        }
        let mut clothes = 0;
        for w in TABLE.items.iter().filter_map(|i| wear(&i.name)) {
            assert!(boxes(&format!("BcArmor.{}", w.model)).is_some(), "{} 不在表里", w.model);
            assert!(has(&format!("{NS}models/armor/{}", w.texture)), "贴图 {} 没有", w.texture);
            clothes += 1;
        }
        assert_eq!((heads, clothes), (17, 22));
    }
}
