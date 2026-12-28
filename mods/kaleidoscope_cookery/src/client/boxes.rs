//! 盒子模型和它的动作（`tables/boxes.json`，从原模组的 `createBodyLayer`、`TeapotAnimation`、`TrashCanAnimation` 导出的）。

use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::baked::{WorldQuad, WorldTexture};
use modapi::client::render::{Light, WorldGraphics};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

/// 贴图偏移 u v，起点 x y z，大小 w h d，往外胀多少，镜像。
#[derive(Deserialize)]
struct Cube(f32, f32, f32, f32, f32, f32, f32, f32, [f32; 3], bool);

/// 名字、父部件、支点（像素）、转角（弧度）、盒子。
#[derive(Deserialize)]
struct Part(String, String, [f32; 3], [f32; 3], Vec<Cube>);

#[derive(Deserialize)]
pub struct Boxes {
    tex: [f32; 2],
    parts: Vec<Part>,
}

/// 一帧：第几秒、值、1 是平滑（catmullrom）。
#[derive(Deserialize)]
struct Key(f32, [f32; 3], u8);

#[derive(Deserialize)]
pub struct Anim {
    len: f32,
    #[serde(rename = "loop")]
    looping: bool,
    ch: Vec<(String, String, Vec<Key>)>,
}

#[derive(Deserialize)]
struct Raw {
    boxes: HashMap<String, Boxes>,
    anims: HashMap<String, Anim>,
}

static RAW: LazyLock<Raw> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../../tables/boxes.json")).expect("tables/boxes.json 是自己导出的"));

pub fn boxes(name: &str) -> &'static Boxes {
    RAW.boxes.get(name).unwrap_or_else(|| panic!("没有模型 {name}"))
}

pub fn anim(name: &str) -> &'static Anim {
    RAW.anims.get(name).unwrap_or_else(|| panic!("没有动作 {name}"))
}

/// 一个部件多转多少、多挪多少。
pub type Move = [Vec3; 2];

impl Anim {
    /// KeyframeAnimations.animate：放了 `secs` 秒，这个部件动了多少；放完停在最后一帧，循环的从头再放。
    pub fn at(&self, part: &str, secs: f32) -> Move {
        let secs = if self.looping { secs % self.len } else { secs };
        let mut out = [Vec3::ZERO; 2];
        for (_, what, keys) in self.ch.iter().filter(|c| c.0 == part) {
            let n = keys.len();
            let i = keys.iter().position(|k| secs <= k.0).unwrap_or(n).max(1) - 1;
            let j = (i + 1).min(n - 1);
            let a = if j != i { ((secs - keys[i].0) / (keys[j].0 - keys[i].0)).clamp(0.0, 1.0) } else { 0.0 };
            let v = |k: usize| Vec3::from(keys[k].1);
            // 插值方式看后一帧
            out[usize::from(what == "position")] += if keys[j].2 == 1 {
                let (p0, p1, p2, p3) = (v(i.saturating_sub(1)), v(i), v(j), v((j + 1).min(n - 1)));
                0.5 * (2.0 * p1 + (p2 - p0) * a + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * a * a + (3.0 * p1 - p0 - 3.0 * p2 + p3) * a * a * a)
            } else {
                v(i).lerp(v(j), a)
            };
        }
        out
    }
}

/// 人形盔甲的一块（HumanoidArmorModel.createBodyLayer）。
#[derive(Clone, Copy)]
pub enum Limb {
    Body,
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
}

impl Boxes {
    /// 盔甲的一块，往外胀 `grow`（腿少胀 0.1）。
    pub fn limb(l: Limb, grow: f32) -> Self {
        let cube = |u, v, x, y, w, grow: f32, mirror| Cube(u, v, x, y, -2.0, w, 12.0, 4.0, [grow; 3], mirror);
        let c = match l {
            Limb::Body => cube(16.0, 16.0, -4.0, 0.0, 8.0, grow, false),
            Limb::RightArm => cube(40.0, 16.0, -3.0, -2.0, 4.0, grow, false),
            Limb::LeftArm => cube(40.0, 16.0, -1.0, -2.0, 4.0, grow, true),
            Limb::RightLeg => cube(0.0, 16.0, -2.0, 0.0, 4.0, grow - 0.1, false),
            Limb::LeftLeg => cube(0.0, 16.0, -2.0, 0.0, 4.0, grow - 0.1, true),
        };
        Self { tex: [64.0, 32.0], parts: vec![Part(String::new(), String::new(), [0.0; 3], [0.0; 3], vec![c])] }
    }

    /// `moved` 是每个部件另外动多少；None = 不画，连子部件。
    pub fn draw(&self, g: &mut dyn WorldGraphics, root: Mat4, texture: WorldTexture, light: Light, moved: &dyn Fn(&str) -> Option<Move>) {
        let mut mats: Vec<Option<Mat4>> = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            // 父部件都排在前面；没写父部件的挂在根上（盔甲的那一块自己也没有名字，不能拿空名字去找）
            let top = match self.parts.iter().position(|q| !p.1.is_empty() && q.0 == p.1) {
                None => Some(root),
                Some(i) => mats[i],
            };
            let m = top.zip(moved(&p.0)).map(|(top, [rot, at])| {
                let (at, rot) = (Vec3::from(p.2) + at, Vec3::from(p.3) + rot);
                top * Mat4::from_translation(at / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, rot.z, rot.y, rot.x))
            });
            mats.push(m);
            let Some(m) = m else { continue };
            for (corners, uv) in p.4.iter().flat_map(|c| c.faces(&m, self.tex)) {
                g.face(&WorldQuad { corners, uv, texture: Some(texture), color: [1.0; 4], light: Some(light), translucent: false });
            }
        }
    }
}

impl Cube {
    /// 六个面（顶点顺序和 UV 照 ModelPart.Cube 的构造函数）。
    fn faces(&self, m: &Mat4, tex: [f32; 2]) -> [([Vec3; 4], [[f32; 2]; 4]); 6] {
        let &Cube(u, w0, x, y, z, w, h, d, grow, mirror) = self;
        let (from, size, grow) = (Vec3::new(x, y, z), Vec3::new(w, h, d), Vec3::from(grow));
        let (a, b) = (from - grow, from + size + grow);
        let (x0, x1) = if mirror { (b.x, a.x) } else { (a.x, b.x) };
        let p = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z) / 16.0);
        let (v7, v, v1, v2) = (p(x0, a.y, a.z), p(x1, a.y, a.z), p(x1, b.y, a.z), p(x0, b.y, a.z));
        let (v3, v4, v5, v6) = (p(x0, a.y, b.z), p(x1, a.y, b.z), p(x1, b.y, b.z), p(x0, b.y, b.z));
        let (f4, f5, f6, f7, f8, f9) = (u, u + d, u + d + w, u + d + w + w, u + d + w + d, u + d + w + d + w);
        let (f10, f11, f12) = (w0, w0 + d, w0 + d + h);
        [
            ([v4, v3, v7, v], [f5, f10, f6, f11]),
            ([v1, v2, v6, v5], [f6, f11, f7, f10]),
            ([v7, v3, v6, v2], [f4, f11, f5, f12]),
            ([v, v7, v2, v1], [f5, f11, f6, f12]),
            ([v4, v, v1, v5], [f6, f11, f8, f12]),
            ([v3, v4, v5, v6], [f8, f11, f9, f12]),
        ]
        .map(|(mut q, [ua, va, ub, vb])| {
            let at = |u: f32, v: f32| [u / tex[0], v / tex[1]];
            // Polygon：0 → (u2, v1)，1 → (u1, v1)，2 → (u1, v2)，3 → (u2, v2)；镜像时顶点倒序
            let mut t = [at(ub, va), at(ua, va), at(ua, vb), at(ub, vb)];
            if mirror {
                q.reverse();
                t.reverse();
            }
            (q, t)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 数画了几个面。
    #[derive(Default)]
    struct Faces(usize);

    impl WorldGraphics for Faces {
        fn block(&mut self, _: modapi::BlockId, _: Mat4, _: Light) {}
        fn item(&mut self, _: &modapi::Stack, _: modapi::client::render::ItemDisplayContext, _: Mat4, _: Light) {}
        fn entity(&mut self, _: &modapi::Mob, _: Mat4) {}
        fn face(&mut self, _: &WorldQuad) {
            self.0 += 1;
        }
    }

    /// 穿在身上的农夫装：每一块只有一个没有名字、没有父部件的部件，画得出六个面。
    #[test]
    fn 盔甲的每一块都画得出来() {
        for l in [Limb::Body, Limb::RightArm, Limb::LeftArm, Limb::RightLeg, Limb::LeftLeg] {
            let mut g = Faces::default();
            let tex = WorldTexture("kaleidoscope_cookery:textures/models/armor/farmer_layer_1.png");
            Boxes::limb(l, 1.0).draw(&mut g, Mat4::IDENTITY, tex, [1.0, 1.0], &|_| Some(Move::default()));
            assert_eq!(g.0, 6);
        }
    }

    /// 茶壶盖一跳一跳是循环的，垃圾桶盖开一下停在原处；父部件排在子部件前面。
    #[test]
    fn 动作循环和停住() {
        let a = anim("TeapotAnimation.BOILING");
        assert!(a.at("top", 0.125)[1].y < -0.4);
        assert!((a.at("top", 0.375)[1] - a.at("top", 0.125)[1]).length() < 1e-4);
        let a = anim("TrashCanAnimation.PUT");
        assert!(a.at("bone2", 0.2)[0].length() > 0.05);
        assert!(a.at("bone2", 9.0)[0].length() < 1e-4);
        assert_eq!(a.at("没有", 0.1), [Vec3::ZERO; 2]);
        for b in RAW.boxes.values() {
            for (i, p) in b.parts.iter().enumerate().filter(|p| !p.1.1.is_empty()) {
                assert!(b.parts[..i].iter().any(|q| q.0 == p.1), "{} 的父部件 {} 应在前面", p.0, p.1);
            }
        }
    }
}
