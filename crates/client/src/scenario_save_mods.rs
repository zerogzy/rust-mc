//! 存档里和模组有关的两条：计划刻记着是哪个模组的方块排的，搬运中的方块实体带着模组的附件。要装测试模组，在子进程里跑。

use crate::inventory::Inventory;
use crate::save::{LevelData, PlayerData, install_codecs};
use glam::IVec3;
use sim::item::Stack;
use sim::level::{BlockEntity, Level, TICK_UNKNOWN, TICK_VANILLA};
use sim::mob::{Mob, bee};
use std::collections::HashMap;
use std::sync::Arc;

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

/// 搬运中的方块实体上的附件也认：总线里有这个附件类型就恢复，没有就跳过（统一审查第 1 轮 C3）。
/// 蜂箱连里面的蜜蜂、动物连养殖的数据（carryon-logic design.md D4）。
#[test]
fn carried_things_keep_their_data() {
    crate::testkit::with_mods(concat!(module_path!(), "::carried_things_keep_their_data"), &[&modtest::TEST_A, &carryon::MOD], || {
        use crate::testkit::{block_carry, carried, set_carried};
        let h = crate::hooks::shared();
        install_codecs(&h);
        let k = modtest::counter(&h);
        let new = || sim::player::Player::new(glam::DVec3::new(0.5, 65.0, 0.5), sim::player::GameMode::Survival);
        // 存成 JSON 文字、改一改、读回来
        let round = |c: carryon::Carry, edit: &dyn Fn(String) -> String| {
            let (mut p, mut inv) = (new(), Inventory::default());
            set_carried(&mut p, &mut inv, &h, c);
            let text = edit(serde_json::to_string(&PlayerData::capture(&p, &inv)).unwrap());
            let mut back = new();
            serde_json::from_str::<PlayerData>(&text).unwrap().restore_attachments(&mut back, &h);
            carried(&back, &h).cloned().unwrap_or_else(|| panic!("搬着的东西没恢复出来：{text}"))
        };
        let inside = |c: carryon::Carry| match c {
            carryon::Carry::Block(b) => (b.state, (*b.entity.expect("里面的东西没恢复出来")).clone()),
            c => panic!("应搬着方块：{c:?}"),
        };
        let id = |n: &str| world::blocks::reg().default_of(n).unwrap();
        let mut be = BlockEntity { items: vec![Stack::named("cobblestone", 3); 27], ..Default::default() };
        be.attachments.set_data(k, 3);
        let chest = block_carry(id("chest"), Some(be));
        let (state, same) = inside(round(chest.clone(), &|t| t));
        assert_eq!((state, same.items[26].clone()), (id("chest"), Stack::named("cobblestone", 3)));
        assert_eq!(same.attachments.get(k).copied(), Some(3), "总线里有 rmc_test_a:counter，应恢复成 3");
        let (_, gone) = inside(round(chest, &|t| {
            assert!(t.contains("rmc_test_a:counter"), "前提：附件写进去了：{t}");
            t.replace("rmc_test_a:counter", "rmc_test_gone:counter")
        }));
        assert!(!gone.attachments.has_data(k), "总线里没有这个附件类型，不该恢复");
        let mut hive = bee::Hive::default();
        hive.bees = vec![bee::Guest { ticks: 5, nectar: true, ..Default::default() }; 2];
        let (_, same) = inside(round(block_carry(id("beehive"), Some(BlockEntity { hive: Some(Box::new(hive.clone())), ..Default::default() })), &|t| t));
        assert_eq!(same.hive.as_deref(), Some(&hive), "蜂箱里应还是那 2 只蜜蜂");
        let mut cow = Mob::default();
        (cow.kind, cow.health, cow.love) = (sim::mob::Kind::Cow, 7.0, 4);
        match round(carryon::Carry::Entity(sim::hooks::MobSnap(Arc::new(cow))), &|t| t) {
            carryon::Carry::Entity(m) => assert_eq!((m.0.kind, m.0.health, m.0.love), (sim::mob::Kind::Cow, 7.0, 4)),
            c => panic!("应搬着牛：{c:?}"),
        }
    });
}

/// 饰品栏的东西和小眼睛存得下、读得回；格号变了也按 id 认，没装的丢掉并说一声（curios-mod design.md D1）。
#[test]
fn extra_slots_round_trip() {
    use sim::hooks::{Env, ExtraSlots, ModDef, SlotTable, SlotType, build};
    // 饰品栏前面多一个模组的格子：格号变了，东西还在原来那一格
    static BEFORE: ModDef = ModDef { id: "rmc_test_before", deps: &[], init: |r| r.player_slots(SlotType::new("ring")) };
    let p = sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival);
    let mut inv = crate::testkit::curios_inv();
    inv.extra.slots[0] = Stack::named("elytra", 1);
    assert!(inv.extra.slots[0].is_some(), "前提：第一格有东西");
    inv.extra.slots[3] = Stack::named("clock", 1);
    inv.extra.hidden[1] = true;
    inv.items[5] = Stack::named("stone", 2);
    let v = serde_json::to_value(PlayerData::capture(&p, &inv)).unwrap();
    let load = |table| {
        let mut back = Inventory { extra: ExtraSlots::new(table), ..Default::default() };
        serde_json::from_value::<PlayerData>(v.clone()).unwrap().restore(&mut back);
        assert_eq!(back.items, inv.items, "别的照常读出来");
        back.extra
    };
    let back = load(inv.extra.table().clone());
    assert_eq!((&back.slots, &back.hidden), (&inv.extra.slots, &inv.extra.hidden));
    let back = load(SlotTable::of(&build(&[&BEFORE, &curios::MOD], &Env::default()).unwrap()));
    assert_eq!((&back.slots[1..], &back.hidden[1..], back.slots[0].clone()), (&inv.extra.slots[..], &inv.extra.hidden[..], None));
    // 没装：丢掉
    let log = world::log::Capture::start();
    assert!(load(SlotTable::empty()).slots.is_empty());
    assert!(log.has("curios:back"));
}
