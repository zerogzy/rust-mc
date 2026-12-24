// 照抄原版 26.3 net/minecraft/world/level/levelgen/densityfunction/{SamplerContext,DensityBufferPool,CachingDensitySampler}.java
// 和 op/、generator/ 下各函数的 Sampler。
// 改动：逐元素运算合成 Unary、Binary 两个泛型采样器。按体积和按单点是两条运算次序不同的路，结果末位可能不同，各自照原版。

use std::sync::Arc;

use crate::mth::{self, floor, lerp, lerp3};
use crate::noise::Noise;
use crate::volume::DensityVolume;

pub trait DensitySampler: Send + Sync {
    /// 填满 `output`，长度必须等于 `volume.size()`；原来的内容不管。
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume);
    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32;
}

pub(crate) type Sampler = Arc<dyn DensitySampler>;

#[derive(Default)]
struct CacheCell {
    volume: Option<(DensityVolume, Vec<f32>)>,
    /// 最近算过的一个单点。
    value: Option<([i32; 3], f32)>,
}

/// 一次生成用的缓存和缓冲区。同一个环境只能给同一个 [`crate::RandomState`] 的采样器用：缓存按编号存。
pub struct SamplerContext {
    cells: Option<Vec<CacheCell>>,
    pool: Vec<Vec<f32>>,
}

impl SamplerContext {
    pub fn uncached() -> Self {
        Self { cells: None, pool: Vec::new() }
    }

    pub fn cached() -> Self {
        Self { cells: Some(Vec::new()), pool: Vec::new() }
    }

    /// 借一块缓冲区。内容没有清零，用完要 [`Self::release`]。
    pub(crate) fn acquire(&mut self, size: usize) -> Vec<f32> {
        let best = (0..self.pool.len()).filter(|&i| self.pool[i].capacity() >= size).min_by_key(|&i| self.pool[i].capacity());
        let mut buffer = best.map(|i| self.pool.swap_remove(i)).unwrap_or_default();
        buffer.resize(size, 0.0);
        buffer
    }

    pub(crate) fn release(&mut self, buffer: Vec<f32>) {
        self.pool.push(buffer);
    }

    /// 借一块缓冲区采整个体积，交给 `f` 用完收回。
    fn with<R>(&mut self, sampler: &dyn DensitySampler, volume: &DensityVolume, f: impl FnOnce(&mut Self, &[f32]) -> R) -> R {
        let mut buffer = self.acquire(volume.size());
        sampler.sample_volume(self, &mut buffer, volume);
        let r = f(self, &buffer);
        self.release(buffer);
        r
    }

    fn cell(&mut self, id: usize) -> Option<&mut CacheCell> {
        let cells = self.cells.as_mut()?;
        if id >= cells.len() {
            cells.resize_with(id + 1, CacheCell::default);
        }
        Some(&mut cells[id])
    }
}

/// 逐点调单点采样。
fn each_point(output: &mut [f32], volume: &DensityVolume, mut f: impl FnMut(usize, i32, i32, i32) -> f32) {
    let mut i = 0;
    for iz in 0..volume.size[2] {
        for ix in 0..volume.size[0] {
            for iy in 0..volume.size[1] {
                output[i] = f(i, volume.block(0, ix), volume.block(1, iy), volume.block(2, iz));
                i += 1;
            }
        }
    }
}

/// 逐列（x、z）填同一个值。
fn each_column(output: &mut [f32], volume: &DensityVolume, mut f: impl FnMut(i32, i32) -> f32) {
    let mut columns = output.chunks_exact_mut(volume.size[1] as usize);
    for iz in 0..volume.size[2] {
        for ix in 0..volume.size[0] {
            columns.next().unwrap().fill(f(ix, iz));
        }
    }
}

/// 去重后的缓存，编号由编译时给。
pub(crate) struct Caching {
    pub id: usize,
    pub input: Sampler,
}

impl DensitySampler for Caching {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        let Some(cell) = context.cell(self.id) else { return self.input.sample_volume(context, output, volume) };
        match &cell.volume {
            Some((v, buffer)) if v == volume => output.copy_from_slice(buffer),
            _ => {
                if let Some((_, old)) = cell.volume.take() {
                    context.release(old);
                }
                self.input.sample_volume(context, output, volume);
                let mut buffer = context.acquire(output.len());
                buffer.copy_from_slice(output);
                context.cell(self.id).unwrap().volume = Some((*volume, buffer));
            }
        }
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let Some(cell) = context.cell(self.id) else { return self.input.sample_value(context, x, y, z) };
        let key = [x, y, z];
        if let Some((k, v)) = cell.value
            && k == key
            && !v.is_nan()
        {
            return v;
        }
        // 从整块里取到的不记成单点，照原版
        if let Some((volume, buffer)) = &cell.volume
            && let Some(i) = volume.index_of_block(key)
        {
            return buffer[i];
        }
        let v = self.input.sample_value(context, x, y, z);
        context.cell(self.id).unwrap().value = Some((key, v));
        v
    }
}

pub(crate) struct Constant(pub f32);

impl DensitySampler for Constant {
    fn sample_volume(&self, _: &mut SamplerContext, output: &mut [f32], _: &DensityVolume) {
        output.fill(self.0);
    }

    fn sample_value(&self, _: &mut SamplerContext, _: i32, _: i32, _: i32) -> f32 {
        self.0
    }
}

/// 逐个值变换。
pub(crate) struct Map<F> {
    pub input: Sampler,
    pub f: F,
}

pub(crate) fn map(input: Sampler, f: impl Fn(f32) -> f32 + Send + Sync + 'static) -> Sampler {
    Arc::new(Map { input, f })
}

pub(crate) fn add_const(input: Sampler, c: f32) -> Sampler {
    map(input, move |v| v + c)
}

pub(crate) fn mul_const(input: Sampler, c: f32) -> Sampler {
    map(input, move |v| v * c)
}

impl<F: Fn(f32) -> f32 + Send + Sync> DensitySampler for Map<F> {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.input.sample_volume(context, output, volume);
        for v in output {
            *v = (self.f)(*v);
        }
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        (self.f)(self.input.sample_value(context, x, y, z))
    }
}

/// 两个输入。`stop`：单点采样时左边的值够定结果就返回它，不算右边。
pub(crate) struct Binary<F, S> {
    pub left: Sampler,
    pub right: Sampler,
    pub f: F,
    pub stop: S,
}

pub(crate) fn binary(
    left: Sampler,
    right: Sampler,
    f: impl Fn(f32, f32) -> f32 + Send + Sync + 'static,
    stop: impl Fn(f32) -> Option<f32> + Send + Sync + 'static,
) -> Sampler {
    Arc::new(Binary { left, right, f, stop })
}

impl<F: Fn(f32, f32) -> f32 + Send + Sync, S: Fn(f32) -> Option<f32> + Send + Sync> DensitySampler for Binary<F, S> {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.left.sample_volume(context, output, volume);
        context.with(&*self.right, volume, |_, right| {
            for (v, &r) in output.iter_mut().zip(right) {
                *v = (self.f)(*v, r);
            }
        });
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let left = self.left.sample_value(context, x, y, z);
        (self.stop)(left).unwrap_or_else(|| (self.f)(left, self.right.sample_value(context, x, y, z)))
    }
}

pub(crate) struct Lerp {
    pub alpha: Sampler,
    pub first: Sampler,
    pub second: Sampler,
}

impl DensitySampler for Lerp {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.alpha.sample_volume(context, output, volume);
        context.with(&*self.first, volume, |context, first| {
            context.with(&*self.second, volume, |_, second| {
                for ((v, &a), &b) in output.iter_mut().zip(first).zip(second) {
                    *v = match *v {
                        0.0 => a,
                        1.0 => b,
                        alpha => lerp(alpha, a, b),
                    };
                }
            })
        });
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        match self.alpha.sample_value(context, x, y, z) {
            0.0 => self.first.sample_value(context, x, y, z),
            1.0 => self.second.sample_value(context, x, y, z),
            alpha => {
                let first = self.first.sample_value(context, x, y, z);
                lerp(alpha, first, self.second.sample_value(context, x, y, z))
            }
        }
    }
}

pub(crate) struct RangeChoice {
    pub input: Sampler,
    pub min: f32,
    pub max: f32,
    pub inside: Sampler,
    pub outside: Sampler,
}

impl DensitySampler for RangeChoice {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.inside.sample_volume(context, output, volume);
        context.with(&*self.input, volume, |context, input| {
            context.with(&*self.outside, volume, |_, outside| {
                for ((v, &i), &o) in output.iter_mut().zip(input).zip(outside) {
                    if !(i >= self.min && i < self.max) {
                        *v = o;
                    }
                }
            })
        });
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let input = self.input.sample_value(context, x, y, z);
        let chosen = if input >= self.min && input < self.max { &self.inside } else { &self.outside };
        chosen.sample_value(context, x, y, z)
    }
}

pub(crate) struct IntervalSelect {
    pub input: Sampler,
    pub thresholds: Vec<f32>,
    pub functions: Vec<Sampler>,
}

impl IntervalSelect {
    fn select(&self, input: f32) -> usize {
        self.thresholds.iter().position(|&t| input < t).unwrap_or(self.functions.len() - 1)
    }
}

impl DensitySampler for IntervalSelect {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.input.sample_volume(context, output, volume);
        let mut buffers = Vec::with_capacity(self.functions.len());
        for f in &self.functions {
            let mut buffer = context.acquire(output.len());
            f.sample_volume(context, &mut buffer, volume);
            buffers.push(buffer);
        }
        for (i, v) in output.iter_mut().enumerate() {
            *v = buffers[self.select(*v)][i];
        }
        buffers.into_iter().for_each(|b| context.release(b));
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let input = self.input.sample_value(context, x, y, z);
        self.functions[self.select(input)].sample_value(context, x, y, z)
    }
}

pub(crate) struct Interpolated {
    pub input: Sampler,
    pub cell_xz: i32,
    pub cell_y: i32,
}

impl Interpolated {
    fn cell(&self) -> [i32; 3] {
        [self.cell_xz, self.cell_y, self.cell_xz]
    }

    fn sample_blocks(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        let cell = self.cell();
        let min: [i32; 3] = std::array::from_fn(|i| volume.min[i].div_euclid(cell[i]));
        let count: [i32; 3] = std::array::from_fn(|i| volume.max_block(i).div_euclid(cell[i]) - min[i] + 1);
        // 最后一格正好落在格点上时不多取一层
        let size = std::array::from_fn(|i| if volume.max_block(i).rem_euclid(cell[i]) == 0 { count[i] } else { count[i] + 1 });
        let cells = DensityVolume::new(size, std::array::from_fn(|i| min[i] * cell[i]), cell);
        context.with(&*self.input, &cells, |_, input| {
            for cz in 0..count[2] {
                let next_z = (cz + 1).min(size[2] - 1);
                for cx in 0..count[0] {
                    let next_x = (cx + 1).min(size[0] - 1);
                    let level = |cy| [(cx, cz), (next_x, cz), (cx, next_z), (next_x, next_z)].map(|(x, z)| input[cells.index(x, cy, z)]);
                    let mut below = level(0);
                    for cy in 0..count[1] {
                        let above = level((cy + 1).min(size[1] - 1));
                        self.fill_cell(output, volume, [cells.block(0, cx), cells.block(1, cy), cells.block(2, cz)], below, above);
                        below = above;
                    }
                }
            }
        });
    }

    /// `below`、`above`：格子下、上两面的四个角，次序 x0z0、x1z0、x0z1、x1z1。
    fn fill_cell(&self, output: &mut [f32], volume: &DensityVolume, corner: [i32; 3], below: [f32; 4], above: [f32; 4]) {
        let cell = self.cell();
        let at: [i32; 3] = std::array::from_fn(|i| corner[i] - volume.min[i]);
        let from: [i32; 3] = std::array::from_fn(|i| (-at[i]).max(0));
        let to: [i32; 3] = std::array::from_fn(|i| cell[i].min(volume.size[i] - at[i]));
        let (xz_inverse, y_inverse) = (1.0 / self.cell_xz as f32, 1.0 / self.cell_y as f32);
        for z in from[2]..to[2] {
            let alpha = z as f32 * xz_inverse;
            let (b0, a0) = (lerp(alpha, below[0], below[2]), lerp(alpha, above[0], above[2]));
            let (b1, a1) = (lerp(alpha, below[1], below[3]), lerp(alpha, above[1], above[3]));
            for x in from[0]..to[0] {
                let alpha = x as f32 * xz_inverse;
                let (b, a) = (lerp(alpha, b0, b1), lerp(alpha, a0, a1));
                let step = (a - b) * y_inverse;
                let mut value = b + step * from[1] as f32;
                let start = volume.index(at[0] + x, at[1] + from[1], at[2] + z);
                for v in &mut output[start..start + (to[1] - from[1]) as usize] {
                    *v = value;
                    value += step;
                }
            }
        }
    }
}

impl DensitySampler for Interpolated {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        let cell = self.cell();
        // 每个点都在格点上：就是格点的值。远景的点隔得很开，不能走下面逐方块展开的路（一片就要十几 GB）
        if (0..3).all(|i| (volume.step[i] % cell[i] == 0 || volume.size[i] == 1) && volume.min[i].rem_euclid(cell[i]) == 0) {
            self.input.sample_volume(context, output, volume);
        } else if volume.step == [1; 3] {
            self.sample_blocks(context, output, volume);
        } else {
            let blocks = DensityVolume::new(std::array::from_fn(|i| volume.size[i] * volume.step[i]), volume.min, [1; 3]);
            let mut buffer = context.acquire(blocks.size());
            self.sample_blocks(context, &mut buffer, &blocks);
            each_point(output, volume, |_, x, y, z| buffer[blocks.index(x - volume.min[0], y - volume.min[1], z - volume.min[2])]);
            context.release(buffer);
        }
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let cell = self.cell();
        let inside = [x.rem_euclid(cell[0]), y.rem_euclid(cell[1]), z.rem_euclid(cell[2])];
        if inside == [0; 3] {
            return self.input.sample_value(context, x, y, z);
        }
        let volume = DensityVolume::new([2; 3], [x - inside[0], y - inside[1], z - inside[2]], cell);
        let mut v = [0.0; 8];
        self.input.sample_volume(context, &mut v, &volume);
        let alpha: [f32; 3] = std::array::from_fn(|i| inside[i] as f32 / cell[i] as f32);
        lerp3(alpha[0], alpha[1], alpha[2], std::array::from_fn(|i| v[volume.index(i as i32 & 1, i as i32 >> 1 & 1, i as i32 >> 2)]))
    }
}

/// 固定几个轴的坐标：先采薄的一层，再铺开。
pub(crate) struct Slice {
    pub input: Sampler,
    /// x、y、z 各固定在哪；`None` 不固定。
    pub at: [Option<i32>; 3],
}

impl DensitySampler for Slice {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        let mut thin = *volume;
        for i in 0..3 {
            if let Some(at) = self.at[i] {
                (thin.size[i], thin.min[i]) = (1, at);
            }
        }
        if thin == *volume {
            return self.input.sample_volume(context, output, volume);
        }
        context.with(&*self.input, &thin, |_, input| {
            let height = volume.size[1] as usize;
            let mut columns = output.chunks_exact_mut(height);
            for iz in 0..volume.size[2] {
                for ix in 0..volume.size[0] {
                    let start = thin.index(if self.at[0].is_some() { 0 } else { ix }, 0, if self.at[2].is_some() { 0 } else { iz });
                    let column = columns.next().unwrap();
                    match self.at[1] {
                        Some(_) => column.fill(input[start]),
                        None => column.copy_from_slice(&input[start..start + height]),
                    }
                }
            }
        });
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let at = self.at;
        self.input.sample_value(context, at[0].unwrap_or(x), at[1].unwrap_or(y), at[2].unwrap_or(z))
    }
}

/// 只在高度固定的一层上采（外面包着 [`Slice`]）。
pub(crate) struct FindTopSurface {
    pub density: Sampler,
    pub upper_bound: Sampler,
    pub lower_bound: i32,
    pub cell_height: i32,
}

impl FindTopSurface {
    fn find(&self, context: &mut SamplerContext, x: i32, z: i32, upper: f32) -> f32 {
        let mut y = floor((upper / self.cell_height as f32) as f64).wrapping_mul(self.cell_height);
        if y <= self.lower_bound {
            return self.lower_bound as f32;
        }
        while y >= self.lower_bound {
            if self.density.sample_value(context, x, y, z) > 0.0 {
                return y as f32;
            }
            y -= self.cell_height;
        }
        self.lower_bound as f32
    }
}

impl DensitySampler for FindTopSurface {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        assert_eq!(volume.size[1], 1, "find_top_surface 只能采一层");
        self.upper_bound.sample_volume(context, output, volume);
        for (i, v) in output.iter_mut().enumerate() {
            let (x, z) = (i as i32 % volume.size[0], i as i32 / volume.size[0]);
            *v = self.find(context, volume.block(0, x), volume.block(2, z), *v);
        }
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let upper = self.upper_bound.sample_value(context, x, y, z);
        self.find(context, x, z, upper)
    }
}

/// 按坐标算、不看采样环境的函数。
pub(crate) struct Point<F>(pub F);

impl<F: Fn(i32, i32, i32) -> f32 + Send + Sync> DensitySampler for Point<F> {
    fn sample_volume(&self, _: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        each_point(output, volume, |_, x, y, z| (self.0)(x, y, z));
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        (self.0)(x, y, z)
    }
}

/// 只看一个轴的坐标的函数。
pub(crate) struct Axis<F> {
    pub axis: usize,
    pub f: F,
}

impl<F: Fn(i32) -> f32 + Send + Sync> DensitySampler for Axis<F> {
    fn sample_volume(&self, _: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        if self.axis != 1 {
            return each_column(output, volume, |ix, iz| (self.f)(volume.block(self.axis, if self.axis == 0 { ix } else { iz })));
        }
        let (first, rest) = output.split_at_mut(volume.size[1] as usize);
        for (i, v) in first.iter_mut().enumerate() {
            *v = (self.f)(volume.block(1, i as i32));
        }
        rest.chunks_exact_mut(first.len()).for_each(|c| c.copy_from_slice(first));
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        (self.f)([x, y, z][self.axis])
    }
}

pub(crate) struct EndIslands(pub Noise);

impl EndIslands {
    fn height(&self, section_x: i32, section_z: i32) -> f32 {
        let (chunk_x, chunk_z) = (section_x / 2, section_z / 2);
        let (sub_x, sub_z) = (section_x % 2, section_z % 2);
        let mut height = -100f32;
        for xo in -12..=12 {
            for zo in -12..=12 {
                let (x, z) = ((chunk_x + xo) as i64, (chunk_z + zo) as i64);
                if x * x + z * z > 4096 && self.0.get2(x as f64, z as f64) < -0.9 {
                    let size = ((x as f32).abs() * 3439.0 + (z as f32).abs() * 147.0) % 13.0 + 9.0;
                    let (xd, zd) = ((sub_x - xo * 2) as f32, (sub_z - zo * 2) as f32);
                    height = mth::max(height, mth::clamp(100.0 - (xd * xd + zd * zd).sqrt() * size, -100.0, 80.0));
                }
            }
        }
        height
    }
}

impl DensitySampler for EndIslands {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        each_column(output, volume, |ix, iz| self.sample_value(context, volume.block(0, ix), 0, volume.block(2, iz)));
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, _: i32, z: i32) -> f32 {
        (self.height(x / 8, z / 8) - 8.0) / 128.0
    }
}

pub(crate) struct NoiseSampler {
    pub noise: Arc<Noise>,
    pub xz_scale: f64,
    pub y_scale: f64,
}

impl DensitySampler for NoiseSampler {
    fn sample_volume(&self, _: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        output.fill(0.0);
        self.noise.add_to_volume(output, volume, self.xz_scale, self.y_scale, 1.0);
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        self.noise.get(x as f64 * self.xz_scale, y as f64 * self.y_scale, z as f64 * self.xz_scale)
    }
}

/// 坐标加上偏移再取噪声。`y` 方向没有偏移时是 `None`。
pub(crate) struct ShiftedNoise {
    pub noise: NoiseSampler,
    pub shift_x: Sampler,
    pub shift_y: Option<Sampler>,
    pub shift_z: Sampler,
}

impl ShiftedNoise {
    #[inline]
    fn at(&self, block: [i32; 3], dx: f32, dy: Option<f32>, dz: f32) -> f32 {
        let n = &self.noise;
        let y = block[1] as f64 * n.y_scale;
        n.noise.get(block[0] as f64 * n.xz_scale + dx as f64, dy.map_or(y, |d| y + d as f64), block[2] as f64 * n.xz_scale + dz as f64)
    }
}

impl DensitySampler for ShiftedNoise {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        let mut shift = [&self.shift_x, &self.shift_z].map(|s| {
            let mut buffer = context.acquire(output.len());
            s.sample_volume(context, &mut buffer, volume);
            buffer
        });
        if let Some(s) = &self.shift_y {
            s.sample_volume(context, output, volume);
        }
        let [dx, dz] = &shift;
        for i in 0..output.len() {
            let height = volume.size[1] as usize;
            let (column, iy) = ((i / height) as i32, (i % height) as i32);
            let block = [volume.block(0, column % volume.size[0]), volume.block(1, iy), volume.block(2, column / volume.size[0])];
            output[i] = self.at(block, dx[i], self.shift_y.is_some().then(|| output[i]), dz[i]);
        }
        shift.iter_mut().for_each(|b| context.release(std::mem::take(b)));
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let dx = self.shift_x.sample_value(context, x, y, z);
        let dy = self.shift_y.as_ref().map(|s| s.sample_value(context, x, y, z));
        let dz = self.shift_z.sample_value(context, x, y, z);
        self.at([x, y, z], dx, dy, dz)
    }
}

/// `shift_b`：噪声的 x、y 取方块的 z、x。
pub(crate) struct ShiftB(pub Arc<Noise>);

impl DensitySampler for ShiftB {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        let DensityVolume { size, min, step } = *volume;
        let transposed = DensityVolume::new([size[2], size[0], 1], [min[2], min[0], 0], [step[2], step[0], 1]);
        let mut buffer = context.acquire(transposed.size());
        buffer.fill(0.0);
        self.0.add_to_volume(&mut buffer, &transposed, 0.25, 0.25, 4.0);
        each_column(output, volume, |ix, iz| buffer[transposed.index(iz, ix, 0)]);
        context.release(buffer);
    }

    fn sample_value(&self, _: &mut SamplerContext, x: i32, _: i32, z: i32) -> f32 {
        self.0.get(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0
    }
}

/// 编译好的样条：坐标函数换成 `SplineSampler::coordinates` 里的序号。
pub(crate) enum SplineNode {
    Constant(f32),
    Multipoint { coordinate: usize, locations: Vec<f32>, values: Vec<SplineNode>, derivatives: Vec<f32> },
}

pub(crate) fn linear_extend(input: f32, location: f32, value: f32, derivative: f32) -> f32 {
    if derivative == 0.0 { value } else { value + derivative * (input - location) }
}

impl SplineNode {
    fn sample(&self, get: &mut impl FnMut(usize) -> f32) -> f32 {
        let (coordinate, locations, values, derivatives) = match self {
            Self::Constant(v) => return *v,
            Self::Multipoint { coordinate, locations, values, derivatives } => (*coordinate, locations, values, derivatives),
        };
        let input = get(coordinate);
        let next = locations.partition_point(|&l| !(input < l));
        let last = locations.len() - 1;
        if next == 0 || next > last {
            let i = if next == 0 { 0 } else { last };
            return linear_extend(input, locations[i], values[i].sample(get), derivatives[i]);
        }
        let i = next - 1;
        let width = locations[next] - locations[i];
        let t = (input - locations[i]) / width;
        let y1 = values[i].sample(get);
        let y2 = values[next].sample(get);
        let a = derivatives[i] * width - (y2 - y1);
        let b = -derivatives[next] * width + (y2 - y1);
        lerp(t, y1, y2) + t * (1.0 - t) * lerp(t, a, b)
    }
}

pub(crate) struct SplineSampler {
    pub coordinates: Vec<Sampler>,
    pub root: SplineNode,
}

impl DensitySampler for SplineSampler {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        // 用到哪个坐标才采哪个
        let mut buffers: Vec<Option<Vec<f32>>> = vec![None; self.coordinates.len()];
        for (i, v) in output.iter_mut().enumerate() {
            *v = self.root.sample(&mut |c| {
                buffers[c].get_or_insert_with(|| {
                    let mut buffer = context.acquire(volume.size());
                    self.coordinates[c].sample_volume(context, &mut buffer, volume);
                    buffer
                })[i]
            });
        }
        buffers.into_iter().flatten().for_each(|b| context.release(b));
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        let mut known = [f32::NAN; 16];
        self.root.sample(&mut |c| match known.get(c) {
            Some(v) if !v.is_nan() => *v,
            _ => {
                let v = self.coordinates[c].sample_value(context, x, y, z);
                if let Some(k) = known.get_mut(c) {
                    *k = v;
                }
                v
            }
        })
    }
}

pub(crate) struct Clamp {
    pub input: Sampler,
    pub min: f32,
    pub max: f32,
}

impl DensitySampler for Clamp {
    fn sample_volume(&self, context: &mut SamplerContext, output: &mut [f32], volume: &DensityVolume) {
        self.input.sample_volume(context, output, volume);
        for v in output {
            *v = mth::clamp(*v, self.min, self.max);
        }
    }

    fn sample_value(&self, context: &mut SamplerContext, x: i32, y: i32, z: i32) -> f32 {
        mth::clamp(self.input.sample_value(context, x, y, z), self.min, self.max)
    }
}
