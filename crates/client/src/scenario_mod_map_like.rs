//! 场景测试：像地图那样拿着的物品（`openspec/specs/mod-map-like-items/spec.md`）。

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use glam::Mat4;
use modapi::Stack;
use modapi::client::map_like::{MapLikeItem, MapPicture};
use modapi::client::texture::NativeImage;

use crate::gui::Gui;
use crate::things::Maps;

/// 记着要了几次图的画。
#[derive(Default)]
struct Picture {
    version: AtomicU64,
    painted: AtomicUsize,
}

impl MapLikeItem for Picture {
    fn picture(&self, _: &Stack, _: u64) -> Option<MapPicture> {
        Some(MapPicture { version: self.version.load(Relaxed), pose: Mat4::IDENTITY, rect: [0.0, 0.0, 8.0, 4.0] })
    }
    fn paint(&self, _: &Stack, _: u64, _: &dyn Fn(&str) -> Option<NativeImage>) -> Option<NativeImage> {
        self.painted.fetch_add(1, Relaxed);
        Some(NativeImage { width: 8, height: 4, pixels: vec![255; 8 * 4 * 4] })
    }
}

// mod-map-like-items / 像地图那样拿着的物品 / 版本变了才重画
#[test]
fn 版本变了才重画() {
    let (mut gui, mut maps, item) = (Gui::new(None, None, "zh_cn"), Maps::default(), Picture::default());
    let s = Stack::named("stick", 1).unwrap();
    let mut frame = |item: &Picture| {
        let mut out = Vec::new();
        maps.picture(&mut out, &mut gui, item, &s, 0, Mat4::IDENTITY, &Mat4::IDENTITY);
        assert!(!out.is_empty(), "画出来了");
        item.painted.load(Relaxed)
    };
    assert_eq!([frame(&item), frame(&item), frame(&item)], [1, 1, 1]);
    item.version.store(1, Relaxed);
    assert_eq!([frame(&item), frame(&item)], [2, 2]);
}
