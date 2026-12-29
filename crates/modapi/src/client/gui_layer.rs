//! HUD 的完整层顺序和层事件（openspec 变更 mod-client-events，design.md D6），照 NeoForge 26.3 `VanillaGuiLayers`、
//! `RegisterGuiLayersEvent`、`RenderGuiLayerEvent`。
//!
//! 和 [`ClientRegistrar::register_layer_above`](super::ClientRegistrar::register_layer_above) 不同，这里每个原版层都能当锚点。
//! 两边插进来的层在同一张表里。

use super::{ClientContent, GuiGraphics, Layer, LayerCtx};
use crate::Registrar;

/// 原版的层，先画的在前（`VanillaGuiLayers`）。本项目没有的（字幕、玩家列表等）也在，当锚点、发事件，不画东西。
pub const VANILLA_LAYERS: [&str; 24] = [
    "minecraft:camera_overlays",
    CROSSHAIR,
    "minecraft:after_camera_decorations",
    HOTBAR,
    super::PLAYER_HEALTH,
    ARMOR_LEVEL,
    super::FOOD_LEVEL,
    "minecraft:vehicle_health",
    AIR_LEVEL,
    CONTEXTUAL_INFO_BAR_BACKGROUND,
    EXPERIENCE_LEVEL,
    CONTEXTUAL_INFO_BAR,
    SELECTED_ITEM_NAME,
    "minecraft:spectator_tooltip",
    EFFECTS,
    BOSS_OVERLAY,
    SLEEP_OVERLAY,
    "minecraft:demo_overlay",
    SCOREBOARD_SIDEBAR,
    OVERLAY_MESSAGE,
    TITLE,
    CHAT,
    "minecraft:tab_list",
    "minecraft:subtitle_overlay",
];

pub const CAMERA_OVERLAYS: &str = VANILLA_LAYERS[0];
pub const CROSSHAIR: &str = "minecraft:crosshair";
pub const HOTBAR: &str = "minecraft:hotbar";
pub const ARMOR_LEVEL: &str = "minecraft:armor_level";
pub const AIR_LEVEL: &str = "minecraft:air_level";
pub const CONTEXTUAL_INFO_BAR_BACKGROUND: &str = "minecraft:contextual_info_bar_background";
pub const EXPERIENCE_LEVEL: &str = "minecraft:experience_level";
pub const SELECTED_ITEM_NAME: &str = "minecraft:selected_item_name";
pub const CONTEXTUAL_INFO_BAR: &str = "minecraft:contextual_info_bar";
pub const BOSS_OVERLAY: &str = "minecraft:boss_overlay";
pub const EFFECTS: &str = "minecraft:effects";
pub const SLEEP_OVERLAY: &str = "minecraft:sleep_overlay";
pub const SCOREBOARD_SIDEBAR: &str = "minecraft:scoreboard_sidebar";
pub const OVERLAY_MESSAGE:&str = "minecraft:overlay_message";
pub const TITLE: &str = "minecraft:title";
pub const CHAT: &str = "minecraft:chat";

/// 插在哪里。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerAt<'a> {
    Above(&'a str),
    Below(&'a str),
    AboveAll,
    BelowAll,
}

/// 给 [`Registrar`] 加上插 HUD 层的方法（`use modapi::client::gui_layer::GuiLayers;`）。锚点不存在、id 重复时启动失败，报错里含有那个 id。
pub trait GuiLayers {
    /// 后画的在上面。
    fn add_gui_layer(&mut self, at: LayerAt, id: &str, layer: impl for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync + 'static);
}

impl GuiLayers for Registrar<'_> {
    fn add_gui_layer(&mut self, at: LayerAt, id: &str, layer: impl for<'a> Fn(&mut dyn GuiGraphics, &mut LayerCtx<'a>) + Send + Sync + 'static) {
        let layer: Layer = Box::new(layer);
        if let Err(e) = self.ext::<ClientContent>().add_layer_at(at, id, layer) {
            let m = self.mod_id();
            self.error(format!("模组 {m}：{e}"));
        }
    }
}

/// 画一个 HUD 层之前、之后的事件。
pub struct LayerPre<'a> {
    /// 层的 id。
    pub layer: &'a str,
    pub g: &'a mut dyn GuiGraphics,
    pub partial_tick: f32,
    cancelled: bool,
}

impl<'a> LayerPre<'a> {
    pub fn new(layer: &'a str, g: &'a mut dyn GuiGraphics, partial_tick: f32) -> Self {
        Self { layer, g, partial_tick, cancelled: false }
    }

    /// 不画这一层（只有之前的事件有用）。
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}
