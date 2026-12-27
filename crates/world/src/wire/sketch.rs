//! 粗的地形怎么上线路（openspec 变更 remote-sketch，design.md D2）。各个字段分开排，高度写和前一点的差，整包再压一次。

use std::sync::Arc;

use super::buf::{Reader, WireError, bad, put_var};
use super::{Incoming, inflate};
use crate::lod::Crown;
use crate::sketch::{Piece, SIDE, Sheet};
use crate::terrain_gen::Ground;
use crate::{AIR, BlockId};

/// 一次最多要几块。
pub const SKETCH_ASK: usize = 64;
/// 一包最多几块。
pub const SKETCH_SEND: usize = 16;
/// 一次要的编出来最多几字节。
pub const SKETCH_ASK_BYTES: usize = 2 + SKETCH_ASK * 9;

const POINTS: usize = SIDE * SIDE;
/// 一块最多几字节：八个整数各 5 字节，两个单字节的。
const MAX_SHEET: usize = POINTS * 42 + 8;
const MAX_BYTES: usize = 8 + SKETCH_SEND * (16 + MAX_SHEET);
/// 高度最大多少：再大加减会溢出。
const MAX_Y: u32 = 1 << 20;

fn put_piece(o: &mut Vec<u8>, p: &Piece) {
    o.push(p.log | (p.tint as u8) << 7);
    o.extend(p.x.to_be_bytes());
    o.extend(p.z.to_be_bytes());
}

fn read_piece(i: &mut Reader) -> Result<Piece, WireError> {
    let head = i.byte()?;
    let p = Piece { tint: head & 128 != 0, log: head & 127, x: i32::from_be_bytes(i.array()?), z: i32::from_be_bytes(i.array()?) };
    if p.valid() { Ok(p) } else { bad(format!("没有这样的一块：{p:?}")) }
}

/// 要哪几块。
pub fn encode_ask(list: &[Piece]) -> Vec<u8> {
    let mut o = Vec::new();
    put_var(&mut o, list.len() as u32);
    list.iter().for_each(|p| put_piece(&mut o, p));
    o
}

pub fn decode_ask(bytes: &[u8]) -> Result<Vec<Piece>, WireError> {
    let mut i = Reader(bytes);
    let list = (0..i.count(SKETCH_ASK)?).map(|_| read_piece(&mut i)).collect::<Result<_, _>>()?;
    i.end()?;
    Ok(list)
}

/// 一串高度。
fn put_heights(o: &mut Vec<u8>, list: impl Iterator<Item = i32>) {
    let mut last = 0i32;
    for v in list {
        let d = v.wrapping_sub(last);
        put_var(o, (d << 1 ^ d >> 31) as u32);
        last = v;
    }
}

fn read_heights(i: &mut Reader, n: usize) -> Result<Vec<i32>, WireError> {
    let mut last = 0i32;
    (0..n)
        .map(|_| {
            let v = i.var()?;
            last = last.wrapping_add((v >> 1) as i32 ^ -((v & 1) as i32));
            if last.unsigned_abs() > MAX_Y { bad(format!("高度 {last}")) } else { Ok(last) }
        })
        .collect()
}

fn read_blocks(i: &mut Reader, n: usize, names: &Incoming) -> Result<Vec<BlockId>, WireError> {
    (0..n).map(|_| names.block(i.var()?)).collect()
}

fn put_sheet(o: &mut Vec<u8>, sheet: &Sheet) {
    match sheet {
        Sheet::Ground(g) => {
            debug_assert_eq!(g.len(), POINTS);
            put_heights(o, g.iter().map(|p| p.0.top));
            put_heights(o, g.iter().map(|p| p.0.water));
            g.iter().for_each(|p| put_var(o, p.0.id as u32));
            g.iter().for_each(|p| put_var(o, p.0.fill as u32));
            o.extend(g.iter().map(|p| p.0.cover));
            o.extend(g.iter().map(|p| p.0.sea as u8 | (!p.1.is_none() as u8) << 1));
            let crowns = || g.iter().map(|p| p.1).filter(|c| !c.is_none());
            put_heights(o, crowns().map(|c| c.lo));
            put_heights(o, crowns().map(|c| c.hi));
            crowns().for_each(|c| put_var(o, c.leaf as u32));
            crowns().for_each(|c| put_var(o, c.trunk as u32));
        }
        Sheet::Tint(c) => {
            debug_assert_eq!(c.len(), POINTS);
            let mut all: Vec<[u32; 3]> = c.clone();
            all.sort_unstable();
            all.dedup();
            o.push((all.len() - 1) as u8);
            all.iter().flatten().for_each(|c| o.extend(&c.to_be_bytes()[1..]));
            o.extend(c.iter().map(|c| all.binary_search(c).expect("刚放进去") as u8));
        }
    }
}

/// 解开一块。
pub fn read_sheet(bytes: &[u8], tint: bool, names: &Incoming) -> Result<Sheet, WireError> {
    let mut i = Reader(bytes);
    let sheet = if tint {
        let n = i.byte()? as usize + 1;
        let mut color = || -> Result<u32, WireError> { Ok(i.array::<3>()?.iter().fold(0, |v, b| v << 8 | *b as u32)) };
        let all = (0..n).map(|_| Ok([color()?, color()?, color()?])).collect::<Result<Vec<[u32; 3]>, WireError>>()?;
        Sheet::Tint(i.take(POINTS)?.iter().map(|&k| all.get(k as usize).copied().ok_or_else(|| WireError(format!("没有第 {k} 种颜色")))).collect::<Result<_, _>>()?)
    } else {
        let (top, water) = (read_heights(&mut i, POINTS)?, read_heights(&mut i, POINTS)?);
        let (id, fill) = (read_blocks(&mut i, POINTS, names)?, read_blocks(&mut i, POINTS, names)?);
        let (cover, flags) = (i.take(POINTS)?, i.take(POINTS)?);
        let n = flags.iter().filter(|f| *f & 2 != 0).count();
        let (lo, hi) = (read_heights(&mut i, n)?, read_heights(&mut i, n)?);
        let (leaf, trunk) = (read_blocks(&mut i, n, names)?, read_blocks(&mut i, n, names)?);
        let mut next = 0;
        Sheet::Ground(
            (0..POINTS)
                .map(|k| {
                    let ground = Ground { top: top[k], id: id[k], fill: fill[k], water: water[k], cover: cover[k], sea: flags[k] & 1 != 0 };
                    let c = next;
                    next += (flags[k] >> 1 & 1) as usize;
                    // 空气的树冠就是没有
                    let crown = if next > c && leaf[c] != AIR { Crown { lo: lo[c], hi: hi[c], leaf: leaf[c], trunk: trunk[c] } } else { Crown::NONE };
                    (ground, crown)
                })
                .collect(),
        )
    };
    i.end()?;
    Ok(sheet)
}

/// 编好的已经压过（[`decode_sketch`] 还原）。
pub fn encode_sketch(list: &[(Piece, Sheet)]) -> Vec<u8> {
    let mut o = Vec::new();
    put_var(&mut o, list.len() as u32);
    let mut body = Vec::new();
    for (p, sheet) in list {
        body.clear();
        put_sheet(&mut body, sheet);
        put_piece(&mut o, p);
        put_var(&mut o, body.len() as u32);
        o.extend(&body);
    }
    lz4_flex::compress_prepend_size(&o)
}

/// 每一块都解开看过，还回来的是没解开的（[`read_sheet`]），省内存。
pub fn decode_sketch(bytes: &[u8], names: &Incoming) -> Result<Vec<(Piece, Arc<[u8]>)>, WireError> {
    let raw = inflate(bytes, MAX_BYTES)?;
    let mut i = Reader(&raw);
    let mut out = Vec::new();
    for _ in 0..i.count(SKETCH_SEND)? {
        let p = read_piece(&mut i)?;
        let n = i.count(MAX_SHEET)?;
        let body = i.take(n)?;
        read_sheet(body, p.tint, names)?;
        out.push((p, body.into()));
    }
    i.end()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::Names;
    use super::*;
    use crate::{GRASS, STONE};

    #[test]
    fn round_trip_and_bad_bytes() {
        let names = Incoming::new(&Names::local(None)).unwrap();
        let point = |k: i32| {
            let ground = Ground { top: 60 + k % 7 - k % 3 * 40, id: GRASS, fill: STONE, water: if k % 5 == 0 { 63 } else { -1 }, cover: k as u8, sea: k % 2 == 0 };
            (ground, if k % 4 == 0 { Crown { lo: 70, hi: 75 + k, leaf: GRASS, trunk: if k % 8 == 0 { STONE } else { AIR } } } else { Crown::NONE })
        };
        let ground = Piece { tint: false, log: 2, x: -5, z: 1 << 20 };
        let tint = Piece { tint: true, log: 5, x: 3, z: -1 };
        // 256 种颜色：下标正好一个字节
        let list = vec![(ground, Sheet::Ground((0..256).map(point).collect())), (tint, Sheet::Tint((0..256).map(|k| [k * 65537, 0xFF_FFFF - k, 7]).collect()))];
        let bytes = encode_sketch(&list);
        let back: Vec<_> = decode_sketch(&bytes, &names).unwrap().into_iter().map(|(p, raw)| (p, read_sheet(&raw, p.tint, &names).unwrap())).collect();
        assert_eq!(back, list);

        // 少一个字节、多一个字节、块数太多、没有这种粗细
        let raw = lz4_flex::decompress_size_prepended(&bytes).unwrap();
        for wrong in [raw[..raw.len() - 1].to_vec(), [&raw[..], &[0]].concat()] {
            assert!(decode_sketch(&lz4_flex::compress_prepend_size(&wrong), &names).is_err());
        }
        let many: Vec<_> = (0..=SKETCH_SEND as i32).map(|x| (Piece { x, ..tint }, list[1].1.clone())).collect();
        assert!(decode_sketch(&encode_sketch(&many), &names).is_err());
        assert_eq!(decode_ask(&encode_ask(&[ground, tint])).unwrap(), [ground, tint]);
        for wrong in [Piece { log: 1, ..ground }, Piece { log: 3, ..tint }, Piece { log: 15, x: 0, z: 0, ..ground }, Piece { x: i32::MIN, ..ground }] {
            assert!(decode_ask(&encode_ask(&[wrong])).is_err(), "{wrong:?}");
        }
        // 高得离谱
        let tall = Sheet::Ground((0..256).map(|k| (Ground { top: 1 << 21, ..point(k).0 }, Crown::NONE)).collect());
        assert!(decode_sketch(&encode_sketch(&[(ground, tall)]), &names).is_err());
    }
}
