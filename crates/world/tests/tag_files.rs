//! 坏的方块标签文件只丢自己（26.3 `TagLoader.load` 解析失败跳过这一个文件，统一审查第 1 轮 W1）。不是场景测试。

use world::Identifier;
use world::blocks::{Builder, Registry, TagFile};

fn file(tag: &str, json: &str) -> TagFile {
    TagFile { id: Identifier::parse(tag).unwrap(), source: "rmc-test-bad.jar".into(), json: json.as_bytes().to_vec() }
}

fn build(files: &[TagFile]) -> Registry {
    let mut b = Builder::vanilla();
    b.tags(files);
    b.finish().unwrap_or_else(|e| panic!("建注册表失败：{e}"))
}

fn has(r: &Registry, name: &str, tag: &str) -> bool {
    r.tag(r.default_of(name).unwrap_or_else(|| panic!("没有方块 {name}")), tag)
}

/// 一个坏文件（不合法的 id、缺 `values`、`replace` 为真）既不丢掉原版的墙标签，也不清掉它，后面的好文件照样加进去。
#[test]
fn bad_file_drops_only_itself() {
    let log = world::log::Capture::start();
    let r = build(&[
        file("minecraft:walls", r#"{"replace": true, "values": ["minecraft:stone", "Bad Id"]}"#),
        file("minecraft:walls", r#"{"replace": true}"#),
        file("minecraft:walls", r#"{"values": ["minecraft:dirt"]}"#),
    ]);
    assert!(has(&r, "minecraft:cobblestone_wall", "minecraft:walls"), "原版的墙应还在 minecraft:walls 里");
    assert!(!has(&r, "minecraft:stone", "minecraft:walls"), "坏文件里的石头不该加进去");
    assert!(has(&r, "minecraft:dirt", "minecraft:walls"), "后面好文件里的泥土应加进去");
    let lines = log.lines();
    assert!(
        lines.iter().filter(|l| l.contains("minecraft:walls") && l.contains("rmc-test-bad.jar")).count() >= 2,
        "两个坏文件各写一条含标签名和 jar 名的警告，收到：{lines:#?}"
    );
}

/// `:stone` 照 `Identifier.parse` 补成 `minecraft:stone`。
#[test]
fn leading_colon_is_minecraft() {
    let r = build(&[file("rmc_test_a:colon", r#"{"values": [":stone"]}"#)]);
    assert!(has(&r, "minecraft:stone", "rmc_test_a:colon"));
}

/// 模组新加的 `minecraft` 命名空间标签，不写命名空间也查得到（`short_tags`，统一审查第 1 轮 W3）。
#[test]
fn new_minecraft_tag_by_path() {
    let r = build(&[file("minecraft:rmc_test_new", r#"{"values": ["minecraft:stone"]}"#)]);
    for name in ["minecraft:rmc_test_new", "rmc_test_new", ":rmc_test_new"] {
        assert!(has(&r, "minecraft:stone", name), "{name}");
    }
    assert!(has(&r, "minecraft:oak_log", "logs") && has(&r, "minecraft:oak_log", "minecraft:logs"));
    assert!(!has(&r, "minecraft:stone", "rmc_test_a:rmc_test_new"));
}

/// 只有一个格式不对的文件的新标签照样存在、是空的（26.3 `TagLoader.load` 先 `computeIfAbsent` 建条目表再解析格式），必需地
/// 引用它的标签照样加载（统一审查第 2 轮 W6）。
#[test]
fn bad_only_file_still_makes_empty_tag() {
    let r = build(&[
        file("rmc_test_a:only_bad", r#"{"values": ["Bad Id"]}"#),
        file("rmc_test_a:user", r##"{"values": ["#rmc_test_a:only_bad", "minecraft:stone"]}"##),
    ]);
    assert!(has(&r, "minecraft:stone", "rmc_test_a:user"), "引用空标签的标签应照样加载");
}
