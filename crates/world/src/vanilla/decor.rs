//! 原版的地物：每个区块在没装饰过的地形上装饰一遍，得到改动清单；一列的样子是地形加周围九张清单，按固定次序写
//! （openspec 变更 terrain-features，design.md D1～D4）。

use super::cache::Cache;
use super::{Data, block_for};
use crate::blocks::flag;
use crate::fast::Set;
use crate::height::{cell, uncell};
use crate::{AIR, BlockId, Column, reg};
use glam::IVec3;
use levelgen::ChunkBiomes;
use levelgen::feature::{Decorator, FeatureChunk, PlacedFeature, Region, State, WorldGenLevel, WorldgenRandom, place_treasure};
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Listed {
    pub cell: u32,
    pub block: BlockId,
    pub step: u8,
    /// 属于这张清单的哪棵树（[`Lists::bases`] 的下标加一），0 = 不属于。
    pub plant: u16,
}

/// 装饰出来的一格，建清单用。
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry {
    /// 世界坐标。
    pub pos: IVec3,
    pub block: BlockId,
    pub step: u8,
    /// 哪棵树写的（`bases` 的下标加一），0 = 不是树写的。
    pub plant: u16,
    /// 挡不挡 `OCEAN_FLOOR` 高度图。
    pub blocks: bool,
}

/// 树干底离共同边界多少格以内，邻居的树冠才算（openspec 变更 feature-borders，design.md D3、D4）。
const REACH: i32 = 8;

/// 清单次序排在一个区块前面的四个邻居。
const BEFORE: [(i32, i32); 4] = [(-1, -1), (0, -1), (1, -1), (-1, 0)];

/// 一个区块的改动清单（openspec 变更 feature-borders，design.md D1～D5）。
pub(super) struct Lists {
    /// 按落在周围 3×3 的哪个区块分开；下标 (dx+1) + (dz+1)*3。
    pub by_chunk: [Vec<Listed>; 9],
    /// 每棵树（含倒木、巨型蘑菇）的树干底，世界坐标。
    pub bases: Vec<IVec3>,
    /// 落在排在后面的四个邻居（`by_chunk` 的下标 5..9）里的格子，每列最高的挡高度图的 y；没有的列是 `i16::MIN`。
    cover: [Option<Box<[i16; 256]>>; 4],
    /// 树干底在这个区块里的树，落在这个区块里的树干：(哪棵树, 列内的位置)，按树排。
    trunks: Vec<(u16, u32)>,
    /// 这个区块里结构的容器的 `LootTableSeed`，照 [`Job`] 里容器的先后。
    pub loot: Vec<i64>,
    /// 宝藏箱子之前已写的方块实体数、箱子位置和种子。
    pub chests: Vec<(usize, IVec3, i64)>,
}

/// 一个结构在一个区块里要用随机数的事，照片的先后（openspec 变更 vanilla-extra-villages，design.md D2）。
pub(super) struct Job {
    pub step: u8,
    /// 在这个步骤的全部结构里是第几个（`applyBiomeDecoration` 的 `index`）。
    pub index: u32,
    pub tasks: Vec<Task>,
}

impl Job {
    /// 正常装饰和城市之前的重放都照同一份任务表取随机数。重放只用地形，丢弃容器记录。
    pub(super) fn place(
        &self, data: &levelgen::feature::FeatureData, level: &mut dyn WorldGenLevel, random: &mut WorldgenRandom,
        seed: i64, loot: &mut Vec<i64>, chests: &mut Vec<(usize, IVec3, i64)>,
    ) {
        random.set_feature_seed(seed, self.index as i32, self.step as i32);
        for task in &self.tasks {
            match task {
                Task::Container => loot.push(random.next_long()),
                Task::Feature(f, pos) => {
                    f.place(data, &mut *level, random, *pos);
                }
                Task::Template(blocks) => {
                    for &(p, s) in blocks {
                        level.set_block(p, s);
                    }
                }
                Task::Sink => {
                    random.next_int_bounded(3);
                }
                &Task::Treasure { x, z, after } => {
                    chests.extend(place_treasure(data, &mut *level, random, x, z).map(|(p, seed)| (after, IVec3::new(p.x, p.y, p.z), seed)));
                }
            }
        }
    }
}

/// 按原版次序一起放好的幽匿斑块落在本区块的部分。单独的城市只存差值，混合任务还包含城市模板。
pub(super) struct Patch {
    pub job: (u8, u32),
    pub cells: Vec<(levelgen::feature::BlockPos, State)>,
    pub loot: Vec<i64>,
}

pub(super) enum Task {
    /// 放了一个能记战利品表的容器：取一个种子。
    Container,
    /// 放一个地物片。
    Feature(Arc<PlacedFeature>, levelgen::feature::BlockPos),
    /// 写一片模板。只有这个区块里放过地物片以后的模板才走这里，前面的已经在给 [`Decor::list_on`] 的区块里了。
    Template(Vec<(levelgen::feature::BlockPos, State)>),
    /// 搁浅的沉船在起点区块取走的 `nextInt(3)`；取出来的数在建结构时已经用过了（openspec 变更 vanilla-structures，design.md D3）。
    Sink,
    /// 在世界坐标 (x, z) 这一列埋一个宝藏（同一变更，design.md D4）。
    Treasure { x: i32, z: i32, after: usize },
}

/// 别的地物写了 `id` 的地方长不了树干：不是空气、不可替换、不在 `#minecraft:replaceable_by_trees` 里、也不是原木
/// （`TrunkPlacer.isFree`）。
fn stops_trunk(id: BlockId) -> bool {
    let r = reg();
    id != AIR && !r.state(id).flag(flag::REPLACEABLE) && !r.tag(id, "replaceable_by_trees") && !r.tag(id, "logs")
}

impl Lists {
    /// 区块 (cx, cz) 装饰出来的格子 → 清单。落在别的地物的树上的雪层、贴着树的藤蔓跟那棵树算一组。
    pub fn build(cx: i32, cz: i32, mut entries: Vec<Entry>, bases: Vec<IVec3>) -> Self {
        let key = |p: IVec3| (p.x, p.z, p.y);
        entries.sort_by_key(|e| key(e.pos)); // 装饰给的已经是这个次序
        let r = reg();
        let plant_at = |p: IVec3| entries.binary_search_by_key(&key(p), |e| key(e.pos)).map_or(0, |i| entries[i].plant);
        const SIDES: [(&str, IVec3); 5] = [("up", IVec3::Y), ("north", IVec3::NEG_Z), ("south", IVec3::Z), ("west", IVec3::NEG_X), ("east", IVec3::X)];
        let mut follow: Vec<(usize, u16)> = Vec::new();
        for (i, e) in entries.iter().enumerate().filter(|(_, e)| e.plant == 0 && e.block != AIR) {
            let on = match r.block(e.block).name {
                "snow" => plant_at(e.pos - IVec3::Y),
                "vine" => SIDES.iter().filter(|s| r.is(e.block, s.0, "true")).map(|s| plant_at(e.pos + s.1)).find(|&p| p != 0).unwrap_or(0),
                _ => 0,
            };
            if on != 0 {
                follow.push((i, on));
            }
        }
        for (i, on) in follow {
            entries[i].plant = on;
        }
        let mut out = Self { by_chunk: Default::default(), bases, cover: Default::default(), trunks: Vec::new(), loot: Vec::new(), chests: Vec::new() };
        // 留得多、留得久：先数好，不多占
        let slot = |e: &Entry| (((e.pos.x >> 4) - cx + 1) + ((e.pos.z >> 4) - cz + 1) * 3) as usize;
        let mut sizes = [0; 9];
        entries.iter().for_each(|e| sizes[slot(e)] += 1);
        for (list, n) in out.by_chunk.iter_mut().zip(sizes) {
            list.reserve_exact(n);
        }
        let logs = r.tag_index("logs");
        let is_trunk = |id: BlockId| logs.is_some_and(|t| r.block(id).tags.contains(&t)) || r.block(id).name == "mushroom_stem";
        let home = |p: IVec3| (p.x >> 4, p.z >> 4) == (cx, cz);
        for e in entries {
            let i = slot(&e);
            out.by_chunk[i].push(Listed { cell: cell(e.pos.x, e.pos.y, e.pos.z), block: e.block, step: e.step, plant: e.plant });
            if i == 4 && e.plant != 0 && home(out.bases[e.plant as usize - 1]) && is_trunk(e.block) {
                out.trunks.push((e.plant, cell(e.pos.x, e.pos.y, e.pos.z)));
            }
            if e.blocks && i >= 5 {
                let top = &mut out.cover[i - 5].get_or_insert_with(|| Box::new([i16::MIN; 256]))[((e.pos.x & 15) + (e.pos.z & 15) * 16) as usize];
                *top = (*top).max(e.pos.y as i16);
            }
        }
        out.trunks.sort_unstable();
        out.trunks.shrink_to_fit();
        out
    }

    /// 这张清单在相对区块 `slot`（[`Lists::by_chunk`] 的下标）的 `at` 这一格写的方块。
    fn block_at(&self, slot: usize, at: u32) -> Option<BlockId> {
        let key = |c: u32| {
            let (x, y, z) = uncell(c);
            (x, z, y)
        };
        let list = &self.by_chunk[slot];
        list.binary_search_by_key(&key(at), |e| key(e.cell)).ok().map(|i| list[i].block)
    }

    /// 占多少内存。
    pub fn bytes(&self) -> usize {
        let listed: usize = self.by_chunk.iter().map(Vec::capacity).sum();
        size_of::<Self>() + listed * size_of::<Listed>() + self.bases.capacity() * size_of::<IVec3>() + self.trunks.capacity() * size_of::<(u16, u32)>() + self.loot.capacity() * size_of::<i64>() + self.chests.capacity() * size_of::<(usize, IVec3, i64)>() + self.cover.iter().flatten().count() * 512
    }

    /// 区块 `at` 的这张清单里第 `k` 棵树该不该整棵不写：树干底上方有排在前面的邻居的清单写的、挡高度图的方块，
    /// 或者那个邻居在它的树干上写了树顶不掉的方块（野花簇这种不挡高度图的，不然树干会缺一格）。
    /// `lists` 给邻居的清单，没有地物的给 `None`；只在树干底离共同边界不到 [`REACH`] 格时才去要。
    fn dropped(&self, at: (i32, i32), k: usize, lists: &dyn Fn(i32, i32) -> Option<Arc<Lists>>) -> bool {
        let p = self.bases[k];
        if (p.x >> 4, p.z >> 4) != at {
            return false;
        }
        let (x, z) = (p.x & 15, p.z & 15);
        let plant = k as u16 + 1;
        let own = &self.trunks[self.trunks.partition_point(|t| t.0 < plant)..self.trunks.partition_point(|t| t.0 <= plant)];
        BEFORE.iter().any(|&(dx, dz)| {
            let near = (dx != -1 || x < REACH) && (dx != 1 || x >= 16 - REACH) && (dz != -1 || z < REACH);
            // 从邻居看，这个区块在 (−dx, −dz)
            let slot = ((1 - dx) + (1 - dz) * 3) as usize;
            near && lists(at.0 + dx, at.1 + dz).is_some_and(|b| {
                let covered = b.cover[slot - 5].as_ref().is_some_and(|c| c[(x + z * 16) as usize] as i32 >= p.y);
                covered || own.iter().any(|t| b.block_at(slot, t.1).is_some_and(stops_trunk))
            })
        })
    }
}

/// 列 `c` 要写的格子：周围九个区块的清单里落在这一列的，按清单所属区块的 (z, x) 排；该整棵不写的树不在里面。
/// `lists` 给一个区块的清单，没有地物的给 `None`。
pub(super) fn column_writes(c: (i32, i32), lists: &dyn Fn(i32, i32) -> Option<Arc<Lists>>) -> Vec<Write> {
    let mut out = Vec::new();
    let mut gone: Vec<Option<bool>> = Vec::new();
    for i in 0..9 {
        let at = (c.0 + i as i32 % 3 - 1, c.1 + i as i32 / 3 - 1);
        let Some(l) = lists(at.0, at.1) else { continue };
        gone.clear();
        gone.resize(l.bases.len(), None);
        // 从这个区块看，这一列在反方向
        for e in &l.by_chunk[8 - i] {
            if e.plant != 0 && *gone[e.plant as usize - 1].get_or_insert_with(|| l.dropped(at, e.plant as usize - 1, lists)) {
                continue;
            }
            out.push(Write { step: e.step, cell: e.cell, block: e.block, always: false });
        }
    }
    out
}

pub(super) struct Decor {
    decorator: Decorator,
    lists: Cache<Lists>,
    /// `State` 的编号 → 引擎的方块，第一次碰到时查。
    blocks: Vec<AtomicU32>,
}

const UNKNOWN: u32 = u32::MAX;

/// 一两个人时留多少张清单。
const LISTS: usize = 4096;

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
        Ok(Self { decorator, lists: Cache::new(LISTS), blocks: State::all().map(|_| AtomicU32::new(UNKNOWN)).collect() })
    }

    /// 同时在几处加载（见 [`super::Need`]）。
    pub fn crowd(&self, need: super::Need) {
        self.lists.set_keep(need.keep(LISTS, 1, super::MOST));
    }

    pub fn work(&self) -> crate::generator::Work {
        self.lists.work("lists", Lists::bytes)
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

    /// 周围九个区块（自己和 `grown` 说有地物的邻居）的清单里落在 `c` 这一列的，见 [`column_writes`]。
    pub fn writes(&self, g: &super::NoiseBasedChunkGenerator, c: (i32, i32), grown: impl Fn(i32, i32) -> bool) -> Vec<Write> {
        let near: Vec<(i32, i32)> = (0..9).map(|i| (c.0 + i % 3 - 1, c.1 + i / 3 - 1)).filter(|&(x, z)| grown(x, z)).collect();
        // 还没算的清单，先把它们要的地形和群系备好，再去占清单的位置（`Cache::get` 说的：不占着一个位置去等别的）
        let need = super::around(near.iter().copied().filter(|&(x, z)| self.lists.peek(x, z).is_none()));
        let _ready = (g.bare_many(&need), g.chunk_biomes_many(&need));
        let lists = self.lists.get_many(&near, |x, z| self.list(g, x, z));
        column_writes(c, &|x, z| match near.iter().position(|&a| a == (x, z)) {
            Some(i) => Some(lists[i].clone()),
            // 周围九个以外的：树干底在一边、树伸到了另一边的邻居里才会问到（design.md D4）
            None => grown(x, z).then(|| self.lists.get(x, z, || self.list(g, x, z))),
        })
    }

    /// 一个区块的清单（没结构那一层的）。
    pub fn list_at(&self, g: &super::NoiseBasedChunkGenerator, cx: i32, cz: i32) -> Arc<Lists> {
        if let Some(l) = self.lists.peek(cx, cz) {
            return l;
        }
        let need = super::around([(cx, cz)]);
        let _ready = (g.bare_many(&need), g.chunk_biomes_many(&need));
        self.lists.get(cx, cz, || self.list(g, cx, cz))
    }

    fn list(&self, g: &super::NoiseBasedChunkGenerator, cx: i32, cz: i32) -> Lists {
        self.list_on(g, (cx, cz), std::array::from_fn(|i| g.bare(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1)), None, &[], None)
    }

    /// 官方数据里的放置配置；没有的（数据包自己的）给 `None`。
    pub fn placed_feature(&self, id: &str) -> Option<Arc<PlacedFeature>> {
        self.decorator.data().placed_feature(id).ok()
    }

    /// 在给的九个区块（下标 (dx+1) + (dz+1)*3）上装饰 (cx, cz)。`jobs` 是这个区块里的结构，照放的先后；
    /// 每个步骤先放结构的、再放群系的地物。世界不要地物时（`decorate`）只放结构的。
    pub fn list_on(
        &self, g: &super::NoiseBasedChunkGenerator, (cx, cz): (i32, i32), chunks: [Arc<FeatureChunk>; 9],
        baseline: Option<Arc<FeatureChunk>>, jobs: &[Job], patch: Option<&Patch>,
    ) -> Lists {
        profile::zone!("vanilla_decorate");
        let at = |i: usize| (cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1);
        let biomes: [Arc<ChunkBiomes>; 9] = std::array::from_fn(|i| g.chunk_biomes(at(i).0, at(i).1));
        let biome = |x: i32, y: i32, z: i32| {
            // 放大以后最多往外查一格，落在九个区块以外的取最近的
            let (x, z) = (x.clamp(cx * 4 - 4, cx * 4 + 7), z.clamp(cz * 4 - 4, cz * 4 + 7));
            biomes[(((x >> 2) - cx + 1) + ((z >> 2) - cz + 1) * 3) as usize].get(x, y, z)
        };
        let mut region = Region::new(self.decorator.data(), chunks, g.seed as i64, g.sea_level, &biome);
        if let Some(center) = baseline {
            region.set_center_baseline(center);
        }
        let data = self.decorator.data();
        let (mut loot, mut chests) = (Vec::new(), Vec::new());
        // 26.3 `ChunkGenerator.applyBiomeDecoration` 里放结构的那一段
        let mut structures = |step: usize, seed: i64, random: &mut WorldgenRandom, level: &mut dyn WorldGenLevel| {
            // 城市外一圈可能只有别的结构。按城市在本步骤的编号插入跨界写入，不能盖掉更晚的模板。
            let mut pending = patch.filter(|p| p.job.0 as usize == step);
            let apply = |level: &mut dyn WorldGenLevel, p: &Patch| {
                for &(pos, state) in &p.cells {
                    level.set_block(pos, state);
                }
            };
            for job in jobs.iter().filter(|j| j.step as usize == step) {
                if let Some(p) = pending.filter(|p| p.job.1 <= job.index) {
                    pending = None;
                    apply(level, p);
                    if p.job.1 == job.index {
                        loot.extend_from_slice(&p.loot);
                        continue;
                    }
                }
                job.place(data, level, random, seed, &mut loot, &mut chests);
            }
            if let Some(p) = pending {
                apply(level, p);
            }
        };
        let wanted = biomes.iter().filter(|_| g.decorate).flat_map(|b| b.distinct());
        self.decorator.decorate_with(&mut region, cx, cz, wanted, &mut structures);
        let pos = |p: levelgen::feature::BlockPos| IVec3::new(p.x, p.y, p.z);
        let entries = region.changes_by_step().into_iter().map(|c| Entry { pos: pos(c.pos), block: self.block(c.state), step: c.step, plant: c.plant, blocks: data.blocks_motion(c.state) });
        Lists { loot, chests, ..Lists::build(cx, cz, entries.collect(), region.plants().iter().map(|&p| pos(p)).collect()) }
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
