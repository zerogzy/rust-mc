//! client 层的方块实体场景测试（openspec 变更 mod-item-blockentity，
//! 规格 `openspec/changes/mod-item-blockentity/specs/block-entity/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖 6 个场景：
//! - 「格子里的东西随存档」全部 3 个（存档在 client）；
//! - 「打开通用容器界面」里的「右键打开三排」「排数跟着格子数」「放进去的东西在方块实体里」（界面在 client 的 `gui::screen`）。
//!
//! 其余 16 个场景在 `crates/sim/tests/scenario_block_entity.rs`。
//!
//! 约定：
//! - 要用测试模组 `rmc_test_a` 的方块（`crate` 等，见 `modtest::testbe`），测试本体用 `testkit::with_test_mods` 在子进程里跑；
//! - 保存走 `LevelData::capture` / `WorldData::capture` 加 `save::testkit::write`（和游戏里保存同一条路），
//!   读档走 `save::open` 加 `LevelData::restore`；世界目录建在系统临时目录下的 `rmc-test-*`，由 `Root` 守卫删掉；
//! - 右键走 `Edits::use_block`（和 `modtest::Game::right_click` 同样的空手右键），打开界面走 `Screen::block`（client 收到
//!   `Did::Open` 后打开界面的同一个函数），界面里的点击走 `Screen::mouse_down` / `mouse_up`，每次输入后 `update` + `store`、
//!   关界面 `close` + `store`，和 main.rs 里的界面事件处理同一顺序；
//! - 格子的鼠标坐标：先在整个界面上逐像素用 `Screen::under` 找出已知物品所在格子的中心，其余格子按原版 `ChestMenu`
//!   的格距推（格子 18 像素一格；容器第一排在 y 18，快捷栏在 y 18 + 排数×18 + 13 + 58）；
//! - 期望值一律来自规格。

use crate::gui::Gui;
use crate::gui::screen::Screen;
use crate::inventory::Inventory;
use crate::save::testkit::{self, put, temp_root};
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::testkit::with_test_mods;
use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, TEST_A, stack};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::place::{Edits, Use};
use sim::player::{GameMode, Player};
use sim::uses::{Did, Hand, Menu};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use world::blocks::reg;

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);
const GUI: (f32, f32) = (427.0, 240.0);
const BOOKS: [[bool; 2]; 4] = [[false; 2]; 4];

/// 临时世界根目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 用 `rmc_test_a` 建一局；玩家挪到 (2.5,64,2.5)，不挡着要放方块的格子（规格没说玩家站在哪）。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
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

/// 物品、数量、耐久（规格比的就是这三样）。
fn key(s: Slot) -> Option<(&'static str, u8, u16)> {
    s.map(|s| (s.name(), s.count, s.damage))
}

/// 期望的 (物品名, 数量, 耐久用掉多少)，物品名换成和 [`key`] 一样的写法（不经 `modtest::stack`，不顺带装测试模组）。
fn want((name, n, damage): (&str, u8, u16)) -> Option<(&'static str, u8, u16)> {
    let s = Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}"));
    Some((s.name(), n, damage))
}

/// 玩家空手右键 `p` 的顶面（`Edits::use_block`，同 `modtest::Game::right_click` 里的主手那一遍），返回方块的反应。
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
        hotbar: Some([None; 9]),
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

/// 右键 `p`，断言打开了对着这一格的容器界面，再像 client 那样用 `Screen::block` 打开界面。
fn open(g: &mut Game, p: IVec3) -> Screen {
    let did = right_click(g, p);
    assert_eq!(did, Did::Open(Menu::Chest(p, None)), "右键 {p} 应打开对着这一格的容器界面");
    let Did::Open(m) = did else { unreachable!() };
    Screen::block(m, g.world.block(p), &g.lv, GUI, &BOOKS)
}

/// 在整个界面上逐像素找 `want` 所在的那一格，返回格子的中心（鼠标下面是 `want` 的点的外接框中心）。找不到是 None。
fn find(sc: &Screen, inv: &Inventory, want: Stack) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    let mut y = 0.0;
    while y < GUI.1 {
        let mut x = 0.0;
        while x < GUI.0 {
            if sc.under(inv, x, y) == Some(want) {
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
            x += 1.0;
        }
        y += 1.0;
    }
    (lo.0 <= hi.0).then(|| ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0))
}

/// 左键点一下 (x, y)（按下、松开），然后像 main.rs 那样 `update` 再把界面里的东西写回方块实体。
fn click(sc: &mut Screen, g: &mut Gui, inv: &mut Inventory, lv: &mut Level, block: world::BlockId, (x, y): (f32, f32)) {
    sc.mouse_down(g, inv, x, y, 0, false, false);
    sc.mouse_up(g, inv, x, y, 0, false);
    sc.update(g, inv);
    sc.store(lv, block);
}

/// 物品栏里（连同鼠标拿着的、合成格）一共有几个 `name`。
fn count(inv: &Inventory, name: &str) -> u32 {
    inv.items.iter().chain(inv.craft.iter()).chain(std::iter::once(&inv.carried)).flatten().filter(|s| Some(s.name()) == want((name, 0, 0)).map(|w| w.0)).map(|s| s.count as u32).sum()
}

/// 把 `lv` 和 `at` 这一格的方块保存成 `root/name`。
fn save_level(lv: &Level, at: Option<(IVec3, world::BlockId)>, root: &Path, name: &str) {
    let mut edits = HashMap::new();
    if let Some((p, b)) = at {
        put(&mut edits, p, b);
    }
    let p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
    let world = WorldData::capture("rmc-test", 7, None, 0.0, PlayerData::capture(&p, &Inventory::default()), &crate::entities::World::new(), LevelData::capture(lv, None), &sim::mob::Mobs::new(7), &Default::default());
    testkit::write(root, name, &edits, world).unwrap_or_else(|e| panic!("保存失败：{e}"));
}

/// 重新读档：新建 `Level`（装上 `hooks` 时先装），再 restore。
fn load(root: &Path, name: &str, hooks: Option<&std::sync::Arc<sim::hooks::Hooks>>) -> Level {
    let l = save::open(root, name).unwrap_or_else(|e| panic!("读存档失败：{e}"));
    let w = l.world.as_ref().expect("存档里应该有 world.json");
    let mut lv = Level::new(w.seed as u64);
    if let Some(h) = hooks {
        lv.set_hooks(h.clone());
    }
    w.level.restore(&mut lv, &l.edits);
    drop(l);
    lv
}

/// 世界目录里 `world.json` 写的存档版本号。
fn world_version(root: &Path, name: &str) -> u64 {
    let text = fs::read_to_string(root.join(name).join("world.json")).unwrap_or_else(|e| panic!("读不到 world.json：{e}"));
    let j: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("world.json 不是 JSON：{e}"));
    j["version"].as_u64().unwrap_or_else(|| panic!("world.json 里没有 version：{text}"))
}

// ---------------- 格子里的东西随存档 ----------------

// block-entity / 格子里的东西随存档 / 存下再读回来一样
#[test]
fn 存下再读回来一样() {
    with_test_mods(concat!(module_path!(), "::存下再读回来一样"), || {
        let (mut g, _rules) = game();
        place(&mut g, "rmc_test_a:crate", P0);
        let pick = Stack { damage: 10, ..stack("minecraft:iron_pickaxe", 1) };
        assert!(pick.durability() > 10, "前提：铁镐有耐久");
        {
            let be = g.lv.entities.get_mut(&P0).unwrap();
            assert_eq!(be.items.len(), 27, "前提：crate 有 27 格");
            be.items[0] = Some(stack("minecraft:cobblestone", 5));
            be.items[13] = Some(pick);
            be.items[26] = Some(stack("rmc_test_a:snack", 16));
        }

        let root = Root(temp_root("be-items"));
        save_level(&g.lv, Some((P0, g.world.block(P0))), &root.0, "w");
        let lv = load(&root.0, "w", Some(&g.hooks));

        let be = lv.entities.get(&P0).expect("读档后 (0,64,0) 的 crate 应有方块实体");
        assert_eq!(be.items.len(), 27, "读档后格子数");
        for (i, s) in be.items.iter().enumerate() {
            let want = match i {
                0 => want(("minecraft:cobblestone", 5, 0)),
                13 => want(("minecraft:iron_pickaxe", 1, 10)),
                26 => want(("rmc_test_a:snack", 16, 0)),
                _ => None,
            };
            assert_eq!(key(*s), want, "读档后格子 {i}");
        }
    });
}

// block-entity / 格子里的东西随存档 / 存档版本号不变
#[test]
fn 存档版本号不变() {
    with_test_mods(concat!(module_path!(), "::存档版本号不变"), || {
        // main（de98bc8）写的版本号：固定样本 save-v3-chest 是 main 的代码写的
        let root = Root(temp_root("be-version"));
        testkit::copy_sample("save-v3-chest", &root.0, "old");
        let old_world = world_version(&root.0, "old");
        let old_region = testkit::region_version(&root.0, "old").expect("前提：样本里有区域文件");

        let (mut g, _rules) = game();
        place(&mut g, "rmc_test_a:crate", P0);
        g.lv.entities.get_mut(&P0).unwrap().items[0] = Some(stack("minecraft:cobblestone", 5));
        save_level(&g.lv, Some((P0, g.world.block(P0))), &root.0, "new");

        // 前提：新存档里有 (0,64,0) 的方块实体（world.json 的 level.blocks 只记 pos、items 等，不写方块名），
        // 这一格的方块是 rmc_test_a:crate（方块名在区域文件的名表里）
        let text = fs::read_to_string(root.0.join("new").join("world.json")).unwrap();
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        let has = j["level"]["blocks"].as_array().is_some_and(|l| l.iter().any(|b| b["pos"] == serde_json::json!([0, 64, 0])));
        assert!(has, "前提：新存档 world.json 的 level.blocks 里有 (0,64,0) 的方块实体：{text}");
        let names = testkit::region_names(&root.0, "new");
        assert!(names.iter().any(|n| n == "rmc_test_a:crate" || n.starts_with("rmc_test_a:crate[")), "前提：新存档区域文件的名表里有 rmc_test_a:crate：{names:?}");
        assert_eq!(world_version(&root.0, "new"), old_world, "world.json 的存档版本号应和 main 写的相同");
        assert_eq!(testkit::region_version(&root.0, "new"), Some(old_region), "区域文件的存档版本号应和 main 写的相同");
    });
}

// block-entity / 格子里的东西随存档 / 旧存档读得出来
#[test]
fn 旧存档读得出来() {
    let root = Root(temp_root("be-old"));
    testkit::copy_sample("save-v3-chest", &root.0, "old");
    let chest = reg().default_of("chest").unwrap();
    {
        let l = save::open(&root.0, "old").unwrap_or_else(|e| panic!("读旧存档失败：{e}"));
        let at = testkit::block_at(&l.edits, P0).expect("前提：旧存档里 (0,64,0) 有方块");
        assert_eq!(reg().block(at).name, reg().block(chest).name, "前提：旧存档里 (0,64,0) 是箱子");
    }
    let lv = load(&root.0, "old", None);
    let be = lv.entities.get(&P0).expect("读档后 (0,64,0) 的箱子应有方块实体");
    assert_eq!(key(be.items.first().copied().flatten()), want(("minecraft:cobblestone", 5, 0)), "读档后箱子格子 0");
    assert!(be.items.iter().skip(1).all(|s| s.is_none()), "读档后箱子其余格子是空的：{:?}", be.items);
}

// ---------------- 打开通用容器界面 ----------------

// block-entity / 打开通用容器界面 / 右键打开三排
#[test]
fn 右键打开三排() {
    with_test_mods(concat!(module_path!(), "::右键打开三排"), || {
        let (mut g, _rules) = game();
        place(&mut g, "rmc_test_a:crate", P0);
        // 在几个角上放上认得出的东西，用来看界面上格子怎么排（规格没要求格子里有什么，这些只用来认格子）
        let marks = [(0, "minecraft:dirt"), (8, "minecraft:sand"), (9, "minecraft:gravel"), (26, "minecraft:cobblestone")];
        for (i, n) in marks {
            g.lv.entities.get_mut(&P0).unwrap().items[i] = Some(stack(n, 1));
        }

        let sc = open(&mut g, P0);
        assert_eq!(sc.chest_rows(), 3, "界面上半截应是 3 排");
        assert_eq!(sc.mod_title(), Some("container.rmc_test_a.crate"), "标题键");

        // 9 列 3 排：格子 8 在格子 0 同一排的第 9 列，格子 9 在第 2 排第 1 列，格子 26 在第 3 排第 9 列
        let inv = Inventory::default();
        let at = |n: &str| find(&sc, &inv, stack(n, 1)).unwrap_or_else(|| panic!("界面上找不到放在容器里的 {n}"));
        let (x0, y0) = at("minecraft:dirt");
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0;
        let sand = at("minecraft:sand");
        assert!(near(sand, (x0 + 8.0 * 18.0, y0)), "格子 8 应在第 1 排第 9 列：格子 0 在 {:?}，格子 8 在 {sand:?}", (x0, y0));
        let gravel = at("minecraft:gravel");
        assert!(near(gravel, (x0, y0 + 18.0)), "格子 9 应在第 2 排第 1 列：格子 0 在 {:?}，格子 9 在 {gravel:?}", (x0, y0));
        let last = at("minecraft:cobblestone");
        assert!(near(last, (x0 + 8.0 * 18.0, y0 + 2.0 * 18.0)), "格子 26 应在第 3 排第 9 列：格子 0 在 {:?}，格子 26 在 {last:?}", (x0, y0));
    });
}

// block-entity / 打开通用容器界面 / 排数跟着格子数
#[test]
fn 排数跟着格子数() {
    with_test_mods(concat!(module_path!(), "::排数跟着格子数"), || {
        let (mut g, _rules) = game();
        let (small, big) = (P0, IVec3::new(-2, 64, 0));
        place(&mut g, "rmc_test_a:crate_small", small);
        place(&mut g, "rmc_test_a:crate_big", big);
        assert_eq!(g.lv.entities[&small].items.len(), 9, "前提：crate_small 有 9 格");
        assert_eq!(g.lv.entities[&big].items.len(), 54, "前提：crate_big 有 54 格");

        let sc = open(&mut g, small);
        assert_eq!(sc.chest_rows(), 1, "9 格的 crate_small 界面应是 1 排");
        let sc = open(&mut g, big);
        assert_eq!(sc.chest_rows(), 6, "54 格的 crate_big 界面应是 6 排");
    });
}

// block-entity / 打开通用容器界面 / 放进去的东西在方块实体里
#[test]
fn 放进去的东西在方块实体里() {
    with_test_mods(concat!(module_path!(), "::放进去的东西在方块实体里"), || {
        let (mut g, _rules) = game();
        place(&mut g, "rmc_test_a:crate", P0);
        let block = g.world.block(P0);
        let mut inv = Inventory::default();
        let cobble = stack("minecraft:cobblestone", 5);
        inv.items[0] = Some(cobble);
        let before = count(&inv, "minecraft:cobblestone");
        assert_eq!(before, 5, "前提：背包里有 5 个圆石");

        let mut sc = open(&mut g, P0);
        assert_eq!(sc.chest_rows(), 3, "前提：界面是 3 排");
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = GUI;
        // 快捷栏第 1 格（圆石所在）的中心；第 1 排第 1 格在它正上方，原版 ChestMenu 3 排时相差 3×18 + 13 + 58 = 125
        let hot = find(&sc, &inv, cobble).expect("界面上找不到快捷栏里的圆石");
        let slot0 = (hot.0, hot.1 - (3.0 * 18.0 + 13.0 + 58.0));
        assert_eq!(sc.under(&inv, slot0.0, slot0.1), None, "前提：第 1 排第 1 格是空的");

        click(&mut sc, &mut gui, &mut inv, &mut g.lv, block, hot);
        assert_eq!(key(inv.carried), want(("minecraft:cobblestone", 5, 0)), "点快捷栏后鼠标上应拿着 5 个圆石");
        click(&mut sc, &mut gui, &mut inv, &mut g.lv, block, slot0);
        assert_eq!(key(sc.under(&inv, slot0.0, slot0.1)), want(("minecraft:cobblestone", 5, 0)), "界面上第 1 排第 1 格应是 5 个圆石");

        // 关上界面
        sc.close(&mut inv);
        sc.store(&mut g.lv, block);

        let be = g.lv.entities.get(&P0).expect("(0,64,0) 应还有方块实体");
        assert_eq!(key(be.items[0]), want(("minecraft:cobblestone", 5, 0)), "方块实体格子 0");
        assert_eq!(before - count(&inv, "minecraft:cobblestone"), 5, "背包里应少了 5 个圆石");
    });
}
