//! client 层的方块实体数据、每刻、名字的场景测试（openspec 变更 mod-menus，规格 `mod-menus`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖 5 个场景：
//! - 「方块实体每刻回调」里的「读档后接着走」；
//! - 「方块实体自己的数据随存档」里的「存下再读回来」「旧存档没有数据」；
//! - 「自定义名字」里的「放下后标题是名字」「名字随存档」。
//!
//! 约定：
//! - 测试本体用 `testkit::with_test_mods` 在子进程里跑；`game` 把同样只装 `rmc_test_a` 的事件总线放进 `hooks::shared()`；
//! - 保存走 `LevelData::capture` 加 `save::testkit::write`（和游戏里保存同一条路），读档走 `save::open` 加
//!   `LevelData::restore`，读出来的 `Level` 换进这一局；世界目录是系统临时目录下的 `rmc-test-*`，由 `Root` 守卫删掉；
//! - 旧存档：把存出来的 `level.json` 里这个方块实体记录的 `extra` 键去掉；
//! - 放下改过名的物品：先放方块，再像 client 那样调 `Edits::unpack`；
//! - 期望值一律来自规格。

use crate::gui::Gui;
use crate::gui::screen::Screen;
use crate::hooks::{set_for_test, shared};
use crate::inventory::Inventory;
use crate::save::testkit::{self, put, temp_root};
use crate::save::{self, LevelData};
use crate::testkit::with_test_mods;
use glam::{DVec3, IVec3};
use modtest::testcap::BinData;
use modtest::{Game, RulesDir, TEST_A, stack};
use sim::hooks::{Env, build};
use sim::item::{Name, Slot, Stack};
use sim::level::{Level, View};
use sim::menu::MenuTypes;
use sim::place::{Edits, Use};
use sim::uses::{Did, Hand, Menu};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use world::blocks::reg;

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);
const BIN: &str = "rmc_test_a:bin";
const GUI: (f32, f32) = (427.0, 240.0);
const BOOKS: [[bool; 2]; 4] = [[false; 2]; 4];

/// 临时世界根目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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

/// 在 `P0` 放下 `s`（一个 `bin` 物品），再像 client 那样把物品上的东西交给放下的方块（`Edits::unpack`）。
fn place_bin(g: &mut Game, s: Stack) {
    assert_eq!(g.place(s.id, P0 - IVec3::Y).map(|(p, _)| p), Some(P0), "前提：bin 应放在 {P0}");
    assert_eq!(reg().block(g.world.block(P0)).name, BIN, "前提：{P0} 应是 bin");
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.unpack(P0, s);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (q, b) in changed {
        g.world.set(IVec3::from(q), b);
    }
    assert!(g.lv.entities.contains_key(&P0), "前提：{P0} 的 bin 应有方块实体");
}

/// 改名为 `零件` 的 `bin`。
fn named_bin() -> Stack {
    Stack { title: Name::new("零件"), ..stack(BIN, 1) }
}

/// `P0` 的方块实体自己的数据。
fn data(lv: &Level) -> &BinData {
    lv.entities.get(&P0).expect("(0,64,0) 应有方块实体").extra.get::<BinData>().expect("bin 的方块实体应带着 BinData")
}

/// 把这一局的 `Level` 和 `P0` 的方块保存成 `root/name`。
fn save_game(g: &Game, root: &Path, name: &str) {
    let mut edits = HashMap::new();
    put(&mut edits, P0, g.world.block(P0));
    let world = testkit::world(&Inventory::default(), LevelData::capture(&g.lv, None));
    testkit::write(root, name, &edits, world).unwrap_or_else(|e| panic!("保存失败：{e}"));
}

/// 读档，读出来的 `Level`（新建的，装着同一份事件总线）换进这一局。
fn load_game(g: &mut Game, root: &Path, name: &str) {
    let l = save::open(root, name).unwrap_or_else(|e| panic!("读存档失败：{e}"));
    let at = testkit::block_at(&l.edits, P0).expect("前提：存档里 (0,64,0) 有方块");
    assert_eq!(reg().block(at).name, BIN, "前提：存档里 (0,64,0) 是 bin");
    let w = l.world.as_ref().expect("存档里应该有 world.json");
    let mut lv = Level::new(w.seed as u64);
    lv.set_hooks(g.hooks.clone());
    w.overworld.level.restore(&mut lv, &l.edits);
    g.lv = lv;
}

/// 世界目录里的 `world.json`。
fn world_json(root: &Path, name: &str) -> serde_json::Value {
    let text = fs::read_to_string(root.join(name).join("world.json")).unwrap_or_else(|e| panic!("读不到 world.json：{e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("world.json 不是 JSON：{e}"))
}

/// 玩家空手右键 `P0` 的顶面（`Edits::use_block`），打开 `bin` 的界面。
fn open(g: &mut Game) -> Screen {
    let u = Use { pos: P0, face: sim::place::UP, point: P0.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: g.player.y_rot, pitch: g.player.x_rot, shift: false };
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
    let key = MenuTypes::of(&shared()).by_name(BIN).expect("前提：应有菜单类型 rmc_test_a:bin");
    assert_eq!(did, Did::Open(Menu::Mod(P0, key)), "前提：右键 bin 应打开它的菜单");
    Screen::try_block(Menu::Mod(P0, key), g.world.block(P0), &g.lv, GUI, &BOOKS).expect("前提：bin 注册了界面，应打开")
}

// ---------------- 方块实体每刻回调 ----------------

// mod-menus / 方块实体每刻回调 / 读档后接着走
#[test]
fn 读档后接着走() {
    with_test_mods(concat!(module_path!(), "::读档后接着走"), || {
        let (mut g, _rules) = game();
        place_bin(&mut g, stack(BIN, 1));
        assert!(g.world.loaded(0, 0), "前提：bin 所在的区块在走刻");
        g.tick(4);
        assert_eq!(data(&g.lv).ticks, 4, "前提：存档前走了 4 刻");

        let root = Root(temp_root("mbe-ticks"));
        save_game(&g, &root.0, "w");
        load_game(&mut g, &root.0, "w");
        assert_eq!(data(&g.lv).ticks, 4, "前提：刚读档时还是 4");

        g.tick(6);
        assert_eq!(data(&g.lv).ticks, 10, "读档后再走 6 刻");
    });
}

// ---------------- 方块实体自己的数据随存档 ----------------

// mod-menus / 方块实体自己的数据随存档 / 存下再读回来
#[test]
fn 存下再读回来() {
    with_test_mods(concat!(module_path!(), "::存下再读回来"), || {
        let (mut g, _rules) = game();
        place_bin(&mut g, stack(BIN, 1));
        assert_eq!(data(&g.lv).label, "", "前提：刚放下时 label 是空串");
        g.lv.entities.get_mut(&P0).unwrap().extra.get_mut::<BinData>().unwrap().label = "甲".into();

        let root = Root(temp_root("mbe-label"));
        save_game(&g, &root.0, "w");
        load_game(&mut g, &root.0, "w");
        assert_eq!(data(&g.lv).label, "甲", "读回来的 label");
    });
}

// mod-menus / 方块实体自己的数据随存档 / 旧存档没有数据
#[test]
fn 旧存档没有数据() {
    with_test_mods(concat!(module_path!(), "::旧存档没有数据"), || {
        let (mut g, _rules) = game();
        place_bin(&mut g, stack(BIN, 1));
        {
            let be = g.lv.entities.get_mut(&P0).unwrap();
            be.items[0] = Some(stack("minecraft:cobblestone", 5));
            // 存进去的 label 不是默认值，读出来是空串才说明这份数据真的不在存档里
            be.extra.get_mut::<BinData>().unwrap().label = "甲".into();
        }
        let root = Root(temp_root("mbe-old"));
        save_game(&g, &root.0, "w");

        // 存档版本号没有因为这份数据变：和只有一个原版箱子的世界比
        let mut edits = HashMap::new();
        put(&mut edits, P0, reg().default_of("chest").unwrap());
        testkit::write(&root.0, "plain", &edits, testkit::world(&Inventory::default(), LevelData::default())).unwrap_or_else(|e| panic!("保存失败：{e}"));
        let plain = world_json(&root.0, "plain");
        assert!(plain["version"].is_u64(), "前提：world.json 里有版本号");
        assert_eq!(world_json(&root.0, "w")["version"], plain["version"], "world.json 的存档版本号不应变");
        assert_eq!(testkit::level_json(&root.0, "w")["version"], testkit::level_json(&root.0, "plain")["version"], "level.json 的存档版本号不应变");
        let region = testkit::region_version(&root.0, "plain");
        assert!(region.is_some(), "前提：有区域文件");
        assert_eq!(testkit::region_version(&root.0, "w"), region, "区域文件的存档版本号不应变");

        // 两份存档走同一个写入器，再用固定值核对当前格式的版本号。
        assert_eq!(world_json(&root.0, "w")["version"], serde_json::json!(4), "world.json 应是版本 4");
        assert_eq!(testkit::level_json(&root.0, "w")["version"], serde_json::json!(4), "level.json 应是版本 4");
        assert_eq!(testkit::region_version(&root.0, "w"), Some(4), "区域文件应是版本 4");

        // 去掉这份数据，就是旧存档的样子
        testkit::edit_level(&root.0, "w", |j| {
            let list = j["level"]["blocks"].as_array_mut().expect("前提：level.json 里有 level.blocks");
            let rec = list.iter_mut().find(|b| b["pos"] == serde_json::json!([0, 64, 0])).expect("前提：存档里有 (0,64,0) 的方块实体记录");
            let gone = rec.as_object_mut().expect("前提：方块实体记录是对象").remove("extra").expect("前提：去掉之前记录里有 extra");
            assert_eq!(gone["label"], "甲", "前提：去掉的就是 bin 自己的数据");
        });

        load_game(&mut g, &root.0, "w");
        let be = &g.lv.entities[&P0];
        assert_eq!(be.items.first().cloned().flatten().map(|s| (s.name(), s.count)), Some((stack("minecraft:cobblestone", 1).name(), 5)), "读档后格子 0");
        assert_eq!(data(&g.lv).label, "", "读档后 label 应是空串");
    });
}

// ---------------- 自定义名字 ----------------

// mod-menus / 自定义名字 / 放下后标题是名字
#[test]
fn 放下后标题是名字() {
    with_test_mods(concat!(module_path!(), "::放下后标题是名字"), || {
        let (mut g, _rules) = game();
        place_bin(&mut g, named_bin());
        let sc = open(&mut g);
        let gui = Gui::new(None, None, "zh_cn");
        assert_eq!(sc.mod_menu_title(&gui), "零件", "界面标题");
    });
}

// mod-menus / 自定义名字 / 名字随存档
#[test]
fn 名字随存档() {
    with_test_mods(concat!(module_path!(), "::名字随存档"), || {
        let (mut g, _rules) = game();
        place_bin(&mut g, named_bin());
        assert_eq!(g.lv.entities[&P0].title.as_str(), "零件", "前提：存档前方块实体的名字");

        let root = Root(temp_root("mbe-name"));
        save_game(&g, &root.0, "w");
        load_game(&mut g, &root.0, "w");
        let be = g.lv.entities.get(&P0).expect("读档后 (0,64,0) 应有方块实体");
        assert_eq!(be.title.as_str(), "零件", "读档后方块实体的名字");
    });
}
