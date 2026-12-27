//! 场景测试：verified-content 里要读真文件的场景（openspec 变更 launcher-support，任务 5.3，
//! 规格 `openspec/specs/verified-content/spec.md`，design.md D6）。不读文件的场景在 `tests/scenario/verified_content.rs`。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。文件只读，找不到时直接失败，不跳过；找的地方见 [`places`]。
//! 数据包要按装好后的名字放进世界，所以复制到系统临时目录的 `rmc-test-*` 里，[`Temp`] 在测试结束时删掉。

use serde_json::Value;
use sha1::{Digest, Sha1};
use sha2::Sha512;
use sim::commands::packs::Packs;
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

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录")
}

/// 清单里的全部项；一项都没有时失败。
fn items() -> Vec<Value> {
    let p = root().join("compat/verified.json");
    let b = std::fs::read(&p).unwrap_or_else(|e| panic!("读不了 {}：{e}", p.display()));
    let v: Value = serde_json::from_slice(&b).unwrap_or_else(|e| panic!("{} 不是有效的 json：{e}", p.display()));
    let items = v["items"].as_array().expect("items 应是数组").clone();
    assert!(!items.is_empty(), "清单里一项都没有");
    items
}

/// 一项里的文字字段，`path` 是 JSON 指针。
fn text<'a>(item: &'a Value, path: &str) -> &'a str {
    item.pointer(path).and_then(Value::as_str).unwrap_or_else(|| panic!("{path} 应是文字，这一项是：{item:#}"))
}

/// 找这一项的文件的目录（design.md D6）：`run/<install.dir>`、`run/mods`、仓库旁边的 `jars/`、`rust-mc-wt/jars/`，
/// 后两个连同 `光影包/` 下一层的目录。
fn places(item: &Value) -> Vec<PathBuf> {
    let run = root().join("run");
    let mut out = vec![run.join(text(item, "/install/dir")), run.join("mods")];
    out.dedup();
    let up = root().parent().expect("仓库的上一级目录");
    for jars in [up.join("jars"), up.join("rust-mc-wt").join("jars")] {
        let shaders = std::fs::read_dir(jars.join("光影包")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
        out.push(jars);
        out.extend(shaders);
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 核对一项：在 `places` 里找它的文件，找到几份核对几份（各测试读的地方不一样，有一份不对就说明测的不是清单里的文件），
/// 返回找到的。一份都没有、或者有一份和清单对不上时返回错误。
fn check(item: &Value, places: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let name = text(item, "/file/name");
    let found: Vec<PathBuf> = places.iter().map(|d| d.join(name)).filter(|p| p.is_file()).collect();
    if found.is_empty() {
        let dirs: Vec<String> = places.iter().map(|d| d.display().to_string()).collect();
        return Err(format!("缺 {name}，找过：{}", dirs.join("、")));
    }
    let size = item["file"]["size"].as_u64().ok_or_else(|| format!("{name} 的 file.size 不是整数"))?;
    let want = (size, text(item, "/file/sha1").to_string(), text(item, "/file/sha512").to_string());
    for p in &found {
        let b = std::fs::read(p).map_err(|e| format!("读不了 {}：{e}", p.display()))?;
        let got = (b.len() as u64, hex(&Sha1::digest(&b)), hex(&Sha512::digest(&b)));
        if got != want {
            return Err(format!("{} 和清单对不上（字节数、sha1、sha512）：\n文件 {got:?}\n清单 {want:?}", p.display()));
        }
    }
    Ok(found)
}

// verified-content / 文件对得上 / 哈希一致
#[test]
fn files_match_the_manifest() {
    let bad: Vec<String> = items().iter().filter_map(|i| check(i, &places(i)).err()).collect();
    assert!(bad.is_empty(), "{} 项对不上：\n{}", bad.len(), bad.join("\n"));
}

// verified-content / 文件对得上 / 缺文件
#[test]
fn missing_file_is_an_error() {
    let (a, b) = (Temp::new("verified-a"), Temp::new("verified-b"));
    let items = items();
    let item = &items[0];
    let name = text(item, "/file/name");
    let err = check(item, &[a.0.clone(), b.0.clone()]).expect_err("两个空目录里没有文件，核对应返回错误");
    assert!(err.contains(name), "错误里应有文件名 {name}，实际：{err}");
    for dir in [&a.0, &b.0] {
        assert!(err.contains(&dir.display().to_string()), "错误里应有找过的目录 {}，实际：{err}", dir.display());
    }
}

// verified-content / 装到哪 / 装好以后客户端读得到
#[test]
fn installed_datapacks_are_listed_and_enabled() {
    let items = items();
    let packs: Vec<&Value> = items.iter().filter(|i| i["kind"] == "datapack").collect();
    assert!(!packs.is_empty(), "清单里一个数据包都没有，这条没东西可看");
    let world = Temp::new("verified-world");
    let dir = world.0.join("datapacks");
    std::fs::create_dir(&dir).expect("建 datapacks 目录");
    for i in &packs {
        let found = check(i, &places(i)).unwrap_or_else(|e| panic!("{e}"));
        std::fs::copy(&found[0], dir.join(text(i, "/install/name"))).unwrap_or_else(|e| panic!("复制 {} 失败：{e}", found[0].display()));
    }
    // 客户端打开世界时列数据包用的就是它；没有存过名单，和新放进来的一样
    let listed = Packs::open(Some(dir), None);
    for i in &packs {
        let id = format!("file/{}", text(i, "/install/name"));
        assert!(listed.exists(&id), "列表里没有 {id}");
        assert!(listed.is_enabled(&id), "{id} 没有启用，启用的是 {:?}", listed.enabled());
    }
}
