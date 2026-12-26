//! 模组决定世界时间走多快、睡觉怎么过夜（openspec 变更 better-days-mod，design.md D2）。
//!
//! NeoForge 没有登记的地方：模组用 Mixin 换掉睡觉，用 `ServerClockManager.setRate` 改快慢，用 `SleepFinishedTimeEvent` 改醒来的时刻。
//! 这里合成一个 trait，全游戏最多一个。

use super::{Hooks, Registrar};

/// 这一刻的时间。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeCtx {
    /// 世界时间，24000 刻一天，0 是日出。
    pub now: f64,
    /// 有人睡着，而且够跳过夜晚了（`SleepStatus.areEnoughSleeping`）。
    pub sleeping: bool,
}

/// 时间服务。默认实现和没有模组时一样，照原版 26.3。
pub trait TimeService: Send + Sync + 'static {
    /// 这一刻时间走多少（`ServerClockManager.setRate`）。
    fn rate(&self, _cx: &TimeCtx) -> f64 {
        1.0
    }
    /// 真 = 睡觉时照 [`rate`](Self::rate) 走到早上，到了就停在早上、人醒来；假 = 照原版躺够 100 刻直接跳到早上。
    /// 时间停着走不到，也按 100 刻跳。
    fn sleeps_through(&self) -> bool {
        false
    }
    /// 睡着时天气这一刻另外多走几刻（没够的人睡着、规则 `advance_weather` 或 `advance_time` 关着时不问）。
    fn weather_ticks(&self, _cx: &TimeCtx) -> i32 {
        0
    }
    /// 醒来时重置天气要不要先看下没下雨：真 = 一律重置，假 = 照原版只在下雨时。
    fn always_clears_weather(&self) -> bool {
        false
    }
    /// 睡到早上时快捷栏上方的一行字。
    fn wake_message(&self) -> Option<&'static str> {
        None
    }
}

/// 没有模组登记时用的。
struct Vanilla;
impl TimeService for Vanilla {}

#[derive(Default)]
struct Slot(Option<(&'static str, Box<dyn TimeService>)>);

impl Registrar<'_> {
    /// 登记时间服务。已经有模组登记过时启动报错，报错里有两个模组的 id。
    pub fn time_service(&mut self, s: impl TimeService) {
        let id = self.mod_id();
        let slot = self.ext::<Slot>();
        if let Some((first, _)) = &slot.0 {
            let msg = format!("模组 {id} 登记时间服务：模组 {first} 已经登记过了，全游戏只能有一个");
            return self.error(msg);
        }
        slot.0 = Some((id, Box::new(s)));
    }
}

impl Hooks {
    /// 登记的时间服务，没有就是原版的。
    pub fn time_service(&self) -> &dyn TimeService {
        self.ext::<Slot>().and_then(|s| s.0.as_ref()).map_or(&Vanilla, |s| &*s.1)
    }
}
