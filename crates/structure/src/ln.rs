//! 正确舍入的自然对数，只用加减乘除，在任何机器上逐位相同（openspec 变更 gen-determinism D1）。
//!
//! 原版的 `Math.log` 在 x86-64 的 Java 里走 Intel 的实现，误差只比 0.5 ulp 多一点；`libm::log`（fdlibm）误差能到 1 ulp，
//! 高斯随机数会有百分之零点几差一个末位。这里用两个 f64 表示一个数，算到 70 位以上再舍入。

/// 两个 f64 之和表示的数，大的在前。
#[derive(Clone, Copy)]
struct Wide(f64, f64);

/// a + b，不丢位。
fn sum(a: f64, b: f64) -> Wide {
    let s = a + b;
    let t = s - a;
    Wide(s, (a - (s - t)) + (b - t))
}

/// 同 [`sum`]，要 |a| ≥ |b|。
fn sum_ordered(a: f64, b: f64) -> Wide {
    let s = a + b;
    Wide(s, b - (s - a))
}

/// a × b，不丢位（Dekker）。不用 `mul_add`：没有 FMA 的机器上它慢，这里也不缺这点速度。
fn product(a: f64, b: f64) -> Wide {
    let split = |v: f64| {
        let c = 134217729.0 * v;
        let high = c - (c - v);
        (high, v - high)
    };
    let p = a * b;
    let ((ah, al), (bh, bl)) = (split(a), split(b));
    Wide(p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

impl Wide {
    fn plus(self, o: Self) -> Self {
        let s = sum(self.0, o.0);
        sum_ordered(s.0, s.1 + self.1 + o.1)
    }

    fn times(self, o: Self) -> Self {
        let p = product(self.0, o.0);
        sum_ordered(p.0, p.1 + (self.0 * o.1 + self.1 * o.0))
    }

    /// a ÷ b。
    fn quotient(a: f64, b: Self) -> Self {
        let q = a / b.0;
        let p = product(q, b.0);
        sum_ordered(q, ((a - p.0) - p.1 - q * b.1) / b.0)
    }
}

const LN_2: Wide = Wide(f64::from_bits(0x3FE6_2E42_FEFA_39EF), f64::from_bits(0x3C7A_BC9E_3B39_803F));

/// 自然对数。只收大于 0 的正规数。
pub fn ln(x: f64) -> f64 {
    assert!(x.is_normal() && x > 0.0, "ln 只收大于 0 的正规数：{x:e}");
    // x = m × 2^e，m 在 √½ 到 √2 之间
    let mut e = (x.to_bits() >> 52) as i64 - 1023;
    let mut m = f64::from_bits(x.to_bits() & 0x000F_FFFF_FFFF_FFFF | 1023 << 52);
    if m > std::f64::consts::SQRT_2 {
        (m, e) = (m / 2.0, e + 1);
    }
    // ln m = 2 (z + z³/3 + z⁵/5 + …)，z = (m − 1) / (m + 1)，|z| < 0.172。算到 z³³，剩下的不到 2⁻⁸⁰
    let z = Wide::quotient(m - 1.0, sum(m, 1.0));
    let square = z.times(z);
    let series = (0..17).rev().map(|k| Wide::quotient(1.0, Wide((2 * k + 1) as f64, 0.0))).reduce(|p, c| p.times(square).plus(c)).unwrap();
    let part = z.times(series);
    let e = e as f64;
    let whole = product(e, LN_2.0);
    sum_ordered(whole.0, whole.1 + e * LN_2.1).plus(Wide(part.0 * 2.0, part.1 * 2.0)).0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真值取自高精度计算，写成最近的 f64。
    #[test]
    fn known_values() {
        assert_eq!(ln(1.0), 0.0);
        assert_eq!(ln(2.0), std::f64::consts::LN_2);
        assert_eq!(ln(0.5), -std::f64::consts::LN_2);
        assert_eq!(ln(10.0), std::f64::consts::LN_10);
        assert_eq!(ln(std::f64::consts::E), 1.0);
    }

    /// 和 `libm::log`（误差不到 1 ulp）处处最多差一个末位；也真的有差的，不然没必要写它。
    #[test]
    fn within_one_ulp_of_libm() {
        let mut r = crate::random::LegacyRandom::new(7);
        let mut other = 0;
        for i in 0..200_000 {
            let x = r.next_double() * if i % 2 == 0 { 1.0 } else { 1e-3 } + 1e-9;
            let gap = (ln(x).to_bits() as i64 - libm::log(x).to_bits() as i64).abs();
            assert!(gap <= 1, "ln({x:e}) 和 libm 差 {gap} 个末位");
            other += gap;
        }
        assert!(other > 0 && other < 20_000, "和 libm 不同的有 {other} 个");
    }
}
