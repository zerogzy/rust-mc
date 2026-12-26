//! 场景测试：mod-worldgen 的「登记地物类型」「从 jar 读地物和放置」「放置修饰器」「矿石」「地物的群系修改器」「结果确定」
//! （openspec 变更 mod-worldgen，specs/mod-worldgen/spec.md，design.md D1～D5、D7、D8）。
//!
//! 每个场景一个测试，例外：
//! - 「结果确定」的「不装模组时不变」在真实地球模组的单元测试里（mods/real_earth/src/ore.rs 的 `unchanged_without_mods`）；
//! - 「生成项的群系修改器」「已生成的区块不动」「看得见模组的矿和地物」在别的测试文件和端到端里。
//!
//! 写法：
//! - 测试模组是 `modtest::testgen` 的 `rmc_test_g`；每个测试用 [`Pack`] 现场拼 jar，建出地物表（不装全局），
//!   再用 [`stub::terrain`]（真实地球模组的平地替身）生成区块，数方块、逐格比。
//! - 规格没写区块数、个数的场景，数字由这里定，测试里注明；写了的照规格。
//! - 并行的测试会互相看到警告，所以按"有一条同时含这些字"查，各测试的文件名不同。

use glam::IVec3;
use modtest::RulesDir;
use modtest::testgen::{self, Pack};
use real_earth::stub::{self, Stub};
use serde_json::{Value, json};
use sim::hooks::{Env, ModDef, Registrar};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use world::climate::Band;
use world::generated::Generated;
use world::terrain_gen::Terrain;
use world::worldgen::Table;
use world::{AIR, BlockId, Column, GRASS, STONE};

type Chunk = (i32, i32);

const OVERWORLD: &str = "#minecraft:is_overworld";
const ORES: &str = "underground_ores";
const PLANTS: &str = "vegetal_decoration";
/// 全部地底区段都放出来。
const ALL: u128 = u128::MAX;

// ---------------- 拼 json ----------------

fn count(n: i32) -> Value {
    json!({ "type": "minecraft:count", "count": n })
}

fn in_square() -> Value {
    json!({ "type": "minecraft:in_square" })
}

/// `height_range`：`kind` 是 `uniform` 或 `trapezoid`，两头是锚点。
fn heights(kind: &str, min: Value, max: Value) -> Value {
    json!({ "type": "minecraft:height_range", "height": { "type": format!("minecraft:{kind}"), "min_inclusive": min, "max_inclusive": max } })
}

fn absolute(y: i32) -> Value {
    json!({ "absolute": y })
}

fn uniform(a: i32, b: i32) -> Value {
    heights("uniform", absolute(a), absolute(b))
}

fn marker() -> Value {
    json!({ "type": "rmc_test_g:marker" })
}

/// `minecraft:ore`：把 `#minecraft:stone_ore_replaceables` 换成 `state`。
fn ore(size: i32, discard: f32, state: &str) -> Value {
    json!({
        "type": "minecraft:ore",
        "size": size,
        "discard_chance_on_air_exposure": discard,
        "targets": [{
            "target": { "predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables" },
            "state": state
        }]
    })
}

/// 只有一种 `marker`、修饰器是 `placement`、加到整个主世界的 jar。
fn marker_pack(placement: Value) -> Pack {
    Pack::new().feature("marker", marker()).placed("marker", json!("rmc_test_g:marker"), placement).add_features("add_marker", OVERWORLD, "rmc_test_g:marker", ORES)
}

/// 「矿石 / 数量和高度」里的那种矿，每个区块 `n` 条。
fn ore_pack(n: i32) -> Pack {
    Pack::new()
        .feature("ore", ore(9, 0.0, "rmc_test_g:ore"))
        .placed("ore", json!("rmc_test_g:ore"), json!([count(n), in_square(), heights("trapezoid", absolute(-24), absolute(56)), { "type": "minecraft:biome" }]))
        .add_features("add_ore", OVERWORLD, "rmc_test_g:ore", ORES)
}

/// 一种矿，`size` 9，高度是 `height`，每个区块 `n` 条，露空丢弃的概率是 `discard`。
fn ore_at(n: i32, discard: f32, height: Value) -> Pack {
    Pack::new()
        .feature("ore", ore(9, discard, "rmc_test_g:ore"))
        .placed("ore", json!("rmc_test_g:ore"), json!([count(n), in_square(), height]))
        .add_features("add_ore", OVERWORLD, "rmc_test_g:ore", ORES)
}

// ---------------- 生成、数方块 ----------------

fn block(name: &str) -> BlockId {
    testgen::install();
    modtest::block(name)
}

/// 平地：地面 `top`、表层 `id`、气候代号 `code`。
fn land(top: i32, id: BlockId, code: &'static str, table: Option<Arc<Table>>) -> Terrain {
    stub::terrain(Stub::flat(top, id, code), table,&Generated::default())
}

/// 石头地面、`Cfb` 的平地，地物表从 `pack` 来。
fn stone_land(top: i32, pack: &Pack) -> Terrain {
    land(top, STONE, "Cfb", pack.build().worldgen)
}

fn column(t: &Terrain, c: Chunk) -> Arc<Column> {
    t.column(c.0, c.1, ALL).expect("平地不用下载，应当场生成")
}

/// n×n 个区块，以原点为中心（有正有负）。
fn square(n: i32) -> Vec<Chunk> {
    (0..n * n).map(|i| (i % n - n / 2, i / n - n / 2)).collect()
}

/// 用 `threads` 个线程按 `list` 的先后生成，地底全放出来。
fn generate(t: &Terrain, list: &[Chunk], threads: usize) -> HashMap<Chunk, Arc<Column>> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(HashMap::new()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(&c) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let col = column(t, c);
                    out.lock().unwrap().insert(c, col);
                }
            });
        }
    });
    out.into_inner().unwrap()
}

/// 这一列里 `id` 的位置（x、z 是列内坐标）。
fn find(col: &Column, id: BlockId) -> Vec<IVec3> {
    let mut out = Vec::new();
    for (sy, s) in col.sections.iter().enumerate() {
        let Some(s) = s.as_ref().filter(|s| s.palette().contains(&id)) else { continue };
        for (i, &b) in s.iter().enumerate() {
            if b == id {
                out.push(IVec3::new((i & 15) as i32, (sy * 16 + (i >> 8)) as i32, (i >> 4 & 15) as i32));
            }
        }
    }
    out
}

/// 这些列里一共有几个 `id`。
fn total(cols: &HashMap<Chunk, Arc<Column>>, id: BlockId) -> usize {
    cols.values().map(|c| find(c, id).len()).sum()
}

/// 世界坐标取方块；不在生成的区块里是 None。
fn at(cols: &HashMap<Chunk, Arc<Column>>, p: IVec3) -> Option<BlockId> {
    cols.get(&(p.x >> 4, p.z >> 4)).map(|c| c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize))
}

/// 逐格比两列（全部 2048 格高），`f(位置, 前, 后)`；两边都没有的区段跳过。
fn compare(a: &Column, b: &Column, mut f: impl FnMut(IVec3, BlockId, BlockId)) {
    for (sy, (s, t)) in a.sections.iter().zip(&b.sections).enumerate() {
        if s.is_none() && t.is_none() {
            continue;
        }
        for i in 0..4096usize {
            let (x, y, z) = (i & 15, (sy * 16 + (i >> 8)) as i32, i >> 4 & 15);
            f(IVec3::new(x as i32, y, z as i32), a.get(x, y, z), b.get(x, y, z));
        }
    }
}

fn name(id: BlockId) -> &'static str {
    world::blocks::reg().block(id).name
}

fn assert_same(a: &Column, b: &Column, what: &str) {
    compare(a, b, |p, x, y| assert!(x == y, "{what}：{p} 应逐格一样，一边是 {}，另一边是 {}", name(x), name(y)));
}

/// 有一条警告同时含 `parts` 里的每一段。
fn assert_warned(log: &world::log::Capture, parts: &[&str]) {
    let lines = log.lines();
    assert!(lines.iter().any(|l| parts.iter().all(|p| l.contains(p))), "应有一条警告同时含 {parts:?}，实际警告：{lines:?}");
}

// ---------------- 登记地物类型 ----------------

/// 只有一种 `pillar`、放置修饰器为空、加到主世界的 jar。
fn pillar_pack(feature: Value) -> Pack {
    Pack::new().feature("pillar", feature).placed("pillar", json!("rmc_test_g:pillar"), json!([])).add_features("add_pillar", OVERWORLD, "rmc_test_g:pillar", PLANTS)
}

// mod-worldgen / 登记地物类型 / 自定义地物放在地面上
#[test]
fn custom_feature_stands_on_ground() {
    let pillar = block("rmc_test_g:pillar");
    let pack = pillar_pack(json!({ "type": "rmc_test_g:pillar", "height": 3, "arm": 0 }));
    let col = column(&land(100, GRASS, "Cfb", pack.build().worldgen), (0, 0));
    assert_eq!(col.get(0, 100, 0), GRASS, "地面在 y = 100");
    for y in 101..=103 {
        assert_eq!(name(col.get(0, y, 0)), name(pillar), "(0, {y}, 0) 应是 pillar");
    }
    assert_eq!(col.get(0, 104, 0), AIR, "(0, 104, 0) 应是空气");
}

// mod-worldgen / 登记地物类型 / 伸进旁边的区块
#[test]
fn custom_feature_reaches_neighbours() {
    let pillar = block("rmc_test_g:pillar");
    let pack = pillar_pack(json!({ "type": "rmc_test_g:pillar", "height": 3, "arm": 20, "only": [0, 0] }));
    let t = land(100, GRASS, "Cfb", pack.build().worldgen);
    let cols = generate(&t, &[(0, 0), (-1, 0), (-2, 0)], 1);
    for x in -16..=0 {
        assert_eq!(name(at(&cols, IVec3::new(x, 103, 0)).unwrap()), name(pillar), "({x}, 103, 0) 应是 pillar");
    }
    for x in -20..=-17 {
        assert_eq!(at(&cols, IVec3::new(x, 103, 0)), Some(AIR), "({x}, 103, 0) 超出 3×3 个区块，应是空气");
    }
}

/// 登记两次 `pillar` 的模组（不装，只看 `build` 的报错）。
static TWICE: ModDef = ModDef { id: "rmc_test_g", deps: &[], init: init_twice };

fn init_twice(r: &mut Registrar) {
    r.feature_type("pillar", |_, _| Err("用不到".to_string()));
    r.feature_type("pillar", |_, _| Err("用不到".to_string()));
}

// mod-worldgen / 登记地物类型 / 同一个类型登记两次
#[test]
fn same_type_twice_is_an_error() {
    testgen::install();
    let rules = RulesDir::new();
    let e = sim::hooks::build(&[&TWICE], &Env { rules_dir: rules.path().to_path_buf() }).err().expect("登记两次应报错");
    assert!(e.contains("rmc_test_g:pillar"), "报错里应有 rmc_test_g:pillar，实际：{e}");
}

// mod-worldgen / 登记地物类型 / 没人登记的类型
#[test]
fn unknown_type_warns() {
    testgen::install();
    let pack = Pack::new().feature("odd", json!({ "type": "nobody:thing" }));
    let log = world::log::Capture::start();
    pack.build();
    assert_warned(&log, &["nobody:thing", "worldgen/feature/odd.json"]);
}

// ---------------- 从 jar 读地物和放置 ----------------

// mod-worldgen / 从 jar 读地物和放置 / 不认识的放置修饰器
#[test]
fn unknown_modifier_skips_only_that_file() {
    let (mark, pillar) = (block("rmc_test_g:marker"), block("rmc_test_g:pillar"));
    let pack = Pack::new()
        .feature("marker", marker())
        .feature("pillar", json!({ "type": "rmc_test_g:pillar", "height": 3 }))
        .placed("with_heightmap", json!("rmc_test_g:marker"), json!([count(5), in_square(), { "type": "minecraft:heightmap", "heightmap": "OCEAN_FLOOR_WG" }]))
        .placed("known_only", json!("rmc_test_g:pillar"), json!([count(1), in_square()]))
        .add_features("add_with_heightmap", OVERWORLD, "rmc_test_g:with_heightmap", PLANTS)
        .add_features("add_known_only", OVERWORLD, "rmc_test_g:known_only", PLANTS);
    let log = world::log::Capture::start();
    let t = stone_land(100, &pack);
    assert_warned(&log, &["minecraft:heightmap", "data/rmc_test_g/worldgen/placed_feature/with_heightmap.json"]);
    let cols = generate(&t, &square(4), 4);
    assert_eq!(total(&cols, mark), 0, "修饰器不认识的那个地物不应生成");
    assert!(total(&cols, pillar) > 0, "另一个地物应照常生成");
}

// mod-worldgen / 从 jar 读地物和放置 / 方块没注册
#[test]
fn unregistered_block_warns() {
    testgen::install();
    let pack = Pack::new().feature("no_such_block", ore(9, 0.0, "rmc_test_g:missing"));
    let log = world::log::Capture::start();
    pack.build();
    assert_warned(&log, &["rmc_test_g:missing", "data/rmc_test_g/worldgen/feature/no_such_block.json"]);
}

// mod-worldgen / 从 jar 读地物和放置 / 旧目录
#[test]
fn old_directory_warns_and_is_ignored() {
    let mark = block("rmc_test_g:marker");
    // 旧目录里的内容本身是对的，放置也引用它：读了的话就会生成 marker
    let pack = Pack::new()
        .file("data/rmc_test_g/worldgen/configured_feature/old.json", r#"{"type": "rmc_test_g:marker", "config": {}}"#)
        .placed("uses_old", json!("rmc_test_g:old"), json!([count(5), in_square(), uniform(-40, -20)]))
        .add_features("add_uses_old", OVERWORLD, "rmc_test_g:uses_old", ORES);
    let log = world::log::Capture::start();
    let t = stone_land(127, &pack);
    assert_warned(&log, &["configured_feature"]);
    assert_eq!(total(&generate(&t, &square(4), 4), mark), 0, "旧目录里的地物不应起作用");
}

// mod-worldgen / 从 jar 读地物和放置 / 放置里直接写地物
#[test]
fn inline_feature_in_placement() {
    let mark = block("rmc_test_g:marker");
    let pack = Pack::new().placed("inline", marker(), json!([count(5), in_square(), uniform(-40, -20)])).add_features("add_inline", OVERWORLD, "rmc_test_g:inline", ORES);
    let cols = generate(&stone_land(127, &pack), &square(2), 2);
    assert!(total(&cols, mark) > 0, "生成的区块里应有 marker");
}

// ---------------- 放置修饰器 ----------------

/// 每个区块里 `marker` 的位置（列内坐标），修饰器是 `placement`，地面 `top`，n×n 个区块。
fn markers(top: i32, n: i32, placement: Value) -> Vec<Vec<IVec3>> {
    let mark = block("rmc_test_g:marker");
    let cols = generate(&stone_land(top, &marker_pack(placement)), &square(n), 4);
    assert_eq!(cols.len(), (n * n) as usize, "生成的区块数");
    cols.values().map(|c| find(c, mark)).collect()
}

/// 「个数和水平分布」「高度范围」共用的 256 个区块。
fn five_per_chunk() -> &'static [Vec<IVec3>] {
    static M: OnceLock<Vec<Vec<IVec3>>> = OnceLock::new();
    M.get_or_init(|| markers(127, 16, json!([count(5), in_square(), uniform(-40, -20)])))
}

// mod-worldgen / 放置修饰器 / 个数和水平分布
#[test]
fn count_and_horizontal_spread() {
    let m = five_per_chunk();
    let most = m.iter().map(Vec::len).max().unwrap();
    assert!(most <= 5, "每个区块的 marker 不多于 5 个，实际有 {most} 个的");
    let sum: usize = m.iter().map(Vec::len).sum();
    assert!((1270..=1280).contains(&sum), "256 个区块的总数应在 1270 到 1280 之间，实际 {sum}");
    let xs: HashSet<i32> = m.iter().flatten().map(|p| p.x).collect();
    let zs: HashSet<i32> = m.iter().flatten().map(|p| p.z).collect();
    assert_eq!((xs.len(), zs.len()), (16, 16), "x、z 方向 16 个位置每个都应出现过");
}

// mod-worldgen / 放置修饰器 / 高度范围
#[test]
fn uniform_height_range() {
    let ys: HashSet<i32> = five_per_chunk().iter().flatten().map(|p| p.y).collect();
    assert!(ys.iter().all(|y| (24..=44).contains(y)), "y 都应在 24 到 44 之间，实际 {ys:?}");
    assert!(ys.contains(&24) && ys.contains(&44), "24 和 44 都应出现过，实际 {ys:?}");
}

// mod-worldgen / 放置修饰器 / 梯形分布
#[test]
fn trapezoid_height_range() {
    let m = markers(127, 32, json!([count(5), in_square(), heights("trapezoid", absolute(-40), absolute(0))]));
    let ys: Vec<i32> = m.iter().flatten().map(|p| p.y).collect();
    assert!(!ys.is_empty(), "应有 marker");
    assert!(ys.iter().all(|y| (24..=64).contains(y)), "y 都应在 24 到 64 之间，实际 {:?} 到 {:?}", ys.iter().min(), ys.iter().max());
    let within = |a: i32, b: i32| ys.iter().filter(|&&y| (a..=b).contains(&y)).count();
    let (mid, edge) = (within(39, 48), within(24, 33));
    assert!(mid >= edge * 2, "中间 10 格的个数应是最边上 10 格的 2 倍以上，实际 {mid} 和 {edge}");
}

// mod-worldgen / 放置修饰器 / 地面不够高时压缩（区块数和个数规格没写，用 256 个区块、每个 5 个）
#[test]
fn low_ground_squeezes_heights() {
    let m = markers(63, 16, json!([count(5), in_square(), uniform(-64, 63)]));
    let ys: Vec<i32> = m.iter().flatten().map(|p| p.y).collect();
    let (lo, hi) = (*ys.iter().min().expect("应有 marker"), *ys.iter().max().unwrap());
    assert!(lo >= 1 && hi <= 63, "y 都应在 1 到 63 之间，实际 {lo} 到 {hi}");
    assert!(hi >= 60, "最高的应在 60 以上，实际 {hi}");
    assert!(lo <= 4, "最低的应在 4 以下，实际 {lo}");
}

// mod-worldgen / 放置修饰器 / 稀有度
#[test]
fn rarity_filter() {
    let m = markers(127, 32, json!([{ "type": "minecraft:rarity_filter", "chance": 4 }, in_square(), uniform(-40, -20)]));
    let n = m.iter().filter(|c| !c.is_empty()).count();
    assert!((200..=312).contains(&n), "1024 个区块里有 marker 的应在 200 到 312 个之间，实际 {n}");
}

// ---------------- 矿石 ----------------

/// 「数量和高度」「只换掉目标方块」共用的 256 个区块（`count` 10）。
fn ore_columns() -> &'static HashMap<Chunk, Arc<Column>> {
    static C: OnceLock<HashMap<Chunk, Arc<Column>>> = OnceLock::new();
    C.get_or_init(|| {
        testgen::install();
        generate(&stone_land(127, &ore_pack(10)), &square(16), 4)
    })
}

// mod-worldgen / 矿石 / 数量和高度
#[test]
fn ore_amount_and_height() {
    let id = block("rmc_test_g:ore");
    let cols = ore_columns();
    assert_eq!(cols.len(), 256);
    let ys: Vec<i32> = cols.values().flat_map(|c| find(c, id)).map(|p| p.y).collect();
    let per = ys.len() as f64 / 256.0;
    assert!((30.0..=90.0).contains(&per), "平均每个区块应有 30 到 90 个 ore，实际 {per}");
    assert!(ys.iter().all(|y| (35..=125).contains(y)), "y 都应在 35 到 125 之间，实际 {:?} 到 {:?}", ys.iter().min(), ys.iter().max());
    let double = total(&generate(&stone_land(127, &ore_pack(20)), &square(16), 4), id) as f64 / ys.len() as f64;
    assert!((1.8..=2.2).contains(&double), "count 改成 20 时总数应是原来的 1.8 到 2.2 倍，实际 {double}");
}

// mod-worldgen / 矿石 / 只换掉目标方块
#[test]
fn ore_replaces_only_targets() {
    let id = block("rmc_test_g:ore");
    let bare = generate(&land(127, STONE, "Cfb", None), &square(16), 4);
    let mut changed = 0;
    for (c, with) in ore_columns() {
        compare(&bare[c], with, |p, a, b| {
            if a != b {
                assert!(a == STONE && b == id, "区块 {c:?} 的 {p} 只能是石头换成 ore，实际 {} 换成 {}", name(a), name(b));
                changed += 1;
            }
        });
    }
    assert!(changed > 0, "应有石头换成了 ore");
}

/// 地面 y = 127 的石头平地，矿的高度到地面为止，中间 8×8 个区块里（ore 的个数, 六个面贴着空气的个数）。
/// 规格没写区块数和个数：生成 10×10 个区块（外面一圈只用来看相邻的格子），每个区块 20 条。
fn exposed(discard: f32) -> (usize, usize) {
    let id = block("rmc_test_g:ore");
    let cols = generate(&stone_land(127, &ore_at(20, discard, uniform(40, 63))), &square(10), 4);
    let (mut all, mut open) = (0, 0);
    for (&(cx, cz), col) in cols.iter().filter(|((x, z), _)| (-4..4).contains(x) && (-4..4).contains(z)) {
        for p in find(col, id) {
            let p = p + IVec3::new(cx * 16, 0, cz * 16);
            all += 1;
            let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
            open += sides.iter().any(|&d| at(&cols, p + d).expect("旁边的区块也生成了") == AIR) as usize;
        }
    }
    (all, open)
}

// mod-worldgen / 矿石 / 露在空气里的丢掉
#[test]
fn ore_discarded_when_exposed() {
    let (all, open) = exposed(1.0);
    assert!(all > 0, "应有 ore");
    assert_eq!(open, 0, "丢弃概率 1 时不应有贴着空气的 ore（一共 {all} 个）");
    let (_, open) = exposed(0.0);
    assert!(open >= 1, "丢弃概率 0 时至少有一个贴着空气");
}

// mod-worldgen / 矿石 / 很深的地底（区块数和个数规格没写，用 16 个区块、每个 10 条）
#[test]
fn ore_goes_very_deep() {
    let id = block("rmc_test_g:ore");
    let ys = |height: Value| -> Vec<i32> {
        let cols = generate(&stone_land(600, &ore_at(10, 0.0, height)), &square(4), 4);
        cols.values().flat_map(|c| find(c, id)).map(|p| p.y).collect()
    };
    let deep = |ys: &[i32]| ys.iter().filter(|y| (100..=400).contains(*y)).count();
    let bottom = ys(heights("uniform", json!({ "above_bottom": 0 }), absolute(15)));
    assert!(deep(&bottom) > 0, "y 100 到 400 之间应有 ore");
    let shallow = ys(uniform(0, 15));
    assert!(!shallow.is_empty(), "高度改成 0 到 15 时，浅处应有 ore");
    assert_eq!(deep(&shallow), 0, "高度改成 0 到 15 时，y 100 到 400 之间不应有 ore");
}

// ---------------- 地物的群系修改器 ----------------

/// `marker` 的文件，每个区块 5 个，不带修改器。
fn plain_marker() -> Pack {
    Pack::new().feature("marker", marker()).placed("marker", json!("rmc_test_g:marker"), json!([count(5), in_square(), uniform(-40, -20)]))
}

/// 在石头平地（y = 127、`Cfb`）生成 16 个区块，数 `marker`。
fn count_markers(pack: &Pack) -> usize {
    let mark = block("rmc_test_g:marker");
    total(&generate(&stone_land(127, pack), &square(4), 4), mark)
}

// mod-worldgen / 地物的群系修改器 / 只加到寒冷带
#[test]
fn added_only_to_cold() {
    let mark = block("rmc_test_g:marker");
    let table = plain_marker().add_features("add_to_snowy", "#c:is_snowy", "rmc_test_g:marker", ORES).build().worldgen;
    let (et, cfb) = (land(127, STONE, "ET", table.clone()), land(127, STONE, "Cfb", table));
    assert_eq!(Band::of(&et.climate(0, 0), 127), Band::Cold, "ET 应是寒冷带");
    assert_ne!(Band::of(&cfb.climate(0, 0), 127), Band::Cold, "Cfb 不应是寒冷带");
    assert!(total(&generate(&et, &square(4), 4), mark) > 0, "ET 的区块里应有 marker");
    assert_eq!(total(&generate(&cfb, &square(4), 4), mark), 0, "Cfb 的区块里不应有 marker");
}

// mod-worldgen / 地物的群系修改器 / 先加后删
#[test]
fn removal_runs_after_all_additions() {
    testgen::install();
    let pack = || {
        plain_marker()
            .file("data/rmc_test_g/tags/worldgen/placed_feature/unwanted.json", r#"{"values": ["rmc_test_g:marker"]}"#)
            .add_features("b_add", OVERWORLD, "rmc_test_g:marker", ORES)
    };
    assert!(count_markers(&pack()) > 0, "没有删的修改器时应有 marker");
    let removed = pack().modifier("a_remove", json!({ "type": "neoforge:remove_features", "biomes": OVERWORLD, "features": "#rmc_test_g:unwanted" }));
    assert_eq!(count_markers(&removed), 0, "文件名排在前面的删除也应在全部添加以后做，不应有 marker");
}

// mod-worldgen / 地物的群系修改器 / 只删指定步骤
#[test]
fn removal_limited_to_steps() {
    testgen::install();
    let with_steps = |file: &str, steps: &str| {
        plain_marker()
            .add_features("add_marker", OVERWORLD, "rmc_test_g:marker", ORES)
            .modifier(file, json!({ "type": "neoforge:remove_features", "biomes": OVERWORLD, "features": "rmc_test_g:marker", "steps": steps }))
    };
    assert!(count_markers(&with_steps("remove_plants_step", PLANTS)) > 0, "删的是别的步骤，marker 应照常生成");
    // 对照：步骤对上就删掉，说明上面那个修改器确实读进去了
    assert_eq!(count_markers(&with_steps("remove_ores_step", ORES)), 0, "步骤对上时应删掉");
}

// mod-worldgen / 地物的群系修改器 / 删掉自带的矿（地面高度和区块数规格没写：127 的平地 64 个区块，另加 700 的高山 16 个）
#[test]
fn removes_builtin_coal() {
    let coal = block("coal_ore");
    let pack = Pack::new().modifier(
        "remove_coal",
        json!({ "type": "neoforge:remove_features", "biomes": OVERWORLD, "features": ["minecraft:ore_coal_lower", "minecraft:ore_coal_upper"] }),
    );
    let table = pack.build().worldgen;
    for (top, n) in [(127, 8), (700, 4)] {
        let before = generate(&land(top, STONE, "Cfb", None), &square(n), 4);
        let after = generate(&land(top, STONE, "Cfb", table.clone()), &square(n), 4);
        assert!(total(&before, coal) > 0, "地面 {top}：不删时应有 coal_ore");
        assert_eq!(total(&after, coal), 0, "地面 {top}：删掉以后不应有 coal_ore");
        for (c, a) in &before {
            compare(a, &after[c], |p, x, y| {
                let ok = if x == coal { y == STONE || name(y).split('_').any(|w| w == "ore") } else { x == y };
                assert!(ok, "地面 {top}，区块 {c:?} 的 {p} 从 {} 变成了 {}", name(x), name(y));
            });
        }
    }
}

// mod-worldgen / 地物的群系修改器 / 群系名对不上气候带
#[test]
fn biome_name_matches_no_band() {
    testgen::install();
    let pack = plain_marker().add_features("add_to_plains", "minecraft:plains", "rmc_test_g:marker", ORES);
    let log = world::log::Capture::start();
    assert_eq!(count_markers(&pack), 0, "一个气候带都没对上，不应生成");
    assert_warned(&log, &["data/rmc_test_g/neoforge/biome_modifier/add_to_plains.json"]);
}

// ---------------- 结果确定 ----------------

// mod-worldgen / 结果确定 / 先后和线程不影响
#[test]
fn order_and_threads_do_not_matter() {
    let (id, pillar) = (block("rmc_test_g:ore"), block("rmc_test_g:pillar"));
    let table = ore_pack(10)
        .feature("pillar", json!({ "type": "rmc_test_g:pillar", "height": 3, "arm": 12 }))
        .placed("pillar", json!("rmc_test_g:pillar"), json!([count(2), in_square()]))
        .add_features("add_pillar", OVERWORLD, "rmc_test_g:pillar", PLANTS)
        .build()
        .worldgen;
    let list = square(8);
    let back: Vec<Chunk> = list.iter().rev().copied().collect();
    // 各建一个地形，免得第二遍用到第一遍留下的缓存
    let one = generate(&land(127, STONE, "Cfb", table.clone()), &list, 1);
    let eight = generate(&land(127, STONE, "Cfb", table), &back, 8);
    assert_eq!((one.len(), eight.len()), (64, 64));
    assert!(total(&one, id) > 0, "应有 ore");
    // 柱顶那一层（y = 130）的横臂有跨过区块边界的，这个场景才有意义
    let crossing = one.iter().any(|(&(cx, cz), col)| {
        (0..16).any(|z| col.get(0, 130, z) == pillar && at(&one, IVec3::new(cx * 16 - 1, 130, cz * 16 + z as i32)) == Some(pillar))
    });
    assert!(crossing, "应有伸过区块边界的 pillar");
    for c in &list {
        assert_same(&one[c], &eight[c], &format!("区块 {c:?}"));
    }
}

// mod-worldgen / 结果确定 / 分次放出地底（地面 y = 300，16 个区块；深处除了矿还有自定义地物 marker）
#[test]
fn unearthing_in_steps_is_the_same() {
    let (id, mark) = (block("rmc_test_g:ore"), block("rmc_test_g:marker"));
    let pack = ore_at(10, 0.0, heights("uniform", json!({ "above_bottom": 0 }), absolute(15)))
        .feature("marker", marker())
        .placed("marker", json!("rmc_test_g:marker"), json!([count(5), in_square(), uniform(-64, 40)]))
        .add_features("add_marker", OVERWORLD, "rmc_test_g:marker", ORES);
    let t = stone_land(300, &pack);
    for c in square(4) {
        let full = column(&t, c);
        let mut steps = (*t.column(c.0, c.1, 0).expect("平地不用下载，应当场生成")).clone();
        for b in [id, mark] {
            let (some, all) = (find(&steps, b).len(), find(&full, b).len());
            assert!(some < all, "区块 {c:?}：先生成时 {} 应还有没放出来的，实际 {some} 个，全放出来 {all} 个", name(b));
        }
        // 地面 y = 300 在第 18 个区段，一共 19 个；7 和 19 互质，乱序走遍每个
        for k in 0..19 {
            t.unearth(&mut steps, c.0, c.1, 1 << ((k * 7 + 5) % 19));
        }
        assert_same(&full, &steps, &format!("区块 {c:?} 一次放出和分次放出"));
    }
}

// mod-worldgen / 结果确定 / 多装一个模组不影响别的地物
#[test]
fn another_feature_leaves_the_rest_alone() {
    let (id, mark) = (block("rmc_test_g:ore"), block("rmc_test_g:marker"));
    let both = ore_pack(10)
        .feature("marker", marker())
        .placed("marker", json!("rmc_test_g:marker"), json!([count(5), in_square(), uniform(-24, 56)]))
        // 文件名排在 add_ore 前面：先登记、先放的也不影响
        .add_features("a_marker", OVERWORLD, "rmc_test_g:marker", ORES);
    let alone = generate(&stone_land(127, &ore_pack(10)), &square(8), 4);
    let more = generate(&stone_land(127, &both), &square(8), 4);
    assert!(total(&alone, id) > 0 && total(&more, mark) > 0, "应有 ore 和 marker");
    for (c, a) in &alone {
        compare(a, &more[c], |p, x, y| {
            assert!(x == y || y == mark, "区块 {c:?} 的 {p} 除了变成 marker 应不变，实际从 {} 变成 {}", name(x), name(y));
        });
    }
}
