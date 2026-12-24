//! AppleSkin（`appleskin`）：照 26.3 NeoForge 版 3.0.10 的 jar 移植（openspec 变更 mod-client-ui，design.md D9，`specs/appleskin`）。
//!
//! - HUD：六个层（[`hud`]），照 `squeek.appleskin.client.HUDOverlayHandler.register` 的先后注册；每刻的闪烁照 `onClientTick`。
//! - 食物提示框（[`tooltip`]）：照 `TooltipOverlayHandler`。
//! - 食物数据（[`food`]）：照 `squeek.appleskin.helpers.FoodHelper`。
//! - 配置 `appleskin-client.toml`（[`config`]）：照 `squeek.appleskin.ModConfig`。
//!
//! 贴图（`appleskin:textures/icons.png`、精灵 `appleskin:tooltip_hunger_outline`）和语言文件从 `run/mods/` 里的 jar 读。

pub mod config;
pub mod food;
pub mod hud;
pub mod tooltip;

use modapi::client::ClientRegistrar;
use modapi::{ModDef, Registrar};

/// AppleSkin 模组。
pub static MOD: ModDef = ModDef { id: "appleskin", deps: &[], init };

/// 移植时对照的 jar 版本（MANIFEST.MF 的 Implementation-Version）。
pub const JAR_VERSION: &str = "3.0.10+mc26.3";

/// 声明从 jar 读资源，注册六个 HUD 层、客户端每刻处理器和提示框处理器。
pub fn init(r: &mut Registrar) {
    r.resources_from_jar(JAR_VERSION);
    let cfg = config::Config::register(r);
    let state = hud::State::shared(cfg.clone());
    hud::register(r, &state);
    // `HUDOverlayHandler.onClientTick`
    r.on_client_tick(move |_| hud::lock(&state).on_client_tick());
    // `TooltipOverlayHandler.gatherTooltips`
    r.on_gather_tooltip(move |ev| tooltip::gather(&cfg, ev));
}
