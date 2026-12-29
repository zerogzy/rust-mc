//! 模组按帧画骨骼模型（openspec 变更 pointblank-mod，规格 mod-models）。
//!
//! 原版模组用 `RenderLevelStageEvent`、`RenderHandEvent` 和自己的 `RenderType` 画；这里合成一个每帧事件 [`RenderModels`]，
//! 给相机和一个画板 [`ModelCanvas`]。物品当立体模型画的登记 [`ItemRenderer`]（照 `IClientItemExtensions.getCustomRenderer`）。

use super::LocalPlayer;
use super::event::ClientEvent;
use super::geo_model::GeoModel;
pub use super::render::{ItemDisplayContext, Light, Mat4, Vec3};
use crate::{BlockId, DVec3, Hooks, Registrar, Stack};
use std::collections::HashMap;
use std::sync::Arc;

/// 画在哪一层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelLayer {
    World,
    /// 第一人称手上，压在世界前面，用手的视野。
    Hands,
    /// 只投影子。
    Shadow,
    /// 界面里，在界面的字和图标下面。
    Panel,
}

/// 用哪张贴图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelTexture<'a> {
    /// 模型登记时写的那张。
    Own,
    /// `<命名空间>:<路径>`，带 `.png`。
    Path(&'a str),
    /// 自己的皮肤。
    Skin,
    White,
}

/// 画一个模型。
pub struct ModelDraw<'a> {
    pub layer: ModelLayer,
    pub model: &'a GeoModel,
    pub texture: ModelTexture<'a>,
    /// 模型 → 画的坐标：世界和手上的相对相机、朝向是世界的；界面里是界面像素。
    pub root: Mat4,
    /// 每根骨头 → 模型（单位是格，含父骨头的）。
    pub bones: &'a [Mat4],
    /// 假的那根不画。
    pub shown: &'a [bool],
    pub light: Light,
    /// 红、绿、蓝乘上去；第四个是往白里混多少。
    pub tint: [f32; 4],
    /// 不受光照。
    pub glow: bool,
}

/// 投影好的一个顶点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadVertex {
    /// 裁剪空间。
    pub pos: [f32; 4],
    /// 贴图的，和遮罩的。
    pub uv: [f32; 4],
    pub color: [f32; 4],
    /// 1 = 被方块挡住，2 = 按遮罩抠掉。
    pub flags: u32,
}

/// 画板。画的东西只在这一帧出现。
pub trait ModelCanvas {
    fn model(&mut self, d: &ModelDraw);
    /// 现在画了几件，给 [`hole`](Self::hole) 用。
    fn mark(&self) -> usize;
    /// 从第 `first` 件起，手上画的东西都在镜片那里开个洞。矩阵：画的坐标 → 镜片坐标，近的一头和远的一头；`round` 是圆的。
    fn hole(&mut self, first: usize, near: Mat4, far: Mat4, round: bool);
    /// 一串四边形，四个顶点一个；`add` 是叠亮，`mask` 是遮罩贴图。
    fn quads(&mut self, texture: ModelTexture, mask: Option<&str>, add: bool, quads: &[QuadVertex]);
    /// 同上，铺在界面里的模型下面。
    fn back(&mut self, texture: ModelTexture, add: bool, quads: &[QuadVertex]);
    /// [`ModelLayer::Panel`] 用的投影：界面坐标 → 裁剪空间。
    fn panel(&mut self, projection: Mat4);
}

/// 从哪看。
#[derive(Clone, Copy, Debug)]
pub struct ModelCamera {
    pub pos: DVec3,
    /// 相对相机的世界 → 相机空间（含走路晃动）。
    pub view: Mat4,
    /// 相对相机的世界 → 裁剪空间。
    pub clip: Mat4,
    /// 竖直视野（弧度）。
    pub fov: f32,
    pub aspect: f32,
    /// 照在玩家手上的光：玩家眼睛那一格的，不是镜头那一格的。
    pub light: Light,
}

/// 每帧画骨骼模型。
pub struct Models<'a> {
    pub player: &'a dyn LocalPlayer,
    pub partial_tick: f32,
    pub camera: ModelCamera,
    /// 要画第一人称的手：第一人称、没藏起来。
    pub first_person: bool,
    /// 第三人称里自己的右手、左手拿东西的位置（相对相机）；只投影子的那一遍也给。
    pub hands: Option<[Mat4; 2]>,
    /// 身体看得见；假 = 只投影子。
    pub body_seen: bool,
    /// 有没有影子要画。
    pub shadows: bool,
    /// 手的竖直视野（弧度），可以改；[`ModelLayer::Hands`] 用改完的。
    pub hand_fov: f32,
    /// 界面缩放以后屏幕多大（没取整），给 [`ModelLayer::Panel`]、[`ModelCanvas::back`] 换算用。
    pub gui: [f32; 2],
    pub light_at: &'a dyn Fn(DVec3) -> Light,
    pub canvas: &'a mut dyn ModelCanvas,
}

/// 订阅用的名字：`r.on_client::<RenderModels>(…)`。
pub struct RenderModels;
impl ClientEvent for RenderModels {
    type Of<'a> = Models<'a>;
}

/// 手的投影（反向无穷远，近处压到最前），给自己投影的四边形用。
pub fn hand_projection(fov: f32, aspect: f32) -> Mat4 {
    let mut m = Mat4::perspective_infinite_reverse_rh(fov, aspect, 0.05);
    // 同 `gfx::hand_front`：深度压进最近的一成
    m = Mat4::from_cols(glam::Vec4::X, glam::Vec4::Y, glam::Vec4::Z * HAND_DEPTH, glam::vec4(0.0, 0.0, 1.0 - HAND_DEPTH, 1.0)) * m;
    m
}
const HAND_DEPTH: f32 = 0.1;

/// 一种物品的立体画法：掉在地上、展示框里、别人手里、`WorldGraphics::item` 都用它。界面图标不用。
pub trait ItemRenderer: Send + Sync + 'static {
    /// 这个场合的摆放（含把模型挪到中心的平移）。
    fn transform(&self, s: &Stack, display: ItemDisplayContext) -> Mat4;
    /// 画一叠；`pose` 已经含摆放。
    fn render(&self, g: &mut dyn ModelCanvas, layer: ModelLayer, s: &Stack, pose: &Mat4, light: Light);
    /// 自己拿着时由模组在 [`RenderModels`] 里画，引擎不画手和手里的它；`first_person` 是第一人称的手。
    fn owns_hand(&self, _s: &Stack, _first_person: bool) -> bool {
        false
    }
}

/// 登记的全部。
#[derive(Default)]
pub struct ItemRenderers(HashMap<BlockId, Arc<dyn ItemRenderer>>);

impl ItemRenderers {
    pub fn get(hooks: &Hooks, id: BlockId) -> Option<&dyn ItemRenderer> {
        hooks.ext::<Self>()?.0.get(&id).map(|r| &**r)
    }
}

/// 给 [`Registrar`] 加上登记的方法。
pub trait ModelRegistrar {
    /// 物品 `item`（[`Stack::id`]）由 `r` 画；同一种登记几次用最后一次的。
    fn register_item_renderer(&mut self, item: BlockId, r: Arc<dyn ItemRenderer>);
}

impl ModelRegistrar for Registrar<'_> {
    fn register_item_renderer(&mut self, item: BlockId, r: Arc<dyn ItemRenderer>) {
        self.ext::<ItemRenderers>().0.insert(item, r);
    }
}
