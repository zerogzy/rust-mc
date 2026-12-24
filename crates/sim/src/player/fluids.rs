//! 玩家在模组流体里（openspec 变更 mod-fluids，design.md D5）。照 NeoForge 26.3 `EntityFluidInteraction`、`Entity`、
//! `LivingEntity`、`Player`、`LocalPlayer` 的补丁。
//!
//! 真的水和岩浆还记在 [`Player::water`]、[`Player::lava`]、`eye_water`、`eye_lava` 里，这里只记模组流体；
//! 没碰到模组流体时下面每个判断都和只看水、岩浆时一样。

use super::{GRAVITY, Options, Player};
use crate::collide::Blocks;
use glam::DVec3;
use world::blocks::{FluidMover, FluidTypeProps, reg};

/// 一个人同时最多算几种模组流体（碰撞箱最多跨 2×2×3 格）。
const MAX: usize = 4;

/// 泡在哪些模组流体里。
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Soak {
    /// 碰到的流体的编号，0 = 空位。
    kinds: [u8; MAX],
    /// 每种泡了多深（格）。
    heights: [f64; MAX],
    /// 眼睛在哪种里（0 = 没有）。
    eye: u8,
    /// 脚那格是哪种（0 = 没有）。
    feet: u8,
}

fn ty(kind: u8) -> &'static FluidTypeProps {
    &reg().fluid_def(kind).ty
}

impl Soak {
    pub fn set_eye(&mut self, kind: u8) {
        self.eye = kind;
    }

    /// 脚那格的流体（水、岩浆也记）。
    pub fn set_feet(&mut self, kind: u8) {
        self.feet = kind;
    }

    /// 碰到一格，水面比脚高 `h`；返回第几种和到现在为止最深多少。
    pub fn touch(&mut self, kind: u8, h: f64) -> Option<(usize, f64)> {
        let i = self.kinds.iter().position(|&k| k == kind || k == 0)?;
        self.kinds[i] = kind;
        self.heights[i] = self.heights[i].max(h);
        Some((i, self.heights[i]))
    }

    /// 泡着的（深度大于 0）。
    fn iter(&self) -> impl Iterator<Item = (u8, f64)> + '_ {
        self.kinds.iter().copied().zip(self.heights).filter(|&(k, h)| k != 0 && h > 0.0)
    }

    /// 像水的最深多少。
    pub fn waterlike(&self) -> f64 {
        self.iter().filter(|&(k, _)| ty(k).is_water_like).map(|x| x.1).fold(0.0, f64::max)
    }

    /// 不像水的最深多少。
    fn others(&self) -> f64 {
        self.iter().filter(|&(k, _)| !ty(k).is_water_like).map(|x| x.1).fold(0.0, f64::max)
    }

    /// 第 `i` 种的推力系数；不推人的是 None。
    pub fn push_scale(&self, i: usize) -> Option<f64> {
        let k = self.kinds[i];
        (k != 0 && ty(k).can_push_entity).then(|| ty(k).motion_scale)
    }
}

/// 累计推力的格子数：水、岩浆、模组流体。
pub(super) const PUSHES: usize = 2 + MAX;

impl Player {
    /// `Entity.isInWater`：在水里，或者在像水的流体里。
    pub fn wet(&self) -> bool {
        self.water > 0.0 || self.soak.waterlike() > 0.0
    }

    /// 在能游泳的模组流体里。
    pub(super) fn in_swimmable(&self) -> bool {
        self.soak.iter().any(|(k, _)| ty(k).can_swim)
    }

    /// `Player.updateIsUnderwater`：眼睛在能游泳的流体里。
    pub(super) fn eye_swims(&self) -> bool {
        self.eye_water || self.soak.eye != 0 && ty(self.soak.eye).can_swim
    }

    /// 眼睛在水或者像水的流体里（挖得慢、游动的体力）。
    pub fn eye_in_waterlike(&self) -> bool {
        self.eye_water || self.soak.eye != 0 && ty(self.soak.eye).is_water_like
    }

    /// 眼睛在能游泳的模组流体里（`IEntityExtension.canStartSwimming`；水照原版看上一刻的 `under`）。
    pub(super) fn eye_in_swimmable(&self) -> bool {
        self.soak.eye != 0 && ty(self.soak.eye).can_swim
    }

    /// 脚那格的流体能不能游泳（没有流体 = 不能）。
    pub(super) fn feet_swims(&self) -> bool {
        self.soak.feet != 0 && ty(self.soak.feet).can_swim
    }

    /// `LivingEntity.shouldTravelInFluid`（不看飞行）：在水或岩浆里，或者泡在脚那格的模组流体里。
    pub(super) fn travels_in_fluid(&self) -> bool {
        self.lava > 0.0 || self.wet() || self.soak.iter().any(|(k, _)| k == self.soak.feet)
    }

    /// 跳跃键在流体里往上浮（`LivingEntity.aiStep`）：没踩着地，或者深过 0.4（`getFluidJumpThreshold`）。
    pub(super) fn floats_up(&self) -> bool {
        let deep = self.water.max(self.soak.waterlike()).max(self.lava).max(self.soak.others());
        // 水和岩浆都碰到时原版只看岩浆有多深
        let deep = if self.lava > 0.0 && self.soak.others() <= 0.0 { self.lava } else { deep };
        !self.flying && deep > 0.0 && (!self.grounded() || deep > 0.4)
    }

    /// 模组流体自己的移动（`FluidType.move`）；返回真表示处理了。
    pub(super) fn move_in_mod_fluid(&mut self, w: &impl Blocks, input: DVec3, opts: &Options) -> bool {
        let kinds = self.soak;
        kinds.iter().any(|(k, _)| ty(k).movement.is_some_and(|f| f(&mut Mover { p: self, w, opts }, input, GRAVITY)))
    }
}

struct Mover<'a, W> {
    p: &'a mut Player,
    w: &'a W,
    opts: &'a Options,
}

impl<W: Blocks> FluidMover for Mover<'_, W> {
    fn delta(&self) -> DVec3 {
        self.p.delta
    }
    fn set_delta(&mut self, v: DVec3) {
        self.p.delta = v;
    }
    fn sprinting(&self) -> bool {
        self.p.sprinting
    }
    fn on_ground(&self) -> bool {
        self.p.grounded()
    }
    fn move_relative(&mut self, speed: f32, input: DVec3) {
        self.p.move_relative(speed, input);
    }
    fn do_move(&mut self) {
        self.p.do_move(self.w, self.p.delta, self.opts);
    }
}
