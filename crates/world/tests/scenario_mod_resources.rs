//! 场景测试：mod-resources 的「标签合并」（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/changes/mod-registry/specs/mod-resources/spec.md`，design.md D9）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - "装着窗户模组" = 用 `world::blocks::Builder` 从原版起头，按窗户模组的方块表（`mcwwindows::table::BLOCKS`，和窗户模组
//!   `init` 注册的是同一张表）把 346 个方块以 `mcwwindows:<名字>` 注册上，再把窗户 jar 里 `data/*/tags/block/` 的文件
//!   （`modjar::Jars::data_files("tags/block")`）转成 `TagFile` 交给 `Builder::tags`。只看建出来的 `Registry`，不装全局注册表。
//!   （world 这一层拿不到 `Registrar` 里的 `Builder`，所以不走 `mcwwindows::MOD.init`；方块的形状、属性和标签无关，都用整格、没有属性。）
//! - 窗户 jar 从 `modtest::windows_jar()` 拿（本机 `run/mods/`，只读），模组 jar 表用 `modjar::Jars::scan` 自己建，不装全局。
//! - 需求正文里的 `replace`、`#标签`、`required`、必需条目找不到，用假的 `TagFile`（`rmc_test_a` 命名空间）测。
//! - 警告、错误用 `world::log::Capture` 收，按"有一条含某个字符串"断言。

use modtest::modjar::Jars;
use std::sync::OnceLock;
use world::Identifier;
use world::blocks::{BlockProps, Builder, Registry, Shapes, TagFile};

// ---------------- 辅助 ----------------

const FULL: [f32; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

fn id(s: &str) -> Identifier {
    Identifier::parse(s).unwrap_or_else(|e| panic!("{s} 不是合法的 id：{}", e.0))
}

/// 窗户 jar 里 `data/*/tags/block/` 的标签文件，转成 `TagFile`（按 `data_files` 的顺序）。
fn windows_tag_files() -> Vec<TagFile> {
    let jar = modtest::windows_jar();
    let dir = jar.parent().expect("窗户 jar 应在 run/mods 目录里");
    let mut j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    j.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
    let files: Vec<TagFile> = j
        .data_files("tags/block")
        .into_iter()
        .map(|f| TagFile { id: id(&format!("{}:{}", f.namespace, f.path)), source: f.jar, json: f.bytes })
        .collect();
    let names: Vec<String> = files.iter().map(|f| f.id.as_str().to_string()).collect();
    assert!(names.iter().any(|n| n == "minecraft:walls"), "窗户 jar 里应有 data/minecraft/tags/block/walls.json，读到的：{names:?}");
    assert!(names.iter().any(|n| n == "mcwwindows:windows"), "窗户 jar 里应有 data/mcwwindows/tags/block/windows.json，读到的：{names:?}");
    files
}

/// 原版起头，注册窗户模组的全部方块，合并窗户 jar 的方块标签，建一次。
fn with_windows() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(|| {
        let mut b = Builder::vanilla();
        for d in modtest::mcwwindows::table::BLOCKS.iter() {
            let name = format!("mcwwindows:{}", d.name);
            b.block(id(&name), &BlockProps::of(), &mut |_| Shapes { outline: vec![FULL], collision: vec![FULL], occlusion: vec![FULL] })
                .unwrap_or_else(|e| panic!("注册 {name} 失败：{e}"));
        }
        b.tags(&windows_tag_files());
        b.finish().unwrap_or_else(|e| panic!("建注册表失败：{e}"))
    })
}

/// 原版起头，只合并这几个标签文件。
fn vanilla_with(files: &[TagFile]) -> Registry {
    let mut b = Builder::vanilla();
    b.tags(files);
    b.finish().unwrap_or_else(|e| panic!("建注册表失败：{e}"))
}

fn tag_file(tag: &str, json: &str) -> TagFile {
    TagFile { id: id(tag), source: "rmc-test-fake.jar".into(), json: json.as_bytes().to_vec() }
}

/// 方块 `name` 在不在标签 `tag` 里。
fn has(r: &Registry, name: &str, tag: &str) -> bool {
    let b = r.default_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"));
    r.tag(b, tag)
}

// ---------------- 标签合并 ----------------

// mod-resources / 标签合并 / 窗户进了原版的墙标签
#[test]
fn window_joins_vanilla_walls() {
    let r = with_windows();
    assert!(has(r, "mcwwindows:oak_window", "minecraft:walls"), "minecraft:walls 里应有 mcwwindows:oak_window");
    assert!(has(r, "minecraft:cobblestone_wall", "minecraft:walls"), "minecraft:walls 里也还应有 minecraft:cobblestone_wall");
}

// mod-resources / 标签合并 / 模组自己的标签
#[test]
fn mod_own_tag() {
    let r = with_windows();
    assert!(has(r, "mcwwindows:oak_window", "mcwwindows:windows"), "mcwwindows:windows 里应有 mcwwindows:oak_window");
    // 别的命名空间不会被当成这个标签
    assert!(!has(r, "minecraft:cobblestone_wall", "mcwwindows:windows"), "mcwwindows:windows 里不应有 minecraft:cobblestone_wall");
}

// mod-resources / 标签合并（需求正文：必需的条目找不到时，整个标签不加载，日志写一条含有标签名和缺的条目的错误）
#[test]
fn missing_required_entry_drops_whole_tag() {
    let log = world::log::Capture::start();
    let r = vanilla_with(&[tag_file("rmc_test_a:needs_missing", r#"{"values": ["minecraft:stone", "rmc_test_a:nothing_here"]}"#)]);
    assert!(!has(&r, "minecraft:stone", "rmc_test_a:needs_missing"), "必需的条目找不到时整个标签不加载，石头也不应在里面");
    let line = log.lines().into_iter().find(|l| l.contains("rmc_test_a:needs_missing") && l.contains("rmc_test_a:nothing_here"));
    assert!(line.is_some(), "日志里应有一条同时含标签名 rmc_test_a:needs_missing 和缺的条目 rmc_test_a:nothing_here 的错误，收到的：{:#?}", log.lines());
}

// mod-resources / 标签合并（需求正文：`required: false` 的条目找不到就跳过，标签照常加载）
#[test]
fn optional_missing_entry_is_skipped() {
    let r = vanilla_with(&[tag_file(
        "rmc_test_a:optional_missing",
        r#"{"values": ["minecraft:stone", {"id": "rmc_test_a:nothing_here", "required": false}]}"#,
    )]);
    assert!(has(&r, "minecraft:stone", "rmc_test_a:optional_missing"), "不必需的条目找不到时，标签照常加载");
}

// mod-resources / 标签合并（需求正文：`replace` 为假时把条目加进去）
#[test]
fn replace_false_appends() {
    let r = vanilla_with(&[tag_file("minecraft:walls", r#"{"replace": false, "values": ["minecraft:stone"]}"#)]);
    assert!(has(&r, "minecraft:stone", "minecraft:walls"), "加进去的条目应在标签里");
    assert!(has(&r, "minecraft:cobblestone_wall", "minecraft:walls"), "replace 为假时原来的条目应还在");
}

// mod-resources / 标签合并（需求正文：`replace` 为真时换掉之前的条目）
#[test]
fn replace_true_replaces() {
    let r = vanilla_with(&[tag_file("minecraft:walls", r#"{"replace": true, "values": ["minecraft:stone"]}"#)]);
    assert!(has(&r, "minecraft:stone", "minecraft:walls"), "换上的条目应在标签里");
    assert!(!has(&r, "minecraft:cobblestone_wall", "minecraft:walls"), "replace 为真时之前的条目应被换掉");
}

// mod-resources / 标签合并（需求正文：条目可以是 `#标签`）
#[test]
fn tag_reference_entry() {
    let r = vanilla_with(&[tag_file("rmc_test_a:all_walls", "\u{feff}{\"values\": [\"#minecraft:walls\"]}")]);
    assert!(has(&r, "minecraft:cobblestone_wall", "rmc_test_a:all_walls"), "#minecraft:walls 应展开成墙标签的成员");
    assert!(!has(&r, "minecraft:stone", "rmc_test_a:all_walls"));
}
