//! 战利品函数往物品上写附魔，照原版 26.3 `EnchantRandomlyFunction`、`EnchantmentHelper.enchantItem` 和 `LevelBasedValue`。
//! 附魔的定义和挑选在 [`crate::enchantment`]。

use super::read::{P, R, float, map, need, unknown};
use super::{Env, Item, Kind};
use crate::commands::nbt::Tag;
use crate::enchantment::{BOOK, ENCHANTED_BOOK, Enchantment, Works, by_id, component_of, select};
use modjar::pack::Pack;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// 打开世界时读到的一份附魔的定义。
pub(crate) struct Definition {
    /// 哪个包、包里的哪个文件，写警告用。
    pub pack: String,
    pub file: String,
    /// 官方 jar 里的。
    pub official: bool,
    /// 模组 jar 里的，认旧写法。
    pub old: bool,
    pub data: Option<Vec<u8>>,
    /// 上一次解析出来的。重读以后它用到的标签没有了，就还用这一份。
    pub last: Mutex<Option<Arc<Enchantment>>>,
    /// 打开世界时就读不出来。重读标签以后也不许冒出来：原版的注册表打开世界以后就冻住了。
    pub broken: AtomicBool,
}

/// 完整 id → 定义。附魔在 `RegistryDataLoader.WORLD_REGISTRIES` 里：只在打开世界时读，`reload` 不重读；
/// 标签每次都重读，所以留的是文件的内容，不是解析好的（design.md D3）。
pub(crate) type Definitions = BTreeMap<String, Definition>;

/// 读全部附魔的定义，后面的包盖掉前面的。
pub(super) fn definitions(vanilla: Option<&Pack>, packs: &[Pack]) -> Definitions {
    let all = vanilla.into_iter().map(|p| (p, true)).chain(packs.iter().map(|p| (p, false)));
    // 盖掉的不用读内容
    let last: BTreeMap<_, _> = all.flat_map(|(p, official)| p.data(Kind::Enchantment.dir(), ".json").map(move |(id, file)| (id, (p, official, file)))).collect();
    let read = |(p, official, file): (&Pack, bool, String)| Definition { pack: p.name.clone(), official, old: p.is_mod(), data: p.read(&file), file, last: Mutex::default(), broken: AtomicBool::new(false) };
    last.into_iter().map(|(id, from)| (id, read(from))).collect()
}

/// `LevelBasedValue`
pub(super) type Leveled = Arc<dyn Fn(i32) -> f32 + Send + Sync>;

/// `EnchantmentHelper.getComponentType`
pub(super) fn component(i: &Item) -> &'static str {
    component_of(&i.id)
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
    pub fn enchantment(&self, id: &str, t: &Tag) -> R<Enchantment> {
        let mut e = Enchantment::parse(id, t, &|t| self.items(t), &|t| self.set(Kind::Enchantment.dir(), t))?;
        let made = self.effects(&e.effects)?;
        for m in &made.missed {
            world::log::warn(format!("附魔 {id} 有一条效果不起作用，它的条件引擎算不了：{m}"));
        }
        if made.idle > 0 && !id.starts_with("minecraft:") {
            world::log::warn(format!("附魔 {id} 有 {} 条打中以后的效果引擎不做", made.idle));
        }
        e.works = Works(Arc::new(made));
        Ok(e)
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

impl Env<'_, '_> {
    /// 写了的那些附魔；没写是全部，按注册表的先后。
    fn enchantments(&self, options: Option<&[String]>) -> Vec<Arc<Enchantment>> {
        let loot = &self.book.loot;
        let all = match options {
            Some(l) => l.iter().map(String::as_str).collect(),
            None => {
                let mut l = loot.ids(Kind::Enchantment);
                l.sort_by(|a, b| by_id(a, b));
                l
            }
        };
        all.into_iter().filter_map(|id| loot.enchantment(id, &self.book)).collect()
    }

    /// `EnchantRandomlyFunction`；`cost` 是 `include_additional_cost_component`。
    pub(super) fn enchant_randomly(&mut self, i: Item, options: Option<&[String]>, only_compatible: bool, cost: bool) -> Item {
        let check = i.id != BOOK && only_compatible;
        let mut list = self.enchantments(options);
        list.retain(|e| !check || e.supports(&i.id));
        if list.is_empty() {
            return i;
        }
        let e = &list[self.rng.next_int_bounded(list.len() as i32) as usize];
        let level = self.between(1, e.max_level);
        let mut out = book(i, false);
        upgrade(&mut out, &e.id, level);
        if cost && self.p.trade {
            let extra = 2 + self.rng.next_int_bounded(5 + level * 10) + 3 * level;
            out.set(super::trade::ADDITIONAL_TRADE_COST, Some(Tag::Int(extra)));
        }
        out
    }

    /// `EnchantmentHelper.enchantItem`
    pub(super) fn enchant_with_levels(&mut self, i: Item, levels: i32, options: Option<&[String]>) -> Item {
        // `Enchantable` 存成 {value}
        let value = i.get("minecraft:enchantable").map(|t| t.as_compound().and_then(|c| c.get("value")).unwrap_or(&t).as_i64() as i32);
        // 没有 `Enchantable` 的一个也挑不出来，不用把附魔都读一遍
        let options = if value.is_some() { self.enchantments(options) } else { Vec::new() };
        let picked = select(&mut self.rng, &i.id, value, levels, &options);
        let mut out = book(i, false);
        for (e, level) in picked {
            upgrade(&mut out, &e.id, level);
        }
        out
    }
}
