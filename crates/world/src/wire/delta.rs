//! 一列只发和生成结果不同的地方（openspec 变更 gen-delta，design.md D1、D2）。
//! 「生成结果」是埋着的矿和地物都放好的样子（[`settle`]），不含结构。

use std::sync::Arc;

use super::buf::{Reader, WireError, bad, put_var};
use super::{Incoming, Outgoing, inflate, settle};
use crate::chunks::ColumnEdits;
use crate::climate::Climate;
use crate::height::{LevelHeight, uncell};
use crate::terrain_gen::Terrain;
use crate::{AIR, BlockId, Column};
use levelgen::BiomeKey;

/// 改动超过这么多格就发整列：编出来不比整列小。
pub const MAX_DELTA: usize = 4096;
/// 解压以后最多多少字节。
const MAX_BYTES: usize = 16 + MAX_DELTA * 10;

/// 收到的改动，方块已经换成自己的编号。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub hash: u64,
    /// 列内的位置（[`crate::height::cell`]）和方块，按位置排。
    pub cells: Vec<(u32, BlockId)>,
}

/// 一次吃 8 个字节。只用来认出两边不一样，不防作假。
struct Hash(u64);

impl Hash {
    fn add(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 32;
    }
}

/// 一列的哈希：每一格、群系、气候。`block`、`biome` 把自己的编号换成服务器的。
fn hash(col: &Column, climate: Climate, block: impl Fn(BlockId) -> u32, biome: impl Fn(BiomeKey) -> u32) -> u64 {
    let mut h = Hash(0);
    h.add((climate.temp.to_bits() as u64) << 32 | climate.lapse.to_bits() as u64);
    h.add((climate.from as u32 as u64) << 2 | (climate.rain as u64) << 1 | col.biomes.is_some() as u64);
    let mut cells = [AIR; 4096];
    for i in 0..col.height.sections() {
        // 同样的内容可能存成不同的样子（空的段、一种方块的段），所以按格子算
        match &col.sections[i] {
            Some(s) => s.copy_to(0, &mut cells),
            None => cells.fill(AIR),
        }
        // 挨着的多半一样，不用每格都换算
        let mut last = (cells[0], block(cells[0]));
        let mut wire = |id: BlockId| {
            if id != last.0 {
                last = (id, block(id));
            }
            last.1 as u64
        };
        for two in cells.chunks_exact(2) {
            let v = wire(two[0]) << 32 | wire(two[1]);
            h.add(v);
        }
        if let Some(b) = &col.biomes {
            let y0 = col.height.section_y(i) * 4;
            (0..64).for_each(|k| h.add(biome(b.local(k & 3, y0 + (k >> 4) as i32, k >> 2 & 3)) as u64));
        }
    }
    h.0
}

/// 编一列的改动，已经压过（[`Delta::decode`] 还原）。`edits` = 和生成结果不同的格子。慢，放在任务池里做。
pub fn encode_delta(terrain: &Terrain, at: (i32, i32), col: &Arc<Column>, edits: Option<&ColumnEdits>, names: &Outgoing) -> Vec<u8> {
    profile::zone!("chunk_encode_delta");
    let col = settle(terrain, at, col);
    let mut o = Vec::with_capacity(16 + edits.map_or(0, |e| e.len()) * 4);
    o.extend(hash(&col, terrain.climate(at.0, at.1), |id| id, |k| names.biome(k)).to_be_bytes());
    put_edits(&mut o, edits);
    lz4_flex::compress_prepend_size(&o)
}

/// 一列的改动，按位置排。
pub(super) fn put_edits(o: &mut Vec<u8>, edits: Option<&ColumnEdits>) {
    let mut cells: Vec<(u32, BlockId)> = edits.into_iter().flatten().map(|(k, id)| (*k, *id)).collect();
    cells.sort_unstable();
    put_var(o, cells.len() as u32);
    let mut last = 0;
    for (k, id) in cells {
        put_var(o, k - last);
        put_var(o, id);
        last = k;
    }
}

/// 读 [`put_edits`] 写的，最多 `max` 格。
pub(super) fn read_edits(i: &mut Reader, max: usize, height: LevelHeight, names: &Incoming) -> Result<Vec<(u32, BlockId)>, WireError> {
    let mut cells = Vec::new();
    let mut last = 0u32;
    for _ in 0..i.count(max)? {
        let Some(k) = last.checked_add(i.var()?).filter(|&k| height.contains(uncell(k).1)) else { return bad("改动在世界外面") };
        cells.push((k, names.block(i.var()?)?));
        last = k;
    }
    Ok(cells)
}

impl Delta {
    pub fn decode(bytes: &[u8], height: LevelHeight, names: &Incoming) -> Result<Delta, WireError> {
        let raw = inflate(bytes, MAX_BYTES)?;
        let mut i = Reader(&raw);
        let hash = u64::from_be_bytes(i.array()?);
        let cells = read_edits(&mut i, MAX_DELTA, height, names)?;
        i.end()?;
        Ok(Delta { hash, cells })
    }

    /// 自己生成这一列，放上改动。None = 和服务器的不一样（或者生成不出来）。慢，放在后台做。
    pub fn build(&self, terrain: &Terrain, at: (i32, i32), names: &Incoming) -> Option<(Column, Climate)> {
        profile::zone!("chunk_build_delta");
        let mut col = Column::clone(&*settle(terrain, at, &terrain.column(at.0, at.1, 0)?));
        // 都放开了，和收整列得到的一样
        col.tops = None;
        for &(k, id) in &self.cells {
            let (x, y, z) = uncell(k);
            col.set(x, y, z, id);
        }
        let climate = terrain.climate(at.0, at.1);
        (hash(&col, climate, |id| names.wire_block(id), |k| names.wire_biome(k)) == self.hash).then_some((col, climate))
    }
}
