//! 村庄和原版 26.3 真跑出来的结果比（openspec 变更 vanilla-extra-villages，场景「和原版的区块一样」，design.md D7）。
//!
//! - 对照数据在 `tests/data/villages-vanilla/`，是 `tools/结构导出/Villages.java` 在原版的世界生成里只开
//!   `minecraft:villages` 跑出来的（种子 12345，底层取法的 `minecraft:overworld`；格式和重新导出的命令见那里的 `说明.md`）。
//! - 引擎这边：装了 `vanilla_extra` 的登记处，启用村庄、废弃营地、远古城市、沉船、埋藏的宝藏五个结构集，
//!   预设 `minecraft:normal`、同一个种子、不装包。
//!   放在这个 crate 里是因为村庄用到它注册的方块（制图台等工作方块），引擎没有的方块照样算不一样。
//!   "游戏里第一次生成的列" = 没结构的列（`column`）套上差别（`structures`）。
//! - 原版那份只跑了 `applyBiomeDecoration` 里放结构的那一段，没有群系的地物。引擎用 `"features": false` 对应：
//!   群系的地物不放，结构自己的地物片照放、战利品种子照取。
//! - 每一格都比，没有放过的类别；不一样的按类别统计，打出格数和例子。两边方块名字的对应只有三条：
//!   `cave_air`、`void_air` 就是空气（design.md D5），深板岩当石头、可疑的沙子当沙子（`world::vanilla` 现有的替身，只在地形里）。
//! - 原版的结果和区块装饰的先后有关：导出时把周围的区块也跑了，换了四种先后。有几种结果的格子（[`UNSURE`] 个），
//!   引擎是其中一种就算对；其余的只有一种，要正好相同。
//! - 有两个区块是专门挑来的：后面的模板片盖掉了前面地物片写的方块，先写完全部模板片再放地物片的话，方块和战利品种子都会
//!   和原版不一样（design.md D2；导出时那样跑过，不一样的格子和种子也在数据里，测试先断言这个前提）。
//! - 这份数据测不到含水（design.md D4）：离原点最近的 156 个村庄里，原版没有一格是放的时候含进水的（见 `说明.md`）。
//! - 要本机的官方 26.3 jar，没有就失败。

use crate::vanilla_extra::setup;
use crate::villages_jar::{assert_five_structure_sets, is_village};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use world::generated::Generated;
use world::generator::{Baked, BlockData, GeneratorContext, installed};
use world::height::cell;
use world::terrain_gen::Terrain;
use world::vanilla::block_for;
use world::{AIR, BlockId, Column, reg};

const SEED: i64 = 12345;
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
/// 一列多少格。
const ROWS: usize = (MAX_Y - MIN_Y + 1) as usize;
/// 原版的村庄一片多少个区块（`villages.json` 的 `spacing`）。
const SPACING: i32 = 34;
/// `near.txt` 的范围：片 x、z 都在 −5..=5。
const NEAR: i32 = 5;
/// 导出的格子里，原版自己有不止一种结果的有几个（从导出数据里数出来的）。都是地物片在区块边上：先装饰哪个区块，
/// 决定它看不看得见邻居的房子、路和花草。
const UNSURE: usize = 8;
/// 五种村庄。
const TYPES: [&str; 5] = ["desert", "plains", "savanna", "snowy", "taiga"];

// ---------------- 不一样的格子归到哪一类（每一类都应当是 0） ----------------

const NO_SUCH_BLOCK: &str = "引擎没有的方块";
const WATERLOGGED: &str = "模板片的方块只差含水（design.md D4）";
const TEMPLATE: &str = "模板片的方块不一样";
const FEATURE: &str = "地物片的方块不一样（design.md D2）";
const INCOMING: &str = "邻居的地物片伸进来的方块不一样";
const BEARD: &str = "Beardifier 改过的地形不一样";
const EXTRA: &str = "原版的结构没动过这一格，引擎动了";
const PLAIN: &str = "没有结构时的地形就不一样";
const SPILL: &str = "地物片写到邻居区块里的方块不一样";

// ---------------- 数据和生成器 ----------------

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 装了 `vanilla_extra` 的登记处里，预设 `minecraft:normal` 的地形。`features` 是 false 就不放群系的地物。
fn build(features: bool) -> Terrain {
    setup();
    let r = installed();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    if !features {
        stem.settings["features"] = json!(false);
    }
    let settings = stem.settings.clone();
    let generated = Generated::default();
    let ctx =
        GeneratorContext { seed: SEED, settings: &settings, dimension: &p.overworld.dimension, jar: Some(&JAR), bare: &[], generated: &generated, table: None, biome_tags: &r.biome_tags, packs: &[] };
    let terrain = r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    assert_five_structure_sets(&terrain);
    terrain
}

/// 不放群系地物的，和游戏里默认的。
static BARE: LazyLock<Terrain> = LazyLock::new(|| build(false));
static FULL: LazyLock<Terrain> = LazyLock::new(|| build(true));

fn exported(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/villages-vanilla").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不了对照数据 {}：{e}", path.display()))
}

/// 去掉注释行和空行。
pub(crate) fn rows(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.starts_with('#') && !l.is_empty())
}

pub(crate) fn int(s: &str) -> i32 {
    s.parse().unwrap_or_else(|_| panic!("对照数据：{s} 不是整数"))
}

pub(crate) fn pos3(t: &[&str]) -> [i32; 3] {
    [int(t[0]), int(t[1]), int(t[2])]
}

/// 原版取过种子的一个容器。
#[derive(Debug)]
struct Container {
    chunk: (i32, i32),
    pos: [i32; 3],
    /// 没有战利品表的是 None。
    table: Option<String>,
    seed: i64,
    /// 写它以前，这个区块里已经有地物片写过方块：种子和地物片用掉多少随机数有关。
    after_feature: bool,
}

/// `loot.txt`：挑出来的村庄里，有战利品容器的区块的全部容器。
fn loot() -> Vec<Container> {
    let text = exported("loot.txt");
    let one = |l: &str| {
        let t: Vec<&str> = l.split(' ').collect();
        assert_eq!(t.len(), 10, "前提：每个容器只有一个种子，和周围区块的先后无关：{l}");
        Container {
            chunk: (int(t[1]), int(t[2])),
            pos: pos3(&t[3..]),
            table: (t[7] != "-").then(|| t[7].to_owned()),
            after_feature: t[8] == "1",
            seed: t[9].parse().unwrap_or_else(|_| panic!("对照数据：看不懂 {l}")),
        }
    };
    rows(&text).map(one).collect()
}

type Cells = HashMap<(usize, i32), u16>;

/// 导出的一个区块。格子用 (列, y) 指：列 = z * 16 + x，x、z 是区块里的 0..15。值是 `palette` 的下标。
#[derive(Default)]
pub(crate) struct Chunk {
    pub(crate) cx: i32,
    pub(crate) cz: i32,
    pub(crate) why: String,
    pub(crate) palette: Vec<String>,
    /// 没有结构时整个区块：`plain[列 * ROWS + (y − MIN_Y)]`。
    plain: Vec<u16>,
    /// `beard`、`placed`、`feature` 三段的格子，见 `说明.md`。
    pub(crate) cells: BTreeMap<String, Cells>,
    /// 周围区块也跑了以后和只跑自己的不一样的格子：原版可能的结果，一般一种，和区块的先后有关的有几种。
    pub(crate) around: HashMap<(usize, i32), Vec<u16>>,
    /// 地物片写到邻居区块里的格子：世界坐标、原版可能的结果。
    spill: Vec<([i32; 3], Vec<u16>)>,
    /// 模板片写的方块实体，世界坐标。
    block_entities: HashSet<[i32; 3]>,
    /// 地物片写过、后来又被这个区块的模板片盖掉的格子（世界坐标）。下面两项也只有这种区块才有。
    covered: Vec<[i32; 3]>,
    /// 先写完全部模板片再放地物片会不一样的格子，和那样跑出来的状态。
    first: Vec<([i32; 3], u16)>,
    /// 那样跑种子会不一样的容器，和那样取到的种子。
    first_seeds: Vec<([i32; 3], i64)>,
}

/// 游程：`状态编号` 或 `状态编号*格数`。
fn run_of(s: &str) -> (u16, usize) {
    let (state, n) = s.split_once('*').unwrap_or((s, "1"));
    (int(state) as u16, int(n) as usize)
}

pub(crate) fn parse_blocks(text: &str) -> Vec<Chunk> {
    let mut lines = rows(text);
    let mut out = Vec::new();
    while let Some(head) = lines.next() {
        let h: Vec<&str> = head.splitn(4, ' ').collect();
        assert!(h.len() == 4 && h[0] == "chunk", "对照数据：这里该是一个区块的开头，实际是 {head}");
        let mut c = Chunk { cx: int(h[1]), cz: int(h[2]), why: h[3].to_owned(), ..Default::default() };
        c.palette = lines.next().and_then(|l| l.strip_prefix("palette ")).expect("对照数据：区块开头后面该是 palette").split(' ').map(String::from).collect();
        for i in 0..256 {
            for run in lines.next().expect("对照数据：列不够 256 行").split(' ') {
                let (state, n) = run_of(run);
                c.plain.extend(std::iter::repeat_n(state, n));
            }
            assert_eq!(c.plain.len(), (i + 1) * ROWS, "对照数据：区块 ({}, {}) 第 {i} 列不是 {ROWS} 格", c.cx, c.cz);
        }
        loop {
            let l = lines.next().expect("对照数据：区块没有 end");
            if l == "end" {
                break;
            }
            let (kind, n) = l.split_once(' ').unwrap_or_else(|| panic!("对照数据：看不懂 {l}"));
            for _ in 0..int(n) {
                let line = lines.next().expect("对照数据：行数不够");
                let t: Vec<&str> = line.split(' ').collect();
                match kind {
                    "beard" | "placed" | "feature" => {
                        let i = (int(t[1]) * 16 + int(t[0])) as usize;
                        let map = c.cells.entry(kind.to_owned()).or_default();
                        for r in &t[2..] {
                            let (y, run) = r.split_once(':').unwrap_or_else(|| panic!("对照数据：看不懂 {line}"));
                            let (state, len) = run_of(run);
                            map.extend((0..len as i32).map(|k| ((i, int(y) + k), state)));
                        }
                    }
                    // 第 4 项是只跑这个区块时写的，这里比的是周围都跑完以后的
                    "spill" => c.spill.push((pos3(&t), t[4..].iter().map(|s| int(s) as u16).collect())),
                    "around" => {
                        let [x, y, z] = pos3(&t);
                        assert_eq!((x >> 4, z >> 4), (c.cx, c.cz), "对照数据：{line} 不在这个区块里");
                        c.around.insert((((z & 15) * 16 + (x & 15)) as usize, y), t[3..].iter().map(|s| int(s) as u16).collect());
                    }
                    "blockentity" => {
                        if t[4] == "0" {
                            c.block_entities.insert(pos3(&t));
                        }
                    }
                    "covered" => c.covered.push(pos3(&t)),
                    "first" => c.first.push((pos3(&t), int(t[3]) as u16)),
                    "firstseed" => c.first_seeds.push((pos3(&t), t[3].parse().unwrap_or_else(|_| panic!("对照数据：看不懂 {line}")))),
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
    fn plain(&self, i: usize, y: i32) -> &u16 {
        &self.plain[i * ROWS + (y - MIN_Y) as usize]
    }

    /// 周围区块的结构都放完以后，原版这一格可能是什么、归哪一类。
    pub(crate) fn want(&self, i: usize, y: i32) -> (&[u16], &'static str) {
        if let Some(v) = self.around.get(&(i, y)) {
            return (v, INCOMING);
        }
        for (kind, category) in [("feature", FEATURE), ("placed", TEMPLATE), ("beard", BEARD)] {
            if let Some(v) = self.cells.get(kind).and_then(|c| c.get(&(i, y))) {
                return (std::slice::from_ref(v), category);
            }
        }
        (std::slice::from_ref(self.plain(i, y)), EXTRA)
    }

    /// 世界坐标的一格，原版可能是什么；在邻居区块里的查 `spill`，那里没有的是 None。
    fn want_at(&self, [x, y, z]: [i32; 3]) -> Option<&[u16]> {
        if (x >> 4, z >> 4) == (self.cx, self.cz) {
            return Some(self.want(((z & 15) * 16 + (x & 15)) as usize, y).0);
        }
        self.spill.iter().find(|s| s.0 == [x, y, z]).map(|s| &s.1[..])
    }

    pub(crate) fn at(&self, i: usize, y: i32) -> String {
        format!("({}, {y}, {})", self.cx * 16 + (i & 15) as i32, self.cz * 16 + (i >> 4) as i32)
    }
}

/// 原版的方块状态名 → 引擎的方块。引擎没有这种方块的给 None（替身见文件头）。
pub(crate) fn to_engine(name: &str) -> Option<BlockId> {
    let block = name.split('[').next().unwrap_or(name);
    if matches!(block, "minecraft:cave_air" | "minecraft:void_air") {
        return Some(AIR);
    }
    let known = block == "minecraft:deepslate" || block == "minecraft:suspicious_sand" || reg().default_of(block).is_some();
    known.then(|| block_for(name))
}

/// 引擎的一个区块：没结构的列，和结构带来的差别。
pub(crate) struct Engine {
    col: Arc<Column>,
    pub(crate) diff: HashMap<u32, BlockId>,
    pub(crate) entities: Vec<BlockData>,
}

impl Engine {
    pub(crate) fn make(t: &Terrain, cx: i32, cz: i32) -> Self {
        let col = t.column(cx, cz, 0).expect("原版地形不用等数据");
        let Baked { blocks, entities, .. } = t.structures(cx, cz).unwrap_or_default();
        Engine { col, diff: blocks.into_iter().collect(), entities }
    }

    /// 没有结构时。
    fn plain(&self, i: usize, y: i32) -> BlockId {
        self.col.get(i & 15, y, i >> 4)
    }

    /// 有结构时（游戏里第一次生成的列）。
    pub(crate) fn with(&self, i: usize, y: i32) -> BlockId {
        self.diff.get(&cell((i & 15) as i32, y, (i >> 4) as i32)).copied().unwrap_or_else(|| self.plain(i, y))
    }
}

/// 每一类有几个和前几个例子。
#[derive(Default)]
pub(crate) struct Tally(BTreeMap<&'static str, (usize, Vec<String>)>);

impl Tally {
    pub(crate) fn add(&mut self, kind: &'static str, example: String) {
        let e = self.0.entry(kind).or_default();
        e.0 += 1;
        if e.1.len() < 12 {
            e.1.push(example);
        }
    }

    fn total(&self) -> usize {
        self.0.values().map(|e| e.0).sum()
    }

    /// 一个不一样的都不能有。
    pub(crate) fn check(&self, what: &str) {
        let report: String = self.0.iter().map(|(kind, (n, examples))| format!("  {kind}：{n}\n    {}\n", examples.join("\n    "))).collect();
        assert!(self.0.is_empty(), "{what}，和原版对不上：\n{report}");
    }
}

// ---------------- 起点 ----------------

/// 包围盒的文字。写成宏：这个 crate 不依赖 `structure`，叫不出包围盒的类型。
macro_rules! corners {
    ($b:expr) => {{
        let b = &$b;
        format!("{},{},{},{},{},{}", b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z)
    }};
}

/// 起点在区块 (cx, cz) 的全部村庄，一个一段文字：`@结构 id|起点区块|包围盒|片数`，后面一片一行
/// （`元素|位置|旋转|包围盒|地面高差|接口;接口;`，同 `crates/structure/tests/common/mod.rs` 的 `piece_line`）。
fn start_texts(cx: i32, cz: i32) -> Vec<String> {
    let mut out = Vec::new();
    for s in BARE.structure_starts(cx, cz).into_iter().filter(|s| is_village(&s.structure)) {
        let mut text = format!("@{}|{},{}|{}|{}", s.structure, s.chunk.x, s.chunk.z, corners!(s.bounding_box), s.pieces.len());
        for p in &s.pieces {
            let at = p.position;
            text += &format!("\n{}|{},{},{}|{}|{}|{}|", p.element.text(), at.x, at.y, at.z, p.rotation.name(), corners!(p.bounding_box), p.ground_level_delta);
            for j in &p.junctions {
                text += &format!("{},{},{},{},{};", j.source_x, j.source_ground_y, j.source_z, j.delta_y, j.dest_projection.name());
            }
        }
        out.push(text);
    }
    out
}

/// 原点附近 121 片（374×374 个区块）里：有村庄的区块、哪一种、起点那一片、包围盒、片数都和原版一样，别处没有。
#[test]
fn jar_villages_near_origin_match_vanilla() {
    let text = exported("near.txt");
    let mut vanilla = Vec::new();
    for l in rows(&text) {
        let t: Vec<&str> = l.split(' ').collect();
        if t[4] != "-" {
            vanilla.push(((int(t[2]), int(t[3])), t[4..].join(" ")));
        }
    }
    assert_eq!(rows(&text).count(), ((NEAR * 2 + 1) * (NEAR * 2 + 1)) as usize, "前提：导出的是 121 片");
    for t in TYPES {
        assert!(vanilla.iter().any(|v| v.1.starts_with(&format!("minecraft:village_{t} "))), "前提：附近有 {t} 的村庄");
    }
    vanilla.sort();

    let mut engine = Vec::new();
    for cx in -NEAR * SPACING..(NEAR + 1) * SPACING {
        for cz in -NEAR * SPACING..(NEAR + 1) * SPACING {
            for s in BARE.structure_starts(cx, cz).into_iter().filter(|s| is_village(&s.structure)) {
                let b = &s.bounding_box;
                engine.push(((cx, cz), format!("{} {} {},{},{},{},{},{} {}", s.structure, s.pieces[0].element.text(), b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z, s.pieces.len())));
            }
        }
    }
    engine.sort();
    let mut tally = Tally::default();
    for v in vanilla.iter().filter(|v| !engine.contains(v)) {
        tally.add("原版有、引擎没有或者不一样", format!("{v:?}"));
    }
    for e in engine.iter().filter(|e| !vanilla.contains(e)) {
        tally.add("引擎有、原版没有或者不一样", format!("{e:?}"));
    }
    tally.check("原点附近的村庄");
    assert_eq!(engine.len(), vanilla.len(), "同一个区块里有重复的起点");
}

/// 挑出来的几个村庄，每一片的元素（模板或地物）、位置、旋转、包围盒、地面高差、接口都和原版一样，次序也一样。
#[test]
fn jar_village_pieces_match_vanilla() {
    let text = exported("starts.txt");
    let mut vanilla: Vec<String> = Vec::new();
    for l in rows(&text) {
        if l.starts_with('@') {
            vanilla.push(l.to_owned());
        } else {
            let last = vanilla.last_mut().expect("对照数据：片的前面没有起点");
            *last += "\n";
            *last += l;
        }
    }
    for t in TYPES {
        assert!(vanilla.iter().any(|v| v.starts_with(&format!("@minecraft:village_{t}|"))), "前提：挑了一个 {t} 的村庄");
    }
    assert!(vanilla.iter().any(|v| v.lines().nth(1).is_some_and(|p| p.contains("/zombie/"))), "前提：挑了一个僵尸村庄");
    assert!(vanilla.iter().any(|v| v.contains("\nfeature:")), "前提：有地物片");
    for v in &vanilla {
        let (x, z) = v.split('|').nth(1).and_then(|c| c.split_once(',')).expect("对照数据：起点的开头不对");
        let mine = start_texts(int(x), int(z));
        assert_eq!(mine.len(), 1, "区块 ({x}, {z}) 的村庄起点该正好一个");
        for (n, (a, b)) in mine[0].lines().zip(v.lines()).enumerate() {
            assert_eq!(a, b, "{} 第 {n} 行（左边引擎，右边原版）", v.lines().next().unwrap_or(""));
        }
        assert_eq!(mine[0].lines().count(), v.lines().count(), "片数不一样");
    }
}

// ---------------- 方块 ----------------

/// 导出的区块逐格比，写到邻居区块里的也比。
#[test]
fn jar_village_blocks_match_vanilla() {
    // 下面查前提就要用注册表，先装好
    setup();
    // 前提：数据里有要测的东西
    for kind in ["beard", "placed", "feature"] {
        assert!(CHUNKS.iter().any(|c| c.cells.contains_key(kind)), "前提：导出的区块里有 {kind}");
    }
    assert!(CHUNKS.iter().any(|c| !c.spill.is_empty()), "前提：有地物片写到邻居区块里");
    assert!(CHUNKS.iter().any(|c| c.around.values().any(|v| v.len() == 1)), "前提：有邻居的地物片伸进来");
    let unsure = CHUNKS.iter().flat_map(|c| c.around.values().chain(c.spill.iter().map(|s| &s.1))).filter(|v| v.len() > 1).count();
    assert_eq!(unsure, UNSURE, "前提：原版自己的结果和区块先后有关的格子数变了，重新导出以后要改这里");
    // 有模板片盖掉地物片的区块，而且先写完全部模板片的做法会和原版不一样：不照片的先后写就过不了下面的比较
    let covered: Vec<&Chunk> = CHUNKS.iter().filter(|c| !c.covered.is_empty()).collect();
    assert_eq!(covered.len(), 2, "前提：挑了两个模板片盖掉地物片的区块");
    for c in covered {
        for &[x, y, z] in &c.covered {
            assert_eq!((x >> 4, z >> 4), (c.cx, c.cz), "前提：盖掉的格子在这个区块里");
            let i = ((z & 15) * 16 + (x & 15)) as usize;
            assert!(c.cells["placed"].contains_key(&(i, y)), "前提：({x}, {y}, {z}) 最后是模板片写的");
        }
        let mut seen = 0;
        for &(p, state) in &c.first {
            let want = c.want_at(p).unwrap_or_else(|| panic!("对照数据：{p:?} 不在 spill 里"));
            assert!(!want.contains(&state), "前提：{p:?} 先写完模板片会和原版不一样");
            let wrong = to_engine(&c.palette[state as usize]);
            seen += usize::from(want.iter().all(|&s| to_engine(&c.palette[s as usize]) != wrong));
        }
        assert!(seen > 0, "前提：区块 ({}, {}) 里有换成引擎的方块以后还看得出差别的格子", c.cx, c.cz);
    }
    let mut tally = Tally::default();
    for c in CHUNKS.iter() {
        let ids: Vec<Option<BlockId>> = c.palette.iter().map(|n| to_engine(n)).collect();
        let e = Engine::make(&BARE, c.cx, c.cz);
        let before = tally.total();
        // `v` 是原版可能的结果，引擎要是其中一种
        let mut compare = |v: &[u16], category: &'static str, mine: BlockId, at: &dyn Fn() -> String| {
            if v.iter().any(|&s| ids[s as usize] == Some(mine)) {
                return;
            }
            let theirs = v.iter().map(|&s| &c.palette[s as usize][..]).collect::<Vec<_>>().join(" 或 ");
            let category = if v.iter().any(|&s| ids[s as usize].is_none()) {
                NO_SUCH_BLOCK
            } else if category == TEMPLATE && theirs.contains("waterlogged=true") && to_engine(&theirs.replace("waterlogged=true", "waterlogged=false")) == Some(mine) {
                WATERLOGGED
            } else {
                category
            };
            tally.add(category, format!("{} 原版 {theirs}，引擎 {}", at(), world::name_of(mine)));
        };
        for i in 0..256 {
            for y in MIN_Y..=MAX_Y {
                compare(std::slice::from_ref(c.plain(i, y)), PLAIN, e.plain(i, y), &|| c.at(i, y));
                let (v, category) = c.want(i, y);
                // 两边都没被结构动过的，上面比过了
                if category != EXTRA || e.with(i, y) != e.plain(i, y) {
                    compare(v, category, e.with(i, y), &|| c.at(i, y));
                }
            }
        }
        let mut near: HashMap<(i32, i32), Engine> = HashMap::new();
        for &([x, y, z], ref v) in &c.spill {
            let n = near.entry((x >> 4, z >> 4)).or_insert_with(|| Engine::make(&BARE, x >> 4, z >> 4));
            compare(v, SPILL, n.with(((z & 15) * 16 + (x & 15)) as usize, y), &|| format!("({x}, {y}, {z})"));
        }
        println!("区块 ({}, {})（{}）：不一样的 {} 格", c.cx, c.cz, c.why, tally.total() - before);
    }
    tally.check("村庄的方块");
}

// ---------------- 方块实体和战利品种子 ----------------

/// 引擎给的有种子的方块实体，和原版的容器一一对应：位置、战利品表、`LootTableSeed`。
fn compare_containers(t: &Terrain, what: &str) {
    let vanilla = loot();
    assert!(vanilla.iter().filter(|b| b.table.is_some()).count() >= 10, "前提：有十个以上的箱子");
    assert!(vanilla.iter().any(|b| b.after_feature) && vanilla.iter().any(|b| !b.after_feature), "前提：排在地物片后面的、不排在后面的容器都有");
    for c in CHUNKS.iter().filter(|c| !c.covered.is_empty()) {
        assert!(!c.first_seeds.is_empty(), "前提：区块 ({}, {}) 里有先写完模板片种子就不一样的容器", c.cx, c.cz);
        for &(p, wrong) in &c.first_seeds {
            let v = vanilla.iter().find(|b| b.pos == p).unwrap_or_else(|| panic!("对照数据：{p:?} 不在 loot.txt 里"));
            assert!(v.after_feature && v.seed != wrong, "前提：先写完模板片，{p:?} 的种子会和原版不一样");
        }
    }
    let mut tally = Tally::default();
    for at in vanilla.iter().map(|b| b.chunk).collect::<BTreeSet<_>>() {
        let entities = Engine::make(t, at.0, at.1).entities;
        let mut mine: HashMap<[i32; 3], (Option<String>, i64)> = HashMap::new();
        for b in &entities {
            let Some(seed) = b.loot_seed else { continue };
            let table = b.nbt.get("LootTable").and_then(|t| t.as_str()).map(|t| if t.contains(':') { t.to_owned() } else { format!("minecraft:{t}") });
            if mine.insert(b.pos, (table, seed)).is_some() {
                tally.add("引擎同一个位置给了两次", format!("{:?}", b.pos));
            }
        }
        for v in vanilla.iter().filter(|b| b.chunk == at) {
            match mine.remove(&v.pos) {
                None => tally.add("原版有、引擎没有的容器", format!("{v:?}")),
                Some((table, _)) if table != v.table => tally.add("战利品表不一样", format!("{v:?}，引擎 {table:?}")),
                Some((_, seed)) if seed != v.seed => tally.add("LootTableSeed 不一样", format!("{v:?}，引擎 {seed}")),
                Some(_) => {}
            }
        }
        for (pos, b) in mine {
            tally.add("引擎有、原版没有的容器", format!("{pos:?} {b:?}"));
        }
    }
    tally.check(what);
}

/// 不放群系的地物时，每个容器的位置、战利品表和种子。
#[test]
fn jar_village_loot_seeds_match_vanilla() {
    compare_containers(&BARE, "村庄的容器（不放群系的地物）");
}

/// 游戏里默认的设置（群系的地物也放）下也一样：导出时原版连群系的地物一起放也跑过，种子没变。
#[test]
fn jar_village_loot_seeds_with_features_match_vanilla() {
    compare_containers(&FULL, "村庄的容器（放群系的地物）");
}

/// 引擎带出来的方块实体数据都在原版也有方块实体的格子上，一格一份，不落在区块外面。反过来不查：模板里没写数据的、
/// 地物片写的方块实体（蜂巢）不经过这里。
#[test]
fn jar_village_block_data_sits_on_block_entities() {
    let mut tally = Tally::default();
    let mut seen = 0;
    for c in CHUNKS.iter() {
        let mut used = HashSet::new();
        for b in Engine::make(&BARE, c.cx, c.cz).entities {
            seen += 1;
            if !used.insert(b.pos) {
                tally.add("同一格给了两份", format!("{:?}", b.pos));
            }
            if !c.block_entities.contains(&b.pos) {
                tally.add("原版这一格没有模板写的方块实体", format!("{:?} {:?}", b.pos, b.nbt.get("id")));
            }
        }
    }
    tally.check("方块实体的数据");
    assert!(seen > 0, "一份方块实体的数据都没有");
}
