//! 场景测试：模组点名官方的结构集、含水、地物片、箱子的战利品，和老世界装上村庄（openspec 变更 vanilla-extra-villages，
//! specs/vanilla-structures/spec.md 新加的场景，specs/vanilla-extra-villages/spec.md 的「老世界装上」）。
//!
//! - 测试数据包由测试自己写进 `rmc-test-` 开头的临时目录，测完删；模板用 [`template`] 写成 gzip 的 NBT。
//! - 自己的结构都放在 `local_modifications` 这个阶段：原版的结构没有一个在这个阶段（[`STEP`]），所以它是第 0 个，
//!   随机数的种子可以照 26.3 `ChunkGenerator.applyBiomeDecoration` 直接算出来。
//! - 要本机的官方 26.3 jar，没有就失败。

use super::vanilla_structures_save::{At, Edits, RADIUS, around, assert_unchanged, differ, drive, open, save, snapshot};
use levelgen::feature::WorldgenRandom;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use structure::{BlockPos, ChunkGeneratorStructureState, ChunkPos, Heightmap, Rotation, StructureStart};
use world::generated::Generated;
use world::generator::{Baked, BlockData, Compound, GeneratorContext, NbtTag, Registry};
use world::height::cell;
use world::log::Capture;
use world::stream::ColumnEdits;
use world::terrain_gen::{Terrain, water};
use world::vanilla::block_for;
use world::{BlockId, Column, Identifier, SAND, reg};

const SEED: i64 = 12345;
/// `local_modifications` 在 `GenerationStep.Decoration` 里的次序。
const STEP: i32 = 2;
const STEP_NAME: &str = "local_modifications";
/// 26.3 的数据版本。
const DATA_VERSION: i32 = 5023;
const VILLAGES: [&str; 5] = ["minecraft:village_plains", "minecraft:village_desert", "minecraft:village_savanna", "minecraft:village_snowy", "minecraft:village_taiga"];

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

// ---------------- 生成器 ----------------

/// 预设 `minecraft:normal`，登记处点名 `named` 这些官方的结构集。`features` 是 false 就不放群系的地物。
fn build(named: &[&str], features: bool, packs: &[PathBuf], generated: &Generated) -> Arc<Terrain> {
    let packs = &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>();
    let mut r = Registry::builtin();
    for n in named {
        r.enable_structure_set(Identifier::parse(n).unwrap());
    }
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    if !features {
        stem.settings["features"] = json!(false);
    }
    let settings = stem.settings.clone();
    let ctx = GeneratorContext { seed: SEED, settings: &settings, dimension: &p.overworld.dimension, jar: Some(&JAR), bare: &[], generated, table: None, biome_tags: &r.biome_tags, packs };
    Arc::new(r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}")))
}

/// 只带一个测试数据包、不放群系的地物。
fn with_pack(pack: &Temp) -> Arc<Terrain> {
    build(&[], false, &[pack.0.clone()], &Generated::default())
}

fn sorted(t: &Terrain) -> Vec<String> {
    let mut v: Vec<String> = t.structure_sets().iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

/// 照给的次序一列一列（单线程）第一次生成：没结构的列，和结构带来的差别。
struct Made(HashMap<At, (Arc<Column>, Baked)>);

impl Made {
    fn new(t: &Terrain, order: &[At]) -> Self {
        Made(order.iter().map(|&(cx, cz)| ((cx, cz), (t.column(cx, cz, 0).expect("原版地形不用等数据"), t.structures(cx, cz).unwrap_or_default()))).collect())
    }

    fn at(&self, p: BlockPos) -> &(Arc<Column>, Baked) {
        self.0.get(&(p.x >> 4, p.z >> 4)).unwrap_or_else(|| panic!("测试没生成 {p:?} 所在的列"))
    }

    /// 没有结构时的方块。
    fn plain(&self, p: BlockPos) -> BlockId {
        self.at(p).0.get((p.x & 15) as usize, p.y, (p.z & 15) as usize)
    }

    /// 有结构时的方块。
    fn get(&self, p: BlockPos) -> BlockId {
        let key = cell(p.x & 15, p.y, p.z & 15);
        self.at(p).1.blocks.iter().find(|b| b.0 == key).map_or_else(|| self.plain(p), |b| b.1)
    }
}

/// 以 `c` 为中心 3×3 个区块。
fn nine(c: At) -> Vec<At> {
    (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (c.0 + dx, c.1 + dz))).collect()
}

/// 从原点往外一圈圈（一块 32×32 个区块）找第一个合条件的 `id` 起点；找不到就失败。
fn find(t: &Terrain, id: &str, mut ok: impl FnMut(&StructureStart) -> bool) -> Arc<StructureStart> {
    for r in 0..8i32 {
        let blocks: Vec<At> = (-r..=r).flat_map(|z| (-r..=r).map(move |x| (x, z))).filter(|(x, z)| x.abs().max(z.abs()) == r).collect();
        for (bx, bz) in blocks {
            let rows: Vec<Vec<Arc<StructureStart>>> = std::thread::scope(|s| {
                let threads: Vec<_> = (0..8)
                    .map(|k| s.spawn(move || (0..4).flat_map(|j| (0..32).map(move |i| (bx * 32 + i, bz * 32 + k * 4 + j))).flat_map(|(x, z)| t.structure_starts(x, z)).filter(|s| &*s.structure == id).collect()))
                    .collect();
                threads.into_iter().map(|h| h.join().unwrap()).collect()
            });
            if let Some(s) = rows.into_iter().flatten().find(|s| ok(s)) {
                return s;
            }
        }
    }
    panic!("前提不成立：原点周围 480 个区块以内没有合条件的 {id} 起点")
}

/// 起始片里模板坐标 `p` 的世界坐标。
fn placed(s: &StructureStart, p: [i32; 3]) -> BlockPos {
    let piece = &s.pieces[0];
    BlockPos::new(p[0], p[1], p[2]).rotate(piece.rotation).add(piece.position)
}

/// 引擎里有的方块（带属性）。
fn known(name: &str) -> BlockId {
    let block = name.split('[').next().unwrap();
    assert!(reg().default_of(block).is_some(), "前提：引擎里有 {block}");
    block_for(name)
}

// ---------------- 数据包 ----------------

/// `rmc-test-` 开头的临时目录，丢掉时删。模板用到时才读，生成器还在用就不能丢。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Temp {
    fn write(&self, path: &str, bytes: &[u8]) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    fn json(&self, path: &str, v: Value) {
        self.write(path, v.to_string().as_bytes());
    }

    /// 模板池 `rmc:<name>`，只有一个元素。
    fn pool(&self, name: &str, element: Value) {
        self.json(&format!("data/rmc/worldgen/template_pool/{name}.json"), json!({ "fallback": "minecraft:empty", "elements": [{ "element": element, "weight": 1 }] }));
    }

    /// 结构 `rmc:<name>`，从池 `rmc:<pool>` 起头；`more` 里的键盖掉默认的。
    fn structure(&self, name: &str, pool: &str, more: Value) {
        let mut v = json!({
            "type": "minecraft:jigsaw", "biomes": "#minecraft:is_overworld", "spawn_overrides": {}, "step": STEP_NAME, "terrain_adaptation": "none",
            "start_pool": format!("rmc:{pool}"), "size": 1, "start_height": { "absolute": 0 }, "project_start_to_heightmap": "WORLD_SURFACE_WG",
            "use_expansion_hack": false, "max_distance_from_center": 80
        });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.json(&format!("data/rmc/worldgen/structure/{name}.json"), v);
    }

    /// 结构集 `rmc:<name>`：每 8×8 个区块一个起点，两个起点至少隔 7 个区块。
    fn set(&self, name: &str, structures: &[&str]) {
        let list: Vec<Value> = structures.iter().map(|s| json!({ "structure": format!("rmc:{s}"), "weight": 1 })).collect();
        let placement = json!({ "type": "minecraft:random_spread", "spacing": 8, "separation": 6, "salt": 20261230, "spread_type": "linear" });
        self.json(&format!("data/rmc/worldgen/structure_set/{name}.json"), json!({ "structures": list, "placement": placement }));
    }
}

fn new_pack(name: &str) -> Temp {
    let t = Temp(std::env::temp_dir().join(format!("rmc-test-structure-data-{name}-{}", std::process::id())));
    t.json("pack.mcmeta", json!({ "pack": { "description": "rmc-test", "min_format": 121, "max_format": 121 } }));
    t
}

fn single(template: &str) -> Value {
    json!({ "element_type": "minecraft:single_pool_element", "location": format!("rmc:{template}"), "processors": "minecraft:empty", "projection": "rigid" })
}

fn text(s: &str) -> NbtTag {
    NbtTag::String(s.into())
}

fn compound(list: &[(&str, &str)]) -> Compound {
    list.iter().map(|(k, v)| (k.to_string(), text(v))).collect()
}

/// 模板的一格：位置、方块（可以带 `[属性]`）、方块实体的数据。
type Cell<'a> = ([i32; 3], &'a str, Option<Compound>);

/// 一个模板文件（gzip 的 NBT）。清单里没写的格子就是没有，那里保持原来的样子。
fn template(size: [i32; 3], cells: &[Cell]) -> Vec<u8> {
    let ints = |v: [i32; 3]| NbtTag::List(v.map(NbtTag::Int).to_vec());
    let (mut palette, mut blocks) = (Vec::new(), Vec::new());
    for (i, (pos, name, nbt)) in cells.iter().enumerate() {
        let (id, props) = name.split_once('[').map_or((*name, ""), |(n, p)| (n, p.trim_end_matches(']')));
        let props: Compound = props.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), text(v))).collect();
        palette.push(NbtTag::Compound(Compound::from([("Name".into(), text(id)), ("Properties".into(), NbtTag::Compound(props))])));
        let mut b = Compound::from([("pos".into(), ints(*pos)), ("state".into(), NbtTag::Int(i as i32))]);
        if let Some(n) = nbt {
            b.insert("nbt".into(), NbtTag::Compound(n.clone()));
        }
        blocks.push(NbtTag::Compound(b));
    }
    let root = Compound::from([
        ("DataVersion".into(), NbtTag::Int(DATA_VERSION)),
        ("size".into(), ints(size)),
        ("palette".into(), NbtTag::List(palette)),
        ("blocks".into(), NbtTag::List(blocks)),
        ("entities".into(), NbtTag::List(Vec::new())),
    ]);
    let mut raw = vec![10, 0, 0];
    payload(&NbtTag::Compound(root), &mut raw);
    gzip(&raw)
}

fn kind(t: &NbtTag) -> u8 {
    match t {
        NbtTag::Int(_) => 3,
        NbtTag::String(_) => 8,
        NbtTag::List(_) => 9,
        NbtTag::Compound(_) => 10,
        other => panic!("测试的模板里没用到 {other:?}"),
    }
}

fn string(s: &str, out: &mut Vec<u8>) {
    out.extend((s.len() as u16).to_be_bytes());
    out.extend(s.as_bytes());
}

fn payload(t: &NbtTag, out: &mut Vec<u8>) {
    match t {
        NbtTag::Int(v) => out.extend(v.to_be_bytes()),
        NbtTag::String(s) => string(s, out),
        NbtTag::List(v) => {
            out.push(v.first().map_or(0, kind));
            out.extend((v.len() as i32).to_be_bytes());
            v.iter().for_each(|t| payload(t, out));
        }
        NbtTag::Compound(c) => {
            for (k, t) in c {
                out.push(kind(t));
                string(k, out);
                payload(t, out);
            }
            out.push(0);
        }
        other => panic!("测试的模板里没用到 {other:?}"),
    }
}

/// 不压缩的 gzip（RFC 1952，里面是 RFC 1951 的存储块）。
fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let mut parts = raw.chunks(0xffff).peekable();
    while let Some(part) = parts.next() {
        let n = part.len() as u16;
        out.push(parts.peek().is_none() as u8);
        out.extend(n.to_le_bytes());
        out.extend((!n).to_le_bytes());
        out.extend(part);
    }
    let mut crc = !0u32;
    for b in raw {
        crc ^= *b as u32;
        for _ in 0..8 {
            crc = crc >> 1 ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    out.extend((!crc).to_le_bytes());
    out.extend((raw.len() as u32).to_le_bytes());
    out
}

/// 区块 `c` 里放自己的结构时的随机数（26.3 `ChunkGenerator.applyBiomeDecoration`：先装饰种子，再按阶段和第几个结构）。
fn structure_random(c: At) -> WorldgenRandom {
    let mut r = WorldgenRandom::new(0);
    let seed = r.set_decoration_seed(SEED, c.0 * 16, c.1 * 16);
    r.set_feature_seed(seed, 0, STEP);
    r
}

// ---------------- 场景 ----------------

// vanilla-structures / 读数据包和模组 jar 里的结构 / 模组点名官方的结构集
#[test]
fn named_official_sets_enabled() {
    let none = Generated::default();
    // 对照：没点名、没有包时什么都不启用
    let plain = build(&[], false, &[], &none);
    assert!(plain.structure_data().is_none() && plain.structure_sets().is_empty(), "没点名时不该读结构：{:?}", plain.structure_sets());

    // 同一条警告一个进程只写一次，所以别的测试不能用 minecraft:nope 这个名字
    let log = Capture::start();
    let named = build(&["minecraft:villages", "minecraft:nope"], false, &[], &none);
    assert_eq!(sorted(&named), ["minecraft:villages"], "启用的要正好是点了名又有的那一个");
    assert!(log.has("minecraft:nope"), "没有的结构集要有警告，实际：{:?}", log.lines());
    let data = named.structure_data().expect("点了名就要读结构数据");
    assert!(data.structure_set("minecraft:villages").is_some());
    assert!(data.structure_set("minecraft:pillager_outposts").is_some(), "前提：官方别的结构集也读进来了，只是没启用");

    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-pack");
    let both = build(&["minecraft:villages", "minecraft:nope"], false, &[pack], &none);
    let want = ["minecraft:villages", "ws:box", "ws:bury", "ws:capsule", "ws:desert_only", "ws:mixed", "ws:odd", "ws:plain", "ws:thin", "ws:twice_a", "ws:twice_b"];
    assert_eq!(sorted(&both), want, "要是数据包的十个加 minecraft:villages");
}

// vanilla-structures / 结构放进第一次生成的列 / 泡在水里的方块
#[test]
fn waterlogged_in_water() {
    const SLAB: [i32; 3] = [0, 0, 0];
    const DOUBLE: [i32; 3] = [2, 0, 0];
    const FENCE: [i32; 3] = [4, 0, 0];
    let fence = |wet: bool| format!("minecraft:oak_fence[east=false,north=false,south=false,waterlogged={wet},west=false]");
    let slab = |kind: &str, wet: bool| format!("minecraft:oak_slab[type={kind},waterlogged={wet}]");
    let pack = new_pack("water");
    pack.write("data/rmc/structure/row.nbt", &template([5, 1, 1], &[(SLAB, &slab("bottom", false), None), (DOUBLE, &slab("double", false), None), (FENCE, &fence(false), None)]));
    pack.pool("row", single("row"));
    // 不结冰的海；片在海底往上几格，整片泡在水里
    let oceans = ["ocean", "deep_ocean", "cold_ocean", "deep_cold_ocean", "lukewarm_ocean", "deep_lukewarm_ocean", "warm_ocean"].map(|b| format!("minecraft:{b}"));
    let sunk = |liquid: &str| json!({ "biomes": oceans, "project_start_to_heightmap": "OCEAN_FLOOR_WG", "start_height": { "absolute": 3 }, "liquid_settings": liquid });
    pack.structure("wet", "row", sunk("apply_waterlogging"));
    pack.structure("dry", "row", sunk("ignore_waterlogging"));
    pack.set("rows", &["wet", "dry"]);
    let t = with_pack(&pack);

    let ids = |wet: bool| [known(&slab("bottom", wet)), known(&slab("double", false)), known(&fence(wet))];
    let (soaked, as_written) = (ids(true), ids(false));
    assert!(soaked[0] != as_written[0] && soaked[2] != as_written[2], "前提：引擎的台阶和栅栏分含水和不含水");
    assert_ne!(known(&slab("double", true)), as_written[1], "前提：引擎认得含水的双层台阶这个状态，写错了看得出来");

    for (id, want) in [("rmc:wet", soaked), ("rmc:dry", as_written)] {
        let cells = |s: &StructureStart| [SLAB, DOUBLE, FENCE].map(|c| placed(s, c));
        let generate = |s: &StructureStart| Made::new(&t, &nine((s.chunk.x, s.chunk.z)));
        // 三格原来都是水源才算
        let s = find(&t, id, |s| {
            let made = generate(s);
            cells(s).into_iter().all(|p| made.plain(p) == water())
        });
        let made = generate(&s);
        for (p, id_wanted) in cells(&s).into_iter().zip(want) {
            let got = made.get(p);
            assert_eq!(got, id_wanted, "{id} 的 {p:?} 该是 {}，实际 {}", world::name_of(id_wanted), world::name_of(got));
        }
    }
}

// 下面五个测试：原来不在水里的方块，旁边有水源时也灌上。该是什么照 26.3 `StructureTemplate.placeInWorld` 推：
// 写之前那一格不是水源的，全部写完以后按 上、北、东、南、西 看邻居，有水源就灌上，一直重复到没有变化；这一片自己写的
// 水源（`lockedFluids`）不算。除了看区块边界的那个，片都是 7×7，要看的方块在正中间那一柱（[`mid`]），所以它们和邻居
// 在同一个区块里，转了也是。

/// 片里正中间那一柱、高 `y` 的格子。片的高度就是照这一柱的地面定的。
const fn mid(y: i32) -> [i32; 3] {
    [3, y, 3]
}

/// 不结冰的海里的一种结构：名字、模板的格子、最低一层比 `heightmap` 的地面高多少（1 = 正好放在上面，0 = 换掉最上面一格地面）、
/// 高度图、`liquid_settings`。
type Sea<'a> = (&'a str, Vec<([i32; 3], &'a str)>, i32, &'a str, &'a str);

const FLOOR: &str = "OCEAN_FLOOR_WG";
const SURFACE: &str = "WORLD_SURFACE_WG";
const APPLY: &str = "apply_waterlogging";
const IGNORE: &str = "ignore_waterlogging";
const DRY_FENCE: &str = "minecraft:oak_fence[east=false,north=false,south=false,waterlogged=false,west=false]";
const WET_FENCE: &str = "minecraft:oak_fence[east=false,north=false,south=false,waterlogged=true,west=false]";

/// 装着这些结构的生成器，模板都是 7×7×7。数据包在生成器用完之前不能丢。
fn sea(name: &str, list: &[Sea]) -> (Temp, Arc<Terrain>) {
    let pack = sea_pack(name, [7, 7, 7], list);
    let t = with_pack(&pack);
    (pack, t)
}

fn sea_pack(name: &str, size: [i32; 3], list: &[Sea]) -> Temp {
    let oceans = ["ocean", "deep_ocean", "cold_ocean", "deep_cold_ocean", "lukewarm_ocean", "deep_lukewarm_ocean", "warm_ocean"].map(|b| format!("minecraft:{b}"));
    let pack = new_pack(name);
    for (id, cells, up, heightmap, liquid) in list {
        let cells: Vec<Cell> = cells.iter().map(|&(p, block)| (p, block, None)).collect();
        pack.write(&format!("data/rmc/structure/{id}.nbt"), &template(size, &cells));
        pack.pool(id, single(id));
        pack.structure(id, id, json!({ "biomes": oceans, "project_start_to_heightmap": heightmap, "start_height": { "absolute": up }, "liquid_settings": liquid }));
    }
    pack.set("sea", &list.iter().map(|s| s.0).collect::<Vec<_>>());
    pack
}

/// 找一个 `rmc:<id>`，没有结构时正中间那一柱周围的水合 `ok` 的条件（问的是世界坐标是不是水源）。返回起点和那个区块。
fn at_sea(t: &Terrain, id: &str, ok: impl Fn(&StructureStart, &dyn Fn(BlockPos) -> bool) -> bool) -> (Arc<StructureStart>, Made) {
    let [one] = at_sea_each(t, id, |s, water| ok(s, water).then_some(0));
    one
}

/// 同 [`at_sea`]，只从头找一遍，`N` 种情况各要一个：`which` 说这个起点是第几种，都不是给 None。
fn at_sea_each<const N: usize>(t: &Terrain, id: &str, which: impl Fn(&StructureStart, &dyn Fn(BlockPos) -> bool) -> Option<usize>) -> [(Arc<StructureStart>, Made); N] {
    let id = format!("rmc:{id}");
    let chunk = |s: &StructureStart| {
        let p = placed(s, mid(0));
        (p.x >> 4, p.z >> 4)
    };
    let mut found: [Option<At>; N] = [None; N];
    find(t, &id, |s| {
        let (cx, cz) = chunk(s);
        let col = t.column(cx, cz, 0).expect("原版地形不用等数据");
        let kind = which(s, &|p| {
            assert_eq!((p.x >> 4, p.z >> 4), (cx, cz), "前提：只看同一个区块里的格子");
            col.get((p.x & 15) as usize, p.y, (p.z & 15) as usize) == water()
        });
        if let Some(i) = kind {
            found[i].get_or_insert((s.chunk.x, s.chunk.z));
        }
        found.iter().all(Option::is_some)
    });
    found.map(|c| {
        let (x, z) = c.expect("找全了才停");
        let s = t.structure_starts(x, z).into_iter().find(|s| *s.structure == *id).expect("刚找到的起点");
        let made = Made::new(t, &[chunk(&s)]);
        (s, made)
    })
}

/// 北、东、南、西的邻居。
fn sides(p: BlockPos) -> [(&'static str, BlockPos); 4] {
    [("北", p.offset(0, 0, -1)), ("东", p.offset(1, 0, 0)), ("南", p.offset(0, 0, 1)), ("西", p.offset(-1, 0, 0))]
}

/// 方块名、含不含水、亮不亮（没有的属性是空的）。朝向跟着片转，不比。
fn soaked(id: BlockId) -> (String, &'static str, &'static str) {
    (reg().block_ident(id).as_str().to_string(), reg().get(id, "waterlogged").unwrap_or(""), reg().get(id, "lit").unwrap_or(""))
}

fn fence(wet: bool) -> (String, &'static str, &'static str) {
    soaked(known(if wet { WET_FENCE } else { DRY_FENCE }))
}

// vanilla-structures / 结构放进第一次生成的列 / 挨着水的方块
// 可能超过 2 秒的预算：要在真的原版地形里找海底的台阶（水正好只在一边，四个方向各要一个），得逐个起点生成一列来看，
// 合条件的不多；换成假的地形就测不到生成器。四边和对照合在一遍里找，不各找一遍。
#[test]
fn waterlogged_from_existing_neighbour() {
    assert_ne!(fence(true), fence(false), "前提：引擎的栅栏分含水和不含水");
    let covered = || vec![(mid(0), DRY_FENCE), (mid(1), "minecraft:stone")];
    let (_pack, t) = sea(
        "beside",
        &[
            ("open", vec![(mid(0), DRY_FENCE)], 0, FLOOR, APPLY),
            ("open_ignore", vec![(mid(0), DRY_FENCE)], 0, FLOOR, IGNORE),
            // 上面压一块石头，只剩四边
            ("covered", covered(), 0, FLOOR, APPLY),
            ("above", vec![(mid(0), DRY_FENCE)], 1, SURFACE, APPLY),
        ],
    );

    // 换掉海底最上面一格：那一格原来不是水，只有上面是
    for (id, wet) in [("open", true), ("open_ignore", false)] {
        let (s, made) = at_sea(&t, id, |s, water| {
            let p = placed(s, mid(0));
            !water(p) && water(p.offset(0, 1, 0)) && !sides(p).iter().any(|n| water(n.1))
        });
        assert_eq!(soaked(made.get(placed(&s, mid(0)))), fence(wet), "{id}：上面是原有的水");
    }

    // 前四种：四边里只有这一边是原有的水。第五种是对照：四边都没有水
    let five: [_; 5] = at_sea_each(&t, "covered", |s, water| {
        let p = placed(s, mid(0));
        let wet: Vec<usize> = sides(p).iter().enumerate().filter(|(_, n)| water(n.1)).map(|(i, _)| i).collect();
        match wet[..] {
            _ if water(p) => None,
            [] => Some(4),
            [i] => Some(i),
            _ => None,
        }
    });
    for (i, (s, made)) in five.iter().enumerate() {
        let p = placed(s, mid(0));
        assert_eq!(made.get(p.offset(0, 1, 0)), known("minecraft:stone"), "前提：上面压着石头");
        match sides(p).get(i) {
            Some((side, _)) => assert_eq!(soaked(made.get(p)), fence(true), "只有{side}边是原有的水"),
            None => assert_eq!(soaked(made.get(p)), fence(false), "上面和四边都没有水"),
        }
    }

    // 站在海面上：只有下面是水，原版不看下面
    let (s, made) = at_sea(&t, "above", |s, water| {
        let p = placed(s, mid(0));
        !water(p) && water(p.offset(0, -1, 0)) && !water(p.offset(0, 1, 0)) && !sides(p).iter().any(|n| water(n.1))
    });
    assert_eq!(soaked(made.get(placed(&s, mid(0)))), fence(false), "只有下面是原有的水");
}

// vanilla-structures / 结构放进第一次生成的列 / 挨着水的方块（水在隔壁区块，design.md D4）
// 可能超过 2 秒的预算：四条边各要一段往外变深的海底，每看一个起点要生成 5 列；先后两种次序又各要一个没用过的生成器。
#[test]
fn waterlogged_from_neighbour_chunk() {
    // 四条边：名字、边上第 `a` 格在区块里的 (x, z)、往外一步
    type Edge = (&'static str, fn(i32) -> (i32, i32), At);
    const EDGES: [Edge; 4] = [("西", |a| (0, a), (-1, 0)), ("东", |a| (15, a), (1, 0)), ("北", |a| (a, 0), (0, -1)), ("南", |a| (a, 15), (0, 1))];
    const HEIGHT: i32 = 8;
    // 沿着边，栅栏和石头隔一格放一个，上下也错开：栅栏的上面、两旁、里面都是自己写的石头，只剩隔壁区块那一格。
    // 最上面一层全是石头
    let is_fence = |a: i32, y: i32| (2..=13).contains(&a) && (a + y) % 2 == 0 && y < HEIGHT - 1;
    let mut cells = Vec::new();
    for y in 0..HEIGHT {
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            let ring = x.min(15 - x).min(z.min(15 - z));
            if ring <= 1 {
                let fence = EDGES.iter().any(|(_, at, _)| (0..16).any(|a| at(a) == (x, z) && is_fence(a, y)));
                cells.push(([x, y, z], if fence { DRY_FENCE } else { "minecraft:stone" }));
            }
        }
    }
    // 从海底往下 4 格到往上 3 格
    let pack = sea_pack("border", [16, HEIGHT, 16], &[("border", cells, -3, FLOOR, APPLY)]);

    // 片的西北角在 `o` 时的全部栅栏：第几条边、栅栏在哪、外面那一格在哪
    let fences = |o: BlockPos| -> Vec<(usize, BlockPos, BlockPos)> {
        let mut out = Vec::new();
        for (i, (_, at, (dx, dz))) in EDGES.iter().enumerate() {
            for (a, y) in (0..16).flat_map(|a| (0..HEIGHT).map(move |y| (a, y))).filter(|&(a, y)| is_fence(a, y)) {
                let (x, z) = at(a);
                let p = o.offset(x, y, z);
                out.push((i, p, p.offset(*dx, 0, *dz)));
            }
        }
        out
    };
    // 自己和四个邻居
    let five = |(cx, cz): At| [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)].map(|(x, z)| (cx + x, cz + z));

    // 只找一遍：每条边都要有「外面是水」和「外面不是水」的栅栏。前一种还要认得出看错了区块：另外四个区块里同样位置的
    // 那一格都不是水，所以正负号反了、x 和 z 换了、看成自己这个区块，都会变成干的。
    // 只要没转的片：片正好占满一个区块，四条边都在里面；转了的只是换了位置，会跨到旁边的区块
    let t = with_pack(&pack);
    let mut seen: HashSet<(usize, bool)> = HashSet::new();
    let mut chosen: Vec<(At, BlockPos)> = Vec::new();
    find(&t, "rmc:border", |s| {
        if s.pieces[0].rotation != Rotation::None {
            return false;
        }
        let (c, o) = ((s.chunk.x, s.chunk.z), placed(s, [0, 0, 0]));
        assert_eq!((o.x, o.z), (c.0 * 16, c.1 * 16), "前提：没转的片从区块的西北角开始");
        let cols = five(c).map(|c| (c, t.column(c.0, c.1, 0).expect("原版地形不用等数据")));
        // 区块 `c` 里、和 `p` 同样位置的那一格
        let wet = |c: At, p: BlockPos| cols.iter().find(|k| k.0 == c).unwrap().1.get((p.x & 15) as usize, p.y, (p.z & 15) as usize) == water();
        let before = seen.len();
        for (i, p, q) in fences(o) {
            let out = (q.x >> 4, q.z >> 4);
            if wet(c, p) {
                continue;
            }
            if !wet(out, q) {
                seen.insert((i, false));
            } else if cols.iter().all(|k| k.0 == out || !wet(k.0, q)) {
                seen.insert((i, true));
            }
        }
        if seen.len() > before {
            chosen.push((c, o));
        }
        seen.len() == EDGES.len() * 2
    });

    // 两种次序各用一个新的生成器：先生成有栅栏的那个区块，先生成邻居
    let (first, last) = (with_pack(&pack), with_pack(&pack));
    for (c, o) in chosen {
        let mut order = five(c).to_vec();
        let own_first = Made::new(&first, &order);
        order.reverse();
        let own_last = Made::new(&last, &order);
        for (i, p, q) in fences(o) {
            // 原来就在水里的不看，`waterlogged_in_water` 查过
            if own_first.plain(p) == water() {
                continue;
            }
            let (side, wet) = (EDGES[i].0, own_first.plain(q) == water());
            assert_eq!(soaked(own_first.get(p)), fence(wet), "{side}边的 {p:?}，隔壁区块的 {q:?} 是水：{wet}");
            assert_eq!(own_last.get(p), own_first.get(p), "{side}边的 {p:?}：先生成隔壁区块，结果不该变");
        }
    }
}

// vanilla-structures / 结构放进第一次生成的列 / 挨着水的方块（一格接一格灌过去）
#[test]
fn waterlogged_through_another_fence() {
    // 三根叠着，从海底最上面一格往下；模板里先写下面的，所以每一遍只能多灌一根，要重复三遍
    let (_pack, t) = sea("chain", &[("chain", vec![(mid(0), DRY_FENCE), (mid(1), DRY_FENCE), (mid(2), DRY_FENCE)], -2, FLOOR, APPLY)]);
    let (s, made) = at_sea(&t, "chain", |s, water| {
        let cells = [0, 1, 2].map(|y| placed(s, mid(y)));
        water(cells[2].offset(0, 1, 0)) && cells.iter().all(|&p| !water(p) && !sides(p).iter().any(|n| water(n.1)))
    });
    let got = [2, 1, 0].map(|y| soaked(made.get(placed(&s, mid(y)))));
    assert_eq!(got[0], fence(true), "最上面那根挨着原有的水");
    assert_eq!(got[1], fence(true), "第二根只挨着第一根：第一根灌上以后也是水源");
    assert_eq!(got[2], fence(true), "第三根只挨着第二根：要一直重复到没有变化");
}

// vanilla-structures / 结构放进第一次生成的列 / 挨着水的方块（模板自己写的水不算）
#[test]
fn own_water_does_not_waterlog() {
    let under = |top: &'static str| vec![(mid(0), DRY_FENCE), (mid(1), top)];
    let (_pack, t) = sea(
        "own",
        &[
            ("plain", vec![(mid(0), DRY_FENCE)], 0, FLOOR, APPLY),
            ("water", under("minecraft:water[level=0]"), 0, FLOOR, APPLY),
            ("fence", under(WET_FENCE), 0, FLOOR, APPLY),
        ],
    );
    let above = |s: &StructureStart| placed(s, mid(1));
    // 三种都是：上面原来是水，四边没有水
    let only_above = |s: &StructureStart, water: &dyn Fn(BlockPos) -> bool| {
        let p = placed(s, mid(0));
        !water(p) && water(above(s)) && !sides(p).iter().any(|n| water(n.1))
    };

    let (s, made) = at_sea(&t, "plain", only_above);
    assert_eq!(soaked(made.get(placed(&s, mid(0)))), fence(true), "对照：上面的水是原有的，要灌上");

    let (s, made) = at_sea(&t, "water", only_above);
    assert_eq!(made.get(above(&s)), water(), "前提：上面是模板写的水");
    assert_eq!(soaked(made.get(placed(&s, mid(0)))), fence(false), "上面的水是模板自己写的，不算");

    let (s, made) = at_sea(&t, "fence", only_above);
    assert_eq!(soaked(made.get(above(&s))), fence(true), "前提：上面是模板写的、本来就含水的栅栏");
    assert_eq!(soaked(made.get(placed(&s, mid(0)))), fence(false), "模板里本来就写着含水的方块也是自己写的水，不算");

    // 自己写的水跳过，接着看别的方向
    let (s, made) = at_sea(&t, "water", |s, water| {
        let p = placed(s, mid(0));
        !water(p) && sides(p).iter().any(|n| water(n.1))
    });
    assert_eq!(made.get(above(&s)), water(), "前提：上面是模板写的水");
    assert_eq!(soaked(made.get(placed(&s, mid(0)))), fence(true), "上面是自己写的水，旁边还有原有的水，要灌上");
}

// vanilla-structures / 结构放进第一次生成的列 / 灌上水的营火和蜡烛
#[test]
fn waterlogging_puts_out_fire() {
    // `CampfireBlock.placeLiquid`、`CandleBlock.placeLiquid`：含水，`lit` 变成 false
    for (block, lit) in [
        ("campfire", "minecraft:campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]"),
        ("candle", "minecraft:candle[candles=1,lit=true,waterlogged=false]"),
    ] {
        let name = format!("minecraft:{block}");
        assert_eq!(soaked(known(lit)), (name.clone(), "false", "true"), "前提：引擎认得点着的 {block}");
        let one = || vec![(mid(0), lit)];
        let (_pack, t) = sea(
            block,
            &[("inside", one(), 3, FLOOR, APPLY), ("beside", one(), 0, FLOOR, APPLY), ("ignore", one(), 3, FLOOR, IGNORE), ("dry", one(), 1, SURFACE, APPLY)],
        );
        let state = |id: &str, inside: bool, above: bool| {
            let (s, made) = at_sea(&t, id, |s, water| {
                let p = placed(s, mid(0));
                water(p) == inside && water(p.offset(0, 1, 0)) == above && (inside || !sides(p).iter().any(|n| water(n.1)))
            });
            soaked(made.get(placed(&s, mid(0))))
        };
        let (out, burning) = ((name.clone(), "true", "false"), (name.clone(), "false", "true"));
        assert_eq!(state("inside", true, true), out, "{block} 放进原有的水里");
        assert_eq!(state("beside", false, true), out, "{block} 原来那一格是干的，上面是原有的水");
        assert_eq!(state("ignore", true, true), burning, "对照：不灌水时 {block} 照模板写的");
        assert_eq!(state("dry", false, false), burning, "对照：没挨着水的 {block} 照模板写的");
    }
}

/// 照 26.3 `BlockPileFeature.place` 和 `RotatedBlockProvider` 算干草堆（`minecraft:pile_hay`）：周围都是空气、
/// 脚下（`origin` 的下一层）全是整块时，写哪些格子、各朝哪个方向。
fn hay_pile(r: &mut WorldgenRandom, origin: BlockPos) -> BTreeMap<BlockPos, &'static str> {
    let mut out = BTreeMap::new();
    let (rx, rz) = (2 + r.next_int_bounded(2), 2 + r.next_int_bounded(2));
    for z in -rz..=rz {
        for y in 0..=1 {
            for x in -rx..=rx {
                let near = (x * x + z * z) as f32 <= r.next_float() * 10.0 - r.next_float() * 6.0;
                if !near && r.next_float() as f64 >= 0.031 {
                    continue;
                }
                let p = origin.offset(x, y, z);
                if y == 0 || out.contains_key(&p.offset(0, -1, 0)) {
                    // Direction.getRandom：下、上、北、南、西、东
                    out.insert(p, ["y", "y", "z", "z", "x", "x"][r.next_int_bounded(6) as usize]);
                }
            }
        }
    }
    out
}

// vanilla-structures / 结构放进第一次生成的列 / 地物片
#[test]
fn feature_piece_placed_once() {
    /// 引擎没有的方块，放一格在台子角上：证明"没放的"真的在数。
    const MISSING: &str = "minecraft:netherrack";
    const MIDDLE: [i32; 3] = [4, 0, 4];
    assert!(reg().default_of(MISSING).is_none(), "前提：引擎没有 {MISSING}（有了就换一种没有的）");
    // 9×9 的木板台子，上面三层空气；中间朝上的接口接一个干草堆，`start_jigsaw_name` 让它正好落在起点区块的角上，
    // 所以干草堆总是跨着四个区块
    let jigsaw = compound(&[
        ("id", "minecraft:jigsaw"),
        ("name", "rmc:middle"),
        ("target", "minecraft:bottom"),
        ("pool", "rmc:hay"),
        ("final_state", "minecraft:oak_planks"),
        ("joint", "rollable"),
    ]);
    let mut cells: Vec<Cell> = Vec::new();
    for (y, z, x) in (0..4).flat_map(|y| (0..9).flat_map(move |z| (0..9).map(move |x| (y, z, x)))) {
        cells.push(match [x, y, z] {
            MIDDLE => (MIDDLE, "minecraft:jigsaw[orientation=up_north]", Some(jigsaw.clone())),
            [0, 0, 0] => ([0, 0, 0], MISSING, None),
            p if y == 0 => (p, "minecraft:oak_planks", None),
            p => (p, "minecraft:air", None),
        });
    }
    let pack = new_pack("feature");
    pack.write("data/rmc/structure/stage.nbt", &template([9, 4, 9], &cells));
    pack.pool("stage", single("stage"));
    pack.pool("hay", json!({ "element_type": "minecraft:feature_pool_element", "feature": "minecraft:pile_hay", "projection": "rigid" }));
    pack.structure("stage", "stage", json!({ "start_jigsaw_name": "rmc:middle" }));
    pack.set("stage", &["stage"]);
    let first = with_pack(&pack);

    let chunks_of = |hay: &BTreeMap<BlockPos, &str>| hay.keys().map(|p| (p.x >> 4, p.z >> 4)).collect::<HashSet<At>>();
    let expected = |s: &StructureStart| hay_pile(&mut structure_random((s.chunk.x, s.chunk.z)), placed(s, MIDDLE).offset(0, 1, 0));
    let s = find(&first, "rmc:stage", |s| chunks_of(&expected(s)).len() >= 3);
    let c = (s.chunk.x, s.chunk.z);
    let middle = placed(&s, MIDDLE);
    assert_eq!((middle.x, middle.z), (c.0 * 16, c.1 * 16), "前提：接口正好在起点区块的角上");
    let texts: Vec<String> = s.pieces.iter().map(|p| p.element.text()).collect();
    assert_eq!(texts, ["single:rmc:stage", "feature:minecraft:pile_hay"], "前提：起始片上接了一个地物片");
    let want = expected(&s);

    // 一个从左上往右下生成；另一个是新建的生成器，倒着来，而且先生成有干草的邻居
    let forward = nine(c);
    let neighbor = chunks_of(&want).into_iter().filter(|n| *n != c).max().expect("前提：有干草落在邻居里");
    let mut backward = vec![neighbor];
    backward.extend(forward.iter().rev().filter(|n| **n != neighbor));
    assert_ne!(forward, backward);
    let second = with_pack(&pack);
    let (a, b) = (Made::new(&first, &forward), Made::new(&second, &backward));
    for n in &forward {
        assert!(differ(&a.0[n].0, &b.0[n].0).is_none(), "前提：没有结构的列 {n:?} 两次一样");
        assert_eq!(a.0[n].1, b.0[n].1, "列 {n:?} 的结果和生成的先后有关");
    }

    // 台子上方三层里：该有干草的每一格都是干草、方向也对，别的格子都是空气
    for (x, y, z) in (1..4).flat_map(|y| (0..9).flat_map(move |z| (0..9).map(move |x| (x, y, z)))) {
        let p = placed(&s, [x, y, z]);
        let id = want.get(&p).map_or(world::AIR, |axis| known(&format!("minecraft:hay_block[axis={axis}]")));
        assert_eq!(a.get(p), id, "{p:?} 该是 {}，实际 {}", world::name_of(id), world::name_of(a.get(p)));
    }
    // 计数里只有特意放的那种没有的方块，没有地物
    for t in [&first, &second] {
        let skipped: Vec<String> = t.structure_skipped().into_iter().filter(|(_, n)| *n > 0).map(|(name, _)| name).collect();
        assert_eq!(skipped, [MISSING], "没放的东西不对");
    }
}

// vanilla-structures / 结构放进第一次生成的列 / 箱子带战利品
#[test]
fn chests_carry_loot() {
    // 模板里照这个次序取种子；木桶没有战利品表，也要取一个（26.3 `StructureTemplate.placeInWorld`）
    let list: [([i32; 3], &str, Compound); 3] = [
        ([0, 0, 0], "minecraft:chest", compound(&[("id", "minecraft:chest"), ("LootTable", "minecraft:chests/village/village_armorer")])),
        ([2, 0, 0], "minecraft:barrel", compound(&[("id", "minecraft:barrel")])),
        ([4, 0, 0], "minecraft:chest", compound(&[("id", "minecraft:chest"), ("LootTable", "minecraft:chests/village/village_mason")])),
    ];
    let cells: Vec<Cell> = list.iter().map(|(p, n, nbt)| (*p, *n, Some(nbt.clone()))).collect();
    let pack = new_pack("loot");
    pack.write("data/rmc/structure/boxes.nbt", &template([5, 1, 1], &cells));
    pack.pool("boxes", single("boxes"));
    pack.structure("boxes", "boxes", json!({}));
    pack.set("boxes", &["boxes"]);
    let first = with_pack(&pack);

    // 一个区块里该有的数据：落在这个区块里的容器，照模板的次序各取一个种子
    let expected = |s: &StructureStart, c: At| -> Vec<BlockData> {
        let mut r = structure_random(c);
        let inside = list.iter().map(|(p, _, nbt)| (placed(s, *p), nbt)).filter(|(p, _)| (p.x >> 4, p.z >> 4) == c);
        inside.map(|(p, nbt)| BlockData { pos: [p.x, p.y, p.z], nbt: Arc::new(nbt.clone()), loot_seed: Some(r.next_long()) }).collect()
    };
    // 不转和转 90° 的整片在起点区块里，另外两种跨到邻居里（每个区块各从头取种子）
    let whole = |s: &StructureStart| matches!(s.pieces[0].rotation, Rotation::None | Rotation::Clockwise90);
    let (one, two) = (find(&first, "rmc:boxes", |s| whole(s)), find(&first, "rmc:boxes", |s| !whole(s)));
    let second = with_pack(&pack);
    for (s, chunks) in [(&one, 1), (&two, 2)] {
        let near = nine((s.chunk.x, s.chunk.z));
        assert_eq!(near.iter().filter(|c| !expected(s, **c).is_empty()).count(), chunks, "前提：三个容器落在 {chunks} 个区块里");
        let (a, b) = (Made::new(&first, &near), Made::new(&second, &near));
        for (p, name, _) in &list {
            assert_eq!(reg().block_ident(a.get(placed(s, *p))).as_str(), *name);
        }
        for c in &near {
            assert_eq!(a.0[c].1.entities, expected(s, *c), "列 {c:?} 的方块实体数据不对");
            assert_eq!(a.0[c].1.entities, b.0[c].1.entities, "再生成一次，列 {c:?} 的数据变了");
        }
    }

    // 其中一个箱子的位置玩家以前改过（列还没生成），然后第一次生成
    let c = (one.chunk.x, one.chunk.z);
    let changed = placed(&one, list[0].0);
    let key = cell(changed.x & 15, changed.y, changed.z & 15);
    let run = |edits: Edits| {
        let mut s = open(second.clone(), edits, Generated::default(), true);
        assert!(s.store.block_data.is_empty() && s.column(c.0, c.1).is_none(), "前提：这一列还没生成");
        drive(&mut s, c, &mut Vec::new());
        s
    };
    let all = expected(&one, c);
    // 对照：没改过时三份都排进来
    assert_eq!(run(Edits::new()).store.block_data, all);
    let s = run(HashMap::from([(c, Arc::new(ColumnEdits::from([(key, SAND)])))]));
    assert_eq!(s.store.block_data, all[1..], "改过的那一格不该有数据，别的照旧");
    let col = s.column(c.0, c.1).unwrap();
    let block = |p: BlockPos| col.get((p.x & 15) as usize, p.y, (p.z & 15) as usize);
    assert_eq!(block(changed), SAND, "改过的那一格变了");
    assert_eq!(reg().block_ident(block(placed(&one, list[2].0))).as_str(), "minecraft:chest", "没改过的箱子要在");
}

/// 只问选址时用的地形：`random_spread` 的选址用不到它。
struct Flat;

impl structure::Terrain for Flat {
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
    fn biome(&self, _: i32, _: i32, _: i32) -> &str {
        "minecraft:snowy_plains"
    }
}

// vanilla-structures / 读数据包和模组 jar 里的结构 / 还不支持的类型
#[test]
fn unsupported_structure_type_has_no_start() {
    let t = build(&["minecraft:igloos"], false, &[], &Generated::default());
    assert_eq!(sorted(&t), ["minecraft:igloos"], "前提：点了名的结构集启用了");
    let data = t.structure_data().expect("点了名就要读结构数据");
    assert!(data.structure_set("minecraft:igloos").is_some_and(|s| s.structures.iter().any(|(id, _)| &**id == "minecraft:igloo")), "前提：这个结构集放的是雪屋");

    // 选址选中、区块中间是雪原群系（雪屋的群系之一）的区块
    let state = ChunkGeneratorStructureState::new(data, &Flat, SEED);
    let snowy = |x: i32, z: i32| {
        let biome = t.biome(x * 16 + 8, 64, z * 16 + 8).expect("原版世界有群系");
        ["minecraft:snowy_plains", "minecraft:snowy_taiga", "minecraft:snowy_slopes"].contains(&biome.name())
    };
    let chosen: Vec<At> = (-512..512)
        .flat_map(|z| (-512..512).map(move |x| (x, z)))
        .filter(|&(x, z)| state.is_structure_chunk("minecraft:igloos", ChunkPos::new(x, z)) && snowy(x, z))
        .take(4)
        .collect();
    assert!(!chosen.is_empty(), "前提：有选址选中的雪原区块");

    for (x, z) in chosen {
        let starts: Vec<String> = t.structure_starts(x, z).iter().map(|s| s.structure.to_string()).collect();
        assert!(starts.is_empty(), "区块 ({x}, {z})：还不支持的类型不该有起点，实际 {starts:?}");
    }
    assert!(data.all_structure_ids().contains(&"minecraft:igloo"), "清单里还要有它");
    assert!(data.kind("minecraft:igloo").is_none(), "还不支持的类型");
}

// vanilla-extra-villages / 装上就有村庄 / 老世界装上
// 这里用登记处点名代替装模组（`vanilla_extra` 点的正是这个名字，mods/vanilla_extra 的「装和不装」里查）。
#[test]
fn old_world_then_villages() {
    let named = ["minecraft:villages"];
    let fresh = build(&named, true, &[], &Generated::default());
    let (_, at) = fresh.generator().locate_structure(&VILLAGES, [0, 0, 0], 100).expect("前提：附近有村庄");
    let start = (at[0] >> 4, at[2] >> 4);
    let village = fresh.structure_starts(start.0, start.1).pop().expect("前提：找到的位置是起点区块的角");
    let b = village.bounding_box;
    let covered: Vec<At> = (b.min.z >> 4..=b.max.z >> 4)
        .flat_map(|z| (b.min.x >> 4..=b.max.x >> 4).map(move |x| (x, z)))
        .filter(|c| fresh.structures(c.0, c.1).is_some_and(|d| !d.blocks.is_empty()))
        .collect();

    // 去过的一片（半径 RADIUS）偏在起点的一边，把起点所在的列包在边上；另一边留下离得够远、村庄盖到的列
    let far = |visited: &[At], c: &At| visited.iter().all(|v| (v.0 - c.0).abs().max((v.1 - c.1).abs()) >= 2);
    let (ca, unvisited) = [(RADIUS, 0), (-RADIUS, 0), (0, RADIUS), (0, -RADIUS)]
        .into_iter()
        .map(|(dx, dz)| (start.0 + dx, start.1 + dz))
        .map(|ca| (ca, covered.iter().copied().filter(|c| far(&around(ca), c)).collect::<Vec<At>>()))
        .max_by_key(|(_, list)| list.len())
        .unwrap();
    let visited = around(ca);
    assert!(visited.contains(&start), "前提：去过起点所在的列");
    assert!(visited.iter().any(|c| covered.contains(c)), "前提：去过的列里有村庄本来会盖到的");
    let &cb = unvisited.first().expect("前提：村庄盖到的列里有没去过、又不挨着去过的");

    // 没装的时候去过
    let mut none = Vec::new();
    let mut s = open(build(&[], true, &[], &Generated::default()), Edits::new(), Generated::default(), true);
    drive(&mut s, ca, &mut none);
    let before = snapshot(&s, ca);
    let (edits, generated) = save(&s, &visited);
    assert!(edits.is_empty() && s.store.block_data.is_empty(), "没装时不该有结构");
    drop(s);

    // 装上再开：去过的不变，也没有村庄的数据
    let mut s = open(build(&named, true, &[], &generated), edits, generated, true);
    drive(&mut s, ca, &mut none);
    assert_unchanged(&before, &s, "装上以后去过的列");
    assert!(visited.iter().all(|c| !s.edits().contains_key(c)), "去过的列多了改动");
    assert!(none.is_empty() && s.store.block_data.is_empty(), "去过的列又放了生物或方块实体的数据");

    // 没去过的列和一开始就装着的新世界一样，有村庄
    drive(&mut s, cb, &mut none);
    let mut new = open(fresh.clone(), Edits::new(), Generated::default(), true);
    drive(&mut new, cb, &mut Vec::new());
    let mut villages = 0;
    for c in around(cb).into_iter().filter(|c| far(&visited, c)) {
        let (now, want) = (s.column(c.0, c.1).unwrap(), new.column(c.0, c.1).unwrap());
        if let Some(d) = differ(&now, &want) {
            panic!("没去过的列 {c:?} 和装着的新世界不一样：{d}");
        }
        villages += (covered.contains(&c) && s.edits().get(&c).is_some_and(|e| !e.is_empty())) as usize;
    }
    assert!(villages > 0, "没去过的列里没有村庄");
    // 去过的列到最后也没变（走远以后可能已经卸了，再走回来看）
    drive(&mut s, ca, &mut none);
    assert_unchanged(&before, &s, "走过村庄再回来，去过的列");
}
