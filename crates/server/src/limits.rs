//! 对一个人的限制：刷屏、发包太快（openspec 变更 server-limits D3、D4）。照 26.3 `TickThrottler`、`RateKickingConnection`、
//! `ServerGamePacketListenerImpl.detectRateSpam`。

/// 每说一句、每丢一次加这么多，每刻减 1。
const STEP: i32 = 20;
/// 创造模式往外丢东西的上限（`dropSpamThrottler`）。
const DROPS: i32 = 1480;
/// 隔这么多刻算一次发包的平均数。
const SECOND: u32 = 20;

/// 上限，0 是不限。单人和局域网都不限，照 `IntegratedServer`。
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    /// 聊天攒到这么多秒。
    pub chat: i32,
    pub command: i32,
    /// 平均每秒几个包。
    pub packets: i32,
}

/// 一个人现在攒了多少。
#[derive(Default)]
pub(crate) struct Load {
    chat: i32,
    command: i32,
    drops: i32,
    packets: u32,
    average: f32,
    ticks: u32,
    /// 已经踢了，他后面的包不办。
    pub kicked: bool,
}

fn under(count: i32, threshold: i32) -> bool {
    threshold <= 0 || count < threshold
}

impl Load {
    /// 说了一句，返回还行不行。
    pub fn chat(&mut self, limits: Limits) -> bool {
        self.chat += STEP;
        under(self.chat, limits.chat.saturating_mul(STEP))
    }

    pub fn command(&mut self, limits: Limits) -> bool {
        self.command += STEP;
        under(self.command, limits.command.saturating_mul(STEP))
    }

    /// 创造模式丢一次东西，返回准不准。
    pub fn drop_item(&mut self) -> bool {
        let ok = under(self.drops, DROPS);
        if ok {
            self.drops += STEP;
        }
        ok
    }

    pub fn packet(&mut self) {
        self.packets += 1;
    }

    /// 走一刻，返回发包的速率还行不行。
    pub fn tick(&mut self, limits: Limits) -> bool {
        for n in [&mut self.chat, &mut self.command, &mut self.drops] {
            *n = (*n - 1).max(0);
        }
        self.ticks += 1;
        if self.ticks < SECOND {
            return true;
        }
        self.ticks = 0;
        let got = std::mem::take(&mut self.packets) as f32;
        // `Mth.lerp(0.75, 这一秒, 以前的平均)`
        self.average = got + 0.75 * (self.average - got);
        limits.packets <= 0 || self.average <= limits.packets as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spam_counts_like_vanilla() {
        let limits = Limits { chat: 10, ..Default::default() };
        let mut l = Load::default();
        // 阈值 200，每条 20：第 10 条正好到
        assert_eq!((0..10).map(|_| l.chat(limits)).filter(|ok| *ok).count(), 9);
        let mut l = Load::default();
        for _ in 0..30 {
            assert!(l.chat(limits), "一秒一句不算刷屏");
            (0..20).for_each(|_| assert!(l.tick(limits)));
        }
        let mut l = Load::default();
        assert!((0..1000).all(|_| l.command(limits)), "没设阈值的不限");
    }

    #[test]
    fn creative_drops_are_ignored_not_counted() {
        let mut l = Load::default();
        assert_eq!((0..100).filter(|_| l.drop_item()).count(), 74);
        (0..20).for_each(|_| assert!(l.tick(Limits::default())));
        assert!(l.drop_item() && !l.drop_item(), "一秒空出一次");
    }

    #[test]
    fn packet_rate_is_an_average() {
        let limits = Limits { packets: 100, ..Default::default() };
        let run = |per_tick: u32| {
            let mut l = Load::default();
            (0..200).position(|_| {
                (0..per_tick).for_each(|_| l.packet());
                !l.tick(limits)
            })
        };
        // 每秒 1000 个：头一次平均就是 250
        assert_eq!(run(50), Some(19));
        assert_eq!(run(5), None, "每秒正好 100 个不踢");
    }
}
