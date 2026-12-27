//! 刻速接进每帧的循环（openspec 变更 commands-rules，design.md D5），照 26.3 `MinecraftServer.runServer`、`tickServer` 和
//! `Minecraft.getTickTargetMillis`。状态在 `sim::tickrate::TickRate`（`Level::tick`）。
//!
//! 画面和玩家的一刻不比每秒 20 刻快：刻速不到 20 时整个游戏一起慢下来，超过 20 或在冲刺时，多出来的刻只有世界在走
//! （函数、生物、方块、掉落物、时间），每帧在 [`BUDGET`] 以内补跑。
//! 一刻本身在 `game`（`Game::tick`、`Game::extra_tick`），这里只管每帧走几刻。联机时世界由服务器补跑，这里不管。

use crate::camera::Controller;
use crate::interact::EditWorld;
use ::game::step::{Budget, Ticked};
use std::time::Duration;

/// 一帧里补跑世界最多花这么久，免得画面卡住。
const BUDGET: Duration = Duration::from_millis(15);

/// 每帧循环用的状态（不存档）。
#[derive(Default)]
pub struct State {
    /// 刻速超过 20 时还欠世界几刻。
    owed: f64,
}

impl Controller {
    /// 每帧一次，在游戏刻之后：刻速超过 20 或在冲刺时补跑只有世界的刻；冲刺完了把结果说在聊天栏里。
    /// `ticks` = 这一帧跑了几个游戏刻。
    pub(crate) fn rate_frame(&mut self, dt: f64, ticks: u32, w: &mut impl EditWorld, fx: &mut crate::fx::Fx) {
        // 世界每秒该走 rate 刻，游戏刻已经走了 ticks 个；冲刺时有多快跑多快，不记
        let rate = self.game.lv.tick.rate() as f64;
        let mut owed = if rate > 20.0 { (self.rate.owed + dt * rate - ticks as f64).max(0.0) } else { 0.0 };
        let budget = Budget::new(BUDGET);
        while let Some(t) = self.game.extra_tick(w, &mut owed, &budget) {
            if t.ran {
                self.world_only_ticked(t, w, fx);
            }
        }
        // 跟不上就不追了
        self.rate.owed = owed.min(rate);
        if let Some((per_second, per_tick)) = self.game.lv.tick.report.take() {
            let words = &self.game.cmd.words;
            let key = "commands.tick.sprint.report";
            let text = crate::commands::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), &[per_second.to_string(), per_tick]);
            self.game.cmd.chat.push((text, crate::gui::chat::WHITE));
        }
    }

    /// 只有世界的一刻走完了，放声音和粒子。
    fn world_only_ticked(&mut self, mut t: Ticked, w: &mut impl EditWorld, fx: &mut crate::fx::Fx) {
        self.local.world_only_ticked(&mut self.game, &mut t, &*w, &mut self.replica);
        self.world_ticked(&mut t, w, fx);
        fx.picked(t.picked);
    }
}
