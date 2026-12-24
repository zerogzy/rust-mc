//! client 测试共用的测试世界（只在测试时编译）。从 interact.rs 的测试里抽出来，场景测试也用。

use crate::interact::{Beasts, EditWorld};
use glam::DVec3;
use sim::Blocks;
use std::collections::HashMap;
use world::{AIR, BlockId};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { world::STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 原点附近没有骑着东西的玩家；动物用传进来的这群。
pub fn nobody(mobs: &mut sim::mob::Mobs) -> Beasts<'_> {
    let env = sim::mob::Env { pos: DVec3::ZERO, eye: DVec3::ZERO, bbox: sim::Aabb::at_feet(DVec3::ZERO, 0.6, 1.8), seen: true, prey: true, sneaking: false, held: None, off: None, worn: [None; 4], staff: false, day: 6000.0, radius: 8, rain: false, thunder: false, clock: 6000 };
    Beasts { mobs, env, ride: None }
}

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_MODS";

/// 要用测试模组（`modtest` 的 `rmc_test_a`、`rmc_test_b`）的测试这样写（design.md D13）：
///
/// ```ignore
/// #[test]
/// fn 计划刻随存档() {
///     with_test_mods(concat!(module_path!(), "::计划刻随存档"), || { /* 测试本体 */ });
/// }
/// ```
///
/// 父进程（平常跑测试时）把同一个测试二进制当子进程再跑一遍，只跑 `test` 这一个测试，等它结束，退出码不是 0 就 panic
/// （子进程的输出照样打出来）；子进程里最先装上测试模组，再跑 `body`。别的测试先碰了注册表也不影响子进程。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
pub fn with_test_mods(test: &str, body: impl FnOnce()) {
    in_child(test, modtest::install_test_mods, body);
}

/// 和 [`with_test_mods`] 一样在子进程里跑，只是子进程里装的是给定的模组列表 `mods`（mod-entities design.md D14），
/// 建好的事件总线放进 `hooks::shared()`。装不上时 panic，信息里写原因。
pub fn with_mods(test: &str, mods: &[&sim::hooks::ModDef], body: impl FnOnce()) {
    let install = || {
        let rules = modtest::RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let hooks = sim::hooks::build_all(mods, &env).and_then(|b| b.install()).unwrap_or_else(|e| panic!("装不上模组：{e}"));
        crate::hooks::set_for_test(hooks);
    };
    in_child(test, install, body);
}

fn in_child(test: &str, install: impl FnOnce(), body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        install();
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

#[cfg(test)]
mod with_mods_tests {
    use super::*;

    /// 子进程里装上了测试模组；父进程里不跑本体。
    #[test]
    fn child_has_test_mods() {
        with_test_mods(concat!(module_path!(), "::child_has_test_mods"), || {
            assert!(std::env::var(CHILD).is_ok());
            assert!(world::blocks::reg().find("rmc_test_a:toggle").is_some());
        });
    }
}