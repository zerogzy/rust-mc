// 照抄原版 26.3 net/minecraft/world/level/levelgen/{XoroshiroRandomSource,Xoroshiro128PlusPlus,RandomSupport,LegacyRandomSource,BitRandomSource,MarsagliaPolarGaussian}.java
// 改动：两种随机源合成一个枚举；去掉线程检查。旧随机源用 `structure::random::LegacyRandom`（全工作区只有那一份）。

use structure::random::LegacyRandom;

use crate::{hash, mth};

const FLOAT_UNIT: f32 = 5.9604645E-8;
/// 反编译显示成 `1.110223E-16F`，字节码里是 double 常量 2^-53。
const DOUBLE_UNIT: f64 = 1.1102230246251565E-16;

#[derive(Clone, Debug)]
enum Kind {
    Xoroshiro(u64, u64),
    /// 48 位线性同余的旧随机源，和结构用的是同一份实现。
    Legacy(LegacyRandom),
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

/// `RandomSupport.seedFromHashOf`
fn seed_from_hash_of(name: &str) -> [u64; 2] {
    let h = u128::from_be_bytes(hash::md5(name.as_bytes()));
    [(h >> 64) as u64, h as u64]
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

    /// 随机序列的开头（`RandomSequence`）：没混过的 128 位种子异或名字的 MD5，再混。
    pub fn sequence(seed: i64, name: Option<&str>) -> Self {
        let mut lo = seed as u64 ^ 7640891576956012809;
        let mut hi = lo.wrapping_add(-7046029254386353131i64 as u64);
        if let Some(name) = name {
            let [a, b] = seed_from_hash_of(name);
            (lo, hi) = (lo ^ a, hi ^ b);
        }
        Self::xoroshiro_state(mix_stafford13(lo), mix_stafford13(hi))
    }

    /// 存档用的状态；旧随机源没有。
    pub fn state(&self) -> Option<[u64; 2]> {
        match self.kind {
            Kind::Xoroshiro(lo, hi) => Some([lo, hi]),
            Kind::Legacy(_) => None,
        }
    }

    pub fn from_state([lo, hi]: [u64; 2]) -> Self {
        Self::xoroshiro_state(lo, hi)
    }

    pub fn legacy(seed: i64) -> Self {
        Self { kind: Kind::Legacy(LegacyRandom::new(seed)), next_gaussian: None }
    }

    pub fn next_int(&mut self) -> i32 {
        if let Kind::Legacy(r) = &mut self.kind {
            return r.next_int();
        }
        self.next_long() as i32
    }

    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "上限要大于 0：{bound}");
        if let Kind::Legacy(r) = &mut self.kind {
            return r.next_int_bound(bound);
        }
        let b = bound as u32 as u64;
        let mut m = self.next_int() as u32 as u64 * b;
        if (m & 0xFFFF_FFFF) < b {
            let start = (bound as u32).wrapping_neg() as u64 % b;
            while (m & 0xFFFF_FFFF) < start {
                m = self.next_int() as u32 as u64 * b;
            }
        }
        (m >> 32) as i32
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
            Kind::Legacy(r) => r.next_long(),
        }
    }

    pub fn next_boolean(&mut self) -> bool {
        if let Kind::Legacy(r) = &mut self.kind {
            return r.next_bool();
        }
        self.next_long() & 1 != 0
    }

    pub fn next_float(&mut self) -> f32 {
        if let Kind::Legacy(r) = &mut self.kind {
            return r.next_float();
        }
        // 取高 24 位
        (self.next_long() as u64 >> 40) as f32 * FLOAT_UNIT
    }

    pub fn next_double(&mut self) -> f64 {
        if let Kind::Legacy(r) = &mut self.kind {
            return r.next_double();
        }
        (self.next_long() as u64 >> 11) as f64 * DOUBLE_UNIT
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
                let m = (-2.0 * structure::ln::ln(r) / r).sqrt();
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
                let [a, b] = seed_from_hash_of(name);
                RandomSource::xoroshiro_state(a ^ lo, b ^ hi)
            }
            // Java 的 String.hashCode，按 UTF-16 算
            Self::Legacy(s) => RandomSource::legacy(name.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32)) as i64 ^ s),
        }
    }
}
