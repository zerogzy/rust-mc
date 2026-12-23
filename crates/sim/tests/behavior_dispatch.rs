//! 模组方块行为派发的细节，照 26.3 `Level.setBlock`、`NeighborUpdater`（统一审查第 1 轮的 S2、S4、S5、S6，第 2 轮的 S11）。
//! 规格 block-behavior 只写了派发的结果，这里测先后和条件，不是场景测试。

use glam::IVec3;
use modtest::{Call, Game, RulesDir, block, calls, clear_calls};
use sim::hooks::Cmd;
use sim::level::View;
use world::blocks::reg;

/// 半空中的一格，离地面（y < 64 是石头）远，邻居全是空气。
const P0: IVec3 = IVec3::new(0, 70, 0);

fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let g = Game::new(&[], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    (g, rules)
}

/// `Edits::set`、`update_shape` 先看 `behavior::any()` 再查是不是 `Kind::Mod`，靠的是：装了模组以后，每个 `Kind::Mod`
/// 方块都有行为，`any()` 为真（不装模组时没有 `Kind::Mod` 由 sim 的单元测试 `vanilla_never_mod` 守着）。
#[test]
fn every_mod_kind_block_has_behavior() {
    let (_g, _r) = game();
    let r = reg();
    let modded: Vec<(usize, &world::blocks::Block)> = r.blocks.iter().enumerate().filter(|(_, b)| sim::level::kind(b.base) == sim::level::Kind::Mod).collect();
    assert!(!modded.is_empty(), "测试模组没有 Kind::Mod 方块，测不到");
    assert!(sim::behavior::any(), "有 Kind::Mod 方块，behavior::any() 却为假");
    for (i, b) in modded {
        assert!(sim::behavior::of(i as u16).is_some(), "{} 是 Kind::Mod 却没有行为", b.name);
    }
}

/// 邻居变化按 26.3 `NeighborUpdater.UPDATE_ORDER` 发：W E DOWN UP N S。
#[test]
fn neighbor_changed_order() {
    clear_calls();
    let (mut g, _r) = game();
    let order = [IVec3::NEG_X, IVec3::X, IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z];
    for d in order {
        g.world.set(P0 + d, block("rmc_test_a:watcher"));
    }
    g.apply(vec![Cmd::SetBlock(P0, block("minecraft:dirt"))]);
    let got: Vec<IVec3> = calls()
        .into_iter()
        .filter_map(|c| if let Call::NeighborChanged { pos, from: P0, .. } = c { Some(pos - P0) } else { None })
        .collect();
    assert_eq!(got, order.to_vec());
}

/// `on_place` 把自己改掉（标志 2）以后，外层不再通知邻居、不再做形状更新：邻居只收到内层那一次形状更新，
/// 看到的是改过的状态。
#[test]
fn on_place_changed_self_stops_outer_updates() {
    clear_calls();
    let (mut g, _r) = game();
    let east = P0 + IVec3::X;
    g.world.set(east, block("rmc_test_a:watcher"));
    let placed = reg().with_bool(block("rmc_test_a:shifty"), "on", false);
    let shifted = reg().with_bool(placed, "on", true);
    g.apply(vec![Cmd::SetBlock(P0, placed)]);
    assert_eq!(g.world.block(P0), shifted, "shifty 的 on_place 应把自己改成 on=true");
    let seen: Vec<Call> = calls().into_iter().filter(|c| matches!(c, Call::UpdateShape { pos, .. } | Call::NeighborChanged { pos, .. } if *pos == east)).collect();
    assert_eq!(
        seen,
        vec![Call::UpdateShape { block: "watcher", pos: east, dir: sim::place::W, neighbor: shifted }],
        "东边的 watcher 只该收到内层（标志 2）的一次形状更新"
    );
}

/// 形状更新引起的改动去掉了 `UPDATE_NEIGHBORS`，但它再引起的拆除照 26.3 `destroyBlock` 用标志 3：
/// 在 P0 放泥土 → 下面的 watcher 变成 covered（不通知邻居）→ 它旁边的 fragile 被拆，照样收到
/// `affect_neighbors_after_removal`。
#[test]
fn destroy_inside_shape_update_uses_flag_3() {
    clear_calls();
    let (mut g, _r) = game();
    let below = P0 - IVec3::Y;
    let side = below + IVec3::X;
    g.world.set(below, reg().with_bool(block("rmc_test_a:watcher"), "covered", false));
    g.world.set(side, block("rmc_test_a:fragile"));
    g.apply(vec![Cmd::SetBlock(P0, block("minecraft:dirt"))]);
    assert_eq!(g.world.block(side), world::AIR, "fragile 应被拆掉");
    assert!(
        calls().contains(&Call::AffectNeighborsAfterRemoval { block: "fragile", pos: side }),
        "被拆的 fragile 应收到 affect_neighbors_after_removal，记录：{:?}",
        calls()
    );
}

/// 别的方块排的计划刻，到点前这一格换成了模组方块：照 26.3 `state.is(tick.type())` 不调模组方块的 `tick`。
/// 读档带来的计划刻（没有排刻方块的记录）照调。
#[test]
fn tick_only_for_the_block_that_scheduled_it() {
    clear_calls();
    let (mut g, _r) = game();
    let other = P0 + IVec3::X;
    g.lv.schedule(P0, 2, 0, false);
    g.lv.schedule_saved(other, 2, 0, false);
    g.world.set(P0, block("rmc_test_a:delay"));
    g.world.set(other, block("rmc_test_a:delay"));
    g.tick(4);
    let ticked: Vec<IVec3> = calls().into_iter().filter_map(|c| if let Call::Tick { pos, .. } = c { Some(pos) } else { None }).collect();
    assert_eq!(ticked, vec![other], "只有读档带来的那个计划刻该调到 delay 的 tick");
}

/// 邻居在收到邻居变化时把这一格改掉（标志 18），26.3 `Level.setBlock` 照样做形状更新，用的是原来要写的状态：
/// 在 P0 放 delay → 西边的 meddler 把 P0 改成泥土 → 东边的 watcher 照样收到形状更新，邻居是 delay。
#[test]
fn neighbor_changing_the_cell_keeps_shape_update() {
    clear_calls();
    let (mut g, _r) = game();
    let (west, east) = (P0 - IVec3::X, P0 + IVec3::X);
    g.world.set(west, block("rmc_test_a:meddler"));
    g.world.set(east, block("rmc_test_a:watcher"));
    let delay = block("rmc_test_a:delay");
    g.apply(vec![Cmd::SetBlock(P0, delay)]);
    assert_eq!(g.world.block(P0), block("minecraft:dirt"), "meddler 应把 P0 改成泥土");
    assert!(
        calls().contains(&Call::UpdateShape { block: "watcher", pos: east, dir: sim::place::W, neighbor: delay }),
        "东边的 watcher 应收到邻居是 delay 的形状更新，记录：{:?}",
        calls()
    );
}

/// 模组方块排的计划刻，到点前这一格换成了原版方块：照 26.3 `state.is(tick.type())` 什么都不调，原版方块的分支也不走
/// （统一审查第 3 轮 C10）。中继器到点时会自己点亮，这里应保持不亮。
#[test]
fn mod_tick_on_replaced_cell_runs_nothing() {
    clear_calls();
    let (mut g, _r) = game();
    g.apply(vec![Cmd::SetBlock(P0, block("rmc_test_a:delay"))]);
    let repeater = block("minecraft:repeater");
    g.world.set(P0, repeater);
    // 第 5 刻到点；中继器要是点亮了，第 7 刻会自己熄灭，所以只走 6 刻
    g.tick(6);
    assert_eq!(g.world.block(P0), repeater, "delay 排的计划刻不该让中继器走它的计划刻");
}

/// 同一格先排着原版方块的计划刻，模组方块再排自己的：26.3 按位置和排刻方块去重，两个都在；原版的到点时这一格是模组方块，
/// 不调；模组方块自己的照它排的时间调（统一审查第 3 轮 C11、S14）。
#[test]
fn mod_tick_not_merged_into_vanilla_tick() {
    clear_calls();
    let (mut g, _r) = game();
    let t0 = g.lv.time;
    g.lv.schedule(P0, 2, 0, false);
    g.apply(vec![Cmd::SetBlock(P0, block("rmc_test_a:delay"))]);
    g.tick(8);
    let times: Vec<u64> = calls().into_iter().filter_map(|c| if let Call::Tick { time, .. } = c { Some(time) } else { None }).collect();
    assert_eq!(times, vec![t0 + 5], "delay 的 tick 应只在它排的第 5 刻调一次");
}

/// 旧存档读进来、不知道是谁排的方块计划刻，和这一格新排的方块计划刻当作同一个，不会到点跑两次（统一审查第 4 轮 S15，
/// design.md D6）；到点以后再排就照常排。液体计划刻不受影响。
#[test]
fn saved_tick_dedups_new_block_ticks() {
    let (mut g, _r) = game();
    g.lv.schedule_saved(P0, 5, 0, false);
    g.lv.schedule(P0, 3, 0, false);
    let delay = reg().state(block("rmc_test_a:delay")).block;
    g.lv.schedule_by(P0, 3, 0, false, delay);
    g.lv.schedule(P0, 3, 0, true);
    let w = g.lv.waiting();
    assert_eq!(w.iter().map(|t| (t.0, t.3)).collect::<Vec<_>>(), vec![(3, true), (5, false)], "{w:?}");
    g.tick(6);
    g.lv.schedule(P0, 3, 0, false);
    assert_eq!(g.lv.waiting().len(), 1);
}
