//! 时间、天气、刻速和边界。照 `ServerClockManager`、`ServerLevel.advanceWeatherCycle`、`ServerTickRateManager`。

use game::Game;
use glam::IVec3;
use protocol::ConnectionHandle;
use protocol::game::login::{ClientboundSetDefaultSpawnPosition, RespawnData};
use protocol::game::types::GlobalPos;
use world::id::Identifier;
use protocol::game::commands::{ClientboundTickingState, ClientboundTickingStep};
use protocol::game::level::{ClientboundGameEvent, ClientboundSetTime, ClockNetworkState, GameEventType};
use sim::border::Border;
use sim::tickrate::TickRate;
use std::collections::BTreeMap;

/// `world_clock` 注册表里主世界的时钟。注册表还没有同步，两端用这个常量。
pub const OVERWORLD_CLOCK: u32 = 0;
/// 客户端自己算的时刻和真的差多少刻才重发（走速用 `f32` 传，长时间会差一点点）。
const DRIFT: f64 = 0.001;
/// 每多少刻发一次世界的刻数。
const GAME_TIME_INTERVAL: u64 = 20;

#[derive(Default)]
pub struct Seen {
    /// 他的时钟走到哪、走多快。None = 还没发过。
    clock: Option<(f64, f32)>,
    raining: bool,
    rain: f32,
    thunder: f32,
    /// 他那边的刻速，和他一样每刻走一步。
    tick_rate: TickRate,
    /// 告诉过他刻速没有：刚进来的总要发一遍（`updateJoiningPlayer`）。
    told_rate: bool,
    /// 上次看的时候世界在走没有。
    ran: bool,
    /// 他那边世界的刻数。
    game_time: i64,
    /// 他那边的边界，None = 还没发过。
    border: Option<Border>,
    /// 告诉过他的世界出生点。
    spawn: Option<(IVec3, [f32; 2])>,
}

/// 包里的时刻拆成整数和小数两段。
pub fn split(t: f64) -> (i64, f32) {
    let whole = t.floor();
    (whole as i64, (t - whole) as f32)
}

/// [`split`] 的反面：两端都这么拼。
pub fn join(whole: i64, part: f32) -> f64 {
    whole as f64 + part as f64
}

impl Seen {
    pub fn tick(&mut self) {
        if let Some((now, rate)) = &mut self.clock {
            *now += *rate as f64;
        }
        self.tick_rate.tick();
        if self.tick_rate.runs() {
            self.game_time += 1;
            self.border.iter_mut().for_each(Border::tick);
        }
    }

    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool) {
        let stopped = self.rate(game, to);
        self.time(game, to, ticked, stopped);
        self.weather(game, to);
        super::border::send(&mut self.border, &game.lv.border, to);
        let spawn = game.world_spawn.map(|p| (p, game.world_spawn_angle));
        if let Some((p, [yaw, pitch])) = spawn.filter(|_| spawn != self.spawn) {
            self.spawn = spawn;
            let dimension = Identifier::parse("minecraft:overworld").expect("写死的名字");
            let _ = to.send(ClientboundSetDefaultSpawnPosition { respawn_data: RespawnData { global_pos: GlobalPos { dimension, pos: p.to_array() }, yaw, pitch } });
        }
    }

    /// 返回世界是不是刚停下（冻结了，或者要走的几刻走完了）。
    fn rate(&mut self, game: &Game, to: &ConnectionHandle) -> bool {
        let (now, his) = (&game.lv.tick, &mut self.tick_rate);
        let stopped = std::mem::replace(&mut self.ran, now.runs()) && !now.runs();
        if !self.told_rate || (his.rate(), his.is_frozen()) != (now.rate(), now.is_frozen()) {
            his.set_rate(now.rate());
            his.set_frozen(now.is_frozen());
            let _ = to.send(ClientboundTickingState { tick_rate: now.rate(), is_frozen: now.is_frozen() });
        }
        // 平常两边一起往下数；命令改了、这边补跑了几刻，才和他的对不上。
        // 刚停下时再说一次：他晚了一两刻的话还没走完，后面发的刻数就多了
        if !self.told_rate || stopped || his.steps() != now.steps() {
            his.set_steps(now.steps());
            let _ = to.send(ClientboundTickingStep { tick_steps: now.steps() });
        }
        self.told_rate = true;
        stopped
    }

    fn time(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool, stopped: bool) {
        let now = game.time.now();
        // 不在一刻里时看不出走多快：照原来的，不对的话下一刻会改
        let rate = if ticked { (now - game.time.view(0.0)) as f32 } else { self.clock.map_or(1.0, |c| c.1) };
        let game_time = game.lv.time as i64;
        let right = self.clock.is_some_and(|(at, r)| (at - now).abs() <= DRIFT && r == rate) && self.game_time == game_time && !stopped;
        self.game_time = game_time;
        if !right {
            let (total_ticks, partial_tick) = split(now);
            self.clock = Some((join(total_ticks, partial_tick), rate));
            let clock_updates = BTreeMap::from([(OVERWORLD_CLOCK, ClockNetworkState { total_ticks, partial_tick, rate })]);
            // 发不出去的已经断了，下一刻会收到他离开的事件；下同
            let _ = to.send(ClientboundSetTime { game_time, clock_updates });
        } else if ticked && game.lv.time.is_multiple_of(GAME_TIME_INTERVAL) {
            let _ = to.send(ClientboundSetTime { game_time, clock_updates: BTreeMap::new() });
        }
    }

    fn weather(&mut self, game: &Game, to: &ConnectionHandle) {
        let w = &game.lv.weather;
        let event = |event, param| _ = to.send(ClientboundGameEvent { event, param });
        if self.raining != w.is_raining() {
            self.raining = w.is_raining();
            event(if self.raining { GameEventType::StartRaining } else { GameEventType::StopRaining }, 0.0);
        }
        if self.rain != w.rain {
            self.rain = w.rain;
            event(GameEventType::RainLevelChange, w.rain);
        }
        if self.thunder != w.thunder {
            self.thunder = w.thunder;
            event(GameEventType::ThunderLevelChange, w.thunder);
        }
    }
}
