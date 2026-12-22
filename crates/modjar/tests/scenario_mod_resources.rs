//! 场景测试：mod-resources 的「找模组 jar」「不能用的 jar」「jar 缺了或者版本不对」（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/changes/mod-registry/specs/mod-resources/spec.md`，design.md D9、D13）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - "启动" 在 modjar 这一层是 [`Jars::scan`]（扫目录）加 [`Jars::check`]（装好模组列表以后的检查）；"启动照常" = `scan` 返回
//!   Ok、`check` 不 panic；"启动失败" = `scan` 返回 Err。
//! - 不装全局（`modjar::install`）：每个测试用自己扫出来的表。
//! - 测试用的模组目录是系统临时目录下的 `rmc-test-*`，由 [`Temp`] 在测试结束（包括断言失败）时删掉；坏 jar、假 jar 在里面用
//!   `zip` 现场拼。窗户 jar 从 `modtest::windows_jar()` 拿（本机 `run/mods/`），只读；要改版本号时复制、重新打包到临时目录里。
//! - 警告用 `world::log::Capture` 收，按"有一条含某个字符串"断言（并行的测试会看到别人的警告）。
//! - 「没放窗户的 jar」的"能查到方块、物品名显示翻译键、模型是缺失贴图"三条在 `crates/assets/tests/scenario_mod_resources.rs`，
//!   这里测日志里的警告。

use modjar::Jars;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use world::log::Capture;

// ---------------- 辅助 ----------------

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

    /// 一个还不存在的子路径（"目录不存在"用）。
    fn missing(&self) -> PathBuf {
        self.0.join("没有这个目录")
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 用这些条目拼一个 jar（zip，不压缩）。
fn write_jar(path: &Path, entries: &[(&str, &[u8])]) {
    let f = std::fs::File::create(path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 一份最小的 `neoforge.mods.toml`（写法照窗户 jar 里的那份）。
fn mods_toml(mod_id: &str, version: &str) -> String {
    format!(
        "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"All Rights Reserved\"\n\n[[mods]]\nmodId=\"{mod_id}\"\nversion=\"{version}\"\ndisplayName=\"rmc test\"\n"
    )
}

/// 拼一个只有 `neoforge.mods.toml` 和一个资源文件的假模组 jar。
fn fake_mod_jar(path: &Path, mod_id: &str, version: &str) {
    let toml = mods_toml(mod_id, version);
    let lang = format!("assets/{mod_id}/lang/en_us.json");
    write_jar(path, &[("META-INF/neoforge.mods.toml", toml.as_bytes()), (lang.as_str(), b"{}")]);
}

/// 把窗户 jar 复制成 `to`，只把 `neoforge.mods.toml` 里的 `version="2.4.3"` 换成 `version="<version>"`，其余条目原样拷过去。
fn windows_jar_with_version(to: &Path, version: &str) {
    let src = modtest::windows_jar();
    let mut a = zip::ZipArchive::new(std::fs::File::open(&src).expect("打开窗户 jar")).expect("窗户 jar 应是 zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(to).expect("建复制的 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut replaced = false;
    for i in 0..a.len() {
        let name = a.by_index_raw(i).expect("读 zip 目录").name().to_string();
        if name == "META-INF/neoforge.mods.toml" {
            let mut text = String::new();
            a.by_index(i).expect("读 neoforge.mods.toml").read_to_string(&mut text).expect("neoforge.mods.toml 应是文本");
            assert!(text.contains("version=\"2.4.3\""), "窗户 jar 的 neoforge.mods.toml 应写着 version=\"2.4.3\"，实际：\n{text}");
            let text = text.replacen("version=\"2.4.3\"", &format!("version=\"{version}\""), 1);
            z.start_file(name, opt).expect("写 zip 条目");
            z.write_all(text.as_bytes()).expect("写 zip 条目");
            replaced = true;
        } else {
            z.raw_copy_file(a.by_index_raw(i).expect("读 zip 条目")).expect("复制 zip 条目");
        }
    }
    z.finish().expect("写完 zip");
    assert!(replaced, "窗户 jar 里没有 META-INF/neoforge.mods.toml");
}

/// 扫目录，期望成功。
fn scan_ok(dir: &Path) -> Jars {
    Jars::scan(dir).unwrap_or_else(|e| panic!("扫 {} 应成功（启动照常），结果报错：{e}", dir.display()))
}

fn names(j: &Jars) -> Vec<(String, String, String)> {
    j.jars.iter().map(|m| (m.file_name.clone(), m.mod_id.clone(), m.version.clone())).collect()
}

// ---------------- 找模组 jar ----------------

// mod-resources / 找模组 jar / 认出窗户模组
#[test]
fn finds_windows_jar() {
    let jar = modtest::windows_jar();
    assert_eq!(jar.file_name().and_then(|s| s.to_str()), Some(modtest::WINDOWS_JAR));
    // 测试用的模组目录：临时目录里只放一份窗户 jar 的拷贝（不动 run/mods 里的原文件）
    let dir = Temp::new("mods");
    std::fs::copy(&jar, dir.file(modtest::WINDOWS_JAR)).expect("复制窗户 jar 到临时目录");
    let mut j = scan_ok(dir.path());
    let m = j.by_mod("mcwwindows").unwrap_or_else(|| panic!("应认出 modId mcwwindows，扫出来的是 {:?}", names(&j)));
    assert_eq!(m.mod_id, "mcwwindows");
    assert_eq!(m.version, "2.4.3");
    assert_eq!(m.file_name, modtest::WINDOWS_JAR);
    // 它是 mcwwindows 模组的资源来源：按命名空间 mcwwindows 能读到 jar 里的文件，读到的和 jar 里的一样
    let path = "assets/mcwwindows/blockstates/oak_window.json";
    let direct = m.read(path).unwrap_or_else(|| panic!("ModJar::read 应读到 {path}"));
    assert!(!direct.is_empty());
    assert_eq!(j.read("mcwwindows", path).as_deref(), Some(direct.as_slice()), "按命名空间 mcwwindows 读 {path}");
    // 装好模组列表（有 mcwwindows）以后仍是它的资源来源
    j.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
    assert!(j.by_mod("mcwwindows").is_some(), "check 以后 mcwwindows 的 jar 应还在");
    assert_eq!(j.read("mcwwindows", path).as_deref(), Some(direct.as_slice()), "check 以后按命名空间 mcwwindows 读 {path}");
    // 模组 jar 里 assets/minecraft/ 不读（Non-Goals）：minecraft 命名空间总是 None
    assert_eq!(j.read("minecraft", "data/minecraft/tags/block/walls.json"), None, "minecraft 命名空间不到模组 jar 里找");
}

// mod-resources / 找模组 jar / 目录不存在
#[test]
fn missing_dir_is_empty() {
    let t = Temp::new("nodir");
    let dir = t.missing();
    assert!(!dir.exists());
    let mut j = scan_ok(&dir);
    assert!(j.jars.is_empty(), "目录不存在时应没有模组 jar，扫出来的是 {:?}", names(&j));
    assert!(j.by_mod("mcwwindows").is_none());
    assert_eq!(j.read("mcwwindows", "assets/mcwwindows/blockstates/oak_window.json"), None);
    // 启动照常：检查也不出错
    j.check(&["mcwwindows"], &[]);
    assert!(!dir.exists(), "扫不存在的目录不应把它建出来");
}

// ---------------- 不能用的 jar ----------------

// mod-resources / 不能用的 jar / 没有实现的模组
#[test]
fn unported_mod_is_skipped_with_warning() {
    let dir = Temp::new("unported");
    let file = "rmc-test-unported-1.0.jar";
    fake_mod_jar(&dir.file(file), "rmc_test_unported", "1.0");
    let log = Capture::start();
    let mut j = scan_ok(dir.path());
    // 游戏的模组列表里没有 rmc_test_unported
    j.check(&["incontrol", "mcwwindows"], &[]);
    let line = log.lines().into_iter().find(|l| l.contains(file) && l.contains("rmc_test_unported"));
    assert!(line.is_some(), "日志里应有一条同时含 {file} 和 rmc_test_unported 的警告，收到的：{:#?}", log.lines());
    // 不读：之后按它的命名空间读不到
    assert!(j.by_mod("rmc_test_unported").is_none(), "没有实现的模组的 jar 应从表里拿掉");
    assert_eq!(j.read("rmc_test_unported", "assets/rmc_test_unported/lang/en_us.json"), None, "没有实现的模组的 jar 不应读");
}

// mod-resources / 不能用的 jar / 坏 jar
#[test]
fn broken_jar_is_skipped_with_warning() {
    let dir = Temp::new("broken");
    std::fs::write(dir.file("broken.jar"), [0x13u8, 0x37, 0x00, 0xff, 0x42, 0x07]).expect("写 broken.jar");
    let log = Capture::start();
    let j = scan_ok(dir.path());
    assert!(log.has("broken.jar"), "日志里应有一条含 broken.jar 的警告，收到的：{:#?}", log.lines());
    assert!(j.jars.is_empty(), "坏 jar 应跳过，扫出来的是 {:?}", names(&j));
}

// mod-resources / 不能用的 jar（需求正文：没有 META-INF/neoforge.mods.toml 的 jar 跳过，日志写一条含有文件名的警告）
#[test]
fn jar_without_mods_toml_is_skipped_with_warning() {
    let dir = Temp::new("notoml");
    let file = "rmc-test-no-toml.jar";
    write_jar(&dir.file(file), &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n"), ("assets/rmc_test_a/lang/en_us.json", b"{}")]);
    let log = Capture::start();
    let j = scan_ok(dir.path());
    assert!(log.has(file), "日志里应有一条含 {file} 的警告，收到的：{:#?}", log.lines());
    assert!(j.jars.is_empty(), "没有 neoforge.mods.toml 的 jar 应跳过，扫出来的是 {:?}", names(&j));
}

// mod-resources / 不能用的 jar / 同一个模组两个 jar
#[test]
fn duplicate_mod_id_fails() {
    let dir = Temp::new("dup");
    fake_mod_jar(&dir.file("a.jar"), "mcwwindows", "2.4.3");
    fake_mod_jar(&dir.file("b.jar"), "mcwwindows", "2.4.3");
    match Jars::scan(dir.path()) {
        Ok(j) => panic!("两个 jar 声明同一个 modId 时应启动失败，结果扫出了 {:?}", names(&j)),
        Err(e) => assert!(e.contains("a.jar") && e.contains("b.jar"), "报错里应同时含有 a.jar 和 b.jar，实际：{e}"),
    }
}

// ---------------- jar 缺了或者版本不对 ----------------

// mod-resources / jar 缺了或者版本不对 / 没放窗户的 jar（日志那一条；方块、物品名、模型三条见 assets 的场景测试）
#[test]
fn missing_windows_jar_warns() {
    // 模组列表里有 mcwwindows：它在 init 里声明了从 jar 读资源、对照版本 2.4.3
    let rules = modtest::RulesDir::new();
    let hooks = modtest::sim::hooks::build(&[&modtest::mcwwindows::MOD], &modtest::sim::hooks::Env { rules_dir: rules.path().to_path_buf() })
        .unwrap_or_else(|e| panic!("只装窗户模组应启动成功，结果报错：{e}"));
    let wanted = hooks.jar_resources().to_vec();
    assert!(wanted.contains(&("mcwwindows", "2.4.3")), "窗户模组应声明从 jar 读资源、对照版本 2.4.3，实际 {wanted:?}");
    // 模组目录是空的
    let dir = Temp::new("empty");
    let log = Capture::start();
    let mut j = scan_ok(dir.path());
    j.check(&["mcwwindows"], &wanted);
    assert!(j.by_mod("mcwwindows").is_none());
    let line = log.lines().into_iter().find(|l| l.contains("mcwwindows") && l.contains("2.4.3"));
    assert!(line.is_some(), "日志里应有一条同时含 mcwwindows 和 2.4.3 的警告，收到的：{:#?}", log.lines());
}

// mod-resources / jar 缺了或者版本不对 / 版本不同
#[test]
fn different_version_still_read_with_warning() {
    let dir = Temp::new("v244");
    let file = "mcw-windows-2.4.4-mc26.3neoforge.jar";
    windows_jar_with_version(&dir.file(file), "2.4.4");
    let log = Capture::start();
    let mut j = scan_ok(dir.path());
    j.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
    let m = j.by_mod("mcwwindows").unwrap_or_else(|| panic!("版本不同也应照样认出 mcwwindows，扫出来的是 {:?}", names(&j)));
    assert_eq!(m.version, "2.4.4");
    // 照样读出它的资源
    let state = j.read("mcwwindows", "assets/mcwwindows/blockstates/oak_window.json").expect("版本不同时应照样读出 oak_window 的方块状态文件");
    let text = String::from_utf8_lossy(modjar::strip_bom(&state)).to_string();
    assert!(text.contains("mcwwindows:block/resizeable/oak_single"), "读出的方块状态文件不对：{text}");
    let line = log.lines().into_iter().find(|l| l.contains("2.4.3") && l.contains("2.4.4"));
    assert!(line.is_some(), "日志里应有一条同时含 2.4.3 和 2.4.4 的警告，收到的：{:#?}", log.lines());
}
