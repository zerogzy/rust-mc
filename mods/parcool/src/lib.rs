//! 跑酷（ParCool，`parcool`）：疾跑、躲闪、翻滚、撑越、猫挂、跑墙、滑墙、挂杠、趴下……和它们的体力、动作、声音
//! （openspec 变更 parcool-mod，`specs/parcool`）。
//!
//! 移植自 alRex-U/ParCool（1.21.1，3.4.3.3，许可证在 assets/parcool/LICENSE.txt）com/alrex/parcool/：
//! common/action/**（`action`）、client/animation/**（`anim`）、client/hud/impl/LightStaminaHUD.java（`hud`）、
//! client/input/KeyBindings.java（`keys`）。
//! 改动：没有滑索、绳索、钩子方块、“不竭”药水、服务器限制和设置界面；配置写死成整合包的值。

pub mod action;
mod anim;
mod hud;
mod keys;

use action::Parkour;
use modapi::client::render::RenderRegistrar;
use modapi::client::{ClientRegistrar, FOOD_LEVEL};
use modapi::{ModDef, Registrar};
use std::sync::{Arc, Mutex, PoisonError};

/// 跑酷。
pub static MOD: ModDef = ModDef { id: "parcool", deps: &[], init };

macro_rules! bundled {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../", $path)))),*]
    };
}

/// 自带的资源：语言文件、声音、体力条的贴图。
pub static RESOURCES: &[(&str, &[u8])] = bundled![
    "assets/parcool/lang/en_us.json",
    "assets/parcool/lang/zh_cn.json",
    "assets/parcool/sounds.json",
    "assets/parcool/sounds/grabbing.ogg",
    "assets/parcool/sounds/jumping.ogg",
    "assets/parcool/sounds/landing.ogg",
    "assets/parcool/sounds/roll_and_dodge.ogg",
    "assets/parcool/sounds/sliding_1.ogg",
    "assets/parcool/sounds/sliding_2.ogg",
    "assets/parcool/sounds/sliding_3.ogg",
    "assets/parcool/sounds/wallrun_and_running.ogg",
    "assets/parcool/textures/gui/stamina_bar.png",
];

fn init(r: &mut Registrar) {
    let bound = keys::register(r);
    r.player_extension(move || Box::new(Parkour::new(bound.clone())));
    r.register_player_animation(anim::Animation);
    let bar: Arc<Mutex<hud::Stamina>> = Arc::default();
    let ticked = bar.clone();
    r.on_client_tick(move |t| ticked.lock().unwrap_or_else(PoisonError::into_inner).tick(t.player));
    r.register_layer_above(FOOD_LEVEL, "parcool:stamina", move |g, ctx| bar.lock().unwrap_or_else(PoisonError::into_inner).draw(g, ctx));
}
