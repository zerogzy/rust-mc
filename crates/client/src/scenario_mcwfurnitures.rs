//! client 层的 mcwfurnitures 场景测试（openspec 变更 mod-item-blockentity，任务 5.3，
//! 规格 `openspec/specs/mcwfurnitures/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景；测试名就是场景标题。
//!
//! 覆盖 4 个场景：「模组列表里有它」（在 client 启动时装）、「创造模式物品页」（物品页在 client 的界面里）、
//! 「空手右键打开」（3 排 9 列和标题键看 client 的界面 `gui::screen`）、「里面的东西随存档」（存档在 client）。
//! 其余 21 个场景在 `mods/mcwfurnitures/tests/scenario/mcwfurnitures.rs`。
//!
//! 约定：
//! - 要装着家具模组，测试本体用 [`with_game_mods`] 在子进程里跑：子进程里最先像游戏启动那样调 `hooks::load`
//!   （照 jar 移植的 `modlist::PORTS` 都装上，它们默认不装，jar 从 `run/mods/` 读），别的测试先碰了注册表也不影响子进程；
//!   规则目录用 `modtest::RulesDir`（`rmc-test-*`，用完删掉）；
//! - 一局照 `modtest::Game::with_seed` 的样子直接拼（不能用会先装测试模组的 `Game::new`、`modtest::stack`），
//!   事件总线用 `hooks::shared()`；测试世界是 `modtest::Flat`（y < 64 是石头），玩家站在 (2.5,64,2.5)；
//! - 右键走 `Edits::use_block`（空手），打开界面走 `Screen::block`（client 收到 `Did::Open` 后打开界面的同一个函数）；
//!   格子的位置用 `Screen::under` 逐像素找已知物品（同 `scenario_block_entity`）；
//! - 保存走 `LevelData::capture` / `WorldData::capture` 加 `save::testkit::write`，读档走 `save::open` 加 `LevelData::restore`；
//!   世界目录是 `save::testkit::temp_root`（系统临时目录下的 `rmc-test-*`），由 `Root` 守卫删掉；
//! - 期望值一律来自规格（物品页的先后是规格说的「jar 里 `TabInit` 列它们的先后」，从 jar 的 `TabInit` 字节码读出来抄在
//!   [`TAB_ORDER_WOODS`]）。

use crate::gui::screen::{Screen, Tab};
use crate::inventory::Inventory;
use crate::save::testkit::{self, put, temp_root};
use crate::save::{self, LevelData, PlayerData, WorldData};
use glam::{DVec3, IVec3};
use modtest::{Flat, Game, RulesDir};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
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

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_GAME_MODS";

/// 和 `testkit::with_test_mods` 一样在子进程里跑 `body`，只是子进程里装的是照 jar 移植的那几个模组（像游戏带着 `--mods` 启动那样）。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
fn with_game_mods(test: &str, body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        let rules = RulesDir::new();
        crate::hooks::load(rules.path(), Some(modlist::PORTS)).unwrap_or_else(|e| panic!("装不上游戏的模组：{e}"));
        body();
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, name)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    print!("{}", text(&out.stdout));
    eprint!("{}", text(&out.stderr));
    let ran = text(&out.stdout).contains("1 passed") || text(&out.stdout).contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {name}");
    assert!(out.status.success(), "测试 {name} 在子进程里失败了（输出见上）");
}

/// 临时世界根目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 建一局（照 `Game::with_seed`，种子 1），事件总线用 `hooks::load` 建好的那份；玩家站在 (2.5,64,2.5)，生存模式。
fn game() -> Game {
    let hooks = crate::hooks::shared();
    let mut lv = Level::new(1);
    lv.set_hooks(hooks.clone());
    lv.clock = 6000;
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(hooks.clone());
    let player = Player::new(DVec3::new(2.5, 64.0, 2.5), GameMode::Survival);
    Game { world: Flat::default(), lv, mobs, hooks, player, held: None, offhand: None, armor: [const { None }; 4], sneaking: false, life: Default::default(), prey: false, struck: Vec::new(), shot: Vec::new() }
}

/// 按名字造 `n` 个物品，查不到直接失败。
fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

/// 玩家对着 `at` 下面那格石头的顶面放方块物品 `name`（`Game::place`，原版 yaw 0 = 面朝南），放在 `at`；断言放上了。
fn place(g: &mut Game, name: &str, at: IVec3) {
    let item = stack(name, 1);
    assert_eq!(g.place(item.id, at - IVec3::Y).map(|(p, _)| p), Some(at), "{name} 应放在 {at}");
    assert_eq!(reg().block_ident(g.world.block(at)).as_str(), name, "{at} 应是 {name}");
}

/// 物品、数量、耐久。
fn key(s: Slot) -> Option<(&'static str, u8, u16)> {
    s.map(|s| (s.name(), s.count, s.damage))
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

/// 在整个界面上逐像素找 `want` 所在的那一格，返回格子的中心。找不到是 None。
fn find(sc: &Screen, inv: &Inventory, want: Stack) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    let mut y = 0.0;
    while y < GUI.1 {
        let mut x = 0.0;
        while x < GUI.0 {
            if sc.under(inv, x, y) == Some(want.clone()) {
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
            x += 1.0;
        }
        y += 1.0;
    }
    (lo.0 <= hi.0).then(|| ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0))
}

/// 把 `lv` 和 `at` 这一格的方块保存成 `root/name`。
fn save_level(lv: &Level, at: (IVec3, world::BlockId), root: &Path, name: &str) {
    let mut edits = HashMap::new();
    put(&mut edits, at.0, at.1);
    let p = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);
    let world = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(&p, &Inventory::default()), &crate::game::Drops::new(), LevelData::capture(lv, None), &Mobs::new(7));
    testkit::write(root, name, &edits, world).unwrap_or_else(|e| panic!("保存失败：{e}"));
}

/// `TabInit` 里柜台按木头排的先后（每种木头里是 `_counter`、`_drawer_counter`、`_double_drawer_counter`、`_cupboard_counter`），
/// 从 jar 里 `com/mcwfurnitures/kikoz/init/TabInit.class` 的字节码（`javap -c`）按 `BlockInit.*_COUNTER` 出现的先后读出来。
const TAB_ORDER_WOODS: [&str; 24] = [
    "oak", "birch", "spruce", "jungle", "acacia", "dark_oak", "crimson", "warped", "mangrove", "cherry", "pale_oak",
    "stripped_oak", "stripped_birch", "stripped_spruce", "stripped_jungle", "stripped_acacia", "stripped_dark_oak", "stripped_crimson", "stripped_warped", "stripped_mangrove", "stripped_cherry", "stripped_pale_oak",
    "poplar", "stripped_poplar",
];

// ---------------- 模组和柜台方块注册 ----------------

// mcwfurnitures / 模组和柜台方块注册 / 模组列表里有它
#[test]
fn 模组列表里有它() {
    with_game_mods(concat!(module_path!(), "::模组列表里有它"), || {
        let ids: Vec<&str> = modlist::ALL.iter().map(|m| m.id).collect();
        assert_eq!(ids.iter().filter(|id| **id == "mcwfurnitures").count(), 1, "模组列表里应有且只有一个 id 为 mcwfurnitures 的模组，列表是 {ids:?}");
        let hooks = crate::hooks::shared();
        let versions: Vec<_> = hooks.jar_resources().iter().filter(|(id, _)| *id == "mcwfurnitures").collect();
        assert_eq!(versions, vec![&("mcwfurnitures", "3.4.2")], "模组 mcwfurnitures 的版本应是 3.4.2，启动后的模组和版本：{:?}", hooks.jar_resources());
    });
}

// mcwfurnitures / 模组和柜台方块注册 / 创造模式物品页
#[test]
fn 创造模式物品页() {
    with_game_mods(concat!(module_path!(), "::创造模式物品页"), || {
        let r = reg();
        let tabs: Vec<Tab> = Tab::all()
            .into_iter()
            .filter(|t| matches!(t, Tab::Items(i) if r.mod_tabs.iter().any(|m| m.index == *i && m.title == "itemGroup.mcwfurnitures")))
            .collect();
        assert_eq!(tabs.len(), 1, "创造模式物品栏里应正好有一页的标题翻译键是 itemGroup.mcwfurnitures，模组物品页的标题键：{:?}", r.mod_tabs.iter().map(|m| &m.title).collect::<Vec<_>>());
        let got: Vec<String> = tabs[0].items().iter().map(|&id| r.item_of(id).map_or(format!("#{id}"), |i| i.ident.as_str().to_string())).collect();
        let want: Vec<String> = TAB_ORDER_WOODS
            .iter()
            .flat_map(|w| ["_counter", "_drawer_counter", "_double_drawer_counter", "_cupboard_counter"].map(|s| format!("mcwfurnitures:{w}{s}")))
            .collect();
        assert_eq!(want.len(), 96, "前提：期望的是 96 个");
        assert_eq!(got, want, "itemGroup.mcwfurnitures 这一页里应正好是这 96 个方块物品，先后和 jar 里 TabInit 一样");
    });
}

// ---------------- 带储物的柜台右键打开 27 格 ----------------

// mcwfurnitures / 带储物的柜台右键打开 27 格 / 空手右键打开
#[test]
fn 空手右键打开() {
    with_game_mods(concat!(module_path!(), "::空手右键打开"), || {
        let mut g = game();
        place(&mut g, "mcwfurnitures:oak_drawer_counter", P0);
        // 在几个角上放上认得出的东西，用来看界面上格子怎么排（规格没要求格子里有什么，这些只用来认格子）
        let marks = [(0, "minecraft:dirt"), (8, "minecraft:sand"), (9, "minecraft:gravel"), (26, "minecraft:cobblestone")];
        {
            let be = g.lv.entities.get_mut(&P0).expect("oak_drawer_counter 这一格应有方块实体");
            assert_eq!(be.items.len(), 27, "oak_drawer_counter 的方块实体应有 27 格");
            for (i, n) in marks {
                be.items[i] = Some(stack(n, 1));
            }
        }

        let did = right_click(&mut g, P0);
        assert_eq!(did, Did::Open(Menu::Chest(P0, None)), "空手右键应打开对着这一格的容器界面");
        let Did::Open(m) = did else { unreachable!() };
        let sc = Screen::block(m, g.world.block(P0), &g.lv, GUI, &BOOKS);
        assert_eq!(sc.chest_rows(), 3, "界面上半截应是 3 排");
        assert_eq!(sc.mod_title(), Some("mcwfurnitures.container.threerows"), "标题翻译键");

        // 9 列：格子 8 在格子 0 同一排的第 9 列，格子 9 在第 2 排第 1 列，格子 26 在第 3 排第 9 列
        let inv = Inventory::default();
        let at = |n: &str| find(&sc, &inv, stack(n, 1)).unwrap_or_else(|| panic!("界面上找不到放在柜台里的 {n}"));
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

// mcwfurnitures / 带储物的柜台右键打开 27 格 / 里面的东西随存档
#[test]
fn 里面的东西随存档() {
    with_game_mods(concat!(module_path!(), "::里面的东西随存档"), || {
        let mut g = game();
        place(&mut g, "mcwfurnitures:oak_double_drawer_counter", P0);
        let before = g.world.block(P0);
        // 放下时面朝南（Game::place 的 yaw 是 0），和默认的 north 不同，读回来对得上才说明朝向随存档
        assert_eq!(reg().get(before, "facing"), Some("south"), "前提：放下的 oak_double_drawer_counter 是 facing=south");
        {
            let be = g.lv.entities.get_mut(&P0).expect("前提：oak_double_drawer_counter 这一格有方块实体");
            assert_eq!(be.items.len(), 27, "前提：27 格");
            // 第 1 排第 1 格 = 格子 0
            be.items[0] = Some(stack("minecraft:cobblestone", 5));
        }

        let root = Root(temp_root("mcwfurnitures-save"));
        save_level(&g.lv, (P0, before), &root.0, "w");

        let l = save::open(&root.0, "w").unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let after = testkit::block_at(&l.edits, P0).expect("读回来 (0,64,0) 应有方块");
        assert_eq!(reg().block_ident(after).as_str(), "mcwfurnitures:oak_double_drawer_counter", "读回来 (0,64,0) 的方块");
        assert_eq!(reg().get(after, "facing"), reg().get(before, "facing"), "读回来方块的 facing 应和存之前一样");
        let w = l.world.as_ref().expect("存档里应该有 world.json");
        let mut lv = Level::new(w.seed as u64);
        lv.set_hooks(g.hooks.clone());
        w.overworld.level.restore(&mut lv, &l.edits);
        drop(l);

        let be = lv.entities.get(&P0).expect("读档后 (0,64,0) 应有方块实体");
        let cobble = stack("minecraft:cobblestone", 5);
        assert_eq!(key(be.items.first().cloned().flatten()), Some((cobble.name(), 5, 0)), "读档后方块实体的格子 0 应是 5 个圆石");
    });
}
