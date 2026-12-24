//! 取数器：`IntProvider`、`HeightProvider`、`VerticalAnchor`、`WeightedList`。
//! 算术用回绕：数来自数据包，溢出时不 panic。

use crate::json::*;
use crate::random::LegacyRandom;
use serde_json::Value;

/// 按权重挑（`WeightedList`），不空，权重和是正数。
#[derive(Clone, Debug)]
pub struct WeightedList<T> {
    items: Vec<(T, i32)>,
    total: i32,
}

impl<T> WeightedList<T> {
    pub fn parse(v: &Value, name: &str, mut item: impl FnMut(&Value) -> R<T>) -> R<WeightedList<T>> {
        let items = list(v, name)?.iter().map(|e| Ok((item(field(e, "data")?)?, int_in(e, "weight", 0, i32::MAX)?))).collect::<R<Vec<_>>>()?;
        let total = items.iter().try_fold(0i32, |a, (_, w)| a.checked_add(*w)).filter(|t| *t > 0).ok_or_else(|| format!("{name} 的权重和不对"))?;
        Ok(WeightedList { items, total })
    }
    pub fn pick(&self, random: &mut LegacyRandom) -> &T {
        let mut n = random.next_int_bound(self.total);
        for (item, weight) in &self.items {
            n -= weight;
            if n < 0 {
                return item;
            }
        }
        &self.items[self.items.len() - 1].0
    }
}

#[derive(Clone, Debug)]
pub enum IntProvider {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
    Clamped(Box<IntProvider>, i32, i32),
    WeightedList(WeightedList<IntProvider>),
    ClampedNormal { mean: f32, deviation: f32, min: i32, max: i32 },
    Trapezoid { min: i32, max: i32, plateau: i32 },
}

impl IntProvider {
    pub fn parse(v: &Value) -> R<IntProvider> {
        if v.is_number() {
            return Ok(IntProvider::Constant(int(v)?));
        }
        let range = |a: &str, b: &str| {
            let (min, max) = (int(field(v, a)?)?, int(field(v, b)?)?);
            if max < min { Err(format!("上限 {max} 比下限 {min} 小")) } else { Ok((min, max)) }
        };
        let inclusive = || range("min_inclusive", "max_inclusive");
        Ok(match kind(v, "type")?.as_str() {
            "constant" => IntProvider::Constant(int(field(v, "value")?)?),
            "uniform" => inclusive().map(|(a, b)| IntProvider::Uniform(a, b))?,
            "biased_to_bottom" => inclusive().map(|(a, b)| IntProvider::BiasedToBottom(a, b))?,
            "very_biased_to_bottom" => inclusive().map(|(a, b)| IntProvider::VeryBiasedToBottom(a, b))?,
            "clamped" => {
                let (min, max) = inclusive()?;
                IntProvider::Clamped(Box::new(IntProvider::parse(field(v, "source")?)?), min, max)
            }
            "weighted_list" => IntProvider::WeightedList(WeightedList::parse(v, "distribution", IntProvider::parse)?),
            "clamped_normal" => {
                let (min, max) = inclusive()?;
                IntProvider::ClampedNormal { mean: float(field(v, "mean")?)?, deviation: float(field(v, "deviation")?)?, min, max }
            }
            "trapezoid" => {
                let (min, max) = range("min", "max")?;
                let plateau = int(field(v, "plateau")?)?;
                if plateau > max.wrapping_sub(min) {
                    return Err(format!("plateau 是 {plateau}，比整个范围还大"));
                }
                IntProvider::Trapezoid { min, max, plateau }
            }
            other => return Err(format!("不认识的取数器 {other}")),
        })
    }

    pub fn min(&self) -> i32 {
        match self {
            IntProvider::Constant(v) => *v,
            IntProvider::Uniform(a, _) | IntProvider::BiasedToBottom(a, _) | IntProvider::VeryBiasedToBottom(a, _) => *a,
            IntProvider::Clamped(s, a, _) => s.min().max(*a),
            IntProvider::WeightedList(l) => l.items.iter().map(|(p, _)| p.min()).min().unwrap_or(0),
            IntProvider::ClampedNormal { min, .. } | IntProvider::Trapezoid { min, .. } => *min,
        }
    }
    pub fn max(&self) -> i32 {
        match self {
            IntProvider::Constant(v) => *v,
            IntProvider::Uniform(_, b) | IntProvider::BiasedToBottom(_, b) | IntProvider::VeryBiasedToBottom(_, b) => *b,
            IntProvider::Clamped(s, _, b) => s.max().min(*b),
            IntProvider::WeightedList(l) => l.items.iter().map(|(p, _)| p.max()).max().unwrap_or(0),
            IntProvider::ClampedNormal { max, .. } | IntProvider::Trapezoid { max, .. } => *max,
        }
    }

    pub fn sample(&self, r: &mut LegacyRandom) -> i32 {
        match self {
            IntProvider::Constant(v) => *v,
            IntProvider::Uniform(a, b) => r.next_between(*a, *b),
            IntProvider::BiasedToBottom(a, b) => {
                let n = r.next_int_bound(b.wrapping_sub(*a).wrapping_add(1));
                a.wrapping_add(r.next_int_bound(n + 1))
            }
            IntProvider::VeryBiasedToBottom(a, b) => {
                let n = r.next_int_bound(b.wrapping_sub(*a).wrapping_add(1));
                let n = r.next_int_bound(n + 1);
                a.wrapping_add(r.next_int_bound(n + 1))
            }
            IntProvider::Clamped(s, a, b) => s.sample(r).clamp(*a, *b),
            IntProvider::WeightedList(l) => l.pick(r).sample(r),
            IntProvider::ClampedNormal { mean, deviation, min, max } => {
                let v = mean + r.next_gaussian() as f32 * deviation;
                // Mth.clamp：先比下限
                (if v < *min as f32 { *min as f32 } else { v.min(*max as f32) }) as i32
            }
            IntProvider::Trapezoid { min, max, plateau } => {
                if *plateau == 0 && *max == min.wrapping_neg() {
                    return r.next_int_bound(max.wrapping_add(1)) - r.next_int_bound(max.wrapping_add(1));
                }
                trapezoid(*min, *max, *plateau, r)
            }
        }
    }
}

fn trapezoid(min: i32, max: i32, plateau: i32, r: &mut LegacyRandom) -> i32 {
    let range = max.wrapping_sub(min);
    if plateau >= range {
        return r.next_between(min, max);
    }
    let start = range.wrapping_sub(plateau) / 2;
    let end = range.wrapping_sub(start);
    let a = r.next_between(0, end);
    min.wrapping_add(a).wrapping_add(r.next_between(0, start))
}

/// 高度从哪算起（`WorldGenerationContext`）。
#[derive(Clone, Copy, Debug)]
pub struct WorldGenerationContext {
    pub min_y: i32,
    pub depth: i32,
    pub sea_level: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VerticalAnchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
    RelativeToSeaLevel(i32),
}

impl VerticalAnchor {
    /// 四个键恰好写了一个。
    fn parse(v: &Value) -> R<VerticalAnchor> {
        let kinds: [(&str, fn(i32) -> VerticalAnchor); 4] = [
            ("absolute", VerticalAnchor::Absolute),
            ("above_bottom", VerticalAnchor::AboveBottom),
            ("below_top", VerticalAnchor::BelowTop),
            ("relative_to_sea_level", VerticalAnchor::RelativeToSeaLevel),
        ];
        let found: Vec<_> = kinds.iter().filter(|(k, _)| v.get(k).is_some()).collect();
        match found[..] {
            [(k, make)] => Ok(make(int_in(v, k, MIN_Y, MAX_Y)?)),
            _ => Err(format!("{v} 不是高度")),
        }
    }
    fn resolve(self, c: WorldGenerationContext) -> i32 {
        match self {
            VerticalAnchor::Absolute(y) => y,
            VerticalAnchor::AboveBottom(o) => c.min_y + o,
            VerticalAnchor::BelowTop(o) => c.depth - 1 + c.min_y - o,
            VerticalAnchor::RelativeToSeaLevel(o) => c.sea_level + o,
        }
    }
}

#[derive(Clone, Debug)]
pub enum HeightProvider {
    Constant(VerticalAnchor),
    Uniform(VerticalAnchor, VerticalAnchor),
    BiasedToBottom(VerticalAnchor, VerticalAnchor, i32),
    VeryBiasedToBottom(VerticalAnchor, VerticalAnchor, i32),
    Trapezoid(VerticalAnchor, VerticalAnchor, i32),
    WeightedList(WeightedList<HeightProvider>),
}

impl HeightProvider {
    pub fn parse(v: &Value) -> R<HeightProvider> {
        if let Ok(a) = VerticalAnchor::parse(v) {
            return Ok(HeightProvider::Constant(a));
        }
        let range = || Ok::<_, String>((VerticalAnchor::parse(field(v, "min_inclusive")?)?, VerticalAnchor::parse(field(v, "max_inclusive")?)?));
        let inner = || if opt(v, "inner").is_some() { int_in(v, "inner", 1, i32::MAX) } else { Ok(1) };
        Ok(match kind(v, "type")?.as_str() {
            "constant" => HeightProvider::Constant(VerticalAnchor::parse(field(v, "value")?)?),
            "uniform" => range().map(|(a, b)| HeightProvider::Uniform(a, b))?,
            "biased_to_bottom" => {
                let (a, b) = range()?;
                HeightProvider::BiasedToBottom(a, b, inner()?)
            }
            "very_biased_to_bottom" => {
                let (a, b) = range()?;
                HeightProvider::VeryBiasedToBottom(a, b, inner()?)
            }
            "trapezoid" => {
                let (a, b) = range()?;
                HeightProvider::Trapezoid(a, b, int_or(v, "plateau", 0)?)
            }
            "weighted_list" => HeightProvider::WeightedList(WeightedList::parse(v, "distribution", HeightProvider::parse)?),
            other => return Err(format!("不认识的高度取数器 {other}")),
        })
    }

    pub fn sample(&self, r: &mut LegacyRandom, c: WorldGenerationContext) -> i32 {
        // Mth.nextInt：范围反了时取下限，不取随机数
        let next = |r: &mut LegacyRandom, min: i32, max: i32| if min >= max { min } else { r.next_between(min, max) };
        match self {
            HeightProvider::Constant(a) => a.resolve(c),
            HeightProvider::Uniform(a, b) => {
                let (min, max) = (a.resolve(c), b.resolve(c));
                if min > max { min } else { r.next_between(min, max) }
            }
            HeightProvider::BiasedToBottom(a, b, inner) => {
                let (min, max) = (a.resolve(c), b.resolve(c));
                let n = (max - min).wrapping_sub(*inner).wrapping_add(1);
                if n <= 0 {
                    return min;
                }
                let limit = r.next_int_bound(n);
                r.next_int_bound(limit + inner) + min
            }
            HeightProvider::VeryBiasedToBottom(a, b, inner) => {
                let (min, max) = (a.resolve(c), b.resolve(c));
                if (max - min).wrapping_sub(*inner).wrapping_add(1) <= 0 {
                    return min;
                }
                let upper = next(r, min + inner, max);
                let biased = next(r, min, upper - 1);
                next(r, min, biased - 1 + inner)
            }
            HeightProvider::Trapezoid(a, b, plateau) => {
                let (min, max) = (a.resolve(c), b.resolve(c));
                if min > max { min } else { trapezoid(min, max, *plateau, r) }
            }
            HeightProvider::WeightedList(l) => l.pick(r).sample(r, c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每种取数器连取 60 次，再看随机数用掉了几个（tools/结构导出/Dump.java randoms()）。
    #[test]
    fn matches_vanilla_providers() {
        let text = include_str!("../tests/data/providers.txt");
        let mut seen = 0;
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let json: Value = serde_json::from_str(f[1]).unwrap();
            let mut r = LegacyRandom::new(99);
            let mut sample: Box<dyn FnMut(&mut LegacyRandom) -> i32> = if f[0] == "int" {
                let p = IntProvider::parse(&json).unwrap();
                Box::new(move |r| {
                    let v = p.sample(r);
                    assert!((p.min()..=p.max()).contains(&v));
                    v
                })
            } else {
                let c = if f[0] == "flat" { (0, -63) } else { (-64, 63) };
                let p = HeightProvider::parse(&json).unwrap();
                Box::new(move |r| p.sample(r, WorldGenerationContext { min_y: c.0, depth: 384, sea_level: c.1 }))
            };
            let got: Vec<String> = (0..60).map(|_| sample(&mut r).to_string()).collect();
            assert_eq!(got.join(" "), f[2], "{line}");
            assert_eq!(r.next_long().to_string(), f[3], "{line}");
            seen += 1;
        }
        assert_eq!(seen, 9 + 2 * 11);
    }

    /// 能通过解析、但范围大得溢出的，原版取数时抛异常；数据包是玩家放的，这里不能崩。
    #[test]
    fn overflowing_ranges_do_not_panic() {
        let (min, max) = (i32::MIN, i32::MAX);
        for kind in ["uniform", "biased_to_bottom", "very_biased_to_bottom"] {
            let json = format!(r#"{{"type":"{kind}","min_inclusive":{min},"max_inclusive":{max}}}"#);
            IntProvider::parse(&serde_json::from_str(&json).unwrap()).unwrap().sample(&mut LegacyRandom::new(1));
        }
        for (a, b, plateau) in [(-5, 5, min), (min, max, -1), (min + 1, max, min)] {
            let json = format!(r#"{{"type":"trapezoid","min":{a},"max":{b},"plateau":{plateau}}}"#);
            IntProvider::parse(&serde_json::from_str(&json).unwrap()).unwrap().sample(&mut LegacyRandom::new(1));
        }
        for json in [
            format!(r#"{{"type":"trapezoid","min_inclusive":{{"absolute":0}},"max_inclusive":{{"absolute":9}},"plateau":{min}}}"#),
            format!(r#"{{"type":"biased_to_bottom","min_inclusive":{{"absolute":0}},"max_inclusive":{{"absolute":9}},"inner":{max}}}"#),
            format!(r#"{{"type":"very_biased_to_bottom","min_inclusive":{{"absolute":0}},"max_inclusive":{{"absolute":9}},"inner":{max}}}"#),
        ] {
            let c = WorldGenerationContext { min_y: -64, depth: 384, sea_level: 63 };
            HeightProvider::parse(&serde_json::from_str(&json).unwrap()).unwrap().sample(&mut LegacyRandom::new(1), c);
        }
    }

    #[test]
    fn bad_providers_are_errors() {
        for bad in [
            r#"{"type":"uniform","min_inclusive":5,"max_inclusive":1}"#,
            r#"{"type":"weighted_list","distribution":[]}"#,
            r#"{"type":"weighted_list","distribution":[{"data":1,"weight":2147483647},{"data":1,"weight":1}]}"#,
            r#"{"type":"x:y"}"#,
            r#""a""#,
        ] {
            assert!(IntProvider::parse(&serde_json::from_str(bad).unwrap()).is_err(), "{bad}");
        }
        for bad in [r#"{"absolute":9999}"#, r#"{"absolute":1,"below_top":2}"#, r#"{"type":"uniform","min_inclusive":{"absolute":1}}"#, "3"] {
            assert!(HeightProvider::parse(&serde_json::from_str(bad).unwrap()).is_err(), "{bad}");
        }
    }
}
