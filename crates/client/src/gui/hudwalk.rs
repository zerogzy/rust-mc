//! 照完整的层顺序画 HUD（openspec 变更 mod-client-events，design.md D6）。
//!
//! 只有模组用新方法插了层、或订阅了层事件时才走这里（[`wanted`]），否则 `main.rs` 走原来的画法，画面不变。
//! 每一层先发画之前，没取消就画、再发画之后。本项目没有的原版层只发事件。
//! 老模块自己的叠加（建造、枪等）不是层，仍由 `main.rs` 在这之后画。

use super::Gui;
use super::canvas::Canvas;
use super::modgfx::ModGfx;
use crate::inventory::Inventory;
use crate::modclient::ClientPlayer;
use modapi::client::event::{ClientBus, GuiLayerPost, GuiLayerPre};
use modapi::client::gui_layer::*;
use modapi::client::{ClientContent, ClientLevel, FOOD_LEVEL, LayerCtx, PLAYER_HEALTH};
use sim::player::{GameMode, Player};

/// 画一帧 HUD 要的状态。
pub struct HudState<'a> {
    pub player: &'a Player,
    pub inv: &'a Inventory,
    /// 给模组的层看的世界。
    pub level: Option<&'a dyn ClientLevel>,
    pub partial_tick: f32,
    /// 隐藏界面（F1）：事件照发，原版的层只画睡觉遮罩，旧方法插的层不调用（vanilla-parity-2 D2）。
    pub hidden: bool,
    /// 开着枪的瞄准镜：和隐藏界面一样，只是相机叠加照画。
    pub scoped: bool,
    pub first_person: bool,
    /// 不画快捷栏和物品名（改枪界面开着）。
    pub no_hotbar: bool,
    /// 不画聊天（有界面开着）。
    pub no_chat: bool,
    pub ticks: u64,
    pub sleep: Sleep,
}

/// 睡觉遮罩的状态。
#[derive(Clone, Copy, Default)]
pub struct Sleep {
    /// 躺着。
    pub in_bed: bool,
    /// 躺了几刻，0 是没有遮罩。
    pub timer: u32,
    /// 右上角的钟画第几张。
    pub clock: usize,
}

/// 要不要照完整的层顺序画。
pub fn wanted(content: &ClientContent, bus: &ClientBus) -> bool {
    content.has_new_layers() || bus.has::<GuiLayerPre>() || bus.has::<GuiLayerPost>()
}

/// 关掉后处理里的准星：标记放在一个浮点数的整数部分，位 1 是普通准星、位 3 是枪的准星，小数部分是夜视。
pub fn hide_crosshair(flags: &mut f32) {
    *flags -= (*flags as u32 & 0b1010) as f32;
}

impl Gui {
    /// 照完整的层顺序画一帧。返回准星画不画（准星在后处理里画，调用方去关标记）。
    pub fn walk_hud(&mut self, cv: &mut Canvas, content: &ClientContent, bus: &ClientBus, s: &HudState) -> bool {
        let (p, pt) = (s.player, s.partial_tick);
        let spectator = p.mode == GameMode::Spectator;
        let mortal = p.mortal();
        let mut rng = self.meters_rng();
        let player = ClientPlayer { level: s.level, ..ClientPlayer::new(p, s.inv) };
        let mut ctx = LayerCtx { partial_tick: pt, gui_ticks: self.meters_tick(), player: &player, left_height: 39, right_height: 39 };
        let hidden = s.hidden || s.scoped;
        let mut crosshair = !hidden;
        for (id, layer) in content.full_layers() {
            // 隐藏时每一层照样发画之前、画之后（GuiLayerManager.renderInner），只是不画
            if bus.has::<GuiLayerPre>() && bus.fire::<GuiLayerPre>(&mut LayerPre::new(id, &mut ModGfx::new(self, cv), pt)) {
                crosshair &= id != CROSSHAIR;
                continue;
            }
            match (layer, id) {
                (Some(f), _) => {
                    if !hidden || !content.is_old_layer(id) {
                        f(&mut ModGfx::new(self, cv), &mut ctx);
                    }
                }
                (_, CAMERA_OVERLAYS) => {
                    if !spectator && !s.sleep.in_bed {
                        self.screen_effects(cv, p, s.first_person, s.hidden);
                    }
                }
                (_, SLEEP_OVERLAY) => self.sleep_overlay(cv, s.sleep),
                _ if hidden => {}
                (_, HOTBAR) if !spectator && !s.no_hotbar => self.hud_hotbar(cv, s.inv, pt),
                (_, PLAYER_HEALTH) if mortal => ctx.left_height += self.meters_health(cv, p, &mut rng),
                (_, FOOD_LEVEL) if mortal => {
                    self.meters_food(cv, p, &mut rng);
                    ctx.right_height += 10;
                }
                (_, AIR_LEVEL) if mortal => self.meters_back(cv, p, &mut rng, ctx.right_height as f32),
                (_, CONTEXTUAL_INFO_BAR_BACKGROUND) if !s.no_hotbar => self.contextual_back(cv, p),
                (_, EXPERIENCE_LEVEL) if !s.no_hotbar => self.experience_level(cv, p),
                (_, CONTEXTUAL_INFO_BAR) if !s.no_hotbar => self.contextual_front(cv, p),
                (_, BOSS_OVERLAY) if !s.no_hotbar => self.hud_boss_bars(cv),
                (_, SELECTED_ITEM_NAME) if !spectator && !s.no_hotbar => self.hud_item_name(cv, s.inv, p.mode == GameMode::Creative),
                (_, EFFECTS) => {
                    self.meters_front(cv, p);
                }
                (_, SCOREBOARD_SIDEBAR) if !s.no_hotbar => self.hud_sidebar(cv),
                (_, OVERLAY_MESSAGE) if !s.no_hotbar => self.hud_message(cv, pt),
                (_, TITLE) if !s.no_hotbar => self.hud_titles(cv, pt),
                (_, CHAT) if !s.no_chat => {
                    let mut chat = std::mem::take(&mut self.chat);
                    chat.draw(self, cv, s.ticks, pt);
                    self.chat = chat;
                }
                _ => {}
            }
            if bus.has::<GuiLayerPost>() {
                bus.fire::<GuiLayerPost>(&mut LayerPre::new(id, &mut ModGfx::new(self, cv), pt));
            }
        }
        crosshair
    }

    /// 睡着慢慢变黑，醒来 10 刻淡出（Hud.extractSleepOverlay）；躺着时还有钟和“起床”按钮。
    pub fn sleep_overlay(&mut self, cv: &mut Canvas, s: Sleep) {
        if s.timer == 0 {
            return;
        }
        let t = s.timer as f32;
        let a = if t > 100.0 { 1.0 - (t - 100.0) / 10.0 } else { t / 100.0 };
        let (w, h) = self.size;
        cv.fill(0.0, 0.0, w, h, ((220.0 * a) as u32) << 24 | 0x10_1020);
        if s.in_bed {
            // 右上角的大钟（SleepGui）
            if let Some(r) = self.tex(&format!("item/clock_{:02}", s.clock)) {
                cv.blit(r, w - 80.0, 16.0, 64.0, 64.0);
            }
            let s = self.tr("multiplayer.stopSleeping");
            self.button(cv, &s, [(w / 2.0).floor() - 100.0, h - 40.0, 200.0, 20.0]);
        }
    }
}
