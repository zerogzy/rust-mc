//! 原版主世界的地形：`levelgen` 的底层取法（没有洞穴、含水层、矿脉）接成 [`ChunkGenerator`]
//! （openspec 变更 vanilla-terrain，design.md D5～D8）。
//!
//! 数据从本机的官方 jar 读，同一个 jar 一个进程里只读一次。

use crate::biome::{Biomes, Tags};
use crate::climate::Climate;
use crate::generator::{ChunkGenerator, GeneratorContext};
use crate::height::uncell;
use crate::section::Section;
use crate::terrain_gen::{Ground, biome as ie, buried, put_features, stones};
use crate::worldgen::{Grounds, Rules, Zone};
use crate::{AIR, BEDROCK, BlockId, Column, DIRT, GRASS, LevelHeight, STONE, reg};
use levelgen::{BedrockFloor, BiomeKey, BlockState, ChunkBiomes, MultiNoiseBiomeSource, Neighborhood, WorldgenData};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// 主世界的噪声设置，也是存档里 `settings` 写的名字。
pub const SETTINGS: &str = "minecraft:overworld";

/// 引擎里没有、换成别的方块的（design.md D6）：深板岩归扩展模组。
const INSTEAD: [(&str, BlockId); 1] = [("minecraft:deepslate", STONE)];

/// `levelgen` 的方块名 → 引擎的方块。引擎没有、表里也没写的写一条警告，当作石头。
pub fn block_for(name: &str) -> BlockId {
    if let Some(&(_, id)) = INSTEAD.iter().find(|(n, _)| *n == name) {
        return id;
    }
    let (block, props) = name.split_once('[').map_or((name, ""), |(n, p)| (n, p.trim_end_matches(']')));
    let r = reg();
    let Some(id) = r.default_of(block) else {
        crate::log::warn(format!("原版地形用到的方块 {name} 引擎里没有，换成石头"));
        return STONE;
    };
    props.split(',').filter_map(|p| p.split_once('=')).fold(id, |id, (k, v)| r.with(id, k, v))
}

/// 从 jar 读出来、和种子无关的东西。
struct Data {
    worldgen: WorldgenData,
    biomes: Arc<Biomes>,
}

/// 同一个 jar 只读一次（约 0.5 秒）。模组的群系标签进程里不变，不进键。
fn data(jar: &Path, tags: &Tags) -> Result<Arc<Data>, String> {
    static LOADED: Mutex<Option<(PathBuf, Arc<Data>)>> = Mutex::new(None);
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, d)) = &*loaded
        && p == jar
    {
        return Ok(d.clone());
    }
    let worldgen = WorldgenData::open(jar).map_err(|e| e.0)?;
    let sea = worldgen.noise_settings(SETTINGS).map_err(|e| e.0)?.sea_level;
    let biomes = Arc::new(Biomes::open(jar, &worldgen, sea, tags)?);
    let d = Arc::new(Data { worldgen, biomes });
    *loaded = Some((jar.to_owned(), d.clone()));
    Ok(d)
}

/// 按区块位置留着算过的东西，分片加锁，满了扔掉较早的一半。
struct Cache<T> {
    shards: [Mutex<Shard<T>>; SHARDS],
}

struct Shard<T> {
    map: HashMap<(i32, i32), (u64, Arc<T>)>,
    tick: u64,
}

const SHARDS: usize = 16;
/// 每一片留多少个；一共 4096 个区块。
const PER_SHARD: usize = 256;

impl<T> Cache<T> {
    fn new() -> Self {
        Self { shards: std::array::from_fn(|_| Mutex::new(Shard { map: HashMap::new(), tick: 0 })) }
    }

    /// 没有就算一个。算的时候不拿锁，两个线程可能各算一遍，结果一样。
    fn get(&self, cx: i32, cz: i32, make: impl FnOnce() -> T) -> Arc<T> {
        let shard = &self.shards[((cx & 3) | (cz & 3) << 2) as usize];
        {
            let mut s = shard.lock().unwrap();
            s.tick += 1;
            let now = s.tick;
            if let Some(e) = s.map.get_mut(&(cx, cz)) {
                e.0 = now;
                return e.1.clone();
            }
        }
        let v = Arc::new(make());
        let mut s = shard.lock().unwrap();
        if s.map.len() >= PER_SHARD {
            let mut ticks: Vec<u64> = s.map.values().map(|e| e.0).collect();
            let mid = ticks.len() / 2;
            let cut = *ticks.select_nth_unstable(mid).1;
            s.map.retain(|_, e| e.0 >= cut);
        }
        s.tick += 1;
        let now = s.tick;
        s.map.insert((cx, cz), (now, v.clone()));
        v
    }
}

/// 一个区块的地面，细的远景用。
struct Tops {
    ground: [Ground; 256],
}

/// 原版 `NoiseBasedChunkGenerator`，只有主世界的底层取法。
pub struct NoiseBasedChunkGenerator {
    noise: levelgen::ChunkGenerator,
    floor: BedrockFloor,
    height: LevelHeight,
    sea_level: i32,
    /// 下标是 [`BlockState::index`]。
    blocks: Vec<BlockId>,
    biomes: Arc<Biomes>,
    chunk_biomes: Cache<ChunkBiomes>,
    tops: Cache<Tops>,
    /// 模组的地物；没有时是 None。
    rules: Option<Arc<Rules>>,
    seed: u64,
}

/// 这些区段（按位）放开：各自一份，不再算没动过的地底。
fn open_sections(col: &mut Column, which: u128) {
    for (_, s) in col.sections.iter_mut().enumerate().filter(|(i, _)| which >> i & 1 != 0) {
        if buried(s)
            && let Some(s) = s
        {
            *s = Arc::new((**s).clone().open());
        }
    }
}

/// 设置要是主世界的噪声设置，维度类型的高度要和它一样。
pub(crate) fn factory(c: &GeneratorContext) -> Result<Box<dyn ChunkGenerator>, String> {
    let name = c.settings["settings"].as_str().unwrap_or(SETTINGS);
    if name != SETTINGS {
        return Err(format!("现在只有主世界的地形设置 {SETTINGS}，没有 {name}"));
    }
    let jar = c.jar.ok_or("没找到原版 26.3 的官方 jar，原版地形的数据要从那里读")?;
    let mut g = NoiseBasedChunkGenerator::new(jar, c.seed, c.dimension.height, c.biome_tags)?;
    g.rules = c.table.clone().and_then(|t| Rules::by_biome(t, c.generated, &g.biomes, g.height)).map(Arc::new);
    Ok(Box::new(g))
}

impl NoiseBasedChunkGenerator {
    pub fn new(jar: &Path, seed: i64, height: LevelHeight, tags: &Tags) -> Result<Self, String> {
        let data = data(jar, tags)?;
        let settings = data.worldgen.noise_settings(SETTINGS).and_then(|s| s.without_caves()).map_err(|e| e.0)?;
        if (settings.min_y, settings.height) != (height.min_y(), height.height()) {
            return Err(format!("地形设置的高度是 {} 起 {} 格，维度类型的是 {} 起 {} 格，对不上", settings.min_y, settings.height, height.min_y(), height.height()));
        }
        let sea_level = settings.sea_level;
        let noise = levelgen::ChunkGenerator::new(&data.worldgen, settings, MultiNoiseBiomeSource::overworld(), seed).map_err(|e| e.0)?;
        // 生成器建好以后，它会给的方块名全部登记过了
        let blocks = BlockState::all().iter().map(|b| block_for(b.name())).collect();
        let floor = BedrockFloor::new(noise.state(), height.min_y());
        Ok(Self { noise, floor, height, sea_level, blocks, biomes: data.biomes.clone(), chunk_biomes: Cache::new(), tops: Cache::new(), rules: None, seed: seed as u64 })
    }

    fn chunk_biomes(&self, cx: i32, cz: i32) -> Arc<ChunkBiomes> {
        self.chunk_biomes.get(cx, cz, || self.noise.chunk_biomes(cx, cz))
    }

    fn band(&self, cx: i32, cz: i32) -> levelgen::Chunk {
        let around: [Arc<ChunkBiomes>; 9] = std::array::from_fn(|i| self.chunk_biomes(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1));
        self.noise.generate_band_with(cx, cz, &Neighborhood(std::array::from_fn(|i| &*around[i])))
    }

    fn block(&self, b: BlockState) -> BlockId {
        self.blocks[b.index()]
    }

    fn ground(&self, top: i32, id: BlockId) -> Ground {
        let water = if top < self.sea_level - 1 { self.sea_level - 1 } else { self.height.min_y() - 1 };
        Ground { top, id, fill: if id == GRASS { DIRT } else { id }, water, cover: 0, sea: false }
    }

    fn build(&self, cx: i32, cz: i32) -> Column {
        let band = self.band(cx, cz);
        let (low, high) = (band.min_y(), band.min_y() + band.height());
        let mut col = Column::with_height(self.height);
        for i in 0..self.height.sections() {
            let y0 = self.height.section_y(i) * 16;
            if y0 >= high {
                break;
            }
            let solid = |s: Section| Some(Arc::new(s));
            col.sections[i] = if y0 + 16 <= low {
                // 段以下全是石头；最底下几格是基岩，每一列不一样，不能共用
                if i > 0 { Some(stones()) } else { solid(Section::from_fn(|k| self.under(cx, cz, k, y0)).buried()) }
            } else {
                let s = Section::from_fn(|k| {
                    let y = y0 + (k >> 8) as i32;
                    if y < low { self.under(cx, cz, k, y0) } else { self.block(band.get(k & 15, y, k >> 4 & 15)) }
                });
                if s.uniform() == Some(AIR) { None } else { solid(s) }
            };
        }
        col
    }

    /// 段以下的一格，`k` 是区段内的下标，`y0` 是区段最低一层。
    fn under(&self, cx: i32, cz: i32, k: usize, y0: i32) -> BlockId {
        let (x, y, z) = (cx * 16 + (k & 15) as i32, y0 + (k >> 8) as i32, cz * 16 + (k >> 4 & 15) as i32);
        if self.floor.is_bedrock(x, y, z) { BEDROCK } else { STONE }
    }

    /// 真正生成的一列的地面：最高的实心方块（水不算，冰算）。
    fn tops_of(&self, col: &Column) -> Tops {
        let high = col.sections.iter().rposition(|s| s.is_some()).map_or(self.height.min_y(), |i| self.height.section_y(i) * 16 + 15);
        let at = |i: usize| {
            let (x, z) = (i & 15, i >> 4);
            // 不用 Column::top：它不认冰和细雪
            let mut y = high;
            while y >= self.height.min_y() && matches!(col.get(x, y, z), id if id == AIR || reg().state(id).fluid != 0) {
                y -= 1;
            }
            self.ground(y, col.get(x, y, z))
        };
        Tops { ground: std::array::from_fn(at) }
    }

    fn tops(&self, cx: i32, cz: i32) -> Arc<Tops> {
        self.tops.get(cx, cz, || self.tops_of(&self.build(cx, cz)))
    }

    /// 放模组的地物，做法和真实地球的 `Planet::features` 一样，只是按群系挑、高度不换算、没有引擎自带的矿。
    fn features(&self, rules: &Arc<Rules>, col: &mut Column, c: (i32, i32), open: u128) {
        let r = rules.reach();
        let plots: Vec<Arc<Tops>> = (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (dx, dz))).map(|(dx, dz)| self.tops(c.0 + dx, c.1 + dz)).collect();
        let near = |i: usize| ((i as i32 % 3 - 1), (i as i32 / 3 - 1));
        let tops: [i16; 9] = std::array::from_fn(|i| {
            let (dx, dz) = near(i);
            plots[((dz + r) * (2 * r + 1) + dx + r) as usize].ground.iter().map(|g| g.top).min().unwrap() as i16
        });
        col.tops = Some(tops);
        let ground = Grounds { height: col.height, at: c, r, cols: plots.iter().map(|p| &p.ground).collect() };
        let zones = std::array::from_fn(|i| {
            let (dx, dz) = near(i);
            Zone::Biome(self.surface_biome((c.0 + dx) * 16 + 8, (c.1 + dz) * 16 + 8))
        });
        let mut mods = rules.column(c, zones);
        let bare = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | ((s.is_some() && !buried(s)) as u128) << i);
        open_sections(col, open);
        mods.ores(col, c, self.seed, bare | open, Some(&ground));
        let (late, now): (Vec<_>, Vec<_>) =
            mods.customs(&tops, c, self.seed, &ground).into_iter().partition(|w| col.height.index(uncell(w.1).1 >> 4).is_some_and(|i| buried(&col.sections[i])));
        mods.keep(late.into_iter().map(|(_, k, id)| (k, id)).collect());
        col.mods = Some(Arc::new(mods));
        put_features(col, now.iter());
    }

    /// 地面上的群系。不能用固定的高度问：高山底下是洞穴的群系。
    fn surface_biome(&self, x: i32, z: i32) -> BiomeKey {
        self.noise.surface_biomes(x & !3, z & !3, 4, 1, 1)[0]
    }

    /// 直接用的底层生成器（测试和跑分用）。
    pub fn noise(&self) -> &levelgen::ChunkGenerator {
        &self.noise
    }
}

impl ChunkGenerator for NoiseBasedChunkGenerator {
    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>> {
        profile::zone!("vanilla_column");
        let mut col = self.build(cx, cz);
        self.tops.get(cx, cz, || self.tops_of(&col));
        if let Some(r) = &self.rules {
            self.features(r, &mut col, (cx, cz), open);
        }
        Some(Arc::new(col))
    }

    fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        let which = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | (which >> i & 1 & buried(s) as u128) << i);
        if let Some(m) = col.mods.clone() {
            open_sections(col, which);
            m.ores(col, (cx, cz), self.seed, which, None);
            m.unbury(col, which);
        }
        which
    }

    fn feature_set(&self) -> crate::generated::Set {
        self.rules.as_ref().map(|r| r.set()).unwrap_or_default()
    }

    /// 一格不到 4 格宽时取真正生成的列；再宽的只问格点上的密度（design.md D8）。
    fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        profile::zone!("vanilla_grounds");
        let at = |i: usize| (x0 + (i % n) as i32 * step + step / 2, z0 + (i / n) as i32 * step + step / 2);
        if step < 4 {
            let mut last: Option<((i32, i32), Arc<Tops>)> = None;
            return Some((0..n * n).map(|i| {
                let (x, z) = at(i);
                let c = (x >> 4, z >> 4);
                if last.as_ref().is_none_or(|l| l.0 != c) {
                    last = Some((c, self.tops(c.0, c.1)));
                }
                last.as_ref().unwrap().1.ground[((z & 15) << 4 | x & 15) as usize]
            }).collect());
        }
        // 每一格的中间，往下取到密度的插值格点上
        let (x, z) = at(0);
        Some(self.noise.surface_points(x & !3, z & !3, step, n).iter().map(|p| self.ground(p.top, self.block(p.block))).collect())
    }

    fn climate(&self, cx: i32, cz: i32) -> Climate {
        let (x, z) = (cx * 16 + 8, cz * 16 + 8);
        self.biomes.climate(self.surface_biome(x, z), x, z)
    }

    /// 照群系标签和名字对到沉浸工程要的那几种。
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        let b = self.surface_biome(x, z);
        let of = |names: &[&str], bit| if names.iter().any(|n| self.biomes.is(b, n)) { bit } else { 0 };
        Some(of(&["#is_ocean"], ie::OCEAN)
            | of(&["#is_river"], ie::RIVER)
            | of(&["swamp", "mangrove_swamp"], ie::SWAMP)
            | of(&["#is_beach"], ie::BEACH)
            | of(&["#is_mountain"], ie::MOUNTAIN)
            | of(&["#is_badlands"], ie::BADLANDS)
            | of(&["#is_taiga"], ie::TAIGA)
            | of(&["desert", "plains", "sunflower_plains", "snowy_plains", "#is_badlands", "#is_savanna"], ie::CLAY_PAN)
            | of(&["warm_ocean", "lukewarm_ocean", "deep_lukewarm_ocean"], ie::WARM_OCEAN))
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> Option<BiomeKey> {
        Some(self.noise.biome_with(x, y, z, |cx, cz| self.chunk_biomes(cx, cz)))
    }

    fn surface_biomes(&self, x0: i32, z0: i32, step: i32, nx: usize, nz: usize) -> Option<Vec<BiomeKey>> {
        Some(self.noise.surface_biomes(x0 & !3, z0 & !3, step, nx, nz))
    }

    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{DimensionType, Registry};
    use crate::terrain_gen::Terrain;

    fn terrain(seed: i64) -> Terrain {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
        let r = Registry::builtin();
        let p = r.preset("minecraft:normal").unwrap();
        r.create(p.id, p.overworld.clone(), &GeneratorContext { seed, settings: &p.overworld.settings, dimension: &DimensionType::overworld(), jar: Some(&jar), bare: &[], generated: &Default::default(), table: None, biome_tags: &Tags::new() }).unwrap()
    }

    /// 细远景的地面就是真正生成的列的地面；粗远景的高度差平均不超过 2 格。
    #[test]
    fn jar_grounds_match_columns() {
        let t = terrain(12345);
        let fine = t.grounds(-32, 48, 2, 16).unwrap();
        for (i, g) in fine.iter().enumerate() {
            let (x, z) = (-32 + (i % 16) as i32 * 2 + 1, 48 + (i / 16) as i32 * 2 + 1);
            let col = t.column(x >> 4, z >> 4, 0).unwrap();
            assert_eq!(g.id, col.get((x & 15) as usize, g.top, (z & 15) as usize), "({x}, {z})");
        }
        let (mut off, mut n) = (0, 0);
        for (x0, z0) in [(0, 0), (4096, 0), (0, 4096), (-4096, -4096)] {
            let (fine, coarse) = (t.grounds(x0, z0, 1, 64).unwrap(), t.grounds(x0, z0, 4, 16).unwrap());
            for (i, c) in coarse.iter().enumerate() {
                let f = fine[(i / 16 * 4 + 2) * 64 + i % 16 * 4 + 2];
                off += (c.top - f.top).abs();
                n += 1;
            }
        }
        assert!(off <= 2 * n, "{n} 点共差 {off} 格");
    }

    /// 放开的区段不再算没动过的地底（不然光照和网格会跳过它），方块不变，没点名的不动。
    #[test]
    fn opened_sections_are_not_buried() {
        let mut col = Column::with_height(DimensionType::overworld().height);
        col.sections[0] = Some(Arc::new(Section::from_fn(|k| if k < 256 { BEDROCK } else { STONE }).buried()));
        col.sections[1] = Some(stones());
        col.sections[2] = Some(stones());
        assert!(col.sections[..3].iter().all(buried), "前提：三段都是没动过的地底");
        open_sections(&mut col, 0b101);
        assert_eq!([0, 1, 2].map(|i| buried(&col.sections[i])), [false, true, false]);
        assert_eq!([-64, -63, -48, -32].map(|y| col.get(5, y, 5)), [BEDROCK, STONE, STONE, STONE]);
    }

    /// 最底下的区段标成没有动过的地底，改过就不是了。
    #[test]
    fn jar_bedrock_section_is_buried_until_changed() {
        let t = terrain(1);
        let mut col = (*t.column(0, 0, 0).unwrap()).clone();
        assert!(crate::terrain_gen::buried(&col.sections[0]));
        col.set(3, -60, 3, AIR);
        assert!(!crate::terrain_gen::buried(&col.sections[0]));
    }
}
