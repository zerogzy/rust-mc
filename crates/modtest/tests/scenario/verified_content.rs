//! 场景测试：verified-content 里不读本机文件的场景（openspec 变更 launcher-support，任务 5.2，
//! 规格 `openspec/specs/verified-content/spec.md`，design.md D5、D6）。
//!
//! 只读仓库里的 `compat/verified.json`、清单指的测试源文件和 `tools/ci/test.ps1`，CI 上跑。要读真文件的场景在
//! `tests/integration/jar_verified_files.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// 读仓库里的一个文件，`name` 从仓库根目录算。
fn read(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let p = root.join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("读不了 {}：{e}", p.display()))
}

fn manifest() -> Value {
    serde_json::from_str(&read("compat/verified.json")).unwrap_or_else(|e| panic!("compat/verified.json 不是有效的 json：{e}"))
}

/// 清单里的全部项；一项都没有时失败，免得逐项看的测试什么都没看也算通过。
fn items() -> Vec<Value> {
    let v = manifest();
    let items = v["items"].as_array().expect("items 应是数组").clone();
    assert!(!items.is_empty(), "清单里一项都没有");
    items
}

/// 一项里的文字字段，`path` 是 JSON 指针；没有或者是空的就失败。
fn text<'a>(item: &'a Value, path: &str) -> &'a str {
    let s = item.pointer(path).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    s.unwrap_or_else(|| panic!("{path} 应是不空的文字，这一项是：{item:#}"))
}

// verified-content / 清单的内容 / 每一项都写全
#[test]
fn every_item_is_complete() {
    let v = manifest();
    assert_eq!(v["format"].as_u64(), Some(1), "format");
    assert_eq!(v["game"].as_str(), Some("26.3"), "game");
    let hex = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    for i in &items() {
        let name = text(i, "/name");
        for path in ["/modrinth/project", "/modrinth/version", "/modrinth/number", "/file/name", "/install/dir", "/install/name", "/test/file", "/test/name"] {
            text(i, path);
        }
        let (kind, support) = (text(i, "/kind"), text(i, "/support"));
        assert!(["mod", "datapack", "resourcepack", "shader"].contains(&kind), "{name} 的 kind 是 {kind}");
        assert!(["native", "bridge", "data"].contains(&support), "{name} 的 support 是 {support}");
        assert!(i["file"]["size"].as_u64().is_some_and(|n| n > 0), "{name} 的 file.size 应是正整数，实际是 {}", i["file"]["size"]);
        let (sha1, sha512) = (text(i, "/file/sha1"), text(i, "/file/sha512"));
        assert!(hex(sha1, 40), "{name} 的 sha1 应是 40 位小写十六进制，实际是 {sha1}");
        assert!(hex(sha512, 128), "{name} 的 sha512 应是 128 位小写十六进制，实际是 {sha512}");
        // 可以没有；写了就两个编号都要有（design.md D5）
        if let Some(c) = i.get("curseforge") {
            assert!(c["project"].is_u64() && c["file"].is_u64(), "{name} 的 curseforge 应有数字的 project、file，实际是 {c}");
        }
    }
}

// verified-content / 清单的内容 / 移植版的模组 id
#[test]
fn native_items_name_their_port() {
    let default = modlist::selected(None).expect("默认装的模组");
    for i in &items() {
        let name = text(i, "/name");
        if text(i, "/support") == "native" {
            let id = text(i, "/mod");
            assert!(modlist::ALL.iter().any(|m| m.id == id), "{name} 的 mod 是 {id}，不在游戏的模组列表里");
            // 移植版默认不装（用户 2026-12-28 定），模组目录里有清单里的 jar 才装上（`modload::pick`）
            assert!(default.iter().all(|m| m.id != id), "{name} 的移植版 {id} 不应默认就装");
        } else {
            assert!(i.get("mod").is_none(), "{name} 不是 native，不应写 mod，实际是 {}", i["mod"]);
        }
    }
}

// verified-content / 清单的内容 / 不重复
#[test]
fn no_duplicates() {
    let items = items();
    for path in ["/file/sha512", "/modrinth/version"] {
        let mut seen = BTreeMap::new();
        for i in &items {
            let (key, name) = (text(i, path), text(i, "/name"));
            if let Some(other) = seen.insert(key, name) {
                panic!("{other} 和 {name} 的 {path} 相同：{key}");
            }
        }
    }
}

// verified-content / 装到哪 / 数据包的后缀
#[test]
fn datapacks_install_as_zip() {
    let items = items();
    let packs: Vec<&Value> = items.iter().filter(|i| i["kind"] == "datapack").collect();
    assert!(!packs.is_empty(), "清单里一个数据包都没有，这条没东西可看");
    for i in packs {
        let (file, dir, name) = (text(i, "/file/name"), text(i, "/install/dir"), text(i, "/install/name"));
        assert_eq!(dir, "datapacks", "{file} 的 install.dir");
        assert!(name.ends_with(".zip"), "{file} 装好后应以 .zip 结尾，实际是 {name}");
    }
}

// verified-content / 装到哪（需求正文：`dir` 是四个目录之一，`name` 的后缀是客户端在那个目录里会读的）
#[test]
fn install_name_has_a_suffix_the_client_reads() {
    for i in &items() {
        let (dir, name) = (text(i, "/install/dir"), text(i, "/install/name"));
        let suffix = match dir {
            "mods" => ".jar",
            "resourcepacks" | "shaderpacks" | "datapacks" => ".zip",
            _ => panic!("{name} 的 install.dir 是 {dir}，只能是 mods、resourcepacks、shaderpacks、datapacks"),
        };
        assert!(name.ends_with(suffix), "{dir} 里客户端读 {suffix}，实际是 {name}");
        assert_eq!(Path::new(name).file_name().and_then(|n| n.to_str()), Some(name), "install.name 应只是文件名，不带目录");
    }
}

// ---------------- 有测试才进清单 ----------------

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// 在 `test.file` 里找测试函数 `test.name`（前面有 `#[test]`），返回它外面套着的 `mod`，从外到里。没有这个测试时失败。
fn find_test(item: &Value) -> Vec<String> {
    let (file, name) = (text(item, "/test/file"), text(item, "/test/name"));
    let src = read(file);
    let lines: Vec<&str> = src.lines().collect();
    let head = format!("fn {name}(");
    let is_test = |at: usize| {
        let mut above = lines[..at].iter().rev().map(|l| l.trim()).take_while(|l| l.starts_with("#[") || l.starts_with("//"));
        lines[at].trim_start().starts_with(&head) && above.any(|l| l == "#[test]")
    };
    let at = (0..lines.len()).find(|&at| is_test(at)).unwrap_or_else(|| panic!("{file} 里没有测试函数 {name}（清单里的 {}）", text(item, "/name")));
    let mut depth = indent(lines[at]);
    let mut mods = Vec::new();
    for line in lines[..at].iter().copied().rev() {
        let module = line.trim().strip_prefix("mod ").and_then(|m| m.strip_suffix('{'));
        if let Some(m) = module.filter(|_| indent(line) < depth) {
            depth = indent(line);
            mods.insert(0, m.trim().to_string());
        }
    }
    mods
}

/// `tools/ci/test.ps1` 的本机清单：`$localModules` 里的按程序名（`scenario`、`integration`……），另外两份按变量名
/// `$localTests`、`$localUnit`。
fn local_lists() -> BTreeMap<String, Vec<String>> {
    let script = read("tools/ci/test.ps1");
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut open: Option<String> = None;
    for line in script.lines().map(str::trim) {
        // `$localUnit` 里面按包又分了几份（`'client' = @(`），都算 `$localUnit` 的
        if line.ends_with("= @(") {
            continue;
        }
        if let Some(head) = line.strip_suffix("= [ordered]@{") {
            open = Some(head.trim().trim_matches('\'').to_string());
        } else if line == "}" {
            open = None;
        } else if let (Some(list), Some(rest)) = (&open, line.strip_prefix('\'')) {
            let entry = rest.split('\'').next().unwrap_or_default();
            lists.entry(list.clone()).or_default().push(entry.to_string());
        }
    }
    for name in ["scenario", "integration", "$localTests", "$localUnit"] {
        assert!(lists.contains_key(name), "tools/ci/test.ps1 里读不出本机清单 {name}：清单的写法变了就同步改这里");
    }
    lists
}

/// 这一项的测试归不归本机跑，按源文件的位置看是哪一份清单（和 `test.ps1` 选测试的办法一样）。
fn runs_locally(item: &Value, lists: &BTreeMap<String, Vec<String>>) -> bool {
    let listed = |list: &str, file: &str| lists.get(list).is_some_and(|l| l.iter().any(|m| file == format!("{m}.rs")));
    let file = text(item, "/test/file");
    let parts: Vec<&str> = file.split('/').collect();
    let at = parts.iter().position(|p| ["tests", "src"].contains(p)).unwrap_or_else(|| panic!("{file} 不在 tests/ 或 src/ 里"));
    match (parts[at], &parts[at + 1..]) {
        ("tests", [program, module]) => listed(program, module),
        ("tests", [program]) => listed("$localTests", program),
        ("src", path) => {
            // 单元测试的全名：文件对应的模块、文件里套着的 mod、函数名
            let mut full: Vec<String> = path.iter().map(|p| p.trim_end_matches(".rs").to_string()).collect();
            if full.last().is_some_and(|l| ["mod", "lib", "main"].contains(&l.as_str())) {
                full.pop();
            }
            full.extend(find_test(item));
            full.push(text(item, "/test/name").to_string());
            let full = full.join("::");
            lists["$localUnit"].iter().any(|filter| full.contains(filter.as_str()))
        }
        _ => false,
    }
}

// verified-content / 有测试才进清单 / 测试找得到
#[test]
fn listed_tests_exist() {
    for i in &items() {
        find_test(i);
    }
}

// verified-content / 有测试才进清单 / 测试归本机跑
#[test]
fn listed_tests_run_locally() {
    let lists = local_lists();
    let items = items();
    let missing: Vec<String> = items.iter().filter(|i| !runs_locally(i, &lists)).map(|i| format!("{} 的 {} {}", text(i, "/name"), text(i, "/test/file"), text(i, "/test/name"))).collect();
    assert!(missing.is_empty(), "这些测试不在 tools/ci/test.ps1 的本机清单里：{missing:#?}");
}
