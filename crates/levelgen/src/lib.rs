//! 原版 26.3 世界生成的算法核心：随机数、噪声、密度函数、群系、地表规则。结果和原版逐位一致。
//! 数据（json）运行时从本机的官方 jar 读，不打包。还没接进游戏。设计见 openspec 变更 levelgen-noise 的 design.md。
//!
//! 用法：`WorldgenData::open(jar)` → `noise_settings("overworld")`（要地下实心的底层取法再调 `without_caves()`）→
//! `ChunkGenerator::new` → `generate(cx, cz)`。

mod biome;
mod chunk;
mod climate;
mod compile;
mod data;
mod density;
pub mod feature;
mod hash;
mod interval;
mod material;
mod mth;
mod names;
mod noise;
mod overworld_biomes;
mod random;
mod sampler;
mod settings;
mod spawn;
mod state;
mod surface;
mod volume;

pub use biome::{Biome, ChunkBiomes, biome_info_noise};
pub use chunk::{Chunk, ChunkGenerator, Neighborhood};
pub use climate::{MultiNoiseBiomeSource, ParameterPoint};
pub use data::WorldgenData;
pub use density::DensityFunction;
pub use hash::md5;
pub use material::MaterialRule;
pub use names::{BiomeKey, BlockState};
pub use noise::{BlendedNoise, Noise, NormalNoise, SimplexNoise};
pub use random::{PositionalRandomFactory, RandomSource};
pub use sampler::{DensitySampler, SamplerContext};
pub use settings::{NoiseGeneratorSettings, NoiseRouter};
pub use spawn::SpawnTargetPoint;
pub use state::RandomState;
pub use surface::{BedrockFloor, SurfacePoint};
pub use volume::DensityVolume;

/// 读数据或造生成器时的错误，文本里写明是哪个文件。
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
