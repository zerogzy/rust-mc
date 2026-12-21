//! 刀片刺网（RazorWireBlock + RazorWireBlockEntity + RazorWireCallbacks）。
//!
//! 原版每次现算的“叠在别的刺网上 / 落地 / 左右有没有墙”做成方块属性 stacked、on_ground、wall_l、wall_r，
//! 跟着邻居重算（模型按属性显示哪些组、碰撞箱也按属性，导出时生成）。
//! 活物碰到：水平速度 /5，扎一下（腿脚穿了几件甲：0 件 1.5、1 件 1、2 件 0.5）。
//! 接低压线当用电器：每刻要 64，送来多少就往两边连着的刺网延伸 送来的/8 格，范围里的活物电 2 点（razorShock）。

use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

use super::{Tk, tk};
use crate::collide::Aabb;
use crate::place::{E, Edits, N, S, W, cw, facing_of, vec, withb};

pub const REQUESTED: i32 = 64;
pub const SHOCK: f32 = 2.0;

/// applyDamage：腿、脚穿了几件。
pub fn damage(lower_armor: u8) -> f32 {
    match lower_armor {
        0 => 1.5,
        1 => 1.0,
        _ => 0.5,
    }
}

/// Block.isFaceFull(getShape, dir)：轮廓里有一个盒子把那一面盖满。
fn face_full(id: BlockId, dir: usize) -> bool {
    let axis = dir / 2;
    let positive = dir == E || dir == 2 || dir == S;
    reg().outline(id).iter().any(|b| {
        let (lo, hi) = ([b[0], b[1], b[2]], [b[3], b[4], b[5]]);
        let at = if positive { hi[axis] >= 1.0 } else { lo[axis] <= 0.0 };
        at && (0..3).filter(|&a| a != axis).all(|a| lo[a] <= 0.0 && hi[a] >= 1.0)
    })
}

impl Edits<'_> {
    /// isOnGround：下面那格顶面是满的（刺网自己的选中框是整格，所以叠着的也算落地）。
    fn razor_on_ground(&self, p: IVec3) -> bool {
        face_full(self.get(p - IVec3::Y), 2)
    }

    /// renderWall(left)：left = 逆时针那边的邻居（pos − 顺时针方向）；邻居是刺网就没墙，不然那一面不满就有墙。
    fn razor_wall(&self, p: IVec3, f: usize, left: bool) -> bool {
        let dir = if left { cw(f) } else { cw(cw(cw(f))) };
        let q = p - vec(dir);
        let id = self.get(q);
        if tk(id) == Tk::RazorWire {
            return false;
        }
        !face_full(id, dir)
    }

    /// 按邻居重算四个属性。
    pub(crate) fn razor_refresh(&mut self, p: IVec3) {
        let id = self.get(p);
        if tk(id) != Tk::RazorWire {
            return;
        }
        let f = facing_of(id);
        let below = p - IVec3::Y;
        let stacked = tk(self.get(below)) == Tk::RazorWire && self.razor_on_ground(below);
        let mut s = withb(id, "stacked", stacked);
        s = withb(s, "on_ground", self.razor_on_ground(p));
        s = withb(s, "wall_l", self.razor_wall(p, f, true));
        s = withb(s, "wall_r", self.razor_wall(p, f, false));
        if s != id {
            self.set(p, s);
            self.refresh_offsets(p);
        }
    }

    /// getConnectionOffset。
    pub(crate) fn razor_offset(&self, p: IVec3, other: IVec3) -> DVec3 {
        let id = self.get(p);
        let f = facing_of(id);
        let d = other - p;
        let (fx, fz) = (vec(f).x, vec(f).z);
        let (wall_l, wall_r) = (reg().is(id, "wall_l", "true"), reg().is(id, "wall_r", "true"));
        if reg().is(id, "on_ground", "true") && (wall_l || wall_r) {
            let wall_n = if f != N && f != E { wall_r } else { wall_l };
            return DVec3::new(if fx != 0 { 0.5 } else if d.x < 0 && wall_n { 0.125 } else { 0.875 }, 0.9375, if fz != 0 { 0.5 } else if d.z < 0 && wall_n { 0.125 } else { 0.875 });
        }
        if d.y > 0 {
            return DVec3::new(if fx != 0 { 0.5 } else if d.x < 0 { 0.40625 } else { 0.59375 }, 0.9375, if fz != 0 { 0.5 } else if d.z < 0 { 0.40625 } else { 0.59375 });
        }
        // right：顺时针方向的正负和另一头在侧向的正负一样（Math.copySign(1, 0) = 1）
        let c = vec(cw(f));
        let side = if fx != 0 { d.z } else { d.x };
        let right = (c.x + c.z) == if side < 0 { -1 } else { 1 };
        DVec3::new(
            if fx != 0 { 0.5 + if right { 0.0 } else { fx as f64 * 0.1875 } } else if d.x < 0 { 0.0 } else { 1.0 },
            0.046875,
            if fz != 0 { 0.5 + if right { 0.0 } else { fz as f64 * 0.1875 } } else if d.z < 0 { 0.0 } else { 1.0 },
        )
    }

    /// insertEnergy：往两边（沿顺时针轴）数连着的刺网，最多 送来的/8 格；这一片里的活物电一下（交给客户端按身体判断）。
    pub(crate) fn razor_insert(&mut self, p: IVec3, amount: i32) {
        let f = facing_of(self.get(p));
        let mut dir = cw(f);
        if dir == W || dir == N {
            dir = world::blocks::opposite(dir);
        }
        let reach = amount / 8;
        let (mut wp, mut wn, mut cp, mut cn) = (0, 0, true, true);
        for i in 1..=reach {
            let a = p + vec(dir) * i;
            if cp && self.loaded_at(a) && tk(self.get(a)) == Tk::RazorWire {
                wp += 1;
            } else {
                cp = false;
            }
            let b = p - vec(dir) * i;
            if cn && self.loaded_at(b) && tk(self.get(b)) == Tk::RazorWire {
                wn += 1;
            } else {
                cn = false;
            }
        }
        let along_z = f / 2 == 2;
        let lo = DVec3::new(if along_z { -wn as f64 } else { 0.0 }, 0.0, if along_z { 0.0 } else { -wn as f64 });
        let hi = DVec3::new(if along_z { 1.0 + wp as f64 } else { 1.0 }, 1.0, if along_z { 1.0 } else { 1.0 + wp as f64 });
        let o = p.as_dvec3();
        self.lv.razor_shocks.push(Aabb::new(o + lo, o + hi));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces() {
        let r = reg();
        assert!(face_full(world::STONE, 2));
        assert!(!face_full(r.default_of("oak_slab").unwrap(), 2));
        assert!(face_full(r.default_of("oak_slab").unwrap(), 3));
        assert_eq!(damage(0), 1.5);
        assert_eq!(damage(2), 0.5);
    }
}
