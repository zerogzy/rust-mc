# 设计

## Context

`Game::time_rate` 写死：睡着时每刻走 110，平时按设置里的昼夜百分比；`Time::step` 走到早上就停；`sleep_tick` 里发 “Tempus fugit!”、每刻让天气多走 109。时间停着（面板）时已经有"够 100 刻直接到早上"的写法。

## Decisions

### D1 底层照 26.3 `ServerLevel.tick`

睡着的人够、又都躺够 100 刻（`areEnoughDeepSleeping`）时：`advance_time` 开着就把时刻拨到下一个早上（`WAKE_UP_FROM_SLEEP`，一天开头那一刻），人醒，`advance_weather` 开着又正在下雨才重置天气。单人不发提示（`announceSleepStatus`）。

### D2 接口：`Registrar::time_service`

NeoForge 没有登记的地方，模组用的是 Mixin 加 `ServerClockManager.setRate`、`SleepFinishedTimeEvent`。这里合成一个 trait `TimeService`，全游戏最多一个，登记两次启动报错：

- `rate(&TimeCtx) -> f64`：这一刻走多少（`setRate`）。`TimeCtx` 有现在的时刻、有没有够的人睡着。
- `sleeps_through() -> bool`：真 = 睡觉时照 `rate` 走到早上，不用原版的 100 刻直接跳；默认假。面板把时间停着时走不到，仍按 100 刻跳。
- `weather_ticks(&TimeCtx) -> i32`：这一刻天气另外多走几刻，默认 0。
- `clears_weather() -> bool`：真 = 醒来一律重置天气，默认假（只在下雨时）。
- `woke() -> Option<&'static str>`：醒来时快捷栏上方的一行字，默认没有。

不用事件：每刻都要一个答案，事件的先后和取消在这里没有意义。

### D3 模组

照 `TimeService.java`、`WeatherSleepEffect.java`、`ConfigHandler.java`，默认值：`sleepSpeedMax` 110、`daySpeed` 和 `nightSpeed` 1、`dayStart` 23500、`nightStart` 12500、`clearWeatherOnWake` 开、`weatherEffect` 睡着时。配置文件只写引擎里有对应逻辑的这几项和 `enableSleepFeature`；只有一个玩家，按比例的曲线算出来就是 `sleepSpeedMax`。

## Risks

- 用户改过的昼夜快慢会回到 100%；开发阶段允许。
- 联机时快慢要跟时间一起发给客户端：现在客户端和权威一侧在一个进程里，拆开以后由联机那条线带上。
