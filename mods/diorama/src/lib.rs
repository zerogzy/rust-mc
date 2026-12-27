//! 世界地图和小地图（`diorama`）：远处是整个世界的底图，近处是 Diorama 的斜看小模型
//! （openspec 变更 diorama-mod，`specs/diorama`）。
//!
//! 画法照 Diorama（MIT，许可证在 `assets/diorama/LICENSE.txt`），界面是自己做的，没有对着原件逐项移植。
//! 图块在后台算（bake），显存里放多少、缺了拿什么顶着归 tiles 管；screen 是大地图的界面。
//! 地图关着、小地图也关着时什么都不做。

mod bake;
mod config;
mod looks;
mod map;
mod pen;
mod pins;
mod places;
mod screen;
mod tiles;
mod tool;
mod waypoints;

use map::{Map, MapScreen};
use modapi::client::cli::CliRegistrar;
use modapi::client::event::{ClientEvents, ClientTickPost};
use modapi::client::frame::{RenderFramePost, RenderFramePre};
use modapi::client::gui_layer::{GuiLayers, LayerAt};
use modapi::client::texture::TextureRegistrar;
use modapi::client::{ClientRegistrar, KeyMapping};
use modapi::{ModDef, Prio, Registrar};
use std::sync::{Arc, Mutex, MutexGuard};

#[doc(hidden)]
pub use bake::tint_grid;
pub use config::Config;
/// 场景测试用。
pub use screen::Screen as MapView;

/// 世界地图和小地图。
pub static MOD: ModDef = ModDef { id: "diorama", deps: &[], init };

macro_rules! bundled {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../", $path)))),*]
    };
}

pub static RESOURCES: &[(&str, &[u8])] = bundled![
    "assets/diorama/lang/en_us.json",
    "assets/diorama/lang/zh_cn.json",
    "assets/diorama/textures/frame/classic.png",
    "assets/diorama/textures/frame/pixel.png",
    "assets/diorama/textures/icon/animals.png",
    "assets/diorama/textures/icon/bed.png",
    "assets/diorama/textures/icon/danger.png",
    "assets/diorama/textures/icon/farm.png",
    "assets/diorama/textures/icon/home.png",
    "assets/diorama/textures/icon/mine.png",
    "assets/diorama/textures/icon/portal.png",
    "assets/diorama/textures/icon/storage.png",
    "assets/diorama/textures/icon/treasure.png",
    "assets/diorama/textures/icon/villagers.png",
];

pub(crate) type Shared = Arc<Mutex<Map>>;

pub(crate) fn lock(m: &Mutex<Map>) -> MutexGuard<'_, Map> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// USB HID 用法码：M、B、U、=、-
const KEYS: [(&str, i32); 5] = [("map", 16), ("new_point", 5), ("points", 24), ("zoom_in", 46), ("zoom_out", 45)];

fn init(r: &mut Registrar) {
    let map: Shared = Arc::default();
    let m = map.clone();
    r.on_config_dir(move |dir| lock(&m).set_config_dir(dir));
    r.register_dynamic_textures(pins::picture);
    r.register_cli_tool("map-bake", tool::map_bake);
    r.register_cli_tool("map-world", tool::map_world);

    // 冲突上下文不写 InGame：开着地图时还要认得出打开它的键（`KeyMapping::matches`）；有界面时本来就不记点击
    let keys = KEYS.map(|(name, key)| r.register_key_mapping(KeyMapping::new(&format!("key.diorama.{name}"), key, "diorama:diorama")));
    let screens = r.screens();
    let m = map.clone();
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        let [open, new, points, zoom_in, zoom_out] = &keys;
        for (k, d) in [(zoom_in, 1), (zoom_out, -1)] {
            while k.consume_click() {
                lock(&m).zoom_by(d);
            }
        }
        for (k, start) in [(open, map::Start::Map), (new, map::Start::NewPoint), (points, map::Start::Points)] {
            while k.consume_click() {
                if t.in_world && lock(&m).open(start) {
                    screens.open(Box::new(MapScreen::new(m.clone(), open.clone(), screens.clone())));
                }
            }
        }
    });

    let m = map.clone();
    r.on_client::<RenderFramePre>(Prio::Normal, move |f| lock(&m).begin_frame(f));
    let m = map.clone();
    r.add_gui_layer(LayerAt::AboveAll, "diorama:minimap", move |g, _| lock(&m).draw_hud(g));
    r.on_client::<RenderFramePost>(Prio::Normal, move |f| lock(&map).end_frame(f));
}
