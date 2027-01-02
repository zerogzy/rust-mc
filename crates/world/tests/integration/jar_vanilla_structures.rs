//! 和原版 26.3 真跑出来的结果比：测试数据包（`tests/data/structures-pack/`）里的拼图式结构接进原版世界生成
//! （openspec 变更 terrain-structures）。
//!
//! - 对照数据在 `tests/data/structures-vanilla/`，是 `tools/结构导出/Terrain.java` 把同一个数据包放进原版的世界生成里
//!   跑出来的（种子 12345，底层取法的 `minecraft:overworld`；格式和重新导出的命令见那里的 `说明.md`）。
//! - 引擎这边照 `../scenario/vanilla_structures.rs` 的办法建地形：预设 `minecraft:normal`、同一个数据包、同一个种子；
//!   "游戏里第一次生成的列" = 没结构的列（`column`）套上差别（`structures`）。
//! - 逐格比，不一样的格子**按类别统计**，打出每类的格数和前几个例子。已知的类别各有一个应有的格数；归不进已知类别的要是 0。
//! - 要本机的官方 26.3 jar，没有就失败。

use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use structure::{PoolElementStructurePiece, StructureStart};
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry};
use world::height::cell;
use world::terrain_gen::Terrain;
use world::vanilla::block_for;
use world::{BlockId, Column, reg};

const SEED: i64 = 12345;
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
/// 一列多少格。
const ROWS: usize = (MAX_Y - MIN_Y + 1) as usize;

// ---------------- 不一样的格子归到哪一类 ----------------

/// 原版写的是引擎没有的方块（`ws:odd` 里的下界岩、荧石、石英块），引擎不写、留着底下的地形，底下的地形和原版的一样。
/// 不算缺陷（规格「引擎没有的方块」）。
const NO_SUCH_BLOCK: &str = "引擎没有的方块（引擎留着地形）";
/// 只差 `waterlogged`：原版在水里放可以含水的方块会含水，引擎不做（design.md D4）。
const WATERLOGGED: &str = "含水";
/// 结构改过的地形里，两边都是实心方块但种类不同（草方块、泥土、石头这些）：地表规则。
const SURFACE: &str = "地表规则（都是实心，方块不同）";
/// 结构改过的地形里，一边是实心一边不是：Beardifier 的密度。
const DENSITY: &str = "Beardifier 密度（一边实心一边不是）";
/// 结构改过的地形里，两边都不是实心但不同（空气和水）。
const FLUID: &str = "流体（空气和水不同）";
/// 这一格原版和引擎都没被结构动过，没有结构时就不一样。
const PLAIN: &str = "没有结构时的地形就不一样";

// 下面三类归不进已知类别，有就是缺陷。
const WRONG_BLOCK: &str = "结构的方块不一样";
const NO_SUCH_BLOCK_AND_TERRAIN: &str = "引擎没有的方块，底下的地形也不一样";
const WRONG_ENTITY: &str = "实体不一样";

// 完整装饰那份的类别。
const SAME_AS_BARE: &str = "不放地物时就不一样";
const ONLY_VANILLA: &str = "原版放了地物、引擎没放";
const ONLY_ENGINE: &str = "引擎放了地物、原版这个区块自己的地物没放到这一格";
const BOTH_DIFFER: &str = "两边都放了地物、方块不同";

/// 没有结构时：导出的 11 个区块里应当逐格相同。
const EXPECTED_PLAIN: [(&str, usize); 1] = [(PLAIN, 0)];

/// 不放地物、有结构时各类应有的格数。
/// `NO_SUCH_BLOCK` 的 7 是从导出数据里数出来的（区块 (4, 33) 里下界岩 2、石英块 3、荧石 2）；
/// `WATERLOGGED` 是 0：导出的 11 个区块里原版一格含水的都没有（小屋都在水面以上）。
/// 其余几类跑出来都是 0（2026-12-26）。
const EXPECTED_BARE: [(&str, usize); 6] = [(NO_SUCH_BLOCK, 7), (WATERLOGGED, 0), (SURFACE, 0), (DENSITY, 0), (FLUID, 0), (PLAIN, 0)];

/// 完整装饰时各类的格数，2026-12-26 跑出来的数（两边都放了、方块相同的有 870 格）。这一份不是严格对照，数字钉住是为了
/// 变了能看见，变了以后照下面的原因重新归一遍再改：
/// - `SAME_AS_BARE` 7：就是上面那 7 格引擎没有的方块；
/// - `ONLY_ENGINE` 159：原版那份只装饰了这一个区块，邻区块长进来的树叶之类不在里面，引擎的列里有；
/// - `ONLY_VANILLA` 38、`BOTH_DIFFER` 4：都在区块 (29, 33)（针叶林），是和相邻区块的树、石堆叠在一起的地方——原版按区块
///   先后装饰、后放的看得见先放的，引擎相邻区块的地物互不相看、叠着的整棵去掉（变更 feature-borders，用户定的偏差），
///   加上原版这份周围没装饰；不在结构的片里。
const EXPECTED_FULL: [(&str, usize); 4] = [(SAME_AS_BARE, 7), (ONLY_VANILLA, 38), (ONLY_ENGINE, 159), (BOTH_DIFFER, 4)];

/// 原版的起点：总数和每种结构的个数（导出时打出来的）。
const STARTS: [(&str, usize); 9] =
    [("ws:box", 9), ("ws:bury", 9), ("ws:capsule", 9), ("ws:mix_a", 6), ("ws:mix_b", 3), ("ws:odd", 9), ("ws:plain", 9), ("ws:thin", 9), ("ws:twice", 9)];

// ---------------- 数据和生成器 ----------------

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

fn pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-pack")
}

/// 游戏按预设 `minecraft:normal` 建的地形。`features` 是 false 就不放地物（装饰之前的地形）。
fn build(features: bool, packs: &[PathBuf]) -> Terrain {
    let packs = &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>();
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    if !features {
        stem.settings["features"] = json!(false);
    }
    let settings = stem.settings.clone();
    let generated = Generated::default();
    let ctx =
        GeneratorContext { seed: SEED, settings: &settings, dimension: &p.overworld.dimension, jar: Some(&JAR), bare: &[], generated: &generated, table: None, biome_tags: &r.biome_tags, packs };
    r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 带测试数据包的：不放地物的，和放地物的（默认设置）。
static BARE: LazyLock<Terrain> = LazyLock::new(|| build(false, &[pack()]));
static FULL: LazyLock<Terrain> = LazyLock::new(|| build(true, &[pack()]));

fn exported(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-vanilla").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不了对照数据 {}：{e}", path.display()))
}

/// 导出的一个区块。格子用 (列, y) 指：列 = z * 16 + x，x、z 是区块里的 0..15。值是 `palette` 的下标。
struct Chunk {
    cx: i32,
    cz: i32,
    why: String,
    palette: Vec<String>,
    /// 没有结构时整个区块：`plain[列 * ROWS + (y − MIN_Y)]`。
    plain: Vec<u16>,
    /// Beardifier 改过的地形和没有结构时不一样的格子。
    beard: HashMap<(usize, i32), u16>,
    /// 结构写过的格子，最后的状态。
    placed: HashMap<(usize, i32), u16>,
    /// 完整装饰以后和不放地物时不一样的格子。
    decor: HashMap<(usize, i32), u16>,
    /// 方块实体：世界坐标和种类。
    block_entities: Vec<([i32; 3], String)>,
    /// 实体：id 和世界坐标。
    entities: Vec<(String, [f64; 3])>,
}

/// 游程：`状态编号` 或 `状态编号*格数`。
fn run_of(s: &str) -> (u16, usize) {
    let num = |t: &str| t.parse::<usize>().unwrap_or_else(|_| panic!("对照数据里的游程 {s} 不是数"));
    match s.split_once('*') {
        Some((state, n)) => (num(state) as u16, num(n)),
        None => (num(s) as u16, 1),
    }
}

fn parse_blocks(text: &str) -> Vec<Chunk> {
    let mut lines = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
    let mut out = Vec::new();
    while let Some(head) = lines.next() {
        let mut h = head.splitn(4, ' ');
        assert_eq!(h.next(), Some("chunk"), "对照数据：这里该是一个区块的开头，实际是 {head}");
        let mut int = || h.next().and_then(|t| t.parse::<i32>().ok()).unwrap_or_else(|| panic!("对照数据：区块的开头不对 {head}"));
        let (cx, cz) = (int(), int());
        let why = h.next().unwrap_or("").to_owned();
        let palette: Vec<String> = lines.next().and_then(|l| l.strip_prefix("palette ")).expect("对照数据：区块开头后面该是 palette").split(' ').map(String::from).collect();
        let mut plain = Vec::with_capacity(256 * ROWS);
        for i in 0..256 {
            let before = plain.len();
            for run in lines.next().expect("对照数据：列不够 256 行").split(' ') {
                let (state, n) = run_of(run);
                plain.extend(std::iter::repeat(state).take(n));
            }
            assert_eq!(plain.len() - before, ROWS, "对照数据：区块 ({cx}, {cz}) 第 {i} 列不是 {ROWS} 格");
        }
        let mut c = Chunk { cx, cz, why, palette, plain, beard: HashMap::new(), placed: HashMap::new(), decor: HashMap::new(), block_entities: Vec::new(), entities: Vec::new() };
        loop {
            let l = lines.next().expect("对照数据：区块没有 end");
            if l == "end" {
                break;
            }
            let (kind, n) = l.split_once(' ').unwrap_or_else(|| panic!("对照数据：看不懂 {l}"));
            let n: usize = n.parse().unwrap_or_else(|_| panic!("对照数据：看不懂 {l}"));
            for _ in 0..n {
                let line = lines.next().expect("对照数据：行数不够");
                let t: Vec<&str> = line.split(' ').collect();
                match kind {
                    "beard" | "placed" | "decor" => {
                        let map = match kind {
                            "beard" => &mut c.beard,
                            "placed" => &mut c.placed,
                            _ => &mut c.decor,
                        };
                        let (x, z): (usize, usize) = (t[0].parse().unwrap(), t[1].parse().unwrap());
                        for r in &t[2..] {
                            let (y, run) = r.split_once(':').unwrap_or_else(|| panic!("对照数据：看不懂 {line}"));
                            let y: i32 = y.parse().unwrap();
                            let (state, len) = run_of(run);
                            for k in 0..len {
                                map.insert((z * 16 + x, y + k as i32), state);
                            }
                        }
                    }
                    "blockentity" => c.block_entities.push(([t[0].parse().unwrap(), t[1].parse().unwrap(), t[2].parse().unwrap()], t[3].to_owned())),
                    "entity" => c.entities.push((t[0].to_owned(), [t[1].parse().unwrap(), t[2].parse().unwrap(), t[3].parse().unwrap()])),
                    other => panic!("对照数据：不认识的段 {other}"),
                }
            }
        }
        out.push(c);
    }
    out
}

static CHUNKS: LazyLock<Vec<Chunk>> = LazyLock::new(|| parse_blocks(&exported("blocks.txt")));

impl Chunk {
    fn plain(&self, i: usize, y: i32) -> u16 {
        self.plain[i * ROWS + (y - MIN_Y) as usize]
    }

    /// Beardifier 改过的地形（没写结构方块）。
    fn under(&self, i: usize, y: i32) -> u16 {
        self.beard.get(&(i, y)).copied().unwrap_or_else(|| self.plain(i, y))
    }

    /// 不放地物、有结构。
    fn bare(&self, i: usize, y: i32) -> u16 {
        self.placed.get(&(i, y)).copied().unwrap_or_else(|| self.under(i, y))
    }

    /// 完整装饰。
    fn full(&self, i: usize, y: i32) -> u16 {
        self.decor.get(&(i, y)).copied().unwrap_or_else(|| self.bare(i, y))
    }

    /// 每种状态在引擎里是哪个方块；引擎没有这种方块的是 None。
    fn ids(&self) -> Vec<Option<BlockId>> {
        self.palette.iter().map(|n| to_engine(n)).collect()
    }

    /// (列, y) → 世界坐标的文字。
    fn at(&self, i: usize, y: i32) -> String {
        format!("({}, {y}, {})", self.cx * 16 + (i & 15) as i32, self.cz * 16 + (i >> 4) as i32)
    }
}

/// 原版的方块状态名 → 引擎的方块。引擎没有这种方块的给 None（照 `world::vanilla` 的规矩：深板岩、可疑的沙子有替身）。
fn to_engine(name: &str) -> Option<BlockId> {
    let block = name.split('[').next().unwrap_or(name);
    let known = block == "minecraft:deepslate" || block == "minecraft:suspicious_sand" || reg().default_of(block).is_some();
    known.then(|| block_for(name))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Air,
    Fluid,
    Solid,
}

/// 一个方块状态名（原版的或 `world::name_of` 给的）是空气、流体还是别的。
fn kind(name: &str) -> Kind {
    match name.split('[').next().unwrap_or(name) {
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" => Kind::Air,
        "minecraft:water" | "minecraft:lava" => Kind::Fluid,
        _ => Kind::Solid,
    }
}

/// 引擎的一个区块：没结构的列，和结构带来的差别。
struct Engine {
    col: Arc<Column>,
    diff: HashMap<u32, BlockId>,
    mobs: Vec<(String, [f64; 3])>,
}

impl Engine {
    fn make(t: &Terrain, cx: i32, cz: i32) -> Self {
        let col = t.column(cx, cz, 0).expect("原版地形不用等数据");
        let baked = t.structures(cx, cz).unwrap_or_default();
        Engine { col, diff: baked.blocks.into_iter().collect(), mobs: baked.mobs.into_iter().map(|m| (m.id, m.pos)).collect() }
    }

    /// 没有结构时。
    fn plain(&self, i: usize, y: i32) -> BlockId {
        self.col.get(i & 15, y, i >> 4)
    }

    /// 有结构时（游戏里第一次生成的列）。
    fn with(&self, i: usize, y: i32) -> BlockId {
        self.diff.get(&cell((i & 15) as i32, y, (i >> 4) as i32)).copied().unwrap_or_else(|| self.plain(i, y))
    }
}

/// 每一类的格数和前几个例子。
#[derive(Default)]
struct Tally(BTreeMap<&'static str, (usize, Vec<String>)>);

impl Tally {
    fn add(&mut self, kind: &'static str, example: impl FnOnce() -> String) {
        let e = self.0.entry(kind).or_default();
        e.0 += 1;
        if e.1.len() < 8 {
            e.1.push(example());
        }
    }

    fn count(&self, kind: &str) -> usize {
        self.0.get(kind).map_or(0, |e| e.0)
    }

    fn report(&self) -> String {
        let mut s = String::new();
        for (kind, (n, examples)) in &self.0 {
            s += &format!("  {kind}：{n} 格\n");
            for e in examples {
                s += &format!("    {e}\n");
            }
        }
        if s.is_empty() { "  （没有不一样的格子）\n".to_owned() } else { s }
    }

    /// 已知类别的格数要正好是 `expected` 里的数，别的类别不能有。
    fn check(&self, what: &str, expected: &[(&str, usize)]) {
        let mut wrong = Vec::new();
        for (kind, n) in expected {
            if self.count(kind) != *n {
                wrong.push(format!("「{kind}」应当 {n} 格，实际 {} 格", self.count(kind)));
            }
        }
        for (kind, (n, _)) in &self.0 {
            if !expected.iter().any(|(k, _)| k == kind) {
                wrong.push(format!("「{kind}」归不进已知类别，有 {n} 格"));
            }
        }
        println!("{what}，和原版不一样的格子：\n{}", self.report());
        assert!(wrong.is_empty(), "{what}，和原版对不上：\n  {}\n各类的格数和例子：\n{}", wrong.join("\n  "), self.report());
    }
}

/// 每个区块的小计，一行。
fn subtotal(c: &Chunk, before: &Tally, after: &Tally) -> String {
    let parts: Vec<String> = after.0.iter().map(|(k, (n, _))| (k, n - before.count(k))).filter(|(_, n)| *n > 0).map(|(k, n)| format!("{k} {n}")).collect();
    format!("区块 ({}, {})（{}）：{}", c.cx, c.cz, c.why, if parts.is_empty() { "逐格相同".to_owned() } else { parts.join("，") })
}

fn snapshot(t: &Tally) -> Tally {
    Tally(t.0.iter().map(|(k, (n, _))| (*k, (*n, Vec::new()))).collect())
}

// ---------------- 起点 ----------------

/// 一片一行：`元素|位置|旋转|包围盒|地面高差|接口;接口;`（同 `crates/structure/tests/common/mod.rs` 的 `piece_line`）。
fn piece_line(p: &PoolElementStructurePiece) -> String {
    let b = &p.bounding_box;
    let mut s = format!(
        "{}|{},{},{}|{}|{},{},{},{},{},{}|{}|",
        p.element.text(),
        p.position.x,
        p.position.y,
        p.position.z,
        p.rotation.name(),
        b.min.x,
        b.min.y,
        b.min.z,
        b.max.x,
        b.max.y,
        b.max.z,
        p.ground_level_delta
    );
    for j in &p.junctions {
        s += &format!("{},{},{},{},{};", j.source_x, j.source_ground_y, j.source_z, j.delta_y, j.dest_projection.name());
    }
    s
}

/// 一个起点：开头一行 `@结构 id|起点区块 x,z|包围盒|片数`，后面一片一行。
fn start_text(s: &StructureStart) -> (String, String) {
    let b = &s.bounding_box;
    let key = format!("@{}|{},{}", s.structure, s.chunk.x, s.chunk.z);
    let mut text = format!("{key}|{},{},{},{},{},{}|{}", b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z, s.pieces.len());
    for p in &s.pieces {
        text += "\n";
        text += &piece_line(p);
    }
    (key, text)
}

/// 导出的起点：`@结构 id|起点区块` → 整个起点的文字，照文件里的先后。
fn parse_starts(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        if l.starts_with('@') {
            let key = l.splitn(3, '|').take(2).collect::<Vec<_>>().join("|");
            out.push((key, l.to_owned()));
        } else {
            let last = out.last_mut().expect("对照数据：片的前面没有起点");
            last.1 += "\n";
            last.1 += l;
        }
    }
    out
}

/// 起点逐个相同：区块 0..64 里，引擎算出来的起点（结构 id、起点区块、包围盒、每一片的模板、位置、旋转、包围盒、接口）
/// 和原版 `ChunkGenerator.createStructures` 的一样，次序也一样（按区块 x、z，再按结构 id）。
#[test]
fn jar_starts_match_vanilla() {
    let vanilla = parse_starts(&exported("starts.txt"));
    // 前提：对照数据是导出时的那一份
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (key, _) in &vanilla {
        let id = key.trim_start_matches('@').split('|').next().unwrap_or("");
        *count.entry(id).or_default() += 1;
    }
    assert_eq!(count.into_iter().collect::<Vec<_>>(), STARTS, "前提：导出的起点每种结构的个数变了，重新导出以后要改这里");

    let mut engine: Vec<(String, String)> = Vec::new();
    for cx in 0..64 {
        for cz in 0..64 {
            let mut here: Vec<(String, String)> = BARE.structure_starts(cx, cz).iter().map(|s| start_text(s)).collect();
            here.sort();
            engine.extend(here);
        }
    }

    let theirs: BTreeMap<&str, &str> = vanilla.iter().map(|(k, t)| (&k[..], &t[..])).collect();
    let ours: BTreeMap<&str, &str> = engine.iter().map(|(k, t)| (&k[..], &t[..])).collect();
    let mut tally = Tally::default();
    for (key, text) in &theirs {
        match ours.get(key) {
            None => tally.add("原版有、引擎没有的起点", || text.to_string()),
            Some(mine) if mine != text => tally.add("起点的包围盒或片不一样", || format!("原版：\n{text}\n引擎：\n{mine}")),
            Some(_) => {}
        }
    }
    for (key, text) in &ours {
        if !theirs.contains_key(key) {
            tally.add("引擎有、原版没有的起点", || text.to_string());
        }
    }
    println!("原版 {} 个起点，引擎 {} 个", vanilla.len(), engine.len());
    tally.check("起点", &[]);
    let order = |list: &[(String, String)]| list.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
    assert_eq!(order(&engine), order(&vanilla), "起点一样，但次序和导出的不同（应当按区块 x、z，再按结构 id）");
}

// ---------------- 方块 ----------------

/// 前提：导出的那几个区块没有结构时，引擎的地形和原版逐格相同。不相同的话，下面两个测试里的差别先看这里。
#[test]
fn jar_plain_terrain_matches_vanilla() {
    let mut tally = Tally::default();
    for c in CHUNKS.iter() {
        let (ids, e, before) = (c.ids(), Engine::make(&BARE, c.cx, c.cz), snapshot(&tally));
        for i in 0..256 {
            for y in MIN_Y..=MAX_Y {
                let (v, mine) = (c.plain(i, y), e.plain(i, y));
                if ids[v as usize] != Some(mine) {
                    tally.add(PLAIN, || format!("{} 原版 {}，引擎 {}", c.at(i, y), c.palette[v as usize], world::name_of(mine)));
                }
            }
        }
        println!("{}", subtotal(c, &before, &tally));
    }
    tally.check("没有结构时的地形", &EXPECTED_PLAIN);
}

/// 每个导出的区块：引擎"没装饰的列 + 结构的差别"和原版"噪声（带 Beardifier）→ 地表 → 写进结构方块、不放地物"逐格比，
/// 结构里的实体（种类和位置）也比。
#[test]
fn jar_structure_blocks_match_vanilla() {
    assert!(CHUNKS.len() >= 6, "前提：导出的区块不少于 6 个，实际 {} 个", CHUNKS.len());
    assert!(CHUNKS.iter().any(|c| !c.beard.is_empty()) && CHUNKS.iter().any(|c| !c.placed.is_empty()), "前提：导出的区块里有 Beardifier 改过的地形，也有结构写的方块");
    let mut tally = Tally::default();
    for c in CHUNKS.iter() {
        let (ids, e, before) = (c.ids(), Engine::make(&BARE, c.cx, c.cz), snapshot(&tally));
        for i in 0..256 {
            for y in MIN_Y..=MAX_Y {
                let (v, mine) = (c.bare(i, y), e.with(i, y));
                let want = ids[v as usize];
                if want == Some(mine) {
                    continue;
                }
                let theirs = &c.palette[v as usize];
                let example = || format!("{} 原版 {theirs}，引擎 {}", c.at(i, y), world::name_of(mine));
                if c.placed.contains_key(&(i, y)) {
                    // 原版在这一格写了结构的方块
                    let under = c.under(i, y);
                    if want.is_none() {
                        let kept = ids[under as usize] == Some(mine);
                        tally.add(if kept { NO_SUCH_BLOCK } else { NO_SUCH_BLOCK_AND_TERRAIN }, || format!("{}（原版底下的地形是 {}）", example(), c.palette[under as usize]));
                    } else if theirs.contains("waterlogged=true") && to_engine(&theirs.replace("waterlogged=true", "waterlogged=false")) == Some(mine) {
                        tally.add(WATERLOGGED, example);
                    } else {
                        tally.add(WRONG_BLOCK, example);
                    }
                } else if !c.beard.contains_key(&(i, y)) && mine == e.plain(i, y) {
                    // 两边都没被结构动过
                    tally.add(PLAIN, example);
                } else {
                    // 结构改过的地形（至少一边改了）
                    let category = match (kind(theirs), kind(&world::name_of(mine))) {
                        (Kind::Solid, Kind::Solid) => SURFACE,
                        (Kind::Solid, _) | (_, Kind::Solid) => DENSITY,
                        _ => FLUID,
                    };
                    tally.add(category, || format!("{}（没有结构时原版 {}，引擎 {}）", example(), c.palette[c.plain(i, y) as usize], world::name_of(e.plain(i, y))));
                }
            }
        }
        // 实体：种类和位置
        let sorted = |list: &[(String, [f64; 3])]| {
            let mut l: Vec<String> = list.iter().map(|(id, p)| format!("{id} {:?}", p)).collect();
            l.sort();
            l
        };
        let (theirs, mine) = (sorted(&c.entities), sorted(&e.mobs));
        for t in theirs.iter().filter(|t| !mine.contains(t)) {
            tally.add(WRONG_ENTITY, || format!("区块 ({}, {}) 原版有、引擎没有：{t}", c.cx, c.cz));
        }
        for m in mine.iter().filter(|m| !theirs.contains(m)) {
            tally.add(WRONG_ENTITY, || format!("区块 ({}, {}) 引擎有、原版没有：{m}", c.cx, c.cz));
        }
        if theirs.len() != mine.len() {
            tally.add(WRONG_ENTITY, || format!("区块 ({}, {}) 原版 {} 个，引擎 {} 个", c.cx, c.cz, theirs.len(), mine.len()));
        }
        // 方块实体的数据引擎不做，这里只看那一格的方块（上面逐格比过了）；种类打出来
        let tiles: Vec<String> = c.block_entities.iter().map(|(p, kind)| format!("{kind}@{p:?}")).collect();
        println!("{}；原版的方块实体 {tiles:?}，实体 {} 个", subtotal(c, &before, &tally), theirs.len());
    }
    tally.check("不放地物、有结构", &EXPECTED_BARE);
}

/// 完整装饰（地物也放）：引擎放地物的列加结构的差别，和原版"这个区块照 applyBiomeDecoration 全文跑"的结果逐格比。
/// 原版那份只装饰了这一个区块（周围一圈是没装饰的地形），邻区块长进来的东西不在里面，所以这里只分类统计。
#[test]
fn jar_decorated_blocks_match_vanilla() {
    assert!(CHUNKS.iter().any(|c| !c.decor.is_empty()), "前提：导出的区块里有原版放了地物的");
    let mut tally = Tally::default();
    let mut agreed = 0usize;
    for c in CHUNKS.iter() {
        let (ids, e, bare, before) = (c.ids(), Engine::make(&FULL, c.cx, c.cz), Engine::make(&BARE, c.cx, c.cz), snapshot(&tally));
        for i in 0..256 {
            for y in MIN_Y..=MAX_Y {
                let (v, mine) = (c.full(i, y), e.with(i, y));
                let (theirs_decorated, mine_decorated) = (c.decor.contains_key(&(i, y)), mine != bare.with(i, y));
                if ids[v as usize] == Some(mine) {
                    agreed += (theirs_decorated && mine_decorated) as usize;
                    continue;
                }
                let category = match (theirs_decorated, mine_decorated) {
                    (false, false) => SAME_AS_BARE,
                    (true, false) => ONLY_VANILLA,
                    (false, true) => ONLY_ENGINE,
                    (true, true) => BOTH_DIFFER,
                };
                tally.add(category, || format!("{} 原版 {}，引擎 {}", c.at(i, y), c.palette[v as usize], world::name_of(mine)));
            }
        }
        println!("{}；原版这个区块自己的地物改了 {} 格", subtotal(c, &before, &tally), c.decor.len());
    }
    println!("两边都放了地物、方块相同的格子：{agreed} 格");
    tally.check("完整装饰", &EXPECTED_FULL);
}
