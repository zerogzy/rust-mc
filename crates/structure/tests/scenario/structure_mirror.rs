//! 方块状态的镜像逐个方块和原版对照（openspec 变更 commands-terrain，design.md D9）。
//! `tests/data/mirror.txt` 由 `tools/结构导出` 从原版 26.3 导出，一行 `id|哈希`。

use crate::common;

use common::{LineHash, block_lines, block_table};
use structure::Mirror;

/// 能力 vanilla-structures / 需求 放结构的命令 / 场景 镜像放模板：每个方块状态翻过去以后和原版一样。
#[test]
fn every_block_state_mirrors_like_vanilla() {
    let blocks = block_table();
    let expected = include_str!("../data/mirror.txt").lines().map(|l| l.split_once('|').expect("一行是 id|哈希"));
    let expected: Vec<(&str, &str)> = expected.collect();
    assert_eq!(expected.len(), blocks.block_count());
    assert!(expected.len() > 1000, "只有 {} 个方块", expected.len());
    let lines = block_lines();
    let mut bad = Vec::new();
    let mut changed = 0;
    for ((id, want), line) in expected.iter().zip(&lines) {
        assert_eq!(*id, line.def.id, "两张表的次序不一样");
        let b = blocks.block(id).unwrap_or_else(|| panic!("没有 {id}"));
        let mut h = LineHash::default();
        for m in [Mirror::LeftRight, Mirror::FrontBack] {
            for i in 0..blocks.state_count(b) {
                let s = blocks.state_of(b, i);
                let turned = blocks.mirror(s, m);
                assert_eq!(blocks.block_of(turned), b, "{id} 第 {i} 个状态 {m:?} 翻成了别的方块");
                changed += (turned != s) as usize;
                h.line(&blocks.index_in_block(turned).to_string());
            }
        }
        if h.text() != *want {
            let properties: Vec<&str> = line.def.properties.iter().map(|p| p.0.as_str()).collect();
            bad.push(format!("{id}（属性 {}）：原版 {want}，我们 {}", properties.join("、"), h.text()));
        }
    }
    assert!(changed > 1000, "前提：有很多状态会变，实际 {changed} 个");
    assert!(bad.is_empty(), "{} 个方块的镜像和原版不一样：\n{}", bad.len(), bad.join("\n"));
}
