//! 场景测试：找结构只算起点的位置和群系，不拼片（openspec 变更 vanilla-structures，
//! specs/vanilla-coded-structures/spec.md 的「找结构不拼片」）。每个测试上方的注释按「能力 / 需求 / 场景名」写。
//!
//! - 对照是拼出来的起点（`structure_starts`、`create_structure`），和被问的不用同一个生成器，免得一边用了另一边留下的结果。
//! - 数据包是 `tests/data/structures-pack`（见里面的 `说明.md`），外加测试自己写进 `rmc-test-` 临时目录的一个包，借用前者的
//!   模板池 `ws:hut` 和群系标签 `#ws:anywhere`（主世界的全部群系）。种子 12345。
//! - 抽第一个不行、第二个行，靠「对照集」看出来：选址、权重都一样，只是每个结构都放得下，它放的就是先抽中的那个。
//! - 要本机的官方 26.3 jar，没有就失败。「和原版找到的一样」不在这里。

use serde_json::{Value, json};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use structure::{ChunkGeneratorStructureState, ChunkPos, Heightmap, StructureData};
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry, Work};
use world::terrain_gen::Terrain;

type At = (i32, i32);

const SEED: i64 = 12345;

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

// ---------------- 生成器 ----------------

/// 预设 `minecraft:normal`，带 `tests/data/structures-pack` 和测试自己的包，不放群系的地物。每次都是新的，什么都没算过。
fn build(extra: &Temp) -> Terrain {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    stem.settings["features"] = json!(false);
    let settings = stem.settings.clone();
    let generated = Generated::default();
    let packs = [Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-pack"), extra.0.clone()];
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs.map(world::PackAt::Path),
    };
    r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

fn data_of(t: &Terrain) -> &StructureData {
    t.structure_data().expect("带测试数据包的生成器应当有结构数据")
}

/// 一片正方形的区块，先 z 后 x。
fn area(r: Range<i32>) -> Vec<At> {
    r.clone().flat_map(|z| r.clone().map(move |x| (x, z))).collect()
}

/// 八个线程分着算，结果的次序同 `list`。
fn spread<R: Send>(list: &[At], f: impl Fn(At) -> R + Sync) -> Vec<R> {
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = list.chunks(list.len().div_ceil(8).max(1)).map(|part| s.spawn(move || part.iter().map(|&c| f(c)).collect::<Vec<R>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// 每个区块拼出来的起点各是什么结构。
fn assembled(t: &Terrain, list: &[At]) -> Vec<Vec<Arc<str>>> {
    spread(list, |(cx, cz)| t.structure_starts(cx, cz).iter().map(|s| s.structure.clone()).collect())
}

fn asked(t: &Terrain, list: &[At]) -> Vec<Vec<Arc<str>>> {
    spread(list, |(cx, cz)| t.structure_ids(cx, cz))
}

fn has(ids: &[Arc<str>], id: &str) -> bool {
    ids.iter().any(|i| &**i == id)
}

/// 生成器留着的、按片存的起点。
fn regions(t: &Terrain) -> Work {
    t.work().into_iter().find(|w| w.name == "structure_regions").expect("带结构的生成器要报 structure_regions")
}

/// 结构看到的假地形：平地，沙漠和平原每 16 格一块交错。只比选址和群系，用不着真的地形。
struct Checker;
static CHECKER: Checker = Checker;

impl structure::Terrain for Checker {
    fn first_free_height(&self, _: i32, _: i32, _: Heightmap) -> i32 {
        64
    }
    fn min_y(&self) -> i32 {
        -64
    }
    fn height(&self) -> i32 {
        384
    }
    fn sea_level(&self) -> i32 {
        63
    }
    fn biome(&self, quart_x: i32, _: i32, quart_z: i32) -> &str {
        // 一个区块一种，分界正好过区块的角：起始片绕着角转，转到哪边决定了中心在哪种群系里
        if ((quart_x >> 2) + (quart_z >> 2)) & 1 == 0 { "minecraft:desert" } else { "minecraft:plains" }
    }
}

// ---------------- 数据包 ----------------

/// `rmc-test-` 开头的临时目录，丢掉时删。生成器还在用就不能丢。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Temp {
    fn new(name: &str) -> Self {
        let t = Temp(std::env::temp_dir().join(format!("rmc-test-structure-search-{name}-{}", std::process::id())));
        t.json("pack.mcmeta", json!({ "pack": { "description": "rmc-test", "min_format": 121, "max_format": 121 } }));
        t
    }

    fn json(&self, path: &str, v: Value) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, v.to_string()).unwrap();
    }

    /// 拼图式结构 `rmc:<name>`，起始池 `ws:hut`。
    fn structure(&self, name: &str, biomes: &str, size: i32) {
        self.json(
            &format!("data/rmc/worldgen/structure/{name}.json"),
            json!({
                "type": "minecraft:jigsaw", "biomes": biomes, "spawn_overrides": {}, "step": "surface_structures", "terrain_adaptation": "none",
                "start_pool": "ws:hut", "size": size, "start_height": { "absolute": 0 }, "project_start_to_heightmap": "WORLD_SURFACE_WG",
                "use_expansion_hack": false, "max_distance_from_center": 80
            }),
        );
    }

    /// 结构集 `rmc:<name>`，里面的结构权重都是 1。
    fn set(&self, name: &str, structures: &[&str], spacing: i32, separation: i32) {
        let list: Vec<Value> = structures.iter().map(|s| json!({ "structure": format!("rmc:{s}"), "weight": 1 })).collect();
        let placement = json!({ "type": "minecraft:random_spread", "spacing": spacing, "separation": separation, "salt": 20261231, "spread_type": "linear" });
        self.json(&format!("data/rmc/worldgen/structure_set/{name}.json"), json!({ "structures": list, "placement": placement }));
    }
}

/// 结构集 `rmc:pair`（只在沙漠的 `rmc:fussy`、哪儿都行的 `rmc:easy`）和它的对照集 `rmc:pair_open`（两个都哪儿都行）。
fn pair_pack(name: &str) -> Temp {
    let t = Temp::new(name);
    t.structure("fussy", "minecraft:desert", 1);
    for s in ["easy", "fussy_open", "easy_open"] {
        t.structure(s, "#ws:anywhere", 1);
    }
    t.set("pair", &["fussy", "easy"], 4, 2);
    t.set("pair_open", &["fussy_open", "easy_open"], 4, 2);
    t
}

// ---------------- 场景 ----------------

// vanilla-coded-structures / 找结构不拼片 / 和拼出来的一样
#[test]
fn ids_match_assembled_starts() {
    let pack = pair_pack("match");
    let (searched, made) = (build(&pack), build(&pack));
    let data = data_of(&made);
    let sets = made.structure_sets();
    for s in ["ws:desert_only", "ws:twice_a", "ws:twice_b", "rmc:pair", "rmc:pair_open"] {
        assert!(sets.iter().any(|e| e == s), "前提：结构集 {s} 启用了，实际启用 {sets:?}");
    }

    let list = area(0..64);
    let want = assembled(&made, &list);
    // 前提：规格点名的几种情况这一片里都有
    let total: usize = want.iter().map(Vec::len).sum();
    assert!(total >= 5, "前提：起点不少于 5 个，实际 {total} 个");
    let state = ChunkGeneratorStructureState::new(data, &CHECKER, SEED); // 这里只问选址，和地形无关
    let wrong_biome = list.iter().zip(&want).filter(|((x, z), ids)| state.is_structure_chunk("ws:desert_only", ChunkPos::new(*x, *z)) && !has(ids, "ws:desert_only")).count();
    assert!(wrong_biome > 0, "前提：有 ws:desert_only 选中、群系不对的区块");
    let second = want.iter().filter(|ids| has(ids, "rmc:fussy_open") && has(ids, "rmc:easy")).count();
    assert!(second > 0, "前提：有先抽中 rmc:fussy、不行，再抽 rmc:easy 的区块");
    assert!(want.iter().any(|ids| has(ids, "ws:twice")), "前提：有两个结构集都放 ws:twice 的区块");

    let got = asked(&searched, &list);
    let mut enabled: Vec<&str> = sets.iter().flat_map(|s| data.structure_set(s).expect("启用的结构集都在结构数据里").structures.iter().map(|(id, _)| &**id)).collect();
    enabled.sort_unstable();
    enabled.dedup();
    for ((c, got), want) in list.iter().zip(&got).zip(&want) {
        for id in &enabled {
            assert_eq!(has(got, id), has(want, id), "区块 {c:?} 有没有 {id} 的起点：左边是问的，右边是拼出来的");
        }
        assert_eq!(got, want, "区块 {c:?} 的起点（含次序和个数）：左边是问的，右边是拼出来的");
    }
}

// vanilla-coded-structures / 找结构不拼片 / 和拼出来的一样
// 上一个测试的补充：真的地形里群系的分界少，这里每个区块的角上都是分界，起始片的转向算错一点就会不一样。
#[test]
fn set_pick_matches_assembled_start() {
    let pack = pair_pack("pick");
    let t = build(&pack);
    let data = data_of(&t);
    let state = ChunkGeneratorStructureState::new(data, &CHECKER, SEED);
    let list = area(-32..32);
    let made = |set: &str, (x, z): At| state.create_structure(set, ChunkPos::new(x, z)).map(|(id, _)| id);

    let chosen: Vec<At> = list.iter().copied().filter(|&(x, z)| state.is_structure_chunk("rmc:pair", ChunkPos::new(x, z))).collect();
    let count = |first: &str, then: &str| chosen.iter().filter(|&&c| made("rmc:pair_open", c).as_deref() == Some(first) && made("rmc:pair", c).as_deref() == Some(then)).count();
    assert!(count("rmc:fussy_open", "rmc:easy") > 0, "前提：有第一个不行、第二个行的");
    assert!(count("rmc:fussy_open", "rmc:fussy") > 0, "前提：有第一个就行的");
    let desert: Vec<bool> = list.iter().filter(|&&(x, z)| state.is_structure_chunk("ws:desert_only", ChunkPos::new(x, z))).map(|&c| made("ws:desert_only", c).is_some()).collect();
    assert!(desert.contains(&true) && desert.contains(&false), "前提：ws:desert_only 选中的区块里，群系对的和不对的都有");

    for set in t.structure_sets().iter() {
        for &(x, z) in &list {
            assert_eq!(state.structure_at(set, ChunkPos::new(x, z)), made(set, (x, z)), "结构集 {set}、区块 ({x}, {z})：左边是问的，右边是拼出来的");
        }
    }
}

// vanilla-coded-structures / 找结构不拼片 / 深度 0 的没有
#[test]
fn zero_size_is_not_found() {
    let pack = Temp::new("zero");
    // 每个 size 0 的都有一个只差 size 的对照，证明选址和群系都对；pair 里先抽中 size 0 的要接着抽下一个
    for (name, size) in [("zero", 0), ("one", 1), ("pair_zero", 0), ("pair_next", 1), ("open_zero", 1), ("open_next", 1)] {
        pack.structure(name, "#ws:anywhere", size);
    }
    pack.set("zero", &["zero"], 8, 4);
    pack.set("one", &["one"], 8, 4);
    pack.set("pair", &["pair_zero", "pair_next"], 8, 4);
    pack.set("pair_open", &["open_zero", "open_next"], 8, 4);

    let (searched, made) = (build(&pack), build(&pack));
    assert!(data_of(&searched).structure("rmc:zero").is_some(), "前提：size 0 的结构读得进来");
    assert!(searched.structure_sets().iter().any(|s| s == "rmc:zero"), "前提：结构集 rmc:zero 启用了");

    let list = area(0..32);
    let want = assembled(&made, &list);
    let state = ChunkGeneratorStructureState::new(data_of(&made), &CHECKER, SEED);
    let chosen: Vec<&Vec<Arc<str>>> = list.iter().zip(&want).filter(|((x, z), _)| state.is_structure_chunk("rmc:zero", ChunkPos::new(*x, *z))).map(|(_, ids)| ids).collect();
    assert_eq!(chosen.len(), 16, "前提：32×32 个区块里每 8×8 选中一个");
    assert!(chosen.iter().all(|ids| has(ids, "rmc:one")), "前提：选中的区块群系都对，size 1 的对照都有起点");
    assert!(chosen.iter().any(|ids| has(ids, "rmc:open_zero")), "前提：有先抽中 size 0 那个的区块");
    assert!(want.iter().all(|ids| !has(ids, "rmc:zero") && !has(ids, "rmc:pair_zero")), "直接算起点，size 0 的也没有");
    assert!(chosen.iter().all(|ids| has(ids, "rmc:pair_next")), "直接算起点，先抽中 size 0 的接着抽下一个");

    for ((c, got), want) in list.iter().zip(asked(&searched, &list)).zip(&want) {
        assert_eq!(&got, want, "区块 {c:?} 的起点：左边是问的，右边是拼出来的");
    }
    let locate = |id: &str| searched.generator().locate_structure(&[id], [0, 64, 0], 10).map(|(id, _)| id);
    assert_eq!(locate("rmc:one").as_deref(), Some("rmc:one"), "前提：同样选址的对照找得到");
    assert_eq!(locate("rmc:zero"), None, "size 0 的找不到");
    assert_eq!(locate("rmc:pair_zero"), None, "size 0 的找不到，抽中它的地方放的是别的");
    assert_eq!(locate("rmc:pair_next").as_deref(), Some("rmc:pair_next"));
}

// vanilla-coded-structures / 找结构不拼片 / 找的时候不建起点
// 超过 2 秒的预算（单独跑 2.3 秒）：要证明 20 圈以内真的没有，得把 84×84 个区块的起点都拼一遍。
#[test]
fn search_builds_no_starts() {
    /// 找几圈；一圈是一个 `SPACING`。
    const RINGS: i32 = 20;
    const SPACING: i32 = 2;
    let pack = Temp::new("lazy");
    pack.structure("far", "minecraft:mushroom_fields", 1);
    pack.set("far", &["far"], SPACING, 1);

    // 前提：20 圈以内选中的区块很多，一个起点都没有。用另一个生成器拼出来看，不碰要查的那个
    let made = build(&pack);
    assert!(made.structure_sets().iter().any(|s| s == "rmc:far"), "前提：结构集 rmc:far 启用了");
    let state = ChunkGeneratorStructureState::new(data_of(&made), &CHECKER, SEED);
    let reach = (RINGS + 1) * SPACING;
    let list = area(-reach..reach);
    let chosen = list.iter().filter(|(x, z)| state.is_structure_chunk("rmc:far", ChunkPos::new(*x, *z))).count();
    assert!(chosen >= 1000, "前提：20 圈以内选中的区块不少于 1000 个，实际 {chosen} 个");
    assert!(assembled(&made, &list).iter().all(|ids| !has(ids, "rmc:far")), "前提：20 圈以内没有 rmc:far 的起点（换种子或群系）");

    let t = build(&pack);
    let empty = |when: &str| {
        let w = regions(&t);
        assert_eq!((w.made, w.held), (0, 0), "{when}，structure_regions 里应当一片都没有、也没算过：{w:?}");
    };
    empty("刚建好");
    assert_eq!(t.generator().locate_structure(&["rmc:far"], [0, 64, 0], RINGS), None);
    empty("找了一个没有的结构以后");
    // 需求的正文说的是「找」，不分找没找到
    assert!(t.generator().locate_structure(&["ws:thin"], [0, 64, 0], RINGS).is_some(), "前提：附近有 ws:thin");
    empty("找到一个结构以后");

    // 真的建起点会记进这份缓存，上面查的空才有意义
    t.structure_starts(0, 0);
    let w = regions(&t);
    assert!(w.made > 0 && w.held > 0, "直接算起点应当记进 structure_regions：{w:?}");
}
