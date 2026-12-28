//! client 层的方块实体渲染器场景测试（openspec 变更 mod-menus，规格 `mod-menus`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 覆盖「方块实体渲染器」全部 2 个场景：「每个方块实体调一次」「太远不画」。
//!
//! 约定：测试本体用 `testkit::with_test_mods` 在子进程里跑；画一帧就是调一次 `modblockentity::emit`（每帧画世界时调的同一个
//! 函数）；渲染器调了几次、对着哪格，看测试模组按本线程记下的 `modtest::testcap::rendered`。

use crate::blockitem::Verts;
use crate::modblockentity::emit;
use crate::testkit::with_test_mods;
use glam::{DVec3, IVec3};
use modapi::client::block_entity::BlockEntityRenderers;
use modtest::testcap::{clear_rendered, rendered};
use modtest::{Game, RulesDir, TEST_A, stack};
use sim::level::View;
use world::blocks::reg;

const BIN: &str = "rmc_test_a:bin";

/// 用 `rmc_test_a` 建一局，在 `at` 的每一格放下 `bin`；玩家挪到 (2.5,64,2.5)，不挡着要放方块的格子。
fn game(at: &[IVec3]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    crate::hooks::set_for_test(sim::hooks::build(&[&TEST_A], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let stand = DVec3::new(2.5, 64.0, 2.5);
    g.player.pos = stand;
    g.player.old_pos = stand;
    assert!(BlockEntityRenderers::of(&g.lv.hooks).is_some_and(|r| r.get(BIN).is_some()), "前提：bin 注册了渲染器");
    let item = stack(BIN, 1);
    for &p in at {
        assert_eq!(g.place(item.id, p - IVec3::Y).map(|(q, _)| q), Some(p), "前提：bin 应放在 {p}");
        assert_eq!(reg().block(g.world.block(p)).name, BIN, "前提：{p} 应是 bin");
        assert!(g.lv.entities.contains_key(&p), "前提：{p} 的 bin 应有方块实体");
    }
    assert_eq!(g.lv.entities.len(), at.len(), "前提：世界里只有这几个方块实体");
    (g, rules)
}

/// 相机在 `cam`，画一帧；返回 `bin` 的渲染器这一帧被调时的位置，按坐标排好。
fn frame(g: &Game, cam: DVec3) -> Vec<IVec3> {
    clear_rendered();
    emit(&mut Verts::default(), &g.lv, g.lv.entities.iter().map(|(p, b)| (*p, b)), |p| g.world.block(p), cam, 0.5, None, |_, _, _| (15, 0));
    let mut l = rendered();
    l.sort_by_key(|p| p.to_array());
    l
}

// mod-menus / 方块实体渲染器 / 每个方块实体调一次
#[test]
fn 每个方块实体调一次() {
    with_test_mods(concat!(module_path!(), "::每个方块实体调一次"), || {
        let (a, b) = (IVec3::new(-2, 64, 0), IVec3::new(0, 64, 0));
        let (g, _rules) = game(&[a, b]);
        assert_eq!(frame(&g, DVec3::new(2.5, 65.62, 2.5)), vec![a, b], "两个 bin 各调一次");
    });
}

// mod-menus / 方块实体渲染器 / 太远不画
#[test]
fn 太远不画() {
    with_test_mods(concat!(module_path!(), "::太远不画"), || {
        // 近的那个是对照：说明这一帧确实画了方块实体
        let (near, far) = (IVec3::new(4, 64, 0), IVec3::new(100, 64, 0));
        let (g, _rules) = game(&[near, far]);
        let cam = DVec3::new(0.5, 64.5, 0.5);
        assert_eq!((far.as_dvec3() + 0.5).distance(cam), 100.0, "前提：远的那个离相机 100 格");
        assert_eq!(frame(&g, cam), vec![near], "只应调近的那个");

        // 相机挪到远的那个旁边就画它：前面没调是因为远，不是因为它画不出来
        assert_eq!(frame(&g, DVec3::new(98.5, 64.5, 0.5)), vec![far], "相机在旁边时应调远的那个");
    });
}
