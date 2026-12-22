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

// ---- 老模块的内容挂回原模组 / 项目自己的内容 / 标签按命名空间 ----

/// 按物品名查到背包编号，再取它的完整 id。
fn item_id_of(name: &str) -> String {
    let reg = world::blocks::reg();
    let item = reg
        .item(name)
        .unwrap_or_else(|| panic!("物品 {name:?} 应当查得到"));
    reg.item_ident(item)
        .unwrap_or_else(|| panic!("物品 {name:?} 应当有完整 id"))
        .as_str()
        .to_string()
}

/// 按方块名查到默认状态，再取方块的完整 id。
fn block_id_of(name: &str) -> String {
    let reg = world::blocks::reg();
    let state = reg
        .default_of(name)
        .unwrap_or_else(|| panic!("方块 {name:?} 应当查得到"));
    reg.block_ident(state).as_str().to_string()
}

// content-registry / 老模块的内容挂回原模组 / 被加过前缀的旧名字
#[test]
fn 被加过前缀的旧名字() {
    assert_eq!(item_id_of("cookery_tomato"), "kaleidoscope_cookery:tomato");
    assert_eq!(block_id_of("ie_workbench"), "immersiveengineering:workbench");
}

// content-registry / 老模块的内容挂回原模组 / 没加前缀的旧名字
#[test]
fn 没加前缀的旧名字() {
    assert_eq!(item_id_of("tomato"), "farmersdelight:tomato");
}

// content-registry / 老模块的内容挂回原模组 / 旧名字一个不少
//
// 测试数据是改动前导出的全部方块状态名和物品名（design.md D13）。
// 查不到的、对不上的先全部收集起来，最后一起断言。
#[test]
fn 旧名字一个不少() {
    let reg = world::blocks::reg();
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/names-v2.tsv"
    ))
    .expect("读 tests/data/names-v2.tsv");

    let mut problems: Vec<String> = Vec::new();
    let (mut n_block, mut n_item) = (0usize, 0usize);

    for (lineno, line) in data.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let lineno = lineno + 1;
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 4, "names-v2.tsv 第 {lineno} 行应当有 4 列：{line:?}");
        let name = cols[2];
        match cols[0] {
            "b" => {
                n_block += 1;
                let Some(state) = reg.parse(name) else {
                    problems.push(format!("第 {lineno} 行：方块状态 {name:?} 查不到"));
                    continue;
                };
                // 改动前导出的全部属性。
                let expect: Vec<(&str, &str)> = if cols[3].is_empty() {
                    Vec::new()
                } else {
                    cols[3]
                        .split(',')
                        .map(|kv| {
                            kv.split_once('=').unwrap_or_else(|| {
                                panic!("names-v2.tsv 第 {lineno} 行的属性 {kv:?} 不是 k=v")
                            })
                        })
                        .collect()
                };
                // 查到的状态的全部属性。
                let block = reg.block(state);
                let mut got: Vec<(&str, String)> = Vec::new();
                for p in &block.props {
                    match reg.get(state, p.name) {
                        Some(v) => got.push((p.name, v.to_string())),
                        None => got.push((p.name, "<取不到值>".to_string())),
                    }
                }
                let mut ok = got.len() == expect.len();
                if ok {
                    for (k, v) in &expect {
                        if !got.iter().any(|(gk, gv)| *gk == *k && gv.as_str() == *v) {
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok {
                    let got_s: Vec<String> = got.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    problems.push(format!(
                        "第 {lineno} 行：方块状态 {name:?} 的属性对不上：应当是 {:?}，查到的是 {:?}",
                        cols[3],
                        got_s.join(",")
                    ));
                }
            }
            "i" => {
                n_item += 1;
                let Some(item) = reg.item(name) else {
                    problems.push(format!("第 {lineno} 行：物品 {name:?} 查不到"));
                    continue;
                };
                let expect: u8 = cols[3].parse().unwrap_or_else(|_| {
                    panic!("names-v2.tsv 第 {lineno} 行的最大堆叠数 {:?} 不是数字", cols[3])
                });
                match reg.item_of(item) {
                    None => problems.push(format!(
                        "第 {lineno} 行：物品 {name:?} 查得到编号，item_of 却取不到物品"
                    )),
                    Some(it) if it.max_stack != expect => problems.push(format!(
                        "第 {lineno} 行：物品 {name:?} 的最大堆叠数应当是 {expect}，查到的是 {}",
                        it.max_stack
                    )),
                    Some(_) => {}
                }
            }
            other => panic!("names-v2.tsv 第 {lineno} 行的种类 {other:?} 不是 b 或 i"),
        }
    }

    // 防止测试数据读空了还算通过。
    assert!(n_block > 0 && n_item > 0, "测试数据里应当有方块状态和物品");

    const SHOW: usize = 40;
    assert!(
        problems.is_empty(),
        "共 {n_block} 个方块状态、{n_item} 个物品，其中 {} 个有问题，前 {} 个：\n{}",
        problems.len(),
        problems.len().min(SHOW),
        problems.iter().take(SHOW).cloned().collect::<Vec<_>>().join("\n")
    );
}

// content-registry / 项目自己的内容 / 圆枝干
#[test]
fn 圆枝干() {
    assert_eq!(block_id_of("oak_branch"), "rustmc:oak_branch");
}

// content-registry / 项目自己的内容 / 为农夫琐事补的水瓶
#[test]
fn 为农夫琐事补的水瓶() {
    assert_eq!(item_id_of("water_bottle"), "farmers_dislikes:water_bottle");
}

// content-registry / 标签按命名空间 / 原版标签
#[test]
fn 原版标签() {
    let reg = world::blocks::reg();
    let oak_log = reg
        .default_of("minecraft:oak_log")
        .expect("方块 minecraft:oak_log 应当查得到");
    assert!(reg.tag(oak_log, "minecraft:logs"), "标签 minecraft:logs 里应当有 minecraft:oak_log");
    assert!(reg.tag(oak_log, "logs"), "标签 logs 里应当有 minecraft:oak_log");
    // 确认查到的确实是 minecraft:oak_log 这个方块。
    assert_eq!(reg.block_ident(oak_log).as_str(), "minecraft:oak_log");
}
