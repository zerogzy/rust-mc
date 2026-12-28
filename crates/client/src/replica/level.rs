//! 时间、天气、刻速和边界的副本。照 `ClientClockManager`、`ClientLevel.setTimeFromServer`、`ClientPacketListener.handleGameEvent`。

use glam::IVec3;
use protocol::Received;
use protocol::game::login::ClientboundSetDefaultSpawnPosition;
use protocol::game::commands::{ClientboundTickingState, ClientboundTickingStep};
use protocol::game::level::{ClientboundGameEvent, ClientboundSetTime, GameEventType};
use server::sync::level::{OVERWORLD_CLOCK, join};
use sim::border::Border;
use sim::tickrate::TickRate;
use sim::weather::Weather;

/// 世界时钟：知道走多快，自己往前走。
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    now: f64,
    /// 上一刻的时刻（插值用）。
    old: f64,
    rate: f64,
}

impl Clock {
    pub fn now(&self) -> f64 {
        self.now
    }

    /// 画面用的时刻。
    pub fn view(&self, pt: f32) -> f64 {
        self.old + (self.now - self.old) * pt as f64
    }

    fn tick(&mut self) {
        self.old = self.now;
        self.now += self.rate;
    }

    /// 补上 `ticks` 刻，画面不扫过去。
    fn skip(&mut self, ticks: i64) {
        let d = ticks as f64 * self.rate;
        (self.now, self.old) = (self.now + d, self.old + d);
    }

    /// 跳到某一刻时画面不从原来的时刻扫过去：插值的起点按走速倒推。
    fn set(&mut self, now: f64, rate: f64) {
        *self = Self { now, old: now - rate, rate };
    }
}

#[derive(Default)]
pub struct Level {
    pub clock: Clock,
    /// 世界的刻数。
    pub game_time: i64,
    /// 只用雨、雷的强度和地面湿了多少；多久换天气是服务端的事，这里不知道。
    pub weather: Weather,
    /// 只用刻速、冻结没有、还要走几刻。冲刺客户端不知道，只看到世界走得快。
    pub tick_rate: TickRate,
    /// 不知道它怎么伤人：受伤由服务端算。
    pub border: Border,
    /// 世界出生点，指南针指它。没有的世界不发。
    pub spawn: Option<IVec3>,
}

/// 雨、雷的强度平常一刻只变 0.01；一下变了这么多就是跳过去的（刚进世界、测试视图），画面不从原来的强度过渡。
const JUMP: f32 = 0.02;

impl Level {
    pub fn tick(&mut self) {
        self.clock.tick();
        self.tick_rate.tick();
        let runs = self.tick_rate.runs();
        self.game_time += runs as i64;
        let w = &mut self.weather;
        w.old = [w.rain, w.thunder];
        if runs {
            w.flash = (w.flash - 1).max(0);
            w.soak();
            self.border.tick();
        }
    }

    /// 画云用的时刻：世界的刻数和不足一刻的部分。冻结时后者一直是 1（`DeltaTracker.getGameTimeDeltaPartialTick`）。
    pub fn cloud_time(&self, pt: f32) -> (i64, f32) {
        (self.game_time, if self.tick_rate.is_frozen() { 1.0 } else { pt })
    }

    /// 认不认这个包。
    pub fn packet(&mut self, p: &Received) -> bool {
        if let Some(t) = p.get::<ClientboundSetTime>() {
            // 钟的读数平常不发：这边少走、多走的几刻（等区块时不走刻、卡了一下）靠世界的刻数补回来（`handleUpdates`）
            self.clock.skip(t.game_time.saturating_sub(self.game_time));
            self.game_time = t.game_time;
            if let Some(c) = t.clock_updates.get(&OVERWORLD_CLOCK) {
                self.clock.set(join(c.total_ticks, c.partial_tick), c.rate as f64);
            }
            return true;
        }
        if let Some(t) = p.get::<ClientboundTickingState>() {
            self.tick_rate.set_rate(t.tick_rate);
            self.tick_rate.set_frozen(t.is_frozen);
            return true;
        }
        if let Some(t) = p.get::<ClientboundTickingStep>() {
            self.tick_rate.set_steps(t.tick_steps);
            return true;
        }
        if let Some(s) = p.get::<ClientboundSetDefaultSpawnPosition>() {
            self.spawn = Some(IVec3::from_array(s.respawn_data.global_pos.pos));
            return true;
        }
        if server::sync::border::read(p, &mut self.border) {
            return true;
        }
        let Some(e) = p.get::<ClientboundGameEvent>() else { return false };
        let w = &mut self.weather;
        match e.event {
            GameEventType::StartRaining => w.raining = true,
            GameEventType::StopRaining => w.raining = false,
            GameEventType::RainLevelChange => {
                if (e.param - w.rain).abs() > JUMP {
                    w.old[0] = e.param;
                    // 一来就是最大的雨：已经下了一阵，地面是湿透的（和读档时一样）
                    if e.param >= 1.0 {
                        w.wet = 1.0;
                    }
                }
                w.rain = e.param;
            }
            GameEventType::ThunderLevelChange => {
                if (e.param - w.thunder).abs() > JUMP {
                    w.old[1] = e.param;
                }
                w.thunder = e.param;
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// vanilla-clouds / 云跟着世界的刻数走 / 改时间云不跳
    #[test]
    fn clouds_ignore_the_time_of_day() {
        let mut l = Level { game_time: 500, ..Default::default() };
        l.clock.set(1000.0, 1.0);
        let before = l.cloud_time(0.25);
        assert_eq!(before, (500, 0.25));
        l.clock.set(13000.0, 1.0);
        assert_eq!(l.cloud_time(0.25), before, "改了时刻，云跳了");
        // 时间停住，世界照走
        l.clock.set(13000.0, 0.0);
        (0..20).for_each(|_| l.tick());
        assert_eq!(l.clock.now(), 13000.0);
        assert_eq!(l.cloud_time(0.25), (520, 0.25));
    }

    /// vanilla-clouds / 云跟着世界的刻数走 / 冻结时不抖
    #[test]
    fn clouds_hold_still_when_frozen() {
        let mut l = Level { game_time: 500, ..Default::default() };
        l.tick_rate.set_frozen(true);
        l.tick();
        assert_eq!([0.0, 0.3, 0.9].map(|pt| l.cloud_time(pt)), [(500, 1.0); 3]);
    }
}
