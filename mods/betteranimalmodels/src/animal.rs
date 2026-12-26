//! 渲染器和动作。
//!
//! 照抄 Better Animal Models 1.21.1 client/model/ModelNew{Cow,Pig,Sheep,Chicken,Wolf,Fox,Cat}.java 的 `setupAnim`、`prepareMobModel`
//! 改动：
//! - 动物只有引擎里有的状态：狼甩水、淋湿变暗，狐狸扎进雪里没做。
//! - 牛、猪、羊吃食槽里的草料时低头（农夫琐事2 的 `CowEatingRenderState`），鸡啄地（Better Animals Plus）。

use crate::layer;
use crate::model::{Rotations, source};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, LayerSubmit, LivingEntityRenderState, dye_color};
use modapi::client::model::{ModelPart, mth_cos};
use modapi::{Identifier, Kind, Mat4, Mob, Vec3, mob_flag as flag};
use std::collections::HashMap;
use std::f32::consts::PI;

type State = LivingEntityRenderState;

fn rad(d: f32) -> f32 {
    d.to_radians()
}

/// 放在渲染状态 `data` 里的：动作、选贴图、外加的层要看的实体字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimalState {
    pub flags: u32,
    pub variant: u8,
    pub color: u8,
    /// 有仇人（狼）。
    pub angry: bool,
    /// 低头吃草还剩几刻（`getEatAnimationTick`）。
    pub eat: u8,
    /// 吃食槽里的草料还剩几刻（带小数），没在吃是 0。
    pub feed: f32,
    /// 啄地的倒数。
    pub peck: f32,
    /// 翅膀张开的角度（`Chicken` 的 `(sin(flap) + 1) * flapSpeed`）。
    pub flap: f32,
    /// 少了几成血。
    pub hurt: f32,
    /// 在鸡笼里：这个模型比原版的高，不缩小会顶穿笼子。
    pub caged: bool,
}

impl AnimalState {
    fn has(&self, f: u32) -> bool {
        self.flags & f != 0
    }
}

fn own(s: &State) -> AnimalState {
    s.data.get::<AnimalState>().copied().unwrap_or_default()
}

fn extract(m: &Mob, pt: f32) -> AnimalState {
    let mix = |a: f32, b: f32| a + (b - a) * pt;
    AnimalState {
        flags: m.flags,
        variant: m.variant,
        color: m.color,
        angry: m.target != 0,
        eat: m.eat.max(if m.kind == Kind::Sheep { m.care.anim } else { 0 }),
        feed: (m.care.anim as f32 - pt).max(0.0),
        peck: m.peck as f32,
        flap: (mix(m.flap_o, m.flap).sin() + 1.0) * mix(m.spread_o, m.spread),
        hurt: (m.max_hp() - m.health) / m.max_hp(),
        caged: m.kind == Kind::Chicken && m.stand > 0.0,
    }
}

/// 一种动物的零件树，零件按名字直接找得到。
pub struct Model {
    root: ModelPart,
    kind: Kind,
    /// 零件名 → 从根往下每层是第几个孩子。
    at: HashMap<String, Vec<usize>>,
    poses: &'static [(&'static str, Rotations)],
}

fn index(p: &ModelPart, path: &mut Vec<usize>, out: &mut HashMap<String, Vec<usize>>) {
    for (i, (name, c)) in p.children().iter().enumerate() {
        path.push(i);
        out.insert(name.clone(), path.clone());
        index(c, path, out);
        path.pop();
    }
}

impl Model {
    fn new(kind: Kind, name: &str, root: ModelPart) -> Self {
        let mut at = HashMap::new();
        index(&root, &mut Vec::new(), &mut at);
        Self { root, kind, at, poses: &source(name).poses }
    }

    fn part(&mut self, name: &str) -> &mut ModelPart {
        let path = self.at.get(name).unwrap_or_else(|| panic!("模型里没有零件 {name}"));
        path.iter().fold(&mut self.root, |p, &i| &mut p.children_mut()[i].1)
    }

    /// 换上一套姿势（一串 `setRotateAngle`）。
    fn preset(&mut self, name: &str) {
        let poses = self.poses;
        for (part, [x, y, z]) in &poses.iter().find(|p| p.0 == name).expect("models.txt 里应有这套姿势").1 {
            let p = self.part(part);
            (p.x_rot, p.y_rot, p.z_rot) = (*x, *y, *z);
        }
    }

    /// `Model.headPitch`、`Model.headYaw`。
    fn head(&mut self, name: &str, pitch: f32, yaw: f32) {
        let p = self.part(name);
        p.x_rot += pitch;
        p.y_rot += yaw;
    }

    /// `Model.quadriped(lLeg, lArm, rLeg, rArm, …)`：四条腿交替。
    fn quadruped(&mut self, [ll, la, rl, ra]: [&str; 4], s: f32, a: f32) {
        self.part(la).x_rot += mth_cos(s) * a;
        self.part(ra).x_rot += mth_cos(s + PI) * a;
        self.part(rl).x_rot += mth_cos(s) * a;
        self.part(ll).x_rot += mth_cos(s + PI) * a;
    }

    /// 狐狸走、猫跑：前后腿各一对，错开一点。
    fn gallop(&mut self, [ll, la, rl, ra]: [&str; 4], s: f32, a: f32) {
        self.part(ll).x_rot += mth_cos(s) * a;
        self.part(rl).x_rot += mth_cos(s + 0.3) * a;
        self.part(la).x_rot += mth_cos(s + PI + 0.3) * a;
        self.part(ra).x_rot += mth_cos(s + PI) * a;
    }
}

const LEGS: [&str; 4] = ["lLeg01", "lArm01", "rLeg01", "rArm01"];
const HIND: [&str; 4] = ["lHindLeg01", "lForeleg01", "rHindLeg01", "rForeleg01"];
const FOX: [&str; 4] = ["lHindLeg01", "lArm01", "rHindLeg01", "rArm01"];
/// 羊剪了毛不画的零件（`ModelNewSheep.renderToBuffer`）。
const WOOL: [&str; 11] =
    ["woolHead01", "woolBody", "woolNeck", "woolRear", "woolFront", "lHindlegWool", "rHindlegWool", "lForelegWool", "lForelegWool02", "rForelegWool", "lForelegWool3"];

impl EntityModel for Model {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }

    fn setup_anim(&mut self, state: &State) {
        let v = own(state);
        let (s, a) = (state.walk_animation_pos, state.walk_animation_speed);
        let (yaw, pitch) = (rad(state.y_rot.clamp(-85.0, 85.0)), rad(state.x_rot));
        let (sit, tame) = (v.has(flag::SIT), v.has(flag::TAME));
        match self.kind {
            Kind::Cow | Kind::Pig => {
                let cow = self.kind == Kind::Cow;
                self.quadruped(LEGS, s * 0.8665, a * if cow { 0.7 } else { 0.9 });
                // 吃东西：头低下去一上一下，起落各 10 刻
                let k = (v.feed / 10.0).min((40.0 - v.feed) / 10.0).clamp(0.0, 1.0);
                let t = state.age_in_ticks;
                self.part("head").x_rot += pitch + (0.8 + (t * 1.2).sin() * 0.08 - pitch) * k;
                self.part("head").y += (1.5 + (t * 0.6).sin() * 0.15) * k * if state.is_baby { 0.5 } else { 1.0 };
                self.part(if cow { "neck" } else { "head" }).y_rot += yaw;
            }
            Kind::Sheep => {
                self.part("neck").y_rot += yaw;
                self.quadruped(HIND, s * 0.8665, a * 0.9);
                if v.eat > 0 {
                    self.part("neck").x_rot = rad(40.0);
                    self.part("head").x_rot = rad(-65.0) + 0.9599;
                    self.part("jawLower").x_rot = rad(v.eat as f32 % 20.0) + 0.1;
                } else {
                    self.part("neck").x_rot = -0.9599;
                    self.part("head").x_rot = 0.9599 + pitch;
                    self.part("jawLower").x_rot = 0.0;
                }
                let sheared = v.has(flag::SHEARED);
                self.part("tail").visible = !sheared && !state.is_baby;
                for w in WOOL {
                    self.part(w).visible = !sheared;
                }
            }
            Kind::Chicken => {
                let dip = if v.peck <= 60.0 && v.peck > 0.0 { rad(v.peck % (60.0 / v.peck)) * 6.0 } else { 0.0 };
                let head = self.part("head");
                (head.x_rot, head.z_rot) = (pitch + dip, yaw * 0.25);
                self.part("neck01").z_rot = yaw * 0.5;
                self.part("rLeg").x_rot += mth_cos(s * 0.6662) * a * 1.5;
                self.part("lLeg").x_rot += mth_cos(s * 0.6662 + PI) * a * 1.5;
                self.part("lWing").z_rot = -v.flap;
                self.part("rWing").z_rot = v.flap;
            }
            Kind::Wolf => {
                if sit {
                    self.preset("sit");
                } else {
                    self.quadruped(HIND, s * 0.8665, a * 0.9);
                }
                self.head("head", pitch, yaw);
                // Wolf.getTailAngle；驯服了的再减 0.4
                let tail = if v.angry && !tame {
                    1.5393804
                } else if tame {
                    (0.55 - v.hurt * 0.4) * PI - 0.4
                } else {
                    PI / 5.0
                };
                let p = self.part("tail01");
                p.x_rot = 0.698_131_7 + tail;
                p.y_rot = if tame { mth_cos(s * 0.6662) * 1.4 * a } else { 0.0 };
            }
            Kind::Fox => {
                if v.has(flag::SLEEP) {
                    self.preset("sleep");
                    let p = self.part("head");
                    (p.x_rot, p.z_rot) = (0.0, mth_cos(state.age_in_ticks * 0.027) / 22.0);
                    return;
                }
                self.gallop(FOX, s * 0.6662, a);
                if v.has(flag::CROUCH) {
                    self.part("body").y += 1.0;
                    for n in FOX {
                        self.part(n).y -= 1.0;
                    }
                } else {
                    let p = self.part("head");
                    (p.x_rot, p.y_rot) = (pitch, yaw);
                }
                if sit {
                    self.preset("sit");
                    self.part("head").x_rot -= rad(20.0);
                }
            }
            _ => {
                if v.has(flag::LIE) {
                    self.preset("lie");
                    return;
                }
                if sit {
                    self.preset("sit");
                    return;
                }
                let run = v.has(flag::RUN);
                if run {
                    self.gallop(LEGS, s * 0.6662, a);
                } else {
                    self.quadruped(LEGS, s * 0.6662, a);
                }
                self.head("head", pitch, yaw);
                self.part("tail01").x_rot += PI / if run { 10.0 } else { 4.0 } * mth_cos(s) * a;
            }
        }
    }
}

const CATS: [&str; 11] = ["tabby", "black", "red", "siamese", "british_shorthair", "calico", "persian", "ragdoll", "white", "jellie", "all_black"];

fn skin(name: &str) -> Identifier {
    Identifier::of("betteranimalmodels", &format!("textures/entity/{name}.png")).expect("名字都合法")
}

/// 一种动物的渲染器：成体、幼体是同一个模型，幼体整只缩小。
pub struct Animal {
    kind: Kind,
    model: Model,
}

impl Animal {
    pub fn new(kind: Kind, name: &str, ctx: &mut EntityRendererContext) -> Result<Self, String> {
        Ok(Self { kind, model: Model::new(kind, name, ctx.bake_layer(&layer(name))?) })
    }
}

impl EntityRenderer for Animal {
    fn textures(&self) -> Vec<Identifier> {
        let names: &[&str] = match self.kind {
            Kind::Cow => &["cow"],
            Kind::Pig => &["pig"],
            Kind::Chicken => &["chicken"],
            Kind::Sheep => &["sheep", "lamb", "sheep_fur"],
            Kind::Wolf => &["wolf", "wolf_tame", "wolf_angry", "wolf_tame_collar"],
            Kind::Fox => &["fox", "fox_sleep", "snow_fox", "snow_fox_sleep"],
            _ => return CATS.iter().chain(&["collar"]).map(|c| skin(&format!("cat_{c}"))).collect(),
        };
        names.iter().map(|n| skin(n)).collect()
    }

    fn extract_render_state(&mut self, mob: &Mob, state: &mut State, pt: f32) {
        state.data.set(extract(mob, pt));
    }

    fn get_texture_location(&self, state: &State) -> Identifier {
        let v = own(state);
        skin(match self.kind {
            Kind::Cow => "cow",
            Kind::Pig => "pig",
            Kind::Chicken => "chicken",
            Kind::Sheep => if state.is_baby { "lamb" } else { "sheep" },
            Kind::Wolf => if v.has(flag::TAME) { "wolf_tame" } else if v.angry { "wolf_angry" } else { "wolf" },
            Kind::Fox => match (v.variant == 1, v.has(flag::SLEEP)) {
                (false, false) => "fox",
                (false, true) => "fox_sleep",
                (true, false) => "snow_fox",
                (true, true) => "snow_fox_sleep",
            },
            _ => return skin(&format!("cat_{}", CATS[v.variant as usize % CATS.len()])),
        })
    }

    fn model(&mut self, _: &State) -> &mut dyn EntityModel {
        &mut self.model
    }

    fn shadow_radius(&self) -> f32 {
        match self.kind {
            Kind::Cow | Kind::Pig | Kind::Sheep => 0.7,
            Kind::Chicken => 0.3,
            Kind::Wolf => 0.5,
            _ => 0.4,
        }
    }

    fn submit_layers(&mut self, state: &State, submit: &mut LayerSubmit) {
        let v = own(state);
        let dye = dye_color(v.color);
        match self.kind {
            Kind::Sheep if !v.has(flag::SHEARED) => {
                // 羊毛比染料暗一点，白的是 E6E6E6
                let c = if v.color == 0 { [0xE6 as f32 / 255.0; 3] } else { dye.map(|x| x * 0.75) };
                submit(&mut self.model, skin("sheep_fur"), c);
            }
            Kind::Wolf if v.has(flag::TAME) => submit(&mut self.model, skin("wolf_tame_collar"), dye),
            Kind::Cat if v.has(flag::TAME) => submit(&mut self.model, skin("cat_collar"), dye),
            _ => {}
        }
    }

    /// 整只的大小；狐狸睡着、坐着时往下沉。
    fn setup_rotations(&self, state: &State) -> Mat4 {
        let v = own(state);
        let small = |a: f32, b: f32| if state.is_baby { b } else { a };
        let size = match self.kind {
            Kind::Cow | Kind::Wolf => small(0.8, 0.4),
            Kind::Chicken => small(if v.caged { 0.7 } else { 1.0 }, 0.45),
            Kind::Cat => small(0.8, 0.4) * if v.has(flag::TAME) { 0.9 } else { 1.0 },
            _ => small(1.0, 0.5),
        };
        let sink = match self.kind {
            Kind::Fox if v.has(flag::SLEEP) => 0.5,
            Kind::Fox if v.has(flag::SIT) => 0.2,
            _ => 0.0,
        };
        Mat4::from_scale(Vec3::splat(size)) * Mat4::from_translation(Vec3::new(0.0, -sink, 0.0))
    }
}
