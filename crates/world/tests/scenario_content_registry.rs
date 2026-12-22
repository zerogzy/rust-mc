//! content-registry 能力在 world 层的场景测试（openspec 变更 mod-registry，
//! 规格 `openspec/changes/mod-registry/specs/content-registry/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 以后别的任务往这里加 content-registry 的其他场景（world 层能测的部分）。

use world::{IdError, Identifier};

/// 解析成功并检查命名空间、路径、整个名字。
fn assert_parsed(input: &str, ns: &str, path: &str) -> Identifier {
    let id = Identifier::parse(input)
        .unwrap_or_else(|e| panic!("解析 {input:?} 应当成功，却报错：{e}"));
    assert_eq!(id.namespace(), ns, "解析 {input:?} 的命名空间");
    assert_eq!(id.path(), path, "解析 {input:?} 的路径");
    let full = format!("{ns}:{path}");
    assert_eq!(id.as_str(), full, "解析 {input:?} 的整个名字");
    assert_eq!(id.to_string(), full, "解析 {input:?} 的 Display");
    id
}

/// 解析失败，而且报错信息里含有被解析的那个字符串。
fn assert_invalid(input: &str) {
    let err: IdError = match Identifier::parse(input) {
        Ok(id) => panic!("解析 {input:?} 应当报错，却得到 {id:?}"),
        Err(e) => e,
    };
    assert!(
        err.0.contains(input),
        "解析 {input:?} 的报错（.0）里应当含有这个字符串，实际是 {:?}",
        err.0
    );
    assert!(
        err.to_string().contains(input),
        "解析 {input:?} 的报错（Display）里应当含有这个字符串，实际是 {:?}",
        err.to_string()
    );
    assert!(
        Identifier::try_parse(input).is_none(),
        "try_parse({input:?}) 对不合法的 id 应当返回 None"
    );
}

// content-registry / 名字的写法 / 带命名空间
#[test]
fn 带命名空间() {
    assert_parsed("mcwwindows:oak_window", "mcwwindows", "oak_window");
    let id = Identifier::try_parse("mcwwindows:oak_window").expect("try_parse 合法的 id 应当成功");
    assert_eq!(id.namespace(), "mcwwindows");
    assert_eq!(id.path(), "oak_window");
}

// content-registry / 名字的写法 / 不写命名空间
#[test]
fn 不写命名空间() {
    let bare = assert_parsed("stone", "minecraft", "stone");
    let leading_colon = assert_parsed(":stone", "minecraft", "stone");
    // 两次得到的是同一个名字，也和直接写全的一样。
    assert_eq!(bare, leading_colon);
    assert_eq!(bare, Identifier::parse("minecraft:stone").unwrap());
}

// content-registry / 名字的写法 / 路径里可以有斜杠
#[test]
fn 路径里可以有斜杠() {
    assert_parsed("minecraft:block/stone", "minecraft", "block/stone");
}

// content-registry / 名字的写法 / 不合法的 id
#[test]
fn 不合法的id() {
    // 大写字母不合法。
    assert_invalid("Stone");
    // 在第一个 `:` 断开后，路径 `b:c` 里有 `:`，不合法。
    assert_invalid("a:b:c");
    // 命名空间里有空格，不合法。
    assert_invalid("my mod:x");
    // 命名空间不能是 `..`。
    assert_invalid("..:x");
}
