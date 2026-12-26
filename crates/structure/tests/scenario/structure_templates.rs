//! 能力 structure-templates 的场景测试：读模板、旋转、处理器。只用测试包和自己造的小模板，CI 上能跑；
//! 要读官方 jar 的两个场景在 `jar_structure_templates.rs`。

use crate::common;

use ::structure::nbt::{self, Compound, Tag};
use ::structure::processor::{StructurePlaceSettings, process_block_infos};
use ::structure::{BlockPos, BlockTable, BoundingBox, Pack, PiecePart, Rotation, StructureBlockInfo, StructureData, StructureTemplate, WorldView};
use common::*;
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

/// 官方 26.3 模板的 `DataVersion`。
const CURRENT: i32 = 5023;

// ---------- 造 NBT ----------

fn type_id(t: &Tag) -> u8 {
    match t {
        Tag::Byte(_) => 1,
        Tag::Short(_) => 2,
        Tag::Int(_) => 3,
        Tag::Long(_) => 4,
        Tag::Float(_) => 5,
        Tag::Double(_) => 6,
        Tag::ByteArray(_) => 7,
        Tag::String(_) => 8,
        Tag::List(_) => 9,
        Tag::Compound(_) => 10,
        Tag::IntArray(_) => 11,
        Tag::LongArray(_) => 12,
    }
}

fn put_string(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u16).to_be_bytes());
    out.extend(s.as_bytes());
}

fn put_compound(out: &mut Vec<u8>, c: &Compound) {
    for (name, value) in c {
        out.push(type_id(value));
        put_string(out, name);
        put_payload(out, value);
    }
    out.push(0);
}

fn put_payload(out: &mut Vec<u8>, t: &Tag) {
    match t {
        Tag::Byte(v) => out.extend(v.to_be_bytes()),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::String(v) => put_string(out, v),
        Tag::ByteArray(v) => {
            out.extend((v.len() as i32).to_be_bytes());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
        Tag::IntArray(v) => {
            out.extend((v.len() as i32).to_be_bytes());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
        Tag::LongArray(v) => {
            out.extend((v.len() as i32).to_be_bytes());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
        Tag::List(v) => {
            let element = v.first().map_or(0, type_id);
            assert!(v.iter().all(|x| type_id(x) == element), "列表里的类型要一样：{v:?}");
            out.push(element);
            out.extend((v.len() as i32).to_be_bytes());
            v.iter().for_each(|x| put_payload(out, x));
        }
        Tag::Compound(v) => put_compound(out, v),
    }
}

/// 没压缩的 NBT 文件：根是无名 compound。
fn encode(root: &Compound) -> Vec<u8> {
    let mut out = vec![10, 0, 0];
    put_compound(&mut out, root);
    out
}

fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(raw).unwrap();
    e.finish().unwrap()
}

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

fn map<const N: usize>(entries: [(&str, Tag); N]) -> Compound {
    entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn ints(v: [i32; 3]) -> Tag {
    Tag::List(v.into_iter().map(Tag::Int).collect())
}

/// 调色板的一项，26.3 的写法：`id` / `properties`。
fn entry(id: &str, properties: &[(&str, &str)]) -> Tag {
    named_entry("id", "properties", id, properties)
}

/// 调色板的一项，老写法：`Name` / `Properties`。
fn old_entry(id: &str, properties: &[(&str, &str)]) -> Tag {
    named_entry("Name", "Properties", id, properties)
}

fn named_entry(id_key: &str, properties_key: &str, id: &str, properties: &[(&str, &str)]) -> Tag {
    let mut c = map([(id_key, text(id))]);
    if !properties.is_empty() {
        c.insert(properties_key.into(), Tag::Compound(properties.iter().map(|(k, v)| (k.to_string(), text(v))).collect()));
    }
    Tag::Compound(c)
}

fn block(pos: [i32; 3], state: i32, data: Option<Compound>) -> Tag {
    let mut c = map([("pos", ints(pos)), ("state", Tag::Int(state))]);
    if let Some(data) = data {
        c.insert("nbt".into(), Tag::Compound(data));
    }
    Tag::Compound(c)
}

fn template(version: i32, size: [i32; 3], palette: Vec<Tag>, blocks: Vec<Tag>) -> Compound {
    map([
        ("DataVersion", Tag::Int(version)),
        ("size", ints(size)),
        ("palette", Tag::List(palette)),
        ("blocks", Tag::List(blocks)),
        ("entities", Tag::List(vec![])),
    ])
}

fn read(blocks: &BlockTable, root: &Compound) -> StructureTemplate {
    StructureTemplate::read(blocks, &gzip(&encode(root))).unwrap()
}

/// 唯一一个调色板的方块清单，一个方块一行。
fn lines(blocks: &BlockTable, t: &StructureTemplate) -> Vec<String> {
    assert_eq!(t.palettes.len(), 1);
    t.palettes[0].iter().map(|b| block_line(blocks, b, true)).collect()
}

// ---------- 看单次申请了多少内存 ----------

/// 记下每个线程单次申请过的最大内存。只看返回值查不出"先按文件声称的长度申请 2 GB 再报错"。
struct LargestAlloc;

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

fn note(size: usize) {
    let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
}

// SAFETY: 全部转给 System，只多记一个数；记数用的线程变量是常量初始化的，本身不申请内存。
unsafe impl GlobalAlloc for LargestAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        unsafe { System.realloc(p, layout, new_size) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}

#[global_allocator]
static ALLOC: LargestAlloc = LargestAlloc;

// ---------- 读结构模板 ----------

// 能力 structure-templates / 需求 读结构模板 / 场景 两种写法读出来一样
#[test]
fn both_palette_spellings_read_the_same() {
    let blocks = block_table();
    let build = |entry: fn(&str, &[(&str, &str)]) -> Tag| {
        template(
            CURRENT,
            [3, 2, 3],
            vec![entry("minecraft:oak_stairs", &[("facing", "east")]), entry("minecraft:stone", &[]), entry("minecraft:chest", &[])],
            // 故意打乱：读出来要按整方块、其他、带数据三段，每段按 y、x、z 排
            vec![
                block([0, 0, 0], 2, Some(map([("id", text("minecraft:chest"))]))),
                block([1, 1, 0], 1, None),
                block([0, 0, 1], 0, None),
                block([2, 0, 0], 1, None),
                block([0, 0, 2], 1, None),
            ],
        )
    };
    let new = read(&blocks, &build(entry));
    let old = read(&blocks, &build(old_entry));
    let expected = [
        "0 0 2 minecraft:stone -",
        "2 0 0 minecraft:stone -",
        "1 1 0 minecraft:stone -",
        "0 0 1 minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false] -",
        "0 0 0 minecraft:chest[facing=north,type=single,waterlogged=false] {\"id\":\"minecraft:chest\"}",
    ];
    assert_eq!(lines(&blocks, &new), expected, "id / properties");
    assert_eq!(lines(&blocks, &old), expected, "Name / Properties");
    assert_eq!(new.palettes, old.palettes);
    assert_eq!((new.size, old.size), (BlockPos::new(3, 2, 3), BlockPos::new(3, 2, 3)));
}

// 能力 structure-templates / 需求 读结构模板 / 场景 认不出的方块当空气
#[test]
fn unknown_block_becomes_air() {
    let blocks = block_table();
    for entry in [entry, old_entry] {
        let palette = vec![entry("minecraft:no_such_block", &[("facing", "east")]), entry("minecraft:stone", &[])];
        let t = read(&blocks, &template(CURRENT, [2, 1, 1], palette, vec![block([0, 0, 0], 0, None), block([1, 0, 0], 1, None)]));
        assert_eq!(lines(&blocks, &t), ["1 0 0 minecraft:stone -", "0 0 0 minecraft:air -"]);
    }
}

// 能力 structure-templates / 需求 读结构模板 / 场景 认不出的属性和值
#[test]
fn unknown_properties_and_values_are_ignored() {
    let blocks = block_table();
    for entry in [entry, old_entry] {
        let palette = vec![entry("minecraft:oak_stairs", &[("foo", "1"), ("facing", "up"), ("half", "top")])];
        let t = read(&blocks, &template(CURRENT, [1, 1, 1], palette, vec![block([0, 0, 0], 0, None)]));
        assert_eq!(lines(&blocks, &t), ["0 0 0 minecraft:oak_stairs[facing=north,half=top,shape=straight,waterlogged=false] -"]);
    }
}

// 能力 structure-templates / 需求 读结构模板 / 场景 老数据包里改过名的方块
#[test]
fn blocks_renamed_since_old_packs() {
    let blocks = block_table();
    let jigsaw = |final_state: &str| {
        map([
            ("id", text("minecraft:jigsaw")),
            ("name", text("t:a")),
            ("target", text("t:b")),
            ("pool", text("t:p")),
            ("final_state", text(final_state)),
        ])
    };
    let load = |version: i32| {
        let palette = vec![old_entry("minecraft:grass", &[]), old_entry("minecraft:chain", &[("axis", "x")]), old_entry("minecraft:jigsaw", &[("orientation", "north_up")])];
        let list = vec![
            block([0, 0, 0], 0, None),
            block([1, 0, 0], 1, None),
            block([2, 0, 0], 2, Some(jigsaw("minecraft:grass"))),
            block([3, 0, 0], 2, Some(jigsaw("minecraft:chain[axis=x]"))),
        ];
        let t = read(&blocks, &template(version, [4, 1, 1], palette, list));
        assert_eq!(t.palettes.len(), 1);
        t.palettes.into_iter().next().unwrap()
    };
    let states = |list: &[StructureBlockInfo]| list.iter().map(|b| blocks.text(b.state)).collect::<Vec<_>>();
    let data = |b: &StructureBlockInfo| b.nbt.as_deref().cloned().unwrap();

    let old = load(3465);
    const JIGSAW: &str = "minecraft:jigsaw[orientation=north_up]";
    assert_eq!(states(&old), ["minecraft:short_grass", "minecraft:iron_chain[axis=x,waterlogged=false]", JIGSAW, JIGSAW]);
    // 只改 final_state 的 id，方括号里的和别的数据都不动
    assert_eq!(data(&old[2]), jigsaw("minecraft:short_grass"));
    assert_eq!(data(&old[3]), jigsaw("minecraft:iron_chain[axis=x]"));

    // 按 DataVersion 判断：现在的版本里这两个名字就是认不出的方块
    let current = load(CURRENT);
    assert_eq!(states(&current), ["minecraft:air", "minecraft:air", JIGSAW, JIGSAW]);
    assert_eq!(data(&current[2]), jigsaw("minecraft:grass"));
    assert_eq!(data(&current[3]), jigsaw("minecraft:chain[axis=x]"));
}

// 能力 structure-templates / 需求 读结构模板 / 场景 老数据包里的床
#[test]
fn beds_in_old_packs_lose_their_data() {
    let blocks = block_table();
    let build = |version| {
        let bed = Some(map([("id", text("minecraft:bed"))]));
        template(version, [1, 1, 2], vec![old_entry("minecraft:white_bed", &[]), old_entry("minecraft:oak_stairs", &[])], vec![block([0, 0, 0], 0, bed), block([0, 0, 1], 1, None)])
    };
    let bed = "0 0 0 minecraft:white_bed[facing=north,occupied=false,part=foot]";
    let stairs = "0 0 1 minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false] -";
    assert_eq!(lines(&blocks, &read(&blocks, &build(3465))), [format!("{bed} -"), stairs.to_string()]);
    assert_eq!(lines(&blocks, &read(&blocks, &build(5023))), [stairs.to_string(), format!("{bed} {{\"id\":\"minecraft:bed\"}}")]);
}

// 能力 structure-templates / 需求 读结构模板 / 场景 太老的模板
#[test]
fn templates_older_than_1_16_are_read_with_a_warning() {
    let dir = TempDir::new("ancient");
    let build = |version| gzip(&encode(&template(version, [1, 1, 1], vec![old_entry("minecraft:stone", &[])], vec![block([0, 0, 0], 0, None)])));
    dir.write("data/w/structure/ancient.nbt", build(2230));
    dir.write("data/w/structure/release.nbt", build(2566));
    let data = open(&dir);
    for id in ["w:ancient", "w:release"] {
        let t = data.template(id).unwrap_or_else(|| panic!("{id} 读不出来：{:?}", data.warnings()));
        assert_eq!(lines(data.blocks(), t), ["0 0 0 minecraft:stone -"], "{id}");
    }
    let warnings = data.warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("w:ancient") && warnings[0].replace('\\', "/").contains("data/w/structure/ancient.nbt"), "{warnings:?}");
}

// 能力 structure-templates / 需求 读结构模板 / 场景 方块实体和实体的数据原样带着
#[test]
fn block_entity_and_entity_data_is_kept_verbatim() {
    let blocks = block_table();
    let chest = map([("LootTable", text("t:x")), ("Custom", Tag::Long(7))]);
    // 十二种类型都带上
    let everything = map([
        ("byte", Tag::Byte(-1)),
        ("short", Tag::Short(-300)),
        ("int", Tag::Int(1 << 30)),
        ("long", Tag::Long(i64::MIN)),
        ("float", Tag::Float(0.1)),
        ("double", Tag::Double(-0.1)),
        ("bytes", Tag::ByteArray(vec![1, -2, 3])),
        ("string", text("箱子 \"a\"")),
        ("list", Tag::List(vec![Tag::Short(1), Tag::Short(2)])),
        ("empty_list", Tag::List(vec![])),
        ("compound", Tag::Compound(map([("a", Tag::Compound(map([])))]))),
        ("ints", Tag::IntArray(vec![4, -5])),
        ("longs", Tag::LongArray(vec![6, -7])),
    ]);
    let cow = map([("id", text("minecraft:cow")), ("Health", Tag::Float(5.0))]);
    let mut root = template(
        CURRENT,
        [2, 1, 1],
        vec![entry("minecraft:chest", &[])],
        vec![block([0, 0, 0], 0, Some(chest.clone())), block([1, 0, 0], 0, Some(everything.clone()))],
    );
    let entity = map([
        ("pos", Tag::List(vec![Tag::Double(0.5), Tag::Double(1.0), Tag::Double(-0.25)])),
        ("blockPos", ints([0, 1, -1])),
        ("nbt", Tag::Compound(cow.clone())),
    ]);
    root.insert("entities".into(), Tag::List(vec![Tag::Compound(entity)]));

    let t = read(&blocks, &root);
    assert_eq!(t.palettes.len(), 1);
    let list = &t.palettes[0];
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].nbt.as_deref(), Some(&chest));
    assert_eq!(list[1].nbt.as_deref(), Some(&everything));
    assert_eq!(t.entities.len(), 1);
    assert_eq!(t.entities[0].pos, [0.5, 1.0, -0.25]);
    assert_eq!(t.entities[0].block_pos, BlockPos::new(0, 1, -1));
    assert_eq!(*t.entities[0].nbt, cow);
}

// 能力 structure-templates / 需求 读结构模板 / 场景 坏文件不崩
#[test]
fn broken_files_return_errors() {
    let blocks = block_table();
    // 单次申请的上限：坏文件都不到几 KB，解压器自己的缓冲区是几十 KB
    const LIMIT: usize = 1 << 20;
    let fails = |what: &str, file: &[u8]| {
        LARGEST.set(0);
        assert!(nbt::read_compressed(file).is_err(), "{what}：read_compressed 应该报错");
        assert!(StructureTemplate::read(&blocks, file).is_err(), "{what}：StructureTemplate::read 应该报错");
        let largest = LARGEST.get();
        assert!(largest <= LIMIT, "{what}：文件才 {} 字节，单次申请了 {largest} 字节", file.len());
    };
    let raw_fails = |what: &str, raw: &[u8]| {
        assert!(nbt::read(raw).is_err(), "{what}：read 应该报错");
        fails(what, &gzip(raw));
    };

    // 不是 gzip；同一份内容压缩了就读得出来
    let good = encode(&template(CURRENT, [1, 1, 1], vec![entry("minecraft:stone", &[])], vec![block([0, 0, 0], 0, None)]));
    let good_gzip = gzip(&good);
    assert!(StructureTemplate::read(&blocks, &good_gzip).is_ok());
    fails("没压缩的 NBT", &good);
    fails("文本文件", b"not a structure template at all");
    fails("空文件", b"");

    // 截断的 gzip
    fails("只剩一半的 gzip", &good_gzip[..good_gzip.len() / 2]);
    fails("只剩文件头的 gzip", &good_gzip[..10]);

    // 声称很长、其实只有 8 字节数据。(说法, 类型, 长度字段之前的字节, 长度字段声称多长, 如实的长度)
    let max = i32::MAX.to_be_bytes().to_vec();
    let len = |n: i32| n.to_be_bytes().to_vec();
    let cases: [(&str, u8, &[u8], Vec<u8>, Vec<u8>); 7] = [
        ("字节数组", 7, &[], max.clone(), len(8)),
        ("整数数组", 11, &[], max.clone(), len(2)),
        ("长整数数组", 12, &[], max.clone(), len(1)),
        ("字节列表", 9, &[1], max.clone(), len(8)),
        ("整数列表", 9, &[3], max.clone(), len(2)),
        ("compound 列表", 9, &[10], max.clone(), len(8)),
        ("字符串", 8, &[], u16::MAX.to_be_bytes().to_vec(), 8u16.to_be_bytes().to_vec()),
    ];
    for (what, kind, before, claimed, honest) in cases {
        let file = |length: &[u8], tail: &[u8]| [&[10, 0, 0, kind, 0, 1, b'a'], before, length, &[0; 8], tail].concat();
        let ok = nbt::read(&file(&honest, &[0]));
        assert!(ok.is_ok(), "{what}：长度如实写时应该读得出来，结果是 {ok:?}");
        raw_fails(&format!("长度极大的{what}"), &file(&claimed, &[]));
    }
    // 元素类型是"结束"的列表，每个元素 0 字节，读多少个都不会撞到文件尾
    raw_fails("长度极大的空类型列表", &[&[10, 0, 0, 9, 0, 1, b'a', 0][..], &max, &[0]].concat());

    // 嵌套；100 层读得出来，说明 600 层报错是因为太深，不是造错了
    let lists = |depth: usize| {
        let mut raw = vec![10, 0, 0, 9, 0, 1, b'a'];
        for _ in 1..depth {
            raw.extend([9, 0, 0, 0, 1]);
        }
        raw.extend([0, 0, 0, 0, 0]);
        raw.push(0);
        raw
    };
    let compounds = |depth: usize| {
        let mut raw = vec![10, 0, 0];
        for _ in 0..depth {
            raw.extend([10, 0, 1, b'a']);
        }
        raw.extend(vec![0; depth + 1]);
        raw
    };
    assert!(nbt::read(&lists(100)).is_ok());
    assert!(nbt::read(&compounds(100)).is_ok());
    raw_fails("嵌套 600 层的列表", &lists(600));
    raw_fails("嵌套 600 层的 compound", &compounds(600));
}

// 能力 structure-templates / 需求 读结构模板 / 场景 官方 jar 的模板全部读得出来（这里核对测试包里的，官方的在 jar_structure_templates.rs）
#[test]
fn test_pack_templates_match_vanilla() {
    let data = pack_data();
    let text = dump("pack.txt");
    let expected = section(&text, "");
    let actual: Vec<String> = data
        .template_ids()
        .into_iter()
        .map(|id| {
            let t = data.template(id).unwrap_or_else(|| panic!("{id} 读不了：{:?}", data.warnings()));
            let mut h = LineHash::default();
            for palette in &t.palettes {
                h.line("palette");
                for b in palette {
                    h.line(&block_line(data.blocks(), b, true));
                }
            }
            format!("{id}|{}|{}|{}|{}|{}", pos_text(t.size), t.palettes.len(), t.palettes.first().map_or(0, Vec::len), t.entities.len(), h.text())
        })
        .collect();
    assert_eq!(expected.len(), 16);
    assert_same_lines(&expected, &actual);
}

/// 逐行比，失败时只列出不一样的行。
fn assert_same_lines(expected: &[&str], actual: &[String]) {
    assert_eq!(expected.len(), actual.len(), "行数不一样");
    let bad: Vec<String> = expected.iter().zip(actual).filter(|(e, a)| *e != a).map(|(e, a)| format!("原版 {e}\n我们 {a}")).collect();
    assert!(bad.is_empty(), "{} 行里 {} 行和原版不一样：\n{}", expected.len(), bad.len(), bad.join("\n"));
}

// ---------- 旋转 ----------

// 能力 structure-templates / 需求 旋转 / 场景 位置和包围盒
#[test]
fn positions_and_bounding_box_rotate() {
    let data = pack_data();
    let world = TestWorld::new(data.blocks(), 0);
    let corners = vec![block([0, 0, 0], 0, None), block([1, 0, 1], 0, None), block([2, 1, 4], 0, None)];
    let t = read(data.blocks(), &template(CURRENT, [3, 2, 5], vec![entry("minecraft:stone", &[])], corners));
    let position = BlockPos::new(10, 64, 20);
    // 旋转、包围盒、模板里 (1,0,1) 和 (2,1,4) 转到哪；(0,0,0) 总在 position
    let cases = [
        (Rotation::None, BoundingBox::new(10, 64, 20, 12, 65, 24), BlockPos::new(11, 64, 21), BlockPos::new(12, 65, 24)),
        (Rotation::Clockwise90, BoundingBox::new(6, 64, 20, 10, 65, 22), BlockPos::new(9, 64, 21), BlockPos::new(6, 65, 22)),
        (Rotation::Clockwise180, BoundingBox::new(8, 64, 16, 10, 65, 20), BlockPos::new(9, 64, 19), BlockPos::new(8, 65, 16)),
        (Rotation::Counterclockwise90, BoundingBox::new(10, 64, 18, 14, 65, 20), BlockPos::new(11, 64, 19), BlockPos::new(14, 65, 18)),
    ];
    for (rotation, bounding_box, middle, far) in cases {
        assert_eq!(t.bounding_box(position, rotation), bounding_box, "{rotation:?}");
        let settings = StructurePlaceSettings { rotation, bounding_box: None, processors: vec![] };
        let placed: Vec<BlockPos> = process_block_infos(&data, &world, &t, position, position, &settings).iter().map(|b| b.pos).collect();
        assert_eq!(placed, [position, middle, far], "{rotation:?}");
    }
}

// 能力 structure-templates / 需求 旋转 / 场景 每个方块状态的旋转
#[test]
fn every_block_state_rotates_like_vanilla() {
    let blocks = block_table();
    let expected = block_lines();
    assert_eq!(blocks.block_count(), expected.len());
    assert!(expected.len() > 1000, "方块表只有 {} 个方块", expected.len());
    let mut bad = Vec::new();
    for line in &expected {
        let id = &line.def.id;
        let b = blocks.block(id).unwrap_or_else(|| panic!("没有 {id}"));
        let mut h = LineHash::default();
        for rotation in [Rotation::Clockwise90, Rotation::Clockwise180, Rotation::Counterclockwise90] {
            for i in 0..blocks.state_count(b) {
                let turned = blocks.rotate(blocks.state_of(b, i), rotation);
                assert_eq!(blocks.block_of(turned), b, "{id} 第 {i} 个状态 {rotation:?} 转成了别的方块");
                h.line(&blocks.index_in_block(turned).to_string());
            }
        }
        if h.text() != line.rotation_hash {
            let properties: Vec<&str> = line.def.properties.iter().map(|p| p.0.as_str()).collect();
            bad.push(format!("{id}（属性 {}）：原版 {}，我们 {}", properties.join("、"), line.rotation_hash, h.text()));
        }
    }
    assert!(bad.is_empty(), "{} 个方块的旋转和原版不一样：\n{}", bad.len(), bad.join("\n"));
}

// ---------- 处理器 ----------

// 能力 structure-templates / 需求 处理器 / 场景 每种处理器
#[test]
fn every_processor_matches_vanilla() {
    let data = pack_data();
    let world = TestWorld::new(data.blocks(), -4172144997902289642);

    // 规格点名的 11 种，各在哪个列表里
    let kinds = [
        ("block_ignore", "block_ignore"),
        ("block_rot", "block_rot"),
        ("rule", "rule"),
        ("capped", "capped"),
        ("gravity", "gravity"),
        ("protected_blocks", "protected"),
        ("lava_submerged_block", "lava"),
        ("blackstone_replace", "blackstone"),
        ("block_age", "block_age"),
        ("jigsaw_replacement", "jigsaw_replacement"),
        ("nop", "nop"),
    ];

    let dumped = dump("pack.txt");
    let expected = section(&dumped, "processors");
    let mut covered: BTreeMap<&str, BTreeSet<(&str, &str)>> = BTreeMap::new();
    let mut actual = Vec::new();
    for line in &expected {
        let f: Vec<&str> = line.split('|').collect();
        assert_eq!(f.len(), 6, "{line}");
        covered.entry(f[0]).or_default().insert((f[2], f[3]));
        let list = data.processor_list(f[0]).unwrap_or_else(|| panic!("没有处理器列表：{line}"));
        let t = data.template(f[1]).unwrap_or_else(|| panic!("没有模板：{line}"));
        let (position, rotation) = (parse_pos(f[2]), parse_rotation(f[3]));
        let settings = StructurePlaceSettings { rotation, bounding_box: None, processors: list.iter().collect() };
        let mut h = LineHash::default();
        for mut b in process_block_infos(&data, &world, t, position, position.offset(3, -1, 2), &settings) {
            b.state = data.blocks().rotate(b.state, rotation);
            h.line(&block_line(data.blocks(), &b, true));
        }
        actual.push(format!("{}|{}|{}|{}|{}", f[0], f[1], f[2], f[3], h.counted()));
    }

    // 测试包自己的 16 个列表都核对了，每个 4 个位置 × 4 种旋转
    let own: Vec<&str> = data.processor_list_ids().into_iter().filter(|id| id.starts_with("t:")).collect();
    assert_eq!(own.len(), 16);
    assert_eq!(covered.keys().copied().collect::<Vec<_>>(), own);
    for (id, spots) in &covered {
        assert_eq!(spots.len(), 16, "{id} 的位置和旋转不全");
    }
    for (kind, list) in kinds {
        assert!(covered.contains_key(format!("t:{list}").as_str()), "{kind} 没有核对到");
        let path = data_dir().join(format!("pack/data/t/worldgen/processor_list/{list}.json"));
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains(&format!("\"processor_type\": \"minecraft:{kind}\"")), "{} 里没有 {kind}", path.display());
    }
    assert_same_lines(&expected, &actual);
}

/// 自己造的数据包（命名空间 `w`）：带上到处要引用的两个空文件，和一个 8×1×8 的石头模板 `w:slab`。
fn small_pack(name: &str) -> TempDir {
    let dir = TempDir::new(name);
    write_json(&dir, "minecraft/worldgen/template_pool/empty", json!({"elements": [], "fallback": "minecraft:empty"}));
    write_json(&dir, "minecraft/worldgen/processor_list/empty", json!({"processors": []}));
    let stones = (0..64).map(|i| block([i / 8, 0, i % 8], 0, None)).collect();
    let slab = template(CURRENT, [8, 1, 8], vec![entry("minecraft:stone", &[])], stones);
    dir.write("data/w/structure/slab.nbt", gzip(&encode(&slab)));
    dir
}

fn write_json(dir: &TempDir, path: &str, value: serde_json::Value) {
    dir.write(&format!("data/{path}.json"), value.to_string());
}

/// 同名的一个模板池和一个从它开始、只有起始片的结构；池里只有 `w:slab`，处理器照给的写。
fn write_pool_and_structure(dir: &TempDir, name: &str, processors: serde_json::Value) {
    let element = json!({"element_type": "minecraft:single_pool_element", "location": "w:slab", "processors": processors, "projection": "rigid"});
    write_json(dir, &format!("w/worldgen/template_pool/{name}"), json!({"fallback": "minecraft:empty", "elements": [{"element": element, "weight": 1}]}));
    let structure = json!({
        "type": "minecraft:jigsaw",
        "biomes": ["minecraft:plains"],
        "spawn_overrides": {},
        "step": "surface_structures",
        "start_pool": format!("w:{name}"),
        // 深度 0 的结构原版一片都不放（JigsawPlacement.addPieces），所以写 1
        "size": 1,
        "start_height": {"absolute": 0},
        "use_expansion_hack": false,
        "max_distance_from_center": 80,
        "project_start_to_heightmap": "WORLD_SURFACE_WG",
    });
    write_json(dir, &format!("w/worldgen/structure/{name}"), structure);
}

fn open(dir: &TempDir) -> StructureData {
    StructureData::load(block_table(), vec![Pack::open(&dir.0).unwrap()])
}

/// 生成 `w:<name>`，取出唯一一片的方块；`list` 是应该等价的处理器列表，用它直接处理同一个模板算出对照。
fn generate_and_expect(data: &StructureData, world: &dyn WorldView, name: &str, list: &str) -> (Vec<StructureBlockInfo>, Vec<StructureBlockInfo>) {
    let id = format!("w:{name}");
    let structure = data.structure(&id).unwrap_or_else(|| panic!("没有结构 {id}：{:?}", data.warnings()));
    let start = structure
        .generate(data, &TestTerrain::Hills, 1, ::structure::ChunkPos::new(-7, 13), &|_| true)
        .unwrap_or_else(|| panic!("{id} 没生成出来"));
    assert_eq!(start.pieces.len(), 1, "{id}");
    let piece = &start.pieces[0];
    let mut parts = piece.parts(data, world, start.reference_pos(), None);
    assert_eq!(parts.len(), 1, "{id}");
    let PiecePart::Template { blocks, .. } = parts.remove(0) else { panic!("{id} 应该是模板") };

    let processors = data.processor_list(list).unwrap_or_else(|| panic!("没有处理器列表 {list}"));
    let settings = StructurePlaceSettings { rotation: piece.rotation, bounding_box: None, processors: processors.iter().collect() };
    let mut expected = process_block_infos(data, world, data.template("w:slab").unwrap(), piece.position, start.reference_pos(), &settings);
    for b in &mut expected {
        b.state = data.blocks().rotate(b.state, piece.rotation);
    }
    (blocks, expected)
}

// 能力 structure-templates / 需求 处理器 / 场景 处理器列表的两种写法
#[test]
fn processor_list_spellings_are_equivalent() {
    let dir = small_pack("processor-spellings");
    let list = json!([{"processor_type": "minecraft:block_rot", "integrity": 0.5}, {"processor_type": "minecraft:blackstone_replace"}]);
    // 列表文件本身也有两种写法
    write_json(&dir, "w/worldgen/processor_list/object_file", json!({"processors": list.clone()}));
    write_json(&dir, "w/worldgen/processor_list/array_file", list.clone());
    write_pool_and_structure(&dir, "by_id", json!("w:object_file"));
    write_pool_and_structure(&dir, "by_id_array", json!("w:array_file"));
    write_pool_and_structure(&dir, "object", json!({"processors": list.clone()}));
    write_pool_and_structure(&dir, "array", list);

    let data = open(&dir);
    assert_eq!(data.warnings(), Vec::<String>::new());
    let world = TestWorld::new(data.blocks(), 1);
    let (by_id, expected) = generate_and_expect(&data, &world, "by_id", "w:object_file");
    assert_eq!(by_id, expected, "by_id");
    // 两个处理器都真的跑了：石头全换成磨制黑石，64 块里掉了一部分
    assert!(by_id.iter().all(|b| data.blocks().text(b.state) == "minecraft:polished_blackstone"), "{by_id:?}");
    assert!((1..64).contains(&by_id.len()), "剩 {} 块", by_id.len());
    for name in ["by_id_array", "object", "array"] {
        let (blocks, _) = generate_and_expect(&data, &world, name, "w:object_file");
        assert_eq!(blocks, by_id, "{name} 和 by_id 不一样");
    }
}

// 能力 structure-templates / 需求 处理器 / 场景 不认识的处理器
#[test]
fn unknown_processor_only_drops_what_uses_it() {
    let dir = small_pack("unknown-processor");
    write_json(&dir, "w/worldgen/processor_list/broken", json!({"processors": [{"processor_type": "nobody:thing"}]}));
    write_json(&dir, "w/worldgen/processor_list/fine", json!({"processors": [{"processor_type": "minecraft:blackstone_replace"}]}));
    write_pool_and_structure(&dir, "uses_broken", json!("w:broken"));
    write_pool_and_structure(&dir, "uses_fine", json!("w:fine"));

    let data = open(&dir);
    let warnings = data.warnings();
    let named = |w: &&String| w.contains("nobody:thing") && w.replace('\\', "/").contains("data/w/worldgen/processor_list/broken.json");
    assert_eq!(warnings.iter().filter(named).count(), 1, "要有一条警告同时写明处理器和文件：{warnings:?}");

    assert_eq!(data.processor_list_ids(), ["minecraft:empty", "w:fine"]);
    assert!(data.processor_list("w:broken").is_none());
    assert_eq!(data.pool_ids(), ["minecraft:empty", "w:uses_fine"]);
    assert!(data.pool("w:uses_broken").is_none());

    // 别的照常
    let world = TestWorld::new(data.blocks(), 1);
    let (blocks, expected) = generate_and_expect(&data, &world, "uses_fine", "w:fine");
    assert_eq!(blocks, expected);
    assert_eq!(blocks.len(), 64);
    assert!(blocks.iter().all(|b| data.blocks().text(b.state) == "minecraft:polished_blackstone"));
}
