//! 守门测试：集成测试的文件放对了地方。每个 crate 的 `tests/scenario/main.rs`（没有场景测试的放 `tests/integration/main.rs`）
//! 用 `#[path]` 引它，查的是引它的那个 crate。
//!
//! 每个 `tests/*.rs` 都单独链接成一个几十 MB 的程序，所以一个 crate 只编 `scenario`（场景测试，一种能力一个模块）和
//! `integration`（别的集成测试）。确实不能和别的测试同在一个进程里的才单独留在 `tests/` 顶层，文件头写一行
//! `//! 单独成一个程序：<原因>`。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 单独留成程序的文件，文件头要有以它开头的一行。
const ALONE: &str = "//! 单独成一个程序：";

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// `dir` 下的 `.rs` 文件名（不带后缀，不含 `main`）。
fn rs_files(dir: &Path) -> BTreeSet<String> {
    let list = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("列不了 {}：{e}", dir.display()));
    list.map(|e| e.expect("列目录").path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "rs"))
        .map(|p| p.file_stem().expect("有文件名").to_str().expect("文件名是 UTF-8").to_string())
        .filter(|n| n != "main")
        .collect()
}

/// `tests/` 顶层的文件都写了单独成一个程序的原因。
#[test]
fn no_loose_test_files() {
    let tests = tests_dir();
    let loose: Vec<String> = rs_files(&tests)
        .into_iter()
        .filter(|n| {
            let text = std::fs::read_to_string(tests.join(format!("{n}.rs"))).expect("读测试文件");
            !text.lines().take_while(|l| l.starts_with("//!")).any(|l| l.strip_prefix(ALONE).is_some_and(|why| !why.trim().is_empty()))
        })
        .collect();
    assert!(
        loose.is_empty(),
        "{} 顶层有 {loose:?}：scenario_<能力>.rs 挪成 tests/scenario/<能力>.rs、在 tests/scenario/main.rs 加一行 `mod <能力>;`，\
         别的挪进 tests/integration/，同样加一行；共用辅助改用 crate::common。确实不能和别的测试同一个进程的，文件头写一行「{ALONE}<原因>」",
        tests.display()
    );
}

/// 合成一个程序的目录（`tests/` 下有 `main.rs` 的，如 `scenario/`、`integration/`）里的文件都在 `main.rs` 里声明了。
/// 没声明的不会编，也就悄悄不跑。
#[test]
fn every_module_is_declared() {
    let mut programs = 0;
    for e in std::fs::read_dir(tests_dir()).expect("列 tests/") {
        let dir = e.expect("列目录").path();
        let Ok(main) = std::fs::read_to_string(dir.join("main.rs")) else { continue };
        programs += 1;
        let declared: BTreeSet<&str> = main.lines().filter_map(|l| l.trim().strip_prefix("mod ")?.strip_suffix(';')).collect();
        let missing: Vec<String> = rs_files(&dir).into_iter().filter(|f| !declared.contains(f.as_str())).collect();
        assert!(missing.is_empty(), "{}/main.rs 里没有声明 {missing:?}，这些文件的测试不会跑：各加一行 `mod <名字>;`", dir.display());
    }
    assert!(programs > 0, "tests/ 下一个合成的程序也没找到，这个测试却在其中一个里跑");
}
