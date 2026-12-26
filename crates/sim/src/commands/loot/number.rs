//! 数的来源，照原版 26.3 `world/level/storage/loot/providers/number/{ints,floats}` 和 `IntRangePredicate`、`FloatRangePredicate`、
//! `IntLimit`。算术出错（溢出、除以 0）一直传到最外层，最外层当 0。

use super::read::{P, R, all, float, id, int, map, need, opt, string, unknown};
use super::{Env, Kind, Made};
use crate::commands::nbt::{Compound, Tag};
use crate::commands::path::NbtPath;
use std::sync::Arc;

/// `ArithmeticException`
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bad;

pub(crate) type Calc<T> = Result<T, Bad>;
pub(crate) type Int = Arc<dyn Fn(&mut Env) -> Calc<i32> + Send + Sync>;
pub(crate) type Float = Arc<dyn Fn(&mut Env) -> Calc<f32> + Send + Sync>;
/// 一个整数、小数在不在范围里。
pub(super) type InInts = Arc<dyn Fn(&mut Env, i32) -> bool + Send + Sync>;
pub(super) type InFloats = Arc<dyn Fn(&mut Env, f32) -> bool + Send + Sync>;

impl Env<'_, '_> {
    /// `ContextIntProvider.getInt`
    pub fn int(&mut self, f: &Int) -> i32 {
        f(self).unwrap_or(0)
    }

    /// `ContextFloatProvider.getFloat`
    pub fn float(&mut self, f: &Float) -> f32 {
        f(self).ok().filter(|v| v.is_finite()).unwrap_or(0.0)
    }

    /// `Mth.nextInt`
    pub fn between(&mut self, min: i32, max: i32) -> i32 {
        if min >= max { min } else { self.rng.next_int_bounded(max.wrapping_sub(min).wrapping_add(1)).wrapping_add(min) }
    }

    /// `WeightedRandom`：按权重抽第几个；总权重是 0 时没有。
    pub fn weighted(&mut self, weights: &[i32]) -> Option<usize> {
        let total: i32 = weights.iter().sum();
        if total <= 0 {
            return None;
        }
        let mut n = self.rng.next_int_bounded(total);
        weights.iter().position(|w| {
            n -= w;
            n < 0
        })
    }

    /// `StoredNumberAccess.getNumericTag`
    fn stored(&self, id: &str, path: &NbtPath) -> Option<Tag> {
        let mut found = path.get(self.c.cmds.storage.get(id)?).ok()?;
        found.pop().filter(|t| found.is_empty() && t.as_f64().is_some())
    }
}

fn long(v: i64) -> Calc<i32> {
    i32::try_from(v).map_err(|_| Bad)
}

/// `Mth.sin`、`Mth.cos` 的表。
fn sine(v: f32, shift: f64) -> f32 {
    let i = (v as f64 * 10430.378350470453 + shift) as i64 & 65535;
    (i as f64 * std::f64::consts::TAU / 65536.0).sin() as f32
}

/// 两种数共用的种类。`$t` 是数的类型，`$one`、`$many` 是读一个、读一串的函数。
macro_rules! shared {
    ($p:expr, $kind:expr, $c:expr, $one:ident, $many:ident, $zero:expr) => {{
        let (p, c) = ($p, $c);
        match $kind {
            "conditional" => {
                let cond = p.cond(need(c, "condition")?)?;
                let yes = p.$one(need(c, "on_true")?)?;
                let no = opt(c, "on_false", |t| p.$one(t))?;
                Some(Arc::new(move |e: &mut Env| if cond(e) { yes(e) } else { no.as_ref().map_or($zero, |f| f(e)) }) as _)
            }
            "number_dispatcher" => {
                let cases = all(need(c, "cases")?, |t| {
                    let c = map(t)?;
                    Ok((p.cond(need(c, "condition")?)?, p.$one(need(c, "value")?)?))
                })?;
                let other = opt(c, "default", |t| p.$one(t))?;
                Some(Arc::new(move |e: &mut Env| match cases.iter().find(|(cond, _)| cond(e)) {
                    Some((_, f)) => f(e),
                    None => other.as_ref().map_or($zero, |f| f(e)),
                }) as _)
            }
            "weighted_list" => {
                let mut weights = Vec::new();
                let list = all(need(c, "distribution")?, |t| {
                    let c = map(t)?;
                    weights.push(int(need(c, "weight")?)?);
                    p.$one(need(c, "data")?)
                })?;
                if list.is_empty() {
                    return Err("Weighted list must contain at least one entry".into());
                }
                Some(Arc::new(move |e: &mut Env| e.weighted(&weights).map_or(Err(Bad), |i| list[i](e))) as _)
            }
            _ => None,
        }
    }};
}

impl P<'_> {
    pub fn int(&self, t: &Tag) -> R<Int> {
        self.holder(Kind::Int, t, |t| self.int_direct(t), follow_int)
    }

    fn ints(&self, t: &Tag) -> R<Vec<Int>> {
        self.holders(Kind::Int, t, |t| self.int_direct(t), follow_int)
    }

    pub fn float(&self, t: &Tag) -> R<Float> {
        self.holder(Kind::Float, t, |t| self.float_direct(t), follow_float)
    }

    fn floats(&self, t: &Tag) -> R<Vec<Float>> {
        self.holders(Kind::Float, t, |t| self.float_direct(t), follow_float)
    }

    /// 旧写法 `{min, max}` 没有种类，是 `uniform`。
    fn number_kind(&self, c: &Compound) -> R<String> {
        if self.old && !c.contains_key("type") && c.contains_key("min") { Ok("uniform".into()) } else { self.kind(c, "type") }
    }

    fn two_ints(&self, c: &Compound, a: &str, b: &str) -> R<(Int, Int)> {
        Ok((self.int(need(c, a)?)?, self.int(need(c, b)?)?))
    }

    fn two_floats(&self, c: &Compound, a: &str, b: &str) -> R<(Float, Float)> {
        Ok((self.float(need(c, a)?)?, self.float(need(c, b)?)?))
    }

    pub fn int_direct(&self, t: &Tag) -> R<Int> {
        if t.as_f64().is_some() {
            let v = int(t)?;
            return Ok(Arc::new(move |_| Ok(v)));
        }
        let c = map(t)?;
        let kind = self.number_kind(c)?;
        if let Some(f) = shared!(self, kind.as_str(), c, int, ints, Ok(0)) {
            return Ok(f);
        }
        let two = |f: fn(i32, i32) -> Calc<i32>| -> R<Int> {
            let (a, b) = self.two_ints(c, "left", "right")?;
            Ok(Arc::new(move |e| {
                let a = a(e)?;
                f(a, b(e)?)
            }))
        };
        let one = |f: fn(i32) -> Calc<i32>| -> R<Int> {
            let a = self.int(need(c, "input")?)?;
            Ok(Arc::new(move |e| f(a(e)?)))
        };
        // 先全部算出来，再合成一个
        let many = |f: fn(&[i32]) -> Calc<i32>| -> R<Int> {
            let l = self.ints(need(c, "inputs")?)?;
            Ok(Arc::new(move |e| f(&l.iter().map(|x| x(e)).collect::<Calc<Vec<_>>>()?)))
        };
        Ok(match kind.as_str() {
            "constant" => {
                let v = int(need(c, "value")?)?;
                Arc::new(move |_| Ok(v))
            }
            "abs" => one(|v| v.checked_abs().ok_or(Bad))?,
            "negate" => one(|v| v.checked_neg().ok_or(Bad))?,
            "sub" => two(|a, b| a.checked_sub(b).ok_or(Bad))?,
            "mod" => two(|a, b| if b == 0 { Err(Bad) } else { Ok(a.wrapping_rem(b)) })?,
            "div" => two(|a, b| if b == 0 { Err(Bad) } else { Ok(a.wrapping_div(b)) })?,
            "floor_mod" => two(|a, b| {
                if b == 0 {
                    return Err(Bad);
                }
                let m = a.wrapping_rem(b);
                Ok(if m != 0 && (m ^ b) < 0 { m + b } else { m })
            })?,
            "floor_div" => two(|a, b| {
                if b == 0 {
                    return Err(Bad);
                }
                let (a, b) = (a as i64, b as i64);
                long(a / b - (a % b != 0 && (a < 0) != (b < 0)) as i64)
            })?,
            "avg" => many(|l| if l.is_empty() { Err(Bad) } else { long(l.iter().map(|v| *v as i64).sum::<i64>() / l.len() as i64) })?,
            "add" => many(|l| long(l.iter().map(|v| *v as i64).sum()))?,
            "mul" => many(|l| long(l.iter().fold(1i64, |a, v| a.wrapping_mul(*v as i64))))?,
            "max" => many(|l| Ok(l.iter().copied().max().unwrap_or(i32::MIN)))?,
            "min" => many(|l| Ok(l.iter().copied().min().unwrap_or(i32::MAX)))?,
            "pow" => {
                let (a, b) = self.two_ints(c, "base", "exponent")?;
                Arc::new(move |e| {
                    let (a, b) = (a(e)?, b(e)?);
                    if a == 0 && b == 0 { Err(Bad) } else { a.checked_pow(u32::try_from(b).map_err(|_| Bad)?).ok_or(Bad) }
                })
            }
            "from_float" => {
                let f = self.float(need(c, "input")?)?;
                Arc::new(move |e| {
                    let v = f(e)?;
                    if v.is_finite() { long(v as i64) } else { Err(Bad) }
                })
            }
            "binomial" => {
                let (n, p) = (self.int(need(c, "n")?)?, self.float(need(c, "p")?)?);
                Arc::new(move |e| {
                    let n = n(e)?;
                    let p = p(e)?;
                    if !p.is_finite() {
                        return Err(Bad);
                    }
                    Ok((0..n).filter(|_| e.rng.next_float() < p).count() as i32)
                })
            }
            "uniform" => {
                let (min, max) = self.two_ints(c, "min", "max")?;
                Arc::new(move |e| {
                    let min = min(e)?;
                    let max = max(e)?;
                    Ok(e.between(min, max))
                })
            }
            "score" => {
                let who = self.score_name(need(c, "target")?)?;
                let objective = string(need(c, "score")?)?;
                let other = opt(c, "fallback", |t| self.int(t))?;
                Arc::new(move |e| match who(e).and_then(|n| e.c.cmds.scoreboard.get(&n, &objective)) {
                    Some(v) => Ok(v),
                    None => other.as_ref().map_or(Ok(0), |f| f(e)),
                })
            }
            "storage" => {
                let (at, path) = stored(c)?;
                let other = opt(c, "fallback", |t| self.int(t))?;
                Arc::new(move |e| match e.stored(&at, &path) {
                    // `Number.intValue`：小数向零截断，长整数取低 32 位
                    Some(Tag::Float(v)) => Ok(v as i32),
                    Some(Tag::Double(v)) => Ok(v as i32),
                    Some(t) => Ok(t.as_i64() as i32),
                    None => other.as_ref().map_or(Ok(0), |f| f(e)),
                })
            }
            // 引擎没有环境属性，当 0（design.md D6）
            "environment_attribute" => {
                id(need(c, "attribute")?)?;
                Arc::new(|_| Err(Bad))
            }
            k => return unknown("context_int_provider_type", k),
        })
    }

    pub fn float_direct(&self, t: &Tag) -> R<Float> {
        if t.as_f64().is_some() {
            let v = float(t)?;
            return Ok(Arc::new(move |_| Ok(v)));
        }
        let c = map(t)?;
        let kind = self.number_kind(c)?;
        if let Some(f) = shared!(self, kind.as_str(), c, float, floats, Ok(0.0)) {
            return Ok(f);
        }
        let two = |f: fn(f32, f32) -> f32| -> R<Float> {
            let (a, b) = self.two_floats(c, "left", "right")?;
            Ok(Arc::new(move |e| {
                let a = a(e)?;
                Ok(f(a, b(e)?))
            }))
        };
        let one = |f: fn(f32) -> f32| -> R<Float> {
            let a = self.float(need(c, "input")?)?;
            Ok(Arc::new(move |e| Ok(f(a(e)?))))
        };
        let many = |f: fn(&[f32]) -> f32| -> R<Float> {
            let l = self.floats(need(c, "inputs")?)?;
            Ok(Arc::new(move |e| Ok(f(&l.iter().map(|x| x(e)).collect::<Calc<Vec<_>>>()?))))
        };
        // `max`、`min` 照 Java：有一个 NaN 就是 NaN
        Ok(match kind.as_str() {
            "constant" => {
                let v = float(need(c, "value")?)?;
                Arc::new(move |_| Ok(v))
            }
            "abs" => one(f32::abs)?,
            "negate" => one(|v| -v)?,
            "ceil" => one(|v| v.ceil() as i32 as f32)?,
            "floor" => one(|v| v.floor() as i32 as f32)?,
            "round" => one(|v| (v + 0.5).floor() as i32 as f32)?,
            "truncate" => one(f32::trunc)?,
            "sqrt" => one(f32::sqrt)?,
            "sin" => one(|v| sine(v, 0.0))?,
            "cos" => one(|v| sine(v, 16384.0))?,
            "sub" => two(|a, b| a - b)?,
            "div" => two(|a, b| a / b)?,
            // 先算右边；右边是 0 时左边不算
            "mod" => {
                let (a, b) = self.two_floats(c, "left", "right")?;
                Arc::new(move |e| {
                    let b = b(e)?;
                    if b == 0.0 { Ok(f32::NAN) } else { Ok(a(e)? % b) }
                })
            }
            "avg" => many(|l| l.iter().sum::<f32>() / l.len() as f32)?,
            "add" => many(|l| l.iter().sum())?,
            "mul" => many(|l| l.iter().product())?,
            "length" => many(|l| l.iter().map(|v| v * v).sum::<f32>().sqrt())?,
            "max" => many(|l| if l.iter().any(|v| v.is_nan()) { f32::NAN } else { l.iter().copied().fold(f32::NEG_INFINITY, f32::max) })?,
            "min" => many(|l| if l.iter().any(|v| v.is_nan()) { f32::NAN } else { l.iter().copied().fold(f32::INFINITY, f32::min) })?,
            "pow" => {
                let (a, b) = self.two_floats(c, "base", "exponent")?;
                Arc::new(move |e| {
                    let (a, b) = (a(e)?, b(e)?);
                    Ok(if a == 0.0 && b == 0.0 { f32::NAN } else { (a as f64).powf(b as f64) as f32 })
                })
            }
            "from_int" => {
                let f = self.int(need(c, "input")?)?;
                Arc::new(move |e| Ok(f(e)? as f32))
            }
            "uniform" => {
                let (min, max) = self.two_floats(c, "min", "max")?;
                Arc::new(move |e| {
                    let min = min(e)?;
                    let max = max(e)?;
                    Ok(if min >= max { min } else { e.rng.next_float() * (max - min) + min })
                })
            }
            "enchantment_level" => {
                let f = self.leveled(need(c, "amount")?)?;
                Arc::new(move |e| Ok(f(e.p.level)))
            }
            "storage" => {
                let (at, path) = stored(c)?;
                let other = opt(c, "fallback", |t| self.float(t))?;
                Arc::new(move |e| match e.stored(&at, &path).and_then(|t| t.as_f64()) {
                    Some(v) => Ok(v as f32),
                    None => other.as_ref().map_or(Ok(0.0), |f| f(e)),
                })
            }
            "environment_attribute" => {
                id(need(c, "attribute")?)?;
                Arc::new(|_| Err(Bad))
            }
            k => return unknown("context_float_provider_type", k),
        })
    }

    /// `IntRangePredicate`：一个数是正好相等，`{min, max}` 是两头都算。
    pub fn in_ints(&self, t: &Tag) -> R<InInts> {
        if let Some((min, max)) = self.limits(t, |t| self.int(t))? {
            return Ok(Arc::new(move |e, v| min.as_ref().is_none_or(|f| v >= e.int(f)) && max.as_ref().is_none_or(|f| v <= e.int(f))));
        }
        let f = self.int(t)?;
        Ok(Arc::new(move |e, v| e.int(&f) == v))
    }

    pub fn in_floats(&self, t: &Tag) -> R<InFloats> {
        if let Some((min, max)) = self.limits(t, |t| self.float(t))? {
            return Ok(Arc::new(move |e, v| min.as_ref().is_none_or(|f| v >= e.float(f)) && max.as_ref().is_none_or(|f| v <= e.float(f))));
        }
        let f = self.float(t)?;
        Ok(Arc::new(move |e, v| e.float(&f) == v))
    }

    /// 没写种类的 `{min, max}`。
    fn limits<T>(&self, t: &Tag, read: impl Fn(&Tag) -> R<T>) -> R<Option<(Option<T>, Option<T>)>> {
        match t {
            Tag::Compound(c) if !c.contains_key("type") => Ok(Some((opt(c, "min", &read)?, opt(c, "max", &read)?))),
            _ => Ok(None),
        }
    }

    /// `IntLimit.clamp`
    pub fn limit(&self, t: &Tag) -> R<Arc<dyn Fn(&mut Env, i32) -> i32 + Send + Sync>> {
        let (min, max) = match self.limits(t, |t| self.int(t))? {
            Some(l) => l,
            None if !self.old => return Err(format!("Not a map: {t}")),
            // 旧写法只写一个数：两头都是它
            None => {
                let f = self.int(t)?;
                (Some(f.clone()), Some(f))
            }
        };
        Ok(Arc::new(move |e, v| {
            let min = min.as_ref().map(|f| e.int(f));
            let max = max.as_ref().map(|f| e.int(f));
            let v = min.map_or(v, |m| v.max(m));
            max.map_or(v, |m| v.min(m))
        }))
    }
}

fn follow_int(id: String) -> Int {
    Arc::new(move |e| {
        e.follow(Kind::Int, &id, Err(Bad), |e, m| match m {
            Made::Int(f) => f(e),
            _ => Err(Bad),
        })
    })
}

fn follow_float(id: String) -> Float {
    Arc::new(move |e| {
        e.follow(Kind::Float, &id, Err(Bad), |e, m| match m {
            Made::Float(f) => f(e),
            _ => Err(Bad),
        })
    })
}

/// `StoredNumberAccess`
fn stored(c: &Compound) -> R<(String, NbtPath)> {
    let path = string(need(c, "path")?)?;
    Ok((id(need(c, "storage")?)?, NbtPath::parse(&path).map_err(|_| format!("Invalid path: {path}"))?))
}
