//! 每帧事件（照 NeoForge `RenderFrameEvent.Pre`、`Post`；openspec 变更 diorama-mod，design.md D1）。
//!
//! 之前的在这一帧画 HUD 和界面之前发，之后的在都画完、交给显卡之前发。标题画面上也发，`level` 是 `None`。

use super::event::{ClientBus, ClientEvent};
use super::map_source::MapSource;
use glam::{DVec3, Mat4};
pub use jobs::Pools;
use std::path::Path;
use std::sync::Arc;

pub struct RenderFrame<'a> {
    pub level: Option<&'a mut dyn ClientLevel>,
    /// 离上一帧多久（秒）。
    pub dt: f32,
    /// 按 F1 藏起了界面，或者有整屏的界面盖着（开镜、书）。
    pub hide_gui: bool,
    /// 要传到显卡的地图图块：层号和 256×256 的 RGBA8。一帧最多 [`MAP_UPLOADS`] 块，多的丢掉。只有之后的事件里有用。
    pub map_tiles: Vec<(u32, Vec<u8>)>,
}

/// 地图图块一共几层（[`GuiGraphics::blit_map_tile`](super::GuiGraphics::blit_map_tile)）。
pub const MAP_LAYERS: u32 = 320;
/// 一帧最多传几块。
pub const MAP_UPLOADS: usize = 12;

/// 客户端看得到的世界（照 `ClientLevel` 和 `Minecraft.player`、`GameRenderer.getMainCamera` 里地图用得上的）。
pub trait ClientLevel {
    /// 没有存档的（自动测试）是 `None`。
    fn save_dir(&self) -> Option<&Path>;
    /// 最低一层。
    fn min_y(&self) -> i32;
    fn terrain(&self) -> Arc<world::terrain_gen::Terrain>;
    /// 登记的地图数据来源。
    fn map_source(&self) -> Option<Arc<dyn MapSource>>;
    /// 改过的方块，一列一份。
    fn edits(&self) -> &std::collections::HashMap<(i32, i32), Arc<world::stream::ColumnEdits>>;
    /// 上次调以后改过的列，取走。只有一个地图模组时才对。
    fn take_touched(&mut self) -> Vec<(i32, i32)>;
    /// 视距内还在加载。
    fn loading(&self) -> bool;
    /// 方块贴图的像素：16×16 的和 64×64 的，下标是模型里的贴图层号。
    fn block_textures(&self) -> [Arc<Vec<Vec<u8>>>; 2];
    fn pools(&self) -> Arc<jobs::Pools>;

    /// 玩家的位置（插值过的）、偏航（0 朝南）。
    fn player(&self) -> (DVec3, f32);
    /// 玩家死了没有。
    fn player_dead(&self) -> bool;
    /// 创造或者能用命令。
    fn may_teleport(&self) -> bool;
    /// 传送玩家；`y` 是 `None` 时落在地面上。
    fn teleport(&mut self, x: f64, y: Option<f64>, z: f64);
    /// 这一帧的相机：位置，和“相机为原点的坐标 → 裁剪空间”。没有画世界时是 `None`。
    fn camera(&self) -> Option<(DVec3, Mat4)>;
}

pub struct RenderFramePre;
impl ClientEvent for RenderFramePre {
    type Of<'a> = RenderFrame<'a>;
}
pub struct RenderFramePost;
impl ClientEvent for RenderFramePost {
    type Of<'a> = RenderFrame<'a>;
}

/// 有没有模组听每帧事件；没有时客户端不用准备。
pub fn wanted(bus: &ClientBus) -> bool {
    bus.has::<RenderFramePre>() || bus.has::<RenderFramePost>()
}
