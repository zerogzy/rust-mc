//! 常量算式。操作数都是常量时在这里算掉：数组长度、`case`、偏移量要用，naga 也有不少算不了的。

use super::types::*;

fn map(v: &[C], f: impl Fn(C) -> C) -> Vec<C> {
    v.iter().map(|c| f(*c)).collect()
}

fn floats(v: &[C]) -> Vec<f32> {
    v.iter().map(|c| c.f()).collect()
}

fn of(v: impl IntoIterator<Item = f32>) -> Vec<C> {
    v.into_iter().map(C::F).collect()
}

pub fn unary(op: &str, a: &[C]) -> Vec<C> {
    map(a, |c| match (op, c) {
        ("-", C::F(v)) => C::F(-v),
        ("-", C::I(v)) => C::I(v.wrapping_neg()),
        ("-", C::U(v)) => C::U(v.wrapping_neg()),
        ("!", C::B(v)) => C::B(!v),
        ("~", C::I(v)) => C::I(!v),
        ("~", C::U(v)) => C::U(!v),
        (_, c) => c,
    })
}

/// 两边类型相同的一个分量。除以 0 的整数得 0（GLSL 没有定义）。
fn scalar(op: &str, a: C, b: C) -> Option<C> {
    Some(match (a, b) {
        (C::F(a), C::F(b)) => match op {
            "+" => C::F(a + b),
            "-" => C::F(a - b),
            "*" => C::F(a * b),
            "/" => C::F(a / b),
            "<" => C::B(a < b),
            ">" => C::B(a > b),
            "<=" => C::B(a <= b),
            ">=" => C::B(a >= b),
            "==" => C::B(a == b),
            "!=" => C::B(a != b),
            _ => return None,
        },
        (C::I(a), C::I(b)) => match op {
            "+" => C::I(a.wrapping_add(b)),
            "-" => C::I(a.wrapping_sub(b)),
            "*" => C::I(a.wrapping_mul(b)),
            "/" => C::I(if b == 0 { 0 } else { a.wrapping_div(b) }),
            "%" => C::I(if b == 0 { 0 } else { a.wrapping_rem(b) }),
            "&" => C::I(a & b),
            "|" => C::I(a | b),
            "^" => C::I(a ^ b),
            "<" => C::B(a < b),
            ">" => C::B(a > b),
            "<=" => C::B(a <= b),
            ">=" => C::B(a >= b),
            "==" => C::B(a == b),
            "!=" => C::B(a != b),
            _ => return None,
        },
        (C::U(a), C::U(b)) => match op {
            "+" => C::U(a.wrapping_add(b)),
            "-" => C::U(a.wrapping_sub(b)),
            "*" => C::U(a.wrapping_mul(b)),
            "/" => C::U(a.checked_div(b).unwrap_or(0)),
            "%" => C::U(a.checked_rem(b).unwrap_or(0)),
            "&" => C::U(a & b),
            "|" => C::U(a | b),
            "^" => C::U(a ^ b),
            "<<" => C::U(a.wrapping_shl(b)),
            ">>" => C::U(a.wrapping_shr(b)),
            "<" => C::B(a < b),
            ">" => C::B(a > b),
            "<=" => C::B(a <= b),
            ">=" => C::B(a >= b),
            "==" => C::B(a == b),
            "!=" => C::B(a != b),
            _ => return None,
        },
        // 移位的右边总是 uint
        (C::I(a), C::U(b)) => match op {
            "<<" => C::I(a.wrapping_shl(b)),
            ">>" => C::I(a.wrapping_shr(b)),
            _ => return None,
        },
        (C::B(a), C::B(b)) => match op {
            "&&" => C::B(a && b),
            "||" => C::B(a || b),
            "!=" => C::B(a != b),
            "==" => C::B(a == b),
            _ => return None,
        },
        _ => return None,
    })
}

/// 逐分量的二元运算；一边是标量时配给每个分量。
pub fn binary(op: &str, a: &[C], b: &[C]) -> Option<Vec<C>> {
    let n = a.len().max(b.len());
    (0..n).map(|i| scalar(op, a[i.min(a.len() - 1)], b[i.min(b.len() - 1)])).collect()
}

/// 矩阵相乘；向量当一行或一列。
pub fn mat_mul(a: &[C], ta: &Ty, b: &[C], tb: &Ty) -> Vec<C> {
    let (a, b) = (floats(a), floats(b));
    // 列数、行数
    let (ac, ar) = match ta {
        Ty::Mat(c, r) => (*c as usize, *r as usize),
        _ => (a.len(), 1),
    };
    let (bc, br) = match tb {
        Ty::Mat(c, r) => (*c as usize, *r as usize),
        _ => (1, b.len()),
    };
    of((0..bc).flat_map(|c| {
        let (a, b) = (&a, &b);
        (0..ar).map(move |r| (0..ac.min(br)).map(|k| a[k * ar + r] * b[c * br + k]).sum::<f32>())
    }))
}

fn determinant(m: &[f32], n: usize) -> f32 {
    if n == 1 {
        return m[0];
    }
    (0..n).map(|c| if c % 2 == 0 { 1.0 } else { -1.0 } * m[c * n] * determinant(&minor(m, n, c, 0), n - 1)).sum()
}

fn minor(m: &[f32], n: usize, col: usize, row: usize) -> Vec<f32> {
    (0..n * n).filter(|i| i / n != col && i % n != row).map(|i| m[i]).collect()
}

/// 内置函数。参数已经转成一样的类型、一样的分量数；算不了的给 `None`，留给显卡。
pub fn builtin(name: &str, args: &[(&Ty, &[C])]) -> Option<Vec<C>> {
    let a = args.first()?.1;
    let is_float = matches!(a[0], C::F(_));
    let x = floats(a);
    let y = args.get(1).map(|v| floats(v.1)).unwrap_or_default();
    let z = args.get(2).map(|v| floats(v.1)).unwrap_or_default();
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    let each = |f: &dyn Fn(usize) -> f32| Some(of((0..x.len()).map(f)));
    let one = |f: fn(f32) -> f32| Some(of(x.iter().map(|v| f(*v))));
    match name {
        "min" | "max" if !is_float => {
            let b = args.get(1)?.1;
            return Some(a.iter().zip(b).map(|(a, b)| if (a.int() < b.int()) == (name == "min") { *a } else { *b }).collect());
        }
        "abs" if !is_float => return Some(map(a, |c| if let C::I(v) = c { C::I(v.wrapping_abs()) } else { c })),
        "sign" if !is_float => return Some(map(a, |c| C::I(c.int().signum() as i32))),
        "clamp" if !is_float => {
            let (lo, hi) = (args.get(1)?.1, args.get(2)?.1);
            let pick = |i: usize| {
                let v = if a[i].int() < lo[i].int() { lo[i] } else { a[i] };
                if v.int() > hi[i].int() { hi[i] } else { v }
            };
            return Some((0..a.len()).map(pick).collect());
        }
        "any" => return Some(vec![C::B(a.contains(&C::B(true)))]),
        "all" => return Some(vec![C::B(!a.contains(&C::B(false)))]),
        "not" => return Some(unary("!", a)),
        "lessThan" => return binary("<", a, args.get(1)?.1),
        "lessThanEqual" => return binary("<=", a, args.get(1)?.1),
        "greaterThan" => return binary(">", a, args.get(1)?.1),
        "greaterThanEqual" => return binary(">=", a, args.get(1)?.1),
        "equal" => return binary("==", a, args.get(1)?.1),
        "notEqual" => return binary("!=", a, args.get(1)?.1),
        "floatBitsToInt" => return Some(x.iter().map(|v| C::I(v.to_bits() as i32)).collect()),
        "floatBitsToUint" => return Some(x.iter().map(|v| C::U(v.to_bits())).collect()),
        "intBitsToFloat" | "uintBitsToFloat" => return Some(of(a.iter().map(|v| f32::from_bits(v.int() as u32)))),
        _ => {}
    }
    if !is_float {
        return None;
    }
    match name {
        "radians" => one(f32::to_radians),
        "degrees" => one(f32::to_degrees),
        "sin" => one(f32::sin),
        "cos" => one(f32::cos),
        "tan" => one(f32::tan),
        "asin" => one(f32::asin),
        "acos" => one(f32::acos),
        "atan" if y.is_empty() => one(f32::atan),
        "atan" => each(&|i| x[i].atan2(y[i])),
        "sinh" => one(f32::sinh),
        "cosh" => one(f32::cosh),
        "tanh" => one(f32::tanh),
        "asinh" => one(f32::asinh),
        "acosh" => one(f32::acosh),
        "atanh" => one(f32::atanh),
        "exp" => one(f32::exp),
        "exp2" => one(f32::exp2),
        "log" => one(f32::ln),
        "log2" => one(f32::log2),
        "sqrt" => one(f32::sqrt),
        "inversesqrt" => one(|v| 1.0 / v.sqrt()),
        "abs" => one(f32::abs),
        "sign" => one(|v| if v == 0.0 { 0.0 } else { v.signum() }),
        "floor" => one(f32::floor),
        "ceil" => one(f32::ceil),
        "trunc" => one(f32::trunc),
        "round" | "roundEven" => one(f32::round_ties_even),
        "fract" => one(|v| v - v.floor()),
        "pow" => each(&|i| x[i].powf(y[i])),
        "mod" => each(&|i| x[i] - y[i] * (x[i] / y[i]).floor()),
        "min" => each(&|i| x[i].min(y[i])),
        "max" => each(&|i| x[i].max(y[i])),
        "step" => each(&|i| if y[i] < x[i] { 0.0 } else { 1.0 }),
        "clamp" => each(&|i| x[i].max(y[i]).min(z[i])),
        "mix" => each(&|i| x[i] * (1.0 - z[i]) + y[i] * z[i]),
        "smoothstep" => each(&|i| {
            let t = ((z[i] - x[i]) / (y[i] - x[i])).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }),
        "dot" => Some(of([dot(&x, &y)])),
        "length" => Some(of([dot(&x, &x).sqrt()])),
        "distance" => Some(of([x.iter().zip(&y).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()])),
        "normalize" => {
            let l = dot(&x, &x).sqrt();
            each(&|i| x[i] / l)
        }
        "cross" => each(&|i| {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            x[j] * y[k] - x[k] * y[j]
        }),
        "transpose" => {
            let Ty::Mat(c, r) = args[0].0 else { return None };
            let (c, r) = (*c as usize, *r as usize);
            Some(of((0..r).flat_map(|i| (0..c).map(move |j| (i, j))).map(|(i, j)| x[j * r + i])))
        }
        "determinant" => Some(of([determinant(&x, (x.len() as f32).sqrt() as usize)])),
        "inverse" => {
            let n = (x.len() as f32).sqrt() as usize;
            let d = determinant(&x, n);
            let cell = |i: usize| {
                let (c, r) = (i / n, i % n);
                // 第 c 列第 r 行是代数余子式转置
                let sign = if (c + r).is_multiple_of(2) { 1.0 } else { -1.0 };
                sign * determinant(&minor(&x, n, r, c), n - 1) / d
            };
            Some(of((0..n * n).map(cell)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices() {
        let m = of([2.0, 1.0, 0.0, 1.0, 3.0, 1.0, 0.0, 1.0, 4.0]);
        let t = Ty::Mat(3, 3);
        let inv = builtin("inverse", &[(&t, &m)]).unwrap();
        let id = mat_mul(&m, &t, &inv, &t);
        for (i, v) in id.iter().enumerate() {
            assert!((v.f() - if i % 4 == 0 { 1.0 } else { 0.0 }).abs() < 1e-6, "{id:?}");
        }
        // 2 列 3 行：转置后是 3 列 2 行
        let m = of([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(builtin("transpose", &[(&Ty::Mat(2, 3), &m)]).unwrap(), of([1.0, 4.0, 2.0, 5.0, 3.0, 6.0]));
        let v = of([1.0, 10.0]);
        assert_eq!(mat_mul(&m, &Ty::Mat(2, 3), &v, &Ty::Vec(Scalar::Float, 2)), of([41.0, 52.0, 63.0]));
    }
}
