// 照抄原版 26.3 net/minecraft/util/Mth.java 里用到的几个函数，和 Java 的 Math.min/max/round。

pub fn floor(v: f64) -> i32 {
    v.floor() as i32
}

/// Java 的 `Math.min(float, float)`：NaN 传染，-0.0 比 0.0 小。Rust 的 `f32::min` 不是这样。
pub fn min(a: f32, b: f32) -> f32 {
    if a.is_nan() {
        a
    } else if a == 0.0 && b == 0.0 {
        if b.is_sign_negative() { b } else { a }
    } else if a <= b {
        a
    } else {
        b
    }
}

pub fn max(a: f32, b: f32) -> f32 {
    if a.is_nan() {
        a
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { b } else { a }
    } else if a >= b {
        a
    } else {
        b
    }
}

pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo { lo } else { min(v, hi) }
}

#[inline(always)]
pub fn lerp(alpha: f32, p0: f32, p1: f32) -> f32 {
    p0 + alpha * (p1 - p0)
}

/// 角的次序：000、100、010、110、001、101、011、111（x 最先插）。
#[inline(always)]
pub fn lerp3(ax: f32, ay: f32, az: f32, v: [f32; 8]) -> f32 {
    lerp(az, lerp(ay, lerp(ax, v[0], v[1]), lerp(ax, v[2], v[3])), lerp(ay, lerp(ax, v[4], v[5]), lerp(ax, v[6], v[7])))
}

#[inline(always)]
pub fn smoothstep(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

/// Java 的 `Math.round(float)`：往正无穷取整的四舍五入，超出 int 时饱和，NaN 是 0。
pub fn round(v: f32) -> i32 {
    (v as f64 + 0.5).floor() as i32
}

/// `Mth.map(double, …)`。
pub fn map(v: f64, from_min: f64, from_max: f64, to_min: f64, to_max: f64) -> f64 {
    to_min + (v - from_min) / (from_max - from_min) * (to_max - to_min)
}

pub fn get_seed(x: i32, y: i32, z: i32) -> i64 {
    let seed = x.wrapping_mul(3129871) as i64 ^ (z as i64).wrapping_mul(116129781) ^ y as i64;
    seed.wrapping_mul(seed).wrapping_mul(42317861).wrapping_add(seed.wrapping_mul(11)) >> 16
}
