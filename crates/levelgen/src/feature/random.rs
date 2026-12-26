// 照抄原版 26.3 net/minecraft/world/level/levelgen/{WorldgenRandom,LegacyRandomSource,BitRandomSource,MarsagliaPolarGaussian}.java
// 改动：里面的随机源固定是 Xoroshiro（装饰只用它），所以每个数都从 `next(bits)` 来。

use structure::Direction;

use crate::RandomSource;

/// 装饰用的随机数。同一个种子下取的数和直接用 [`RandomSource`] 不同。
#[derive(Clone, Debug)]
pub struct WorldgenRandom {
    source: RandomSource,
    gaussian: Option<f64>,
}

impl WorldgenRandom {
    pub fn new(seed: i64) -> Self {
        Self { source: RandomSource::xoroshiro(seed), gaussian: None }
    }

    /// 高斯数的缓存留着，照原版。
    pub fn set_seed(&mut self, seed: i64) {
        self.source = RandomSource::xoroshiro(seed);
    }

    /// `x`、`z` 是区块最小角的方块坐标。
    pub fn set_decoration_seed(&mut self, seed: i64, x: i32, z: i32) -> i64 {
        self.set_seed(seed);
        let scale = [self.next_long() | 1, self.next_long() | 1];
        let result = (x as i64).wrapping_mul(scale[0]).wrapping_add((z as i64).wrapping_mul(scale[1])) ^ seed;
        self.set_seed(result);
        result
    }

    pub fn set_feature_seed(&mut self, seed: i64, index: i32, step: i32) {
        self.set_seed(seed.wrapping_add(index as i64).wrapping_add(10000 * step as i64));
    }

    #[inline]
    fn next(&mut self, bits: u32) -> i32 {
        (self.source.next_long() as u64 >> (64 - bits)) as i32
    }

    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "上限要大于 0：{bound}");
        if bound & (bound - 1) == 0 {
            return (bound as i64 * self.next(31) as i64 >> 31) as i32;
        }
        loop {
            let sample = self.next(31);
            let modulo = sample % bound;
            if sample.wrapping_sub(modulo).wrapping_add(bound - 1) >= 0 {
                return modulo;
            }
        }
    }

    pub fn next_long(&mut self) -> i64 {
        let upper = self.next(32) as i64;
        (upper << 32).wrapping_add(self.next(32) as i64)
    }

    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * 5.9604645E-8
    }

    pub fn next_double(&mut self) -> f64 {
        let upper = self.next(26) as i64;
        ((upper << 27) + self.next(27) as i64) as f64 * 1.1102230246251565E-16
    }

    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(v) = self.gaussian.take() {
            return v;
        }
        loop {
            let x = 2.0 * self.next_double() - 1.0;
            let y = 2.0 * self.next_double() - 1.0;
            let r = x * x + y * y;
            if r < 1.0 && r != 0.0 {
                let m = (-2.0 * structure::ln::ln(r) / r).sqrt();
                self.gaussian = Some(y * m);
                return x * m;
            }
        }
    }

    /// `Mth.nextInt`：两头都含；`min >= max` 时返回 `min`，不取数。
    pub fn between(&mut self, min: i32, max: i32) -> i32 {
        if min >= max { min } else { self.next_int_bounded(max - min + 1) + min }
    }

    /// `Mth.randomBetweenInclusive`：两头都含，总要取数。
    pub(crate) fn between_inclusive(&mut self, min: i32, max: i32) -> i32 {
        self.next_int_bounded(max - min + 1) + min
    }

    pub(crate) fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.next_int_bounded(list.len() as i32) as usize]
    }

    /// `Direction.Plane.HORIZONTAL.getRandomDirection`。
    pub(crate) fn horizontal(&mut self) -> Direction {
        self.pick(&Direction::HORIZONTAL)
    }

    /// `Util.shuffle`。
    pub(crate) fn shuffle<T>(&mut self, list: &mut [T]) {
        for i in (2..=list.len()).rev() {
            let j = self.next_int_bounded(i as i32) as usize;
            list.swap(i - 1, j);
        }
    }
}
