// 照抄原版 26.3 net/minecraft/world/level/levelgen/{XoroshiroRandomSource,Xoroshiro128PlusPlus,RandomSupport,LegacyRandomSource,BitRandomSource,MarsagliaPolarGaussian}.java
// 改动：两种随机源合成一个枚举；去掉线程检查。

use crate::{hash, mth};

const FLOAT_UNIT: f32 = 5.9604645E-8;
/// 反编译显示成 `1.110223E-16F`，字节码里是 double 常量 2^-53。
const DOUBLE_UNIT: f64 = 1.1102230246251565E-16;

#[derive(Clone, Debug)]
enum Kind {
    Xoroshiro(u64, u64),
    Legacy(i64),
}

#[derive(Clone, Debug)]
pub struct RandomSource {
    kind: Kind,
    next_gaussian: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub enum PositionalRandomFactory {
    Xoroshiro(u64, u64),
    Legacy(i64),
}

fn mix_stafford13(mut z: u64) -> u64 {
    z = (z ^ z >> 30).wrapping_mul(-4658895280553007687i64 as u64);
    z = (z ^ z >> 27).wrapping_mul(-7723592293110705685i64 as u64);
    z ^ z >> 31
}

impl RandomSource {
    pub fn xoroshiro(seed: i64) -> Self {
        let lo = seed as u64 ^ 7640891576956012809;
        let hi = lo.wrapping_add(-7046029254386353131i64 as u64);
        Self::xoroshiro_state(mix_stafford13(lo), mix_stafford13(hi))
    }

    fn xoroshiro_state(lo: u64, hi: u64) -> Self {
        let kind = if lo | hi == 0 { Kind::Xoroshiro(-7046029254386353131i64 as u64, 7640891576956012809) } else { Kind::Xoroshiro(lo, hi) };
        Self { kind, next_gaussian: None }
    }

    pub fn legacy(seed: i64) -> Self {
        Self { kind: Kind::Legacy((seed ^ 25214903917) & 0xFFFF_FFFF_FFFF), next_gaussian: None }
    }

    /// 旧随机源的 `next(bits)`；新随机源取高位。
    fn next(&mut self, bits: u32) -> i32 {
        match &mut self.kind {
            Kind::Xoroshiro(..) => (self.next_long() as u64 >> (64 - bits)) as i32,
            Kind::Legacy(seed) => {
                *seed = seed.wrapping_mul(25214903917).wrapping_add(11) & 0xFFFF_FFFF_FFFF;
                (*seed >> (48 - bits)) as i32
            }
        }
    }

    pub fn next_int(&mut self) -> i32 {
        match self.kind {
            Kind::Xoroshiro(..) => self.next_long() as i32,
            Kind::Legacy(_) => self.next(32),
        }
    }

    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "上限要大于 0：{bound}");
        if let Kind::Xoroshiro(..) = self.kind {
            let b = bound as u32 as u64;
            let mut m = self.next_int() as u32 as u64 * b;
            if (m & 0xFFFF_FFFF) < b {
                let start = (bound as u32).wrapping_neg() as u64 % b;
                while (m & 0xFFFF_FFFF) < start {
                    m = self.next_int() as u32 as u64 * b;
                }
            }
            return (m >> 32) as i32;
        }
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
        match &mut self.kind {
            Kind::Xoroshiro(lo, hi) => {
                let (s0, mut s1) = (*lo, *hi);
                let result = s0.wrapping_add(s1).rotate_left(17).wrapping_add(s0);
                s1 ^= s0;
                *lo = s0.rotate_left(49) ^ s1 ^ s1 << 21;
                *hi = s1.rotate_left(28);
                result as i64
            }
            Kind::Legacy(_) => {
                let upper = self.next(32) as i64;
                (upper << 32).wrapping_add(self.next(32) as i64)
            }
        }
    }

    pub fn next_boolean(&mut self) -> bool {
        match self.kind {
            Kind::Xoroshiro(..) => self.next_long() & 1 != 0,
            Kind::Legacy(_) => self.next(1) != 0,
        }
    }

    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_UNIT
    }

    pub fn next_double(&mut self) -> f64 {
        let bits = match self.kind {
            Kind::Xoroshiro(..) => (self.next_long() as u64 >> 11) as i64,
            Kind::Legacy(_) => {
                let upper = self.next(26) as i64;
                (upper << 27) + self.next(27) as i64
            }
        };
        bits as f64 * DOUBLE_UNIT
    }

    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(v) = self.next_gaussian.take() {
            return v;
        }
        loop {
            let x = 2.0 * self.next_double() - 1.0;
            let y = 2.0 * self.next_double() - 1.0;
            let r = x * x + y * y;
            if r < 1.0 && r != 0.0 {
                let m = (-2.0 * r.ln() / r).sqrt();
                self.next_gaussian = Some(y * m);
                return x * m;
            }
        }
    }

    pub fn next_int_between_inclusive(&mut self, min: i32, max: i32) -> i32 {
        self.next_int_bounded(max - min + 1) + min
    }

    pub fn consume_count(&mut self, rounds: i32) {
        for _ in 0..rounds {
            // 新随机源取 int 也是走一步 long
            self.next_int();
        }
    }

    pub fn fork_positional(&mut self) -> PositionalRandomFactory {
        let first = self.next_long();
        match self.kind {
            Kind::Xoroshiro(..) => PositionalRandomFactory::Xoroshiro(first as u64, self.next_long() as u64),
            Kind::Legacy(_) => PositionalRandomFactory::Legacy(first),
        }
    }
}

impl PositionalRandomFactory {
    pub fn at(&self, x: i32, y: i32, z: i32) -> RandomSource {
        let seed = mth::get_seed(x, y, z);
        match *self {
            Self::Xoroshiro(lo, hi) => RandomSource::xoroshiro_state(seed as u64 ^ lo, hi),
            Self::Legacy(s) => RandomSource::legacy(seed ^ s),
        }
    }

    pub fn from_hash_of(&self, name: &str) -> RandomSource {
        match *self {
            Self::Xoroshiro(lo, hi) => {
                let h = hash::md5(name.as_bytes());
                let part = |i: usize| u64::from_be_bytes(h[i..i + 8].try_into().unwrap());
                RandomSource::xoroshiro_state(part(0) ^ lo, part(8) ^ hi)
            }
            // Java 的 String.hashCode，按 UTF-16 算
            Self::Legacy(s) => RandomSource::legacy(name.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32)) as i64 ^ s),
        }
    }
}
