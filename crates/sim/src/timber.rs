//! 圆枝干值多少木头、挖多硬、掉什么，和正在倒的树这份数据。怎么断、怎么倒是模组 `trees` 的事（openspec 变更 trees-mod）。

use glam::{DQuat, DVec3, IVec3};
use std::sync::Arc;
use world::BlockId;
use world::blocks::reg;
use world::branch::{self, Branch, QUARTER};

use crate::item::Stack;

/// 正在倒的树。
#[derive(Clone, Debug, PartialEq)]
pub struct Timber {
    pub id: u32,
    /// 绕着转的那一点（世界坐标），以及上一刻的。
    pub pos: DVec3,
    pub old: DVec3,
    /// 往哪边倒（水平单位向量）、倒了多少（弧度）、每刻多少。
    pub dir: DVec3,
    pub angle: f64,
    pub angle_o: f64,
    pub spin: f64,
    pub fall: f64,
    /// 各格相对 origin 的位置；枝干在前。
    pub cells: Arc<Vec<(IVec3, BlockId)>>,
    pub branches: usize,
    pub origin: IVec3,
    /// 转轴在格子坐标里的位置。
    pub hinge: DVec3,
    pub height: f64,
    pub age: u32,
}

impl Timber {
    /// 格子坐标 c → 世界坐标：位置 + 旋转 × (c − hinge)。
    pub fn pose(&self, pt: f64) -> (DVec3, DQuat) {
        let a = self.angle_o + (self.angle - self.angle_o) * pt;
        (self.old.lerp(self.pos, pt), DQuat::from_axis_angle(DVec3::new(self.dir.z, 0.0, -self.dir.x), a))
    }
}

impl Timber {
    /// 联机的副本：只用来画，不走。
    #[allow(clippy::too_many_arguments)]
    pub fn replica(id: u32, pos: DVec3, dir: DVec3, angle: f64, cells: Arc<Vec<(IVec3, BlockId)>>, branches: usize, origin: IVec3, hinge: DVec3) -> Timber {
        Timber { id, pos, old: pos, dir, angle, angle_o: angle, spin: 0.0, fall: 0.0, cells, branches, origin, hinge, height: 1.0, age: 0 }
    }

    /// 存档时还没倒完：当成已经散开的原木（落下的方块）。
    pub fn logs(&self) -> Vec<(DVec3, BlockId)> {
        let n = (self.cells[..self.branches].iter().map(|c| volume(branch::of(c.1).unwrap())).sum::<f32>().round() as usize).clamp(1, 64);
        let Some(id) = reg().item_id(self.cells[0].1) else { return Vec::new() };
        let h = (self.height as usize).max(1);
        (0..n).map(|k| ((self.pos + self.dir * (k % h) as f64).floor() + DVec3::new(0.5, 1.0 + (k / h) as f64, 0.5), id)).collect()
    }
}

/// 这一段枝干合多少根原木。
pub fn volume(b: Branch) -> f32 {
    let r = b.radius() as f32;
    if b.part >= QUARTER { r * r / 256.0 } else { (r / 8.0).powf(1.4) }
}

/// 挖多硬：细枝一碰就断，粗树干要好几倍。
pub fn hardness(b: Branch) -> f32 {
    (2.0 * (0.12 + volume(b))).min(3.0)
}

/// 枝干单独断一截时掉什么：够一根算一根，零头看运气，太细的有时掉木棍。
pub(crate) fn drops(id: BlockId, b: Branch, luck: f32) -> Option<Stack> {
    let v = volume(b);
    let n = v as u32 + (luck < v.fract()) as u32;
    if n > 0 {
        return Some(Stack::new(reg().item_id(id)?, n as u8));
    }
    if luck > 0.6 { Stack::named("stick", 1) } else { None }
}
