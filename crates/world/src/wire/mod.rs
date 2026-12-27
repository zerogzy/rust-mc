//! 一列区块怎么上线路、怎么还原，按什么次序和快慢发给一个玩家（openspec 变更 chunk-wire）。
//!
//! 都是纯逻辑：不碰连接，不看时钟。包在 `protocol::game::chunk`，接进服务端和客户端的副本在 `chunk-sync`。

mod buf;
mod changes;
mod delta;
mod far;
mod names;
mod sketch;
mod track;

pub use buf::WireError;
pub use changes::{Changes, Inbox, Update};
pub use delta::{Delta, MAX_DELTA, encode_delta};
pub use far::{FAR_CELLS, FAR_COLUMNS, FAR_ENOUGH, decode_far, encode_far};
pub use names::{BlockName, Incoming, Names, Outgoing};
pub use sketch::{SKETCH_ASK, SKETCH_ASK_BYTES, SKETCH_SEND, decode_ask, decode_sketch, encode_ask, encode_sketch, read_sheet};
pub use track::{BatchPace, Sender, View};

use crate::climate::Climate;
use crate::height::LevelHeight;
use crate::section::Section;
use crate::terrain_gen::{Terrain, buried};
use crate::{AIR, Column};
use buf::{Reader, bad, put_var};
use levelgen::ChunkBiomes;
use std::sync::Arc;

/// 一列编码以后（压缩之前）最多多少字节。
const MAX_COLUMN: usize = 4 << 20;
/// 方块、群系的调色板最多几位的下标，再多直接写编号（原版 `Strategy`）。
const BLOCK_BITS: u32 = 8;
const BIOME_BITS: u32 = 3;

/// 把还埋着的矿和地物都放好（design.md D4），命令改过的群系换上（D1）；都不用的原样还回来，不拷贝。
pub fn settle(terrain: &Terrain, (cx, cz): (i32, i32), col: &Arc<Column>) -> Arc<Column> {
    let hidden = if col.tops.is_some() { col.sections.iter().enumerate().fold(0u128, |m, (i, s)| m | (buried(s) as u128) << i) } else { 0 };
    let edited = terrain.edited_biomes().and_then(|e| e.get((cx, cz)));
    if hidden == 0 && edited.is_none() {
        return col.clone();
    }
    let mut c = Column::clone(col);
    if edited.is_some() {
        c.biomes = edited;
    }
    if hidden != 0 {
        terrain.unearth(&mut c, cx, cz, hidden);
    }
    Arc::new(c)
}

/// 一列编成字节，已经压过（[`decode`] 还原）。慢，放在任务池里做。
pub fn encode(terrain: &Terrain, at: (i32, i32), col: &Arc<Column>, names: &Outgoing) -> Vec<u8> {
    profile::zone!("chunk_encode");
    lz4_flex::compress_prepend_size(&encode_raw(&settle(terrain, at, col), terrain.climate(at.0, at.1), names))
}

/// 压缩之前的字节。`col` 里埋着的东西要已经放好。
pub fn encode_raw(col: &Column, climate: Climate, names: &Outgoing) -> Vec<u8> {
    let mut o = Vec::with_capacity(16 << 10);
    o.extend(climate.temp.to_be_bytes());
    o.extend(climate.lapse.to_be_bytes());
    o.extend(climate.from.to_be_bytes());
    o.push(climate.rain as u8 | (col.biomes.is_some() as u8) << 1);
    let mut cells = [AIR; 4096];
    for i in 0..col.height.sections() {
        match &col.sections[i] {
            Some(s) => match s.uniform() {
                Some(id) => put_cells(&mut o, &[id], 4, BLOCK_BITS),
                None => {
                    s.copy_to(0, &mut cells);
                    put_cells(&mut o, &cells, 4, BLOCK_BITS);
                }
            },
            None => put_cells(&mut o, &[AIR], 4, BLOCK_BITS),
        }
        if let Some(b) = &col.biomes {
            let y0 = col.height.section_y(i) * 4;
            let quarts: [u32; 64] = std::array::from_fn(|k| names.biome(b.local(k & 3, y0 + (k >> 4) as i32, k >> 2 & 3)));
            put_cells(&mut o, &quarts, 1, BIOME_BITS);
        }
    }
    o
}

/// 还原一列。`at` = 区块坐标，`height` = 这个世界的高度，都由调用方另外知道。
pub fn decode(bytes: &[u8], at: (i32, i32), height: LevelHeight, names: &Incoming) -> Result<(Column, Climate), WireError> {
    profile::zone!("chunk_decode");
    decode_raw(&inflate(bytes, MAX_COLUMN)?, at, height, names)
}

/// 解开 `lz4_flex::compress_prepend_size` 压的，展开以后最多 `max` 字节。
fn inflate(bytes: &[u8], max: usize) -> Result<Vec<u8>, WireError> {
    // lz4 一个字节最多展开成 255 个：声明得比这还多就是错的，不按它申请内存
    let Some(size) = bytes.first_chunk::<4>().map(|n| u32::from_le_bytes(*n) as usize) else { return bad("字节不够") };
    if size > max || size > bytes.len() * 255 {
        return bad(format!("声明解压以后有 {size} 字节"));
    }
    let raw = lz4_flex::decompress_size_prepended(bytes).or_else(|e| bad(format!("解压失败：{e}")))?;
    if raw.len() != size {
        return bad(format!("声明解压以后有 {size} 字节，实际 {}", raw.len()));
    }
    Ok(raw)
}

/// 同 [`decode`]，没压过的。
pub fn decode_raw(bytes: &[u8], (cx, cz): (i32, i32), height: LevelHeight, names: &Incoming) -> Result<(Column, Climate), WireError> {
    let mut i = Reader(bytes);
    let mut climate = Climate { temp: f32::from_be_bytes(i.array()?), lapse: f32::from_be_bytes(i.array()?), from: i32::from_be_bytes(i.array()?), rain: false };
    let flags = i.byte()?;
    // from 太大太小，和高度相减会溢出
    if !climate.temp.is_finite() || !climate.lapse.is_finite() || climate.from.unsigned_abs() > 1 << 20 || flags > 3 {
        return bad("气候不对");
    }
    climate.rain = flags & 1 != 0;
    let mut col = Column::with_height(height);
    let mut quarts = Vec::new();
    let (mut cells, mut few) = ([0u32; 4096], [0u32; 64]);
    for s in 0..height.sections() {
        col.sections[s] = match take_cells(&mut i, &mut cells, BLOCK_BITS, |w| names.block(w))? {
            Some(AIR) => None,
            Some(id) => Some(Arc::new(Section::filled(id))),
            None => Some(Arc::new(Section::from_fn(|k| cells[k]))),
        };
        if flags & 2 != 0 {
            let known = |w: u32| if (w as usize) < names.biomes.len() { Ok(w) } else { bad(format!("没有编号是 {w} 的群系")) };
            if let Some(b) = take_cells(&mut i, &mut few, BIOME_BITS, known)? {
                few.fill(b);
            }
            quarts.extend_from_slice(&few);
        }
    }
    i.end()?;
    if flags & 2 != 0 {
        let of = |x: usize, y: usize, z: usize| names.biomes[quarts[y / 4 * 64 + ((y & 3) << 4 | z << 2 | x)] as usize];
        col.biomes = Some(Arc::new(ChunkBiomes::from_fn([cx * 4, height.min_y() >> 2, cz * 4], height.height() / 4, of)));
    }
    Ok((col, climate))
}

/// n 种值的下标要几位。
fn bits_for(n: usize) -> u32 {
    usize::BITS - (n - 1).leading_zeros()
}

/// 照原版 `PalettedContainer`：位宽，调色板，压紧的下标（一个 u64 里放整数个，不跨）。`floor` = 有两种以上时最少几位。
/// 只给一格 = 整段都是它。
fn put_cells(o: &mut Vec<u8>, cells: &[u32], floor: u32, most: u32) {
    let mut palette: Vec<u32> = Vec::new();
    let mut index = [0u16; 4096];
    let mut last = (cells[0], 0u16);
    palette.push(cells[0]);
    let mut direct = false;
    for (k, &v) in cells.iter().enumerate() {
        if v != last.0 {
            let at = palette.iter().position(|&p| p == v).unwrap_or_else(|| {
                palette.push(v);
                palette.len() - 1
            });
            if palette.len() > 1 << most {
                direct = true;
                break;
            }
            last = (v, at as u16);
        }
        index[k] = last.1;
    }
    if direct {
        let bits = (u32::BITS - cells.iter().max().unwrap().leading_zeros()).max(most + 1);
        o.push(bits as u8);
        return pack(o, bits, cells.len(), |k| cells[k] as u64);
    }
    if palette.len() == 1 {
        o.push(0);
        return put_var(o, palette[0]);
    }
    let bits = bits_for(palette.len()).max(floor);
    o.push(bits as u8);
    put_var(o, palette.len() as u32);
    palette.iter().for_each(|&p| put_var(o, p));
    pack(o, bits, cells.len(), |k| index[k] as u64);
}

fn pack(o: &mut Vec<u8>, bits: u32, n: usize, at: impl Fn(usize) -> u64) {
    let per = (64 / bits) as usize;
    for w in 0..n.div_ceil(per) {
        let word = (w * per..n.min((w + 1) * per)).enumerate().fold(0u64, |v, (k, i)| v | at(i) << (k as u32 * bits));
        o.extend(word.to_be_bytes());
    }
}

/// [`put_cells`] 的反面。整段一种值时返回它，`out` 不动；不然写进 `out`。`map` 换算并检查编号。
fn take_cells(i: &mut Reader, out: &mut [u32], most: u32, map: impl Fn(u32) -> Result<u32, WireError>) -> Result<Option<u32>, WireError> {
    let bits = i.byte()? as u32;
    if bits == 0 {
        return map(i.var()?).map(Some);
    }
    if bits > 32 {
        return bad(format!("位宽是 {bits}"));
    }
    let palette = if bits <= most {
        let n = i.count(1 << bits)?;
        (0..n).map(|_| map(i.var()?)).collect::<Result<Vec<u32>, _>>()?
    } else {
        Vec::new()
    };
    let per = (64 / bits) as usize;
    let mask = (1u64 << bits) - 1;
    let words = i.take(out.len().div_ceil(per) * 8)?;
    // 直接写编号时，挨着的多半一样，不用每格都换算
    let mut last = None;
    for (part, word) in out.chunks_mut(per).zip(words.chunks_exact(8)) {
        let mut w = u64::from_be_bytes(word.try_into().unwrap());
        for o in part {
            let v = (w & mask) as u32;
            w >>= bits;
            *o = if bits <= most {
                match palette.get(v as usize) {
                    Some(&p) => p,
                    None => return bad(format!("调色板有 {} 项，下标是 {v}", palette.len())),
                }
            } else if let Some((from, to)) = last
                && from == v
            {
                to
            } else {
                let to = map(v)?;
                last = Some((v, to));
                to
            };
        }
    }
    Ok(None)
}
