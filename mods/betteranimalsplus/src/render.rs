//! 渲染器和动作。
//!
//! 照抄 Better Animals Plus 1.21.1 client/model/entity/Model*.java 的 `setupAnim`、client 里各渲染器选贴图和大小的办法
//! 改动：
//! - 低头吃草、熊立起来是慢慢过去的，原件一下子切过去。
//! - 驯鹿的原件动作写在 `prepareMobModel` 里，这里合进 `setup_anim`。

use crate::animals::{BLACK_BEAR, FERAL};
use crate::model::{Rotations, source};
use crate::{ID, layer};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::{ModelPart, mth_cos, mth_sin};
use modapi::{Identifier, Mat4, Mob, Vec3, mob_flag as flag};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_4, PI};

type State = LivingEntityRenderState;

fn rad(d: f32) -> f32 {
    d.to_radians()
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// 放在渲染状态 `data` 里的实体字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimalState {
    pub flags: u32,
    pub variant: u8,
    /// 低头吃草还剩几刻（带小数），没在吃是 0。
    pub eat: f32,
    /// 啄地的倒数。
    pub peck: f32,
    /// 翅膀张开的角度。
    pub flap: f32,
    /// 少了几点血。
    pub lost: f32,
    /// 立起来几成（熊）。
    pub stand: f32,
    /// 立着时挥爪的相位。
    pub wave: f32,
    /// 跳起来往上多快（驯鹿），在地上是 0。
    pub rise: f32,
    /// 开屏（火鸡有仇人或者求偶时）。
    pub fan: bool,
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
    AnimalState {
        flags: m.flags,
        variant: m.variant,
        eat: (m.eat as f32 - pt).max(0.0),
        peck: m.peck as f32,
        flap: (mix(m.flap_o, m.flap, pt).sin() + 1.0) * mix(m.spread_o, m.spread, pt),
        lost: m.max_hp() - m.health,
        stand: mix(m.stand_o, m.stand, pt),
        wave: (m.id as f32 + m.cooldown as f32 - pt) * 0.5,
        rise: if m.on_ground { 0.0 } else { m.vel.y as f32 },
        fan: m.target != 0 || m.love > 0,
    }
}

/// 一个模型的零件树，零件按名字直接找得到。
pub struct Model {
    root: ModelPart,
    /// 动作按哪一种动物。
    name: &'static str,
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
    fn new(name: &'static str, model: &str, root: ModelPart) -> Self {
        let mut at = HashMap::new();
        index(&root, &mut Vec::new(), &mut at);
        Self { root, name, at, poses: &source(model).poses }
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

    /// `headPitch`、`headYaw`。
    fn head(&mut self, name: &str, pitch: f32, yaw: f32) {
        let p = self.part(name);
        p.x_rot += pitch;
        p.y_rot += yaw;
    }

    /// `ModelBAP.quadriped(lLeg, lArm, rLeg, rArm, …)`：四条腿交替。
    fn quadruped(&mut self, [ll, la, rl, ra]: [&str; 4], s: f32, a: f32) {
        self.part(la).x_rot += mth_cos(s) * a;
        self.part(ra).x_rot += mth_cos(s + PI) * a;
        self.part(rl).x_rot += mth_cos(s) * a;
        self.part(ll).x_rot += mth_cos(s + PI) * a;
    }

    /// 低头到几成：身子、脖子、头。
    fn graze(&mut self, v: &AnimalState, pitch: f32, yaw: f32) {
        let k = down(v.eat);
        let p = self.part("chest");
        p.x_rot = mix(p.x_rot, rad(15.0), k);
        let p = self.part("neck");
        p.x_rot = mix(p.x_rot, rad(40.0), k);
        let p = self.part("head");
        (p.x_rot, p.y_rot) = (mix(p.x_rot + pitch, rad(-65.0), k), p.y_rot + yaw * 0.5);
        self.part("lowerJaw").x_rot = (rad(v.eat % 20.0) + 0.1) * k;
    }

    /// 熊立起来：抬身子、挥爪、张嘴。
    fn bear(&mut self, v: &AnimalState, s: f32, a: f32, pitch: f32, yaw: f32) {
        let k = v.stand;
        self.quadruped(LEGS, s * 0.666, a * (1.0 - k));
        self.head("neck", pitch, yaw);
        self.part("upperTeeth").visible = k > 0.0;
        if k <= 0.0 {
            return;
        }
        let brown = self.name == "brownbear";
        let wave = mth_sin(v.wave) * 0.9 * k;
        let p = self.part("chest");
        p.x_rot -= rad(if brown { 70.0 } else { 60.0 }) * k;
        p.y -= 2.0 * k;
        self.part("neck").x_rot += rad(if brown { 45.0 } else { 60.0 }) * k;
        self.part("lArm01").x_rot += wave;
        self.part("rArm01").x_rot -= wave;
        self.part("lowerJaw").x_rot += rad(45.0) * k;
        if brown {
            self.part("head").x_rot += rad(42.5) * k;
        }
    }

    /// 驯鹿照马的动作：抬头低头、嚼草、起跳时身子往后仰。
    fn reindeer(&mut self, state: &State, v: &AnimalState) {
        let (s, a) = (state.walk_animation_pos, state.walk_animation_speed);
        let turn = rad(state.y_rot.clamp(-20.0, 20.0));
        let tilt = rad(state.x_rot) + if a > 0.2 { mth_cos(s * 0.4) * 0.15 * a } else { 0.0 };
        let (rear, eat) = ((v.rise * 1.6).clamp(0.0, 0.6), down(v.eat));
        self.part("body").x_rot = rear * -FRAC_PI_4 * 0.65;
        let free = 1.0 - rear.max(eat);
        let p = self.part("lowerNeck");
        p.x_rot = rear * (0.261_8 + tilt) + eat * 2.181_7 + free * (0.523_6 + tilt) - rad(55.0);
        p.y_rot = (rear + free) * turn;
        let open = eat * mth_sin(v.eat * 0.6).abs();
        let p = self.part("snout");
        p.x_rot = -0.094_2 * open + p.x_rot * (1.0 - eat);
        self.part("lowerJawBack").x_rot = 0.157 * open;
        let k = mth_cos(s * 0.6662 + PI);
        let (hind, fore) = (k * 0.5 * a * (1.0 - rear), k * 0.8 * a * (1.0 - rear));
        self.part("lHindLeg01").x_rot += 0.261_8 * rear - hind;
        self.part("rHindLeg01").x_rot += 0.261_8 * rear + hind;
        self.part("lForeleg01").x_rot += (-1.047_2 * rear + fore) * 0.8;
        self.part("rForeleg01").x_rot += (-1.047_2 * rear - fore) * 0.8;
    }

    fn bird(&mut self, v: &AnimalState, s: f32, a: f32, pitch: f32, yaw: f32) {
        let dip = (v.peck > 0.0 && v.peck <= 60.0).then(|| rad(v.peck % (60.0 / v.peck)) * 6.0);
        let turkey = self.name == "turkey";
        let fan = turkey && v.fan;
        if turkey {
            self.part("neck").x_rot = dip.map_or(rad(-60.0), |d| d + rad(80.0));
            self.head("head", pitch, if dip.is_some() { 0.0 } else { yaw });
            if fan {
                self.preset("fan");
            }
        } else {
            self.head("neck01", pitch, yaw);
            if let Some(d) = dip {
                self.part("neck01").x_rot = d + rad(30.0);
            }
        }
        self.part("rLeg01").x_rot += mth_cos(s * 0.6662) * a * 1.4;
        self.part("lLeg01").x_rot += mth_cos(s * 0.6662 + PI) * a * 1.4;
        let open = v.flap > 0.0;
        let fold = if open { 0.0 } else if turkey { 1.1345 } else { 1.3526 };
        let p = self.part("rWing01");
        (p.y_rot, p.z_rot) = (fold, v.flap - 0.4);
        let p = self.part("lWing01");
        (p.y_rot, p.z_rot) = (-fold, 0.4 - v.flap);
        for w in ["lWingFeathers", "rWingFeathers"] {
            self.part(w).visible = open || fan;
        }
    }

    fn coyote(&mut self, v: &AnimalState, s: f32, a: f32, pitch: f32, yaw: f32) {
        let (tame, hostile) = (v.has(flag::TAME), v.has(flag::PROWL));
        self.head("head", pitch, yaw);
        if v.has(flag::SIT) {
            self.preset("sit");
            self.part("head").x_rot += rad(10.0);
            self.part("body").y += 2.25;
            self.part("lForePaw").y -= 0.5;
            self.part("rForePaw").y -= 0.5;
            self.part("tail01").x_rot = 2.6616;
        } else {
            self.quadruped(WOLF, s * 0.8665, a * 0.9);
            self.part("tail01").x_rot = 0.6981 + if tame { tail(v) } else { 0.0 };
        }
        self.part("tail01").y_rot = if tame { mth_cos(s * 0.6662) * 1.4 * a } else { 0.0 };
        for fang in ["lUpperFang_r1", "rUpperFang_r1"] {
            self.part(fang).visible = hostile;
        }
        self.part("lowerJaw").x_rot = if hostile { rad(45.0) } else { 0.0 };
    }
}

/// 低头几成：起落各 4 刻，一共 40 刻。
fn down(left: f32) -> f32 {
    (left / 4.0).min((40.0 - left) / 4.0).clamp(0.0, 1.0)
}

/// 驯服了的狼尾巴翘多高：血越少越低。
fn tail(v: &AnimalState) -> f32 {
    0.25 - v.lost * 0.04
}

const LEGS: [&str; 4] = ["lLeg01", "lArm01", "rLeg01", "rArm01"];
const HIND: [&str; 4] = ["lHindLeg01", "lForeleg01", "rHindLeg01", "rForeleg01"];
const WOLF: [&str; 4] = ["lHindLeg01", "lArm01", "rHindLeg01", "rArm01"];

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
        match self.name {
            "deer" | "gazelle" => {
                self.quadruped(HIND, s * 0.666, a * 1.4);
                self.graze(&v, pitch, yaw);
                if self.name == "gazelle" {
                    self.part("tail").x_rot = mth_cos(state.age_in_ticks * 0.0135) * 0.0375 + 0.576;
                }
            }
            "reindeer" => self.reindeer(state, &v),
            "boar" => {
                self.quadruped(LEGS, s * 0.666, a * 1.4);
                self.head("head", pitch, yaw);
            }
            "brownbear" | "blackbear" => self.bear(&v, s, a, pitch, yaw),
            "feralwolf" => {
                let sit = v.has(flag::SIT);
                if sit {
                    self.preset("sit");
                } else {
                    self.quadruped(HIND, s * 0.8665, a * 0.9);
                }
                self.head("head", pitch, yaw);
                self.part("tail01").x_rot = if sit { 1.745_329_3 } else { 0.698_131_7 } + if v.has(flag::TAME) { tail(&v) } else { -0.15 };
            }
            "coyote" => self.coyote(&v, s, a, pitch, yaw),
            "badger" => self.quadruped(LEGS, s * 0.8665, a * 1.5),
            "squirrel" => {
                self.quadruped(["lLeg01", "lArm", "rLeg01", "rArm"], s * 0.666, a * 1.4);
                self.part("tail01").x_rot = mth_sin(s * 0.2) * a - rad(30.0);
                self.head("head", pitch, yaw * 0.5);
                self.part("lowerBody").x_rot = if v.has(flag::CLIMB) { rad(-90.0) } else { 0.0 };
            }
            _ => self.bird(&v, s, a, pitch, yaw),
        }
    }
}

/// 瞪羚按花色换模型：(模型, 贴图)。
const GAZELLE: [(&str, &str); 5] = [("blackbuck", "blackbuck_dark"), ("blackbuck", "blackbuck_light"), ("chinkara", "chinkara"), ("erlanger", "erlanger"), ("springbok", "springbok")];

fn skin(name: &str) -> Identifier {
    Identifier::of(ID, &format!("textures/entity/{name}.png")).expect("名字都合法")
}

/// 一种动物的渲染器：成体、幼体是同一个模型，幼体整只缩小。
pub struct Animal {
    name: &'static str,
    models: Vec<Model>,
    /// 花色 → 第几个模型。
    pick: Vec<usize>,
}

impl Animal {
    pub fn new(name: &'static str, ctx: &mut EntityRendererContext) -> Result<Self, String> {
        let list: Vec<&str> = if name == "gazelle" { GAZELLE.iter().map(|g| g.0).collect() } else { vec![name] };
        let mut names = list.clone();
        names.dedup();
        let pick = list.iter().map(|n| names.iter().position(|m| m == n).expect("刚去过重")).collect();
        let models = names.iter().map(|n| Ok(Model::new(name, n, ctx.bake_layer(&layer(n))?))).collect::<Result<_, String>>()?;
        Ok(Self { name, models, pick })
    }

    /// 成体的各种花色（驯服、夜里换的那几张另算）。
    fn coats(&self) -> Vec<String> {
        let many = |n: usize| (1..=n).map(|i| format!("{}_{i}", self.name)).collect();
        let each = |l: &[&str]| l.iter().map(|x| format!("{}_{x}", self.name)).collect();
        match self.name {
            "deer" | "reindeer" | "turkey" => many(4),
            "pheasant" => many(2),
            "gazelle" => each(&GAZELLE.map(|g| g.1)),
            "boar" => each(&["dark_brown", "gray", "light_brown"]),
            "blackbear" => each(&BLACK_BEAR),
            "feralwolf" => each(&FERAL),
            "badger" => each(&["american", "european", "honey"]),
            "squirrel" => each(&["gray", "red", "albino"]),
            _ => vec![self.name.to_string()],
        }
    }

    fn look(&self, v: &AnimalState, baby: bool) -> String {
        let coats = self.coats();
        let coat = &coats[v.variant as usize % coats.len()];
        match self.name {
            "deer" | "boar" | "brownbear" | "pheasant" | "turkey" if baby => format!("{}_baby", self.name),
            "blackbear" if baby => format!("{coat}_baby"),
            "feralwolf" if v.has(flag::TAME) => format!("{coat}_neutral"),
            "coyote" if v.has(flag::PROWL) => "coyote_hostile".into(),
            _ => coat.clone(),
        }
    }

    fn eyes(&self, v: &AnimalState) -> Option<Identifier> {
        match self.name {
            "feralwolf" if !v.has(flag::TAME) => Some(skin("feralwolf_eyes")),
            "coyote" if v.has(flag::PROWL) => Some(skin("coyote_hostile_eyes")),
            _ => None,
        }
    }
}

impl EntityRenderer for Animal {
    fn textures(&self) -> Vec<Identifier> {
        let mut all: Vec<Identifier> = Vec::new();
        for variant in 0..self.coats().len() as u8 {
            for (flags, baby) in [(0, false), (0, true), (flag::TAME, false), (flag::PROWL, false)] {
                let v = AnimalState { flags, variant, ..Default::default() };
                for t in std::iter::once(skin(&self.look(&v, baby))).chain(self.eyes(&v)) {
                    if !all.contains(&t) {
                        all.push(t);
                    }
                }
            }
        }
        all
    }

    fn extract_render_state(&mut self, mob: &Mob, state: &mut State, pt: f32) {
        state.data.set(extract(mob, pt));
    }

    fn get_texture_location(&self, state: &State) -> Identifier {
        skin(&self.look(&own(state), state.is_baby))
    }

    fn model(&mut self, state: &State) -> &mut dyn EntityModel {
        let i = self.pick[own(state).variant as usize % self.pick.len()];
        &mut self.models[i]
    }

    fn shadow_radius(&self) -> f32 {
        0.5
    }

    fn eyes_layer(&self, state: &State) -> Option<Identifier> {
        self.eyes(&own(state))
    }

    /// 整只的大小。
    fn setup_rotations(&self, state: &State) -> Mat4 {
        let (adult, baby) = match self.name {
            "reindeer" => (1.3, 0.7),
            "deer" | "gazelle" | "boar" => (1.0, 0.6),
            "badger" => (0.7, 0.35),
            "squirrel" => (0.5, 0.35),
            "turkey" => (0.8, 0.5),
            _ => (1.0, 0.5),
        };
        Mat4::from_scale(Vec3::splat(if state.is_baby { baby } else { adult }))
    }
}
