//! 模组换玩家模型的动作（openspec 变更 parcool-mod，design.md D2）。
//!
//! 原件是 Mixin 改 `PlayerModel.setupAnim`、`PlayerRenderer.setupRotations`，加上 `ViewportEvent.ComputeCameraAngles`；
//! 这里合成一份，最多一个。

use super::render::{HumanoidPose, Mat4};
use crate::player::Player;

/// 摆姿势时要知道的。角度都是度。
pub struct AnimationCtx<'a> {
    pub player: &'a Player,
    pub partial_tick: f32,
    /// `ageInTicks`。
    pub age: f32,
    /// 走路摆动的位置和幅度（`limbSwing`、`limbSwingAmount`）。
    pub limb_swing: f32,
    pub limb_swing_amount: f32,
    /// 头相对身体的朝向（`netHeadYaw`）、俯仰（`headPitch`）。
    pub net_head_yaw: f32,
    pub head_pitch: f32,
    /// 正在挥右手（`attackTime > 0`）。
    pub attacking: bool,
    /// 身体的朝向（插过值）。
    pub body_rot: f32,
}

/// 玩家模型的动作。模型那三个只在第三人称调。
pub trait PlayerAnimation: Send + Sync {
    /// `setupAnim` 之前，部位都在起始位置；返回真 = 不跑原版的 `setupAnim`。
    fn pre(&self, _ctx: &AnimationCtx, _pose: &mut HumanoidPose) -> bool {
        false
    }
    /// `setupAnim` 之后。
    fn post(&self, _ctx: &AnimationCtx, _pose: &mut HumanoidPose) {}
    /// 整个身体怎么转（模型翻转之前，Y 朝上，单位是格）：`vanilla` 是原版 `setupRotations` 的结果。
    fn rotate(&self, _ctx: &AnimationCtx, vanilla: Mat4) -> Mat4 {
        vanilla
    }
    /// 第一人称的镜头：给原来的俯仰，返回 (俯仰, 翻滚)。
    fn camera(&self, _player: &Player, _partial_tick: f32, x_rot: f32) -> (f32, f32) {
        (x_rot, 0.0)
    }
    /// 这时候第一人称要换成从背后看。
    fn detached(&self, _player: &Player) -> bool {
        false
    }
}

/// 登记的动作，记着是谁的。
#[derive(Default)]
pub struct AnimationSlot(Option<(&'static str, Box<dyn PlayerAnimation>)>);

impl AnimationSlot {
    /// 已经有一个时报错，报错里有两个模组的 id。
    pub fn register(&mut self, mod_id: &'static str, a: Box<dyn PlayerAnimation>) -> Result<(), String> {
        if let Some((old, _)) = &self.0 {
            return Err(format!("模组 {old} 和 {mod_id} 都登记了玩家模型的动作，只能有一个"));
        }
        self.0 = Some((mod_id, a));
        Ok(())
    }

    pub fn get(&self) -> Option<&dyn PlayerAnimation> {
        self.0.as_ref().map(|a| &*a.1)
    }
}
