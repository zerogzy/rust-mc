//! 场景测试：能力 `world-seed` 的「种子框的字怎么变成种子」（openspec 变更 vanilla-parity-2，design.md D5、D6）。
//!
//! 对照数据 `data/seed/seeds.tsv` 由 `tools/种子导出/` 用官方 jar 的 `WorldOptions.parseSeed` 导出，不要手改。
//! 「种子从界面到生成器都是 64 位」「老存档的种子」在 client 的 `scenario_world_seed.rs`。

use std::collections::HashSet;
use world::seed::{parse, random};

const SEEDS: &str = include_str!("../data/seed/seeds.tsv");

/// world-seed / 种子框的字怎么变成种子 / 整数
#[test]
fn integers() {
    for (text, want) in [("12345", 12345), ("-1", -1), ("+5", 5), ("9223372036854775807", i64::MAX)] {
        assert_eq!(parse(text), Some(want), "种子框里是 {text}");
    }
}

/// world-seed / 种子框的字怎么变成种子 / 一串字
#[test]
fn text_is_hashed() {
    assert_eq!(parse("hello"), Some(99162322));
    // Java 的 "9223372036854775808".hashCode()；放不下的数当作一串字，哈希是负的，按有符号数扩成 64 位
    assert_eq!(parse("9223372036854775808"), Some(-1773151197));
}

/// world-seed / 种子框的字怎么变成种子 / 和原版逐个对照
#[test]
fn same_as_vanilla() {
    let (mut compared, mut empty, mut wrong) = (0, 0, Vec::new());
    for (i, line) in SEEDS.lines().enumerate() {
        let n = i + 1;
        let (input, want) = line.split_once('\t').unwrap_or_else(|| panic!("seeds.tsv 第 {n} 行没有制表符：{line}"));
        let units: Vec<u16> = match input {
            "-" => Vec::new(),
            s => s.split(' ').map(|u| u16::from_str_radix(u, 16).unwrap_or_else(|e| panic!("seeds.tsv 第 {n} 行的 {u}：{e}"))).collect(),
        };
        // 单独的半个代理对在 Rust 的字符串里写不出来，种子框里也打不出来；只放过这一个输入
        if units == [0xd800] {
            continue;
        }
        let text = String::from_utf16(&units).unwrap_or_else(|e| panic!("seeds.tsv 第 {n} 行不是有效的 UTF-16：{e}"));
        let want = match want {
            "empty" => None,
            s => Some(s.parse::<i64>().unwrap_or_else(|e| panic!("seeds.tsv 第 {n} 行的结果 {s}：{e}"))),
        };
        compared += 1;
        empty += want.is_none() as usize;
        let got = parse(&text);
        if got != want {
            wrong.push(format!("第 {n} 行 {text:?}：原版 {want:?}，这里 {got:?}"));
        }
    }
    assert!(compared >= 100, "seeds.tsv 只比了 {compared} 条，至少要有 100 条");
    assert!(empty > 0 && empty < compared, "前提：对照数据里空的和不空的都要有，空的有 {empty} 条");
    assert!(wrong.is_empty(), "{compared} 条里 {} 条和原版不一样：\n{}", wrong.len(), wrong.join("\n"));
}

/// world-seed / 种子框的字怎么变成种子 / 空的
#[test]
fn empty_is_random() {
    for text in ["", "   "] {
        let seeds: Vec<i64> = (0..20)
            .map(|_| {
                assert_eq!(parse(text), None, "种子框里是 {text:?}，应当用随机的");
                random()
            })
            .collect();
        // 当作有符号、无符号的 32 位数都放不下
        let wide = |s: &i64| i32::try_from(*s).is_err() && u32::try_from(*s).is_err();
        assert!(seeds.iter().any(wide), "{text:?}：20 个种子全在 32 位范围里：{seeds:?}");
        assert!(seeds.iter().collect::<HashSet<_>>().len() > 1, "{text:?}：20 个种子全一样：{seeds:?}");
    }
}
