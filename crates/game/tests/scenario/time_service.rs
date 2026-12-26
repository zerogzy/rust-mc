//! 场景测试：能力 time-service（openspec 变更 better-days-mod，`specs/time-service/spec.md`）。

use game::Game;
use glam::DVec3;
use sim::hooks::{Env, ModDef, TimeCtx, TimeService, build};
use sim::player::GameMode;
use std::sync::Arc;

/// 12000 刻以后慢一半。
struct Slow;
impl TimeService for Slow {
    fn rate(&self, cx: &TimeCtx) -> f64 {
        if cx.now >= 12000.0 { 0.5 } else { 1.0 }
    }
}
static FIRST: ModDef = ModDef { id: "first_clock", deps: &[], init: |r| r.time_service(Slow) };
static SECOND: ModDef = ModDef { id: "second_clock", deps: &[], init: |r| r.time_service(Slow) };

fn steps(mods: &[&ModDef]) -> Vec<f64> {
    let mut g = Game::new(DVec3::ZERO, GameMode::Survival);
    g.lv.hooks = Arc::new(build(mods, &Env::default()).expect("应能装上"));
    g.time.set(11990.0);
    (0..20)
        .map(|_| {
            let was = g.time.now();
            g.pass_time();
            g.time.now() - was
        })
        .collect()
}

// time-service / 模组决定时间走多快 / 按时刻定快慢
#[test]
fn rate_by_time_of_day() {
    assert_eq!(steps(&[&FIRST]), [[1.0; 10], [0.5; 10]].concat());
    assert_eq!(steps(&[]), [1.0; 20], "没有模组时每刻走 1");
}

// time-service / 模组决定时间走多快 / 登记两次
#[test]
fn registered_twice() {
    let e = build(&[&FIRST, &SECOND], &Env::default()).err().expect("登记两次应启动失败");
    assert!(e.contains("second_clock") && e.contains("first_clock"), "{e}");
}
