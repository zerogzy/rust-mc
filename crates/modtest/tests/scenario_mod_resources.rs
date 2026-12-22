//! 场景测试：mod-resources 的「不随程序分发」（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/changes/mod-registry/specs/mod-resources/spec.md`，design.md D13）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - "`run/mods/` 里没有窗户 jar" 不去动本机 `run/mods/` 里的 jar（只读），而是对系统临时目录下一个空的 `rmc-test-*` 目录调
//!   `modtest::windows_jar_in`（`windows_jar()` 找 `run/mods` 用的就是它），[`Temp`] 在测试结束时删掉。
//! - 仓库里有什么按 `git ls-files` 看。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-<名字>`，丢掉时连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-{tag}", std::process::id()));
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

/// 仓库根目录（本 crate 在 `crates/modtest`）。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").to_path_buf()
}

/// panic 的信息（`String` 或 `&str`）。
fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
}

// mod-resources / 不随程序分发 / 缺 jar 时测试的提示
#[test]
fn missing_jar_message() {
    let dir = Temp::new("mods");
    let r = std::panic::catch_unwind(|| modtest::windows_jar_in(&dir.0));
    let msg = match r {
        Ok(p) => panic!("目录里没有窗户 jar 时应失败，结果返回了 {}", p.display()),
        Err(e) => panic_text(e.as_ref()),
    };
    assert!(msg.contains("mcw-windows-2.4.3-mc26.3neoforge.jar"), "信息里应写明缺 mcw-windows-2.4.3-mc26.3neoforge.jar，实际：{msg}");
    assert!(msg.contains("run/mods"), "信息里应写明放到 run/mods，实际：{msg}");
    assert!(!dir.0.join(modtest::WINDOWS_JAR).exists(), "找不到时不应往目录里放东西");
}

// mod-resources / 不随程序分发（需求正文：测试用到窗户 jar 时从本机的 `run/mods/` 读）
#[test]
fn windows_jar_is_read_from_run_mods() {
    let p = modtest::windows_jar();
    assert!(p.is_file(), "{} 应是文件", p.display());
    let canon = |q: &Path| std::fs::canonicalize(q).unwrap_or_else(|e| panic!("{}：{e}", q.display()));
    assert_eq!(canon(&p), canon(&repo_root().join("run").join("mods").join(modtest::WINDOWS_JAR)), "窗户 jar 应从仓库根目录的 run/mods 读");
    // 目录里有它时，windows_jar_in 返回它
    assert_eq!(canon(&modtest::windows_jar_in(p.parent().unwrap())), canon(&p));
}

// mod-resources / 不随程序分发（需求正文：仓库不含模组 jar 和从 jar 里解出来的文件）
#[test]
fn repo_has_no_mod_jars_or_extracted_files() {
    let root = repo_root();
    let out = std::process::Command::new("git").arg("-C").arg(&root).args(["ls-files", "-z"]).output().expect("跑不起 git ls-files");
    assert!(out.status.success(), "git ls-files 失败：{}", String::from_utf8_lossy(&out.stderr));
    let files: Vec<String> = out.stdout.split(|&b| b == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).replace('\\', "/")).collect();
    assert!(files.iter().any(|f| f == "Cargo.toml"), "git ls-files 的结果不对（没有 Cargo.toml）");
    // 从模组 jar 里解出来的资源、数据（窗户模组的命名空间）
    let extracted: Vec<&String> = files.iter().filter(|f| f.contains("assets/mcwwindows/") || f.contains("data/mcwwindows/")).collect();
    assert!(extracted.is_empty(), "仓库里不应有从窗户 jar 解出来的文件：{extracted:?}");
    // 模组 jar：窗户 jar 本身，以及任何带 NeoForge / Forge 模组描述文件的 jar
    for f in files.iter().filter(|f| f.to_ascii_lowercase().ends_with(".jar")) {
        assert!(!f.ends_with(modtest::WINDOWS_JAR), "仓库里不应有窗户 jar：{f}");
        let file = std::fs::File::open(root.join(f)).unwrap_or_else(|e| panic!("打不开仓库里的 {f}：{e}"));
        if let Ok(mut z) = zip::ZipArchive::new(file) {
            for desc in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
                assert!(z.by_name(desc).is_err(), "仓库里的 {f} 是模组 jar（含 {desc}），不应进仓库");
            }
        }
    }
}
