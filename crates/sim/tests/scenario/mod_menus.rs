//! mod-menus 能力在 sim 层的场景测试（openspec 变更 mod-menus，规格 `specs/mod-menus/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖（5 个）：「注册菜单类型」3 个、「方块打开自己的菜单」里的「开关回调」「没有方块实体不打开」。
//!
//! 约定：
//! - 用 `modtest::Game`（y < 64 是石头，其余空气）和测试模组 `rmc_test_a`（`modtest::testmenu`）；
//! - 开关回调记进本线程的 `modtest::testbe::openers()`；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::testbe::{clear_openers, openers};
use modtest::testmenu::{BAD_MENU, DUP_MENU};
use modtest::{Game, RulesDir, TEST_A, block};
use sim::hooks::{Env, ModDef, build};
use sim::menu::{MenuKey, MenuTypes, SlotAt};
use sim::place::{Edits, UP, Use};
use sim::uses::{Did, Hand, Menu};
use world::log::Capture;

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 装着 `rmc_test_a` 建一局，玩家挪到 (2.5,64,2.5)，不占 (0,64,0)。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(2.5, 64.0, 2.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

/// 菜单类型 `rmc_test_a:bin` 的句柄。
fn bin_key(g: &Game) -> MenuKey {
    MenuTypes::of(&g.hooks).by_name("rmc_test_a:bin").expect("按名字 rmc_test_a:bin 应查得到菜单类型")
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

/// 空手对着 `p` 的顶面走一次方块的右键反应（`Edits::use_block`），返回结果。
fn use_block(g: &mut Game, p: IVec3) -> Did {
    let u = Use { pos: p, face: UP, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
    let eye = g.player.pos + DVec3::new(0.0, 1.62, 0.0);
    let mut held = None;
    edit(g, |e| {
        let mut hand = Hand {
            held: &mut held,
            creative: false,
            hungry: true,
            ate: None,
            eye,
            give: Vec::new(),
            hotbar: Some([const { None }; 9]),
            seated: false,
            meal: None,
            bag: None,
            shift: false,
            say: None,
            hurt: (sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        e.use_block(&u, &mut hand)
    })
}

/// 单独建一次事件总线（不装全局注册表），返回出错信息；建成功了直接失败。
fn build_err(m: &ModDef) -> String {
    let rules = RulesDir::new();
    match build(&[m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("模组 {} 应启动失败，实际启动成功", m.id),
        Err(e) => e,
    }
}

// ---------------- 注册菜单类型 ----------------

// mod-menus / 注册菜单类型 / 注册成功
#[test]
fn 注册成功() {
    let (g, _r) = game();
    let t = MenuTypes::of(&g.hooks).get(bin_key(&g)).expect("rmc_test_a:bin 的句柄应取得到菜单类型");
    assert_eq!(t.slots.len(), 45, "应有 45 个格子");
    let at = |i: usize| (t.slots[i].at, t.slots[i].x, t.slots[i].y);
    assert_eq!(at(0), (SlotAt::Container(0), 62, 17), "第 0 个格子");
    assert_eq!(at(9), (SlotAt::Player(9), 8, 84), "第 9 个格子");
    assert_eq!(at(36), (SlotAt::Player(0), 8, 142), "第 36 个格子");
}

// mod-menus / 注册菜单类型 / 名字重复
#[test]
fn 名字重复() {
    let e = build_err(&DUP_MENU);
    assert!(e.contains("rmc_test_a:dup_menu"), "报错信息里应含有 rmc_test_a:dup_menu，实际：{e}");
}

// mod-menus / 注册菜单类型 / 玩家格子编号超出
#[test]
fn 玩家格子编号超出() {
    let e = build_err(&BAD_MENU);
    assert!(e.contains("rmc_test_a:bad_menu"), "报错信息里应含有 rmc_test_a:bad_menu，实际：{e}");
}

// ---------------- 方块打开自己的菜单 ----------------

// mod-menus / 方块打开自己的菜单 / 开关回调
#[test]
fn 开关回调() {
    let (mut g, _r) = game();
    edit(&mut g, |e| e.set(P0, block("rmc_test_a:bin")));
    assert!(g.lv.entities.contains_key(&P0), "前提：(0,64,0) 的 rmc_test_a:bin 应有方块实体");
    let menu = Menu::Mod(P0, bin_key(&g));
    clear_openers();
    edit(&mut g, |e| e.view(&menu, true));
    assert_eq!(openers(), vec![("open", P0)], "打开后应只调了一次“打开”");
    edit(&mut g, |e| e.view(&menu, false));
    assert_eq!(openers(), vec![("open", P0), ("close", P0)], "关上后应是“打开”“关上”各一次，先开后关");
}

// mod-menus / 方块打开自己的菜单 / 没有方块实体不打开
//
// 警告收集器看得到所有线程的警告，所以用一个别处不会出现的坐标，认出是这一格的警告。
#[test]
fn 没有方块实体不打开() {
    let (mut g, _r) = game();
    // 对照：有方块实体的 bin 用同样的右键打得开，说明下面的“不打开”不是右键没走到
    edit(&mut g, |e| e.set(P0, block("rmc_test_a:bin")));
    let key = bin_key(&g);
    let did = use_block(&mut g, P0);
    assert!(matches!(did, Did::Open(m) if m == Menu::Mod(P0, key)), "前提：右键 rmc_test_a:bin 应打开菜单 rmc_test_a:bin");

    let p = IVec3::new(7341, 64, 0);
    g.player.pos = p.as_dvec3() + DVec3::new(2.5, 0.0, 2.5);
    g.player.old_pos = g.player.pos;
    edit(&mut g, |e| e.set(p, block("rmc_test_a:lost_menu")));
    assert!(!g.lv.entities.contains_key(&p), "前提：rmc_test_a:lost_menu 没有方块实体");
    let log = Capture::start();
    let did = use_block(&mut g, p);
    assert!(!matches!(did, Did::Open(_)), "没有方块实体的一格不应打开界面");
    assert!(log.has("7341"), "应有一条写明这一格的警告，实际收到：{:?}", log.lines());
}
