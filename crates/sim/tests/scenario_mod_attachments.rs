//! mod-attachments 能力在 sim 层的场景测试（openspec 变更 mod-registry，任务 8.2，
//! 规格 `openspec/changes/mod-registry/specs/mod-attachments/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖：「注册附件类型」1 个、「第一次取时建默认值」1 个、「能挂附件的地方」2 个、「处理器通过命令改附件」2 个。
//! 「附件随存档保存」4 个和「玩家死后的附件」在 client（`crates/client/src/scenario_mod_attachments.rs`）。
//!
//! 约定（design.md D7、D13）：
//! - 用 `modtest::Game`（测试世界 `Flat`：y < 64 是石头，其余空气），模组列表里放 `modtest::TEST_A`：
//!   附件类型登记在每份 `Hooks` 里，列表里没有 `rmc_test_a` 就没有 `rmc_test_a:counter`；
//!   键用 `modtest::counter(&g.hooks)` 取；
//! - 测试自己定义的模组的处理器要用附件的键时，从本线程的 `KEY` 里取：键要等 `Hooks` 建好才有，
//!   每个测试建好一局以后先 `set_key`，处理器在测试自己的线程里同步调用；
//! - 方块实体用 `Edits::entity` 取（照 `getBlockEntity`：箱子这一格还没建方块实体时建一个新的）；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, TEST_A, counter, stack};
use sim::hooks::{AttachKey, AttachmentType, Attachments, Cmd, Env, Holder, ModDef, Prio, Registrar, UseItemOn, build};
use sim::level::View;
use sim::place::{Edits, UP};
use std::cell::Cell;
use world::blocks::reg;
use world::{AIR, STONE};

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 玩家站的地方：`Game` 默认站在 (0.5,64,0.5)，正好占着 (0,64,0)，往那里放箱子会被自己挡住；
/// 规格没说玩家站在哪，挪到 (2.5,64,2.5)，不占场景里用到的格子，也够得着。
const STAND: DVec3 = DVec3::new(2.5, 64.0, 2.5);

/// 用 `rmc_test_a` 加上这些模组建一局，玩家挪到 [`STAND`]。规则目录随返回值一起活着。
fn game(extra: &[&ModDef]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut mods: Vec<&ModDef> = vec![&TEST_A];
    mods.extend_from_slice(extra);
    let mut g = Game::new(&mods, rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = STAND;
    g.player.old_pos = STAND;
    (g, rules)
}

/// 一个方块顶面的中心（右键顶面时点到的点）。
fn top(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)
}

/// 玩家在 (0,63,0) 石头的顶面上放一个箱子，放在 (0,64,0)。
fn place_chest(g: &mut Game) {
    assert_eq!(g.world.block(IVec3::new(0, 63, 0)), STONE, "前提：(0,63,0) 是石头");
    let chest = stack("minecraft:chest", 1);
    assert_eq!(g.place(chest.id, IVec3::new(0, 63, 0)).map(|(p, _)| p), Some(P0), "箱子应放在 (0,64,0)");
    assert_eq!(reg().block(g.world.block(P0)).name, reg().block(chest.id).name, "(0,64,0) 应是箱子");
}

/// 对 `p` 这一格的方块实体的附件做 `f`（方块实体用 `Edits::entity` 取）。
fn on_entity<R>(g: &mut Game, p: IVec3, f: impl FnOnce(&mut Attachments) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    f(&mut e.entity(p).attachments)
}

thread_local! {
    /// 本测试这一局里 `rmc_test_a:counter` 的键（处理器用）。
    static KEY: Cell<Option<AttachKey<u32>>> = const { Cell::new(None) };
}

fn set_key(k: AttachKey<u32>) {
    KEY.with(|c| c.set(Some(k)));
}

fn key() -> AttachKey<u32> {
    KEY.with(|c| c.get()).expect("测试要先 set_key")
}

// ---------------- 注册附件类型 ----------------

fn register_counter_twice(r: &mut Registrar) {
    r.attachment("counter", AttachmentType::builder(|| 0u32).build());
    r.attachment("counter", AttachmentType::builder(|| 0u32).build());
}
const TWICE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: register_counter_twice };

// mod-attachments / 注册附件类型 / 重复注册
#[test]
fn 重复注册() {
    match build(&[&TWICE], &Env::default()) {
        Ok(_) => panic!("rmc_test_a 两次注册附件类型 counter，启动应失败，结果通过了"),
        Err(e) => assert!(e.contains("rmc_test_a:counter"), "报错信息里应含有 rmc_test_a:counter，实际是：{e}"),
    }
}

// ---------------- 第一次取时建默认值 ----------------

// mod-attachments / 第一次取时建默认值 / 取之前没有，取之后有
#[test]
fn 取之前没有取之后有() {
    let (mut g, _r) = game(&[]);
    let k = counter(&g.hooks);
    assert!(!g.lv.attachments.has_data(k), "第一次问：新建的世界上应没有 rmc_test_a:counter");
    assert_eq!(*g.lv.attachments.get_data(k), 0, "取到的应是默认值 0");
    assert!(g.lv.attachments.has_data(k), "取过以后再问：应有 rmc_test_a:counter");
}

// ---------------- 能挂附件的地方 ----------------

// mod-attachments / 能挂附件的地方 / 箱子拆掉后附件没了
#[test]
fn 箱子拆掉后附件没了() {
    let (mut g, _r) = game(&[]);
    let k = counter(&g.hooks);
    place_chest(&mut g);
    on_entity(&mut g, P0, |a| a.set_data(k, 5));
    assert_eq!(on_entity(&mut g, P0, |a| a.get(k).copied()), Some(5), "前提：箱子上的 rmc_test_a:counter 是 5");

    assert!(g.dig(P0), "挖箱子不应被取消");
    assert_eq!(g.world.block(P0), AIR, "挖掉以后 (0,64,0) 应是空气");
    place_chest(&mut g);

    let has = g.lv.entities.get(&P0).is_some_and(|be| be.attachments.has_data(k));
    assert!(!has, "新箱子上应没有 rmc_test_a:counter");
    assert_eq!(on_entity(&mut g, P0, |a| *a.get_data(k)), 0, "新箱子上取到的 rmc_test_a:counter 应是 0");
}

// mod-attachments / 能挂附件的地方 / 三种持有者互不相干
#[test]
fn 三种持有者互不相干() {
    let (mut g, _r) = game(&[]);
    let k = counter(&g.hooks);
    place_chest(&mut g);
    g.lv.attachments.set_data(k, 1);
    g.player.attachments.set_data(k, 2);
    on_entity(&mut g, P0, |a| a.set_data(k, 3));

    assert_eq!(*g.lv.attachments.get_data(k), 1, "世界上的 rmc_test_a:counter");
    assert_eq!(*g.player.attachments.get_data(k), 2, "玩家上的 rmc_test_a:counter");
    assert_eq!(on_entity(&mut g, P0, |a| *a.get_data(k)), 3, "(0,64,0) 箱子上的 rmc_test_a:counter");
}

// ---------------- 处理器通过命令改附件 ----------------

/// 右键方块事件：读出被点的方块实体上的 counter，交出 `SetData` 设成它加 1。
fn count_clicks(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        let k = key();
        let at = Holder::BlockEntity(ev.pos);
        let n = ctx.data(at, k);
        ctx.cmd(Cmd::set_data(at, k, n + 1));
    });
}
const COUNT_CLICKS: ModDef = ModDef { id: "rmc_test_count_clicks", deps: &[], init: count_clicks };

// mod-attachments / 处理器通过命令改附件 / 右键箱子计数
#[test]
fn 右键箱子计数() {
    let (mut g, _r) = game(&[&COUNT_CLICKS]);
    set_key(counter(&g.hooks));
    place_chest(&mut g);
    assert!(g.held.is_none() && g.offhand.is_none(), "前提：玩家空手");
    for _ in 0..3 {
        g.right_click(P0, UP, top(P0));
    }
    let got = g.lv.entities.get(&P0).and_then(|be| be.attachments.get(key()).copied());
    assert_eq!(got, Some(3), "右键 3 次以后箱子上的 rmc_test_a:counter 应是 3");
}

/// 右键方块事件：给被点的那一格的方块实体交出 `SetData`，设成 5。
fn set_on_clicked(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| ctx.cmd(Cmd::set_data(Holder::BlockEntity(ev.pos), key(), 5)));
}
const SET_ON_CLICKED: ModDef = ModDef { id: "rmc_test_set_on_clicked", deps: &[], init: set_on_clicked };

// mod-attachments / 处理器通过命令改附件 / 那一格没有方块实体
#[test]
fn 那一格没有方块实体() {
    let (mut g, _r) = game(&[&SET_ON_CLICKED]);
    let k = counter(&g.hooks);
    set_key(k);
    g.world.set(P0, STONE);
    assert!(g.lv.entities.get(&P0).is_none(), "前提：(0,64,0) 是石头，没有方块实体");

    let log = world::log::Capture::start();
    let fired = g.right_click(P0, UP, top(P0));
    assert!(fired.cmds.iter().any(|c| matches!(c, Cmd::SetData { holder: Holder::BlockEntity(p), .. } if *p == P0)), "前提：处理器交出了 SetData：{:?}", fired.cmds);

    assert_eq!(g.world.block(P0), STONE, "(0,64,0) 应还是石头");
    assert!(g.lv.entities.get(&P0).is_none(), "(0,64,0) 不应多出方块实体");
    assert!(!g.lv.attachments.has_data(k), "世界上不应有 rmc_test_a:counter");
    assert!(!g.player.attachments.has_data(k), "玩家上不应有 rmc_test_a:counter");
    assert!(log.has("(0,64,0)"), "日志里应有一条含 (0,64,0) 的警告：{:?}", log.lines());
}

