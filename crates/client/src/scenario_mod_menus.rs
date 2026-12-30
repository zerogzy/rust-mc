//! client 层的菜单和界面场景测试（openspec 变更 mod-menus，规格 `mod-menus`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖 11 个场景：
//! - 「方块打开自己的菜单」里的「右键打开」「放进去的东西写回」；
//! - 「格子的规则」全部 2 个；
//! - 「Shift 点击按菜单的搬法」全部 3 个；
//! - 「注册界面」全部 4 个。
//!
//! 约定：
//! - 测试本体用 `testkit::with_test_mods` 在子进程里跑；`game` 把同样只装 `rmc_test_a` 的事件总线放进 `hooks::shared()`
//!   （界面从那里取菜单类型和注册的界面）；
//! - 右键走 `Edits::use_block`，打开界面走 `Screen::try_block`（main.rs 收到 `Did::Open` 后调的同一个函数），点击走
//!   `Screen::mouse_down` / `mouse_up`，每次点完 `update`，关界面 `close`，和 main.rs 同一顺序；
//! - 鼠标坐标和期望值一律由规格的数字算：窗口的界面大小 427×240 时界面左上角 (125, 37)，加上格子在菜单里的位置。

use crate::gui::Gui;
use crate::gui::screen::Screen;
use crate::hooks::{set_for_test, shared};
use crate::inventory::Inventory;
use crate::testkit::{with_port, with_test_mods};
use glam::{DVec3, IVec3};
use modapi::client::menu::MenuScreens;
use modtest::testmenu::{BIN_TEXTURE, TWICE_SCREEN};
use modtest::{Game, RulesDir, TEST_A, stack};
use sim::hooks::{Env, build};
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::menu::{MenuKey, MenuTypes};
use sim::place::{Edits, Use};
use sim::uses::{Did, Hand, Menu};
use world::blocks::reg;

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);
const GUI: (f32, f32) = (427.0, 240.0);
const BOOKS: [[bool; 2]; 4] = [[false; 2]; 4];
/// 规格：界面大小 427×240 时 176×166 的界面左上角在这里。
const ORIGIN: (f32, f32) = (125.0, 37.0);

/// 菜单里画在 (x, y) 的格子的中心（鼠标坐标）。
fn center(x: i32, y: i32) -> (f32, f32) {
    (ORIGIN.0 + x as f32 + 8.0, ORIGIN.1 + y as f32 + 8.0)
}

/// `bin` 的容器第 `k` 格：3×3，左上角 (62, 17)，间距 18。
fn boxed(k: i32) -> (f32, f32) {
    center(62 + k % 3 * 18, 17 + k / 3 * 18)
}

/// 快捷栏第 `k` 格（从 0 数）：(8, 142) 起，间距 18。
fn hotbar(k: i32) -> (f32, f32) {
    center(8 + k * 18, 142)
}

/// 用 `rmc_test_a` 建一局，同样的事件总线放进 `hooks::shared()`；玩家挪到 (2.5,64,2.5)，不挡着要放方块的格子。
/// 只能在 `with_test_mods` 的子进程里调，一个测试调一次。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    set_for_test(build(&[&TEST_A], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let stand = DVec3::new(2.5, 64.0, 2.5);
    g.player.pos = stand;
    g.player.old_pos = stand;
    (g, rules)
}

/// 玩家对着 `at` 下面那格石头的顶面放方块物品 `name`，放在 `at`；断言放上了、这一格有方块实体。
fn place(g: &mut Game, name: &str, at: IVec3) {
    let item = stack(name, 1);
    assert_eq!(g.place(item.id, at - IVec3::Y).map(|(p, _)| p), Some(at), "{name} 应放在 {at}");
    assert_eq!(reg().block(g.world.block(at)).name, reg().block(item.id).name, "{at} 应是 {name}");
    assert!(g.lv.entities.contains_key(&at), "前提：{at} 的 {name} 应有方块实体");
}

fn key_of(id: &str) -> MenuKey {
    MenuTypes::of(&shared()).by_name(id).unwrap_or_else(|| panic!("前提：应有菜单类型 {id}"))
}

/// 物品和数量，写成一样的形式好比较。
fn key(s: Slot) -> Option<(&'static str, u8)> {
    s.map(|s| (s.name(), s.count))
}

fn want(name: &str, n: u8) -> Option<(&'static str, u8)> {
    key(Some(stack(name, n)))
}

/// 玩家空手右键 `p` 的顶面（`Edits::use_block`），返回方块的反应。
fn right_click(g: &mut Game, p: IVec3) -> Did {
    let u = Use { pos: p, face: sim::place::UP, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: g.player.y_rot, pitch: g.player.x_rot, shift: false };
    let eye = g.player.pos + DVec3::new(0.0, 1.62, 0.0);
    let mut held: Slot = None;
    let mut e = Edits::new(&g.world, &mut g.lv);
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
    let did = e.use_block(&u, &mut hand);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (q, b) in changed {
        g.world.set(IVec3::from(q), b);
    }
    did
}

/// 开着 `P0` 的 `bin` 界面的一局。
struct Bench {
    g: Game,
    _rules: RulesDir,
    gui: Gui,
    inv: Inventory,
    sc: Screen,
}

impl Bench {
    /// 放下 `bin`，容器里先放好 `items`，空手右键打开。
    fn open(items: &[(usize, Stack)]) -> Self {
        let (mut g, rules) = game();
        place(&mut g, "rmc_test_a:bin", P0);
        let be = g.lv.entities.get_mut(&P0).unwrap();
        assert_eq!(be.items.len(), 9, "前提：bin 有 9 格");
        for (i, s) in items.iter().cloned() {
            be.items[i] = Some(s);
        }
        let did = right_click(&mut g, P0);
        assert_eq!(did, Did::Open(Menu::Mod(P0, key_of("rmc_test_a:bin"))), "右键 bin 应打开菜单 rmc_test_a:bin");
        let Did::Open(m) = did else { unreachable!() };
        let sc = Screen::try_block(m, g.world.block(P0), &g.lv, GUI, &BOOKS).expect("bin 注册了界面，应打开");
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = GUI;
        Self { g, _rules: rules, gui, inv: Inventory::default(), sc }
    }

    /// 左键点一下（按下、松开），再像 main.rs 那样 `update`。
    fn click(&mut self, (x, y): (f32, f32), shift: bool) {
        let gui = &mut self.gui;
        with_port(&mut self.sc, &mut self.inv, &mut self.g.lv, |sc, port| {
            sc.mouse_down(gui, port, x, y, 0, shift);
            sc.mouse_up(gui, port, x, y, 0, shift);
            sc.update(gui, port);
        });
    }

    fn close(&mut self) {
        with_port(&mut self.sc, &mut self.inv, &mut self.g.lv, |sc, port| sc.close(port));
    }

    /// 界面上鼠标在 `at` 时下面那一格的东西。
    fn shown(&self, at: (f32, f32)) -> Option<(&'static str, u8)> {
        key(self.sc.under(&self.inv, at.0, at.1))
    }

    /// 方块实体的 9 格。
    fn items(&self) -> Vec<Option<(&'static str, u8)>> {
        self.g.lv.entities[&P0].items.iter().map(|s| key(s.clone())).collect()
    }

    /// 玩家物品栏 36 格里有东西的：(第几格, 东西)。
    fn bag(&self) -> Vec<(usize, Option<(&'static str, u8)>)> {
        self.inv.items.iter().enumerate().filter(|s| s.1.is_some()).map(|(i, s)| (i, key(s.clone()))).collect()
    }
}

/// 只有列出的格子有东西的 9 格容器。
fn only(list: &[(usize, &str, u8)]) -> Vec<Option<(&'static str, u8)>> {
    let mut v = vec![None; 9];
    for &(i, name, n) in list {
        v[i] = want(name, n);
    }
    v
}

// ---------------- 方块打开自己的菜单 ----------------

// mod-menus / 方块打开自己的菜单 / 右键打开
#[test]
fn 右键打开() {
    with_test_mods(concat!(module_path!(), "::右键打开"), || {
        // Bench::open 里断言打开的是菜单 rmc_test_a:bin
        let b = Bench::open(&[(4, stack("minecraft:dirt", 3))]);
        assert_eq!(b.shown(center(80, 35)), want("minecraft:dirt", 3), "界面 (80, 35) 的格子");
    });
}

// mod-menus / 方块打开自己的菜单 / 放进去的东西写回
#[test]
fn 放进去的东西写回() {
    with_test_mods(concat!(module_path!(), "::放进去的东西写回"), || {
        let mut b = Bench::open(&[]);
        b.inv.items[0] = Some(stack("minecraft:cobblestone", 5));
        b.click(hotbar(0), false);
        assert_eq!(key(b.inv.carried.clone()), want("minecraft:cobblestone", 5), "点快捷栏第 1 格后鼠标上");
        b.click(boxed(0), false);
        b.close();
        assert_eq!(b.items(), only(&[(0, "minecraft:cobblestone", 5)]), "方块实体的格子");
        assert_eq!(key(b.inv.items[0].clone()), None, "快捷栏第 1 格应是空的");
        assert_eq!(b.bag(), vec![], "圆石不应还在玩家物品栏里");
    });
}

// ---------------- 格子的规则 ----------------

// mod-menus / 格子的规则 / 不收的放不进去
#[test]
fn 不收的放不进去() {
    with_test_mods(concat!(module_path!(), "::不收的放不进去"), || {
        let mut b = Bench::open(&[]);
        b.inv.carried = Some(stack("minecraft:dirt", 5));
        b.click(boxed(8), false);
        assert_eq!(b.shown(boxed(8)), None, "界面上容器第 8 格应还是空的");
        assert_eq!(b.items(), only(&[]), "方块实体应还是空的");
        assert_eq!(key(b.inv.carried.clone()), want("minecraft:dirt", 5), "鼠标上应还是 5 个泥土");

        // 对照：同一个位置放得进圆石，说明上面确实点在第 8 格上。中间先把泥土放进快捷栏，免得连点同一格算成双击
        b.click(hotbar(5), false);
        assert_eq!(key(b.inv.carried), None, "对照的前提：泥土放进了快捷栏");
        b.inv.carried = Some(stack("minecraft:cobblestone", 5));
        b.click(boxed(8), false);
        assert_eq!(b.items(), only(&[(8, "minecraft:cobblestone", 5)]), "对照：第 8 格收圆石");
    });
}

// mod-menus / 格子的规则 / 每格上限
#[test]
fn 每格上限() {
    with_test_mods(concat!(module_path!(), "::每格上限"), || {
        let mut b = Bench::open(&[]);
        b.inv.carried = Some(stack("minecraft:dirt", 5));
        b.click(boxed(7), false);
        assert_eq!(b.items(), only(&[(7, "minecraft:dirt", 1)]), "第 7 格应是 1 个泥土");
        assert_eq!(key(b.inv.carried), want("minecraft:dirt", 4), "鼠标上应剩 4 个");
    });
}

// ---------------- Shift 点击按菜单的搬法 ----------------

// mod-menus / Shift 点击按菜单的搬法 / 容器搬到玩家
#[test]
fn 容器搬到玩家() {
    with_test_mods(concat!(module_path!(), "::容器搬到玩家"), || {
        let mut b = Bench::open(&[(0, stack("minecraft:dirt", 5))]);
        assert_eq!(b.bag(), vec![], "前提：玩家物品栏是空的");
        b.click(boxed(0), true);
        assert_eq!(b.items(), only(&[]), "容器应空了");
        assert_eq!(b.bag(), vec![(8, want("minecraft:dirt", 5))], "5 个泥土应在玩家物品栏第 8 格");
        assert_eq!(b.shown(hotbar(8)), want("minecraft:dirt", 5), "界面上快捷栏最后一格");
    });
}

// mod-menus / Shift 点击按菜单的搬法 / 按东西分流
#[test]
fn 按东西分流() {
    with_test_mods(concat!(module_path!(), "::按东西分流"), || {
        let mut b = Bench::open(&[]);
        b.inv.items[0] = Some(stack("minecraft:cobblestone", 5));
        b.inv.items[1] = Some(stack("minecraft:dirt", 5));
        b.click(hotbar(0), true);
        assert_eq!(b.items(), only(&[(8, "minecraft:cobblestone", 5)]), "Shift 点圆石后的容器");
        b.click(hotbar(1), true);
        assert_eq!(b.items(), only(&[(0, "minecraft:dirt", 5), (8, "minecraft:cobblestone", 5)]), "再 Shift 点泥土后的容器");
        assert_eq!(b.bag(), vec![], "快捷栏应搬空了");
    });
}

// mod-menus / Shift 点击按菜单的搬法 / 搬不动就不动
#[test]
fn 搬不动就不动() {
    with_test_mods(concat!(module_path!(), "::搬不动就不动"), || {
        let full: Vec<(usize, Stack)> = (0..8).map(|i| (i, stack("minecraft:stone", if i == 7 { 1 } else { 64 }))).collect();
        let mut b = Bench::open(&full);
        b.inv.items[0] = Some(stack("minecraft:dirt", 5));
        let before = b.items();
        assert_eq!(before[8], None, "前提：第 8 格是空的");
        assert_eq!(b.shown(hotbar(0)), want("minecraft:dirt", 5), "前提：点的是快捷栏里的泥土");
        b.click(hotbar(0), true);
        assert_eq!(b.items(), before, "容器应没有变化");
        assert_eq!(b.bag(), vec![(0, want("minecraft:dirt", 5))], "快捷栏里应还是 5 个泥土");
        assert_eq!(key(b.inv.carried), None, "鼠标上不应有东西");
    });
}

// ---------------- 注册界面 ----------------

// mod-menus / 注册界面 / 默认的位置
#[test]
fn 默认的位置() {
    with_test_mods(concat!(module_path!(), "::默认的位置"), || {
        let _g = game();
        // 测试模组给 bin 注册界面时只给了贴图
        let hooks = shared();
        let s = MenuScreens::get(&hooks, key_of("rmc_test_a:bin")).expect("bin 注册了界面");
        assert_eq!(s.texture, BIN_TEXTURE, "贴图");
        assert_eq!(s.size, (176, 166), "宽高");
        assert_eq!(s.title, (8, 6), "标题的位置");
        assert_eq!(s.inventory_label, (8, 72), "玩家物品栏标题的位置");
        assert_eq!(s.label_color, 0xFF40_4040, "标题颜色");
    });
}

// mod-menus / 注册界面 / 界面大小和居中
#[test]
fn 界面大小和居中() {
    with_test_mods(concat!(module_path!(), "::界面大小和居中"), || {
        let mut b = Bench::open(&[]);
        // 容器第 0 格图标的左上角在 (187, 54)，格子的中心再加 (8, 8)
        let i = b.sc.test_slot_of(crate::gui::screen::SlotRef::Box(0)).expect("界面里应有容器第 0 格");
        assert_eq!(b.sc.test_slot_center(i), (187.0 + 8.0, 54.0 + 8.0), "容器第 0 格的中心");
        assert_eq!(b.sc.bounds(), (125.0, 125.0 + 176.0), "界面左右边");

        // 界面的四条边：拿着东西点界面外会扔掉，点界面里的空白处不会
        let mut thrown = |x: f32, y: f32| {
            b.inv.carried = Some(stack("minecraft:dirt", 1));
            b.click((x, y), false);
            b.inv.carried.is_none()
        };
        let (l, t, r, d) = (125.0, 37.0, 125.0 + 176.0, 37.0 + 166.0);
        assert!(!thrown(l + 0.5, t + 0.5), "左上角里面一点应在界面里");
        assert!(!thrown(r - 0.5, d - 0.5), "右下角里面一点应在界面里");
        assert!(thrown(l - 0.5, t + 0.5), "左边 125 外面应在界面外");
        assert!(thrown(l + 0.5, t - 0.5), "上边 37 外面应在界面外");
        assert!(thrown(r + 0.5, d - 0.5), "右边 301 外面应在界面外");
        assert!(thrown(r - 0.5, d + 0.5), "下边 203 外面应在界面外");
    });
}

// mod-menus / 注册界面 / 没有注册界面的菜单
#[test]
fn 没有注册界面的菜单() {
    with_test_mods(concat!(module_path!(), "::没有注册界面的菜单"), || {
        let (mut g, _rules) = game();
        place(&mut g, "rmc_test_a:no_screen", P0);
        let log = world::log::Capture::start();
        let did = right_click(&mut g, P0);
        assert_eq!(did, Did::Open(Menu::Mod(P0, key_of("rmc_test_a:no_screen"))), "右键要打开的菜单");
        let Did::Open(m) = did else { unreachable!() };
        let sc = Screen::try_block(m, g.world.block(P0), &g.lv, GUI, &BOOKS);
        assert!(sc.is_none(), "没有注册界面，不应有界面打开");
        let hits = log.lines().iter().filter(|l| l.contains("rmc_test_a:no_screen")).count();
        assert_eq!(hits, 1, "应有一条含 rmc_test_a:no_screen 的警告：{:?}", log.lines());
    });
}

// mod-menus / 注册界面 / 重复注册界面
#[test]
fn 重复注册界面() {
    with_test_mods(concat!(module_path!(), "::重复注册界面"), || {
        let rules = RulesDir::new();
        match build(&[&TWICE_SCREEN], &Env { rules_dir: rules.path().to_path_buf() }) {
            Ok(_) => panic!("给同一种菜单注册两次界面应启动失败，实际启动成功"),
            Err(e) => assert!(e.contains("rmc_test_a:twice"), "报错信息里应有 rmc_test_a:twice：{e}"),
        }
    });
}

// ---------------- 自带菜单的五格方块（openspec 变更 vanilla-extra-brewing，specs/container-rules/spec.md） ----------------

/// 在装了 `modtest::testmenu::FIVE` 的子进程里跑。
fn with_five(test: &str, body: impl FnOnce()) {
    crate::testkit::with_mods(test, &[&modtest::testmenu::FIVE], body);
}

/// 在 [`P0`] 放一个 `five`，里面先放好 `items`。只能在 [`with_five`] 里调。
fn five(items: &[(usize, Stack)]) -> Game {
    let mut g = Game::with_hooks(shared(), 1);
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.set(P0, reg().default_of("rmc_test_five:five").expect("登记过"));
    for (i, s) in items.iter().cloned() {
        e.entity(P0).items[i] = Some(s);
    }
    e.flush();
    let changed = e.finish();
    drop(e);
    for (q, b) in changed {
        g.world.set(IVec3::from(q), b);
    }
    g
}

// container-rules / 自带菜单的方块实体 / 五格的方块实体（存档再读）
#[test]
fn own_menu_block_entity_survives_saving() {
    use server::world::save::{LevelData, install_codecs};
    use std::{collections::HashMap, sync::Arc};
    with_five(concat!(module_path!(), "::own_menu_block_entity_survives_saving"), || {
        install_codecs(&shared());
        let st = |name: &str, n: u8| Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"));
        let g = five(&[(0, st("stone", 7)), (3, st("dirt", 64)), (4, st("coal", 1))]);
        let before = g.lv.entities[&P0].items.clone();
        assert_eq!(before, [Some(st("stone", 7)), None, None, Some(st("dirt", 64)), Some(st("coal", 1))], "前提：正好五格");

        let data: LevelData = serde_json::from_str(&serde_json::to_string(&LevelData::capture(&g.lv, None)).unwrap()).unwrap();
        let mut back = Game::with_hooks(shared(), 1);
        let column = HashMap::from([((P0.x & 15) as u32 | ((P0.z & 15) as u32) << 4 | (P0.y as u32) << 8, g.world.block(P0))]);
        data.restore(&mut back.lv, &HashMap::from([((P0.x >> 4, P0.z >> 4), Arc::new(column))]));
        assert_eq!(back.lv.entities.get(&P0).expect("读回来应有方块实体").items, before);
    });
}

// container-rules / 空格子的图标 / 放了东西就没有图标
#[test]
fn jar_empty_slot_icon_goes_away() {
    use crate::gui::canvas::Canvas;
    with_five(concat!(module_path!(), "::jar_empty_slot_icon_goes_away"), || {
        let jar = crate::paths::jar().expect("要本机的原版 jar，图标在里面");
        let mut gui = Gui::new(Some(assets::Jar::open(&jar).unwrap_or_else(|e| panic!("打不开原版 jar：{e}"))), None, "en_us");
        gui.size = GUI;
        let icon = gui.sprite(modtest::testmenu::FIVE_ICON.trim_start_matches("minecraft:")).expect("前提：原版有这个精灵");
        let icon = [icon.x, icon.y, icon.x + icon.w, icon.y + icon.h].map(|v| v as f32);
        let dirt = Stack::named("dirt", 1).expect("有泥土");
        // 界面里画了几次图标，都画在哪；第 4 格下面是什么
        let mut look = |items: &[(usize, Stack)]| {
            let g = five(items);
            let menu = Menu::Mod(P0, key_of("rmc_test_five:five"));
            let mut sc = Screen::try_block(menu, g.world.block(P0), &g.lv, GUI, &BOOKS).expect("应打得开");
            let mut cv = Canvas::new(1.0, gui.atlas.white);
            sc.draw(&mut gui, &mut cv, &::game::Game::new(DVec3::ZERO, sim::player::GameMode::Survival), &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            // 一个四边形六个顶点，第一个是左上角，第三个是右下角
            let quads = cv.verts.chunks(6).filter(|q| [q[0].uv, q[2].uv].concat() == icon);
            let at: Vec<[f32; 2]> = quads.map(|q| q[0].pos).collect();
            let (x, y) = center(80, 20);
            (at, sc.under(&Inventory::default(), x, y))
        };
        // 第 4 格在 (80, 20)
        assert_eq!(look(&[]), (vec![[ORIGIN.0 + 80.0, ORIGIN.1 + 20.0]], None), "空着时只有这一格画图标");
        assert_eq!(look(&[(4, dirt.clone())]), (vec![], Some(dirt.clone())), "放了东西就不画了");
        assert_eq!(look(&[(1, dirt)]).0.len(), 1, "别的格子有东西不影响");
    });
}
