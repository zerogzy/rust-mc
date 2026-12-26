// 照抄原版 26.3 net/minecraft/world/level/levelgen/densityfunction/{DensityFunctionCompiler,DfRewriteRule}.java 和各函数的 compileSampler()

use std::sync::Arc;

use crate::density::{ALL_AXES, BinaryOp, DensityFunction as F, Function, Metric, PreparedCache, ShiftKind, Simple, Spline, Tiling, UnaryOp, X, Y, Z};
use crate::noise::{Noise, NormalNoise};
use crate::random::RandomSource;
use crate::sampler::*;

/// 编译时要用的噪声和随机源。
pub(crate) trait CompileContext {
    fn noise(&self, noise: &NormalNoise) -> Arc<Noise>;
    /// 旧式混合噪声的随机源。
    fn terrain_random(&self) -> RandomSource;
    fn end_island_random(&self) -> RandomSource;
}

#[derive(Default)]
pub(crate) struct Compiler {
    /// 按 `cache` 的输入（改写前的样子）去重。
    caches: Vec<(Function, PreparedCache)>,
    samplers: Vec<(Function, Sampler)>,
}

impl Compiler {
    pub fn sampler(&mut self, function: &Function, context: &dyn CompileContext) -> Sampler {
        let known = self.samplers.iter().find(|(f, _)| Arc::ptr_eq(f, function)).or_else(|| self.samplers.iter().find(|(f, _)| f == function));
        if let Some((_, sampler)) = known {
            return sampler.clone();
        }
        let optimized = self.optimize(function, context);
        let sampler = compile(&optimized, context);
        self.samplers.push((function.clone(), sampler.clone()));
        sampler
    }

    fn optimize(&mut self, function: &Function, context: &dyn CompileContext) -> Function {
        let inlined = self.inline(function, context);
        slice_uniform_axes(&inlined, ALL_AXES)
    }

    /// 第一遍：内联引用，`cache` 换成有编号的。
    fn inline(&mut self, function: &Function, context: &dyn CompileContext) -> Function {
        let function = if let F::Reference { function, .. } = &**function { function } else { function };
        if let F::Cache(input) = &**function {
            return Arc::new(F::PreparedCache(self.prepare(input, context)));
        }
        function.map_children(&mut |c| self.inline(c, context)).map_or_else(|| function.clone(), Arc::new)
    }

    fn prepare(&mut self, input: &Function, context: &dyn CompileContext) -> PreparedCache {
        if let Some((_, c)) = self.caches.iter().find(|(f, _)| f == input) {
            return c.clone();
        }
        let optimized = self.optimize(input, context);
        // 里层的缓存这时已经登记完，编号不会撞
        let id = self.caches.len();
        let sampler = Arc::new(Caching { id, input: compile(&optimized, context) });
        let prepared = PreparedCache { id, range: optimized.range(), axes: optimized.domain_axes(), sampler };
        self.caches.push((input.clone(), prepared.clone()));
        prepared
    }
}

/// 第二遍：取值不随某个轴变、而父函数随它变的地方包一层切片，只算一层。
fn slice_uniform_axes(function: &Function, parent: u8) -> Function {
    if matches!(**function, F::Constant(_) | F::Gradient { .. }) {
        return function.clone();
    }
    let axes = function.domain_axes();
    let mut out = function.map_children(&mut |c| slice_uniform_axes(c, axes)).map_or_else(|| function.clone(), Arc::new);
    let mut removed = parent & !axes;
    let mut inner = &out;
    while let F::Slice { axis, input, .. } = &**inner {
        removed &= !(1 << axis);
        inner = input;
    }
    for (bit, axis) in [(X, 0), (Z, 2), (Y, 1)] {
        if removed & bit != 0 {
            out = Arc::new(F::Slice { axis, at: 0, input: out });
        }
    }
    out
}

fn zero(f: &F) -> bool {
    f.constant().is_some_and(|v| v.to_bits() == 0)
}

fn compile(function: &F, context: &dyn CompileContext) -> Sampler {
    let compile = |f: &Function| compile(f, context);
    match function {
        F::Constant(v) => Arc::new(Constant(*v)),
        F::Reference { function, .. } => compile(function),
        // 没有新旧地形过渡、没有结构时的值
        F::Simple(Simple::BlendAlpha) => Arc::new(Constant(1.0)),
        F::Simple(Simple::BlendOffset | Simple::Beardifier) => Arc::new(Constant(0.0)),
        F::BlendDensity(input) => compile(input),
        F::Noise { noise, xz_scale, y_scale, shift } => {
            let sampler = NoiseSampler { noise: context.noise(noise), xz_scale: *xz_scale, y_scale: *y_scale };
            if shift.iter().all(|s| zero(s)) {
                return Arc::new(sampler);
            }
            let shift_y = if zero(&shift[1]) { None } else { Some(compile(&shift[1])) };
            Arc::new(ShiftedNoise { noise: sampler, shift_x: compile(&shift[0]), shift_y, shift_z: compile(&shift[2]) })
        }
        F::Shift(kind, noise) => {
            let noise = context.noise(noise);
            match kind {
                ShiftKind::A => mul_const(Arc::new(NoiseSampler { noise, xz_scale: 0.25, y_scale: 0.0 }), 4.0),
                ShiftKind::B => Arc::new(ShiftB(noise)),
                ShiftKind::Xyz => mul_const(Arc::new(NoiseSampler { noise, xz_scale: 0.25, y_scale: 0.25 }), 4.0),
            }
        }
        F::EndOuterIslands => {
            let mut random = context.end_island_random();
            random.consume_count(17292);
            Arc::new(EndIslands(Noise::simplex(&mut random, true)))
        }
        F::DistanceToPoint { point, metric } => {
            let (point, metric) = (*point, *metric);
            Arc::new(Point(move |x: i32, y: i32, z: i32| {
                let [x, y, z] = [point[0].wrapping_sub(x), point[1].wrapping_sub(y), point[2].wrapping_sub(z)].map(|v| v as f32);
                match metric {
                    Metric::Euclidean => (x * x + y * y + z * z).sqrt(),
                    Metric::EuclideanSquared => x * x + y * y + z * z,
                    Metric::Manhattan => x.abs() + y.abs() + z.abs(),
                    Metric::Chebyshev => x.abs().max(y.abs()).max(z.abs()),
                }
            }))
        }
        F::Gradient { axis, tiling, from, to, from_value, to_value } => {
            let (axis, tiling, from, to, start) = (*axis, *tiling, *from, *to, *from_value);
            let range = to - from;
            let factor = (to_value - from_value) / range as f32;
            Arc::new(Axis {
                axis,
                f: move |v: i32| {
                    let steps = match tiling {
                        Tiling::Clamp => v.clamp(from.min(to), from.max(to)) - from,
                        Tiling::Repeat => floor_mod(v - from, range),
                        Tiling::MirroredRepeat => {
                            let local = floor_mod(v - from, range);
                            let tile = (v - from - local) / range;
                            if tile & 1 == 0 { local } else { range - local }
                        }
                    };
                    start + steps as f32 * factor
                },
            })
        }
        F::OldBlendedNoise(noise) => noise.compile(&mut context.terrain_random()),
        F::Unary(op, input) => unary(*op, compile(input)),
        F::Round { op, input, multiple } => {
            let (op, input) = (*op, compile(input));
            if multiple.constant() == Some(1.0) {
                return map(input, move |v| op.apply(v));
            }
            binary(input, compile(multiple), move |v, m| if m == 0.0 { v } else { op.apply(v / m) * m }, |_| None)
        }
        F::Binary(op, left, right) => compile_binary(*op, left, right, &compile),
        F::Pow(base, exponent) => {
            let power = |b: f32, e: f32| libm::pow(b as f64, e as f64) as f32;
            match (base.constant(), exponent.constant()) {
                (Some(b), _) => map(compile(exponent), move |e| power(b, e)),
                (_, Some(e)) => {
                    let base = compile(base);
                    let special = match e.abs() {
                        0.5 => unary(UnaryOp::Sqrt, base),
                        1.0 => base,
                        2.0 => unary(UnaryOp::Square, base),
                        3.0 => unary(UnaryOp::Cube, base),
                        _ => return map(base, move |b| power(b, e)),
                    };
                    if e >= 0.0 { special } else { unary(UnaryOp::Reciprocal, special) }
                }
                _ => binary(compile(base), compile(exponent), power, |_| None),
            }
        }
        F::Spline(spline) => {
            let mut coordinates: Vec<(Function, Sampler)> = Vec::new();
            let root = compile_spline(spline, &mut |c| {
                coordinates.iter().position(|(f, _)| f == c).unwrap_or_else(|| {
                    coordinates.push((c.clone(), compile(c)));
                    coordinates.len() - 1
                })
            });
            Arc::new(SplineSampler { coordinates: coordinates.into_iter().map(|(_, s)| s).collect(), root })
        }
        F::Lerp { alpha, first, second } => Arc::new(Lerp { alpha: compile(alpha), first: compile(first), second: compile(second) }),
        F::Clamp { input, min, max } => Arc::new(Clamp { input: compile(input), min: *min, max: *max }),
        F::RangeChoice { input, min, max, inside, outside } => {
            let (input, min, max) = (compile(input), *min, *max);
            if let (Some(i), Some(o)) = (inside.constant(), outside.constant()) {
                return map(input, move |v| if v >= min && v < max { i } else { o });
            }
            Arc::new(RangeChoice { input, min, max, inside: compile(inside), outside: compile(outside) })
        }
        F::IntervalSelect { input, thresholds, functions } => {
            Arc::new(IntervalSelect { input: compile(input), thresholds: thresholds.clone(), functions: functions.iter().map(compile).collect() })
        }
        F::Cache(_) => unreachable!("cache 在第一遍已经换掉了"),
        F::PreparedCache(c) => c.sampler.clone(),
        F::Interpolated { input, cell_xz, cell_y } => Arc::new(Interpolated { input: compile(input), cell_xz: *cell_xz, cell_y: *cell_y }),
        F::Slice { axis, at, input } => {
            let mut fixed = [None; 3];
            fixed[*axis] = Some(*at);
            // 相邻的 x、z 两层合成一层
            if let F::Slice { axis: inner, at, input } = &**input
                && *axis != 1
                && *inner == 2 - *axis
            {
                fixed[*inner] = Some(*at);
                return Arc::new(Slice { input: compile(input), at: fixed });
            }
            Arc::new(Slice { input: compile(input), at: fixed })
        }
        F::FindTopSurface { density, upper_bound, lower_bound, cell_height } => {
            let find = FindTopSurface { density: compile(density), upper_bound: compile(upper_bound), lower_bound: *lower_bound, cell_height: *cell_height };
            Arc::new(Slice { input: Arc::new(find), at: [None, Some(0), None] })
        }
    }
}

/// `Math.floorMod`，除数可以是负的。
fn floor_mod(a: i32, b: i32) -> i32 {
    let r = a % b;
    if r != 0 && (r < 0) != (b < 0) { r + b } else { r }
}

/// 每种运算单独成一个闭包，循环里不用再分支。
fn unary(op: UnaryOp, input: Sampler) -> Sampler {
    macro_rules! each {
        ($($op:ident)*) => {
            match op {
                $(UnaryOp::$op => map(input, |v| UnaryOp::$op.apply(v)),)*
            }
        };
    }
    each!(Abs Square Cube Sqrt HalfNegative QuarterNegative Reciprocal Negate Squeeze Log Sign)
}

fn compile_binary(op: BinaryOp, left: &Function, right: &Function, compile: &dyn Fn(&Function) -> Sampler) -> Sampler {
    let constants = (left.constant(), right.constant());
    // 按体积和按单点的 min、max 在正负零上可能不同，这里统一用体积那种：小于（大于）才替换。
    let min = |l: f32, r: f32| if r < l { r } else { l };
    let max = |l: f32, r: f32| if r > l { r } else { l };
    match op {
        BinaryOp::Add => match constants {
            (Some(c), _) => add_const(compile(right), c),
            (_, Some(c)) => add_const(compile(left), c),
            _ => binary(compile(left), compile(right), |l, r| l + r, |_| None),
        },
        BinaryOp::Sub => match constants {
            (Some(c), _) => map(compile(right), move |v| c - v),
            (_, Some(c)) => add_const(compile(left), -c),
            _ => binary(compile(left), compile(right), |l, r| l - r, |_| None),
        },
        BinaryOp::Mul => match constants {
            (Some(c), _) => mul_const(compile(right), c),
            (_, Some(c)) => mul_const(compile(left), c),
            _ => binary(compile(left), compile(right), |l, r| l * r, |l| (l == 0.0).then_some(0.0)),
        },
        BinaryOp::Div => match constants {
            (Some(c), _) => map(compile(right), move |v| c / v),
            (_, Some(c)) => mul_const(compile(left), 1.0 / c),
            _ => binary(compile(left), compile(right), |l, r| l / r, |l| (l == 0.0).then_some(0.0)),
        },
        BinaryOp::Min | BinaryOp::Max => {
            let (l, r) = (left.range(), right.range());
            let (left_wins, right_wins) = match op {
                BinaryOp::Min => (l.max < r.min, r.max < l.min),
                _ => (l.min > r.max, r.min > l.max),
            };
            match (op, constants) {
                _ if left_wins => compile(left),
                _ if right_wins => compile(right),
                (BinaryOp::Min, (Some(c), _)) => map(compile(right), move |v| min(v, c)),
                (BinaryOp::Min, (_, Some(c))) => map(compile(left), move |v| min(v, c)),
                (_, (Some(c), _)) => map(compile(right), move |v| max(v, c)),
                (_, (_, Some(c))) => map(compile(left), move |v| max(v, c)),
                (BinaryOp::Min, _) => binary(compile(left), compile(right), min, move |l| (l <= r.min).then_some(l)),
                _ => binary(compile(left), compile(right), max, move |l| (l >= r.max).then_some(l)),
            }
        }
    }
}

fn compile_spline(spline: &Spline, coordinate: &mut impl FnMut(&Function) -> usize) -> SplineNode {
    match spline {
        Spline::Constant(v) => SplineNode::Constant(*v),
        Spline::Multipoint { coordinate: c, locations, values, derivatives } => SplineNode::Multipoint {
            coordinate: coordinate(c),
            locations: locations.to_vec(),
            values: values.iter().map(|v| compile_spline(v, coordinate)).collect(),
            derivatives: derivatives.to_vec(),
        },
    }
}
