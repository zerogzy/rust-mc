//! 原版的随机数：`LegacyRandomSource`（48 位线性同余）、`WorldgenRandom` 的几种设种子、`Util.shuffle`、`Mth.getSeed`。
//! `levelgen-noise` 也有一份，接进游戏时再合成一份（debt.md）。

const MULTIPLIER: u64 = 25214903917;
const MASK: u64 = (1 << 48) - 1;

#[derive(Clone, Debug)]
pub struct LegacyRandom {
    seed: u64,
    next_gaussian: Option<f64>,
}

impl LegacyRandom {
    pub fn new(seed: i64) -> LegacyRandom {
        LegacyRandom { seed: (seed as u64 ^ MULTIPLIER) & MASK, next_gaussian: None }
    }
    pub fn set_seed(&mut self, seed: i64) {
        *self = LegacyRandom::new(seed);
    }
    #[inline]
    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(11) & MASK;
        (self.seed >> (48 - bits)) as i32
    }
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }
    /// 0..bound。bound 不是正数时原版抛异常；调用方都先保证了，这里当 1 处理，不 panic。
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0, "bound 必须是正数：{bound}");
        let bound = bound.max(1);
        if bound & (bound - 1) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let sample = self.next(31);
            let modulo = sample % bound;
            if sample.wrapping_sub(modulo).wrapping_add(bound - 1) >= 0 {
                return modulo;
            }
        }
    }
    /// `Mth.randomBetweenInclusive`。
    pub fn next_between(&mut self, min: i32, max: i32) -> i32 {
        self.next_int_bound(max.wrapping_sub(min).wrapping_add(1)).wrapping_add(min)
    }
    pub fn next_long(&mut self) -> i64 {
        let high = self.next(32) as i64;
        (high << 32).wrapping_add(self.next(32) as i64)
    }
    pub fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * (1.0 / (1 << 24) as f32)
    }
    pub fn next_double(&mut self) -> f64 {
        let high = self.next(26) as i64;
        let combined = (high << 27) + self.next(27) as i64;
        combined as f64 * (1.0 / (1u64 << 53) as f64)
    }
    /// `MarsagliaPolarGaussian`。
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.next_gaussian.take() {
            return g;
        }
        loop {
            let x = 2.0 * self.next_double() - 1.0;
            let y = 2.0 * self.next_double() - 1.0;
            let r = x * x + y * y;
            if r < 1.0 && r != 0.0 {
                let m = (-2.0 * libm::log(r) / r).sqrt();
                self.next_gaussian = Some(y * m);
                return x * m;
            }
        }
    }
    pub fn fork(&mut self) -> LegacyRandom {
        LegacyRandom::new(self.next_long())
    }
    /// `forkPositional().at(x, y, z)`。
    pub fn fork_at(&mut self, x: i32, y: i32, z: i32) -> LegacyRandom {
        LegacyRandom::new(position_seed(x, y, z) ^ self.next_long())
    }

    /// `WorldgenRandom.setLargeFeatureSeed` 之后的状态。
    pub fn large_feature(seed: i64, chunk_x: i32, chunk_z: i32) -> LegacyRandom {
        let mut r = LegacyRandom::new(seed);
        let (x, z) = (r.next_long(), r.next_long());
        LegacyRandom::new((chunk_x as i64).wrapping_mul(x) ^ (chunk_z as i64).wrapping_mul(z) ^ seed)
    }
    /// `WorldgenRandom.setLargeFeatureWithSalt` 之后的状态。
    pub fn large_feature_with_salt(seed: i64, x: i32, z: i32, salt: i32) -> LegacyRandom {
        let s = (x as i64).wrapping_mul(341873128712).wrapping_add((z as i64).wrapping_mul(132897987541));
        LegacyRandom::new(s.wrapping_add(seed).wrapping_add(salt as i64))
    }

    /// `Util.shuffle`。
    pub fn shuffle<T>(&mut self, list: &mut [T]) {
        for i in (2..=list.len()).rev() {
            let to = self.next_int_bound(i as i32) as usize;
            list.swap(i - 1, to);
        }
    }
}

/// `Mth.getSeed`：一个位置的种子。
pub fn position_seed(x: i32, y: i32, z: i32) -> i64 {
    let s = (x.wrapping_mul(3129871) as i64) ^ (z as i64).wrapping_mul(116129781) ^ y as i64;
    s.wrapping_mul(s).wrapping_mul(42317861).wrapping_add(s.wrapping_mul(11)) >> 16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 和原版导出的取数序列逐个比（tools/结构导出/Dump.java randoms()）。
    #[test]
    fn matches_vanilla_sequences() {
        let text = include_str!("../tests/data/random.txt");
        let mut seen = 0;
        for line in text.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            if f[0] == "pos" {
                let p: Vec<i32> = f[1..4].iter().map(|v| v.parse().unwrap()).collect();
                assert_eq!(position_seed(p[0], p[1], p[2]).to_string(), f[4], "{line}");
                seen += 1;
                continue;
            }
            let seed: i64 = f[1].parse().unwrap();
            let mut out: Vec<String> = Vec::new();
            match f[0] {
                "legacy" => {
                    let mut r = LegacyRandom::new(seed);
                    for _ in 0..3 {
                        out.push(r.next_int().to_string());
                        for b in [1, 2, 3, 16, 100, 1 << 30, (1 << 30) + 1, i32::MAX] {
                            out.push(r.next_int_bound(b).to_string());
                        }
                        out.push(r.next_long().to_string());
                        out.push(format!("{:08x}", r.next_float().to_bits()));
                        out.push(format!("{:016x}", r.next_double().to_bits()));
                        out.push(r.next_bool().to_string());
                        out.push(format!("{:016x}", r.next_gaussian().to_bits()));
                    }
                    out.push(r.fork().next_long().to_string());
                    out.push(r.fork_at(3, -60, 1 << 20).next_long().to_string());
                    out.push(r.next_long().to_string());
                }
                "worldgen" => {
                    let mut r = LegacyRandom::large_feature(seed, -17, 1 << 20);
                    out.extend([r.next_long().to_string(), r.next_int_bound(7).to_string(), format!("{:016x}", r.next_double().to_bits())]);
                    let mut r = LegacyRandom::large_feature_with_salt(seed, 5, -9, 10387320);
                    out.extend([r.next_long().to_string(), r.next_int_bound(24).to_string(), format!("{:08x}", r.next_float().to_bits())]);
                }
                "shuffle" => {
                    let mut v: Vec<i32> = (0..20).collect();
                    LegacyRandom::new(seed).shuffle(&mut v);
                    out.extend(v.iter().map(|i| i.to_string()));
                }
                other => panic!("不认识的行 {other}"),
            }
            assert_eq!(out, f[2..], "{line}");
            seen += 1;
        }
        assert_eq!(seen, 7 * 3 + 5);
    }
}
