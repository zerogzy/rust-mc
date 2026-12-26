//! 配方查看（Just Enough Items 的样子和操作，`jei`）：容器界面右边的物品列表和搜索框，左边的书签和查询历史，配方窗口
//! （openspec 变更 jei-mod，`specs/jei`）。
//!
//! 外观、尺寸、操作照 JEI 19（1.21.1，MIT，见 `LICENSE-JEI.txt`）的 mezz/jei/gui 和 library/plugins/vanilla，
//! 代码按本项目自己的界面写。读容器界面、摆配方走 [`modapi::client::overlay`]，不用 Mixin 和自己的网络包。

mod config;
#[cfg(test)]
mod fake;
mod overlay;
pub mod recipes;
mod search;
mod view;

use modapi::client::ClientRegistrar;
use modapi::client::event::ClientEvents;
use modapi::{ModDef, Registrar};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use config::Config;
pub use overlay::Jei;

/// 配方查看。
pub static MOD: ModDef = ModDef { id: "jei", deps: &[], init };

macro_rules! resources {
    ($($n:literal)*) => {
        /// 自带的贴图和文字。
        pub static RESOURCES: &[(&str, &[u8])] = &[
            ("assets/jei/lang/zh_cn.json", include_bytes!("../assets/jei/lang/zh_cn.json")),
            ("assets/jei/lang/en_us.json", include_bytes!("../assets/jei/lang/en_us.json")),
            $((concat!("assets/jei/textures/gui/sprites/", $n, ".png"), include_bytes!(concat!("../assets/jei/textures/gui/sprites/", $n, ".png")).as_slice())),*
        ];
    };
}
resources! {
    "slot" "output_slot" "tab_selected" "tab_unselected" "recipe_arrow" "recipe_arrow_filled" "recipe_plus_sign"
    "button_disabled" "button_enabled" "button_highlight" "button_pressed" "button_pressed_highlight"
    "catalyst_tab" "recipe_options_tab" "gui_background" "recipe_catalyst_slot_background" "search_background" "single_recipe_background"
    "arrow_next" "arrow_previous" "bookmarks_first" "craftable_first" "config_button" "config_button_cheat"
    "bookmark_button_disabled" "bookmark_button_enabled" "history_button_disabled" "history_button_enabled"
    "flame" "flame_empty" "list_badge" "recipe_bookmark" "recipe_transfer" "shapeless_icon"
}

/// 自带的精灵有多大（PNG 文件头里的宽高）。
fn sprite_size(name: &str) -> (i32, i32) {
    let end = format!("/{name}.png");
    RESOURCES.iter().find(|(n, _)| n.ends_with(&end)).map_or((0, 0), |(_, b)| {
        let at = |i: usize| i32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        (at(16), at(20))
    })
}

/// 配置目录，读完配置才有。
type Dir = Arc<Mutex<Option<PathBuf>>>;

fn init(r: &mut Registrar) {
    let dir = Dir::default();
    let d = dir.clone();
    r.on_config_dir(move |p| *d.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.to_owned()));
    let screens = r.screens();
    r.register_container_overlay(Jei::new(dir, screens));
}
