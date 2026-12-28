//! 不靠生成器，在运行时摆原版数据包里的地物：树苗长树（openspec 变更 trees-mod，design.md D2）。
//! 超平坦、厚平地、真实地球的生成器没有原版地物，树苗也要照原版长。

use super::{block_for, feature_state, known_block};
use crate::{BlockId, LevelHeight};
use levelgen::BiomeKey;
use levelgen::feature::{BlockPos, FeatureChunk, FeatureData, Region, State, WorldgenRandom};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// 原版的地物，第一次用到时从官方 jar 读。
pub struct Plants {
    jar: Option<PathBuf>,
    data: OnceLock<Option<Arc<FeatureData>>>,
}

impl Default for Plants {
    /// 没有 jar 的：什么都摆不了。
    fn default() -> Self {
        Self::new(None)
    }
}

impl Plants {
    pub fn new(jar: Option<PathBuf>) -> Self {
        Self { jar, data: OnceLock::new() }
    }

    /// 读出来；读不了时写一条警告，以后都是 None。约 0.5 秒，打开世界时先在后台调一次，免得第一棵树长的时候卡。
    pub fn data(&self) -> Option<&Arc<FeatureData>> {
        self.data
            .get_or_init(|| {
                let read = match &self.jar {
                    Some(jar) => super::loaded_features(jar).map_or_else(|| FeatureData::open(jar).map(Arc::new).map_err(|e| e.0), Ok),
                    None => Err("没找到原版 26.3 的官方 jar".into()),
                };
                read.inspect_err(|e| crate::log::warn(format!("原版的树读不了，树苗长不成树：{e}"))).ok()
            })
            .as_ref()
    }

    /// 树 `id` 的树干基础高（26.3 `TrunkPlacer.getBaseHeight`）；不是树、读不了时是 None。
    pub fn base_height(&self, id: &str) -> Option<i32> {
        Some(self.data()?.feature_json(id)?["trunk_placer"]["base_height"].as_i64()? as i32)
    }

    /// 在 `pos` 摆地物 `id`，参数和返回同 [`crate::generator::ChunkGenerator::place_feature`]。群系一律当平原：树不看群系。
    pub fn place(&self, id: &str, pos: [i32; 3], seed: i64, height: LevelHeight, block: &dyn Fn(i32, i32, i32) -> BlockId) -> (bool, Vec<([i32; 3], BlockId)>) {
        let Some(data) = self.data() else { return (false, Vec::new()) };
        let plains = BiomeKey::of("minecraft:plains");
        place(data, id, pos, seed, &Around { seed: 0, sea_level: 63, height, biome: &|_, _, _| plains, block, to_block: &|s| block_for(&s.full_name()) })
    }
}

/// 摆地物时周围的世界。
pub(super) struct Around<'a> {
    pub seed: i64,
    pub sea_level: i32,
    pub height: LevelHeight,
    /// 按 1/4 坐标的群系。
    pub biome: &'a dyn Fn(i32, i32, i32) -> BiomeKey,
    pub block: &'a dyn Fn(i32, i32, i32) -> BlockId,
    pub to_block: &'a dyn Fn(State) -> BlockId,
}

pub(super) fn place(data: &FeatureData, id: &str, [x, y, z]: [i32; 3], seed: i64, w: &Around) -> (bool, Vec<([i32; 3], BlockId)>) {
    let feature = match data.feature(id) {
        Ok(f) => f,
        Err(e) => {
            crate::log::warn(format!("地物 {id} 读不了：{}", e.0));
            return (false, Vec::new());
        }
    };
    let (cx, cz) = (x >> 4, z >> 4);
    let mut known = HashMap::new();
    let chunks = std::array::from_fn(|i| {
        let (cx, cz) = (cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1);
        let state = |x: i32, y: i32, z: i32| {
            let id = (w.block)(cx * 16 + x, y, cz * 16 + z);
            *known.entry(id).or_insert_with(|| feature_state(id))
        };
        Arc::new(FeatureChunk::from_fn(data, [cx, cz], w.height.min_y(), w.height.height(), state))
    });
    let mut region = Region::new(data, chunks, w.seed, w.sea_level, w.biome);
    let placed = feature.place(data, &mut region, &mut WorldgenRandom::new(seed), BlockPos::new(x, y, z));
    let changes = region.changes().into_iter().filter(|(_, s)| known_block(s.block().name()));
    (placed, changes.map(|(p, s)| ([p.x, p.y, p.z], (w.to_block)(s))).collect())
}
