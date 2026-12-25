//! 结构测试的公用件：方块表、测试地形、读原版导出的对照数据、把结果写成和导出程序一样的文本。
//! 文本格式和测试地形的公式要和 `tools/结构导出/Dump.java` 一字不差，改一边就要改另一边并重新导出。
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use ::structure::nbt::{Compound, Tag};
use ::structure::*;

pub const PLAINS: &str = "minecraft:plains";

pub fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// 读一份导出的对照数据。
pub fn dump(name: &str) -> String {
    let path = data_dir().join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不了 {}：{e}", path.display())).replace('\r', "")
}

/// `pack.txt`、`jar_*.txt` 里 `== 名字` 开头的一段；name 为空是最前面、第一个 `==` 之前的那段。
pub fn section<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let mut current = "";
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("== ") {
            current = n;
        } else if current == name && !line.is_empty() {
            out.push(line);
        }
    }
    assert!(!out.is_empty(), "对照数据里没有 {name:?} 这一段");
    out
}

/// 原版 26.3 的全部方块（`blocks.txt`）。
pub fn block_table() -> BlockTable {
    BlockTable::new(block_lines().into_iter().map(|b| b.def).collect()).unwrap()
}

pub struct BlockLine {
    pub def: BlockDef,
    /// 三种旋转（顺时针 90°、180°、逆时针 90°）依次把每个状态转成第几个状态，各占一行算出的哈希。
    pub rotation_hash: String,
}

pub fn block_lines() -> Vec<BlockLine> {
    let flags = |text: &str, n: usize| -> Vec<bool> {
        if text.len() == 1 {
            vec![text == "1"; n]
        } else {
            assert_eq!(text.len(), n);
            text.chars().map(|c| c == '1').collect()
        }
    };
    // 方块表在 src/ 里（非测试代码也要用），别的导出数据在 tests/data/
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/blocks.txt");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("读不了 {}：{e}", path.display()))
        .replace('\r', "")
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split('|').collect();
            assert_eq!(f.len(), 6, "{line}");
            let properties: Vec<(String, Vec<String>)> = f[1]
                .split(';')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let (name, values) = p.split_once('=').unwrap();
                    (name.to_string(), values.split(',').map(String::from).collect())
                })
                .collect();
            let states = properties.iter().map(|p| p.1.len()).product::<usize>();
            BlockLine {
                def: BlockDef { id: f[0].into(), properties, default: f[2].parse().unwrap(), collision_full: flags(f[3], states), shape_full: flags(f[4], states) },
                rotation_hash: f[5].into(),
            }
        })
        .collect()
}

/// 只有测试包（`tests/data/pack`）。
pub fn pack_data() -> StructureData {
    let data = StructureData::load(block_table(), vec![Pack::open(&data_dir().join("pack")).unwrap()]);
    assert_eq!(data.warnings(), Vec::<String>::new(), "测试包应该读得干干净净");
    data
}

/// 官方 jar，再加 Katter's Structures。找不到就失败（这两个文件不进仓库，见 tools/ci/test.ps1 的本机清单）。
pub fn jar_data() -> StructureData {
    let vanilla = assets::find_jar(None).expect("找不到官方 26.3 jar");
    StructureData::load(block_table(), vec![Pack::open(&vanilla).unwrap(), Pack::open(&katters_jar()).unwrap()])
}

pub fn katters_jar() -> PathBuf {
    const NAME: &str = "Katters Structures v2.9.jar";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let mut places: Vec<PathBuf> = std::env::var_os("RMC_DATAPACK_DIR").map(PathBuf::from).into_iter().collect();
    places.push(root.join("run/datapacks"));
    if let Some(up) = root.parent() {
        places.push(up.join("jars"));
        places.push(up.join("rust-mc-wt/jars"));
    }
    let found = places.iter().map(|p| p.join(NAME)).find(|p| p.is_file());
    let found = found.unwrap_or_else(|| panic!("找不到数据包 {NAME}，找过：{places:?}"));
    assert_eq!(std::fs::metadata(&found).unwrap().len(), 5523292, "{} 和导出对照数据时用的不是同一份", found.display());
    found
}

// ---------- 测试地形 ----------

pub fn hills(x: i32, z: i32) -> i32 {
    64 + (x * 7 + z * 13).rem_euclid(11) + x.rem_euclid(64).div_euclid(8)
}

/// 导出时用的两种地形，群系全是平原。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TestTerrain {
    /// 默认超平坦：地面 −60。
    Flat,
    /// 起伏的公式地形。
    Hills,
}

impl TestTerrain {
    pub fn by_name(name: &str) -> TestTerrain {
        match name {
            "flat" => TestTerrain::Flat,
            "hills" => TestTerrain::Hills,
            _ => panic!("没有地形 {name}"),
        }
    }
}

impl Terrain for TestTerrain {
    fn first_free_height(&self, x: i32, z: i32, heightmap: Heightmap) -> i32 {
        match self {
            TestTerrain::Flat => -60,
            TestTerrain::Hills if matches!(heightmap, Heightmap::WorldSurfaceWg | Heightmap::WorldSurface) => hills(x, z),
            TestTerrain::Hills => hills(x, z) - 3,
        }
    }
    fn min_y(&self) -> i32 {
        -64
    }
    fn height(&self) -> i32 {
        384
    }
    fn gen_min_y(&self) -> i32 {
        if *self == TestTerrain::Flat { 0 } else { -64 }
    }
    fn sea_level(&self) -> i32 {
        if *self == TestTerrain::Flat { -63 } else { 63 }
    }
    fn biome(&self, _: i32, _: i32, _: i32) -> &str {
        PLAINS
    }
    /// 只有一种群系：照原版 `FixedBiomeSource.findBiomeHorizontal`。
    fn find_biome_horizontal(&self, x: i32, _y: i32, z: i32, r: i32, allowed: &dyn Fn(&str) -> bool, random: &mut random::LegacyRandom) -> Option<(i32, i32)> {
        if !allowed(PLAINS) {
            return None;
        }
        let dx = random.next_int_bound(r * 2 + 1);
        let dz = random.next_int_bound(r * 2 + 1);
        Some((x - r + dx, z - r + dz))
    }
}

/// 棋盘格群系（`CheckerboardColumnBiomeSource`，scale 3），高度同 Hills；`rings|…|checker` 用它。
pub struct Checker;

impl Terrain for Checker {
    fn first_free_height(&self, x: i32, z: i32, heightmap: Heightmap) -> i32 {
        TestTerrain::Hills.first_free_height(x, z, heightmap)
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
        ["minecraft:ocean", PLAINS, "minecraft:desert", "minecraft:river"][((quart_x >> 5) + (quart_z >> 5)).rem_euclid(4) as usize]
    }
}

/// 处理器读的世界：地面以下八种方块轮着来，以上是空气和水。
pub struct TestWorld {
    pub seed: i64,
    low: [BlockState; 8],
    water: BlockState,
    air: BlockState,
}

impl TestWorld {
    pub fn new(blocks: &BlockTable, seed: i64) -> TestWorld {
        let get = |id: &str| blocks.default_state(blocks.block(&format!("minecraft:{id}")).unwrap());
        TestWorld { seed, low: ["stone", "dirt", "grass_block", "bedrock", "water", "lava", "sand", "gravel"].map(get), water: get("water"), air: get("air") }
    }
}

impl WorldView for TestWorld {
    fn block(&self, p: BlockPos) -> BlockState {
        if p.y < hills(p.x, p.z) {
            self.low[(p.x * 3 + p.y * 5 + p.z * 7).rem_euclid(8) as usize]
        } else if (p.x + p.y + p.z).rem_euclid(5) == 0 {
            self.water
        } else {
            self.air
        }
    }
    fn height(&self, heightmap: Heightmap, x: i32, z: i32) -> i32 {
        TestTerrain::Hills.first_free_height(x, z, heightmap)
    }
    fn seed(&self) -> i64 {
        self.seed
    }
}

// ---------- 文本和哈希 ----------

/// FNV-1a 64，对每一行加换行算；`lines` 是行数。
pub struct LineHash {
    hash: u64,
    pub lines: usize,
}

impl Default for LineHash {
    fn default() -> Self {
        LineHash { hash: 0xcbf2_9ce4_8422_2325, lines: 0 }
    }
}

impl LineHash {
    pub fn line(&mut self, s: &str) {
        for b in s.bytes().chain([b'\n']) {
            self.hash = (self.hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        self.lines += 1;
    }
    pub fn text(&self) -> String {
        format!("{:016x}", self.hash)
    }
    /// 导出文件里常见的 `行数|哈希`。
    pub fn counted(&self) -> String {
        format!("{}|{}", self.lines, self.text())
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn nbt_text(t: &Tag) -> String {
    let join = |v: Vec<String>| v.join(",");
    match t {
        Tag::Byte(v) => format!("{v}b"),
        Tag::Short(v) => format!("{v}s"),
        Tag::Int(v) => format!("{v}"),
        Tag::Long(v) => format!("{v}L"),
        Tag::Float(v) => format!("f{:08x}", v.to_bits()),
        Tag::Double(v) => format!("d{:016x}", v.to_bits()),
        Tag::String(v) => quote(v),
        Tag::ByteArray(v) => format!("[B;{}]", join(v.iter().map(|x| x.to_string()).collect())),
        Tag::IntArray(v) => format!("[I;{}]", join(v.iter().map(|x| x.to_string()).collect())),
        Tag::LongArray(v) => format!("[L;{}]", join(v.iter().map(|x| x.to_string()).collect())),
        Tag::List(v) => format!("[{}]", join(v.iter().map(nbt_text).collect())),
        Tag::Compound(v) => compound_text(v),
    }
}

pub fn compound_text(c: &Compound) -> String {
    format!("{{{}}}", c.iter().map(|(k, v)| format!("{}:{}", quote(k), nbt_text(v))).collect::<Vec<_>>().join(","))
}

/// 一个方块一行：`x y z 状态 数据`。full 为 false 时数据只写有没有（`+` / `-`）：老数据包的方块实体数据原版会升级，我们不升级。
pub fn block_line(blocks: &BlockTable, b: &StructureBlockInfo, full: bool) -> String {
    let nbt = match &b.nbt {
        None => "-".to_string(),
        Some(n) if full => compound_text(n),
        Some(_) => "+".to_string(),
    };
    format!("{} {} {} {} {nbt}", b.pos.x, b.pos.y, b.pos.z, blocks.text(b.state))
}

/// 导出时哪些 id 的方块数据写全文。
pub fn full_nbt(id: &str) -> bool {
    !id.starts_with("kattersstructures:")
}

pub fn pos_text(p: BlockPos) -> String {
    format!("{},{},{}", p.x, p.y, p.z)
}

pub fn box_text(b: &BoundingBox) -> String {
    format!("{},{}", pos_text(b.min), pos_text(b.max))
}

pub fn parse_pos(s: &str) -> BlockPos {
    let v: Vec<i32> = s.split(',').map(|n| n.parse().unwrap()).collect();
    BlockPos::new(v[0], v[1], v[2])
}

pub fn parse_chunk(s: &str) -> ChunkPos {
    let (x, z) = s.split_once(',').unwrap();
    ChunkPos::new(x.parse().unwrap(), z.parse().unwrap())
}

pub fn parse_rotation(s: &str) -> Rotation {
    Rotation::ALL.into_iter().find(|r| r.name() == s).unwrap()
}

/// 一片一行：`元素|位置|旋转|包围盒|地面高差|接口;接口;`。
pub fn piece_line(p: &PoolElementStructurePiece) -> String {
    let mut s = format!("{}|{}|{}|{}|{}|", p.element.text(), pos_text(p.position), p.rotation.name(), box_text(&p.bounding_box), p.ground_level_delta);
    for j in &p.junctions {
        s += &format!("{},{},{},{},{};", j.source_x, j.source_ground_y, j.source_z, j.delta_y, j.dest_projection.name());
    }
    s
}

/// 一片的方块的 `行数|哈希`（导出文件里逐片明细行的最后两栏）。
pub fn piece_blocks_hash(data: &StructureData, world: &dyn WorldView, piece: &PoolElementStructurePiece, reference: BlockPos, full: bool) -> String {
    let mut h = LineHash::default();
    for part in piece.parts(data, world, reference, None) {
        match part {
            PiecePart::Feature { id, pos } => h.line(&format!("feature:{id} {}", pos_text(pos))),
            PiecePart::Template { waterlogging, blocks, .. } => {
                h.line(if waterlogging { "w1" } else { "w0" });
                for b in &blocks {
                    h.line(&block_line(data.blocks(), b, full));
                }
            }
        }
    }
    h.counted()
}

/// 导出文件里的一个结构：`@结构|地形|种子|区块x,z|片数|包围盒或-|片清单哈希`，后面可能跟着逐片的明细行。
pub struct StructureCase<'a> {
    pub id: &'a str,
    pub terrain: TestTerrain,
    pub seed: i64,
    pub chunk: ChunkPos,
    pub count: usize,
    pub bounding_box: &'a str,
    pub hash: &'a str,
    pub pieces: Vec<&'a str>,
}

pub fn structure_cases<'a>(lines: &[&'a str]) -> Vec<StructureCase<'a>> {
    let mut out: Vec<StructureCase> = Vec::new();
    for line in lines {
        if let Some(head) = line.strip_prefix('@') {
            let f: Vec<&str> = head.split('|').collect();
            assert_eq!(f.len(), 7, "{line}");
            out.push(StructureCase {
                id: f[0],
                terrain: TestTerrain::by_name(f[1]),
                seed: f[2].parse().unwrap(),
                chunk: parse_chunk(f[3]),
                count: f[4].parse().unwrap(),
                bounding_box: f[5],
                hash: f[6],
                pieces: Vec::new(),
            });
        } else {
            out.last_mut().unwrap().pieces.push(line);
        }
    }
    out
}

// ---------- 临时目录 ----------

/// 测试自己造的数据包放这里，用完删掉。
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("rmc-test-structure-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    pub fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
