//! 方块实体渲染器（openspec 变更 mod-menus，design.md D10）。
//!
//! 照 26.3 `BlockEntityRenderer`（`submit`、`getViewDistance`）和 NeoForge `EntityRenderersEvent.RegisterRenderers.registerBlockEntityRenderer`。
//! 有意不照搬的地方：没有单独的渲染状态对象，渲染器直接拿这一帧的只读数据，用世界画图接口 [`WorldGraphics`] 画。

use super::render::{Light, WorldGraphics};
use crate::{BlockId, Hooks, IVec3, Registrar, Slot};
use glam::Mat4;
use sim::block_entity::BlockEntityData;

/// 画多远以内的（`BlockEntityRenderer.getViewDistance` 的默认值，按方块中心到相机算）。
pub const VIEW_DISTANCE: f64 = 64.0;

/// 渲染器这一次要画的方块实体。
pub struct BlockEntityRenderCtx<'a> {
    pub pos: IVec3,
    pub state: BlockId,
    /// 格子里的东西。
    pub items: &'a [Slot],
    /// `BlockEntity::data`：引擎给每个方块实体留的四个小数。
    pub numbers: &'a [u16; 4],
    /// 世界走过的刻数。
    pub game_time: u64,
    /// 这一帧在这一刻里的进度，0..1。
    pub partial_tick: f32,
    /// 这一格的光照。
    pub light: Light,
    /// 以这一格的角为原点的矩阵（1 = 一格）。
    pub pose: Mat4,
    #[doc(hidden)]
    pub extra: &'a sim::block_entity::Extra,
}

impl BlockEntityRenderCtx<'_> {
    /// 方块实体自己的数据；类型没有写数据、或者不是 `T` 时是 None。
    pub fn data<T: BlockEntityData>(&self) -> Option<&T> {
        self.extra.get()
    }
}

type RenderFn = Box<dyn Fn(&mut dyn WorldGraphics, &BlockEntityRenderCtx) + Send + Sync>;

/// 模组注册的方块实体渲染器，按类型的完整 id。
#[derive(Default)]
pub struct BlockEntityRenderers(Vec<(String, RenderFn)>);

impl BlockEntityRenderers {
    /// 建好的事件总线里的那份；没有模组注册时是 None。
    pub fn of(hooks: &Hooks) -> Option<&Self> {
        hooks.ext::<Self>().filter(|r| !r.0.is_empty())
    }

    /// 类型 `id` 的渲染器（同一种注册几次取最后一个，照原版的表后放的盖掉先放的）。
    pub fn get(&self, id: &str) -> Option<&(dyn Fn(&mut dyn WorldGraphics, &BlockEntityRenderCtx) + Send + Sync)> {
        self.0.iter().rev().find(|r| r.0 == id).map(|r| &*r.1)
    }

    /// 注册过渲染器的类型 id。
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|r| r.0.as_str())
    }
}

/// 给 [`Registrar`] 加上注册方块实体渲染器的方法（`use modapi::client::block_entity::BlockEntityRendererRegistrar;`）。
pub trait BlockEntityRendererRegistrar {
    /// 给方块实体类型 `id`（完整 id）注册渲染器。没有这种类型时启动后写一条警告。
    fn register_block_entity_renderer(&mut self, id: &str, f: impl Fn(&mut dyn WorldGraphics, &BlockEntityRenderCtx) + Send + Sync + 'static);
}

impl BlockEntityRendererRegistrar for Registrar<'_> {
    fn register_block_entity_renderer(&mut self, id: &str, f: impl Fn(&mut dyn WorldGraphics, &BlockEntityRenderCtx) + Send + Sync + 'static) {
        self.ext::<BlockEntityRenderers>().0.push((id.to_owned(), Box::new(f)));
    }
}
