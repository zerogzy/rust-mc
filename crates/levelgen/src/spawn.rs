// 照抄原版 26.3 net/minecraft/world/level/levelgen/{NoiseSpawnFinder,SpawnTargetPoint}.java
// 和 NoiseBasedChunkGenerator.getOrigin

use std::sync::Arc;

use crate::climate::quantize;
use crate::density::Function;
use crate::sampler::{DensitySampler, SamplerContext};
use crate::state::RandomState;

/// 适合出生的气候：每个密度函数要在的范围，已经量化。
#[derive(Clone, Debug)]
pub struct SpawnTargetPoint {
    pub(crate) parameters: Vec<(Function, [i64; 2])>,
}

const MAX_RADIUS: i64 = 2048;

struct Finder {
    points: Vec<Vec<(Arc<dyn DensitySampler>, [i64; 2])>>,
    context: SamplerContext,
    /// 位置、多不合适（越小越好）。
    best: ([i32; 2], i64),
}

/// 离原点近的宜居处所在的区块。没有写宜居气候时是原点。
pub(crate) fn origin(state: &RandomState, target: &[SpawnTargetPoint]) -> (i32, i32) {
    if target.is_empty() {
        return (0, 0);
    }
    let points = target.iter().map(|p| p.parameters.iter().map(|(f, range)| (state.sampler(f), *range)).collect()).collect();
    let mut f = Finder { points, context: SamplerContext::cached(), best: ([0; 2], 0) };
    f.best = f.fitness(0, 0);
    f.radial_search(2048.0, 512.0);
    f.radial_search(512.0, 32.0);
    let [x, z] = f.best.0;
    (x >> 4, z >> 4)
}

impl Finder {
    fn radial_search(&mut self, max_radius: f32, step: f32) {
        let (mut angle, mut radius) = (0.0f32, step);
        let from = self.best.0;
        while radius <= max_radius {
            let x = from[0] + (libm::sin(angle as f64) * radius as f64) as i32;
            let z = from[1] + (libm::cos(angle as f64) * radius as f64) as i32;
            let candidate = self.fitness(x, z);
            if candidate.1 < self.best.1 {
                self.best = candidate;
            }
            angle += step / radius;
            if angle as f64 > std::f64::consts::TAU {
                angle = 0.0;
                radius += step;
            }
        }
    }

    fn fitness(&mut self, x: i32, z: i32) -> ([i32; 2], i64) {
        let (qx, qz) = (x & !3, z & !3);
        let mut least = i64::MAX;
        for point in &self.points {
            let mut sum = 0;
            for (sampler, [min, max]) in point {
                let v = quantize(sampler.sample_value(&mut self.context, qx, 0, qz));
                let d = (v - max).max(min - v).max(0);
                sum += d * d;
            }
            least = least.min(sum);
        }
        let far = x as i64 * x as i64 + z as i64 * z as i64;
        ([x, z], least.wrapping_mul(MAX_RADIUS * MAX_RADIUS).wrapping_add(far))
    }
}
