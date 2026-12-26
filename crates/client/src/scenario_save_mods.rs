//! 存档里和模组有关的两条：计划刻记着是哪个模组的方块排的，搬运中的方块实体带着模组的附件。要装测试模组，在子进程里跑。

use crate::inventory::Inventory;
use crate::save::{LevelData, PlayerData};
use glam::IVec3;
use sim::haul::Load;
use sim::level::{BlockEntity, Level, TICK_UNKNOWN, TICK_VANILLA};
use std::collections::HashMap;

/// 计划刻随存档记下排刻的方块（26.3 `SavedTick` 的 `type`，统一审查第 2 轮 C9、第 3 轮 C10/C11/S14、第 4 轮 C12/C13）：
/// 模组方块排的读回来还是它排的，原版排的读回来不当成"不知道是谁排的"，同一格的两个都留着；同一刻、同一优先级的先后次序
/// 读回来不变（先排的模组方块计划刻还在原版的前面）；旧存档（没有 tick_types）读进来的方块计划刻都不知道是谁排的，再存
/// 一次也还是；排刻方块认不出来的丢掉、写一条错误，其余照读。
#[test]
fn tick_owners_saved() {
    crate::testkit::with_test_mods(concat!(module_path!(), "::tick_owners_saved"), || {
        let delay = world::reg().state(world::reg().default_of("rmc_test_a:delay").unwrap()).block;
        let p = |x: i32| IVec3::new(x, 70, 0);
        let (a, b, c, d, e) = (p(0), p(1), p(2), p(3), p(4));
        let mut lv = Level::new(1);
        lv.schedule_by(a, 5, 0, false, delay);
        lv.schedule(a, 6, 0, false);
        lv.schedule(b, 7, -1, false);
        lv.schedule(b, 3, 0, true);
        lv.schedule_saved(c, 8, 0, false);
        // 同一刻、同一优先级：先排模组方块的 d，再排原版的 e
        lv.schedule_by(d, 4, 0, false, delay);
        lv.schedule(e, 4, 0, false);
        let back = |j: &serde_json::Value| {
            let d: LevelData = serde_json::from_value(j.clone()).unwrap();
            let mut n = Level::new(1);
            d.restore(&mut n, &HashMap::new());
            n
        };
        let j = serde_json::to_value(LevelData::capture(&lv, None)).unwrap();
        let want = vec![
            (3, 0, b, true, TICK_VANILLA),
            (4, 0, d, false, delay),
            (4, 0, e, false, TICK_VANILLA),
            (5, 0, a, false, delay),
            (6, 0, a, false, TICK_VANILLA),
            (7, -1, b, false, TICK_VANILLA),
            (8, 0, c, false, TICK_UNKNOWN),
        ];
        assert_eq!(lv.waiting(), want);
        let n = back(&j);
        assert_eq!(n.waiting(), want);
        // 再存一次还是一样
        assert_eq!(back(&serde_json::to_value(LevelData::capture(&n, None)).unwrap()).waiting(), want);
        // 旧存档（一格只有一个方块计划刻）：方块计划刻都不知道是谁排的，液体的照旧
        let mut old_lv = Level::new(1);
        old_lv.schedule(a, 6, 0, false);
        old_lv.schedule(b, 7, -1, false);
        old_lv.schedule(b, 3, 0, true);
        let mut old = serde_json::to_value(LevelData::capture(&old_lv, None)).unwrap();
        for k in ["tick_types", "tick_blocks", "tick_unknown"] {
            old.as_object_mut().unwrap().remove(k);
        }
        assert_eq!(back(&old).waiting(), vec![(3, 0, b, true, TICK_VANILLA), (6, 0, a, false, TICK_UNKNOWN), (7, -1, b, false, TICK_UNKNOWN)]);
        // 排刻方块不存在（删掉的模组）：那几个丢掉，写一条错误，其余照读、次序不变
        let mut gone = j.clone();
        for t in gone["tick_blocks"].as_array_mut().unwrap() {
            t[1] = serde_json::Value::String("rmc_test_gone:thing".into());
        }
        let log = world::log::Capture::start();
        let n = back(&gone);
        assert_eq!(n.waiting(), want.iter().copied().filter(|t| t.4 != delay).collect::<Vec<_>>());
        assert!(log.lines().iter().any(|l| l.contains("rmc_test_gone:thing")), "{:#?}", log.lines());
    });
}

/// 搬运中的方块实体上的附件按传进来的事件总线认（统一审查第 1 轮 C3；design.md D8：读档用这个世界的事件总线）：
/// 总线里有这个附件类型就恢复，没有就跳过。
#[test]
fn carried_block_attachments_use_given_hooks() {
    crate::testkit::with_test_mods(concat!(module_path!(), "::carried_block_attachments_use_given_hooks"), || {
        let env = sim::hooks::Env { rules_dir: std::env::temp_dir().join("rmc-test-carry-unused") };
        let h = sim::hooks::build(&[&modtest::TEST_A], &env).expect("应能装上 rmc_test_a");
        let k = modtest::counter(&h);
        let chest = world::blocks::reg().default_of("chest").unwrap();
        let mut be = BlockEntity::default();
        be.attachments.set_data(k, 3);
        let mut inv = Inventory::default();
        inv.carry = Some(Box::new(Load::Block { id: chest, inside: Some(be), hive: None }));
        let p = sim::player::Player::new(glam::DVec3::new(0.5, 65.0, 0.5), sim::player::GameMode::Survival);
        let d = PlayerData::capture(&p, &inv);
        let inside = |inv: &Inventory| match inv.carry.as_deref() {
            Some(Load::Block { inside: Some(b), .. }) => b.clone(),
            other => panic!("搬运的方块没恢复出来：{other:?}"),
        };
        let mut with = Inventory::default();
        d.restore(&mut with, &h);
        assert_eq!(inside(&with).attachments.get(k).copied(), Some(3), "总线里有 rmc_test_a:counter，应恢复成 3");
        let mut without = Inventory::default();
        d.restore(&mut without, &sim::hooks::Hooks::default());
        assert!(!inside(&without).attachments.has_data(k), "总线里没有这个附件类型，不该恢复");
    });
}
