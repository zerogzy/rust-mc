// 照抄原版 26.3 net/minecraft/world/level/levelgen/synth/{GradientNoise,PerlinNoise,SmearedPerlinNoise,SimplexNoise,NoiseStack,NormalNoise,LegacyFbmInitializer,BlendedNoise}.java
// 改动：噪声合成一个枚举；普通和涂抹的 Perlin 按体积采样共用一份代码；不带求导和调试输出。

use std::sync::Arc;

use crate::interval::Interval;
use crate::mth::{floor, lerp3, smoothstep};
use crate::random::RandomSource;
use crate::sampler::{Clamp, DensitySampler, Lerp, NoiseSampler, add_const};
use crate::volume::DensityVolume;

const GRADIENT: [[i8; 3]; 16] = [
    [1, 1, 0], [-1, 1, 0], [1, -1, 0], [-1, -1, 0], [1, 0, 1], [-1, 0, 1], [1, 0, -1], [-1, 0, -1],
    [0, 1, 1], [0, -1, 1], [0, 1, -1], [0, -1, -1], [1, 1, 0], [0, -1, 1], [-1, 1, 0], [0, -1, -1],
];

const GRADIENT_F32: [[f32; 3]; 16] = {
    let mut out = [[0.0; 3]; 16];
    let mut i = 0;
    while i < 48 {
        out[i / 3][i % 3] = GRADIENT[i / 3][i % 3] as f32;
        i += 1;
    }
    out
};

/// 坐标离原点太远时折回来，保住小数精度。
#[inline]
fn wrap(x: f64) -> f64 {
    const HALF: f64 = 16777216.0f64.next_down();
    if (-HALF..HALF).contains(&x) { x } else { x - (x / 33554432.0 + 0.5).floor() * 33554432.0 }
}

/// 排列表和偏移，Perlin 和 Simplex 都用。
#[derive(Clone, Debug)]
pub struct Permutation {
    perms: [u8; 256],
    offset: [f64; 3],
}

impl Permutation {
    fn new(random: &mut RandomSource, offset_scale: f64) -> Self {
        let offset = std::array::from_fn(|_| random.next_double() * offset_scale);
        let mut perms = std::array::from_fn(|i| i as u8);
        for i in 0..256 {
            perms.swap(i, i + random.next_int_bounded(256 - i as i32) as usize);
        }
        Self { perms, offset }
    }

    #[inline(always)]
    fn permute(&self, x: i32) -> i32 {
        self.perms[(x & 0xFF) as usize] as i32
    }

    #[inline(always)]
    fn gradient(&self, x: i32) -> &'static [f32; 3] {
        &GRADIENT_F32[(self.permute(x) & 15) as usize]
    }

    /// 单点。`smear` 是涂抹的步长（只有旧式混合噪声用）。
    fn perlin(&self, x: f64, y: f64, z: f64, smear: Option<f64>) -> f32 {
        let [ox, oy, oz] = self.offset;
        let (wx, wy, wz) = (wrap(x) + ox, wrap(y) + oy, wrap(z) + oz);
        let (fx, fy, fz) = (floor(wx), floor(wy), floor(wz));
        let relative_y = wy - fy as f64;
        let (rx, rz) = ((wx - fx as f64) as f32, (wz - fz as f64) as f32);
        let ry = match smear {
            Some(scale) => (relative_y - fudge(y, relative_y, scale)) as f32,
            None => relative_y as f32,
        };
        let (x0, x1) = (self.permute(fx), self.permute(fx.wrapping_add(1)));
        let columns = [x0.wrapping_add(fy), x1.wrapping_add(fy), x0.wrapping_add(fy).wrapping_add(1), x1.wrapping_add(fy).wrapping_add(1)].map(|v| self.permute(v));
        let corners = std::array::from_fn(|i| {
            let g = self.gradient(columns[i & 3].wrapping_add(fz).wrapping_add((i >> 2) as i32));
            let at = |r: f32, far: bool| if far { r - 1.0 } else { r };
            g[0] * at(rx, i & 1 != 0) + g[1] * at(ry, i & 2 != 0) + g[2] * at(rz, i & 4 != 0)
        });
        lerp3(smoothstep(rx), smoothstep(relative_y as f32), smoothstep(rz), corners)
    }

    /// 整块累加。和单点的运算次序不同（x、z 两项先加），末位可能不一样。
    fn add_perlin<const SMEAR: bool>(&self, out: &mut [f32], volume: &DensityVolume, xz_scale: f64, y_scale: f64, amplitude: f32, smear: f64) {
        let [ox, oy, oz] = self.offset;
        let mut columns = out.chunks_exact_mut(volume.size[1] as usize);
        for iz in 0..volume.size[2] {
            let z = wrap(volume.block(2, iz) as f64 * xz_scale) + oz;
            let fz = floor(z);
            let rz = (z - fz as f64) as f32;
            let az = smoothstep(rz);
            for ix in 0..volume.size[0] {
                let x = wrap(volume.block(0, ix) as f64 * xz_scale) + ox;
                let fx = floor(x);
                let rx = (x - fx as f64) as f32;
                let (x0, x1) = (self.permute(fx), self.permute(fx.wrapping_add(1)));
                let ax = smoothstep(rx);
                let mut last = i32::MIN;
                let (mut dxz, mut gy) = ([0f32; 8], [0f32; 8]);
                for (iy, v) in columns.next().unwrap().iter_mut().enumerate() {
                    let original_y = volume.block(1, iy as i32) as f64 * y_scale;
                    let y = wrap(original_y) + oy;
                    let fy = floor(y);
                    let relative_y = y - fy as f64;
                    if last != fy {
                        last = fy;
                        let c = [x0.wrapping_add(fy), x1.wrapping_add(fy), x0.wrapping_add(fy).wrapping_add(1), x1.wrapping_add(fy).wrapping_add(1)]
                            .map(|v| self.permute(v).wrapping_add(fz));
                        for i in 0..8 {
                            let g = self.gradient(c[i & 3].wrapping_add((i >> 2) as i32));
                            let (x, z) = (if i & 1 != 0 { rx - 1.0 } else { rx }, if i & 4 != 0 { rz - 1.0 } else { rz });
                            dxz[i] = g[0] * x + g[2] * z;
                            gy[i] = g[1];
                        }
                    }
                    let ry = if SMEAR { (relative_y - fudge(original_y, relative_y, smear)) as f32 } else { relative_y as f32 };
                    let up = ry - 1.0;
                    let corners = [
                        dxz[0] + gy[0] * ry, dxz[1] + gy[1] * ry, dxz[2] + gy[2] * up, dxz[3] + gy[3] * up,
                        dxz[4] + gy[4] * ry, dxz[5] + gy[5] * ry, dxz[6] + gy[6] * up, dxz[7] + gy[7] * up,
                    ];
                    *v += amplitude * lerp3(ax, smoothstep(relative_y as f32), az, corners);
                }
            }
        }
    }

    fn simplex2(&self, x: f64, y: f64) -> f32 {
        let sqrt3 = 3f64.sqrt();
        let (f2, g2) = (0.5 * (sqrt3 - 1.0), (3.0 - sqrt3) / 6.0);
        let (x, y) = (x + self.offset[0], y + self.offset[1]);
        let s = (x + y) * f2;
        let (i, j) = (floor(x + s), floor(y + s));
        let t = i.wrapping_add(j) as f64 * g2;
        let (x0, y0) = (x - (i as f64 - t), y - (j as f64 - t));
        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let (x1, y1) = (x0 - i1 as f64 + g2, y0 - j1 as f64 + g2);
        let (x2, y2) = (x0 - 1.0 + 2.0 * g2, y0 - 1.0 + 2.0 * g2);
        let (ii, jj) = (i & 0xFF, j & 0xFF);
        let index = |di, dj| self.permute(ii + di + self.permute(jj + dj)) % 12;
        let n = corner(index(0, 0), x0, y0, 0.0, 0.5) + corner(index(i1, j1), x1, y1, 0.0, 0.5) + corner(index(1, 1), x2, y2, 0.0, 0.5);
        (70.0 * n) as f32
    }

    fn simplex3(&self, x: f64, y: f64, z: f64) -> f32 {
        const THIRD: f64 = 0.3333333333333333;
        const SIXTH: f64 = 0.16666666666666666;
        let (x, y, z) = (x + self.offset[0], y + self.offset[1], z + self.offset[2]);
        let s = (x + y + z) * THIRD;
        let (i, j, k) = (floor(x + s), floor(y + s), floor(z + s));
        let t = i.wrapping_add(j).wrapping_add(k) as f64 * SIXTH;
        let (x0, y0, z0) = (x - (i as f64 - t), y - (j as f64 - t), z - (k as f64 - t));
        let (a, b) = if x0 >= y0 {
            if y0 >= z0 {
                ([1, 0, 0], [1, 1, 0])
            } else if x0 >= z0 {
                ([1, 0, 0], [1, 0, 1])
            } else {
                ([0, 0, 1], [1, 0, 1])
            }
        } else if y0 < z0 {
            ([0, 0, 1], [0, 1, 1])
        } else if x0 < z0 {
            ([0, 1, 0], [0, 1, 1])
        } else {
            ([0, 1, 0], [1, 1, 0])
        };
        let (ii, jj, kk) = (i & 0xFF, j & 0xFF, k & 0xFF);
        let index = |d: [i32; 3]| self.permute(ii + d[0] + self.permute(jj + d[1] + self.permute(kk + d[2]))) % 12;
        let near = |d: [i32; 3], add: f64| corner(index(d), x0 - d[0] as f64 + add, y0 - d[1] as f64 + add, z0 - d[2] as f64 + add, 0.6);
        let n = corner(index([0; 3]), x0, y0, z0, 0.6) + near(a, SIXTH) + near(b, THIRD) + near([1; 3], 0.5);
        (32.0 * n) as f32
    }
}

fn corner(index: i32, x: f64, y: f64, z: f64, base: f64) -> f64 {
    let t = base - x * x - y * y - z * z;
    if t < 0.0 {
        return 0.0;
    }
    let t = t * t;
    let [gx, gy, gz] = GRADIENT[index as usize].map(f64::from);
    t * t * (gx * x + gy * y + gz * z)
}

fn fudge(original_y: f64, relative_y: f64, scale: f64) -> f64 {
    let limit = if original_y >= 0.0 && original_y < relative_y { original_y } else { relative_y };
    floor(limit / scale + 1.0E-7f32 as f64) as f64 * scale
}

/// 造好的噪声。
#[derive(Clone, Debug)]
pub enum Noise {
    Perlin(Permutation),
    /// 第二项是 y 方向涂抹的步长。
    Smeared(Permutation, f64),
    Simplex(Permutation),
    Stack(Vec<Layer>),
}

#[derive(Clone, Debug)]
pub struct Layer {
    noise: Noise,
    frequency: f64,
    amplitude: f32,
}

impl Noise {
    pub fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        match self {
            Self::Perlin(p) => p.perlin(x, y, z, None),
            Self::Smeared(p, scale) => p.perlin(x, y, z, Some(*scale)),
            Self::Simplex(p) => p.simplex3(x, y, z),
            Self::Stack(layers) => layers.iter().fold(0.0, |v, l| v + l.amplitude * l.noise.get(x * l.frequency, y * l.frequency, z * l.frequency)),
        }
    }

    /// 二维（x、z 平面）。
    pub fn get2(&self, x: f64, z: f64) -> f32 {
        match self {
            Self::Simplex(p) => p.simplex2(x, z),
            Self::Stack(layers) => layers.iter().fold(0.0, |v, l| v + l.amplitude * l.noise.get2(x * l.frequency, z * l.frequency)),
            _ => self.get(wrap(x), 0.0, wrap(z)),
        }
    }

    pub(crate) fn add_to_volume(&self, out: &mut [f32], volume: &DensityVolume, xz_scale: f64, y_scale: f64, amplitude: f32) {
        match self {
            Self::Perlin(p) => p.add_perlin::<false>(out, volume, xz_scale, y_scale, amplitude, 0.0),
            Self::Smeared(p, smear) => p.add_perlin::<true>(out, volume, xz_scale, y_scale, amplitude, *smear),
            Self::Stack(layers) => {
                for l in layers {
                    l.noise.add_to_volume(out, volume, xz_scale * l.frequency, y_scale * l.frequency, amplitude * l.amplitude);
                }
            }
            Self::Simplex(p) => {
                let mut out = out.iter_mut();
                for iz in 0..volume.size[2] {
                    for ix in 0..volume.size[0] {
                        for iy in 0..volume.size[1] {
                            let [x, y, z] = [volume.block(0, ix) as f64 * xz_scale, volume.block(1, iy) as f64 * y_scale, volume.block(2, iz) as f64 * xz_scale];
                            *out.next().unwrap() += amplitude * p.simplex3(x, y, z);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn simplex(random: &mut RandomSource, discard_offset: bool) -> Self {
        Self::Simplex(Permutation::new(random, if discard_offset { 0.0 } else { 256.0 }))
    }

    pub(crate) fn stack(layers: impl IntoIterator<Item = (Noise, f64, f32)>) -> Self {
        Self::Stack(layers.into_iter().map(|(noise, frequency, amplitude)| Layer { noise, frequency, amplitude }).collect())
    }
}

/// 单独用的 Simplex 噪声。
pub struct SimplexNoise(Noise);

impl SimplexNoise {
    pub fn new(random: &mut RandomSource) -> Self {
        Self(Noise::simplex(random, false))
    }

    pub fn get2(&self, x: f64, y: f64) -> f32 {
        self.0.get2(x, y)
    }

    pub fn get3(&self, x: f64, y: f64, z: f64) -> f32 {
        self.0.get(x, y, z)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Normalization {
    Disabled,
    Enabled,
    Legacy,
}

struct Octave {
    index: i32,
    frequency: f64,
    amplitude: f64,
}

/// 一个登记的噪声的参数（`noise/*.json`）。
#[derive(Debug)]
pub struct NormalNoise {
    pub(crate) name: String,
    pub(crate) base_amplitude: f64,
    pub(crate) base_octave: i32,
    pub(crate) octave_count: i32,
    pub(crate) normalize: Normalization,
    /// 空的表示全是 1。
    pub(crate) amplitude_modifiers: Vec<f64>,
}

const INPUT_FACTOR: f64 = 1.0181268882175227;
const THIRD: f64 = 0.3333333333333333;

impl NormalNoise {
    fn modifier(&self, i: i32) -> f64 {
        self.amplitude_modifiers.get(i as usize).copied().unwrap_or(1.0)
    }

    fn octaves(&self) -> Vec<Octave> {
        let mut frequency = 2f64.powi(self.base_octave);
        let mut amplitude = self.base_amplitude;
        if self.normalize != Normalization::Disabled {
            amplitude *= 2f64.powi(self.octave_count - 1) / (2f64.powi(self.octave_count) - 1.0);
        }
        let mut out = Vec::new();
        for i in 0..self.octave_count {
            if self.modifier(i) != 0.0 {
                out.push(Octave { index: self.base_octave + i, frequency, amplitude: amplitude * self.modifier(i) });
            }
            frequency *= 2.0;
            amplitude *= 0.5;
        }
        out
    }

    /// （归一化系数，目标幅度）
    fn normalization(&self, octaves: &[Octave]) -> (f64, f64) {
        let target: f64 = java_sum(octaves.iter().map(|o| o.amplitude.abs()));
        let variance = octaves.iter().fold(0.0, |v, o| {
            let d = 0.2702247831245211 * o.amplitude.abs();
            v + d * d
        });
        let deviation = f64::sqrt(variance);
        let factor = if deviation == 0.0 { 0.0 } else { target * THIRD / (deviation * 2f64.sqrt()) };
        if self.normalize != Normalization::Legacy || factor == 0.0 {
            return (factor, target);
        }
        let used = || (0..self.octave_count).filter(|&i| self.modifier(i) != 0.0);
        let span = used().max().unwrap() - used().min().unwrap();
        let parity = self.base_amplitude * 0.5 * THIRD / (0.1 * (1.0 + 1.0 / (span + 1) as f64));
        (parity, target * (parity / factor))
    }

    pub(crate) fn range(&self) -> Interval {
        Interval::symmetric((self.normalization(&self.octaves()).1 * THIRD * 6.0) as f32)
    }

    pub(crate) fn create(&self, random: &mut RandomSource) -> Noise {
        let (first, second) = (random.fork_positional(), random.fork_positional());
        let octaves = self.octaves();
        let factor = self.normalization(&octaves).0;
        let layers = octaves.iter().flat_map(|o| {
            let seed = format!("octave_{}", o.index);
            let value = (factor * o.amplitude) as f32;
            let perlin = |f: &crate::PositionalRandomFactory| Noise::Perlin(Permutation::new(&mut f.from_hash_of(&seed), 256.0));
            [(perlin(&first), o.frequency, value), (perlin(&second), o.frequency * INPUT_FACTOR, value)]
        });
        Noise::stack(layers)
    }

    /// 下界的温度和湿度噪声沿用旧的取随机数次序。
    pub(crate) fn create_for_legacy_nether_biome(&self, random: &mut RandomSource) -> Noise {
        let first = self.legacy_fbm(random);
        let second = self.legacy_fbm(random);
        let value = (self.normalization(&self.octaves()).0 * self.base_amplitude) as f32;
        let scaled = |layers: Vec<(Noise, f64, f32)>, f: f64| layers.into_iter().map(move |(n, frequency, a)| (n, frequency * f, a * value));
        Noise::stack(scaled(first, 1.0).chain(scaled(second, INPUT_FACTOR)))
    }

    fn legacy_fbm(&self, random: &mut RandomSource) -> Vec<(Noise, f64, f32)> {
        let zero = -self.base_octave;
        let mut levels: Vec<Option<Permutation>> = vec![None; self.octave_count as usize];
        let first = Permutation::new(random, 256.0);
        if (0..self.octave_count).contains(&zero) && self.modifier(zero) != 0.0 {
            levels[zero as usize] = Some(first);
        }
        for i in (0..zero).rev() {
            if i < self.octave_count && self.modifier(i) != 0.0 {
                levels[i as usize] = Some(Permutation::new(random, 256.0));
            } else {
                random.consume_count(262);
            }
        }
        let mut frequency = 2f64.powi(-zero);
        let mut value = 2f64.powi(self.octave_count - 1) / (2f64.powi(self.octave_count) - 1.0);
        let mut out = Vec::new();
        for (i, level) in levels.into_iter().enumerate() {
            if let Some(p) = level {
                out.push((Noise::Perlin(p), frequency, (value * self.modifier(i as i32)) as f32));
            }
            frequency *= 2.0;
            value /= 2.0;
        }
        out
    }
}

/// Java 的 `DoubleStream.sum()`：带补偿的求和，和逐个相加末位可能不同。
fn java_sum(values: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut compensation, mut simple) = (0f64, 0f64, 0f64);
    for v in values {
        simple += v;
        let y = v - compensation;
        let t = sum + y;
        compensation = (t - sum) - y;
        sum = t;
    }
    let result = sum - compensation;
    if result.is_nan() && simple.is_infinite() { simple } else { result }
}

/// 旧式三维噪声（`old_blended_noise`）。
#[derive(Clone, Copy, Debug)]
pub struct BlendedNoise {
    pub xz_scale: f64,
    pub y_scale: f64,
    pub xz_factor: f64,
    pub y_factor: f64,
    pub smear_scale_multiplier: f64,
}

const LIMIT_FACTOR: f64 = 0.99998474f32 as f64;

impl BlendedNoise {
    /// 取值不会超过这么多。每层的角上是两个分量之和，涂抹后每个分量的绝对值仍不超过 1；按插值的权重平均，
    /// x、z 里大的那个不超过 0.52，另一个分量不超过 1，合起来 1.52。各层幅度加起来不到 1，再在两份之间插值也不会更大。
    /// [`Self::range`] 照原版，把涂抹算得很宽（几十），只用来选特化。
    pub(crate) const CEILING: f32 = 1.6;

    fn smear(&self) -> f64 {
        684.412 * self.y_scale * self.smear_scale_multiplier
    }

    /// 比较两个是否相同用。
    pub(crate) fn key(&self) -> [u64; 5] {
        [self.xz_scale, self.y_scale, self.xz_factor, self.y_factor, self.smear_scale_multiplier].map(f64::to_bits)
    }

    /// 每层的（频率，幅度），从最高频往下。
    fn octaves(first_octave: i32, value_factor: f64) -> impl Iterator<Item = (f64, f32)> {
        let octaves = 1 - first_octave;
        let value = value_factor / (2f64.powi(octaves) - 1.0);
        (0..octaves).map(move |i| (2f64.powi(-i), (value * 2f64.powi(i)) as f32))
    }

    pub fn compile(&self, random: &mut RandomSource) -> Arc<dyn DensitySampler> {
        let mut fbm = |first_octave, smear: f64, value_factor, factor: (f64, f64)| {
            let layers = Self::octaves(first_octave, value_factor).map(|(frequency, amplitude)| (Noise::Smeared(Permutation::new(random, 256.0), smear * frequency), frequency, amplitude));
            let (xz, y) = (684.412 * self.xz_scale, 684.412 * self.y_scale);
            Arc::new(NoiseSampler { noise: Arc::new(Noise::stack(layers)), xz_scale: xz / factor.0, y_scale: y / factor.1 })
        };
        let min = fbm(-15, self.smear(), LIMIT_FACTOR, (1.0, 1.0));
        let max = fbm(-15, self.smear(), LIMIT_FACTOR, (1.0, 1.0));
        let main = fbm(-7, self.smear() / self.y_factor, 12.75, (self.xz_factor, self.y_factor));
        Arc::new(Lerp { alpha: Arc::new(Clamp { input: add_const(main, 0.5), min: 0.0, max: 1.0 }), first: min, second: max })
    }

    pub(crate) fn range(&self) -> Interval {
        Self::octaves(-15, LIMIT_FACTOR).fold(Interval::exact(0.0), |r, (frequency, amplitude)| {
            r.add(Interval::symmetric(((self.smear() * frequency).abs() + 2.0) as f32).mul(Interval::exact(amplitude)))
        })
    }
}
