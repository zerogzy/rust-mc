//! 地物、放置的 json（openspec 变更 mod-worldgen，design.md D1）。字段照原版 26.3 的 codec：
//! `levelgen/feature/{Feature,OreFeature,BlockReplacement}.java`、`levelgen/placement/*.java`、`levelgen/heightproviders/*.java`、
//! `levelgen/VerticalAnchor.java`、`util/valueproviders/*.java`、`levelgen/structure/templatesystem/*Test.java`。

use super::ore::{Ore, Rule};
use super::{Body, FeatureCodec, FeatureLookup, HIGH, HeightProvider, IntProvider, LOW, Modifier, Placed, SEA, Table};
use crate::blocks::Registry;
use super::BiomeRule;
use crate::climate::Band;
use crate::{BlockId, Identifier};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

type Res<T> = Result<T, String>;

/// 没写命名空间的补 `minecraft`。
fn full(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn field<'v>(v: &'v Value, k: &str) -> Res<&'v Value> {
    v.get(k).ok_or_else(|| format!("缺 {k}"))
}

fn int(v: &Value, k: &str) -> Res<i32> {
    as_int(field(v, k)?).ok_or_else(|| format!("{k} 不是整数"))
}

fn int_or(v: &Value, k: &str, d: i32) -> Res<i32> {
    if v.get(k).is_some() { int(v, k) } else { Ok(d) }
}

fn as_int(v: &Value) -> Option<i32> {
    v.as_i64().and_then(|n| i32::try_from(n).ok())
}

fn kind(v: &Value, k: &str) -> Res<String> {
    Ok(full(field(v, k)?.as_str().ok_or_else(|| format!("{k} 不是字符串"))?))
}

fn list<'v>(v: &'v Value, k: &str) -> Res<&'v Vec<Value>> {
    field(v, k)?.as_array().ok_or_else(|| format!("{k} 不是列表"))
}

/// 比例，0 到 1。
fn chance(v: &Value, k: &str) -> Res<f32> {
    let x = field(v, k)?.as_f64().ok_or_else(|| format!("{k} 不是数"))?;
    if (0.0..=1.0).contains(&x) { Ok(x as f32) } else { Err(format!("{k} 是 {x}，要在 0 到 1 之间")) }
}

impl FeatureLookup<'_> {
    /// `BlockState.CODEC`：方块名，或者 `{"id": 方块名, "properties": {属性: 值}}`。
    pub fn block_state(&self, v: &Value) -> Res<BlockId> {
        let id = match v {
            Value::String(s) => s.as_str(),
            _ => field(v, "id")?.as_str().ok_or("id 不是字符串")?,
        };
        let block = self.registry.find(id).ok_or_else(|| format!("方块 {id} 没有注册"))?;
        let mut state = block.base;
        for (k, x) in v.get("properties").and_then(|p| p.as_object()).into_iter().flatten() {
            let x = x.as_str().ok_or_else(|| format!("方块 {id} 的属性 {k} 不是字符串"))?;
            if !block.props.iter().any(|p| p.name == k && p.values.contains(&x)) {
                return Err(format!("方块 {id} 没有属性 {k}={x}"));
            }
            state = self.registry.with(state, k, x);
        }
        Ok(state)
    }

    fn block(&self, v: &Value, k: &str) -> Res<u16> {
        let id = field(v, k)?.as_str().ok_or_else(|| format!("{k} 不是字符串"))?;
        let b = self.registry.default_of(id).ok_or_else(|| format!("方块 {id} 没有注册"))?;
        Ok(self.registry.state(b).block)
    }

    fn rule(&self, v: &Value) -> Res<Rule> {
        let rules = || list(v, "rules")?.iter().map(|r| self.rule(r)).collect::<Res<Vec<_>>>();
        Ok(match kind(v, "predicate_type")?.as_str() {
            "minecraft:always_true" => Rule::Always,
            "minecraft:block_match" => Rule::Blocks(vec![self.block(v, "block")?]),
            "minecraft:tag_match" => {
                let tag = kind(v, "tag")?;
                let r = self.registry;
                // 没有这个标签时一个也不匹配（原版的空标签）
                Rule::Blocks((0..r.blocks.len()).filter(|&i| r.tag(r.blocks[i].base, &tag)).map(|i| i as u16).collect())
            }
            "minecraft:blockstate_match" => Rule::State(self.block_state(field(v, "block_state")?)?),
            "minecraft:height_match" => Rule::Height(int(v, "min_inclusive")?, int(v, "max_inclusive")?),
            "minecraft:random_block_match" => Rule::RandomBlock(self.block(v, "block")?, chance(v, "probability")?),
            "minecraft:all_of" => Rule::All(rules()?),
            "minecraft:any_of" => Rule::Any(rules()?),
            "minecraft:not" => Rule::Not(Box::new(self.rule(field(v, "rule")?)?)),
            t => return Err(format!("不认识的 predicate_type {t}")),
        })
    }

    fn ore(&self, v: &Value) -> Res<Ore> {
        let targets = list(v, "targets")?.iter().map(|t| Ok((self.rule(field(t, "target")?)?, self.block_state(field(t, "state")?)?))).collect::<Res<Vec<_>>>()?;
        let size = int(v, "size")?;
        if !(0..=64).contains(&size) {
            return Err(format!("size 是 {size}，要在 0 到 64 之间"));
        }
        Ok(Ore { targets, size, discard: chance(v, "discard_chance_on_air_exposure")? })
    }
}

fn int_provider(v: &Value) -> Res<IntProvider> {
    if let Some(n) = as_int(v) {
        return Ok(IntProvider::Constant(n));
    }
    let range = |a: &str, b: &str| {
        let (lo, hi) = (int(v, a)?, int(v, b)?);
        if lo <= hi && (hi as i64 - lo as i64) < i32::MAX as i64 { Ok((lo, hi)) } else { Err(format!("{a} {lo} 和 {b} {hi} 不对")) }
    };
    let within = || range("min_inclusive", "max_inclusive");
    Ok(match kind(v, "type")?.as_str() {
        "minecraft:constant" => IntProvider::Constant(int(v, "value")?),
        "minecraft:uniform" => within().map(|(a, b)| IntProvider::Uniform(a, b))?,
        "minecraft:biased_to_bottom" => within().map(|(a, b)| IntProvider::BiasedToBottom(a, b))?,
        "minecraft:very_biased_to_bottom" => within().map(|(a, b)| IntProvider::VeryBiasedToBottom(a, b))?,
        "minecraft:trapezoid" => {
            let (a, b) = range("min", "max")?;
            IntProvider::Trapezoid(a, b, int(v, "plateau")?)
        }
        "minecraft:clamped" => {
            let (a, b) = within()?;
            IntProvider::Clamped(Box::new(int_provider(field(v, "source")?)?), a, b)
        }
        t => return Err(format!("不认识的 IntProvider {t}")),
    })
}

impl IntProvider {
    /// 最小、最大可能的值。
    fn bounds(&self) -> (i32, i32) {
        match *self {
            Self::Constant(n) => (n, n),
            Self::Uniform(a, b) | Self::BiasedToBottom(a, b) | Self::VeryBiasedToBottom(a, b) | Self::Trapezoid(a, b, _) | Self::Clamped(_, a, b) => (a, b),
        }
    }
}

/// `VerticalAnchor`，换成原版主世界的 y。
fn anchor(v: &Value) -> Res<i32> {
    // `Codec.intRange(DimensionType.MIN_Y, DimensionType.MAX_Y)`
    let of = |k: &str| v.get(k).and_then(as_int).filter(|n| (-2032..=2031).contains(n));
    match (of("absolute"), of("above_bottom"), of("below_top"), of("relative_to_sea_level")) {
        (Some(y), ..) => Ok(y),
        (_, Some(n), ..) => Ok(LOW + n),
        (_, _, Some(n), _) => Ok(HIGH - n),
        (.., Some(n)) => Ok(SEA + n),
        _ => Err(format!("看不懂的高度 {v}")),
    }
}

fn height_provider(v: &Value) -> Res<HeightProvider> {
    // 没有 type 的是直接写锚点（`HeightProvider.CODEC` 的 either）
    if v.get("type").is_none() {
        return anchor(v).map(HeightProvider::Constant);
    }
    let t = kind(v, "type")?;
    if t == "minecraft:constant" {
        return anchor(field(v, "value")?).map(HeightProvider::Constant);
    }
    let make: fn(i32, i32, i32) -> HeightProvider = match t.as_str() {
        "minecraft:uniform" => |a, b, _| HeightProvider::Uniform(a, b),
        "minecraft:trapezoid" => HeightProvider::Trapezoid,
        "minecraft:biased_to_bottom" => HeightProvider::BiasedToBottom,
        "minecraft:very_biased_to_bottom" => HeightProvider::VeryBiasedToBottom,
        _ => return Err(format!("不认识的 HeightProvider {t}")),
    };
    let (a, b) = (anchor(field(v, "min_inclusive")?)?, anchor(field(v, "max_inclusive")?)?);
    let extra = if t == "minecraft:trapezoid" { int_or(v, "plateau", 0)? } else { int_or(v, "inner", 1)?.max(1) };
    // 26.3 min > max 时写警告、固定用 min
    Ok(if a > b { HeightProvider::Constant(a) } else { make(a, b, extra) })
}

fn modifier(v: &Value) -> Res<Modifier> {
    Ok(match kind(v, "type")?.as_str() {
        "minecraft:count" => {
            let n = int_provider(field(v, "count")?)?;
            let (a, b) = n.bounds();
            if a < 0 || b > 4096 {
                return Err(format!("count 是 {a}～{b}，要在 0 到 4096 之间"));
            }
            Modifier::Count(n)
        }
        "minecraft:rarity_filter" => match int(v, "chance")? {
            n if n >= 1 => Modifier::Rarity(n),
            n => return Err(format!("chance 是 {n}，要是正数")),
        },
        "minecraft:in_square" => Modifier::InSquare,
        "minecraft:height_range" => Modifier::Height(height_provider(field(v, "height")?)?),
        "minecraft:biome" => Modifier::Biome,
        t => return Err(format!("放置修饰器 {t} 引擎还不支持")),
    })
}

/// 给 [`Builder`] 的一个 json 文件。
pub struct JsonFile {
    /// 注册表里的 id：`<命名空间>:<目录下的相对路径>`。
    pub id: String,
    /// 写警告用的位置：`data/<命名空间>/worldgen/feature/<路径>.json（<jar 文件名>）`。
    pub at: String,
    pub json: Value,
}

/// 把 json 建成 [`Table`]。出错的文件写一条带路径的警告、跳过。
pub struct Builder {
    placed: Vec<Placed>,
    index: HashMap<String, usize>,
    bands: [Vec<(usize, usize)>; 5],
    no_ore: [u64; 5],
    by_biome: Vec<BiomeRule>,
}

/// 引擎自带的矿算在这一步（`underground_ores`）。
const ORES: usize = 6;

impl Builder {
    /// `types` 是模组登记的地物类型。`features`、`placed` 是 `worldgen/feature`、`worldgen/placed_feature` 下的文件；
    /// id 重复的后面的盖掉前面的。
    pub fn new(registry: &Registry, types: &[(Identifier, FeatureCodec)], features: &[JsonFile], placed: &[JsonFile]) -> Self {
        let look = FeatureLookup { registry };
        let body = |v: &Value| -> Res<Arc<Body>> {
            let t = kind(v, "type")?;
            if t == "minecraft:ore" {
                return Ok(Arc::new(Body::Ore(look.ore(v)?)));
            }
            let codec = types.iter().find(|x| x.0.as_str() == t).ok_or_else(|| format!("地物类型 {t} 没有登记，引擎也不支持"))?.1;
            Ok(Arc::new(Body::Custom(codec(v, &look)?)))
        };
        let mut bodies = HashMap::new();
        for f in features {
            match body(&f.json) {
                Ok(b) => {
                    bodies.insert(f.id.as_str(), b);
                }
                Err(e) => crate::log::warn(format!("地物 {} 用不了，跳过：{e}", f.at)),
            }
        }
        let mut b = Self { placed: Vec::new(), index: HashMap::new(), bands: Default::default(), no_ore: [0; 5], by_biome: Vec::new() };
        for f in placed {
            let read = || -> Res<Placed> {
                let body = match field(&f.json, "feature")? {
                    Value::String(id) => bodies.get(full(id).as_str()).cloned().ok_or_else(|| format!("地物 {id} 找不到"))?,
                    v => body(v)?,
                };
                let placement = list(&f.json, "placement")?.iter().map(modifier).collect::<Res<Vec<_>>>()?;
                let key = f.id.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3));
                Ok(Placed { id: f.id.clone(), body, placement, key })
            };
            match read() {
                Ok(p) => match b.index.get(&p.id) {
                    Some(&i) => b.placed[i] = p,
                    None => {
                        b.index.insert(p.id.clone(), b.placed.len());
                        b.placed.push(p);
                    }
                },
                Err(e) => crate::log::warn(format!("放置地物 {} 用不了，跳过：{e}", f.at)),
            }
        }
        b
    }

    /// 有没有这个放置地物（模组的，或者引擎自带的原版矿）。
    pub fn knows(&self, placed: &str) -> bool {
        self.index.contains_key(placed) || crate::ore::rows_of(placed) != 0
    }

    /// 有没有这个模组的放置地物（能加的）。
    pub fn has(&self, placed: &str) -> bool {
        self.index.contains_key(placed)
    }

    /// 往气候带 `b` 的步骤 `step` 加放置地物（`BiomeGenerationSettingsBuilder.addFeature`）。加过的不重复加。
    pub fn add(&mut self, b: Band, step: usize, placed: &str) {
        let Some(&i) = self.index.get(placed) else { return };
        let l = &mut self.bands[b.index()];
        if !l.contains(&(step, i)) {
            l.push((step, i));
        }
    }

    /// 从气候带 `b` 的这些步骤里去掉放置地物。
    pub fn remove(&mut self, b: Band, steps: &[usize], placed: &str) {
        if let Some(&i) = self.index.get(placed) {
            self.bands[b.index()].retain(|&(s, p)| p != i || !steps.contains(&s));
        } else if steps.contains(&ORES) {
            self.no_ore[b.index()] |= crate::ore::rows_of(placed);
        }
    }

    /// 有群系的世界用的一条规则：往这些群系（名字或 `#标签`）的步骤里加，或者去掉（`adding` = false）。按调的先后生效。
    /// 引擎自带的矿不管：有群系的世界里没有它们。
    pub fn biome_rule(&mut self, biomes: &[String], steps: &[usize], placed: &str, adding: bool) {
        if let Some(&placed) = self.index.get(placed) {
            self.by_biome.push(BiomeRule { biomes: biomes.to_vec(), steps: steps.to_vec(), placed, adding });
        }
    }

    pub fn finish(mut self) -> Option<Arc<Table>> {
        let gone = self.no_ore.iter().fold(0, |m, x| m | x);
        if gone == 0 && self.bands.iter().all(|l| l.is_empty()) && !self.by_biome.iter().any(|r| r.adding) {
            return None;
        }
        for l in &mut self.bands {
            l.sort_by_key(|e| e.0); // 稳定排序：同一步骤里还是加的先后
        }
        Some(Arc::new(Table { placed: self.placed, bands: self.bands, no_ore: self.no_ore, removed: crate::ore::names_of(gone), by_biome: self.by_biome }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Depth, RandomSource};
    use super::*;
    use crate::reg;
    use serde_json::json;

    fn look() -> FeatureLookup<'static> {
        FeatureLookup { registry: reg() }
    }

    /// 取 2000 次的最小、最大。
    fn span(f: impl Fn(&mut RandomSource) -> i32) -> (i32, i32) {
        let mut r = RandomSource::new(5);
        (0..2000).map(|_| f(&mut r)).fold((i32::MAX, i32::MIN), |(a, b), x| (a.min(x), b.max(x)))
    }

    #[test]
    fn int_providers() {
        for (v, want) in [
            (json!(3), (3, 3)),
            (json!({"type": "constant", "value": 4}), (4, 4)),
            (json!({"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 5}), (2, 5)),
            (json!({"type": "minecraft:biased_to_bottom", "min_inclusive": 0, "max_inclusive": 3}), (0, 3)),
            (json!({"type": "minecraft:very_biased_to_bottom", "min_inclusive": 0, "max_inclusive": 2}), (0, 2)),
            (json!({"type": "minecraft:trapezoid", "min": -4, "max": 4, "plateau": 2}), (-4, 4)),
            (json!({"type": "minecraft:clamped", "source": {"type": "minecraft:uniform", "min_inclusive": 0, "max_inclusive": 9}, "min_inclusive": 2, "max_inclusive": 3}), (2, 3)),
        ] {
            let p = int_provider(&v).unwrap_or_else(|e| panic!("{v}：{e}"));
            assert_eq!(span(|r| p.sample(r)), want, "{v}");
        }
        for v in [json!("3"), json!({"type": "minecraft:odd"}), json!({"type": "minecraft:uniform", "min_inclusive": 5, "max_inclusive": 2}), json!({"type": "minecraft:uniform"})] {
            assert!(int_provider(&v).is_err(), "{v} 应报错");
        }
    }

    #[test]
    fn height_providers_and_anchors() {
        let range = |t: &str| json!({"type": t, "min_inclusive": {"absolute": 0}, "max_inclusive": {"absolute": 9}});
        for (v, want) in [
            (json!({"absolute": 7}), (7, 7)),
            (json!({"type": "minecraft:constant", "value": {"above_bottom": 8}}), (-56, -56)),
            (json!({"below_top": 1}), (318, 318)),
            (json!({"relative_to_sea_level": -3}), (60, 60)),
            (range("minecraft:uniform"), (0, 9)),
            (range("minecraft:trapezoid"), (0, 9)),
            (range("minecraft:biased_to_bottom"), (0, 8)),
            (range("minecraft:very_biased_to_bottom"), (0, 8)),
        ] {
            let p = height_provider(&v).unwrap_or_else(|e| panic!("{v}：{e}"));
            assert_eq!(span(|r| p.sample(r)), want, "{v}");
        }
        for v in [json!({}), json!({"above": 1}), json!({"absolute": 2032}), json!({"type": "minecraft:uniform"}), json!({"type": "minecraft:odd", "min_inclusive": {"absolute": 0}, "max_inclusive": {"absolute": 1}})] {
            assert!(height_provider(&v).is_err(), "{v} 应报错");
        }
    }

    #[test]
    fn rule_tests() {
        let r = reg();
        let (stone, dirt) = (r.default_of("stone").unwrap(), r.default_of("dirt").unwrap());
        let hits = |v: &Value, id, y| {
            let t = look().rule(v).unwrap_or_else(|e| panic!("{v}：{e}"));
            let mut random = RandomSource::new(1);
            (0..1000).filter(|_| t.test(r, id, y, &mut random)).count()
        };
        let tag = json!({"predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables"});
        let block = json!({"predicate_type": "minecraft:block_match", "block": "minecraft:stone"});
        let height = json!({"predicate_type": "minecraft:height_match", "min_inclusive": 0, "max_inclusive": 8});
        for (v, id, y, want) in [
            (json!({"predicate_type": "minecraft:always_true"}), dirt, 0, true),
            (tag.clone(), stone, 0, true),
            (tag, dirt, 0, false),
            (block.clone(), stone, 0, true),
            (block.clone(), dirt, 0, false),
            (json!({"predicate_type": "minecraft:blockstate_match", "block_state": "minecraft:stone"}), stone, 0, true),
            (height.clone(), dirt, 8, true),
            (height.clone(), dirt, 9, false),
            (json!({"predicate_type": "minecraft:all_of", "rules": [block, height]}), stone, 9, false),
            (json!({"predicate_type": "minecraft:any_of", "rules": [block, height]}), stone, 9, true),
            (json!({"predicate_type": "minecraft:not", "rule": height}), stone, 9, true),
        ] {
            assert_eq!(hits(&v, id, y), if want { 1000 } else { 0 }, "{v}");
        }
        let half = json!({"predicate_type": "minecraft:random_block_match", "block": "stone", "probability": 0.5});
        assert!((400..600).contains(&hits(&half, stone, 0)));
        for v in [json!({}), json!({"predicate_type": "minecraft:odd"}), json!({"predicate_type": "minecraft:block_match", "block": "no:thing"})] {
            assert!(look().rule(&v).is_err(), "{v} 应报错");
        }
    }

    #[test]
    fn block_states() {
        let (l, r) = (look(), reg());
        assert_eq!(l.block_state(&json!("minecraft:stone")), Ok(r.default_of("stone").unwrap()));
        let log = l.block_state(&json!({"id": "minecraft:oak_log", "properties": {"axis": "x"}})).unwrap();
        assert!(r.is(log, "axis", "x"));
        for v in [json!("no:thing"), json!({"id": "minecraft:oak_log", "properties": {"axis": "w"}}), json!({"Name": "minecraft:stone"})] {
            assert!(l.block_state(&v).is_err(), "{v} 应报错");
        }
    }

    #[test]
    fn bad_modifiers() {
        for v in [
            json!({"type": "minecraft:heightmap", "heightmap": "WORLD_SURFACE_WG"}),
            json!({"type": "minecraft:count", "count": 5000}),
            json!({"type": "minecraft:count", "count": -1}),
            json!({"type": "minecraft:rarity_filter", "chance": 0}),
        ] {
            assert!(modifier(&v).is_err(), "{v} 应报错");
        }
    }

    /// 高度换过去再换回来：正好一份厚时一格不差，压缩时差不过一个 squeeze。
    #[test]
    fn heights_round_trip() {
        for top in [40, 63, 127, 600] {
            let d = Depth::new(top);
            for v in LOW..=HIGH {
                assert!((d.v(d.y(v)) - v).abs() as f32 <= d.squeeze, "top {top} v {v}");
            }
            assert_eq!((d.y(SEA), d.y(SEA + 5)), (top, top + 5));
        }
        assert_eq!(Depth::new(600).v(1), LOW, "再深的都和最深处一样");
    }

    /// 解析原版 jar 自己的矿石：`data/minecraft/worldgen/feature/ore_iron.json` 的写法（26.3，手抄一个目标）。
    #[test]
    fn ore_like_vanilla() {
        let v = json!({
            "type": "minecraft:ore", "size": 9, "discard_chance_on_air_exposure": 0.0,
            "targets": [{"state": "minecraft:iron_ore", "target": {"predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables"}}]
        });
        let o = look().ore(&v).unwrap();
        assert_eq!((o.size, o.discard, o.targets.len(), o.targets[0].1), (9, 0.0, 1, reg().default_of("iron_ore").unwrap()));
        let mut bad = v.clone();
        bad["size"] = json!(65);
        assert!(look().ore(&bad).is_err());
    }
}
