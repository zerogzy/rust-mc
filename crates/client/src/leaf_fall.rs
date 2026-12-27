//! 原版的落叶粒子（openspec 变更 trees-mod，规格「落叶照原版」）。
//!
//! 照抄 26.3 net/minecraft/client/particle/FallingParticle.java、FallingLeavesParticle.java
//! 改动：随机数、碰撞、画法用这边现成的。

use crate::blockitem::{self, Verts};
use crate::game::drops::{Rng, move_box};
use glam::{DVec3, Quat, Vec3};
use sim::collide::{Aabb, Blocks};

const LIFETIME: u32 = 300;

/// 一片叶子。
pub struct FallingLeaf {
    pub pos: DVec3,
    old: DVec3,
    delta: DVec3,
    age: u32,
    gravity: f64,
    /// `quadSize`，也是碰撞箱的边长。
    size: f32,
    /// 往哪边飘（`xaFlowScale`、`zaFlowScale`）；樱花才有。
    flow: Option<[f64; 2]>,
    /// 打转的快慢和多大（`swirlPeriod`、`windBig`）；樱花没有。
    swirl: Option<[f64; 2]>,
    roll: f32,
    old_roll: f32,
    spin: f32,
    spin_up: f32,
    sprite: (u32, [f32; 2]),
    color: [f32; 3],
}

impl FallingLeaf {
    /// `cherry` = 樱花（`CherryProvider`），别的几种的参数都一样。
    pub fn new(r: &mut Rng, pos: DVec3, cherry: bool, sprite: (u32, [f32; 2]), color: [f32; 3]) -> Self {
        let (fall, side, scale, start) = if cherry { (0.25, 2.0, 1.0, 0.0) } else { (0.07, 10.0, 2.0, 0.021) };
        let turn = |r: &mut Rng, deg: f32| if r.f() < 0.5 { -deg } else { deg }.to_radians();
        let (spin, spin_up) = (turn(r, 30.0), turn(r, 5.0));
        let size = scale * if r.f() < 0.5 { 0.05 } else { 0.075 };
        let k = r.f() as f64;
        let to = (k * 60.0).to_radians();
        Self {
            pos,
            old: pos,
            delta: DVec3::new(0.0, -start, 0.0),
            age: 0,
            gravity: fall * 1.2 * 0.0025,
            size,
            flow: cherry.then(|| [to.cos() * side, to.sin() * side]),
            swirl: (!cherry).then(|| [(1000.0 + k * 3000.0).to_radians(), side]),
            roll: 0.0,
            old_roll: 0.0,
            spin,
            spin_up,
            sprite,
            color,
        }
    }

    /// 走一刻，返回还在不在。
    pub fn tick(&mut self, w: &impl Blocks) -> bool {
        (self.old, self.old_roll) = (self.pos, self.roll);
        if self.age >= LIFETIME {
            return false;
        }
        self.age += 1;
        let t = (self.age as f64 / 300.0).min(1.0);
        let mut push = [0.0; 2];
        if let Some(f) = self.flow {
            push = f.map(|v| v * t.powf(1.25));
        }
        if let Some([period, wind]) = self.swirl {
            push = [t * (t * period).cos() * wind, t * (t * period).sin() * wind];
        }
        self.delta += DVec3::new(push[0] * 0.0025, -self.gravity, push[1] * 0.0025);
        self.spin += self.spin_up / 20.0;
        self.roll += self.spin / 20.0;
        let half = self.size as f64 / 2.0;
        let bb = Aabb::new(self.pos - DVec3::new(half, 0.0, half), self.pos + DVec3::new(half, self.size as f64, half));
        let (moved, ground, hit_x, hit_z) = move_box(w, &bb, self.delta);
        self.pos += moved;
        // 落地就没；第一刻以后横着停住也没（撞上了东西，或者本来就没有横向速度）
        !(ground || self.age > 1 && (hit_x || hit_z || self.delta.x == 0.0 || self.delta.z == 0.0))
    }

    pub fn emit(&self, out: &mut Verts, cam: DVec3, pt: f32, cam_q: Quat, light: [f32; 2]) {
        let c = (self.old.lerp(self.pos, pt as f64) - cam).as_vec3();
        let (sin, cos) = (self.old_roll + (self.roll - self.old_roll) * pt).sin_cos();
        let corner = |x: f32, y: f32| (c + cam_q * Vec3::new((x * cos - y * sin) * self.size, (x * sin + y * cos) * self.size, 0.0)).to_array();
        let normal = (cam_q * Vec3::Z).to_array();
        let ([tex, layer], [u, v]) = (blockitem::tex_info(self.sprite.0), self.sprite.1);
        let [r, g, b] = self.color;
        let vert = |pos: [f32; 3], uv: [f32; 2]| gfx::EntityVertex { pos, uv, normal, color: [r, g, b, 1.0], light, info: [tex, layer, 2, 0] };
        let q = [vert(corner(1.0, -1.0), [0.0, v]), vert(corner(1.0, 1.0), [0.0, 0.0]), vert(corner(-1.0, 1.0), [u, 0.0]), vert(corner(-1.0, -1.0), [u, v])];
        out.solid.extend([0, 1, 2, 2, 3, 0].map(|i| q[i]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;
    use world::{AIR, BlockId, STONE};

    /// y < 0 是石头。
    struct Ground;
    impl Blocks for Ground {
        fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
            if y < 0 { STONE } else { AIR }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
        fn height(&self) -> world::LevelHeight {
            world::LevelHeight::TALL
        }
    }

    fn leaf(y: f64, cherry: bool) -> FallingLeaf {
        FallingLeaf::new(&mut Rng::new(7), IVec3::new(0, 0, 0).as_dvec3() + DVec3::Y * y, cherry, (0, [1.0; 2]), [1.0; 3])
    }

    /// 走到没为止，返回走了几刻、最后在哪。
    fn run(mut l: FallingLeaf) -> (u32, DVec3) {
        let mut n = 1;
        while l.tick(&Ground) {
            n += 1;
            assert!(n < 1000, "一直不消失");
        }
        (n, l.pos)
    }

    // foliage-look / 落叶照原版 / 落到地上
    #[test]
    fn gone_on_the_ground() {
        let (n, at) = run(leaf(3.0, false));
        assert!(n < LIFETIME && at.y.abs() < 1e-6, "{n} 刻，停在 {at}");
    }

    // foliage-look / 落叶照原版 / 一直没落地
    #[test]
    fn gone_after_its_lifetime() {
        let (n, at) = run(leaf(300.0, true));
        assert!(n == LIFETIME + 1 && at.y > 0.0, "{n} 刻，在 {at}");
    }
}
