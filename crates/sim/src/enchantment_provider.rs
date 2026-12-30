//! 附魔提供器（openspec 变更 enchantment-loot，design.md D8）：生物生成时的装备附什么魔。
//!
//! 照原版 26.3 `world/item/enchantment/providers/`。内容从官方 jar、数据包的 `enchantment_provider/` 读。

use crate::commands::full_id;
use crate::commands::nbt::Tag;
use crate::components;
use crate::enchantment::{Enchantment, Enchantments, component_of, select};
use crate::item::Stack;
pub use levelgen::RandomSource;
use serde_json::Value;
use std::sync::Arc;

/// `VanillaEnchantmentProviders.MOB_SPAWN_EQUIPMENT`
pub const MOB_SPAWN_EQUIPMENT: &str = "minecraft:mob_spawn_equipment";

/// `IntProvider` 里的常数和均匀分布。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Int {
    Constant(i32),
    Uniform(i32, i32),
}

impl Int {
    fn parse(v: &Value) -> Result<Self, String> {
        let int = |n: i64| i32::try_from(n).map_err(|_| format!("超出范围：{v}"));
        if let Some(n) = v.as_i64() {
            return Ok(Self::Constant(int(n)?));
        }
        let field = |k: &str| v[k].as_i64().ok_or_else(|| format!("没有 {k}：{v}")).and_then(int);
        match v["type"].as_str().map(full_id).as_deref() {
            Some("minecraft:constant") => Ok(Self::Constant(field("value")?)),
            Some("minecraft:uniform") => match (field("min_inclusive")?, field("max_inclusive")?) {
                (a, b) if a > b => Err(format!("最小的比最大的大：{v}")),
                // `between` 里一共几个数要放得进 i32，不然掷的时候崩
                (a, b) if i64::from(b) - i64::from(a) >= i64::from(i32::MAX) => Err(format!("最小的和最大的差得太多：{v}")),
                (a, b) => Ok(Self::Uniform(a, b)),
            },
            _ => Err(format!("不支持的整数：{v}")),
        }
    }

    fn sample(self, random: &mut RandomSource) -> i32 {
        match self {
            Self::Constant(n) => n,
            Self::Uniform(a, b) => between(random, a, b),
        }
    }
}

/// `Mth.randomBetweenInclusive`
fn between(random: &mut RandomSource, min: i32, max: i32) -> i32 {
    random.next_int_bounded(max - min + 1) + min
}

/// `EnchantmentProvider`。附魔记名字和标签，用的时候才对到登记了的，重读数据包改了标签就跟着变。
#[derive(Clone, Debug, PartialEq)]
pub enum Provider {
    Single { enchantment: String, level: Int },
    ByCost { enchantments: Vec<String>, cost: Int },
    ByCostWithDifficulty { enchantments: Vec<String>, min_cost: i32, max_cost_span: i32 },
}

impl Provider {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let within = |k: &str, lo: i64| match v[k].as_i64() {
            Some(n) if (lo..=10000).contains(&n) => Ok(n as i32),
            _ => Err(format!("{k} 不在 {lo}～10000 里：{}", v[k])),
        };
        match v["type"].as_str().map(full_id).as_deref() {
            Some("minecraft:single") => Ok(Self::Single { enchantment: full_id(v["enchantment"].as_str().ok_or("没有 enchantment")?), level: Int::parse(&v["level"])? }),
            Some("minecraft:by_cost") => Ok(Self::ByCost { enchantments: set(&v["enchantments"])?, cost: Int::parse(&v["cost"])? }),
            Some("minecraft:by_cost_with_difficulty") => {
                Ok(Self::ByCostWithDifficulty { enchantments: set(&v["enchantments"])?, min_cost: within("min_cost", 1)?, max_cost_span: within("max_cost_span", 0)? })
            }
            _ => Err(format!("没有这种提供器：{}", v["type"])),
        }
    }

    /// `EnchantmentHelper.enchantItemFromProvider`；`k` 是区域难度的系数（`getSpecialMultiplier`）。
    pub fn enchant(&self, s: &mut Stack, all: &Enchantments, random: &mut RandomSource, k: f32) {
        let picked = match self {
            Self::Single { enchantment, level } => {
                let level = level.sample(random);
                all.get(enchantment).map(|e| (e.clone(), level.clamp(1, e.max_level))).into_iter().collect()
            }
            Self::ByCost { enchantments, cost } => pick(s, all, random, enchantments, |r| cost.sample(r)),
            Self::ByCostWithDifficulty { enchantments, min_cost, max_cost_span } => pick(s, all, random, enchantments, |r| between(r, *min_cost, min_cost + (k * *max_cost_span as f32) as i32)),
        };
        let key = component_of(&full_id(s.name()));
        // `updateEnchantments`：没有这个组件的附不上
        let Some(Tag::Compound(mut now)) = components::get(s, key) else { return };
        for (e, level) in picked {
            let old = now.get(&e.id).map_or(0, |t| t.as_i64() as i32);
            now.insert(e.id.clone(), Tag::Int(level.min(255).max(old)));
        }
        components::apply(s, &[(key.to_string(), Some(Tag::Compound(now)))].into());
    }
}

/// `HolderSet`：一个名字、一个 `#标签`，或者一串名字。
fn set(v: &Value) -> Result<Vec<String>, String> {
    let one = |v: &Value| {
        let s = v.as_str().ok_or_else(|| format!("不是附魔：{v}"))?;
        Ok(s.strip_prefix('#').map_or_else(|| full_id(s), |t| format!("#{}", full_id(t))))
    };
    match v {
        Value::Array(l) => l.iter().map(one).collect(),
        v => Ok(vec![one(v)?]),
    }
}

/// `selectEnchantment(random, item, cost, enchantments)`
fn pick(s: &Stack, all: &Enchantments, random: &mut RandomSource, set: &[String], cost: impl FnOnce(&mut RandomSource) -> i32) -> Vec<(Arc<Enchantment>, i32)> {
    let mut options = Vec::new();
    for id in set {
        match id.strip_prefix('#') {
            Some(tag) => options.extend(all.tagged(tag).cloned()),
            None => options.extend(all.get(id).cloned()),
        }
    }
    let value = components::get(s, "minecraft:enchantable").and_then(|t| Some(t.as_compound()?.get("value")?.as_i64() as i32));
    let cost = cost(random);
    select(random, &full_id(s.name()), value, cost, &options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_three_kinds() {
        assert_eq!(Provider::parse(&json!({"type": "single", "enchantment": "piercing", "level": 1})), Ok(Provider::Single { enchantment: "minecraft:piercing".into(), level: Int::Constant(1) }));
        let uniform = json!({"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 5});
        assert_eq!(Provider::parse(&json!({"type": "minecraft:by_cost", "enchantments": ["a:b", "sharpness"], "cost": uniform})), Ok(Provider::ByCost { enchantments: vec!["a:b".into(), "minecraft:sharpness".into()], cost: Int::Uniform(2, 5) }));
        let spawn = json!({"type": "minecraft:by_cost_with_difficulty", "enchantments": "#on_mob_spawn_equipment", "min_cost": 5, "max_cost_span": 17});
        assert_eq!(Provider::parse(&spawn), Ok(Provider::ByCostWithDifficulty { enchantments: vec!["#minecraft:on_mob_spawn_equipment".into()], min_cost: 5, max_cost_span: 17 }));
    }

    #[test]
    fn refuses_bad_ones() {
        for bad in [
            json!({"type": "minecraft:nothing"}),
            json!({"type": "minecraft:single", "level": 1}),
            json!({"type": "minecraft:by_cost_with_difficulty", "enchantments": "#a:b", "min_cost": 0, "max_cost_span": 1}),
            json!({"type": "minecraft:by_cost", "enchantments": "#a:b", "cost": {"type": "minecraft:uniform", "min_inclusive": 3, "max_inclusive": 2}}),
            json!({"type": "minecraft:by_cost", "enchantments": "#a:b", "cost": {"type": "minecraft:uniform", "min_inclusive": 0, "max_inclusive": i32::MAX}}),
            json!({"type": "minecraft:single", "enchantment": "a:b", "level": 1_i64 << 32}),
        ] {
            assert!(Provider::parse(&bad).is_err(), "{bad}");
        }
    }
}
