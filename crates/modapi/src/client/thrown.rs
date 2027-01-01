//! 画扔出去的物品（openspec 变更 kaleidoscope-tavern-mod），照 26.3 `ThrownItemRenderer`：默认朝着相机，这里登记过的自己画。

use super::render::{Light, WorldGraphics};
use crate::{Hooks, Registrar, Stack};
use glam::Mat4;

pub struct ThrownRenderCtx {
    pub item: Stack,
    /// 飞了几刻，带上这一帧走到哪。
    pub age: f32,
    /// 原点在它现在的位置。
    pub pose: Mat4,
    /// 俯仰、朝向（度，照 `xRot`、`yRot`）；没有朝向的是 0。
    pub rot: [f32; 2],
    /// 箭上药水的颜色（`Arrow.getColor`），没有是 −1。
    pub color: i32,
    /// 箭刚扎进去的抖动还剩几刻，减去这一帧走到哪（`ArrowRenderState.shake`），不大于 0 是不抖。
    pub shake: f32,
    pub light: Light,
}

type RenderFn = Box<dyn Fn(&mut dyn WorldGraphics, &ThrownRenderCtx) + Send + Sync>;

/// 按物品的名字（`Stack::name`：原版的不带 `minecraft:`）。
#[derive(Default)]
pub struct ThrownRenderers(Vec<(String, RenderFn)>);

impl ThrownRenderers {
    pub fn of(hooks: &Hooks) -> Option<&Self> {
        hooks.ext::<Self>()
    }

    pub fn get(&self, item: &str) -> Option<&(dyn Fn(&mut dyn WorldGraphics, &ThrownRenderCtx) + Send + Sync)> {
        self.0.iter().rev().find(|r| r.0 == item).map(|r| &*r.1)
    }
}

/// 给 [`Registrar`] 加上登记的方法。
pub trait ThrownRendererRegistrar {
    /// `item` 是完整 id。
    fn register_thrown_item_renderer(&mut self, item: &str, f: impl Fn(&mut dyn WorldGraphics, &ThrownRenderCtx) + Send + Sync + 'static);
}

impl ThrownRendererRegistrar for Registrar<'_> {
    fn register_thrown_item_renderer(&mut self, item: &str, f: impl Fn(&mut dyn WorldGraphics, &ThrownRenderCtx) + Send + Sync + 'static) {
        self.ext::<ThrownRenderers>().0.push((item.strip_prefix("minecraft:").unwrap_or(item).to_owned(), Box::new(f)));
    }
}
