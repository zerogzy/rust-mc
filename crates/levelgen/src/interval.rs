// 照抄原版 26.3 net/minecraft/util/Interval.java
// 改动：NaI（没有意义的区间）用两端 NaN 表示；原版会抛异常的输入（上下界颠倒、单调函数算出 NaN）返回 NaI。

use crate::mth;

/// 密度函数取值的上下界，编译时用来选特化和短路。
#[derive(Clone, Copy, Debug)]
pub struct Interval {
    pub min: f32,
    pub max: f32,
}

const INF: f32 = f32::INFINITY;

impl Interval {
    pub const NAI: Self = Self { min: f32::NAN, max: f32::NAN };
    pub const INFINITE: Self = Self { min: -INF, max: INF };

    pub fn of(min: f32, max: f32) -> Self {
        if min <= max { Self { min, max } } else { Self::NAI }
    }

    pub fn exact(v: f32) -> Self {
        Self::of(v, v)
    }

    pub fn symmetric(v: f32) -> Self {
        Self::of(-v, v)
    }

    pub fn is_nai(self) -> bool {
        self.min.is_nan()
    }

    fn contains(self, v: f32) -> bool {
        v >= self.min && v <= self.max
    }

    /// 包住两个区间；其中没有意义的不算。
    pub fn hull(self, o: Self) -> Self {
        match (self.is_nai(), o.is_nai()) {
            (true, _) => o,
            (_, true) => self,
            _ => Self::of(mth::min(self.min, o.min), mth::max(self.max, o.max)),
        }
    }

    fn hull_of(a: f32, b: f32) -> Self {
        Self::exact(a).hull(Self::exact(b))
    }

    pub fn add(self, o: Self) -> Self {
        Self::of(self.min + o.min, self.max + o.max)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::of(self.min - o.max, self.max - o.min)
    }

    pub fn mul(self, o: Self) -> Self {
        if self.is_nai() || o.is_nai() {
            return Self::NAI;
        }
        let v = [mul_bound(self.min, o.min), mul_bound(self.min, o.max), mul_bound(self.max, o.min), mul_bound(self.max, o.max)];
        Self::of(mth::min(mth::min(v[0], v[1]), mth::min(v[2], v[3])), mth::max(mth::max(v[0], v[1]), mth::max(v[2], v[3])))
    }

    pub fn reciprocal(self) -> Self {
        if self.is_nai() || self.min == 0.0 && self.max == 0.0 {
            Self::NAI
        } else if !self.contains(0.0) {
            Self::of(1.0 / self.max, 1.0 / self.min)
        } else if self.max == 0.0 {
            Self::of(-INF, 1.0 / self.min)
        } else if self.min == 0.0 {
            Self::of(1.0 / self.max, INF)
        } else {
            Self::INFINITE
        }
    }

    pub fn div(self, o: Self) -> Self {
        self.mul(o.reciprocal())
    }

    pub fn min(self, o: Self) -> Self {
        if self.is_nai() || o.is_nai() { Self::NAI } else { Self::of(mth::min(self.min, o.min), mth::min(self.max, o.max)) }
    }

    pub fn max(self, o: Self) -> Self {
        if self.is_nai() || o.is_nai() { Self::NAI } else { Self::of(mth::max(self.min, o.min), mth::max(self.max, o.max)) }
    }

    pub fn clamp(self, lo: f32, hi: f32) -> Self {
        if self.is_nai() {
            Self::NAI
        } else if self.min >= hi {
            Self::exact(hi)
        } else if self.max <= lo {
            Self::exact(lo)
        } else {
            Self::of(mth::max(self.min, lo), mth::min(self.max, hi))
        }
    }

    pub fn abs(self) -> Self {
        self.folded(f32::abs)
    }

    pub fn square(self) -> Self {
        self.folded(|v| v * v)
    }

    /// 在 0 处最小、两边对称的函数。
    fn folded(self, f: impl Fn(f32) -> f32) -> Self {
        let (a, b) = (f(self.min), f(self.max));
        Self::of(if self.contains(0.0) { 0.0 } else { mth::min(a, b) }, mth::max(a, b))
    }

    pub fn map_monotonic(self, f: impl Fn(f32) -> f32) -> Self {
        let (a, b) = (f(self.min), f(self.max));
        if a.is_nan() || b.is_nan() { Self::NAI } else { Self::of(mth::min(a, b), mth::max(a, b)) }
    }

    pub fn log(self) -> Self {
        if self.is_nai() || self.max < 0.0 { Self::NAI } else { self.max(Self::exact(0.0)).map_monotonic(|v| libm::log(v as f64) as f32) }
    }

    pub fn sign(self) -> Self {
        let sign = |v: f32| if v == 0.0 { v } else { v.signum() };
        if self.is_nai() { Self::NAI } else { Self::of(sign(self.min), sign(self.max)) }
    }

    pub fn pow(self, exponent: Self) -> Self {
        if self.is_nai() || exponent.is_nai() {
            return Self::NAI;
        }
        if self.min == self.max {
            return pow(self.min, exponent);
        }
        let mut r = pow(self.min, exponent).hull(pow(self.max, exponent));
        if self.contains(0.0) {
            if self.max > 0.0 {
                r = r.hull(pow(0.0, exponent));
            }
            if self.min < 0.0 {
                r = r.hull(pow(-0.0, exponent));
            }
        }
        r
    }

    /// `self` 是插值系数。
    pub fn lerp(self, first: Self, second: Self) -> Self {
        if self.is_nai() || first.is_nai() || second.is_nai() {
            return Self::NAI;
        }
        [(first.min, second.min), (first.max, second.min), (first.min, second.max), (first.max, second.max)]
            .into_iter()
            .fold(Self::NAI, |r, (a, b)| r.hull(self.lerp_values(a, b)))
    }

    fn lerp_values(self, first: f32, second: f32) -> Self {
        if first.is_finite() && second.is_finite() {
            let bound = |alpha| first + mul_bound(alpha, second - first);
            return Self::hull_of(bound(self.min), bound(self.max));
        }
        if first == second {
            return Self::exact(first);
        }
        let bound = |alpha: f32| {
            let (a, b) = (mul_bound(1.0 - alpha, first), mul_bound(alpha, second));
            let toward = if second > first { INF } else { -INF };
            match a.is_infinite() && b.is_infinite() {
                false => a + b,
                true if alpha <= 0.0 => -toward,
                true if alpha >= 1.0 => toward,
                true => f32::NAN,
            }
        };
        let (a, b) = (bound(self.min), bound(self.max));
        if a.is_nan() || b.is_nan() { Self::NAI } else { Self::hull_of(a, b) }
    }
}

fn mul_bound(a: f32, b: f32) -> f32 {
    if a != 0.0 && b != 0.0 { a * b } else { 0.0 }
}

fn powf(base: f32, exponent: f32) -> f32 {
    libm::pow(base as f64, exponent as f64) as f32
}

fn pow(base: f32, e: Interval) -> Interval {
    if e.min == e.max {
        return Interval::exact(powf(base, e.min));
    }
    if base == 0.0 {
        let r = if e.contains(0.0) {
            match (e.max == 0.0, e.min == 0.0) {
                (true, _) => Interval::of(1.0, INF),
                (_, true) => Interval::of(0.0, 1.0),
                _ => Interval::of(0.0, INF),
            }
        } else {
            Interval::exact(if e.max < 0.0 { INF } else { 0.0 })
        };
        return r.mul(Interval::exact(1f32.copysign(base)));
    }
    if base == 1.0 {
        return Interval::exact(1.0);
    }
    if base > 0.0 {
        return match (e.min.is_infinite(), e.max.is_infinite()) {
            (false, false) => Interval::hull_of(powf(base, e.min), powf(base, e.max)),
            (true, true) => Interval::of(0.0, INF),
            (true, _) if base < 1.0 => Interval::of(powf(base, e.max), INF),
            (true, _) => Interval::of(0.0, powf(base, e.max)),
            _ if base < 1.0 => Interval::of(0.0, powf(base, e.min)),
            _ => Interval::of(powf(base, e.min), INF),
        };
    }
    // 负底数只在整数指数上有意义
    let (lo, hi) = (e.min.ceil(), e.max.floor());
    if hi < lo {
        return Interval::NAI;
    }
    let (a, b) = (powf(base, lo), powf(base, hi));
    let mut r = Interval::hull_of(a, b);
    if lo.is_infinite() {
        r = r.hull(Interval::exact(-a));
    } else if lo + 1.0 < hi {
        r = r.hull(Interval::exact(powf(base, lo + 1.0)));
    }
    if hi.is_infinite() {
        r = r.hull(Interval::exact(-b));
    } else if hi - 1.0 > lo {
        r = r.hull(Interval::exact(powf(base, hi - 1.0)));
    }
    r
}
