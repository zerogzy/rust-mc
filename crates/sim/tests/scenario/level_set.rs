//! 场景测试：哪些世界有天气（openspec 变更 level-set，`specs/level-set/spec.md`），只看一个世界的部分。
//! 几个世界一起走的在 `crates/game/tests/scenario/level_set.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use sim::level::Level;
use std::sync::Arc;
use world::Identifier;
use world::dimension::DimensionType;

fn id(name: &str) -> Identifier {
    Identifier::parse(name).unwrap_or_else(|e| panic!("前提：{name} 是合法的名字：{e:?}"))
}

/// 名字是 `name` 的世界，类型在主世界的类型上照 `change` 改。
fn level(name: &str, change: fn(&mut DimensionType)) -> Level {
    let mut kind = DimensionType::overworld();
    change(&mut kind);
    let mut lv = Level::new(1);
    lv.dimension = id(name);
    lv.kind = Arc::new(kind);
    lv
}

/// 没有天气的三种世界：没有天空光、有顶、末地（类型还是主世界的，只看名字）。
fn without_weather() -> [(&'static str, Level); 3] {
    [
        ("没有天空光", level("rmc_test:cave", |k| k.has_skylight = false)),
        ("有顶", level("rmc_test:roofed", |k| k.has_ceiling = true)),
        ("minecraft:the_end", level("minecraft:the_end", |_| {})),
    ]
}

/// level-set / 天气 / 需求正文：有天空光、没有顶、不是 `minecraft:the_end` 的世界才有天气
#[test]
fn only_open_sky_levels_have_weather() {
    modtest::install_test_mods();
    let kind = DimensionType::overworld();
    assert!(kind.has_skylight && !kind.has_ceiling, "前提：主世界的类型有天空光、没有顶");
    for name in ["minecraft:overworld", "rmc_test:hills"] {
        assert!(level(name, |_| {}).can_have_weather(), "{name} 的类型是主世界的，应有天气");
    }
    for (what, lv) in without_weather() {
        assert!(!lv.can_have_weather(), "{what}：不应有天气");
    }
}

/// level-set / 天气 / 需求正文：没有天气的世界不减倒计时，一直不下雨、不打雷
#[test]
fn levels_without_weather_leave_it_alone() {
    modtest::install_test_mods();
    // 对照：有天气的世界一刻减 1，雨和雷的强弱开始变
    let mut open = level("minecraft:overworld", |_| {});
    open.weather.set(2, 100);
    assert_eq!((open.weather.rain, open.weather.thunder), (0.0, 0.0), "前提：开始时没有雨和雷");
    open.begin_tick();
    let w = &open.weather;
    assert_eq!((w.rain_time, w.thunder_time), (99, 99), "对照：有天气的世界减一次倒计时");
    assert!(w.rain > 0.0 && w.thunder > 0.0, "对照：有天气的世界雨和雷渐渐变大");

    // 0 = 还没抽，1 = 再减一次就要换天气
    for lasts in [0, 1, 100] {
        for (what, mut lv) in without_weather() {
            lv.weather.set(2, lasts);
            for tick in 1..=30 {
                lv.begin_tick();
                let w = &lv.weather;
                let at = format!("{what}，倒计时 {lasts}，第 {tick} 刻");
                assert_eq!((w.rain_time, w.thunder_time), (lasts, lasts), "{at}：倒计时不该动");
                assert_eq!((w.raining, w.thundering), (true, true), "{at}：共用的天气不该换");
                assert_eq!((w.rain, w.thunder), (0.0, 0.0), "{at}：雨和雷的强弱不该动");
                assert!(!w.is_raining() && !w.is_thundering(), "{at}：不该下雨打雷");
            }
        }
    }
}
