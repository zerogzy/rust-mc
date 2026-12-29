//! mod-entity-brain 能力里要读官方 26.3 jar 的场景（openspec 变更 vanilla-extra-villagers，规格 `specs/mod-entity-brain/spec.md`
//! 需求「活动和作息」）：作息在 jar 的 `data/minecraft/timeline/villager_schedule.json` 里。
//! 归本机跑（`tools/ci/test.ps1` 的清单），找不到 jar 就失败。其余场景和约定见 `mod_entity_brain.rs`。

use crate::mod_entity_brain::{brain, brain_mut, game, put_mob, steps};
use glam::{DVec3, IVec3};
use modtest::testbrain::ACTOR;
use modtest::{Game, RulesDir};
use sim::mob::brain_ai::memory::JOB_SITE;
use sim::mob::brain_ai::{Activity, BABY_VILLAGER_ACTIVITY, GlobalPos, Schedule, VILLAGER_ACTIVITY};

/// 先确认有 jar，再建一局（建一局时给出 jar 的路径）。
fn game_with_jar() -> (Game, RulesDir) {
    assert!(assets::find_jar(None).is_some(), "找不到官方 26.3 客户端 jar，这组测试必须有它");
    game()
}

fn at(name: &str, ticks: &[i64]) -> Vec<Activity> {
    let s = Schedule::named(name).unwrap_or_else(|| panic!("官方 jar 里应有作息 {name}"));
    ticks.iter().map(|t| s.at(*t)).collect()
}

/// 能力 mod-entity-brain / 需求「活动和作息」 / 场景「作息表」
#[test]
fn 作息表() {
    let _g = game_with_jar();
    use Activity as Act;
    assert_eq!(
        at(VILLAGER_ACTIVITY, &[5, 10, 2000, 9000, 11000, 12000, 23999]),
        [Act::REST, Act::IDLE, Act::WORK, Act::MEET, Act::IDLE, Act::REST, Act::REST],
        "成年的作息"
    );
    // 需求正文里小的那一条
    assert_eq!(
        at(BABY_VILLAGER_ACTIVITY, &[10, 3000, 6000, 10000, 12000]),
        [Act::IDLE, Act::PLAY, Act::IDLE, Act::PLAY, Act::REST],
        "小的作息"
    );
}

/// 能力 mod-entity-brain / 需求「活动和作息」 / 场景「要求不满足」
#[test]
fn 要求不满足() {
    let (mut g, _r) = game_with_jar();
    g.lv.clock = 3000;
    let [without, with] = [0.5, 4.5].map(|x| put_mob(&mut g, ACTOR, DVec3::new(x, 64.0, 0.5)));
    // Brain 第一刻才建，建好才写得进记忆
    steps(&mut g, 1);
    brain_mut(&mut g, with).set_memory(&JOB_SITE, GlobalPos::of(IVec3::new(4, 64, 3)));
    // 作息隔 20 刻以上才看一次，走够两次的
    steps(&mut g, 50);
    let day = g.lv.clock.rem_euclid(24000);
    assert_eq!(at(VILLAGER_ACTIVITY, &[day]), [Activity::WORK], "前提：第 {day} 刻的作息应是 work");
    assert_eq!(brain(&g, with).active_non_core_activity(), Some(Activity::WORK), "前提：有 job_site 的应换成 work");
    assert!(!brain(&g, without).has_memory(&JOB_SITE), "前提：另一只没有 job_site");
    assert_eq!(brain(&g, without).active_non_core_activity(), Some(Activity::IDLE), "没有 job_site 的应是 idle");
}
