//! 会动的方块：箱子和潜影盒的盖子、敲响的钟。动的时候从区块网格里拿掉，改在 live.rs 里逐帧画。

use std::collections::HashMap;

use glam::{IVec3, Mat4, Quat, Vec3};
use sim::level::{Kind, kind};
use sim::place::{facing_of, vec};
use world::BlockId;
use world::visual::{Quad, qflag};

pub struct Lid {
    old: f32,
    now: f32,
    open: bool,
    /// 钟：往哪边摆、摆了几刻。
    ring: Option<(usize, u32)>,
}

#[derive(Default)]
pub struct Lids {
    pub map: HashMap<IVec3, Lid>,
    /// 要从网格里拿掉（true）/ 放回去的。
    pub changes: Vec<(IVec3, bool)>,
}

impl Lids {
    fn start(&mut self, p: IVec3) -> &mut Lid {
        let changes = &mut self.changes;
        self.map.entry(p).or_insert_with(|| {
            changes.push((p, true));
            Lid { old: 0.0, now: 0.0, open: false, ring: None }
        })
    }

    pub fn open(&mut self, p: IVec3, open: bool) {
        if open || self.map.contains_key(&p) {
            self.start(p).open = open;
        }
    }

    pub fn ring(&mut self, p: IVec3, dir: usize) {
        self.start(p).ring = Some((dir, 0));
    }

    /// ChestLidController.tickLid：每刻 0.1；钟摆 50 刻。
    pub fn tick(&mut self, get: impl Fn(IVec3) -> BlockId) {
        let changes = &mut self.changes;
        self.map.retain(|&p, l| {
            l.old = l.now;
            l.now = if l.open { (l.now + 0.1).min(1.0) } else { (l.now - 0.1).max(0.0) };
            if let Some((_, t)) = &mut l.ring {
                *t += 1;
            }
            l.ring = l.ring.filter(|r| r.1 < 50);
            let here = matches!(kind(get(p)), Kind::Chest | Kind::TrappedChest | Kind::EnderChest | Kind::Shulker | Kind::Bell);
            let keep = here && (l.open || l.old > 0.0 || l.ring.is_some());
            if !keep {
                changes.push((p, false));
            }
            keep
        });
    }
}

impl Lid {
    /// 这一块四边形现在要转多少（方块坐标里）。不动的返回 None。
    pub fn turn(&self, id: BlockId, pt: f32) -> impl Fn(&Quad) -> Option<Mat4> + use<> {
        let k = kind(id);
        let f = vec(facing_of(id)).as_vec3();
        let open = self.old + (self.now - self.old) * pt;
        let c = Vec3::splat(0.5);
        let around = |pivot: Vec3, q: Quat| Mat4::from_translation(pivot) * Mat4::from_quat(q) * Mat4::from_translation(-pivot);
        let m = match k {
            Kind::Shulker => Mat4::from_translation(f * open * 0.5) * around(c, Quat::from_axis_angle(f, -(270.0 * open).to_radians())),
            Kind::Bell => {
                let (d, t) = self.ring.unwrap_or((0, 0));
                let t = t as f32 + pt;
                let a = (t / std::f32::consts::PI).sin() / (4.0 + t / 3.0);
                let axis = Vec3::Y.cross(vec(d).as_vec3()).normalize_or(Vec3::X);
                around(Vec3::new(0.5, 0.75, 0.5), Quat::from_axis_angle(axis, a))
            }
            _ => {
                let o = 1.0 - (1.0 - open).powi(3);
                // 合页在背面、离地 9/16；盖子的前沿往上翻
                around(c - f * 0.4375 + Vec3::Y * 0.0625, Quat::from_axis_angle(f.cross(Vec3::Y).normalize_or(Vec3::X), o * std::f32::consts::FRAC_PI_2))
            }
        };
        move |q: &Quad| {
            if q.flags & qflag::ENTITY == 0 {
                return None;
            }
            let (axis, rim, low) = match k {
                Kind::Bell => return Some(m),
                Kind::Shulker => (f, 8.1 / 16.0, [4.0 / 16.0; 2]),
                _ => (Vec3::Y, 10.1 / 16.0, [9.0 / 16.0, 7.0 / 16.0]),
            };
            let h = q.pos.map(|p| (Vec3::from(p) - c).dot(axis) + 0.5);
            let lid = h.iter().any(|&h| h > rim) || low.iter().any(|&l| h.iter().all(|&h| (h - l).abs() < 0.01));
            lid.then_some(m)
        }
    }
}

#[test]
fn shulker_lid_rises() {
    let r = world::blocks::reg();
    let id = r.with(r.default_of("lime_shulker_box").unwrap(), "facing", "up");
    let l = Lid { old: 1.0, now: 1.0, open: true, ring: None };
    let q = Quad { pos: [[0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.25, 0.0], [0.0, 0.25, 0.0]], uv: [[0.0; 2]; 4], layer: 0, flags: qflag::ENTITY, tint: 0, pad: 0 };
    let m = l.turn(id, 0.0)(&q).expect("盖子该动");
    let p = m.transform_point3(Vec3::new(0.5, 1.0, 0.5));
    assert!((p - Vec3::new(0.5, 1.5, 0.5)).length() < 1e-4, "{:?} {p}", kind(id));
}
