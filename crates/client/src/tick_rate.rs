//! 刻速接进每帧的循环（openspec 变更 commands-rules，design.md D5），照 26.3 `MinecraftServer.runServer`、`tickServer` 和
//! `Minecraft.getTickTargetMillis`。状态在 `sim::tickrate::TickRate`（`Level::tick`）。
//!
//! 画面和玩家的一刻不比每秒 20 刻快：刻速不到 20 时整个游戏一起慢下来，超过 20 或在冲刺时，多出来的刻只有世界在走
//! （函数、生物、方块、掉落物、时间），每帧在 [`BUDGET`] 以内补跑。
//! 一刻本身在 `game`（`Game::tick`、`Game::world_only_tick`），这里只管每帧走几刻。

use crate::camera::Controller;
use crate::interact::EditWorld;
use std::time::{Duration, Instant};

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
        let start = Instant::now();
        if self.game.lv.tick.is_sprinting() {
            self.rate.owed = 0.0;
            // 尽量快地跑，跑完或这一帧的时间用完为止（`MinecraftServer.runServer` 冲刺时不等）
            while self.game.lv.tick.is_sprinting() && start.elapsed() < BUDGET {
                let began = Instant::now();
                // 冻结着开始冲刺时，头一刻世界照走但不算数：问的时候上一刻还是不走的（`checkShouldSprintThisTick` 看 `runGameElements`）
                let counted = self.game.lv.tick.sprint_this_tick();
                if !self.game.lv.tick.is_sprinting() {
                    break;
                }
                self.game.lv.tick.tick();
                self.world_only_tick(w, fx);
                let spent = began.elapsed().as_nanos() as u64;
                let t = &mut self.game.lv.tick;
                if counted {
                    t.end_sprint_tick(spent);
                }
                t.record(spent);
            }
        } else {
            // 世界每秒该走 rate 刻，游戏刻已经走了 ticks 个
            let rate = self.game.lv.tick.rate() as f64;
            self.rate.owed = if rate > 20.0 { (self.rate.owed + dt * rate - ticks as f64).max(0.0) } else { 0.0 };
            while self.rate.owed >= 1.0 && start.elapsed() < BUDGET {
                self.rate.owed -= 1.0;
                let began = Instant::now();
                self.game.lv.tick.tick();
                if self.game.lv.tick.runs() {
                    self.world_only_tick(w, fx);
                } else {
                    // 冻结着函数照跑，也照刻速跑（`MinecraftServer.tickChildren`）
                    self.game.command_tick(w);
                }
                self.game.lv.tick.record(began.elapsed().as_nanos() as u64);
            }
            // 跟不上就不追了
            self.rate.owed = self.rate.owed.min(rate);
        }
        if let Some((per_second, per_tick)) = self.game.lv.tick.report.take() {
            let words = &self.game.cmd.words;
            let key = "commands.tick.sprint.report";
            let text = crate::commands::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), &[per_second.to_string(), per_tick]);
            self.game.cmd.chat.push((text, crate::gui::chat::WHITE));
        }
    }

    /// 只有世界的一刻，走完放声音和粒子。
    fn world_only_tick(&mut self, w: &mut impl EditWorld, fx: &mut crate::fx::Fx) {
        let mut t = self.game.world_only_tick(w);
        self.local.ticked(&mut self.game, &mut t, &*w, &mut self.replica);
        self.world_ticked(&mut t, w, fx);
        fx.picked(t.picked);
    }
}
