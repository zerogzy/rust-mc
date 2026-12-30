// 照抄原版 26.3 net/minecraft/util/valueproviders/*.java、net/minecraft/world/level/levelgen/heightproviders/*.java、
// net/minecraft/world/level/levelgen/VerticalAnchor.java、net/minecraft/util/random/WeightedList.java
// 改动：每一族合成一个枚举。

use serde_json::Value;

use super::json::Node;
use super::random::WorldgenRandom;
use crate::Error;

/// 带权重的一张表。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Weighted<T> {
    entries: Vec<(T, i32)>,
    total: i32,
}

impl<T> Weighted<T> {
    /// `[{"data": …, "weight": …}]`。
    pub fn parse<'a>(node: Node<'a>, mut data: impl FnMut(Node<'a>) -> Result<T, Error>) -> Result<Self, Error> {
        let mut entries = Vec::new();
        for n in node.list()? {
            entries.push((data(n.field("data")?)?, n.field("weight")?.int_in(0, i32::MAX)?));
        }
        let total = entries.iter().try_fold(0i32, |t, e| t.checked_add(e.1)).ok_or_else(|| node.error("权重加起来太大"))?;
        if total == 0 {
            return Err(node.error("带权重的表是空的"));
        }
        Ok(Self { entries, total })
    }

    pub fn pick(&self, random: &mut WorldgenRandom) -> &T {
        let mut left = random.next_int_bounded(self.total);
        for (value, weight) in &self.entries {
            left -= weight;
            if left < 0 {
                return value;
            }
        }
        unreachable!("权重加起来等于总数")
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|e| &e.0)
    }
}

/// 整数提供器（`IntProvider`）。
#[derive(Clone, Debug, PartialEq)]
pub struct IntProvider(Int);

#[derive(Clone, Debug, PartialEq)]
enum Int {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
    Clamped(Box<IntProvider>, i32, i32),
    ClampedNormal { mean: f32, deviation: f32, min: i32, max: i32 },
    Trapezoid { min: i32, max: i32, plateau: i32 },
    Weighted(Weighted<IntProvider>),
}

impl IntProvider {
    pub(crate) fn constant(v: i32) -> Self {
        Self(Int::Constant(v))
    }

    /// `min` 到 `max` 均匀取，两头都含。
    pub fn uniform(min: i32, max: i32) -> Self {
        assert!(min <= max, "{min} 比 {max} 大");
        Self(Int::Uniform(min, max))
    }

    /// 读一份 JSON，取出来的数要在 `min` 到 `max` 之间（`IntProviders.codec`）。`path` 写在报错的开头。
    pub fn from_json(value: &Value, path: &str, min: i32, max: i32) -> Result<Self, Error> {
        Self::parse_in(Node { value, path }, min, max)
    }

    pub(crate) fn parse(node: Node) -> Result<Self, Error> {
        if node.value.is_number() {
            return Ok(Self::constant(node.int()?));
        }
        let range = |low: &str, high: &str| {
            let (min, max) = (node.field(low)?.int()?, node.field(high)?.int()?);
            if min > max { Err(node.error(format!("{low} 比 {high} 大"))) } else { Ok((min, max)) }
        };
        let inclusive = || range("min_inclusive", "max_inclusive");
        Ok(Self(match node.kind()? {
            "constant" => Int::Constant(node.field("value")?.int()?),
            "uniform" => inclusive().map(|(a, b)| Int::Uniform(a, b))?,
            "biased_to_bottom" => inclusive().map(|(a, b)| Int::BiasedToBottom(a, b))?,
            "very_biased_to_bottom" => inclusive().map(|(a, b)| Int::VeryBiasedToBottom(a, b))?,
            "clamped" => {
                let (min, max) = inclusive()?;
                Int::Clamped(Box::new(Self::parse(node.field("source")?)?), min, max)
            }
            "clamped_normal" => {
                let (min, max) = inclusive()?;
                Int::ClampedNormal { mean: node.field("mean")?.float()?, deviation: node.field("deviation")?.float()?, min, max }
            }
            "trapezoid" => {
                let ((min, max), plateau) = (range("min", "max")?, node.field("plateau")?.int()?);
                // 差得超出 i32 的也不收，原版绕回负数以后一样报错
                if max.checked_sub(min).is_none_or(|range| plateau > range) {
                    return Err(node.error("plateau 比整个范围还宽"));
                }
                Int::Trapezoid { min, max, plateau }
            }
            "weighted_list" => Int::Weighted(Weighted::parse(node.field("distribution")?, Self::parse)?),
            _ => return Err(node.unknown("整数提供器")),
        }))
    }

    /// 解析并检查取值范围。
    pub(crate) fn parse_in(node: Node, min: i32, max: i32) -> Result<Self, Error> {
        let p = Self::parse(node)?;
        if p.min() < min || p.max() > max { Err(node.error(format!("取值要在 {min} 到 {max} 之间"))) } else { Ok(p) }
    }

    pub(crate) fn min(&self) -> i32 {
        match &self.0 {
            Int::Constant(v) => *v,
            Int::Uniform(min, _) | Int::BiasedToBottom(min, _) | Int::VeryBiasedToBottom(min, _) => *min,
            Int::ClampedNormal { min, .. } | Int::Trapezoid { min, .. } => *min,
            Int::Clamped(source, min, _) => source.min().max(*min),
            Int::Weighted(list) => list.values().map(Self::min).min().unwrap(),
        }
    }

    pub(crate) fn max(&self) -> i32 {
        match &self.0 {
            Int::Constant(v) => *v,
            Int::Uniform(_, max) | Int::BiasedToBottom(_, max) | Int::VeryBiasedToBottom(_, max) => *max,
            Int::ClampedNormal { max, .. } | Int::Trapezoid { max, .. } => *max,
            Int::Clamped(source, _, max) => source.max().min(*max),
            Int::Weighted(list) => list.values().map(Self::max).max().unwrap(),
        }
    }

    pub fn sample(&self, random: &mut WorldgenRandom) -> i32 {
        match &self.0 {
            Int::Constant(v) => *v,
            Int::Uniform(min, max) => random.between_inclusive(*min, *max),
            Int::BiasedToBottom(min, max) => {
                let n = random.next_int_bounded(max - min + 1);
                min + random.next_int_bounded(n + 1)
            }
            Int::VeryBiasedToBottom(min, max) => {
                let n = random.next_int_bounded(max - min + 1);
                let n = random.next_int_bounded(n + 1);
                min + random.next_int_bounded(n + 1)
            }
            Int::Clamped(source, min, max) => source.sample(random).max(*min).min(*max),
            Int::ClampedNormal { mean, deviation, min, max } => {
                let v = mean + random.next_gaussian() as f32 * deviation;
                crate::mth::clamp(v, *min as f32, *max as f32) as i32
            }
            Int::Trapezoid { min, max, plateau: 0 } if *max == -min => random.next_int_bounded(max + 1) - random.next_int_bounded(max + 1),
            Int::Trapezoid { min, max, plateau } => trapezoid(random, *min, *max, *plateau),
            Int::Weighted(list) => list.pick(random).sample(random),
        }
    }
}

fn trapezoid(random: &mut WorldgenRandom, min: i32, max: i32, plateau: i32) -> i32 {
    let range = max - min;
    if plateau >= range {
        return random.between_inclusive(min, max);
    }
    let start = (range - plateau) / 2;
    min + random.between_inclusive(0, range - start) + random.between_inclusive(0, start)
}

/// 高度的参照：世界的最低处、高度和海平面。
#[derive(Clone, Copy, Debug)]
pub struct HeightContext {
    pub min_y: i32,
    pub height: i32,
    pub sea_level: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum VerticalAnchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
    RelativeToSeaLevel(i32),
}

impl VerticalAnchor {
    pub fn parse(node: Node) -> Result<Self, Error> {
        type Make = fn(i32) -> VerticalAnchor;
        let kinds: [(&str, Make); 4] = [
            ("absolute", Self::Absolute),
            ("above_bottom", Self::AboveBottom),
            ("below_top", Self::BelowTop),
            ("relative_to_sea_level", Self::RelativeToSeaLevel),
        ];
        let found = kinds.iter().find_map(|(name, make)| Some((node.get(name)?, make)));
        let (value, make) = found.ok_or_else(|| node.wrong("高度（absolute、above_bottom、below_top、relative_to_sea_level）"))?;
        Ok(make(value.int()?))
    }

    pub fn resolve(self, c: HeightContext) -> i32 {
        match self {
            Self::Absolute(y) => y,
            Self::AboveBottom(d) => c.min_y + d,
            Self::BelowTop(d) => c.height - 1 + c.min_y - d,
            Self::RelativeToSeaLevel(d) => c.sea_level + d,
        }
    }
}

/// 高度提供器（`HeightProvider`）。
#[derive(Debug)]
pub struct HeightProvider(Height);

#[derive(Debug)]
enum Height {
    Constant(VerticalAnchor),
    Uniform(VerticalAnchor, VerticalAnchor),
    BiasedToBottom(VerticalAnchor, VerticalAnchor, i32),
    VeryBiasedToBottom(VerticalAnchor, VerticalAnchor, i32),
    Trapezoid(VerticalAnchor, VerticalAnchor, i32),
    Weighted(Weighted<HeightProvider>),
}

impl HeightProvider {
    pub(crate) fn parse(node: Node) -> Result<Self, Error> {
        if node.get("type").is_none() {
            return Ok(Self(Height::Constant(VerticalAnchor::parse(node)?)));
        }
        let anchor = |name: &str| VerticalAnchor::parse(node.field(name)?);
        let ends = || Ok::<_, Error>((anchor("min_inclusive")?, anchor("max_inclusive")?));
        let inner = || node.get("inner").map_or(Ok(1), |n| n.int_in(1, i32::MAX));
        Ok(Self(match node.kind()? {
            "constant" => Height::Constant(anchor("value")?),
            "uniform" => ends().map(|(a, b)| Height::Uniform(a, b))?,
            "biased_to_bottom" => Height::BiasedToBottom(ends()?.0, ends()?.1, inner()?),
            "very_biased_to_bottom" => Height::VeryBiasedToBottom(ends()?.0, ends()?.1, inner()?),
            "trapezoid" => Height::Trapezoid(ends()?.0, ends()?.1, node.int_or("plateau", 0)?),
            "weighted_list" => Height::Weighted(Weighted::parse(node.field("distribution")?, Self::parse)?),
            _ => return Err(node.unknown("高度提供器")),
        }))
    }

    pub fn sample(&self, random: &mut WorldgenRandom, c: HeightContext) -> i32 {
        let ends = |a: &VerticalAnchor, b: &VerticalAnchor| (a.resolve(c), b.resolve(c));
        match &self.0 {
            Height::Constant(v) => v.resolve(c),
            Height::Uniform(a, b) => {
                let (min, max) = ends(a, b);
                if min > max { min } else { random.between_inclusive(min, max) }
            }
            Height::BiasedToBottom(a, b, inner) => {
                let (min, max) = ends(a, b);
                if max - min - inner < 0 {
                    return min;
                }
                let limit = random.next_int_bounded(max - min - inner + 1);
                random.next_int_bounded(limit + inner) + min
            }
            Height::VeryBiasedToBottom(a, b, inner) => {
                let (min, max) = ends(a, b);
                if max - min - inner < 0 {
                    return min;
                }
                let upper = random.between(min + inner, max);
                let upper = random.between(min, upper - 1);
                random.between(min, upper - 1 + inner)
            }
            Height::Trapezoid(a, b, plateau) => {
                let (min, max) = ends(a, b);
                if min > max { min } else { trapezoid(random, min, max, *plateau) }
            }
            Height::Weighted(list) => list.pick(random).sample(random, c),
        }
    }
}

/// 给测试和工具用：直接从一段 json 读。
impl std::str::FromStr for IntProvider {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self, Error> {
        Self::parse(Node { value: &parse_text(text)?, path: "整数提供器" })
    }
}

impl std::str::FromStr for HeightProvider {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self, Error> {
        Self::parse(Node { value: &parse_text(text)?, path: "高度提供器" })
    }
}

fn parse_text(text: &str) -> Result<Value, Error> {
    serde_json::from_str(text).map_err(|e| Error(format!("不是有效的 json：{e}")))
}
