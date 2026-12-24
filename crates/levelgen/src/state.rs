// 照抄原版 26.3 net/minecraft/world/level/levelgen/RandomState.java
// 改动：缓冲区放在采样环境里，这里不管；地表规则用的部分在 material.rs。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::compile::{CompileContext, Compiler};
use crate::data::{NoiseParameters, WorldgenData, full_name};
use crate::density::DensityFunction;
use crate::noise::{Noise, NormalNoise};
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::sampler::DensitySampler;
use crate::settings::NoiseGeneratorSettings;
use crate::Error;

/// 一个种子的噪声实例和编译好的密度函数，可以多线程共用。
pub struct RandomState {
    noises: Noises,
    compiler: Mutex<Compiler>,
}

struct Noises {
    seed: i64,
    legacy: bool,
    random: PositionalRandomFactory,
    parameters: NoiseParameters,
    made: Mutex<HashMap<String, Arc<Noise>>>,
}

impl RandomState {
    pub fn new(data: &WorldgenData, settings: &NoiseGeneratorSettings, seed: i64) -> Result<Self, Error> {
        let legacy = settings.legacy_random_source;
        let mut source = if legacy { RandomSource::legacy(seed) } else { RandomSource::xoroshiro(seed) };
        let noises = Noises { seed, legacy, random: source.fork_positional(), parameters: data.noises()?, made: Mutex::default() };
        Ok(Self { noises, compiler: Mutex::default() })
    }

    pub fn noise(&self, name: &str) -> Result<Arc<Noise>, Error> {
        let name = full_name(name);
        let parameters = self.noises.parameters.get(&name).ok_or_else(|| Error(format!("没有噪声 {name}")))?;
        Ok(self.noises.get(parameters))
    }

    pub fn sampler(&self, function: &Arc<DensityFunction>) -> Arc<dyn DensitySampler> {
        self.compiler.lock().unwrap().sampler(function, &self.noises)
    }

    /// 地形的总随机源，按位置取。
    pub(crate) fn random(&self) -> PositionalRandomFactory {
        self.noises.random
    }

    pub(crate) fn random_factory(&self, name: &str) -> PositionalRandomFactory {
        self.noises.random.from_hash_of(&full_name(name)).fork_positional()
    }
}

impl Noises {
    fn get(&self, parameters: &NormalNoise) -> Arc<Noise> {
        let mut made = self.made.lock().unwrap();
        let make = || Arc::new(parameters.create(&mut self.random.from_hash_of(&parameters.name)));
        made.entry(parameters.name.clone()).or_insert_with(make).clone()
    }
}

impl CompileContext for Noises {
    fn noise(&self, noise: &NormalNoise) -> Arc<Noise> {
        let legacy = |offset| Arc::new(noise.create_for_legacy_nether_biome(&mut RandomSource::legacy(self.seed.wrapping_add(offset))));
        match noise.name.as_str() {
            "minecraft:nether/temperature" => legacy(0),
            "minecraft:nether/vegetation" => legacy(1),
            _ => self.get(noise),
        }
    }

    fn terrain_random(&self) -> RandomSource {
        if self.legacy { RandomSource::legacy(self.seed) } else { self.random.from_hash_of("minecraft:terrain") }
    }

    fn end_island_random(&self) -> RandomSource {
        RandomSource::legacy(self.seed)
    }
}
