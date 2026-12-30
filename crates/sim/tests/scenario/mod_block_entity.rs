//! mod-menus 能力里方块实体那几条需求在 sim 层的场景测试（openspec 变更 mod-menus，规格 `specs/mod-menus/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖（4 个）：「方块实体每刻回调」里的「每刻一次」「挖掉就停」「没有回调的不受影响」、「方块实体自己的数据随存档」里的
//! 「换方块就没了」。「自定义名字」里的「写明的掉落带名字」要装带战利品表的假 jar，单独在
//! `scenario_mod_block_entity_name.rs`。其余场景（存档、界面）在 client 层。
//!
//! 约定：
//! - 用 `modtest::Game`（y < 64 是石头，其余空气）和测试模组 `rmc_test_a`（`modtest::testcap`、`testmenu`、`testbe`）；
//! - `bin` 的每刻回调记进本线程的 `modtest::testcap::bin_ticks()`，相关测试开头先清空；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::testcap::{BinData, bin_ticks, clear_bin_ticks};
use modtest::{Game, RulesDir, TEST_A, block, stack};
use sim::level::View;
use sim::place::Edits;
use world::{BlockId, STONE};

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 装着 `rmc_test_a` 建一局，玩家挪到旁边，不占场景用到的格子。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(5.5, 64.0, 5.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

/// 在一次 `Edits` 里做 `f`，改动写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    r
}

/// 把 `p` 写成 `b`，确认真的写上了。
fn write(g: &mut Game, p: IVec3, b: BlockId) {
    edit(g, |e| e.set(p, b));
    assert_eq!(g.world.block(p), b, "前提：{p} 应已写成要放的方块");
}

/// 在 `p` 写入方块 `name`，确认建了方块实体。
fn with_entity(g: &mut Game, p: IVec3, name: &str) {
    write(g, p, block(name));
    assert!(g.lv.entities.contains_key(&p), "前提：{p} 的 {name} 应有方块实体");
}

/// `p` 这一格 `bin` 自己的数据。
fn data(g: &Game, p: IVec3) -> &BinData {
    let be = g.lv.entities.get(&p).unwrap_or_else(|| panic!("{p} 应有方块实体"));
    be.extra.get::<BinData>().unwrap_or_else(|| panic!("{p} 的方块实体应带着 BinData"))
}

// ---------------- 方块实体每刻回调 ----------------

// mod-menus / 方块实体每刻回调 / 每刻一次
#[test]
fn 每刻一次() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:bin");
    clear_bin_ticks();
    assert_eq!(data(&g, P0).ticks, 0, "前提：刚放下时 ticks 是 0");
    g.tick(10);
    assert_eq!(data(&g, P0).ticks, 10, "走 10 刻后数据里的 ticks 应是 10");
    assert_eq!(bin_ticks(), vec![P0; 10], "回调应调 10 次，参数都是 (0,64,0)");
}

// mod-menus / 方块实体每刻回调 / 挖掉就停
#[test]
fn 挖掉就停() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:bin");
    clear_bin_ticks();
    g.tick(3);
    assert_eq!(bin_ticks().len(), 3, "前提：走 3 刻应调 3 次");
    write(&mut g, P0, STONE);
    g.tick(5);
    assert_eq!(bin_ticks().len(), 3, "换成石头后不应再调，一共 3 次");
}

// mod-menus / 方块实体每刻回调 / 没有回调的不受影响
#[test]
fn 没有回调的不受影响() {
    let (mut g, _r) = game();
    let krate = block("rmc_test_a:crate");
    with_entity(&mut g, P0, "rmc_test_a:crate");
    let ty = sim::block_entity::of_state(krate).expect("rmc_test_a:crate 应有方块实体类型");
    assert!(ty.ty.ticker.is_none(), "前提：rmc_test_a:crate 没有每刻回调");
    let cobble = stack("minecraft:cobblestone", 5);
    edit(&mut g, |e| e.entity(P0).items[0] = Some(cobble.clone()));
    g.tick(10);
    assert_eq!(g.world.block(P0), krate, "方块应还在");
    let be = g.lv.entities.get(&P0).expect("走 10 刻后方块实体应还在");
    assert_eq!(be.items[0], Some(cobble), "格子 0 应还是 5 个圆石");
}

// ---------------- 方块实体自己的数据随存档 ----------------

// mod-menus / 方块实体自己的数据随存档 / 换方块就没了
#[test]
fn 换方块就没了() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:bin");
    let be = g.lv.entities.get_mut(&P0).expect("前提：有方块实体");
    be.extra.get_mut::<BinData>().expect("前提：bin 带着 BinData").label = "甲".to_owned();
    assert_eq!(data(&g, P0).label, "甲", "前提：label 已改成 甲");
    write(&mut g, P0, STONE);
    with_entity(&mut g, P0, "rmc_test_a:bin");
    assert_eq!(data(&g, P0).label, "", "换成石头再换回来，label 应是空串");
}
