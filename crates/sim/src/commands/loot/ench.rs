//! 附魔的定义和挑选，照原版 26.3 `world/item/enchantment/{Enchantment,EnchantmentHelper,LevelBasedValue}`。
//! 引擎没有附魔的效果，这里只管战利品表把哪些附魔写到物品上（design.md D6）。

use super::read::{P, R, float, int, list, map, need, opt, unknown};
use super::{Env, Item, Kind};
use crate::commands::nbt::Tag;
use std::sync::Arc;

/// `LevelBasedValue`
pub(super) type Leveled = Arc<dyn Fn(i32) -> f32 + Send + Sync>;

/// `Enchantment` 里挑选时要看的。
pub(crate) struct Enchantment {
    /// 名字（文字组件）。
    pub description: Tag,
    weight: i32,
    pub max_level: i32,
    /// `Cost`：(底数, 每级加多少)。
    min_cost: (i32, i32),
    max_cost: (i32, i32),
    supported: Vec<String>,
    primary: Option<Vec<String>>,
    exclusive: Vec<String>,
    /// 在哪些格子上起作用（`EquipmentSlotGroup` 的名字）。
    pub slots: Vec<String>,
}

impl Enchantment {
    /// `canEnchant`
    pub fn supports(&self, item: &str) -> bool {
        self.supported.iter().any(|s| s == item)
    }

    /// `areCompatible`：`me`、`id` 是自己和 `other` 的名字。
    pub fn compatible(&self, me: &str, id: &str, other: &Enchantment) -> bool {
        me != id && !self.exclusive.iter().any(|s| s == id) && !other.exclusive.iter().any(|s| s == me)
    }
}

fn cost(c: (i32, i32), level: i32) -> i32 {
    c.0 + c.1 * (level - 1)
}

const BOOK: &str = "minecraft:book";
const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";

/// `EnchantmentHelper.getComponentType`
pub(super) fn component(i: &Item) -> &'static str {
    if i.id == ENCHANTED_BOOK { "minecraft:stored_enchantments" } else { "minecraft:enchantments" }
}

/// 普通书换成附魔书。
pub(super) fn book(i: Item, keep: bool) -> Item {
    match i.id == BOOK {
        true if keep => i.transmute(ENCHANTED_BOOK),
        true => Item::new(ENCHANTED_BOOK),
        false => i,
    }
}

/// `ItemEnchantments.Mutable.upgrade`
pub(super) fn upgrade(i: &mut Item, id: &str, level: i32) {
    let key = component(i);
    if level > 0 && i.get(key).is_some() {
        i.edit(key, |c| {
            let old = super::item::level(Some(&Tag::Compound(c.clone())), id);
            c.insert(id.to_string(), Tag::Int(level.min(255).max(old)));
        });
    }
}

impl P<'_> {
    pub fn enchantment(&self, t: &Tag) -> R<Enchantment> {
        let c = map(t)?;
        let cost = |k: &str| {
            let c = map(need(c, k)?)?;
            Ok::<_, String>((int(need(c, "base")?)?, int(need(c, "per_level_above_first")?)?))
        };
        Ok(Enchantment {
            description: need(c, "description")?.clone(),
            weight: int(need(c, "weight")?)?,
            max_level: int(need(c, "max_level")?)?,
            min_cost: cost("min_cost")?,
            max_cost: cost("max_cost")?,
            supported: self.items(need(c, "supported_items")?)?,
            primary: opt(c, "primary_items", |t| self.items(t))?,
            exclusive: opt(c, "exclusive_set", |t| self.set(Kind::Enchantment.dir(), t))?.unwrap_or_default(),
            slots: opt(c, "slots", |t| list(t)?.iter().map(super::read::string).collect())?.unwrap_or_default(),
        })
    }

    pub fn leveled(&self, t: &Tag) -> R<Leveled> {
        if t.as_f64().is_some() {
            let v = float(t)?;
            return Ok(Arc::new(move |_| v));
        }
        let c = map(t)?;
        let f = |k: &str| float(need(c, k)?);
        let sub = |k: &str| self.leveled(need(c, k)?);
        Ok(match self.kind(c, "type")?.as_str() {
            "clamped" => {
                let (v, min, max) = (sub("value")?, f("min")?, f("max")?);
                if max <= min {
                    return Err(format!("Max must be larger than min, min: {min}, max: {max}"));
                }
                Arc::new(move |l| v(l).clamp(min, max))
            }
            "fraction" => {
                let (a, b) = (sub("numerator")?, sub("denominator")?);
                Arc::new(move |l| match b(l) {
                    0.0 => 0.0,
                    b => a(l) / b,
                })
            }
            "levels_squared" => {
                let add = f("added")?;
                Arc::new(move |l| l.wrapping_mul(l) as f32 + add)
            }
            "linear" => {
                let (base, per) = (f("base")?, f("per_level_above_first")?);
                Arc::new(move |l| base + per * (l - 1) as f32)
            }
            "exponent" => {
                let (a, b) = (sub("base")?, sub("power")?);
                Arc::new(move |l| (a(l) as f64).powf(b(l) as f64) as f32)
            }
            "lookup" => {
                let values = super::read::all(need(c, "values")?, float)?;
                let other = sub("fallback")?;
                Arc::new(move |l| usize::try_from(l - 1).ok().and_then(|i| values.get(i).copied()).unwrap_or_else(|| other(l)))
            }
            k => return unknown("enchantment_level_based_value_type", k),
        })
    }
}

type Known = (String, Arc<Enchantment>);

impl Env<'_, '_> {
    /// 写了的那些附魔；没写是全部，按 id 排。
    fn enchantments(&self, options: Option<&[String]>) -> Vec<Known> {
        let loot = &self.book.loot;
        let all = match options {
            Some(l) => l.iter().map(String::as_str).collect(),
            None => loot.ids(Kind::Enchantment),
        };
        all.into_iter().filter_map(|id| Some((id.to_string(), loot.enchantment(id, &self.book)?))).collect()
    }

    /// `EnchantRandomlyFunction`
    pub(super) fn enchant_randomly(&mut self, i: Item, options: Option<&[String]>, only_compatible: bool) -> Item {
        let check = i.id != BOOK && only_compatible;
        let mut list = self.enchantments(options);
        list.retain(|(_, e)| !check || e.supported.contains(&i.id));
        if list.is_empty() {
            return i;
        }
        let (id, e) = &list[self.rng.next_int_bounded(list.len() as i32) as usize];
        let level = self.between(1, e.max_level);
        let mut out = book(i, false);
        upgrade(&mut out, id, level);
        out
    }

    /// `EnchantmentHelper.enchantItem`
    pub(super) fn enchant_with_levels(&mut self, i: Item, levels: i32, options: Option<&[String]>) -> Item {
        let picked = self.select(&i, levels, options);
        let mut out = book(i, false);
        for (id, level) in picked {
            upgrade(&mut out, &id, level);
        }
        out
    }

    /// `EnchantmentHelper.selectEnchantment`
    fn select(&mut self, i: &Item, mut power: i32, options: Option<&[String]>) -> Vec<(String, i32)> {
        let mut out = Vec::new();
        let Some(value) = i.get("minecraft:enchantable") else { return out };
        // `Enchantable` 存成 {value}
        let value = value.as_compound().and_then(|c| c.get("value")).unwrap_or(&value).as_i64() as i32;
        power += 1 + self.rng.next_int_bounded(value / 4 + 1) + self.rng.next_int_bounded(value / 4 + 1);
        let span = (self.rng.next_float() + self.rng.next_float() - 1.0) * 0.15;
        power = ((power as f32 + power as f32 * span + 0.5).floor() as i32).max(1);
        let is_book = i.id == BOOK;
        let mut list: Vec<(Known, i32)> = Vec::new();
        for (id, e) in self.enchantments(options) {
            let primary = e.supported.contains(&i.id) && e.primary.as_ref().is_none_or(|l| l.contains(&i.id));
            if !primary && !is_book {
                continue;
            }
            if let Some(level) = (1..=e.max_level).rev().find(|l| (cost(e.min_cost, *l)..=cost(e.max_cost, *l)).contains(&power)) {
                list.push(((id, e), level));
            }
        }
        let mut last: Option<Known> = None;
        let mut pick = |env: &mut Self, list: &[(Known, i32)], last: &mut Option<Known>| {
            let weights: Vec<i32> = list.iter().map(|((_, e), _)| e.weight).collect();
            if let Some(n) = env.weighted(&weights) {
                out.push((list[n].0.0.clone(), list[n].1));
                *last = Some(list[n].0.clone());
            }
        };
        if !list.is_empty() {
            pick(self, &list, &mut last);
            while self.rng.next_int_bounded(50) <= power {
                if let Some((id, e)) = &last {
                    list.retain(|((other, o), _)| other != id && !e.exclusive.contains(other) && !o.exclusive.contains(id));
                }
                if list.is_empty() {
                    break;
                }
                pick(self, &list, &mut last);
                power /= 2;
            }
        }
        out
    }
}
