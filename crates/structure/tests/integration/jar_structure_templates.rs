//! 官方 jar 和 Katter's Structures 的结构模板、处理器列表，和原版 26.3 导出的逐个对照
//! （openspec 变更 structure-jigsaw，design.md D9、D10）。
//!
//! 要本机的两个 jar：官方 26.3 客户端 jar（`assets::find_jar`）和 `Katters Structures v2.9.jar`（找的地方见
//! `common::katters_jar`）。都不进仓库，找不到直接失败，所以这个文件在 `tools/ci/test.ps1` 的本机清单里。
//! 对照数据是 `tests/data/jar_templates.txt`，由 `tools/结构导出/` 导出。

use crate::common;

use common::*;
use rayon::prelude::*;
use std::sync::LazyLock;
use structure::StructureData;
use structure::processor::{StructurePlaceSettings, process_block_infos};

/// 两个测试共用：模板用到才读，读一次就够。
static DATA: LazyLock<StructureData> = LazyLock::new(jar_data);

/// 导出处理器时用的世界种子（`Dump.java` 的 `SEEDS[2]`）。
const PROCESSOR_SEED: i64 = -4172144997902289642;

/// 有不一致就失败，写出总数和前 10 条。
fn report(what: &str, total: usize, bad: &[String]) {
    let first = bad.iter().take(10).map(String::as_str).collect::<Vec<_>>().join("\n");
    assert!(bad.is_empty(), "{what}：核对 {total} 个，{} 处不一致，前 10 处：\n{first}", bad.len());
}

// 能力 structure-templates / 需求 读结构模板 / 场景 官方 jar 的模板全部读得出来
#[test]
fn every_jar_template_matches_vanilla() {
    let text = dump("jar_templates.txt");
    let lines = section(&text, "");
    let expected_ids: Vec<&str> = lines.iter().map(|l| l.split_once('|').unwrap().0).collect();
    let in_namespace = |ns: &str| expected_ids.iter().filter(|id| id.starts_with(ns)).count();
    assert_eq!((in_namespace("minecraft:"), in_namespace("kattersstructures:"), lines.len()), (1511, 1380, 2891), "对照数据不全");

    let ids = DATA.template_ids();
    let mut bad: Vec<String> = Vec::new();
    bad.extend(expected_ids.iter().filter(|id| ids.binary_search(id).is_err()).map(|id| format!("{id}：原版有，我们没有")));
    bad.extend(ids.iter().filter(|id| expected_ids.binary_search(id).is_err()).map(|id| format!("{id}：我们有，原版没有")));
    report("模板清单", lines.len(), &bad);
    assert_eq!(ids, expected_ids, "模板清单的次序");

    let bad: Vec<String> = lines
        .par_iter()
        .filter_map(|expected| {
            let id = expected.split_once('|').unwrap().0;
            let Some(t) = DATA.template(id) else {
                return Some(format!("期望 {expected}\n  实际 读不出来"));
            };
            let mut h = LineHash::default();
            for palette in &t.palettes {
                h.line("palette");
                for b in palette {
                    h.line(&block_line(DATA.blocks(), b, full_nbt(id)));
                }
            }
            let blocks = t.palettes.first().map_or(0, Vec::len);
            let actual = format!("{id}|{}|{}|{blocks}|{}|{}", pos_text(t.size), t.palettes.len(), t.entities.len(), h.text());
            (actual != **expected).then(|| format!("期望 {expected}\n  实际 {actual}"))
        })
        .collect();
    let warnings = DATA.warnings();
    report("模板", lines.len(), &bad);
    // 模板全部读过一遍以后再看警告
    report("读完全部模板以后的警告", lines.len(), &warnings);
}

// 能力 structure-templates / 需求 处理器 / 场景 官方和数据包的处理器列表
#[test]
fn every_jar_processor_list_matches_vanilla() {
    let text = dump("jar_templates.txt");
    let lines = section(&text, "processors");
    assert_eq!(lines.len(), 52 * 4 * 4, "对照数据不全");
    let mut expected_ids: Vec<&str> = lines.iter().map(|l| l.split_once('|').unwrap().0).collect();
    expected_ids.dedup();
    assert_eq!(DATA.processor_list_ids(), expected_ids, "处理器列表的清单");

    let world = TestWorld::new(DATA.blocks(), PROCESSOR_SEED);
    let bad: Vec<String> = lines
        .par_iter()
        .filter_map(|expected| {
            let f: Vec<&str> = expected.split('|').collect();
            assert_eq!(f.len(), 6, "{expected}");
            let (list, id, position, rotation) = (f[0], f[1], parse_pos(f[2]), parse_rotation(f[3]));
            let Some(processors) = DATA.processor_list(list) else {
                return Some(format!("期望 {expected}\n  实际 没有处理器列表 {list}"));
            };
            let Some(template) = DATA.template(id) else {
                return Some(format!("期望 {expected}\n  实际 模板 {id} 读不出来"));
            };
            let settings = StructurePlaceSettings { rotation, bounding_box: None, processors: processors.iter().collect() };
            let mut h = LineHash::default();
            for mut b in process_block_infos(&DATA, &world, template, position, position.offset(3, -1, 2), &settings) {
                b.state = DATA.blocks().rotate(b.state, rotation);
                h.line(&block_line(DATA.blocks(), &b, full_nbt(id)));
            }
            let actual = h.counted();
            (actual != format!("{}|{}", f[4], f[5])).then(|| format!("期望 {expected}\n  实际 {actual}"))
        })
        .collect();
    report("处理器列表", lines.len(), &bad);
}
