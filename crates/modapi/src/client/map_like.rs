//! 拿法和地图一样的物品（openspec 变更 cc-system-devices-mod，规格 mod-map-like-items）：副手空着时两只手捧着，不空时一只手拿着，
//! 画面由模组给。照 CC: Tweaked 的 `ItemMapLikeRenderer`（它自己接 `RenderHandEvent`，把原版画地图的那几步抄了一遍）；
//! 这里引擎摆好手和胳膊，模组只管画面。

use super::render::RenderContent;
use super::texture::NativeImage;
use crate::{ItemKey, Registrar, Stack};
use glam::Mat4;

/// 这一帧画什么。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapPicture {
    /// 变了才重画（[`MapLikeItem::paint`]）。
    pub version: u64,
    /// 接在引擎摆好的手的位置后面（`renderItem` 拿到的那个变换）。
    pub pose: Mat4,
    /// 画面占的地方：x0 y0 x1 y1，y 向下。
    pub rect: [f32; 4],
}

pub trait MapLikeItem: Send + Sync + 'static {
    /// 每帧问一次；None 是只画手。`time` 是世界时间。
    fn picture(&self, s: &Stack, time: u64) -> Option<MapPicture>;
    /// 画一张，满亮度。大小最好不变，变了要在图集里另找地方。`read` 按完整 id 读资源里的 png。
    fn paint(&self, s: &Stack, time: u64, read: &dyn Fn(&str) -> Option<NativeImage>) -> Option<NativeImage>;
}

impl RenderContent {
    /// 这一叠登记过的画面。
    pub fn map_like(&self, s: &Stack) -> Option<&dyn MapLikeItem> {
        self.map_like.iter().find(|(k, _)| k.item == s.id).map(|(_, m)| &**m)
    }
}

pub trait MapLikeRegistrar {
    /// 第一人称拿着 `item` 时照地图那样拿，画面是 `m` 给的。
    fn register_map_like(&mut self, item: ItemKey, m: impl MapLikeItem);
}

impl MapLikeRegistrar for Registrar<'_> {
    fn register_map_like(&mut self, item: ItemKey, m: impl MapLikeItem) {
        self.ext::<RenderContent>().map_like.push((item, Box::new(m)));
    }
}
