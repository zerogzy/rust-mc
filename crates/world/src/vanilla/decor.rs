//! 原版的地物：每个区块在没装饰过的地形上装饰一遍，得到改动清单；一列的样子是地形加周围九张清单，按固定次序写
//! （openspec 变更 terrain-features，design.md D1～D4）。

use super::cache::Cache;
use super::{Data, block_for};
use crate::blocks::flag;
use crate::fast::Set;
use crate::height::{cell, uncell};
use crate::{AIR, BlockId, Column, reg};
use levelgen::ChunkBiomes;
use levelgen::feature::{Decorator, FeatureChunk, Region, State};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// 生成记录的名单里代表"有原版地表的地物"的那一项（design.md D3）。
pub const SURFACE_FEATURES: &str = "minecraft:surface_features";

/// 要写进一列的一格。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Write {
    /// 第几个装饰步骤（[`crate::worldgen::STEPS`]）。
    pub step: u8,
    /// 列内的位置，见 [`cell`]。
    pub cell: u32,
    pub block: BlockId,
    /// 模组的地物：不管这一格原来写了什么都写。
    pub always: bool,
}

/// 按步骤从先到后写，同一步骤里按给的次序。两张清单写到同一格时谁留下，见 design.md D1。
pub fn write_all(col: &mut Column, writes: &mut [Write]) {
    writes.sort_by_key(|w| w.step); // 稳定排序
    let r = reg();
    let mut written: Set<u32> = Set::default();
    let soft = |id: BlockId| r.state(id).flag(flag::REPLACEABLE);
    // 被顶掉一半的植物，另一半变成什么
    let empty = |id: BlockId| if r.state(id).water() { crate::terrain_gen::water() } else { AIR };
    for w in writes.iter() {
        let (x, y, z) = uncell(w.cell);
        let old = col.get(x, y, z);
        if !w.always {
            let kept = |id: BlockId| id != AIR && (soft(w.block) || !soft(id) && !r.tag(id, "replaceable_by_trees"));
            if written.contains(&w.cell) && kept(old) {
                continue;
            }
            // 两格高的植物要么整株写，要么不写
            match r.get(w.block, "half") {
                Some("lower") => {
                    let above = cell(x as i32, y + 1, z as i32);
                    if written.contains(&above) && kept(col.get(x, y + 1, z)) {
                        continue;
                    }
                }
                Some("upper") => {
                    let below = col.get(x, y - 1, z);
                    if !r.same_block(below, w.block) || !r.is(below, "half", "lower") {
                        continue;
                    }
                }
                _ => {}
            }
        }
        if old != AIR && old != w.block {
            for (half, other) in [("lower", y + 1), ("upper", y - 1)] {
                if r.is(old, "half", half) && !r.same_block(old, w.block) && r.same_block(col.get(x, other, z), old) {
                    col.set(x, other, z, empty(old));
                    written.insert(cell(x as i32, other, z as i32));
                }
            }
        }
        col.set(x, y, z, w.block);
        written.insert(w.cell);
    }
}

/// 改动清单里的一格。
#[derive(Clone, Copy)]
struct Listed {
    cell: u32,
    block: BlockId,
    step: u8,
}

/// 一个区块的改动，按落在周围 3×3 的哪个区块分开；下标 (dx+1) + (dz+1)*3。
type Lists = [Vec<Listed>; 9];

pub(super) struct Decor {
    decorator: Decorator,
    lists: Cache<Lists>,
    /// `State` 的编号 → 引擎的方块，第一次碰到时查。
    blocks: Vec<AtomicU32>,
}

const UNKNOWN: u32 = u32::MAX;

impl Decor {
    pub fn new(data: &Data) -> Result<Self, String> {
        let mut biomes = Vec::new();
        // 群系源里第一次出现的先后影响地物的总次序
        for (_, b) in levelgen::MultiNoiseBiomeSource::overworld().parameters() {
            if !biomes.contains(b) {
                biomes.push(*b);
            }
        }
        let decorator = Decorator::new(data.features.clone(), &biomes).map_err(|e| e.0)?;
        Ok(Self { decorator, lists: Cache::new(4096), blocks: State::all().map(|_| AtomicU32::new(UNKNOWN)).collect() })
    }

    /// 地物用的方块状态 → 引擎的方块。
    #[inline]
    pub fn block(&self, s: State) -> BlockId {
        let slot = &self.blocks[s.index()];
        let known = slot.load(Ordering::Relaxed);
        if known != UNKNOWN {
            return known;
        }
        let id = block_for(&s.full_name());
        slot.store(id, Ordering::Relaxed);
        id
    }

    /// 周围九个区块（自己和 `grown` 说有地物的邻居）的清单里落在 `c` 这一列的，按清单所属区块的 (z, x) 排。
    pub fn writes(&self, g: &super::NoiseBasedChunkGenerator, c: (i32, i32), grown: impl Fn(i32, i32) -> bool) -> Vec<Write> {
        let mut out = Vec::new();
        for i in 0..9 {
            let (ax, az) = (c.0 + i as i32 % 3 - 1, c.1 + i as i32 / 3 - 1);
            if grown(ax, az) {
                // 从 A 看，这一列在反方向
                let lists = self.lists.get(ax, az, || self.list(g, ax, az));
                out.extend(lists[8 - i].iter().map(|l| Write { step: l.step, cell: l.cell, block: l.block, always: false }));
            }
        }
        out
    }

    fn list(&self, g: &super::NoiseBasedChunkGenerator, cx: i32, cz: i32) -> Lists {
        profile::zone!("vanilla_decorate");
        let at = |i: usize| (cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1);
        let chunks: [Arc<FeatureChunk>; 9] = std::array::from_fn(|i| g.bare(at(i).0, at(i).1));
        let biomes: [Arc<ChunkBiomes>; 9] = std::array::from_fn(|i| g.chunk_biomes(at(i).0, at(i).1));
        let biome = |x: i32, y: i32, z: i32| {
            // 放大以后最多往外查一格，落在九个区块以外的取最近的
            let (x, z) = (x.clamp(cx * 4 - 4, cx * 4 + 7), z.clamp(cz * 4 - 4, cz * 4 + 7));
            biomes[(((x >> 2) - cx + 1) + ((z >> 2) - cz + 1) * 3) as usize].get(x, y, z)
        };
        let mut region = Region::new(self.decorator.data(), chunks, g.seed as i64, g.sea_level, &biome);
        self.decorator.decorate(&mut region, cx, cz, biomes.iter().flat_map(|b| b.distinct()));
        let mut out = Lists::default();
        for c in region.changes_by_step() {
            let i = ((c.pos.x >> 4) - cx + 1) + ((c.pos.z >> 4) - cz + 1) * 3;
            out[i as usize].push(Listed { cell: cell(c.pos.x, c.pos.y, c.pos.z), block: self.block(c.state), step: c.step });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LevelHeight;
    use crate::vanilla::block_for;

    fn stack(list: &[(u8, i32, &str)]) -> Column {
        let mut col = Column::with_height(LevelHeight::new(-64, 384).unwrap());
        let mut writes: Vec<Write> = list.iter().map(|&(step, y, name)| Write { step, cell: cell(3, y, 5), block: block_for(name), always: false }).collect();
        write_all(&mut col, &mut writes);
        col
    }

    /// 两格高的植物：顶掉一半时另一半变空气，水里的变水；上半株写不进去时整株不写。
    #[test]
    fn tall_plants_come_whole() {
        let (lower, upper) = ("minecraft:tall_grass[half=lower]", "minecraft:tall_grass[half=upper]");
        let cut = stack(&[(9, 70, lower), (9, 71, upper), (9, 70, "minecraft:oak_log")]);
        assert_eq!([70, 71].map(|y| cut.get(3, y, 5)), [block_for("minecraft:oak_log"), AIR]);
        let wet = stack(&[(9, 50, "minecraft:tall_seagrass[half=lower]"), (9, 51, "minecraft:tall_seagrass[half=upper]"), (9, 51, "minecraft:oak_log")]);
        assert_eq!([50, 51].map(|y| wet.get(3, y, 5)), [block_for("minecraft:water"), block_for("minecraft:oak_log")], "水里的一半变成水");
        let blocked = stack(&[(9, 71, "minecraft:oak_log"), (9, 70, lower), (9, 71, upper)]);
        assert_eq!(blocked.get(3, 70, 5), AIR, "上面是树干，整株不写");
    }

    /// 引擎的默认值和原版不一样的属性也要对上。
    #[test]
    fn states_keep_every_property() {
        for name in ["minecraft:fire_coral_fan", "minecraft:sea_pickle", "minecraft:brain_coral_block"] {
            let s = State::by_name(name).unwrap();
            let id = block_for(&s.full_name());
            assert_eq!(reg().get(id, "waterlogged"), s.get("waterlogged"), "{name}");
        }
        assert_eq!(State::by_name("minecraft:sea_pickle").unwrap().get("waterlogged"), Some("true"), "前提：原版默认含水");
        assert_eq!(block_for("minecraft:suspicious_sand[dusted=0]"), crate::SAND);
        assert_eq!(block_for("minecraft:deepslate[axis=y]"), crate::STONE);
    }
}
