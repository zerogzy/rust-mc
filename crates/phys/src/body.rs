//! 一个物体的数据。热数据（每步都要读写的位姿、速度、力、质量）放在 `Hot` 里，所有物体的 `Hot` 排成一个连续数组；
//! 冷数据（方块格子）放在 `Cold` 里另存。积分只扫 `Hot` 数组。

use crate::grid::Grid;
use glam::{DMat3, DQuat, DVec3};

/// 物体编号：下标 + 代数（下标复用后旧编号自动失效）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyId {
    pub index: u32,
    pub generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// 完整物理。
    Awake,
    /// 静止够久，不算；被碰、被改方块、受新力就醒。
    Asleep,
    /// 没人看得到，不算，等着存盘（第十一节）。只有外面能把它解冻。
    Frozen,
}

#[derive(Clone, Copy, Debug)]
pub struct Hot {
    /// 重心的世界位置。
    pub pos: DVec3,
    pub rot: DQuat,
    /// 重心的线速度（格/秒，世界坐标）。
    pub vel: DVec3,
    /// 角速度（弧度/秒，世界坐标）。
    pub ang: DVec3,
    /// 这一步累积的外力、力矩（世界坐标，绕重心），积分完清零。
    pub force: DVec3,
    pub torque: DVec3,
    pub inv_mass: f64,
    /// 局部坐标里的惯性张量和它的逆。
    pub inertia: DMat3,
    pub inv_inertia: DMat3,
    /// 连续安静了多少步。
    pub quiet: u16,
    pub state: State,
    /// 下标被占用。
    pub alive: bool,
}

impl Hot {
    pub const DEAD: Self = Self {
        pos: DVec3::ZERO,
        rot: DQuat::IDENTITY,
        vel: DVec3::ZERO,
        ang: DVec3::ZERO,
        force: DVec3::ZERO,
        torque: DVec3::ZERO,
        inv_mass: 0.0,
        inertia: DMat3::ZERO,
        inv_inertia: DMat3::ZERO,
        quiet: 0,
        state: State::Frozen,
        alive: false,
    };

    /// 世界坐标的逆惯性张量 R·I⁻¹·Rᵀ。
    #[inline]
    pub fn inv_inertia_world(&self) -> DMat3 {
        let r = DMat3::from_quat(self.rot);
        r * self.inv_inertia * r.transpose()
    }

    /// 世界点 p 的速度。
    #[inline]
    pub fn velocity_at(&self, p: DVec3) -> DVec3 {
        self.vel + self.ang.cross(p - self.pos)
    }
}

pub struct Cold {
    pub grid: Grid,
    /// 局部坐标里的重心（随方块增减变化）。
    pub com: DVec3,
    /// 浮力、水阻力、空气阻力要用的数据（溢出高度、按小块的体积矩）。
    pub hydro: crate::hydro::Hydro,
    /// 有力提供者的格子（局部坐标、方块）。
    pub active: Vec<(glam::IVec3, world::BlockId)>,
    /// 方块改过几次（渲染端看到变了才重新出网格、光照）。
    pub blocks_version: u32,
    /// 溢出高度重算过几次（渲染端看到变了才重新传干格子表）。
    pub dry_version: u32,
    /// 上一步船中心那一列的水面（局部高度，沿溢出高度的"上"）；附近没水是 −∞。
    pub water_level: f64,
}

/// 局部 → 世界的变换（给渲染、射线用）：世界点 = origin + rot·局部点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub origin: DVec3,
    pub rot: DQuat,
}

impl Pose {
    #[inline]
    pub fn to_world(&self, p: DVec3) -> DVec3 {
        self.origin + self.rot * p
    }

    #[inline]
    pub fn to_local(&self, p: DVec3) -> DVec3 {
        self.rot.inverse() * (p - self.origin)
    }

    /// 两个位姿之间插值（t = 0 是 a，1 是 b）。
    pub fn lerp(a: &Pose, b: &Pose, t: f64) -> Pose {
        Pose { origin: a.origin.lerp(b.origin, t), rot: a.rot.slerp(b.rot, t) }
    }
}
