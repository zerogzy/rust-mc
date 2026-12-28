//! 场景测试：mod-resources 的「合成配方」里"配方查看界面里有它"（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/specs/mod-resources/spec.md`，design.md D9、D13）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 「合成配方」的"合成橡木窗户"和「方块战利品表」在 `crates/sim/tests/scenario_mod_resources.rs`。
//!
//! 约定：
//! - 像游戏启动那样装模组：`crate::hooks::load(规则目录, Some(modlist::PORTS))` 装照 jar 移植的全部模组（注册表、模组 jar 表都是全局、只能装一次），
//!   模组 jar 从 `paths::mods()`（`run/mods/`）读。client 的测试二进制里别的测试会先碰注册表，所以测试本体用 [`in_child`]
//!   在同一个测试二进制的子进程里跑（只跑这一个测试，环境变量标明是子进程），父进程看子进程的退出码。
//! - 规则目录用 `modtest::RulesDir`（系统临时目录下的 `rmc-test-*`，丢掉时删掉）：InControl 没有规则文件时会建空文件，不落在仓库的 `rules\`。
//! - 配方查看界面（JEI）"按产出查"查的是 `jei::recipes::table()` 里每类配方的条目，按产出格（`Role::Out`）找
//!   （配方窗口 `View::of(id, Role::Out)` 也是这样查的，它在私有模块里）。

use crate::testkit::recipe_table;
use modapi::client::recipe_view::Role;

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_MOD_RESOURCES_CHILD";

/// 在子进程里跑 `body`：父进程把同一个测试二进制当子进程再跑一遍，只跑 `test` 这一个测试（`--exact`），等它结束，
/// 输出照样打出来，退出码不是 0 就失败；子进程里（环境变量 [`CHILD`] 等于测试名）直接跑 `body`。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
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

// mod-resources / 合成配方 / 配方查看界面里有它
#[test]
fn recipe_viewer_lists_oak_window() {
    in_child(concat!(module_path!(), "::recipe_viewer_lists_oak_window"), || {
        // 窗户 jar 要在 run/mods 里（不在时这里失败并写明缺什么），游戏从 paths::mods() 读的就是这个目录
        let jar = modtest::windows_jar();
        let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|e| panic!("{}：{e}", p.display()));
        assert_eq!(canon(&crate::paths::mods().join(modtest::WINDOWS_JAR)), canon(&jar), "游戏读模组 jar 的目录应是窗户 jar 所在的 run/mods");
        let rules = modtest::RulesDir::new();
        crate::hooks::load(rules.path(), Some(modlist::PORTS)).unwrap_or_else(|e| panic!("像游戏那样装全部模组应成功，结果报错：{e}"));
        let id = world::reg().item("mcwwindows:oak_window").expect("装好模组以后应有物品 mcwwindows:oak_window");
        // 按产出查：每一类里产出格有它的条目
        let found: Vec<(&str, usize)> = recipe_table()
            .iter()
            .flat_map(|c| c.list.iter().filter(|e| e.has(id, Role::Out)).map(move |e| (c.uid, e.out().map_or(0, |s| s.count as usize))))
            .collect();
        assert!(!found.is_empty(), "配方查看界面里按产出查 mcwwindows:oak_window 应能查到配方");
        assert!(found.iter().any(|&(uid, _)| uid == "crafting"), "应能查到工作台类（crafting）的配方，查到的：{found:?}");
        // 查到的就是窗户 jar 里那条：一次出 4 个
        assert!(found.contains(&("crafting", 4)), "工作台类里应有一条产出 4 个 mcwwindows:oak_window 的配方，查到的：{found:?}");
    });
}
