//! 刻速，照抄原版 26.3 `world/TickRateManager` 和 `server/ServerTickRateManager`（openspec 变更 commands-rules，design.md D5）。
//! 改动：不发包；耗时由调用的一方量好传进来，这里不读时钟；冲刺结束的那条消息放在 [`TickRate::report`] 里等持有的一方取走；
//! `MinecraftServer` 的最近 100 刻耗时（`tickTimesNanos`）也放在这里。

/// 记最近多少刻的耗时（`MinecraftServer.tickTimesNanos` 的长度）。
const SAMPLES: usize = 100;

#[derive(Clone, Debug)]
pub struct TickRate {
    rate: f32,
    frozen: bool,
    /// 冻结时还要走几刻（`frozenTicksToRun`）。
    steps: i32,
    /// 这一刻世界动不动（`runGameElements`）。
    runs: bool,
    remaining_sprint: i64,
    scheduled_sprint: i64,
    /// 这次冲刺一共花了多少纳秒。
    sprint_spent: u64,
    previous_frozen: bool,
    /// 最近 [`SAMPLES`] 刻世界部分的耗时（纳秒），环形。
    times: [u64; SAMPLES],
    ticks: usize,
    /// 刚结束的冲刺：每秒几刻、每刻几毫秒（两位小数）。给 `commands.tick.sprint.report` 用，持有的一方取走显示。
    pub report: Option<(i32, String)>,
}

impl Default for TickRate {
    fn default() -> Self {
        Self {
            rate: 20.0,
            frozen: false,
            steps: 0,
            runs: true,
            remaining_sprint: 0,
            scheduled_sprint: 0,
            sprint_spent: 0,
            previous_frozen: false,
            times: [0; SAMPLES],
            ticks: 0,
            report: None,
        }
    }
}

impl TickRate {
    /// `setTickRate`
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate.max(1.0);
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// `nanosecondsPerTick`
    pub fn nanos_per_tick(&self) -> u64 {
        (1.0e9 / self.rate as f64) as u64
    }

    /// `millisecondsPerTick`
    pub fn millis_per_tick(&self) -> f32 {
        self.nanos_per_tick() as f32 / 1.0e6
    }

    /// 画面和玩家的一刻多少秒：不比每秒 20 刻快（`Minecraft.getTickTargetMillis`）。
    pub fn seconds_per_tick(&self) -> f64 {
        (1.0 / self.rate as f64).max(0.05)
    }

    /// `runsNormally`
    pub fn runs(&self) -> bool {
        self.runs
    }

    /// `isSteppingForward`
    pub fn is_stepping(&self) -> bool {
        self.steps > 0
    }

    pub fn steps(&self) -> i32 {
        self.steps
    }

    /// `setFrozenTicksToRun`：客户端照服务端说的。
    pub fn set_steps(&mut self, steps: i32) {
        self.steps = steps;
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
    }

    /// 每个服务端刻开头调一次（`TickRateManager.tick`）。
    pub fn tick(&mut self) {
        self.runs = !self.frozen || self.steps > 0;
        if self.steps > 0 {
            self.steps -= 1;
        }
    }

    /// `isSprinting`
    pub fn is_sprinting(&self) -> bool {
        self.scheduled_sprint > 0
    }

    /// `stepGameIfPaused`：没冻结时是 false。
    pub fn step_if_paused(&mut self, ticks: i32) -> bool {
        if self.frozen {
            self.steps = ticks;
        }
        self.frozen
    }

    /// `stopStepping`：没在走刻时是 false。
    pub fn stop_stepping(&mut self) -> bool {
        let was = self.steps > 0;
        self.steps = 0;
        was
    }

    /// `stopSprinting`：没在冲刺时是 false。
    pub fn stop_sprinting(&mut self) -> bool {
        let was = self.remaining_sprint > 0;
        if was {
            self.finish_sprint();
        }
        was
    }

    /// `requestGameToSprint`：返回打断了上一次冲刺没有。
    pub fn request_sprint(&mut self, ticks: i32) -> bool {
        let interrupted = self.remaining_sprint > 0;
        self.sprint_spent = 0;
        self.scheduled_sprint = ticks as i64;
        self.remaining_sprint = ticks as i64;
        self.previous_frozen = self.frozen;
        self.frozen = false;
        interrupted
    }

    /// `finishTickSprint`
    fn finish_sprint(&mut self) {
        let done = self.scheduled_sprint - self.remaining_sprint;
        let millis = (self.sprint_spent.max(1) as f64) / 1.0e6;
        let per_second = (1000.0 * done as f64 / millis) as i32;
        let per_tick = if done == 0 { self.millis_per_tick() as f64 } else { millis / done as f64 };
        self.report = Some((per_second, format!("{per_tick:.2}")));
        self.scheduled_sprint = 0;
        self.sprint_spent = 0;
        self.remaining_sprint = 0;
        self.frozen = self.previous_frozen;
    }

    /// 在冲刺时，这一刻算不算冲刺的一刻（`checkShouldSprintThisTick`）。走完了就在这里结束冲刺。
    pub fn sprint_this_tick(&mut self) -> bool {
        if !self.runs {
            false
        } else if self.remaining_sprint > 0 {
            self.remaining_sprint -= 1;
            true
        } else {
            self.finish_sprint();
            false
        }
    }

    /// 冲刺的一刻做完了，花了多少纳秒（`endTickWork`）。
    pub fn end_sprint_tick(&mut self, nanos: u64) {
        self.sprint_spent += nanos;
    }

    /// 记一刻世界部分的耗时。
    pub fn record(&mut self, nanos: u64) {
        self.times[self.ticks % SAMPLES] = nanos;
        self.ticks += 1;
    }

    /// 上一刻世界部分的耗时；还没走过是 0。
    pub fn last_nanos(&self) -> u64 {
        self.ticks.checked_sub(1).map_or(0, |i| self.times[i % SAMPLES])
    }

    /// 最近 100 刻耗时的平均（`getAverageTickTimeNanos`）。原版是滑动的总和除以 `min(100, 刻数)`。
    pub fn average_nanos(&self) -> u64 {
        let n = self.ticks.clamp(1, SAMPLES) as u64;
        self.times.iter().sum::<u64>() / n
    }

    /// 最近 100 刻的耗时，从小到大（`getTickTimesNanos` 排序以后）。没走满的是 0。
    pub fn sorted_samples(&self) -> [u64; SAMPLES] {
        let mut s = self.times;
        s.sort_unstable();
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freeze_and_step() {
        let mut t = TickRate::default();
        t.tick();
        assert!(t.runs() && !t.step_if_paused(5));
        t.set_frozen(true);
        t.tick();
        assert!(!t.runs());
        assert!(t.step_if_paused(2) && t.is_stepping());
        let ran: Vec<bool> = (0..4).map(|_| { t.tick(); t.runs() }).collect();
        assert_eq!(ran, [true, true, false, false]);
        assert!(!t.stop_stepping());
        t.step_if_paused(3);
        assert!(t.stop_stepping() && !t.is_stepping());
    }

    #[test]
    fn rate_has_a_floor_and_the_client_never_runs_faster_than_20() {
        let mut t = TickRate::default();
        assert_eq!((t.nanos_per_tick(), t.seconds_per_tick()), (50_000_000, 0.05));
        t.set_rate(0.2);
        assert_eq!((t.rate(), t.seconds_per_tick()), (1.0, 1.0));
        t.set_rate(100.0);
        assert_eq!((t.nanos_per_tick(), t.seconds_per_tick()), (10_000_000, 0.05));
        t.set_rate(10.0);
        assert_eq!(t.seconds_per_tick(), 0.1);
    }

    #[test]
    fn sprint_runs_its_ticks_then_restores_the_freeze() {
        let mut t = TickRate::default();
        t.set_frozen(true);
        assert!(!t.request_sprint(3) && t.is_sprinting() && !t.is_frozen());
        let mut n = 0;
        loop {
            t.tick();
            if !t.sprint_this_tick() {
                break;
            }
            t.end_sprint_tick(2_000_000);
            n += 1;
        }
        assert_eq!(n, 3);
        assert!(!t.is_sprinting() && t.is_frozen());
        // 3 刻用了 6 ms：每秒 500 刻，每刻 2.00 ms
        assert_eq!(t.report.take(), Some((500, "2.00".to_string())));
        assert!(!t.stop_sprinting());
        // 冲刺当中再要一次：打断；停下来时没走的不算。第二次记下的"冲刺前"已经是解冻的（原版就是这样）
        assert!(!t.request_sprint(10) && t.request_sprint(10));
        assert!(t.stop_sprinting() && !t.is_sprinting() && !t.is_frozen());
        assert_eq!(t.report.take().map(|r| r.1), Some("50.00".to_string()));
    }

    #[test]
    fn samples() {
        let mut t = TickRate::default();
        assert_eq!(t.average_nanos(), 0);
        (1..=4).for_each(|i| t.record(i * 100));
        assert_eq!(t.average_nanos(), 250);
        (0..200).for_each(|_| t.record(1000));
        assert_eq!((t.average_nanos(), t.sorted_samples()[50]), (1000, 1000));
    }
}
