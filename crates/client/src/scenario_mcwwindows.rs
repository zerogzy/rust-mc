//! 场景测试：mcwwindows 的「方块和物品」里的"创造模式物品页"（openspec 变更 mod-registry，任务 10.2，
//! 规格 `openspec/changes/mod-registry/specs/mcwwindows/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 其余 mcwwindows 场景在 `mods/mcwwindows/tests/scenario_mcwwindows.rs`。
//!
//! 约定：
//! - 要装着窗户模组，测试本体用 [`with_game_mods`] 在子进程里跑：子进程里最先像游戏启动那样调 `hooks::load`
//!   （`modlist::start(None, …)`，装游戏的全部模组），别的测试先碰了注册表也不影响子进程（design.md D13 的做法，
//!   `testkit::with_test_mods` 装的是测试模组，这里换成游戏的模组列表）；规则目录用 `modtest::RulesDir`（`rmc-test-*`，用完删掉）；
//! - "标题"是物品页的标题键经过语言表翻译后的文字：标题键取注册表里模组物品页的 `title`，翻译用 `Gui::tr`（英文，`en_us`）；
//!   "翻到那一页"是在创造模式物品栏的全部页签（`Tab::all()`）里找到它，页里的东西用 `Tab::items()`；
//! - 期望值一律来自规格。

use crate::gui::Gui;
use crate::gui::screen::Tab;
use modtest::RulesDir;
use world::blocks::reg;

// ---------------- 辅助 ----------------

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_GAME_MODS";

/// 和 `testkit::with_test_mods` 一样在子进程里跑 `body`，只是子进程里装的是游戏的模组列表（像游戏启动那样）。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
fn with_game_mods(test: &str, body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        let rules = RulesDir::new();
        crate::hooks::load(rules.path(), None).unwrap_or_else(|e| panic!("装不上游戏的模组：{e}"));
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

/// 物品名 → 背包编号，查不到直接失败。
fn item(name: &str) -> world::BlockId {
    reg().item(name).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

// mcwwindows / 方块和物品 / 创造模式物品页
#[test]
fn 创造模式物品页() {
    with_game_mods(concat!(module_path!(), "::创造模式物品页"), || {
        let gui = Gui::new(None, None, "en_us");
        let r = reg();
        // 创造模式物品栏里的每个物品页和它翻译后的标题
        let titled: Vec<(Tab, String)> = Tab::all()
            .into_iter()
            .filter_map(|t| match t {
                Tab::Items(i) => r.mod_tabs.iter().find(|m| m.index == i).map(|m| (t, gui.tr(&m.title))),
                _ => None,
            })
            .collect();
        let Some((tab, _)) = titled.iter().find(|(_, s)| s == "Macaw's Windows") else {
            panic!("创造模式物品栏里应有标题为 Macaw's Windows 的一页，模组物品页的标题是 {:?}", titled.iter().map(|(_, s)| s).collect::<Vec<_>>());
        };
        let items = tab.items();
        for name in ["mcwwindows:oak_window2", "mcwwindows:hammer"] {
            assert!(items.contains(&item(name)), "Macaw's Windows 这一页里应有 {name}");
        }
    });
}
