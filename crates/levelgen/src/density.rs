// 照抄原版 26.3 net/minecraft/world/level/levelgen/densityfunction/ 下各函数的字段、range()、domainAxes()，和 net/minecraft/util/CubicSpline.java
// 改动：函数合成一个枚举；数据包里的引用按名字比较（原版按登记项）。

use std::sync::Arc;

use crate::interval::Interval;
use crate::mth;
use crate::noise::{BlendedNoise, NormalNoise};
use crate::sampler::{Sampler, linear_extend};

pub(crate) type Function = Arc<DensityFunction>;

pub(crate) const X: u8 = 1;
pub(crate) const Y: u8 = 2;
pub(crate) const Z: u8 = 4;
pub(crate) const ALL_AXES: u8 = 7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum UnaryOp {
    Abs,
    Square,
    Cube,
    Sqrt,
    HalfNegative,
    QuarterNegative,
    Reciprocal,
    Negate,
    Squeeze,
    Log,
    Sign,
}

impl UnaryOp {
    #[inline(always)]
    pub(crate) fn apply(self, v: f32) -> f32 {
        let leaky = |factor: f32| if v > 0.0 { v } else { v * factor };
        match self {
            Self::Abs => v.abs(),
            Self::Square => v * v,
            Self::Cube => v * v * v,
            Self::Sqrt => v.sqrt(),
            Self::HalfNegative => leaky(0.5),
            Self::QuarterNegative => leaky(0.25),
            Self::Reciprocal => 1.0 / v,
            Self::Negate => -v,
            Self::Squeeze => {
                let c = mth::clamp(v, -1.0, 1.0);
                c / 2.0 - c * c * c / 24.0
            }
            Self::Log => libm::log(v as f64) as f32,
            Self::Sign => {
                if v == 0.0 {
                    v
                } else {
                    v.signum()
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RoundOp {
    Floor,
    Round,
    Ceil,
    Truncate,
}

impl RoundOp {
    pub(crate) fn apply(self, v: f32) -> f32 {
        match self {
            Self::Floor => v.floor(),
            Self::Round => mth::round(v) as f32,
            Self::Ceil => v.ceil(),
            Self::Truncate => {
                if v > 0.0 {
                    v.floor()
                } else {
                    v.ceil()
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tiling {
    Clamp,
    Repeat,
    MirroredRepeat,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Metric {
    Euclidean,
    EuclideanSquared,
    Manhattan,
    Chebyshev,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShiftKind {
    A,
    B,
    Xyz,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Simple {
    BlendAlpha,
    BlendOffset,
    Beardifier,
}

#[derive(Clone, Debug)]
pub enum Spline {
    Constant(f32),
    Multipoint { coordinate: Function, locations: Arc<[f32]>, values: Vec<Spline>, derivatives: Arc<[f32]> },
}

/// 密度函数，按数据包里写的样子存。轴用位表示：x 1、y 2、z 4。
#[derive(Debug)]
pub enum DensityFunction {
    Constant(f32),
    /// 数据包里按名字引用的函数。
    Reference { name: Arc<str>, function: Function },
    Simple(Simple),
    Noise { noise: Arc<NormalNoise>, xz_scale: f64, y_scale: f64, shift: [Function; 3] },
    Shift(ShiftKind, Arc<NormalNoise>),
    EndOuterIslands,
    DistanceToPoint { point: [i32; 3], metric: Metric },
    Gradient { axis: usize, tiling: Tiling, from: i32, to: i32, from_value: f32, to_value: f32 },
    OldBlendedNoise(BlendedNoise),
    Unary(UnaryOp, Function),
    Round { op: RoundOp, input: Function, multiple: Function },
    Binary(BinaryOp, Function, Function),
    Pow(Function, Function),
    Spline(Spline),
    Lerp { alpha: Function, first: Function, second: Function },
    Clamp { input: Function, min: f32, max: f32 },
    RangeChoice { input: Function, min: f32, max: f32, inside: Function, outside: Function },
    IntervalSelect { input: Function, thresholds: Vec<f32>, functions: Vec<Function> },
    Cache(Function),
    BlendDensity(Function),
    Interpolated { input: Function, cell_xz: i32, cell_y: i32 },
    Slice { axis: usize, at: i32, input: Function },
    FindTopSurface { density: Function, upper_bound: Function, lower_bound: i32, cell_height: i32 },
    /// 编译时去重后的缓存，数据包里没有。
    #[doc(hidden)]
    PreparedCache(PreparedCache),
}

#[derive(Clone)]
pub struct PreparedCache {
    pub(crate) id: usize,
    pub(crate) range: Interval,
    pub(crate) axes: u8,
    pub(crate) sampler: Sampler,
}

impl std::fmt::Debug for PreparedCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PreparedCache({})", self.id)
    }
}

fn same(a: &Function, b: &Function) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

fn all_same(a: &[Function], b: &[Function]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

fn bits(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

fn all_bits(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| bits(*a, *b))
}

impl PartialEq for Spline {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Constant(a), Self::Constant(b)) => bits(*a, *b),
            (
                Self::Multipoint { coordinate: c1, locations: l1, values: v1, derivatives: d1 },
                Self::Multipoint { coordinate: c2, locations: l2, values: v2, derivatives: d2 },
            ) => same(c1, c2) && all_bits(l1, l2) && all_bits(d1, d2) && v1 == v2,
            _ => false,
        }
    }
}

/// 照 Java 记录类的相等：结构逐项比，浮点按位比，引用比名字。编译时靠它去重。
impl PartialEq for DensityFunction {
    fn eq(&self, other: &Self) -> bool {
        use DensityFunction::*;
        match (self, other) {
            (Constant(a), Constant(b)) => bits(*a, *b),
            (Reference { name: a, .. }, Reference { name: b, .. }) => a == b,
            (Simple(a), Simple(b)) => a == b,
            (Noise { noise: n1, xz_scale: x1, y_scale: y1, shift: s1 }, Noise { noise: n2, xz_scale: x2, y_scale: y2, shift: s2 }) => {
                n1.name == n2.name && x1.to_bits() == x2.to_bits() && y1.to_bits() == y2.to_bits() && all_same(s1, s2)
            }
            (Shift(k1, n1), Shift(k2, n2)) => k1 == k2 && n1.name == n2.name,
            (EndOuterIslands, EndOuterIslands) => true,
            (DistanceToPoint { point: p1, metric: m1 }, DistanceToPoint { point: p2, metric: m2 }) => p1 == p2 && m1 == m2,
            (
                Gradient { axis: a1, tiling: t1, from: f1, to: o1, from_value: v1, to_value: w1 },
                Gradient { axis: a2, tiling: t2, from: f2, to: o2, from_value: v2, to_value: w2 },
            ) => a1 == a2 && t1 == t2 && f1 == f2 && o1 == o2 && bits(*v1, *v2) && bits(*w1, *w2),
            (OldBlendedNoise(a), OldBlendedNoise(b)) => a.key() == b.key(),
            (Unary(o1, a), Unary(o2, b)) => o1 == o2 && same(a, b),
            (Round { op: o1, input: i1, multiple: m1 }, Round { op: o2, input: i2, multiple: m2 }) => o1 == o2 && same(i1, i2) && same(m1, m2),
            (Binary(o1, a1, b1), Binary(o2, a2, b2)) => o1 == o2 && same(a1, a2) && same(b1, b2),
            (Pow(a1, b1), Pow(a2, b2)) => same(a1, a2) && same(b1, b2),
            (Spline(a), Spline(b)) => a == b,
            (Lerp { alpha: a1, first: b1, second: c1 }, Lerp { alpha: a2, first: b2, second: c2 }) => same(a1, a2) && same(b1, b2) && same(c1, c2),
            (Clamp { input: i1, min: a1, max: b1 }, Clamp { input: i2, min: a2, max: b2 }) => same(i1, i2) && bits(*a1, *a2) && bits(*b1, *b2),
            (
                RangeChoice { input: i1, min: a1, max: b1, inside: c1, outside: d1 },
                RangeChoice { input: i2, min: a2, max: b2, inside: c2, outside: d2 },
            ) => same(i1, i2) && bits(*a1, *a2) && bits(*b1, *b2) && same(c1, c2) && same(d1, d2),
            (IntervalSelect { input: i1, thresholds: t1, functions: f1 }, IntervalSelect { input: i2, thresholds: t2, functions: f2 }) => {
                same(i1, i2) && all_bits(t1, t2) && all_same(f1, f2)
            }
            (Cache(a), Cache(b)) | (BlendDensity(a), BlendDensity(b)) => same(a, b),
            (Interpolated { input: i1, cell_xz: x1, cell_y: y1 }, Interpolated { input: i2, cell_xz: x2, cell_y: y2 }) => x1 == x2 && y1 == y2 && same(i1, i2),
            (Slice { axis: a1, at: c1, input: i1 }, Slice { axis: a2, at: c2, input: i2 }) => a1 == a2 && c1 == c2 && same(i1, i2),
            (
                FindTopSurface { density: d1, upper_bound: u1, lower_bound: l1, cell_height: c1 },
                FindTopSurface { density: d2, upper_bound: u2, lower_bound: l2, cell_height: c2 },
            ) => l1 == l2 && c1 == c2 && same(d1, d2) && same(u1, u2),
            (PreparedCache(a), PreparedCache(b)) => a.id == b.id,
            _ => false,
        }
    }
}

impl Spline {
    /// 样条里每个坐标函数（可能重复）。
    fn for_each_coordinate(&self, f: &mut impl FnMut(&Function)) {
        if let Self::Multipoint { coordinate, values, .. } = self {
            f(coordinate);
            values.iter().for_each(|v| v.for_each_coordinate(f));
        }
    }

    pub(crate) fn map_coordinates(&self, f: &mut impl FnMut(&Function) -> Function) -> Self {
        match self {
            Self::Constant(v) => Self::Constant(*v),
            Self::Multipoint { coordinate, locations, values, derivatives } => {
                let coordinate = f(coordinate);
                let values = values.iter().map(|v| v.map_coordinates(f)).collect();
                Self::Multipoint { coordinate, locations: locations.clone(), values, derivatives: derivatives.clone() }
            }
        }
    }

    fn range(&self) -> Interval {
        let (coordinate, x, values, d) = match self {
            Self::Constant(v) => return Interval::exact(*v),
            Self::Multipoint { coordinate, locations, values, derivatives } => (coordinate, locations, values, derivatives),
        };
        let input = coordinate.range();
        if input.is_nai() {
            return input;
        }
        let ranges: Vec<Interval> = values.iter().map(Self::range).collect();
        let last = x.len() - 1;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut cover = |a: f32, b: f32| {
            lo = mth::min(lo, mth::min(a, b));
            hi = mth::max(hi, mth::max(a, b));
        };
        for (outside, at, i) in [(input.min < x[0], input.min, 0), (input.max > x[last], input.max, last)] {
            if outside {
                cover(linear_extend(at, x[i], ranges[i].min, d[i]), linear_extend(at, x[i], ranges[i].max, d[i]));
            }
        }
        for r in &ranges {
            cover(r.min, r.max);
        }
        for i in 0..last {
            let (d1, d2) = (d[i], d[i + 1]);
            if d1 == 0.0 && d2 == 0.0 {
                continue;
            }
            let (r1, r2) = (ranges[i], ranges[i + 1]);
            let width = x[i + 1] - x[i];
            let (p1, p2) = (d1 * width, d2 * width);
            let lower = mth::min(p1 - r2.max + r1.min, -p2 + r2.min - r1.max);
            let upper = mth::max(p1 - r2.min + r1.max, -p2 + r2.max - r1.min);
            cover(mth::min(r1.min, r2.min) + 0.25 * lower, mth::max(r1.max, r2.max) + 0.25 * upper);
        }
        Interval::of(lo, hi)
    }
}

impl DensityFunction {
    pub(crate) fn constant(&self) -> Option<f32> {
        if let Self::Constant(v) = self { Some(*v) } else { None }
    }

    /// 取值的上下界。
    pub(crate) fn range(&self) -> Interval {
        match self {
            Self::Constant(v) => Interval::exact(*v),
            Self::Reference { function, .. } => function.range(),
            Self::Simple(Simple::BlendAlpha) => Interval::of(0.0, 1.0),
            Self::Simple(_) => Interval::INFINITE,
            Self::Noise { noise, .. } => noise.range(),
            Self::Shift(_, noise) => noise.range().mul(Interval::exact(4.0)),
            Self::EndOuterIslands => Interval::of(-0.84375, 0.5625),
            Self::DistanceToPoint { .. } => Interval::of(0.0, f32::INFINITY),
            Self::Gradient { from_value, to_value, .. } => Interval::exact(*from_value).hull(Interval::exact(*to_value)),
            Self::OldBlendedNoise(noise) => noise.range(),
            Self::Unary(op, input) => {
                let input = input.range();
                match op {
                    UnaryOp::Abs => input.abs(),
                    UnaryOp::Square => input.square(),
                    UnaryOp::Sqrt => input.pow(Interval::exact(0.5)),
                    UnaryOp::Reciprocal => input.reciprocal(),
                    UnaryOp::Negate => Interval::exact(0.0).sub(input),
                    UnaryOp::Log => input.log(),
                    UnaryOp::Sign => input.sign(),
                    UnaryOp::Cube | UnaryOp::HalfNegative | UnaryOp::QuarterNegative | UnaryOp::Squeeze => input.map_monotonic(|v| op.apply(v)),
                }
            }
            Self::Round { op, input, multiple } => {
                let multiple = multiple.range();
                input.range().div(multiple).map_monotonic(|v| op.apply(v)).mul(multiple)
            }
            Self::Binary(op, left, right) => {
                let (left, right) = (left.range(), right.range());
                match op {
                    BinaryOp::Add => left.add(right),
                    BinaryOp::Sub => left.sub(right),
                    BinaryOp::Mul => left.mul(right),
                    BinaryOp::Div => left.div(right),
                    BinaryOp::Min => left.min(right),
                    BinaryOp::Max => left.max(right),
                }
            }
            Self::Pow(base, exponent) => base.range().pow(exponent.range()),
            Self::Spline(spline) => spline.range(),
            Self::Lerp { alpha, first, second } => alpha.range().lerp(first.range(), second.range()),
            Self::Clamp { input, min, max } => input.range().clamp(*min, *max),
            Self::RangeChoice { inside, outside, .. } => inside.range().hull(outside.range()),
            Self::IntervalSelect { functions, .. } => functions.iter().fold(Interval::NAI, |r, f| r.hull(f.range())),
            Self::Cache(input) | Self::BlendDensity(input) | Self::Interpolated { input, .. } | Self::Slice { input, .. } => input.range(),
            Self::FindTopSurface { upper_bound, lower_bound, .. } => {
                let lower = *lower_bound as f32;
                Interval::of(lower, mth::max(lower, upper_bound.range().max))
            }
            Self::PreparedCache(c) => c.range,
        }
    }

    /// 取值随哪几个轴变。
    pub(crate) fn domain_axes(&self) -> u8 {
        match self {
            Self::Constant(_) => 0,
            Self::Reference { function, .. } => function.domain_axes(),
            Self::Simple(Simple::Beardifier) | Self::DistanceToPoint { .. } | Self::OldBlendedNoise(_) | Self::Shift(ShiftKind::Xyz, _) => ALL_AXES,
            Self::Simple(_) | Self::EndOuterIslands | Self::Shift(..) => X | Z,
            Self::Noise { xz_scale, y_scale, shift, .. } => {
                let mut axes = ALL_AXES;
                if *y_scale == 0.0 {
                    axes &= !Y;
                }
                if *xz_scale == 0.0 {
                    axes &= !(X | Z);
                }
                shift.iter().fold(axes, |a, s| a | s.domain_axes())
            }
            Self::Gradient { axis, .. } => 1 << axis,
            Self::Spline(spline) => {
                let mut axes = 0;
                spline.for_each_coordinate(&mut |c| axes |= c.domain_axes());
                axes
            }
            Self::Slice { axis, input, .. } => input.domain_axes() & !(1 << axis),
            Self::FindTopSurface { density, upper_bound, .. } => (density.domain_axes() | upper_bound.domain_axes()) & !Y,
            Self::PreparedCache(c) => c.axes,
            _ => {
                let mut axes = 0;
                self.for_each_child(&mut |c| axes |= c.domain_axes());
                axes
            }
        }
    }

    pub(crate) fn for_each_child(&self, f: &mut impl FnMut(&Function)) {
        self.map_children(&mut |c| {
            f(c);
            c.clone()
        });
    }

    /// 子函数都换成 `f` 的结果；没有子函数的返回 `None`，照旧用自己。次序照原版。引用不往里走。
    pub(crate) fn map_children(&self, f: &mut impl FnMut(&Function) -> Function) -> Option<Self> {
        Some(match self {
            Self::Noise { noise, xz_scale, y_scale, shift } => {
                Self::Noise { noise: noise.clone(), xz_scale: *xz_scale, y_scale: *y_scale, shift: [f(&shift[0]), f(&shift[1]), f(&shift[2])] }
            }
            Self::Unary(op, input) => Self::Unary(*op, f(input)),
            Self::Round { op, input, multiple } => Self::Round { op: *op, input: f(input), multiple: f(multiple) },
            Self::Binary(op, left, right) => Self::Binary(*op, f(left), f(right)),
            Self::Pow(base, exponent) => Self::Pow(f(base), f(exponent)),
            Self::Spline(spline) => Self::Spline(spline.map_coordinates(f)),
            Self::Lerp { alpha, first, second } => Self::Lerp { alpha: f(alpha), first: f(first), second: f(second) },
            Self::Clamp { input, min, max } => Self::Clamp { input: f(input), min: *min, max: *max },
            Self::RangeChoice { input, min, max, inside, outside } => {
                Self::RangeChoice { input: f(input), min: *min, max: *max, inside: f(inside), outside: f(outside) }
            }
            Self::IntervalSelect { input, thresholds, functions } => {
                Self::IntervalSelect { input: f(input), thresholds: thresholds.clone(), functions: functions.iter().map(|c| f(c)).collect() }
            }
            Self::Cache(input) => Self::Cache(f(input)),
            Self::BlendDensity(input) => Self::BlendDensity(f(input)),
            Self::Interpolated { input, cell_xz, cell_y } => Self::Interpolated { input: f(input), cell_xz: *cell_xz, cell_y: *cell_y },
            Self::Slice { axis, at, input } => Self::Slice { axis: *axis, at: *at, input: f(input) },
            Self::FindTopSurface { density, upper_bound, lower_bound, cell_height } => {
                Self::FindTopSurface { density: f(density), upper_bound: f(upper_bound), lower_bound: *lower_bound, cell_height: *cell_height }
            }
            Self::Constant(_)
            | Self::Reference { .. }
            | Self::Simple(_)
            | Self::Shift(..)
            | Self::EndOuterIslands
            | Self::DistanceToPoint { .. }
            | Self::Gradient { .. }
            | Self::OldBlendedNoise(_)
            | Self::PreparedCache(_) => return None,
        })
    }
}
