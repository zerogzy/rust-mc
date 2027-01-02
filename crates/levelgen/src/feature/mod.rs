//! 原版 26.3 的地物（树、花草、冰刺、珊瑚……）：在铺好地表的地形上放方块。
//!
//! 游戏里由 `world::vanilla` 用。读写世界走 [`WorldGenLevel`]，自带一份 3×3 区块的 [`Region`]；方块状态用自己的
//! [`State`]，接进游戏时按名字对。命名照原版类名。取随机数的次序和原版逐次相同，改动任何一处都要重跑
//! `tests/jar_levelgen_*.rs`。设计见 `openspec/` 的 levelgen-features。

mod block_rules;
mod blocks;
mod data;
mod decoration;
mod edge;
mod java;
mod json;
mod kinds;
mod placement;
mod predicate;
mod providers;
mod random;
mod region;
mod state_provider;
mod template;
mod treasure;
mod world;

use std::sync::Arc;

pub use blocks::{BlockId, Fluid, State};
pub use data::{BlockSet, FeatureData};
pub use decoration::{Decorator, is_underground, sort_features};
pub use placement::PlacedFeature;
pub use providers::{HeightContext, HeightProvider, IntProvider};
pub use random::WorldgenRandom;
pub use region::{Change, FeatureChunk, PackedChunk, Region};
pub use structure::{BlockPos, Heightmap};
pub use template::{TemplateBlock, place_blocks};
pub use treasure::place_treasure;
pub use world::WorldGenLevel;

/// 一个配好参数、不带放置配置的地物。
#[derive(Clone)]
pub struct ConfiguredFeature(Arc<dyn kinds::Feature>);

impl ConfiguredFeature {
    /// 就在 `origin` 放。放成了返回 `true`，含义照原版（有的地物没改动方块也算放成）。
    pub fn place(&self, data: &FeatureData, level: &mut dyn WorldGenLevel, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        self.0.place(&mut world::World { level, data }, random, origin)
    }
}
