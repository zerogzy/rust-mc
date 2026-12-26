//! 场景测试：一列区块怎么上线路、怎么还原，按什么次序和快慢发（能力 chunk-wire，一个场景一个测试）。
//!
//! 这里的都不读本机文件。要官方 jar 的在 `scenario_chunk_wire_vanilla.rs`；「一列只编码一次」和「确认不排在区块后面」要包表和
//! 连接，在 `crates/protocol/tests/scenario_chunk_wire.rs`。

use real_earth::stub::{self, Stub};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use world::climate::Band;
use world::generated::Generated;
use world::section::Section;
use world::terrain_gen::{Terrain, buried};
use world::wire::{BatchPace, BlockName, Changes, Inbox, Incoming, Names, Outgoing, Sender, Update, View, decode, decode_raw, encode, encode_raw};
use world::worldgen::{Builder, JsonFile};
use world::{AIR, BEDROCK, BlockId, Column, DIRT, GRASS, LevelHeight, SAND, STONE, reg};

type At = (i32, i32);

// ---------------- 辅助 ----------------

fn height(min_y: i32, rows: i32) -> LevelHeight {
    LevelHeight::new(min_y, rows).expect("测试里的高度要合法")
}

/// `n` 种不同的方块（不含空气），各取第一个状态。
fn kinds(n: usize) -> Vec<BlockId> {
    let v: Vec<BlockId> = reg().blocks.iter().map(|b| b.base).filter(|&b| b != AIR).take(n).collect();
    assert_eq!(v.len(), n, "前提：登记的方块有 {n} 种");
    v
}

/// 一段里轮流放这几种方块。
fn mixed(of: &[BlockId]) -> Option<Arc<Section>> {
    Some(Arc::new(Section::from_fn(|i| of[i % of.len()])))
}

fn same_blocks(what: &str, got: &Column, want: &Column) {
    assert_eq!(got.height, want.height, "{what}：世界高度");
    for y in want.height.ys() {
        for i in 0..256 {
            let (x, z) = (i & 15, i >> 4);
            assert_eq!(got.get(x, y, z), want.get(x, y, z), "{what}：({x}, {y}, {z})");
        }
    }
}

/// 固定种子的随机数（SplitMix64）。
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    /// 0 到 `n` - 1。
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ---------------- 一列带着群系 ----------------

/// 能力 chunk-wire / 需求「一列带着群系」/ 场景「没有群系的世界」
#[test]
fn world_without_biomes_keeps_climate() {
    let names = Names::local(None);
    let (out, inc) = (Outgoing::new(&names), Incoming::new(&names).unwrap());
    // 超平坦的气候是默认的平原；再拿一个气候不一样的、同样没有群系的世界，免得还原时写死成平原也能过
    let desert = stub::terrain(Stub::flat(70, SAND, "BWh"), None, &Generated::default());
    assert_ne!(desert.climate(3, -5), Terrain::flat().climate(3, -5), "前提：两个世界的气候不一样");
    for (what, t) in [("超平坦", Terrain::flat()), ("沙漠平地", desert)] {
        let col = t.column(3, -5, 0).expect("不用等数据");
        assert!(col.biomes.is_none(), "{what}：生成的列不该有群系");
        let (got, climate) = decode(&encode(&t, (3, -5), &col, &out), (3, -5), t.height(), &inc).unwrap_or_else(|e| panic!("{what}：{e}"));
        assert!(got.biomes.is_none(), "{what}：还原出来不该有群系");
        assert_eq!(climate, t.climate(3, -5), "{what}：气候");
    }
}

// ---------------- 一列编码再还原 ----------------

/// 能力 chunk-wire / 需求「一列编码再还原」/ 场景「还原出一样的列」
#[test]
fn columns_round_trip() {
    let names = Names::local(None);
    let (out, inc) = (Outgoing::new(&names), Incoming::new(&names).unwrap());
    let flat = Terrain::flat();
    let last = names.blocks.iter().map(|b| b.base + b.count - 1).max().unwrap();

    // 最低、最高的一段都有东西，中间有空的；种数取在位宽变化的两边
    let tall = |h: LevelHeight| {
        let mut c = Column::with_height(h);
        let n = h.sections();
        for (i, kinds_in) in [(0, 2), (1, 16), (2, 17), (4, 256), (5, 257), (n - 1, 3)] {
            c.sections[i] = mixed(&kinds(kinds_in));
        }
        c.set(15, h.max_y(), 15, last);
        c.set(0, h.min_y(), 0, BEDROCK);
        c
    };
    let mut many = Column::empty();
    many.sections[3] = mixed(&kinds(300));

    let cases = [
        ("空列", Column::empty()),
        ("超平坦", Column::clone(&flat.column(0, 0, 0).unwrap())),
        ("一段 300 种方块", many),
        ("-64 到 319", tall(height(-64, 384))),
        ("0 到 2047", tall(height(0, 2048))),
    ];
    for (what, col) in cases {
        let col = Arc::new(col);
        let (got, _) = decode(&encode(&flat, (-2, 9), &col, &out), (-2, 9), col.height, &inc).unwrap_or_else(|e| panic!("{what}：{e}"));
        same_blocks(what, &got, &col);
    }
}

/// 能力 chunk-wire / 需求「一列编码再还原」/ 场景「埋着的矿已经放好」
#[test]
fn hidden_ores_are_placed_before_sending() {
    let file = |id: &str, json| JsonFile { id: id.into(), at: id.into(), json };
    let ore = json!({
        "type": "minecraft:ore", "size": 12, "discard_chance_on_air_exposure": 0.0,
        "targets": [{"target": {"predicate_type": "minecraft:block_match", "block": "minecraft:stone"}, "state": "minecraft:gold_block"}]
    });
    let placed = json!({"feature": "rmc_test:ore", "placement": [
        {"type": "minecraft:count", "count": 12}, {"type": "minecraft:in_square"},
        {"type": "minecraft:height_range", "height": {"type": "minecraft:uniform", "min_inclusive": {"above_bottom": 0}, "max_inclusive": {"absolute": 63}}}
    ]});
    let mut b = Builder::new(reg(), &[], &[file("rmc_test:ore", ore)], &[file("rmc_test:ore", placed)]);
    for band in Band::ALL {
        b.add(band, 6, "rmc_test:ore");
    }
    let t = stub::terrain(Stub::flat(200, STONE, "Cfb"), b.finish(), &Generated::default());
    let gold = reg().default_of("gold_block").unwrap();
    let golds = |c: &Column| -> BTreeSet<(usize, i32, usize)> {
        c.height.ys().flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4))).filter(|&(x, y, z)| c.get(x, y, z) == gold).collect()
    };
    let hidden = |c: &Column| -> Vec<usize> { (0..c.height.sections()).filter(|&i| buried(&c.sections[i])).collect() };

    let names = Names::local(None);
    let (out, inc) = (Outgoing::new(&names), Incoming::new(&names).unwrap());
    let at = (5, 3);
    let col = t.column(at.0, at.1, 0).unwrap();
    let before = Column::clone(&col);
    assert!(!hidden(&before).is_empty(), "前提：地底还埋着");

    let bytes = encode(&t, at, &col, &out);

    // 原来那一列没有动
    assert_eq!(hidden(&col), hidden(&before), "编码以后，原来那一列埋着的段变了");
    same_blocks("原来的列", &col, &before);

    // 在原来的世界里全部挖开
    let mut open = before.clone();
    t.unearth(&mut open, at.0, at.1, u128::MAX);
    assert!(golds(&open).len() > golds(&before).len() + 100, "前提：挖开以后多出一批矿");

    let (got, _) = decode(&bytes, at, t.height(), &inc).unwrap();
    assert_eq!(golds(&got), golds(&open), "矿的位置");
    same_blocks("还原出来的列", &got, &open);
}

/// 测试自己写的 VarInt，和被测代码无关。
fn var(mut v: u32) -> Vec<u8> {
    let mut o = Vec::new();
    while v >= 128 {
        o.push(v as u8 | 128);
        v >>= 7;
    }
    o.push(v as u8);
    o
}

/// 照 design.md D2 手写一组格子：位宽，调色板（None = 直接写编号），每个 u64 都是 `word`。
fn cells(n: usize, bits: u8, palette: Option<&[u32]>, word: u64) -> Vec<u8> {
    let mut o = vec![bits];
    if let Some(p) = palette {
        o.extend(var(p.len() as u32));
        p.iter().for_each(|&v| o.extend(var(v)));
    }
    let per = 64 / (bits as usize).clamp(1, 64);
    (0..n.div_ceil(per)).for_each(|_| o.extend(word.to_be_bytes()));
    o
}

/// 能力 chunk-wire / 需求「一列编码再还原」/ 场景「坏数据」
#[test]
fn bad_bytes_are_errors() {
    let names = Names { biomes: (0..12).map(|i| format!("rmc_test:biome_{i:02}")).collect(), ..Names::local(None) };
    let (out, inc) = (Outgoing::new(&names), Incoming::new(&names).unwrap());
    let at = (2, -3);
    /// 没压的和压过的都要报错。
    fn both(what: &str, raw: &[u8], at: At, h: LevelHeight, inc: &Incoming) {
        assert!(decode_raw(raw, at, h, inc).is_err(), "{what}：没压的应当报错");
        assert!(decode(&lz4_flex::compress_prepend_size(raw), at, h, inc).is_err(), "{what}：压过的应当报错");
    }

    // ---- 截断、多出字节：三段，把直接写编号、调色板、整段一种都用上，群系也一样
    let h = height(-16, 48);
    let mut col = Column::with_height(h);
    // 编号小，直接写编号时一格只要 9 位：下面每个位置都要截一次，字节少才跑得快
    col.sections[0] = mixed(&(1..=300).collect::<Vec<BlockId>>());
    col.sections[1] = mixed(&kinds(20));
    let key = |i: usize| levelgen::BiomeKey::of(&names.biomes[i]);
    let biome = |x: usize, y: usize, z: usize| key([(x + y % 4 * 4 + z) % 12, x, 7][y / 4]);
    col.biomes = Some(Arc::new(levelgen::ChunkBiomes::from_fn([at.0 * 4, h.min_y() >> 2, at.1 * 4], h.height() / 4, biome)));
    let col = Arc::new(col);
    let flat = Terrain::flat();
    let raw = encode_raw(&col, flat.climate(at.0, at.1), &out);
    let packed = encode(&flat, at, &col, &out);
    for (what, got) in [("没压的", decode_raw(&raw, at, h, &inc)), ("压过的", decode(&packed, at, h, &inc))] {
        let (got, _) = got.unwrap_or_else(|e| panic!("前提：正确的字节要能还原，{what}：{e}"));
        same_blocks(what, &got, &col);
        let b = got.biomes.expect("有群系");
        for (y, z, x) in (0..12).flat_map(|y| (0..4).flat_map(move |z| (0..4).map(move |x| (y, z, x)))) {
            assert!(b.local(x, (h.min_y() >> 2) + y as i32, z) == biome(x, y, z), "{what}：群系 ({x}, {y}, {z})");
        }
    }
    for n in 0..raw.len() {
        assert!(decode_raw(&raw[..n], at, h, &inc).is_err(), "没压的截到 {n} 字节（一共 {}）应当报错", raw.len());
    }
    for n in 0..packed.len() {
        assert!(decode(&packed[..n], at, h, &inc).is_err(), "压过的截到 {n} 字节（一共 {}）应当报错", packed.len());
    }
    let tails = (0..=255u8).map(|b| vec![b]).chain([vec![0; 2], vec![0; 3], vec![1, 0, 0], vec![0; 16], vec![255; 16]]);
    for tail in tails {
        both(&format!("末尾多出 {tail:?}"), &[&raw[..], &tail].concat(), at, h, &inc);
        assert!(decode(&[&packed[..], &tail].concat(), at, h, &inc).is_err(), "压过的字节末尾多出 {tail:?} 应当报错");
    }

    // ---- 改成超出范围的数：手写一段高的列，每次只错一处
    let h = height(0, 16);
    let end = names.blocks.iter().map(|b| b.base + b.count).max().unwrap();
    let head = |temp: f32, lapse: f32, flags: u8| [&temp.to_be_bytes()[..], &lapse.to_be_bytes(), &80i32.to_be_bytes(), &[flags]].concat();
    let whole = |blocks: Vec<u8>, biomes: Vec<u8>| [head(0.8, 0.001, 2), blocks, biomes].concat();
    let blocks = || cells(4096, 4, Some(&[AIR, STONE]), 0x1010_1010_1010_1010);
    let biomes = || cells(64, 1, Some(&[0, 11]), 0);
    let twice = |v: u32| (v as u64) << 32 | v as u64;

    // 前提：没错的都能还原，错的那些才是因为那一处
    let good = [
        ("调色板", whole(blocks(), biomes())),
        ("整段一种", whole([vec![0], var(STONE)].concat(), [vec![0], var(11)].concat())),
        ("直接写编号", whole(cells(4096, 32, None, twice(end - 1)), cells(64, 4, None, 0xBBBB_BBBB_BBBB_BBBB))),
    ];
    for (what, raw) in good {
        if let Err(e) = decode_raw(&raw, at, h, &inc) {
            panic!("前提：手写的字节是对的，{what}：{e}");
        }
    }
    let (hand, _) = decode_raw(&whole(blocks(), biomes()), at, h, &inc).unwrap();
    assert_eq!([hand.get(0, 0, 0), hand.get(1, 0, 0)], [AIR, STONE], "前提：手写的字节还原出来的方块");

    let many = |n: usize| kinds(n);
    let huge = |bits: u8, n: u32| [vec![bits], var(n), vec![0; 64]].concat();
    let bad: Vec<(String, Vec<u8>)> = [
        // 位宽
        ("方块的位宽 33", whole(cells(4096, 33, None, 0), biomes())),
        ("方块的位宽 64", whole(cells(4096, 64, None, 0), biomes())),
        ("方块的位宽 255", whole(cells(4096, 255, None, 0), biomes())),
        ("群系的位宽 33", whole(blocks(), cells(64, 33, None, 0))),
        ("群系的位宽 255", whole(blocks(), cells(64, 255, None, 0))),
        // 调色板长度
        ("方块的调色板是空的", whole(cells(4096, 4, Some(&[]), 0), biomes())),
        ("4 位的调色板有 17 项", whole(cells(4096, 4, Some(&many(17)), 0), biomes())),
        ("8 位的调色板有 257 项", whole(cells(4096, 8, Some(&many(257)), 0), biomes())),
        ("方块的调色板声明 2^32-1 项", whole(huge(4, u32::MAX), vec![])),
        ("方块的调色板声明 2^31 项", whole(huge(8, 1 << 31), vec![])),
        ("群系的调色板是空的", whole(blocks(), cells(64, 1, Some(&[]), 0))),
        ("1 位的群系调色板有 3 项", whole(blocks(), cells(64, 1, Some(&[0, 1, 2]), 0))),
        ("群系的调色板声明 2^32-1 项", whole(blocks(), huge(3, u32::MAX))),
        ("调色板长度的 VarInt 太长", whole([vec![4], vec![0xFF; 5], vec![0; 64]].concat(), vec![])),
        // 下标
        ("方块的下标是 2，调色板有 2 项", whole(cells(4096, 4, Some(&[AIR, STONE]), 2), biomes())),
        ("方块的下标是 15", whole(cells(4096, 4, Some(&[AIR, STONE]), 0xF << 60), biomes())),
        ("群系的下标是 3，调色板有 3 项", whole(blocks(), cells(64, 2, Some(&[0, 1, 2]), 3))),
        // 编号
        ("整段一种，方块编号刚好超出", whole([vec![0], var(end)].concat(), biomes())),
        ("整段一种，方块编号 2^32-1", whole([vec![0], var(u32::MAX)].concat(), biomes())),
        ("调色板里的方块编号超出", whole(cells(4096, 4, Some(&[AIR, end]), 0), biomes())),
        ("直接写的方块编号超出", whole(cells(4096, 32, None, twice(end)), biomes())),
        ("直接写的方块编号 2^32-1", whole(cells(4096, 32, None, u64::MAX), biomes())),
        ("整段一种，群系编号超出", whole(blocks(), [vec![0], var(12)].concat())),
        ("调色板里的群系编号超出", whole(blocks(), cells(64, 1, Some(&[0, 12]), 0))),
        ("直接写的群系编号超出", whole(blocks(), cells(64, 4, None, 12))),
        // 开头
        ("标志里有不认识的位", [head(0.8, 0.001, 4), blocks()].concat()),
        ("气温不是数", [head(f32::NAN, 0.001, 0), blocks()].concat()),
        ("每格冷多少是无穷大", [head(0.8, f32::INFINITY, 0), blocks()].concat()),
    ]
    .into_iter()
    .map(|(w, b)| (w.to_string(), b))
    .collect();
    for (what, raw) in &bad {
        both(what, raw, at, h, &inc);
    }

    // ---- 声明解压以后很大：4 GB、刚好 4 MB 多、比这么几个字节能展开的多
    for size in [u32::MAX, 1 << 31, (4 << 20) + 1, 1 << 20] {
        let liar = [&size.to_le_bytes()[..], &[0x10, 0]].concat();
        assert!(decode(&liar, at, h, &inc).is_err(), "声明解压以后有 {size} 字节应当报错");
    }

    // ---- 名字表也是对方给的
    let block = BlockName { id: "rmc_test:a".into(), base: 0, count: 2, props: vec![("lit".into(), 1, vec!["true".into(), "false".into()])] };
    let table = Names { blocks: vec![block], biomes: vec!["rmc_test:b".into()] };
    let bytes = table.encode();
    assert_eq!(Names::decode(&bytes).unwrap(), table, "前提：名字表能还原");
    for n in 0..bytes.len() {
        assert!(Names::decode(&bytes[..n]).is_err(), "名字表截到 {n} 字节应当报错");
    }
    assert!(Names::decode(&[&bytes[..], &[0]].concat()).is_err(), "名字表末尾多出字节应当报错");
    assert!(Names::decode(&var(u32::MAX)).is_err(), "名字表声明 2^32-1 种方块应当报错");

    // ---- 随便改一个字节：可能碰巧还是对的，只要不崩溃
    let mut r = Random(20261226);
    for _ in 0..1000 {
        for (bytes, is_packed) in [(&raw, false), (&packed, true)] {
            let mut b = bytes.clone();
            let i = r.below(b.len());
            b[i] = r.next() as u8;
            let h = col.height;
            let _ = if is_packed { decode(&b, at, h, &inc) } else { decode_raw(&b, at, h, &inc) };
        }
    }
}

// ---------------- 两端的编号对齐 ----------------

/// 照一张名字表说出一个状态：完整 id 和各属性的取值。
fn describe(names: &Names, state: u32) -> (String, BTreeMap<String, String>) {
    let b = names.blocks.iter().find(|b| (b.base..b.base + b.count).contains(&state)).unwrap_or_else(|| panic!("表里没有状态 {state}"));
    let value = |(name, stride, values): &(String, u32, Vec<String>)| (name.clone(), values[((state - b.base) / stride) as usize % values.len()].clone());
    (b.id.clone(), b.props.iter().map(value).collect())
}

/// 照本机的注册表说出一个状态。
fn describe_local(state: BlockId) -> (String, BTreeMap<String, String>) {
    let props = reg().block(state).props.iter().map(|p| (p.name.to_string(), reg().get(state, p.name).expect("这种方块有这个属性").to_string()));
    (reg().block_ident(state).as_str().to_string(), props.collect())
}

/// 能力 chunk-wire / 需求「两端的编号对齐」/ 场景「次序不同」
#[test]
fn different_order_gives_the_same_blocks() {
    // 服务器的次序：空气照旧在最前面，其余倒过来
    let mut server = Names::local(None);
    server.blocks[1..].reverse();
    let mut base = 0;
    for b in &mut server.blocks {
        b.base = base;
        base += b.count;
    }
    let end = base;
    server.biomes = vec!["rmc_test:second".into(), "rmc_test:first".into()];
    assert_eq!(describe(&server, 0).0, "minecraft:air", "前提：空气是 0");

    // 列里存的是服务器的编号：一段把全部状态均匀地挑一遍，一段几种，一段一种
    let h = height(0, 48);
    let mut col = Column::with_height(h);
    let step = (end as usize / 4096).max(1);
    col.sections[0] = Some(Arc::new(Section::from_fn(|i| ((i * step) % end as usize) as u32)));
    col.sections[1] = mixed(&[0, end - 1, end / 2, end / 3]);
    col.sections[2] = Some(Arc::new(Section::filled(end / 5)));
    let key = |x: usize, _: usize, _: usize| levelgen::BiomeKey::of(&server.biomes[x & 1]);
    col.biomes = Some(Arc::new(levelgen::ChunkBiomes::from_fn([0, 0, 0], 12, key)));

    let bytes = encode(&Terrain::flat(), (0, 0), &Arc::new(col.clone()), &Outgoing::new(&server));
    // 客户端手里只有服务器发来的那张表
    let sent = Names::decode(&server.encode()).unwrap();
    let (got, _) = decode(&bytes, (0, 0), h, &Incoming::new(&sent).unwrap()).unwrap();

    let mut moved = 0;
    for y in h.ys() {
        for i in 0..256 {
            let (x, z) = (i & 15, i >> 4);
            let (theirs, mine) = (col.get(x, y, z), got.get(x, y, z));
            assert_eq!(describe_local(mine), describe(&server, theirs), "({x}, {y}, {z})：服务器的编号 {theirs}，客户端的 {mine}");
            moved += (theirs != mine) as u32;
        }
    }
    assert!(moved > 4096, "前提：两端的编号大多不一样，只有 {moved} 格不同");
    let biomes = got.biomes.expect("有群系");
    for x in 0..4 {
        assert_eq!(biomes.local(x, 3, 2).name(), server.biomes[x & 1], "群系 x = {x}");
    }
}

/// 能力 chunk-wire / 需求「两端的编号对齐」/ 场景「缺一种方块」
#[test]
fn missing_block_is_named() {
    let mut server = Names::local(None);
    let end = server.blocks.iter().map(|b| b.base + b.count).max().unwrap();
    server.blocks.push(BlockName { id: "rmc_test:only_here".into(), base: end, count: 1, props: vec![] });
    let e = Incoming::new(&server).expect_err("客户端没有这种方块，应当报错");
    assert!(e.to_string().contains("rmc_test:only_here"), "报错里没有方块的名字：{e}");
}

/// 能力 chunk-wire / 需求「两端的编号对齐」/ 场景「属性对不上」
#[test]
fn different_properties_are_named() {
    let local = Names::local(None);
    let at = local.blocks.iter().position(|b| b.props.iter().any(|p| p.2.len() > 2)).expect("有属性取值多于两个的方块");
    let id = local.blocks[at].id.clone();
    let prop = local.blocks[at].props.iter().position(|p| p.2.len() > 2).unwrap();
    let changes: [(&str, fn(&mut Vec<String>)); 3] = [
        ("一个取值换了名字", |v| v[0] = "rmc_test_value".into()),
        ("取值的次序不同", |v| v.swap(0, 1)),
        ("少一个取值", |v| _ = v.pop()),
    ];
    for (what, change) in changes {
        let mut server = local.clone();
        change(&mut server.blocks[at].props[prop].2);
        let e = Incoming::new(&server).err().unwrap_or_else(|| panic!("{what}：应当报错"));
        assert!(e.to_string().contains(&id), "{what}：报错里没有 {id}：{e}");
    }
}

// ---------------- 看得见哪些列 ----------------

/// 能力 chunk-wire / 需求「看得见哪些列」/ 场景「视野的形状」
#[test]
fn view_shape() {
    let v = View { center: (0, 0), radius: 10 };
    for (c, want) in [((11, 0), true), ((12, 0), false), ((9, 9), true), ((10, 10), false)] {
        // 各方向都一样
        for (x, z) in [c, (-c.0, c.1), (c.0, -c.1), (-c.0, -c.1), (c.1, c.0)] {
            assert_eq!(v.contains((x, z)), want, "({x}, {z})");
        }
    }
    let listed: Vec<At> = v.columns().collect();
    let set: BTreeSet<At> = listed.iter().copied().collect();
    let want: BTreeSet<At> = (-20..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))).filter(|&c| v.contains(c)).collect();
    assert_eq!(listed.len(), set.len(), "列出来的有重复");
    assert_eq!(set, want, "列出来的和逐个问的不一样");
}

/// 能力 chunk-wire / 需求「看得见哪些列」/ 场景「走一格」
#[test]
fn moving_one_column() {
    let (from, to) = (View { center: (0, 0), radius: 10 }, View { center: (1, 0), radius: 10 });
    let (enter, leave) = View::difference(Some(from), Some(to));
    let (entered, left): (BTreeSet<At>, BTreeSet<At>) = (enter.iter().copied().collect(), leave.iter().copied().collect());
    assert!(!entered.is_empty() && !left.is_empty(), "走了一格，两组都该有");
    assert_eq!((entered.len(), left.len()), (enter.len(), leave.len()), "组里有重复");
    assert!(entered.is_disjoint(&left), "两组有一样的列");
    let old: BTreeSet<At> = from.columns().collect();
    assert!(entered.is_disjoint(&old), "新看见的里有原来就看得见的");
    assert!(left.is_subset(&old), "不再看见的里有原来就看不见的");
    let now: BTreeSet<At> = old.union(&entered).copied().filter(|c| !left.contains(c)).collect();
    assert_eq!(now, to.columns().collect::<BTreeSet<At>>(), "合起来不是新的视野");
}

// ---------------- 成批发、按确认限速 ----------------

/// 视野里的列都等着发。
fn sender(radius: i32) -> Sender {
    let mut s = Sender::default();
    View { center: (0, 0), radius }.columns().for_each(|c| s.enter(c));
    s
}

fn far((x, z): At) -> i32 {
    x * x + z * z
}

/// 能力 chunk-wire / 需求「成批发、按确认限速」/ 场景「第一批」
#[test]
fn first_batch_is_the_nearest_nine() {
    let mut s = sender(10);
    let ticks: Vec<Vec<At>> = (0..3).map(|_| s.next((0, 0), 0, |_| true)).collect();
    let first: BTreeSet<At> = ticks[0].iter().copied().collect();
    // 离 (0, 0) 最近的 9 列就是周围 3×3
    let want: BTreeSet<At> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).collect();
    assert_eq!((ticks[0].len(), &first), (9, &want), "第一刻");
    assert!(ticks[0].is_sorted_by_key(|&c| far(c)), "要由近到远：{:?}", ticks[0]);
    assert_eq!(ticks[1..], [vec![], vec![]], "没有确认，后两刻不该给");
}

/// 能力 chunk-wire / 需求「成批发、按确认限速」/ 场景「确认以后」
#[test]
fn ten_batches_after_the_first_ack() {
    let mut s = sender(20);
    assert_eq!(s.next((0, 0), 0, |_| true).len(), 9);
    s.acknowledged(25.0);
    let all: Vec<Vec<At>> = (0..40).map(|_| s.next((0, 0), 0, |_| true)).collect();
    assert!(s.pending() > 25, "前提：不是因为发完了才停的");
    let given: Vec<usize> = all.iter().map(Vec::len).filter(|&n| n > 0).collect();
    assert_eq!(given, [25; 10], "每批几列");
    let order: Vec<At> = all.concat();
    assert!(order.is_sorted_by_key(|&c| far(c)), "要由近到远");
    assert_eq!(order.iter().collect::<BTreeSet<_>>().len(), order.len(), "有的列发了两次");
}

/// 能力 chunk-wire / 需求「成批发、按确认限速」/ 场景「没准备好的留着」
#[test]
fn unready_column_waits() {
    let mut s = sender(10);
    let first = s.next((0, 0), 0, |c| c != (0, 0));
    assert_eq!(first.len(), 9, "别的列照发");
    assert!(!first.contains(&(0, 0)), "没准备好的不该在这一批里");
    assert!(!s.sent((0, 0)), "没准备好的不算发过");
    s.acknowledged(9.0);
    let second = s.next((0, 0), 0, |_| true);
    assert!(second.contains(&(0, 0)), "准备好以后的那一批里该有它：{second:?}");
}

/// 能力 chunk-wire / 需求「成批发、按确认限速」/ 场景「网慢时停下」
#[test]
fn stops_while_the_connection_is_backed_up() {
    let mut s = sender(10);
    for _ in 0..5 {
        assert_eq!(s.next((0, 0), 2 << 20, |_| true), vec![], "压着 2 MB，不该给");
    }
    assert_eq!(s.next((0, 0), (1 << 20) - 1, |_| true).len(), 9, "降到 1 MB 以下，该接着给");
}

/// 能力 chunk-wire / 需求「成批发、按确认限速」/ 场景「客户端估算快慢」
#[test]
fn client_estimates_its_pace() {
    let mut p = BatchPace::default();
    let mut now = 5_000_000_000;
    for _ in 0..50 {
        p.start(now);
        now += 10_000_000;
        p.finish(10, now);
        now += 40_000_000;
    }
    assert!((6.5..=7.5).contains(&p.per_tick()), "报的数是 {}", p.per_tick());
}

// ---------------- 方块改动不等整列 ----------------

/// 能力 chunk-wire / 需求「方块改动不等整列」/ 场景「攒成几条」
#[test]
fn changes_are_grouped_by_section() {
    let mut c = Changes::default();
    // 区段 (-1, 4, 2) 里 3 格，第一格改了两次；区段 (0, -4, 0) 里 1 格
    c.add(&[([-15, 71, 42], STONE), ([-16, 64, 32], DIRT)]);
    c.add(&[([3, -60, 5], GRASS)]);
    c.add(&[([-1, 79, 47], SAND), ([-15, 71, 42], BEDROCK)]);
    let got = c.take();
    assert_eq!(got.len(), 2, "一段一条：{got:?}");

    let section = got.iter().find_map(|u| match u {
        Update::Section { section, cells } => Some((*section, cells.iter().copied().collect::<BTreeMap<_, _>>(), cells.len())),
        _ => None,
    });
    // 位置是 x << 8 | z << 4 | y，都是段里的：(1, 7, 10)、(0, 0, 0)、(15, 15, 15)
    let want = BTreeMap::from([(0x1A7, BEDROCK), (0, DIRT), (0xFFF, SAND)]);
    assert_eq!(section, Some(([-1, 4, 2], want, 3)), "三格的那一段");
    assert!(got.contains(&Update::Block { pos: [3, -60, 5], state: GRASS }), "一格的那一段：{got:?}");
    assert_eq!(c.take(), vec![], "取走以后就没有了");
}

/// 矮的空列，测改动用。
fn low() -> Column {
    Column::with_height(height(0, 32))
}

fn one(pos: [i32; 3], state: BlockId) -> Update {
    Update::Block { pos, state }
}

/// 能力 chunk-wire / 需求「方块改动不等整列」/ 场景「改动先到」
#[test]
fn change_arrives_before_the_column() {
    let mut inbox = Inbox::default();
    // 服务器先发列（含着前 0 条），再改 (17, 5, 2)
    let mut col = low();
    col.set(1, 5, 2, DIRT);
    assert_eq!(inbox.update(&one([17, 5, 2], STONE)).unwrap(), vec![], "手里没有这一列，没有可改的");
    inbox.batch(0).unwrap();
    inbox.column((1, 0), &mut col);
    assert_eq!(col.get(1, 5, 2), STONE, "列到了以后应当是改过的方块");
}

/// 能力 chunk-wire / 需求「方块改动不等整列」/ 场景「旧的改动后到」
#[test]
fn old_change_arrives_after_the_new_column() {
    let mut inbox = Inbox::default();
    inbox.batch(0).unwrap();
    inbox.column((1, 0), &mut low());
    // 服务器发了第 1 条改动（石头），撤掉这一列，改成泥土，重新发：重发的含着前 1 条
    inbox.forget((1, 0));
    inbox.batch(1).unwrap();
    let mut col = low();
    col.set(1, 5, 2, DIRT);
    inbox.column((1, 0), &mut col);
    // 第 1 条现在才到
    for (p, id) in inbox.update(&one([17, 5, 2], STONE)).unwrap() {
        col.set((p[0] & 15) as usize, p[1], (p[2] & 15) as usize, id);
    }
    assert_eq!(col.get(1, 5, 2), DIRT, "应当是重发的列里的方块");
}

/// 整列那条通道上的包。
enum Chunk {
    Start(u64),
    /// 第几次发这一列（从 1 数起，测试自己记的，只用来认出先后的情况）。
    Column(At, u32, Box<Column>),
    Finished,
    Forget(At),
}

/// 一个服务器、两条各自保序的通道、一个客户端。
struct Link {
    r: Random,
    // 服务器
    columns: BTreeMap<At, Column>,
    changes: Changes,
    sender: Sender,
    /// 每列发过几次。
    times: BTreeMap<At, u32>,
    // 路上；改动带着它是对第几次发的列改的
    chunk: VecDeque<Chunk>,
    world: VecDeque<(u32, Update)>,
    // 客户端
    inbox: Inbox,
    hands: BTreeMap<At, Column>,
    /// 每列最近收到的是第几次发的。
    got: BTreeMap<At, u32>,
    seen: Seen,
}

/// 碰到过几次要测的情况。
#[derive(Default, Debug)]
struct Seen {
    /// 改动比它那次的整列先到，手里没有这一列。
    early: u32,
    /// 同上，手里还是撤掉之前的那一份。
    early_on_old: u32,
    /// 重发的列都到了，才收到对旧的那份的改动。
    late: u32,
    /// 收到重发的列。
    resent: u32,
}

const SIDE: i32 = 3;
const BLOCKS: [BlockId; 5] = [AIR, STONE, DIRT, GRASS, SAND];

impl Link {
    fn new(seed: u64) -> Self {
        let columns = (0..SIDE).flat_map(|x| (-1..1).map(move |z| ((x - 1, z), low()))).collect();
        Self {
            r: Random(seed),
            columns,
            changes: Changes::default(),
            sender: Sender::default(),
            times: BTreeMap::new(),
            chunk: VecDeque::new(),
            world: VecDeque::new(),
            inbox: Inbox::default(),
            hands: BTreeMap::new(),
            got: BTreeMap::new(),
            seen: Seen::default(),
        }
    }

    fn edit(&mut self, (cx, cz): At, x: i32, y: i32, z: i32, id: BlockId) {
        self.columns.get_mut(&(cx, cz)).unwrap().set(x as usize, y, z as usize, id);
        self.changes.add(&[([cx * 16 + x, y, cz * 16 + z], id)]);
    }

    /// 服务器随机做一件事。格子就那么几个，改动才会撞在一起。
    fn act(&mut self) {
        let at = *self.columns.keys().nth(self.r.below(self.columns.len())).unwrap();
        let id = BLOCKS[self.r.below(BLOCKS.len())];
        match self.r.below(100) {
            0..70 => {
                let [x, y, z] = [[0, 0, 0], [15, 15, 15], [7, 16, 3], [7, 17, 3]][self.r.below(4)];
                self.edit(at, x, y, z, id);
            }
            70..74 => (0..256).for_each(|i| self.edit(at, i & 15, 15, i >> 4, id)),
            74..87 => self.sender.enter(at),
            _ => {
                if self.sender.leave(at) {
                    self.chunk.push_back(Chunk::Forget(at));
                }
            }
        }
    }

    /// 服务器一刻完了：先发改动，再发一批列。
    fn tick(&mut self) {
        for u in self.changes.take() {
            if self.sender.sent(u.column()) {
                self.sender.updated(u.len());
                self.world.push_back((self.times[&u.column()], u));
            }
        }
        if self.sender.mark_due() {
            self.chunk.extend([Chunk::Start(self.sender.seq()), Chunk::Finished]);
        }
        let batch = self.sender.next((0, 0), 0, |_| true);
        if batch.is_empty() {
            return;
        }
        self.chunk.push_back(Chunk::Start(self.sender.seq()));
        for at in batch {
            let n = self.times.entry(at).or_default();
            *n += 1;
            self.chunk.push_back(Chunk::Column(at, *n, Box::new(self.columns[&at].clone())));
        }
        self.chunk.push_back(Chunk::Finished);
    }

    /// 客户端收整列通道的下一个包，照 [`Inbox`] 说的用法。
    fn receive_chunk(&mut self) {
        match self.chunk.pop_front() {
            None => {}
            Some(Chunk::Start(seq)) => self.inbox.batch(seq).unwrap(),
            Some(Chunk::Column(at, n, mut col)) => {
                self.inbox.column(at, &mut col);
                self.hands.insert(at, *col);
                self.got.insert(at, n);
                self.seen.resent += (n > 1) as u32;
            }
            Some(Chunk::Finished) => self.sender.acknowledged(4.0),
            Some(Chunk::Forget(at)) => {
                self.inbox.forget(at);
                assert!(self.hands.remove(&at).is_some(), "撤掉的列 {at:?} 客户端手里没有");
            }
        }
    }

    /// 客户端收改动通道的下一个包。
    fn receive_world(&mut self) {
        let Some((n, u)) = self.world.pop_front() else { return };
        let at = u.column();
        let got = self.got.get(&at).copied().unwrap_or(0);
        if got < n {
            *(if self.hands.contains_key(&at) { &mut self.seen.early_on_old } else { &mut self.seen.early }) += 1;
        }
        self.seen.late += (got > n) as u32;
        for ([x, y, z], id) in self.inbox.update(&u).unwrap() {
            let col = self.hands.get_mut(&at).unwrap_or_else(|| panic!("要改的列 {at:?} 客户端手里没有"));
            col.set((x & 15) as usize, y, (z & 15) as usize, id);
        }
    }
}

/// 能力 chunk-wire / 需求「方块改动不等整列」/ 场景「随机的先后」
#[test]
fn random_order_ends_up_the_same() {
    for seed in 1..=40 {
        let mut l = Link::new(seed);
        // 哪条通道快：0 只收整列，1 只收改动，2 都收
        let mut fast = 2;
        for _ in 0..2000 {
            l.act();
            if l.r.below(4) == 0 {
                l.tick();
            }
            if l.r.below(25) == 0 {
                fast = l.r.below(3);
            }
            for _ in 0..l.r.below(4) {
                match if fast == 2 { l.r.below(2) } else { fast } {
                    0 => l.receive_chunk(),
                    _ => l.receive_world(),
                }
            }
        }
        l.tick();
        // 剩下的也随机地交完
        while !l.chunk.is_empty() || !l.world.is_empty() {
            if l.r.below(2) == 0 { l.receive_chunk() } else { l.receive_world() }
        }

        let s = &l.seen;
        assert!(s.early > 0 && s.early_on_old > 0 && s.late > 0 && s.resent > 0, "前提：种子 {seed} 该碰到每种先后：{s:?}");
        let theirs: Vec<At> = l.columns.keys().copied().filter(|&c| l.sender.sent(c)).collect();
        assert_eq!(l.hands.keys().copied().collect::<Vec<_>>(), theirs, "种子 {seed}：手里有哪些列");
        for at in theirs {
            same_blocks(&format!("种子 {seed}，列 {at:?}"), &l.hands[&at], &l.columns[&at]);
        }
    }
}
