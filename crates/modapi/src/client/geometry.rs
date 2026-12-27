//! 往世界里提交自己的几何（openspec 变更 effortless-mod，design.md D6），照 NeoForge `SubmitCustomGeometryEvent`。

use super::event::ClientEvent;
use super::render::{Light, WorldGraphics};
use crate::{BlockId, Stack};
use crate::player::Player;
use glam::{DVec3, IVec3, Vec3};
use sim::mob::Mob;

/// 每帧画实体以后触发。画的坐标都相对 `camera`，朝向是世界的朝向。
pub struct SubmitGeometry<'a> {
    /// 相机的世界坐标。
    pub camera: DVec3,
    /// 玩家的视线（世界里的字拿它朝向相机）。
    pub look: Vec3,
    pub partial_tick: f32,
    /// 查一格的光照。
    pub light: &'a dyn Fn(IVec3) -> Light,
    /// 客户端看得到的生物（`ClientLevel.entitiesForRendering`）。
    pub mobs: &'a [Mob],
    /// 准星指着哪一只（`Minecraft.crosshairPickEntity`），0 = 没有。
    pub aimed: u32,
    /// 准星指着哪一格方块、是什么（`Minecraft.hitResult`）。
    pub hit: Option<(IVec3, BlockId)>,
    pub player: &'a Player,
    /// 主手、副手里的东西。
    pub held: [Option<Stack>; 2],
    pub graphics: &'a mut dyn WorldGraphics,
}

/// 订阅用的名字：`r.on_client::<SubmitCustomGeometry>(…)`。
pub struct SubmitCustomGeometry;
impl ClientEvent for SubmitCustomGeometry {
    type Of<'a> = SubmitGeometry<'a>;
}
