//! 发一整列区块要多大、多久（第六波「先量数」，定发区块的设计用）。
//!
//! 原版地形的五种地貌各取 48 列，按原版 `ClientboundLevelChunkWithLightPacket` 的字段编码（每段方块和群系的调色板照
//! `LevelChunkSection.write`、三张高度图、光照每段 2048 字节），经 `crates/protocol` 的真编码，再各用 `ruzstd` 最快档和
//! `lz4_flex` 压一遍。引擎的原版地形没有洞穴、矿和深板岩，地底是整段石头，所以量两份：照现在的数据，和加上原版洞穴、
//! 深板岩以后的（还是没有矿、含水层和地下的植物，真的原版会再大一些）。
//!
//! `cargo run --release -p bench_hooks --example chunk_wire`，要本机的官方 26.3 jar。

use protocol::game::chunk::{ClientboundLevelChunkPacketData, ClientboundLevelChunkWithLight, ClientboundLightUpdatePacketData};
use protocol::{ConnectionProtocol, FriendlyByteBuf, PacketFlow, ProtocolInfo, ProtocolInfoBuilder};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use world::blocks::flag;
use world::generator::{GeneratorContext, Registry};
use world::light::{ColumnLight, light_column};
use world::mesh::Neighborhood;
use world::terrain_gen::Terrain;
use world::wire::{Incoming, Names, Outgoing, decode, encode_raw, settle};
use world::{AIR, BlockId, Column, reg};

const SEED: i64 = 12345;
/// 每种地貌取几列。
const COLUMNS: usize = 48;
/// 每列每一步重复几次，取最快的一次（别的程序也在用 CPU）。
const ROUNDS: u32 = 20;
/// 主世界的方块分段数；光照上下各多一段。
const SECTIONS: usize = 24;

/// 照 `SimpleBitStorage`：一个 long 里放整数个，不跨 long。
fn pack(bits: usize, n: usize, at: impl Fn(usize) -> u64) -> Vec<i64> {
    let per = 64 / bits;
    (0..n.div_ceil(per)).map(|w| (w * per..n.min((w + 1) * per)).enumerate().fold(0u64, |a, (k, i)| a | at(i) << (k * bits)) as i64).collect()
}

/// 照 `PalettedContainer.Data.write`。`floor` = 不是单一值时最少几位（方块 4、群系 1），`direct` = 超过几位就直接写全局编号。
fn paletted(o: &mut FriendlyByteBuf, cells: &[u32], floor: usize, direct: usize, global: usize) {
    let mut palette: Vec<u32> = Vec::with_capacity(32);
    let mut last = (u32::MAX, 0u16);
    let index: Vec<u16> = cells
        .iter()
        .map(|&c| {
            if c != last.0 {
                let k = palette.iter().position(|&p| p == c).unwrap_or_else(|| {
                    palette.push(c);
                    palette.len() - 1
                });
                last = (c, k as u16);
            }
            last.1
        })
        .collect();
    if palette.len() == 1 {
        o.write_byte(0);
        o.write_var_int(palette[0] as i32);
        return;
    }
    let need = (usize::BITS - (palette.len() - 1).leading_zeros()) as usize;
    let words = if need > direct {
        o.write_byte(global as u8);
        pack(global, cells.len(), |i| cells[i] as u64)
    } else {
        let bits = need.max(floor);
        o.write_byte(bits as u8);
        o.write_var_int(palette.len() as i32);
        palette.iter().for_each(|&p| o.write_var_int(p as i32));
        pack(bits, cells.len(), |i| index[i] as u64)
    };
    words.iter().for_each(|&w| o.write_long(w));
}

/// 方块、群系、高度图。`biomes` = 每个分段 64 格的群系编号（引擎不存群系，先算好再传进来，不算在编码里）。
fn chunk_data(c: &Column, biomes: &[u32]) -> ClientboundLevelChunkPacketData {
    let states = &reg().states;
    let mut o = FriendlyByteBuf::new();
    let mut heights = [[0u16; 256]; 3];
    let mut cells = [AIR; 4096];
    for s in 0..SECTIONS {
        match &c.sections[s] {
            Some(b) => b.copy_to(0, &mut cells),
            None => cells.fill(AIR),
        }
        let (mut solid, mut wet) = (0u16, 0u16);
        if c.sections[s].is_some() {
            let mut last: (BlockId, [bool; 4]) = (AIR, [false; 4]);
            for (i, &id) in cells.iter().enumerate() {
                if id != last.0 {
                    let st = &states[id as usize];
                    let motion = st.flag(flag::BLOCKS_MOTION) || st.fluid != 0;
                    last = (id, [id != AIR, motion, motion && !reg().block(id).name.ends_with("_leaves"), st.fluid != 0]);
                }
                let f = last.1;
                solid += f[0] as u16;
                wet += f[3] as u16;
                for k in 0..3 {
                    if f[k] {
                        heights[k][i & 255] = (s * 16 + (i >> 8) + 1) as u16;
                    }
                }
            }
        }
        o.write_short(solid as i16);
        o.write_short(wet as i16);
        paletted(&mut o, &cells, 4, 8, 15);
        paletted(&mut o, &biomes[s * 64..][..64], 1, 3, 7);
    }
    // 高 384 格：每个 9 位。WORLD_SURFACE 1、MOTION_BLOCKING 4、MOTION_BLOCKING_NO_LEAVES 5
    let heightmaps = [1, 4, 5].into_iter().zip(&heights).map(|(ty, h)| (ty, pack(9, 256, |i| h[i] as u64))).collect();
    ClientboundLevelChunkPacketData { heightmaps, buffer: o.into_vec().into(), block_entities_data: Vec::new() }
}

/// 照 `ClientboundLightUpdatePacketData.prepareSectionData`：全 0 的只记一位；露天高处没有数据的不提。
fn light_data(l: &ColumnLight) -> ClientboundLightUpdatePacketData {
    let mut out = ClientboundLightUpdatePacketData::default();
    let mut masks = [0i64; 4];
    for s in 0..SECTIONS + 2 {
        let y0 = l.min_y + (s as i32 - 1) * 16;
        if y0 >= l.base + l.h {
            break;
        }
        let (mut sky, mut block) = (vec![0u8; 2048], vec![0u8; 2048]);
        for i in 0..4096usize {
            let v = l.get(i & 15, y0 + (i >> 8) as i32, i >> 4 & 15);
            sky[i / 2] |= ((v >> 4 & 15) as u8) << (i % 2 * 4);
            block[i / 2] |= ((v & 15) as u8) << (i % 2 * 4);
        }
        for (k, layer) in [sky, block].into_iter().enumerate() {
            let empty = layer.iter().all(|&b| b == 0);
            masks[k + empty as usize * 2] |= 1 << s;
            if !empty {
                [&mut out.sky_updates, &mut out.block_updates][k].push(layer.into());
            }
        }
    }
    let set = |m: i64| if m == 0 { vec![] } else { vec![m] };
    (out.sky_y_mask, out.block_y_mask, out.empty_sky_y_mask, out.empty_block_y_mask) = (set(masks[0]), set(masks[1]), set(masks[2]), set(masks[3]));
    out
}

/// 重复 [`ROUNDS`] 次，(结果, 最快的一次几微秒)。
fn timed<T>(mut f: impl FnMut() -> T) -> (T, f64) {
    let mut once = || {
        let t = Instant::now();
        let v = f();
        (v, t.elapsed().as_secs_f64() * 1e6)
    };
    let mut best = once();
    for _ in 1..ROUNDS {
        let v = once();
        if v.1 < best.1 {
            best = v;
        }
    }
    best
}

/// 一列的各个数。
#[derive(Default, Clone)]
struct Row {
    /// 原样、zstd、lz4 的字节数。
    size: [f64; 3],
    /// 编码、zstd 压、zstd 解、lz4 压、lz4 解，微秒。
    time: [f64; 5],
}

fn measure(info: &ProtocolInfo, at: (i32, i32), c: &Column, biomes: &[u32], light: Option<&ColumnLight>) -> Row {
    let encode = || {
        let light_data = light.map_or_else(Default::default, light_data);
        info.encode(&ClientboundLevelChunkWithLight { x: at.0, z: at.1, chunk_data: chunk_data(c, biomes), light_data }).unwrap()
    };
    let (raw, t0) = timed(encode);
    let (zstd, t1) = timed(|| ruzstd::encoding::compress_to_vec(&raw[..], ruzstd::encoding::CompressionLevel::Fastest));
    let (back, t2) = timed(|| {
        let mut out = Vec::with_capacity(raw.len());
        std::io::Read::read_to_end(&mut ruzstd::decoding::StreamingDecoder::new(&zstd[..]).unwrap(), &mut out).unwrap();
        out
    });
    assert!(back == raw, "zstd 解出来的不一样");
    let (lz4, t3) = timed(|| lz4_flex::compress_prepend_size(&raw));
    let (back, t4) = timed(|| lz4_flex::decompress_size_prepended(&lz4).unwrap());
    assert!(back == raw, "lz4 解出来的不一样");
    Row { size: [raw.len(), zstd.len(), lz4.len()].map(|n| n as f64), time: [t0, t1, t2, t3, t4] }
}

/// 引擎真的编码（`world::wire`，变更 chunk-wire）：编、压、解压加还原，微秒；原样、lz4 的字节数。
fn measure_wire(t: &Terrain, at: (i32, i32), c: &Arc<Column>, out: &Outgoing, inc: &Incoming) -> [f64; 5] {
    let (raw, encoding) = timed(|| encode_raw(&settle(t, at, c), t.climate(at.0, at.1), out));
    let (packed, packing) = timed(|| lz4_flex::compress_prepend_size(&raw));
    let (back, decoding) = timed(|| decode(&packed, at, c.height, inc).unwrap().0);
    assert!(c.height.ys().all(|y| (0..256).all(|i| back.get(i & 15, y, i >> 4) == c.get(i & 15, y, i >> 4))), "还原出来的不一样");
    [encoding, packing, decoding, raw.len() as f64, packed.len() as f64]
}

fn show_wire(what: &str, rows: &[[f64; 5]]) {
    let m: [f64; 5] = std::array::from_fn(|k| rows.iter().map(|r| r[k]).sum::<f64>() / rows.len() as f64);
    println!("| {what} | {:.1} | {:.1} | {:.0} | {:.0} | {:.0} |", m[3] / 1024.0, m[4] / 1024.0, m[0], m[1], m[2]);
}

/// 平均，和原样大小的最小、最大。
fn show(what: &str, rows: &[Row]) {
    let mean = |f: &dyn Fn(&Row) -> f64| rows.iter().map(f).sum::<f64>() / rows.len() as f64;
    let kb = |k: usize| mean(&|r| r.size[k]) / 1024.0;
    let us = |k: usize| mean(&|r| r.time[k]);
    let edge = |init: f64, f: fn(f64, f64) -> f64| rows.iter().map(|r| r.size[0]).fold(init, f) / 1024.0;
    println!(
        "| {what} | {:.1}（{:.1}～{:.1}） | {:.1} | {:.1} | {:.0} | {:.0} / {:.0} | {:.0} / {:.0} |",
        kb(0), edge(f64::MAX, f64::min), edge(0.0, f64::max), kb(1), kb(2), us(0), us(1), us(2), us(3), us(4)
    );
}

const WHAT: [&str; 4] = ["现在的数据、不带光照", "现在的数据、带光照", "加上洞穴、不带光照", "加上洞穴、带光照"];

/// 带洞穴和深板岩的原版地形（引擎现在用的去掉了洞穴，深板岩当石头）。
struct Caves {
    noise: levelgen::ChunkGenerator,
    stone: BlockId,
    /// 引擎没有深板岩，拿一种地面上不会有的方块占它的位置，只为调色板里多这一项。
    deep: BlockId,
}

impl Caves {
    fn new(jar: &Path) -> Self {
        let data = levelgen::WorldgenData::open(jar).unwrap();
        let settings = data.noise_settings("overworld").unwrap();
        let noise = levelgen::ChunkGenerator::new(&data, settings, levelgen::MultiNoiseBiomeSource::overworld(), SEED).unwrap();
        let id = |n: &str| world::id_of(n).unwrap();
        Self { noise, stone: id("stone"), deep: id("obsidian") }
    }

    /// 这一列里是石头的格子，照带洞穴的地形挖空或者换成深板岩；别的（地表、树、水）不动。
    fn dig(&self, c: &Column, cx: i32, cz: i32) -> Arc<Column> {
        let chunk = self.noise.generate(cx, cz);
        let mut out = c.clone();
        for s in 0..SECTIONS {
            let Some(b) = &c.sections[s] else { continue };
            let y0 = c.height.section_y(s) * 16;
            out.sections[s] = Some(Arc::new(world::section::Section::from_fn(|i| {
                if b[i] != self.stone {
                    return b[i];
                }
                match chunk.get(i & 15, y0 + (i >> 8) as i32, i >> 4 & 15).name().split('[').next().unwrap() {
                    "minecraft:air" | "minecraft:cave_air" => AIR,
                    "minecraft:deepslate" => self.deep,
                    _ => self.stone,
                }
            })));
        }
        Arc::new(out)
    }
}

fn terrain(jar: &Path) -> Terrain {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar),
        packs: &[],
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 离原点最近的 [`COLUMNS`] 列整列是这种群系的，隔 3 列取一个，免得全挤在一片。
fn sites(map: &[(i32, i32, String)], biomes: &[&str]) -> Vec<(i32, i32)> {
    let mut v: Vec<(i32, i32)> = map.iter().filter(|m| biomes.contains(&m.2.trim_start_matches("minecraft:"))).map(|m| (m.0, m.1)).collect();
    v.sort_by_key(|&(x, z)| (x * x + z * z, x, z));
    v.truncate(COLUMNS);
    assert_eq!(v.len(), COLUMNS, "{biomes:?} 找不够 {COLUMNS} 列");
    v
}

fn main() {
    let start = Instant::now();
    let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar");
    let (t, caves) = (terrain(&jar), Caves::new(&jar));
    assert_eq!(t.height().sections(), SECTIONS);
    let info = protocol::game::clientbound(ProtocolInfoBuilder::new(ConnectionProtocol::Play, PacketFlow::Clientbound)).build().unwrap().bind(None);

    // 四角和中间的地表群系都一样的列
    const REACH: i32 = 100;
    let mut map = Vec::new();
    for cz in -REACH..REACH {
        for cx in -REACH..REACH {
            let found = t.surface_biomes(cx * 48, cz * 48, 7, 3, 3).expect("原版世界有群系");
            if found.iter().all(|b| *b == found[0]) {
                map.push((cx * 3, cz * 3, found[0].name().to_string()));
            }
        }
    }
    println!("找地方 {:.1} 秒", start.elapsed().as_secs_f64());

    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut all: [Vec<Row>; 4] = Default::default();
    let names = Names::local(t.biome_data().map(|b| &**b));
    let (out, inc) = (Outgoing::new(&names), Incoming::new(&names).unwrap());
    let mut wire: Vec<(&str, [Vec<[f64; 5]>; 2])> = Vec::new();
    println!("| 地貌 | 原样 KB（最小～最大） | zstd KB | lz4 KB | 编码 µs | zstd 压 / 解 µs | lz4 压 / 解 µs |");
    println!("|---|---|---|---|---|---|---|");
    let mut biome_time = 0.0;
    // 整列都是 jagged_peaks 的找不够，几种山峰一起算
    let peaks: &[&str] = &["jagged_peaks", "frozen_peaks", "stony_peaks", "snowy_slopes"];
    let kinds: [(&str, &[&str]); 5] = [("平原", &["plains"]), ("森林", &["forest"]), ("海洋", &["ocean"]), ("山峰", peaks), ("沙漠", &["desert"])];
    for (label, biomes) in kinds {
        let mut rows: [Vec<Row>; 4] = Default::default();
        let mut real: [Vec<[f64; 5]>; 2] = Default::default();
        for (cx, cz) in sites(&map, biomes) {
            let from = Instant::now();
            let min = t.height().min_y();
            let biomes: Vec<u32> = (0..SECTIONS * 64)
                .map(|i| {
                    let b = t.biome(cx * 16 + (i as i32 & 3) * 4, min + (i as i32 >> 4) * 4, cz * 16 + (i as i32 >> 2 & 3) * 4).unwrap();
                    let n = ids.len() as u32;
                    *ids.entry(b.name().to_string()).or_insert(n)
                })
                .collect();
            biome_time += from.elapsed().as_secs_f64() * 1e6;
            let g = |x: i32, z: i32| t.column(x, z, 0).unwrap();
            let around = Neighborhood([-1, 0, 1].map(|z| [-1, 0, 1].map(|x| g(cx + x, cz + z))));
            let light = light_column(&around);
            let dug = Neighborhood([-1, 0, 1].map(|z| [-1, 0, 1].map(|x| caves.dig(&around.0[(z + 1) as usize][(x + 1) as usize], cx + x, cz + z))));
            let dark = light_column(&dug);
            for (k, (c, l)) in [(around.center(), None), (around.center(), Some(&light)), (dug.center(), None), (dug.center(), Some(&dark))].into_iter().enumerate() {
                rows[k].push(measure(&info, (cx, cz), c, &biomes, l));
            }
            for (k, n) in [&around, &dug].into_iter().enumerate() {
                real[k].push(measure_wire(&t, (cx, cz), &n.0[1][1], &out, &inc));
            }
        }
        wire.push((label, real));
        for (k, what) in WHAT.iter().enumerate() {
            show(&format!("{label}：{what}"), &rows[k]);
            all[k].append(&mut rows[k]);
        }
    }
    for (k, what) in WHAT.iter().enumerate() {
        show(&format!("五种平均：{what}"), &all[k]);
    }
    println!("\n真的编码（world::wire）\n\n| 地貌 | 原样 KB | lz4 KB | 编码 µs | 压 µs | 解压加还原 µs |\n|---|---|---|---|---|---|");
    for (k, what) in ["现在的数据", "加上洞穴"].into_iter().enumerate() {
        wire.iter().for_each(|(label, real)| show_wire(&format!("{label}：{what}"), &real[k]));
        show_wire(&format!("五种平均：{what}"), &wire.iter().flat_map(|w| w.1[k].clone()).collect::<Vec<_>>());
    }
    println!("\n名字表 {} 字节，lz4 后 {}", names.encode().len(), lz4_flex::compress(&names.encode()).len());
    println!("另外：算一列 1536 格群系 {:.0} µs（引擎不存群系，没算进编码）", biome_time / all[0].len() as f64);
    println!("共 {:.0} 秒", start.elapsed().as_secs_f64());
}
