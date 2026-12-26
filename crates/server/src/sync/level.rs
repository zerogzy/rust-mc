//! 时间和天气。照 `ServerClockManager`、`ServerLevel.advanceWeatherCycle`。

use game::Game;
use protocol::ConnectionHandle;
use protocol::game::level::{ClientboundGameEvent, ClientboundSetTime, ClockNetworkState, GameEventType};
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
    }

    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool) {
        self.time(game, to, ticked);
        self.weather(game, to);
    }

    fn time(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool) {
        let now = game.time.now();
        // 不在一刻里时看不出走多快：照原来的，不对的话下一刻会改
        let rate = if ticked { (now - game.time.view(0.0)) as f32 } else { self.clock.map_or(1.0, |c| c.1) };
        let game_time = game.lv.time as i64;
        let right = self.clock.is_some_and(|(at, r)| (at - now).abs() <= DRIFT && r == rate);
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
