//! 模组方块行为派发的细节，照 26.3 `Level.setBlock`、`NeighborUpdater`（统一审查第 1 轮的 S2、S4、S6）。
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
