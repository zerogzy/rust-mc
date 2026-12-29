//! HUD 层（openspec 变更 mod-client-ui，design.md D4）：照层的顺序表画血条、饥饿条和模组的层。
//!
//! 前段（效果图标）在最前，后段（老模块的叠加、氧气）在最后，位置不变；轮到 `minecraft:player_health` 画血条，
//! 轮到 `minecraft:food_level` 画饥饿条，轮到模组的层就调它。左右高度照 NeoForge `Hud.leftHeight`、`rightHeight`：
//! 每帧从 39 开始，血条画完左边加 (行数 − 1) × 行高 + 10，护甲条（有护甲时）再加 10，饥饿条画完右边加 10；玩家不会受伤时两条都不画、都不加。

use super::Gui;
use super::canvas::Canvas;
use super::modgfx::ModGfx;
use crate::modclient::ClientPlayer;
use modapi::client::{ClientContent, FOOD_LEVEL, LayerCtx, PLAYER_HEALTH};

impl Gui {
    /// 画一帧 HUD 的血、饥饿、氧气、效果和模组的层。`hidden`（F1 隐藏界面）为真时什么都不画、模组的层也不调。
    pub fn draw_hud_layers(&mut self, cv: &mut Canvas, player: &ClientPlayer, content: &ClientContent, partial_tick: f32, hidden: bool) {
        let p = player.player;
        if hidden {
            return;
        }
        if !content.has_mod_layers() {
            // 没有模组层：顺序表只有原版两项，和原来的画法一样
            self.draw_meters(cv, p, player.inv);
            return;
        }
        let mortal = self.meters_front(cv, p);
        let mut rng = self.meters_rng();
        let mut ctx = LayerCtx { partial_tick, gui_ticks: self.meters_tick(), player, left_height: 39, right_height: 39 };
        for l in content.layers() {
            match &l.layer {
                Some(f) => f(&mut ModGfx::new(self, cv), &mut ctx),
                None if !mortal => {}
                None if l.id == PLAYER_HEALTH => ctx.left_height += self.meters_health(cv, p, &mut rng),
                None if l.id == FOOD_LEVEL => {
                    // 护甲条在这张表里没有自己的位置（NeoForge 在血条和饥饿条之间）
                    ctx.left_height += self.meters_armor(cv, p, player.inv, ctx.left_height);
                    self.meters_food(cv, p, &mut rng);
                    ctx.right_height += 10;
                }
                None => {}
            }
        }
        if mortal {
            let right_height = ctx.right_height as f32;
            self.meters_back(cv, p, &mut rng, right_height);
        }
    }
}
