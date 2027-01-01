//! 写死的结构（沉船、埋藏的宝藏）和原版 26.3 真跑出来的结果比（openspec 变更 vanilla-structures，
//! specs/vanilla-coded-structures/spec.md，design.md D2～D4）。
//!
//! - 对照数据在 `tests/data/structures-vanilla/`，是 `tools/结构导出/Structures.java` 导出的（格式见那里的 `说明.md`）。
//! - 导出时开着 `villages`、`abandoned_camp`、`ancient_cities`、`shipwrecks`、`buried_treasures` 五个结构集。引擎这边
//!   把装了 `vanilla_extra` 的登记处复制一份，用 `enable_structure_set` 点名这五个（`vanilla_extra` 现在自己只启用村庄），
//!   结构集的内容从官方 jar 里读，不在仓库里放官方文件。预设 `minecraft:normal`、种子 12345、`"features": false`、不装包。
//! - 原版对照的是"起点区块最先装饰"。`around` 里有两种结果的格子（只有 `-9,35` 那条船跨区块的含水），数据里的次序是
//!   先装饰这个区块的在前、后装饰它的在后：起点区块取前一个，别的区块取后一个。
//! - 找到的起点只比结构、起点区块和包围盒的 x、z：引擎的起点包围盒停在 y 90（design.md D2），原版导出的是装饰以后的。
//! - 要本机的官方 26.3 jar，没有就失败。

use crate::jar_villages::{Chunk, Engine, Tally, int, parse_blocks, pos3, rows, to_engine};
use crate::vanilla_extra::setup;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use world::generated::Generated;
use world::generator::{GeneratorContext, installed};
use world::terrain_gen::Terrain;
use world::{BlockId, Identifier};

const SEED: i64 = 12345;
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
/// 导出时开着的结构集。
const SETS: [&str; 5] = ["minecraft:villages", "minecraft:abandoned_camp", "minecraft:ancient_cities", "minecraft:shipwrecks", "minecraft:buried_treasures"];
/// 原版自己和装饰先后有关的格子有几个（从导出数据里数出来的）。
const UNSURE: usize = 7;

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 开着导出时那五个结构集的原版地形；每调一次是一个新的生成器。
fn build() -> Terrain {
    setup();
    let mut r = (*installed()).clone();
    for s in SETS {
        r.enable_structure_set(Identifier::parse(s).expect("结构集的名字不对"));
    }
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    stem.settings["features"] = json!(false);
    let settings = stem.settings.clone();
    let generated = Generated::default();
    let ctx =
        GeneratorContext { seed: SEED, settings: &settings, dimension: &p.overworld.dimension, jar: Some(&JAR), bare: &[], generated: &generated, table: None, biome_tags: &r.biome_tags, packs: &[] };
    let t = r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    for s in SETS {
        assert!(t.structure_sets().iter().any(|x| x == s), "前提：启用了 {s}，实际 {:?}", t.structure_sets());
    }
    t
}

static SHARED: LazyLock<Terrain> = LazyLock::new(build);

pub(crate) fn exported(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-vanilla").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不了对照数据 {}：{e}", path.display()))
}

pub(crate) static CHUNKS: LazyLock<Vec<Chunk>> = LazyLock::new(|| parse_blocks(&exported("blocks.txt")));

/// `starts.txt` 里的一个起点。
#[derive(Debug)]
struct Start {
    id: String,
    chunk: (i32, i32),
    /// 装饰完以后的包围盒：minX, minY, minZ, maxX, maxY, maxZ。
    bounds: [i32; 6],
}

impl Start {
    /// `loot.txt`、`blocks.txt` 里指这个结构的名字。
    fn name(&self) -> String {
        format!("{}@{},{}", self.id, self.chunk.0, self.chunk.1)
    }

    /// 包围盒盖到的区块。
    fn chunks(&self) -> BTreeSet<(i32, i32)> {
        let [x0, _, z0, x1, _, z1] = self.bounds;
        (x0 >> 4..=x1 >> 4).flat_map(|x| (z0 >> 4..=z1 >> 4).map(move |z| (x, z))).collect()
    }

    /// 导出的它的区块。
    fn exported_chunks(&self) -> Vec<&'static Chunk> {
        let head = format!("{}：", self.name());
        CHUNKS.iter().filter(|c| c.why.starts_with(&head)).collect()
    }
}

/// `starts.txt` 里的沉船和埋藏的宝藏。
fn starts(ids: &[&str]) -> Vec<Start> {
    let text = exported("starts.txt");
    let mut out = Vec::new();
    for l in rows(&text).filter(|l| l.starts_with('@')) {
        let t: Vec<&str> = l[1..].split('|').collect();
        if !ids.contains(&t[0]) {
            continue;
        }
        let (x, z) = t[1].split_once(',').expect("对照数据：起点区块不对");
        let b: Vec<i32> = t[2].split(',').map(int).collect();
        out.push(Start { id: t[0].to_owned(), chunk: (int(x), int(z)), bounds: b.try_into().expect("对照数据：包围盒不是 6 个数") });
    }
    out
}

const OCEAN: &str = "minecraft:shipwreck";
const BEACHED: &str = "minecraft:shipwreck_beached";
const TREASURE: &str = "minecraft:buried_treasure";

/// 导出的沉船，海里的和搁浅的各至少 3 条，每条导出的区块就是它包围盒盖到的。
fn ships() -> Vec<Start> {
    let out = starts(&[OCEAN, BEACHED]);
    for id in [OCEAN, BEACHED] {
        let n = out.iter().filter(|s| s.id == id).count();
        assert!(n >= 3, "前提：数据里至少 3 条 {id}，实际 {n}");
    }
    for s in &out {
        let got: BTreeSet<_> = s.exported_chunks().iter().map(|c| (c.cx, c.cz)).collect();
        assert_eq!(got, s.chunks(), "前提：{} 盖到的区块都导出了", s.name());
    }
    out
}

/// 原版"起点区块最先装饰"时 `(i, y)` 这一格在 palette 里的下标。
fn wanted(c: &Chunk, start: (i32, i32), i: usize, y: i32) -> (u16, &'static str) {
    let (v, kind) = c.want(i, y);
    assert!((1..=2).contains(&v.len()), "前提：一格最多两种结果：{}", c.at(i, y));
    let k = if (c.cx, c.cz) == start { 0 } else { v.len() - 1 };
    (v[k], kind)
}

/// 引擎的一个区块每一格和导出的比。
fn compare(c: &Chunk, start: (i32, i32), e: &Engine, tally: &mut Tally) {
    let ids: Vec<Option<BlockId>> = c.palette.iter().map(|n| to_engine(n)).collect();
    for i in 0..256 {
        for y in MIN_Y..=MAX_Y {
            let (w, kind) = wanted(c, start, i, y);
            let got = e.with(i, y);
            match ids[w as usize] {
                None => tally.add("引擎没有的方块", format!("{} {}", c.at(i, y), c.palette[w as usize])),
                Some(id) if id != got => tally.add(kind, format!("{} 原版 {}，引擎 {got:?}（应是 {id:?}）", c.at(i, y), c.palette[w as usize])),
                Some(_) => {}
            }
        }
    }
}

/// 一个带战利品表的容器：位置、表、`LootTableSeed`。
type Loot = ([i32; 3], String, i64);

fn full(table: &str) -> String {
    if table.contains(':') { table.to_owned() } else { format!("minecraft:{table}") }
}

pub(crate) fn engine_loot(e: &Engine) -> Vec<Loot> {
    let mut out: Vec<Loot> = e
        .entities
        .iter()
        .filter_map(|b| {
            let table = b.nbt.get("LootTable").and_then(|t| t.as_str())?;
            Some((b.pos, full(table), b.loot_seed.unwrap_or_else(|| panic!("{:?} 有战利品表却没有种子", b.pos))))
        })
        .collect();
    out.sort();
    out
}

/// `loot.txt` 里名字是这些结构的容器，按 (结构, 区块) 归好。
pub(crate) fn vanilla_loot(names: &[String]) -> BTreeMap<(String, (i32, i32)), Vec<Loot>> {
    let text = exported("loot.txt");
    let mut out: BTreeMap<(String, (i32, i32)), Vec<Loot>> = BTreeMap::new();
    for l in rows(&text) {
        let t: Vec<&str> = l.split(' ').collect();
        if !names.iter().any(|n| n == t[0]) {
            continue;
        }
        assert_eq!(t.len(), 10, "前提：每个容器只有一个种子：{l}");
        let seed = t[9].parse().unwrap_or_else(|_| panic!("对照数据：看不懂 {l}"));
        out.entry((t[0].to_owned(), (int(t[1]), int(t[2])))).or_default().push((pos3(&t[3..]), full(t[7]), seed));
    }
    out.values_mut().for_each(|v| v.sort());
    out
}

/// 能力 vanilla-coded-structures / 沉船 / 方块和原版一样
#[test]
fn jar_shipwreck_blocks_match_vanilla() {
    let ships = ships();
    let unsure: usize = ships.iter().flat_map(Start::exported_chunks).map(|c| c.around.values().filter(|v| v.len() > 1).count()).sum();
    assert_eq!(unsure, UNSURE, "前提：和装饰先后有关的格子数");
    let mut tally = Tally::default();
    for s in &ships {
        let chunks = s.exported_chunks();
        assert!(chunks.iter().any(|c| c.cells.get("placed").is_some_and(|p| !p.is_empty())), "前提：{} 写了方块", s.name());
        for c in chunks {
            compare(c, s.chunk, &Engine::make(&SHARED, c.cx, c.cz), &mut tally);
        }
    }
    tally.check("沉船盖到的区块");
}

/// 能力 vanilla-coded-structures / 沉船 / 箱子和原版一样
#[test]
fn jar_shipwreck_chests_match_vanilla() {
    let ships = ships();
    let names: Vec<String> = ships.iter().map(Start::name).collect();
    let vanilla = vanilla_loot(&names);
    for n in &names {
        assert!(vanilla.keys().any(|k| &k.0 == n), "前提：{n} 有箱子");
    }
    for table in ["map", "treasure", "supply"] {
        let table = format!("minecraft:chests/shipwreck_{table}");
        assert!(vanilla.values().flatten().any(|l| l.1 == table), "前提：有 {table} 的箱子");
    }
    for s in &ships {
        for c in s.chunks() {
            let e = Engine::make(&SHARED, c.0, c.1);
            let want = vanilla.get(&(s.name(), c)).cloned().unwrap_or_default();
            assert_eq!(engine_loot(&e), want, "{} 区块 {c:?} 的箱子（位置、战利品表、种子）", s.name());
        }
    }
}

/// 一个区块的结构差别和方块实体数据，方便比两次。
fn baked(t: &Terrain, (cx, cz): (i32, i32)) -> (BTreeMap<u32, BlockId>, Vec<([i32; 3], String, Option<i64>)>) {
    let e = Engine::make(t, cx, cz);
    let mut entities: Vec<_> = e.entities.iter().map(|b| (b.pos, format!("{:?}", b.nbt.iter().collect::<BTreeMap<_, _>>()), b.loot_seed)).collect();
    entities.sort();
    (e.diff.into_iter().collect(), entities)
}

/// 能力 vanilla-coded-structures / 沉船 / 和先后无关
#[test]
fn jar_shipwreck_does_not_depend_on_order() {
    let ships = ships();
    for s in &ships {
        assert!(s.chunks().len() >= 2, "前提：{} 跨两个以上区块", s.name());
    }
    // 起点区块最先、从里往外
    let outward = |s: &Start| {
        let mut l: Vec<(i32, i32)> = s.chunks().into_iter().collect();
        l.sort_by_key(|c| (c.0 - s.chunk.0).abs().max((c.1 - s.chunk.1).abs()));
        assert_eq!(l[0], s.chunk, "前提：起点区块在最前面");
        l
    };
    let first = build();
    let one: HashMap<(i32, i32), _> = ships.iter().flat_map(&outward).map(|c| (c, baked(&first, c))).collect();
    for s in &ships {
        assert!(outward(s).iter().all(|c| !one[c].0.is_empty()), "前提：{} 的每个区块都有船的方块", s.name());
    }
    // 另一个新的生成器：倒过来（起点最后），几个线程一起要
    let second = build();
    let mut back: Vec<(i32, i32)> = ships.iter().flat_map(&outward).collect();
    back.reverse();
    let two: HashMap<(i32, i32), _> = std::thread::scope(|scope| {
        let (second, back) = (&second, &back);
        let workers: Vec<_> = (0..4).map(|k| scope.spawn(move || back.iter().skip(k).step_by(4).map(|&c| (c, baked(second, c))).collect::<Vec<_>>())).collect();
        workers.into_iter().flat_map(|w| w.join().expect("生成线程出错")).collect()
    });
    assert_eq!(two.len(), one.len(), "前提：两次要的是同一批区块");
    for (c, a) in &one {
        let b = &two[c];
        assert!(a.0 == b.0, "区块 {c:?} 的方块两次不一样");
        assert_eq!(a.1, b.1, "区块 {c:?} 的方块实体两次不一样");
    }
}

/// 能力 vanilla-coded-structures / 埋藏的宝藏 / 和原版一样
#[test]
fn jar_buried_treasure_matches_vanilla() {
    let text = exported("treasure.txt");
    let mut lines = rows(&text);
    let mut n = 0;
    let mut tally = Tally::default();
    let found = starts(&[TREASURE]);
    while let Some(head) = lines.next() {
        let (id, chunk) = head.strip_prefix('@').and_then(|h| h.split_once('|')).unwrap_or_else(|| panic!("对照数据：看不懂 {head}"));
        assert_eq!(id, TREASURE);
        let (x, z) = chunk.split_once(',').expect("对照数据：起点区块不对");
        let chunk = (int(x), int(z));
        let l = lines.next().expect("对照数据：没有箱子那一行");
        let t: Vec<&str> = l.split(' ').collect();
        assert!(t.len() == 7 && t[0] == "chest", "对照数据：看不懂 {l}");
        let pos = pos3(&t[1..]);
        let (facing, table) = (t[4], full(t[5]));
        let seed: i64 = t[6].parse().unwrap_or_else(|_| panic!("对照数据：看不懂 {l}"));
        let cube: Vec<([i32; 3], &str)> = (0..27)
            .map(|_| {
                let l = lines.next().expect("对照数据：3×3×3 不够 27 行");
                let t: Vec<&str> = l.splitn(4, ' ').collect();
                (pos3(&t), t[3])
            })
            .collect();
        assert_eq!(cube[13].0, pos, "前提：中间一格是箱子");
        assert!(cube[13].1.starts_with("minecraft:chest[") && cube[13].1.contains(&format!("facing={facing}")), "前提：中间一格是朝 {facing} 的箱子：{}", cube[13].1);
        assert_eq!((pos[0], pos[2]), (chunk.0 * 16 + 9, chunk.1 * 16 + 9), "前提：箱子在区块的 (9, 9)");

        let e = Engine::make(&SHARED, chunk.0, chunk.1);
        let name = format!("{TREASURE}@{},{}", chunk.0, chunk.1);
        assert_eq!(engine_loot(&e), [(pos, table, seed)], "{name} 的箱子（位置、战利品表、种子）");
        // 朝向在状态名里：3×3×3 的中间一格
        for ([x, y, z], state) in cube {
            assert_eq!((x >> 4, z >> 4), chunk, "前提：3×3×3 在同一个区块里");
            let got = e.with(((z & 15) * 16 + (x & 15)) as usize, y);
            if to_engine(state) != Some(got) {
                tally.add("箱子周围 3×3×3 不一样", format!("({x}, {y}, {z}) 原版 {state}，引擎 {got:?}"));
            }
        }
        // 整个区块：别的地方也没有多动
        let c = found.iter().find(|s| s.chunk == chunk).unwrap_or_else(|| panic!("前提：starts.txt 里有 {name}")).exported_chunks();
        assert_eq!(c.len(), 1, "前提：{name} 导出了一个区块");
        compare(c[0], chunk, &e, &mut tally);
        n += 1;
    }
    assert!(n >= 6, "前提：至少 6 处宝藏，实际 {n}");
    tally.check("埋藏的宝藏");
}

/// 起点和原版一样：结构、起点区块、包围盒的 x、z。
#[test]
fn jar_coded_starts_match_vanilla() {
    let mut all = ships();
    let treasures = starts(&[TREASURE]);
    assert!(treasures.len() >= 6, "前提：至少 6 处宝藏");
    all.extend(treasures);
    for s in all {
        let got: Vec<_> = SHARED
            .structure_starts(s.chunk.0, s.chunk.1)
            .iter()
            .filter(|g| [OCEAN, BEACHED, TREASURE].iter().any(|id| g.structure.to_string() == *id))
            .map(|g| {
                let b = &g.bounding_box;
                (g.structure.to_string(), (g.chunk.x, g.chunk.z), [b.min.x, b.min.z, b.max.x, b.max.z])
            })
            .collect();
        let [x0, _, z0, x1, _, z1] = s.bounds;
        assert_eq!(got, [(s.id.clone(), s.chunk, [x0, z0, x1, z1])], "{} 的起点", s.name());
    }
}

/// 能力 vanilla-coded-structures / 找结构不拼片 / 和原版找到的一样
#[test]
fn jar_locate_matches_vanilla() {
    let text = exported("locate.txt");
    let villages: Vec<String> = ["desert", "plains", "savanna", "snowy", "taiga"].iter().map(|t| format!("minecraft:village_{t}")).collect();
    let villages: Vec<&str> = villages.iter().map(String::as_str).collect();
    let mut seen: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut wrong = Vec::new();
    for l in rows(&text) {
        let t: Vec<&str> = l.split(' ').collect();
        let from = pos3(&t);
        let ids: &[&str] = match t[3] {
            "#minecraft:village" => &villages,
            "minecraft:ancient_city" => &["minecraft:ancient_city"],
            "#minecraft:shipwreck" => &[OCEAN, BEACHED],
            "minecraft:buried_treasure" => &[TREASURE],
            other => panic!("对照数据：不认识要找的 {other}"),
        };
        let want = (t[4] != "-").then(|| {
            assert_eq!(t.len(), 8, "对照数据：看不懂 {l}");
            (t[4].to_owned(), pos3(&t[5..]))
        });
        let e = seen.entry(t[3]).or_default();
        e.0 += 1;
        e.1 += usize::from(want.is_some());
        let got = SHARED.generator().locate_structure(ids, from, 100);
        if got != want {
            wrong.push(format!("从 {from:?} 找 {}：原版 {want:?}，引擎 {got:?}", t[3]));
        }
    }
    assert_eq!(seen.len(), 4, "前提：找四样");
    for (what, (n, found)) in &seen {
        assert!(*n == 8 && *found > 0, "前提：{what} 从 8 个位置找，至少一处找得到（{n}、{found}）");
    }
    assert!(wrong.is_empty(), "和原版找到的不一样：\n{}", wrong.join("\n"));
}
