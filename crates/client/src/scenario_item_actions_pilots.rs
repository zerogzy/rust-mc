//! 场景测试：mod-item-actions 的需求「窗户和家具试点照 jar」（openspec 变更 mod-item-actions，
//! 规格 `openspec/changes/mod-item-actions/specs/mod-item-actions/spec.md`），全部 7 个场景。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景；测试名就是场景标题。
//!
//! 约定：
//! - 要装着窗户和家具模组，测试本体用 [`with_game_mods`] 在子进程里跑（同 `scenario_mcwwindows.rs`）：子进程里最先像游戏
//!   启动那样调 `hooks::load`，jar 从 `run/mods/` 读；缺窗户或家具的 jar 时直接 panic，不空跑（`hooks::load` 自己只写警告）；
//! - "提示框"是 `gui::screen::stack_lines` 给出的各行（文字、ARGB 颜色），第一行是物品名字；语言用英文（`en_us`）；
//! - "顺时针转一下"是 `sim::turn::rotate_state(状态, 1)`，"南北镜像"是 `sim::turn::mirror_state(状态, 2)`；
//! - 哪个窗户方块用哪个类查 `mcwwindows::table::BLOCKS`（照 jar 的 `BlockInit` 整理的表）；
//! - 期望值一律来自规格。

use crate::gui::Gui;
use crate::gui::screen::stack_lines;
use modtest::RulesDir;
use modtest::mcwwindows::classes::Class;
use modtest::mcwwindows::table::BLOCKS;
use sim::item::Stack;
use sim::turn::{mirror_state, rotate_state};
use world::BlockId;
use world::blocks::reg;

// ---------------- 辅助 ----------------

/// 提示文字的灰色（26.3 `ChatFormatting.GRAY`，ARGB）。
const GRAY: u32 = 0xFFAA_AAAA;

/// `mirror_state` 的轴：2 是南北镜像。
const NORTH_SOUTH: usize = 2;

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_GAME_MODS";

/// 在子进程里跑 `body`，子进程里装的是游戏的模组列表（像游戏启动那样），并确认窗户和家具的 jar 都认出来了。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
fn with_game_mods(test: &str, body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        let rules = RulesDir::new();
        crate::hooks::load(rules.path(), None).unwrap_or_else(|e| panic!("装不上游戏的模组：{e}"));
        for id in ["mcwwindows", "mcwfurnitures"] {
            assert!(modjar::get().by_mod(id).is_some(), "缺模组 {id} 的 jar：要放到 {}（jar 不随程序分发）", crate::paths::mods().display());
        }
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

/// 物品 `name` 的提示框各行；第一行断言是翻译过的物品名字。
fn tooltip(gui: &Gui, name: &str) -> Vec<(String, u32)> {
    let s = Stack::named(name, 1).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"));
    let lines = stack_lines(gui, &s);
    assert_eq!(lines.first().map(|l| l.0.as_str()), Some(gui.item_name(s.id).as_str()), "{name} 的第一行应是物品名字，提示框是 {lines:?}");
    lines
}

/// 断言 `name` 的提示框是名字加正好一行灰色的 `want`。
fn assert_one_gray_line(gui: &Gui, name: &str, want: &str) {
    let lines = tooltip(gui, name);
    assert_eq!(lines[1..], [(want.to_string(), GRAY)], "{name} 的名字下面应正好有一行灰色文字");
}

/// 方块 `name` 的默认状态改掉几个属性。属性或值不存在时失败（`Registry::with` 自己会悄悄原样返回）。
fn state(name: &str, props: &[(&str, &str)]) -> BlockId {
    let r = reg();
    let base = r.default_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"));
    props.iter().fold(base, |id, (k, v)| with(id, k, v))
}

/// 改一个属性，断言改成了。
fn with(id: BlockId, prop: &str, value: &str) -> BlockId {
    let r = reg();
    let out = r.with(id, prop, value);
    assert_eq!(r.get(out, prop), Some(value), "前提：{} 应有 {prop}={value}", r.full_id(id));
    out
}

/// 断言两个状态相同，失败信息带完整名字。
fn assert_state(got: BlockId, want: BlockId, what: &str) {
    let r = reg();
    assert_eq!(got, want, "{what}：得到 {}，应是 {}", r.full_id(got), r.full_id(want));
}

// ---------------- 提示文字 ----------------

// mod-item-actions / 窗户和家具试点照 jar / 锤子和钥匙的提示
#[test]
fn 锤子和钥匙的提示() {
    with_game_mods(concat!(module_path!(), "::锤子和钥匙的提示"), || {
        let gui = Gui::new(None, None, "en_us");
        assert_one_gray_line(&gui, "mcwwindows:hammer", "Right click on a window, to change their shape");
        assert_one_gray_line(&gui, "mcwwindows:key", "Right click on a window, to lock them.");
    });
}

// mod-item-actions / 窗户和家具试点照 jar / 材料的提示
#[test]
fn 材料的提示() {
    with_game_mods(concat!(module_path!(), "::材料的提示"), || {
        let gui = Gui::new(None, None, "en_us");
        let key = "mcwwindows.crafting.desc";
        let want = gui.tr(key);
        assert_ne!(want, key, "前提：语言表里应有 {key} 的译文");
        for name in ["mcwwindows:window_base", "mcwwindows:window_half_bar_base", "mcwwindows:window_centre_bar_base"] {
            assert_one_gray_line(&gui, name, &want);
        }
    });
}

// mod-item-actions / 窗户和家具试点照 jar / 普通窗户没有提示
#[test]
fn 普通窗户没有提示() {
    with_game_mods(concat!(module_path!(), "::普通窗户没有提示"), || {
        let gui = Gui::new(None, None, "en_us");
        let lines = tooltip(&gui, "mcwwindows:oak_window2");
        assert_eq!(lines.len(), 1, "oak_window2 的提示框应只有物品名字一行，实际是 {lines:?}");
    });
}

// ---------------- 旋转和镜像 ----------------

// mod-item-actions / 窗户和家具试点照 jar / 窗户转和翻
#[test]
fn 窗户转和翻() {
    with_game_mods(concat!(module_path!(), "::窗户转和翻"), || {
        let north = state("mcwwindows:oak_window2", &[("facing", "north")]);
        assert_state(rotate_state(north, 1), with(north, "facing", "east"), "oak_window2 顺时针转一下");
        assert_state(mirror_state(north, NORTH_SOUTH), with(north, "facing", "south"), "oak_window2 南北镜像");
    });
}

// mod-item-actions / 窗户和家具试点照 jar / 没写镜像的窗户类
#[test]
fn 没写镜像的窗户类() {
    with_game_mods(concat!(module_path!(), "::没写镜像的窗户类"), || {
        let classes = [
            Class::Curtain,
            Class::Shutter,
            Class::Parapet,
            Class::Blinds,
            Class::ArrowSill,
            Class::GothicWindow,
            Class::OneWayGlass,
            Class::OneWayPane,
        ];
        let mut total = 0;
        for class in classes {
            let mut n = 0;
            for d in BLOCKS.iter().filter(|d| d.class == class) {
                let name = format!("mcwwindows:{}", d.name);
                let north = state(&name, &[("facing", "north")]);
                assert_state(rotate_state(north, 1), with(north, "facing", "east"), &format!("{name}（{class:?}）顺时针转一下"));
                assert_state(mirror_state(north, NORTH_SOUTH), north, &format!("{name}（{class:?}）南北镜像"));
                n += 1;
            }
            assert!(n > 0, "前提：表里至少有一个用 {class:?} 类的方块");
            total += n;
        }
        assert!(total > 0, "前提：应查到方块");
    });
}

// mod-item-actions / 窗户和家具试点照 jar / 柜台转和翻
#[test]
fn 柜台转和翻() {
    with_game_mods(concat!(module_path!(), "::柜台转和翻"), || {
        let north = state("mcwfurnitures:oak_cupboard_counter", &[("facing", "north"), ("hinge", "left")]);
        // 其余属性不变，所以 hinge 还是 left
        assert_state(rotate_state(north, 1), with(north, "facing", "east"), "oak_cupboard_counter 顺时针转一下");
        assert_state(mirror_state(north, NORTH_SOUTH), north, "oak_cupboard_counter 南北镜像");
    });
}

// ---------------- 燃料 ----------------

// mod-item-actions / 窗户和家具试点照 jar / 不当燃料
#[test]
fn 不当燃料() {
    with_game_mods(concat!(module_path!(), "::不当燃料"), || {
        let rules = sim::rules::rules();
        // 前提：燃料表不是空的，不然下面全是 0 说明不了什么
        let coal = reg().item("minecraft:coal").expect("注册表里查不到 minecraft:coal");
        assert!(rules.fuel(coal) > 0, "前提：煤炭能当燃料");
        for (ns, count) in [("mcwwindows", 351), ("mcwfurnitures", 96)] {
            let items: Vec<_> = reg().items.iter().filter(|i| i.ident.namespace() == ns).collect();
            assert_eq!(items.len(), count, "前提：{ns} 的物品数");
            let burning: Vec<_> = items.iter().map(|i| (i.ident.as_str(), rules.fuel(i.id))).filter(|(_, t)| *t != 0).collect();
            assert!(burning.is_empty(), "{ns} 的物品燃烧时间都应是 0，不是 0 的有 {burning:?}");
        }
    });
}
