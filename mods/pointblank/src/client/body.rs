//! 第三人称拿枪的身体动作（PlayerAnimator 那套）：上半身看枪在干什么，下半身看怎么走，换动作时慢慢过渡。

use crate::geo::{AnimSet, Model};
use modapi::Vec3;
use modapi::player::Player;
use std::sync::LazyLock;

use super::held::Held;

/// 头、身体、右臂、左臂、右腿、左腿、整个人。
const BONES: [&str; 7] = ["head", "torso", "right_arm", "left_arm", "right_leg", "left_leg", "body"];
/// 各部位没动时在哪（像素；整个人的是格）。
const REST: [Vec3; 7] = [Vec3::ZERO, Vec3::ZERO, Vec3::new(-5.0, 2.0, 0.0), Vec3::new(5.0, 2.0, 0.0), Vec3::new(-1.9, 12.0, 0.1), Vec3::new(1.9, 12.0, 0.1), Vec3::ZERO];

static SETS: LazyLock<[AnimSet; 2]> = LazyLock::new(|| {
    let bones: Vec<String> = BONES.iter().map(|b| format!(r#"{{"name":"{b}","pivot":[0,0,0]}}"#)).collect();
    let json = format!(r#"{{"minecraft:geometry":[{{"description":{{}},"bones":[{}]}}]}}"#, bones.join(","));
    let model = Model::parse(json.as_bytes()).unwrap_or_default();
    ["rifle", "pistol"].map(|n| crate::file(&format!("assets/pointblank/player_animations/{n}.json")).and_then(|j| AnimSet::parse(j, &model).ok()).unwrap_or_default())
});

/// 一个部位：位置、转动（弧度 pitch yaw roll）。
pub type Limb = (Vec3, Vec3);

#[derive(Default, Clone)]
struct Play {
    name: &'static str,
    start: f64,
}

#[derive(Default)]
struct Layer {
    now: Play,
    old: Option<Play>,
    /// 过渡多少刻、是不是匀速。
    fade: (f64, bool),
}

/// 上半身、下半身两条线。
#[derive(Default)]
pub struct Body {
    layers: [Layer; 2],
    set: usize,
}

fn in_out_expo(x: f32) -> f32 {
    match x {
        x if x <= 0.0 => 0.0,
        x if x >= 1.0 => 1.0,
        x if x < 0.5 => 2f32.powf(20.0 * x - 10.0) / 2.0,
        x => (2.0 - 2f32.powf(-20.0 * x + 10.0)) / 2.0,
    }
}

impl Body {
    fn upper(h: &Held) -> &'static str {
        if h.m.st.firing() {
            "animation.model.shooting"
        } else if h.m.st.reloading() {
            "animation.model.reload"
        } else if h.m.aiming {
            "animation.model.aiming"
        } else {
            "animation.model.idle"
        }
    }

    fn lower(p: &Player, pt: f32) -> &'static str {
        let crouch = p.is_crouching_pose();
        let v = (p.pos - p.old_pos).with_y(0.0);
        if !p.on_ground {
            return "animation.model.off_ground";
        }
        if v.length_squared() == 0.0 || p.walk.speed_at(pt).clamp(0.0, 1.0) <= 0.01 {
            return if crouch { "animation.model.crouch" } else { "animation.model.idle" };
        }
        let (dir, face) = (v.normalize(), p.look_vector().as_dvec3());
        let dot = dir.dot(face);
        let pick = |a, b| if crouch { b } else { a };
        if p.sprinting && !crouch {
            "animation.model.running"
        } else if dot < -0.4 {
            pick("animation.model.walkingback", "animation.model.crouchwalkingback")
        } else if dot > 0.4 {
            pick("animation.model.walking", "animation.model.crouchwalking")
        } else if dir.cross(face).y > 0.0 {
            pick("animation.model.walkingright", "animation.model.crouchwalkingright")
        } else {
            pick("animation.model.walkingleft", "animation.model.crouchwalkingleft")
        }
    }

    /// 每帧：看看现在该放哪一段。now 是毫秒。
    pub fn update(&mut self, now: f64, h: &Held, p: &Player, pt: f32) {
        self.set = h.b.gun().pistol as usize;
        for (l, name) in self.layers.iter_mut().zip([Self::upper(h), Self::lower(p, pt)]) {
            if l.now.name == name {
                continue;
            }
            let quick = name.ends_with(".idle") || l.now.name.is_empty() || l.now.name.ends_with(".idle");
            let old = std::mem::replace(&mut l.now, Play { name, start: now });
            l.old = (!old.name.is_empty()).then_some(old);
            l.fade = if quick { (2.0, true) } else { (8.0, false) };
        }
    }

    pub fn clear(&mut self) {
        self.layers = Default::default();
    }

    fn sample(&self, now: f64, p: &Play, bone: usize) -> Option<Limb> {
        let a = SETS[self.set].get(p.name)?;
        let t = (now - p.start) / 50.0;
        let t = if p.name.ends_with(".reload") { t.min(a.len) } else { t % a.len.max(1.0) };
        let [rot, pos] = a.sample(bone as u16, t);
        if rot.is_none() && pos.is_none() {
            return None;
        }
        let (r, v) = (rot.unwrap_or_default(), pos.unwrap_or_default());
        Some(if bone == 6 {
            (Vec3::new(-v.x, v.y, v.z) / 16.0, r)
        } else {
            (REST[bone] + Vec3::new(v.x, -v.y, v.z), Vec3::new(-r.x, -r.y, r.z))
        })
    }

    /// 某个部位现在的姿势。plain：没有动作时原来的样子。
    pub fn limb(&self, now: f64, bone: usize, plain: Limb) -> Limb {
        // 开火时躯干跟着腿走，其余时候上半身说了算
        let up = match bone {
            0 | 2 | 3 => 0,
            1 => self.layers[0].now.name.ends_with(".shooting") as usize,
            _ => 1,
        };
        let l = &self.layers[up];
        let to = self.sample(now, &l.now, bone).unwrap_or(plain);
        let t = ((now - l.now.start) / 50.0 / l.fade.0.max(0.01)).clamp(0.0, 1.0) as f32;
        if t >= 1.0 {
            return to;
        }
        let from = l.old.as_ref().and_then(|o| self.sample(now, o, bone)).unwrap_or(plain);
        let k = if l.fade.1 { t } else { in_out_expo(t) };
        (from.0.lerp(to.0, k), from.1.lerp(to.1, k))
    }
}
