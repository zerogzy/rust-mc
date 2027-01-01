//! 场景测试：mod-recipes 的「切石机界面」「配方书和配方查看界面」（openspec 变更 mod-recipes-loot，design.md D2、D9）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。这个能力的其他场景在 `crates/sim/tests/`。
//!
//! 约定：
//! - 注册表、模组 jar 表、规则表都是全局、只能装一次，所以测试本体用 [`in_child`] 在同一个测试二进制的子进程里跑，每个测试装自己的假 jar。
//! - 假 jar 在系统临时目录下的 `rmc-test-*` 里现场拼，[`Temp`] 在测试结束时删掉。先装 jar 表，再装测试模组
//!   `rmc_test_a`、`rmc_test_b` 和这里的 [`TEST_C`]，都在第一次用 `rules()` 之前。
//! - 切石机走真实的鼠标按下、松开、滚轮；每次输入以后像主循环那样调一次 `Screen::update`。
//! - 配方书里有没有一条：在搜索框里填产出的 id，把第一页的 20 格逐个点一遍，看点出来的是哪些配方。
//! - 配方查看界面的营火类按创造模式搜索页里的物品逐个列材料，`rmc_test_a` 的物品不在任何物品页里，所以营火那条的材料用
//!   [`TEST_C`] 的 `raw`（在它自己的物品页里，和真的模组一样）。

use crate::gui::Gui;
use crate::testkit::recipe_table;
use modapi::client::recipe_view::Role;
use crate::testkit::with_inv;
use crate::gui::modscreen::ModScreen;
use crate::gui::recipe_book::{Book, Reply};
use crate::gui::screen::{Screen, SlotRef};
use crate::inventory::Inventory;
use glam::IVec3;
use modapi::client::ContainerScreen;
use sim::hooks::{ModDef, Registrar};
use sim::item::{Slot, Stack};
use sim::level::Level;
use sim::rules::rules;
use sim::uses::Menu;
use std::io::Write;
use std::path::PathBuf;
use world::blocks::{CreativeTab, ItemProps};

/// 测试模组 `rmc_test_c`：一个物品 `raw`，在它自己的创造模式物品页里。
static TEST_C: ModDef = ModDef { id: "rmc_test_c", deps: &[], init: init_c };

fn init_c(r: &mut Registrar) {
    let raw = r.item("raw", ItemProps::of()).item;
    r.creative_tab("main", CreativeTab { title: "itemGroup.rmc_test_c".into(), icon: raw, items: vec![raw] });
}

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_MOD_RECIPES_CHILD";

/// 界面大小（GUI 像素），开界面和 `Gui::size` 都用它。
const UI: (f32, f32) = (640.0, 360.0);

/// 在子进程里跑 `body`（同 `scenario_mod_resources::in_child`）：父进程把同一个测试二进制当子进程再跑一遍，只跑 `test`
/// 这一个测试，退出码不是 0 就失败。`test` 写 `module_path!()` 加 `::` 加测试函数名。
fn in_child(test: &str, body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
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

/// 系统临时目录下的 `rmc-test-<进程号>-mod-recipes`，丢掉时连同里面的文件删掉（一个子进程只建一个）。
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-mod-recipes", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 拼一个 `rmc_test_a` 的假 jar，里面只有 `recipes` 这几条配方（`data/rmc_test_a/recipe/<名字>.json`，内容）；
/// 装上全局的 jar 表，再装测试模组。
fn install(recipes: &[(&str, &str)]) -> Temp {
    let dir = Temp::new();
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    let f = std::fs::File::create(dir.0.join("rmc-test-a.jar")).expect("建假 jar");
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("META-INF/neoforge.mods.toml", opt).expect("写 zip 条目");
    z.write_all(toml.as_bytes()).expect("写 zip 条目");
    for (name, json) in recipes {
        z.start_file(format!("data/rmc_test_a/recipe/{name}.json"), opt).expect("写 zip 条目");
        z.write_all(json.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let jars = modtest::modjar::Jars::scan(&dir.0).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_a").is_some(), "前提：应认出假模组 rmc_test_a");
    modtest::modjar::install(jars).expect("子进程里第一次装 jar 表应成功");
    modtest::install_test_mods_with(&[&TEST_C]);
    dir
}

/// `n` 个某物品；名字不存在时直接失败。
fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

fn gui() -> Gui {
    let mut g = Gui::new(None, None, "en_us");
    g.size = UI;
    g
}

/// 打开一个方块的界面，方块在 (0, 64, 0)，配方书开着、不只看能做的。
fn open(menu: fn(IVec3) -> Menu, block: &str) -> Screen {
    let id = world::id_of(block).unwrap_or_else(|| panic!("没有方块 {block}"));
    Screen::block(menu(IVec3::new(0, 64, 0)), id, &Level::new(1), UI, &[[true, false]; 4])
}

/// 开着的切石机界面和物品栏。
struct Cutter {
    g: Gui,
    sc: Screen,
    inv: Inventory,
}

impl Cutter {
    fn slot(&self, r: SlotRef) -> usize {
        self.sc.test_slot_of(r).unwrap_or_else(|| panic!("切石机界面里应有 {r:?}"))
    }

    /// 在 (x, y) 按下再松开左键，然后过一帧。
    fn click(&mut self, (x, y): (f32, f32)) {
        let g = &mut self.g;
        with_inv(&mut self.sc, &mut self.inv, |sc, port| {
            sc.mouse_down(g, port, x, y, 0, false);
            sc.mouse_up(g, port, x, y, 0, false);
            sc.update(g, port);
        });
    }

    fn click_slot(&mut self, r: SlotRef) {
        self.click(self.sc.test_slot_center(self.slot(r)));
    }

    /// 界面左上角：原料格在 (20, 33)（原版 `StonecutterMenu`），格子中心再加 8。
    fn corner(&self) -> (f32, f32) {
        let (x, y) = self.sc.test_slot_center(self.slot(SlotRef::Craft(0)));
        (x - 28.0, y - 41.0)
    }

    /// 结果格里显示的。
    fn result(&mut self) -> Slot {
        let i = self.slot(SlotRef::Result);
        with_inv(&mut self.sc, &mut self.inv, |sc, port| ModScreen { sc, port }.stack(i))
    }
}

// mod-recipes / 切石机配方 / 切石机界面
#[test]
fn stonecutter_screen_makes_mod_item() {
    in_child(concat!(module_path!(), "::stonecutter_screen_makes_mod_item"), || {
        let _dir = install(&[(
            "widget_from_stone",
            r#"{"type": "minecraft:stonecutting", "ingredient": "minecraft:stone", "result": {"id": "rmc_test_a:widget", "count": 2}}"#,
        )]);
        let stone = st("stone", 1).unwrap().id;
        // 前提：列表比没有这个 jar 时多 1 项，最后一项是 2 个 widget
        let before = sim::rules::build(&modtest::modjar::Jars::empty()).cut(stone).len();
        let n = rules().cut(stone).len();
        assert_eq!(n, before + 1, "石头的切石产出应比没有 jar 时多 1 项");
        assert_eq!(rules().cut(stone).last().cloned(), st("rmc_test_a:widget", 2), "最后一项应是 2 个 rmc_test_a:widget");

        let mut c = Cutter { g: gui(), sc: open(Menu::Cutter, "stonecutter"), inv: Inventory::default() };
        with_inv(&mut c.sc, &mut c.inv, |sc, port| sc.update(&c.g, port));
        // 放 1 个石头：拿在手上左键点原料格
        c.inv.carried = st("stone", 1);
        c.click_slot(SlotRef::Craft(0));
        assert_eq!((c.inv.carried.clone(), c.inv.craft[0].clone()), (None, st("stone", 1)), "石头应放进原料格，手上空了");
        assert_eq!(c.result(), None, "还没选配方，结果格是空的");

        // 列表一行 4 个、露出 3 行（原版 `StonecutterScreen`）：滚到底，点最后一项
        let hidden = n.div_ceil(4).saturating_sub(3);
        let (left, top) = c.corner();
        for _ in 0..hidden {
            assert!(c.sc.wheel(left + 60.0, top + 20.0, -1.0), "列表超过 3 行时应能滚");
        }
        let k = n - 1 - hidden * 4;
        c.click((left + 52.0 + (k % 4) as f32 * 16.0 + 8.0, top + 14.0 + (k / 4) as f32 * 18.0 + 9.0));
        assert_eq!(c.result(), st("rmc_test_a:widget", 2), "选了最后一项，结果格应是 2 个 rmc_test_a:widget");
        assert_eq!(c.inv.craft[0], st("stone", 1), "没取产出之前石头还在");

        // 取走产出
        c.click_slot(SlotRef::Result);
        assert_eq!(c.inv.carried, st("rmc_test_a:widget", 2), "应拿到 2 个 rmc_test_a:widget");
        assert_eq!(c.inv.craft[0], None, "石头应用掉 1 个，原料格空了");
        assert_eq!(c.result(), None, "没有石头了，结果格应是空的");
    });
}

/// 烧炼那条的产出、营火那条的产出：各用各的，别的配方都不出它们。
const SMELTED: &str = "rmc_test_b:gadget";
const GRILLED: &str = "rmc_test_a:toggle";

/// 「配方书和配方查看界面」的 jar：一条 `minecraft:smelting`（widget → 2 个 [`SMELTED`]），
/// 一条 `minecraft:campfire_cooking`（raw → 2 个 [`GRILLED`]）。
fn install_cooking() -> Temp {
    install(&[
        (
            "smelted",
            r#"{"type": "minecraft:smelting", "category": "misc", "ingredient": "rmc_test_a:widget", "result": {"id": "rmc_test_b:gadget", "count": 2}, "cookingtime": 40}"#,
        ),
        (
            "grilled",
            r#"{"type": "minecraft:campfire_cooking", "category": "food", "ingredient": "rmc_test_c:raw", "result": {"id": "rmc_test_a:toggle", "count": 2}, "cookingtime": 30}"#,
        ),
    ])
}

/// 打开熔炉的配方书，搜 `query`，把第一页的 20 格逐个点一遍，返回点出来的每条配方的产出（名字、个数）。
fn search_furnace_book(g: &mut Gui, query: &str) -> Vec<(&'static str, u8)> {
    let mut book = open(Menu::Furnace, "furnace").book.expect("熔炉界面应有配方书");
    assert!(book.open, "前提：配方书开着");
    book.search.insert(query);
    book.update(g, &[], &[]);
    let (x, y) = Book::origin(UI);
    let mut out = Vec::new();
    for i in 0..20 {
        // RecipeBookPage：5 列 4 行，每格 25×25，从 (11, 31) 开始
        let m = (x + 11.0 + 25.0 * (i % 5) as f32 + 12.0, y + 31.0 + 25.0 * (i / 5) as f32 + 12.0);
        if let Reply::Place(r, _) = book.click(g, m, 0, false) {
            let s = rules().book[r].out.clone();
            out.push((s.name(), s.count));
        }
    }
    out
}

// mod-recipes / 炉子和营火的配方 / 配方书和配方查看界面（熔炉的配方书）
#[test]
fn furnace_book_lists_smelting_only() {
    in_child(concat!(module_path!(), "::furnace_book_lists_smelting_only"), || {
        let _dir = install_cooking();
        let mut g = gui();
        // 前提：这样搜、这样点，搜得到熔炉里本来就有的
        let glass = search_furnace_book(&mut g, "glass");
        assert!(glass.contains(&("glass", 1)), "前提：熔炉的配方书里搜得到玻璃，搜到的：{glass:?}");

        assert_eq!(search_furnace_book(&mut g, SMELTED), [(SMELTED, 2)], "烧炼的那条应在熔炉的配方书里出现一次，产出 2 个");
        let grilled = search_furnace_book(&mut g, GRILLED);
        assert!(grilled.is_empty(), "营火的那条不该在熔炉的配方书里，搜到的：{grilled:?}");
    });
}

/// 配方查看界面里产出是 `out` 的每一条：（哪一类，有没有材料 `input`，产出几个）。
fn listed(input: &str, out: &str) -> Vec<(&'static str, bool, u8)> {
    let (i, o) = (st(input, 1).unwrap().id, st(out, 1).unwrap().id);
    recipe_table()
        .iter()
        .flat_map(|c| c.list.iter().filter(|e| e.has(o, Role::Out)).map(move |e| (c.uid, e.has(i, Role::In), e.out().map_or(0, |s| s.count))))
        .collect()
}

// mod-recipes / 炉子和营火的配方 / 配方书和配方查看界面（配方查看界面）
#[test]
fn recipe_viewer_lists_smelting_and_campfire() {
    in_child(concat!(module_path!(), "::recipe_viewer_lists_smelting_and_campfire"), || {
        let _dir = install_cooking();
        assert_eq!(listed("rmc_test_a:widget", SMELTED), [("smelting", true, 2)], "烧炼的那条应只在烧炼类里出现一次，产出 2 个");
        assert_eq!(listed("rmc_test_c:raw", GRILLED), [("campfire", true, 2)], "营火的那条应只在营火类里出现一次，产出 2 个");
    });
}
