//! 更好的日子（BetterDays，`betterdays`）：睡觉时时间飞快地过，白天、夜晚各有各的快慢
//! （openspec 变更 better-days-mod，`specs/better-days`）。
//!
//! 照抄 BetterDays 3.3.6.3（提交 6e1cfc5）betterdays/time/TimeService.java、time/effects/WeatherSleepEffect.java、config/ConfigHandler.java
//! 改动：
//! - Mixin 换成 [`modapi::Registrar::time_service`]；只有一个玩家，按睡着的比例算快慢的曲线到头就是 `sleepSpeedMax`，不写曲线。
//! - 配置文件只写引擎里有对应逻辑的项；插值的快慢、随机刻、药水、饥饿、方块实体的加速、
//!   上床下床的消息没做（见变更的 debt.md）。

pub mod clock;

use modapi::{ConfigBuilder, ConfigSpec, ConfigType, ConfigValue, ModDef, Registrar, TimeCtx, TimeService};

/// 更好的日子。
pub static MOD: ModDef = ModDef { id: "betterdays", deps: &[], init };

pub fn init(r: &mut Registrar) {
    let mut b = ConfigSpec::builder();
    let c = Days::declare(&mut b);
    // 1.21.1 的 COMMON 在 26.3 里叫 LOCAL
    r.register_config_as(ConfigType::Local, b, "betterdays-common.toml");
    clock::register(r, [c.enable_sleep.clone(), c.bed_clock.clone()]);
    r.time_service(c);
}

/// `ConfigHandler.Common` 里用得到的项。
struct Days {
    day_speed: ConfigValue<f64>,
    night_speed: ConfigValue<f64>,
    day_start: ConfigValue<f64>,
    night_start: ConfigValue<f64>,
    enable_sleep: ConfigValue<bool>,
    sleep_speed: ConfigValue<f64>,
    clear_weather: ConfigValue<bool>,
    bed_clock: ConfigValue<bool>,
}

const DAY: f64 = 24000.0;

impl Days {
    fn declare(b: &mut ConfigBuilder) -> Self {
        // 原件先 push 再 comment，分类的说明落在第一项头上
        b.push("time");
        let day_speed = b.comment("The speed at which time passes during the day.\nDay is defined as any time between dayStart (see below) and nightStart (see below) the next day.\nThis is the RATIO of time passing relative to vanilla.\nVanilla speed: 1.0").define_in_range("daySpeed", 1.0, 0.0, DAY);
        let night_speed = b.comment("The speed at which time passes during the night.\nNight is defined as any time between dayStart (see below) and nightStart (see below).\nThis is the RATIO of time passing relative to vanilla.\nVanilla speed: 1.0").define_in_range("nightSpeed", 1.0, 0.0, DAY);
        let day_start = b.define_in_range("dayStart", 23500.0, 22300.0, DAY);
        let night_start = b.define_in_range("nightStart", 12500.0, 12000.0, 13000.0);
        b.pop();
        b.push("sleep");
        let enable_sleep = b.define("enableSleepFeature", true);
        let sleep_speed = b.define_in_range("sleepSpeedMax", 110.0, 0.0, DAY);
        let clear_weather = b.define("clearWeatherOnWake", true);
        let bed_clock = b.comment("When true, a clock is displayed in the sleep interface.").define("displayBedClock", true);
        b.pop();
        Self { day_speed, night_speed, day_start, night_start, enable_sleep, sleep_speed, clear_weather, bed_clock }
    }
}

impl TimeService for Days {
    /// `TimeService.getTimeSpeed`
    fn rate(&self, cx: &TimeCtx) -> f64 {
        if cx.sleeping && *self.enable_sleep.get() {
            return *self.sleep_speed.get();
        }
        let night = (*self.night_start.get()..*self.day_start.get()).contains(&cx.now.rem_euclid(DAY));
        *if night { &self.night_speed } else { &self.day_speed }.get()
    }

    fn sleeps_through(&self) -> bool {
        *self.enable_sleep.get()
    }

    /// `WeatherSleepEffect`（`weatherEffect` 默认是睡着时）：减掉天气自己走的那一刻。
    fn weather_ticks(&self, cx: &TimeCtx) -> i32 {
        if cx.sleeping && *self.enable_sleep.get() { *self.sleep_speed.get() as i32 - 1 } else { 0 }
    }

    /// `TimeService.handleMorning`
    fn always_clears_weather(&self) -> bool {
        *self.clear_weather.get()
    }

    /// `morningMessage` 的默认值，去掉颜色代码。
    fn wake_message(&self) -> Option<&'static str> {
        self.enable_sleep.get().then_some("Tempus fugit!")
    }
}
