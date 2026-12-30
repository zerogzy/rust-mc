//! mod-item-actions 能力在 client 层的场景测试（openspec 变更 mod-item-actions，
//! specs/mod-item-actions/spec.md）。由子代理写。
//!
//! 这里写要走真实右键（`Interact::tick`）的需求：「物品右键方块」「物品对空使用」「物品右键生物」，
//! 和「耐久和损坏」的前两个场景。
//!
//! 测试物品在 `crates/modtest/src/testaction.rs`；每个测试都用 `with_test_mods` 在子进程里先装测试模组。

use crate::interact::{Event as Ui, pick};
use crate::inventory::{Slot, Stack};
use crate::testkit::{Rig, with_test_mods};
use glam::{DVec3, IVec3};
use modtest::testaction::{action_calls, clear_action_calls};
use sim::hooks::{EntityInteract, Env, Hooks, ModDef, Prio, Registrar, build};
use sim::level::Event as Ev;
use sim::mob::{Kind, flag};
use sim::player::GameMode;
use std::cell::Cell;
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId};

// ---------------- 测试环境 ----------------

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

fn block(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 没有处理器的测试台：玩家站在 (0.5,64,0.5) 朝 +Z，主手是 `main`，副手是 `off`；行为的调用记录清空。
fn rig(mode: GameMode, main: Slot, off: Slot) -> Rig {
    rig_with(Hooks::shared_empty(), mode, main, off)
}

fn rig_with(hooks: Arc<Hooks>, mode: GameMode, main: Slot, off: Slot) -> Rig {
    clear_action_calls();
    let mut r = Rig::new(hooks, mode);
    r.inv.items[r.inv.selected] = main;
    r.inv.offhand = off;
    r
}

fn hand(r: &Rig) -> Slot {
    r.inv.items[r.inv.selected].clone()
}

/// 一格里的东西：(名字, 数量)。
fn what(s: Slot) -> Option<(&'static str, u8)> {
    s.map(|s| (s.name(), s.count))
}

fn at(r: &Rig, p: IVec3) -> BlockId {
    use sim::Blocks;
    r.w.block(p.x, p.y, p.z)
}

/// 准星对准正前方 (0, 63, z) 那块石头的顶面，返回它上面那格。先断言：上面那格是空气，准星打中的就是这块石头的顶面。
fn aim_stone_top(r: &mut Rig, z: i32) -> IVec3 {
    let (stone, above) = (IVec3::new(0, 63, z), IVec3::new(0, 64, z));
    assert_eq!(at(r, stone), world::STONE, "前提：{stone} 应是石头");
    assert_eq!(at(r, above), AIR, "前提：石头上面那格 {above} 应是空气");
    r.aim(DVec3::new(0.5, 64.0, z as f64 + 0.5));
    let hit = pick(&r.w, &r.p, 1.0, None).expect("前提：准星应指着方块");
    assert_eq!((hit.pos, hit.normal), (stone, IVec3::Y), "前提：准星应指着石头的顶面");
    above
}

/// 抬头看天，先断言准星什么方块也没指着。
fn aim_sky(r: &mut Rig) {
    r.p.x_rot = -90.0;
    assert!(pick(&r.w, &r.p, 1.0, None).is_none(), "前提：对着天空时不应指着方块");
}

/// 到现在为止挥了几次手（界面事件里的，加上命令交出的）。
fn swings(r: &Rig) -> usize {
    r.it.hands.events.iter().filter(|e| matches!(e, Ui::Swing | Ui::SwingOff)).count() + r.lv.events.iter().filter(|e| matches!(e, Ev::Swing { .. })).count()
}

/// 到现在为止世界里响过的 `entity.item.break`，各在哪。
fn break_sounds(r: &Rig) -> Vec<DVec3> {
    r.lv.events
        .iter()
        .filter_map(|e| match e {
            Ev::Sound { pos, name, .. } if name.trim_start_matches("minecraft:") == "entity.item.break" => Some(*pos),
            _ => None,
        })
        .collect()
}

/// 按住使用键 `n` 刻再松开；返回其中有没有哪一刻正在吃。
fn hold_use(r: &mut Rig, n: u32) -> bool {
    let mut ate = false;
    r.it.use_down = true;
    for _ in 0..n {
        r.tick();
        ate |= r.it.hands.eating.is_some();
    }
    r.it.use_down = false;
    r.tick();
    ate
}

/// 右键一下，并断言准星指着的就是编号 `id` 的生物。
fn click_mob(r: &mut Rig, id: u32) {
    r.right_click();
    assert_eq!(r.it.mob(), id, "前提：准星应指着这只生物");
}

// ---------------- 物品右键方块 ----------------

// mod-item-actions / 物品右键方块 / 改世界并挥手
#[test]
fn wand_changes_world_and_swings() {
    with_test_mods(concat!(module_path!(), "::wand_changes_world_and_swings"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:wand", 1)), None);
        let above = aim_stone_top(&mut r, 2);
        r.right_click();
        assert_eq!(at(&r, above), block("gold_block"), "石头上面那格应是金块");
        let wand = hand(&r).expect("wand 应还在手里");
        assert_eq!((wand.name(), wand.damage), ("rmc_test_a:wand", 1));
        assert_eq!(swings(&r), 1, "这次右键应有一次挥手");
    });
}

// mod-item-actions / 物品右键方块 / 方块的反应在前
#[test]
fn block_reacts_before_item() {
    with_test_mods(concat!(module_path!(), "::block_reacts_before_item"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:wand", 1)), None);
        let pos = IVec3::new(0, 64, 2);
        // 没写默认值的布尔属性默认取 true，这里明确从 false 开始
        let toggle = reg().with(block("rmc_test_a:toggle"), "on", "false");
        assert_eq!(reg().get(toggle, "on"), Some("false"), "前提：toggle 开始时 on 应是 false");
        r.w.0.insert(pos.to_array(), toggle);
        r.aim(pos.as_dvec3() + 0.5);
        assert_eq!(pick(&r.w, &r.p, 1.0, None).map(|h| h.pos), Some(pos), "前提：准星应指着 toggle");
        assert!(!r.shift, "前提：没有潜行");
        r.right_click();
        assert_eq!(at(&r, pos), reg().with(toggle, "on", "true"), "toggle 的 on 应变成 true");
        let gold = block("gold_block");
        assert!(r.w.0.values().all(|&b| b != gold), "不应放出金块：{:?}", r.w.0);
        let wand = hand(&r).expect("wand 应还在手里");
        assert_eq!((wand.name(), wand.damage), ("rmc_test_a:wand", 0));
    });
}

// mod-item-actions / 物品右键方块 / Fail 不再往下走
#[test]
fn fail_stops_the_click() {
    with_test_mods(concat!(module_path!(), "::fail_stops_the_click"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:refuser", 1)), Some(stack("stone", 1)));
        let above = aim_stone_top(&mut r, 2);
        r.right_click();
        // use_on 恰好一次（证明右键走到了行为），use_item 一次也没有
        assert_eq!(action_calls(), ["refuser.use_on"]);
        assert_eq!(at(&r, above), AIR, "副手的石头不应放出来");
    });
}

// mod-item-actions / 物品右键方块 / Pass 接着对空使用
#[test]
fn pass_falls_through_to_use_item() {
    with_test_mods(concat!(module_path!(), "::pass_falls_through_to_use_item"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:passer", 3)), None);
        aim_stone_top(&mut r, 2);
        r.right_click();
        assert_eq!(action_calls(), ["passer.use_on", "passer.use_item"], "两个方法应各被调一次，use_on 在前");
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:passer", 2)));
    });
}

// mod-item-actions / 物品右键方块 / 方块物品返回 Pass 照常放
#[test]
fn block_item_pass_places_block() {
    with_test_mods(concat!(module_path!(), "::block_item_pass_places_block"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:turner", 3)), None);
        let above = aim_stone_top(&mut r, 2);
        assert!(!r.shift, "前提：没有潜行");
        r.right_click();
        // 朝向不在这个场景里，只看是不是这个方块（default_of 给的就是 Block::base）
        assert_eq!(reg().block(at(&r, above)).base, block("rmc_test_a:turner"), "石头上面那格应是 turner");
    });
}

// mod-item-actions / 物品右键方块 / 方块物品自己处理了就不放
#[test]
fn block_item_success_does_not_place() {
    with_test_mods(concat!(module_path!(), "::block_item_success_does_not_place"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:turner", 3)), None);
        let above = aim_stone_top(&mut r, 2);
        r.shift = true;
        r.right_click();
        assert_eq!(swings(&r), 1, "use_on 返回 Success 应挥手一次（证明右键走到了行为）");
        assert_eq!(at(&r, above), AIR, "石头上面那格应还是空气");
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:turner", 3)), "手里数量不应变");
    });
}

// mod-item-actions / 物品右键方块 / 创造模式数量还原
#[test]
fn creative_restores_count_after_use_on() {
    with_test_mods(concat!(module_path!(), "::creative_restores_count_after_use_on"), || {
        for (mode, left) in [(GameMode::Creative, 3), (GameMode::Survival, 2)] {
            let mut r = rig(mode, Some(stack("rmc_test_a:stamp", 3)), None);
            aim_stone_top(&mut r, 2);
            r.right_click();
            assert_eq!(swings(&r), 1, "{mode:?}：use_on 返回 Success 应挥手一次（证明右键走到了行为）");
            assert_eq!(what(hand(&r)), Some(("rmc_test_a:stamp", left)), "{mode:?}");
        }
    });
}

// ---------------- 物品对空使用 ----------------

// mod-item-actions / 物品对空使用 / 换掉手上的物品
#[test]
fn swapper_becomes_stick() {
    with_test_mods(concat!(module_path!(), "::swapper_becomes_stick"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:swapper", 1)), None);
        aim_sky(&mut r);
        r.right_click();
        assert_eq!(what(hand(&r)), Some(("stick", 1)));
    });
}

// mod-item-actions / 物品对空使用 / Consume 不挥手
#[test]
fn consume_does_not_swing() {
    with_test_mods(concat!(module_path!(), "::consume_does_not_swing"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:quiet", 1)), None);
        aim_sky(&mut r);
        r.right_click();
        assert_eq!(action_calls(), ["quiet.use_item"], "use_item 应被调一次");
        assert_eq!(swings(&r), 0, "Consume 不应挥手");
    });
}

// mod-item-actions / 物品对空使用 / Pass 轮到副手
#[test]
fn pass_goes_to_offhand() {
    with_test_mods(concat!(module_path!(), "::pass_goes_to_offhand"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:shrugger", 1)), Some(stack("rmc_test_a:swapper", 1)));
        aim_sky(&mut r);
        r.right_click();
        assert_eq!(action_calls(), ["shrugger.use_item"], "shrugger 的 use_item 应被调一次");
        assert_eq!(what(r.inv.offhand.clone()), Some(("stick", 1)), "副手应变成木棍");
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:shrugger", 1)), "主手不应变");
        let moved: Vec<&Ui> = r.it.hands.events.iter().filter(|e| matches!(e, Ui::Swing | Ui::SwingOff | Ui::ItemUsed | Ui::ItemUsedOff)).collect();
        assert!(matches!(moved[..], [Ui::SwingOff, Ui::ItemUsedOff]), "动的是副手：{moved:?}");
    });
}

// mod-item-actions / 物品对空使用 / 只带吃完行为的食物照旧能吃
#[test]
fn food_without_use_item_is_still_edible() {
    with_test_mods(concat!(module_path!(), "::food_without_use_item_is_still_edible"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:tonic", 3)), None);
        r.p.vitals.food = 10;
        aim_sky(&mut r);
        hold_use(&mut r, 40);
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:tonic", 2)), "手里应少 1 个");
        assert_eq!(r.p.vitals.food, 12);
    });
}

// mod-item-actions / 物品对空使用 / 重写了对空使用的食物不开始吃
#[test]
fn food_with_own_use_item_is_not_eaten() {
    with_test_mods(concat!(module_path!(), "::food_with_own_use_item_is_not_eaten"), || {
        assert!(sim::vitals::food("rmc_test_a:decoy").is_some(), "前提：decoy 应是食物");
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:decoy", 3)), None);
        r.p.vitals.food = 10;
        aim_sky(&mut r);
        let ate = hold_use(&mut r, 40);
        assert!(swings(&r) > 0, "use_item 返回 Success 应挥手（证明右键走到了行为）");
        assert!(!ate, "不应开始吃");
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:decoy", 3)), "手里数量不应变");
        assert_eq!(r.p.vitals.food, 10);
    });
}

// ---------------- 物品右键生物 ----------------

thread_local! {
    /// [`CANCEL`] 取消了几次右键实体事件。
    static CANCELLED: Cell<u32> = const { Cell::new(0) };
}

/// 取消所有右键实体事件，记下次数。
const CANCEL: ModDef = ModDef { id: "rmc_test_ia_cancel", deps: &[], init: init_cancel };
fn init_cancel(r: &mut Registrar) {
    r.on::<EntityInteract>(Prio::Normal, |ev, _| {
        CANCELLED.with(|n| n.set(n.get() + 1));
        ev.cancel = true;
    });
}

// mod-item-actions / 物品右键生物 / 对生物使用
#[test]
fn tamer_used_on_cow() {
    with_test_mods(concat!(module_path!(), "::tamer_used_on_cow"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:tamer", 3)), None);
        let cow = r.mob_ahead(Kind::Cow, false);
        click_mob(&mut r, cow);
        assert_eq!(action_calls(), ["tamer.interact cow"], "应恰好记下一次牛");
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:tamer", 2)));
        assert_eq!(swings(&r), 1, "应有一次挥手");
    });
}

// mod-item-actions / 物品右键生物 / 生物的反应在前
#[test]
fn saddled_pig_reacts_first() {
    with_test_mods(concat!(module_path!(), "::saddled_pig_reacts_first"), || {
        let mut r = rig(GameMode::Survival, Some(stack("rmc_test_a:tamer", 3)), None);
        let pig = r.mob_ahead(Kind::Pig, false);
        let i = r.mobs.find(pig).expect("猪应在");
        r.mobs.list[i].set(flag::SADDLE, true);
        assert!(!r.mobs.list[i].baby(), "前提：猪应是成年的");
        click_mob(&mut r, pig);
        let rides: Vec<u32> = r.it.hands.events.iter().filter_map(|e| if let Ui::Ride(id) = e { Some(*id) } else { None }).collect();
        assert_eq!(rides, [pig], "玩家应骑上这只猪");
        assert!(action_calls().is_empty(), "interact_living_entity 不应被调：{:?}", action_calls());
    });
}

// mod-item-actions / 物品右键生物 / 事件取消了不调
#[test]
fn cancelled_event_skips_behaviour() {
    with_test_mods(concat!(module_path!(), "::cancelled_event_skips_behaviour"), || {
        let hooks = Arc::new(build(&[&CANCEL], &Env::default()).expect("测试模组应通过启动检查"));
        let mut r = rig_with(hooks, GameMode::Survival, Some(stack("rmc_test_a:tamer", 3)), None);
        CANCELLED.with(|n| n.set(0));
        let cow = r.mob_ahead(Kind::Cow, false);
        click_mob(&mut r, cow);
        assert_eq!(CANCELLED.with(|n| n.get()), 1, "前提：处理器应收到并取消了一次右键实体事件");
        assert!(action_calls().is_empty(), "interact_living_entity 不应被调：{:?}", action_calls());
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:tamer", 3)), "手里数量不应变");
    });
}

// mod-item-actions / 物品右键生物 / 创造模式不消耗
#[test]
fn creative_tamer_not_consumed() {
    with_test_mods(concat!(module_path!(), "::creative_tamer_not_consumed"), || {
        let mut r = rig(GameMode::Creative, Some(stack("rmc_test_a:tamer", 3)), None);
        let cow = r.mob_ahead(Kind::Cow, false);
        click_mob(&mut r, cow);
        assert_eq!(action_calls(), ["tamer.interact cow"], "interact_living_entity 应被调一次");
        assert_eq!(what(hand(&r)), Some(("rmc_test_a:tamer", 3)));
    });
}

// ---------------- 耐久和损坏 ----------------

// mod-item-actions / 耐久和损坏 / 用到坏掉
#[test]
fn wand_breaks_on_third_use() {
    with_test_mods(concat!(module_path!(), "::wand_breaks_on_third_use"), || {
        let wand = stack("rmc_test_a:wand", 1);
        assert_eq!((wand.durability(), wand.damage), (3, 0), "前提：wand 耐久 3，是新的");
        let mut r = rig(GameMode::Survival, Some(wand), None);
        // 从远到近点三块石头：放出的金块在后面，不挡下一次的视线
        for (z, damage) in [(3, Some(1)), (2, Some(2)), (1, None)] {
            let above = aim_stone_top(&mut r, z);
            r.right_click();
            assert_eq!(at(&r, above), block("gold_block"), "前提：z = {z} 这次 use_on 应起了作用");
            assert_eq!(hand(&r).map(|s| s.damage), damage, "z = {z} 这次以后的损坏值（None 是手里空了）");
            let sounds = break_sounds(&r);
            if damage.is_some() {
                assert!(sounds.is_empty(), "没坏时不应有坏掉的声音：{sounds:?}");
            } else {
                assert_eq!(sounds, [r.p.pos], "第三次应在玩家位置有一次坏掉的声音");
            }
        }
    });
}

// mod-item-actions / 耐久和损坏 / 创造模式不掉耐久
#[test]
fn creative_wand_keeps_durability() {
    with_test_mods(concat!(module_path!(), "::creative_wand_keeps_durability"), || {
        let mut r = rig(GameMode::Creative, Some(stack("rmc_test_a:wand", 1)), None);
        for n in 1..=5 {
            let above = aim_stone_top(&mut r, 2);
            r.right_click();
            assert_eq!(at(&r, above), block("gold_block"), "前提：第 {n} 次 use_on 应起了作用");
            // 拿掉金块，下一次还能点到同一块石头的顶面
            r.w.0.remove(&above.to_array());
        }
        let wand = hand(&r).expect("wand 应还在手里");
        assert_eq!((wand.name(), wand.count, wand.damage), ("rmc_test_a:wand", 1, 0));
        assert!(break_sounds(&r).is_empty(), "创造模式不应有坏掉的声音");
    });
}
