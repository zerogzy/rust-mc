//! 从 NBT（json 先转成 NBT）读战利品表这些内容的公用部分，照 `RegistryCodecs.holder`、`holderSet` 和
//! `byNameCodec().dispatch`。
//!
//! 模组 jar 是 1.21.1 的写法：条件、函数写成列表（`conditions`、`functions`），种类的键是 `condition`、`function`，
//! 数可以只写 `{min, max}`。`old` 是真时两种写法都认。

use super::{Kind, Made};
use crate::commands::full_id;
use crate::commands::function::TagBook;
use crate::commands::nbt::{Compound, Tag};
use crate::damage_type::{DamageType, Scaling, sound};
use world::blocks::reg;

pub(crate) type R<T> = Result<T, String>;

#[derive(Clone, Copy)]
pub(crate) struct P<'a> {
    pub book: &'a TagBook,
    /// 模组 jar 里的旧写法也认。
    pub old: bool,
}

/// `DamageType.DIRECT_CODEC`
pub(super) fn damage_type(id: &str, t: &Tag) -> R<DamageType> {
    let c = map(t)?;
    let scaling = string(need(c, "scaling")?)?;
    let effects = opt(c, "effects", string)?.unwrap_or_else(|| "hurt".to_string());
    let death = opt(c, "death_message_type", string)?.unwrap_or_else(|| "default".to_string());
    if !["default", "fall_variants", "intentional_game_design"].contains(&death.as_str()) {
        return Err(format!("Unknown element name:{death}"));
    }
    Ok(DamageType {
        id: id.to_string(),
        message_id: string(need(c, "message_id")?)?,
        exhaustion: float(need(c, "exhaustion")?)?,
        scaling: Scaling::named(&scaling).ok_or_else(|| format!("Unknown element name:{scaling}"))?,
        sound: sound(&effects).ok_or_else(|| format!("Unknown element name:{effects}"))?,
        intentional: death == "intentional_game_design",
        tags: Vec::new(),
    })
}

pub(crate) fn map(t: &Tag) -> R<&Compound> {
    t.as_compound().ok_or_else(|| format!("Not a map: {t}"))
}

pub(crate) fn list(t: &Tag) -> R<&[Tag]> {
    match t {
        Tag::List(l) => Ok(l),
        _ => Err(format!("Not a list: {t}")),
    }
}

/// 一个字段；没有就报 `No key …`。
pub(crate) fn need<'t>(c: &'t Compound, k: &str) -> R<&'t Tag> {
    c.get(k).ok_or_else(|| format!("No key {k} in MapLike[{}]", Tag::Compound(c.clone())))
}

/// 可以不写的字段；写了就要对。
pub(crate) fn opt<T>(c: &Compound, k: &str, f: impl FnOnce(&Tag) -> R<T>) -> R<Option<T>> {
    c.get(k).map(f).transpose()
}

pub(super) fn all<T>(t: &Tag, f: impl FnMut(&Tag) -> R<T>) -> R<Vec<T>> {
    list(t)?.iter().map(f).collect()
}

pub(crate) fn int(t: &Tag) -> R<i32> {
    t.as_f64().map(|v| v as i32).ok_or_else(|| format!("Not a number: {t}"))
}

pub(crate) fn float(t: &Tag) -> R<f32> {
    t.as_f64().map(|v| v as f32).ok_or_else(|| format!("Not a number: {t}"))
}

pub(super) fn boolean(t: &Tag) -> R<bool> {
    t.as_f64().map(|v| v != 0.0).ok_or_else(|| format!("Not a boolean: {t}"))
}

pub(crate) fn string(t: &Tag) -> R<String> {
    t.as_str().map(str::to_string).ok_or_else(|| format!("Not a string: {t}"))
}

pub(crate) fn id(t: &Tag) -> R<String> {
    string(t).map(|s| full_id(&s))
}

pub(crate) fn unknown<T>(what: &str, name: &str) -> R<T> {
    Err(format!("Unknown registry key in minecraft:{what}: {name}"))
}

/// 原版写成一项或一列都行的 id；`#` 开头的是标签。
pub(super) fn ids(t: &Tag) -> R<Vec<String>> {
    let one = |t: &Tag| {
        let s = string(t)?;
        Ok(s.strip_prefix('#').map_or_else(|| full_id(&s), |s| format!("#{}", full_id(s))))
    };
    match t {
        Tag::List(l) => l.iter().map(one).collect(),
        t => Ok(vec![one(t)?]),
    }
}

impl P<'_> {
    /// 种类的名字，去掉 `minecraft:`。`old_key` 是旧写法里的键。
    pub fn kind(&self, c: &Compound, old_key: &str) -> R<String> {
        let t = match c.get("type") {
            None if self.old && c.contains_key(old_key) => &c[old_key],
            _ => need(c, "type")?,
        };
        let id = id(t)?;
        Ok(id.strip_prefix("minecraft:").map_or(id.clone(), str::to_string))
    }

    /// 写成 id 的引用：要有这一份。
    fn refer(&self, kind: Kind, id: &str) -> R<String> {
        let id = full_id(id);
        if self.book.loot.has(kind, &id) { Ok(id) } else { Err(format!("Failed to get element ResourceKey[minecraft:{} / {id}]", kind.dir())) }
    }

    /// `RegistryCodecs.holder`：id，或者直接写。
    pub fn holder<T>(&self, kind: Kind, t: &Tag, direct: impl FnOnce(&Tag) -> R<T>, follow: impl FnOnce(String) -> T) -> R<T> {
        match t.as_str() {
            Some(s) => self.refer(kind, s).map(follow),
            None => direct(t),
        }
    }

    /// `RegistryCodecs.holderSet`：一个 id、`#标签`、直接写的一份，或者 id 和直接写的混在一起的列表。
    pub fn holders<T>(&self, kind: Kind, t: &Tag, direct: impl Fn(&Tag) -> R<T>, follow: impl Fn(String) -> T) -> R<Vec<T>> {
        if let Some(tag) = t.as_str().and_then(|s| s.strip_prefix('#')) {
            return Ok(self.members(kind.dir(), tag)?.into_iter().map(follow).collect());
        }
        match t {
            Tag::List(l) => l.iter().map(|t| self.holder(kind, t, &direct, &follow)).collect(),
            t => Ok(vec![self.holder(kind, t, direct, follow)?]),
        }
    }

    /// 标签里的 id，按写的次序。
    fn members(&self, dir: &str, tag: &str) -> R<Vec<String>> {
        let tag = full_id(tag);
        match self.book.loot.tag(dir, &tag) {
            Some(l) => Ok(l.to_vec()),
            None => Err(format!("Missing tag: '{tag}' in 'minecraft:{dir}'")),
        }
    }

    /// 某个注册表的 `holderSet`，标签展开成 id。附魔要有这一份（没有官方 jar 时没法查）；别的不查 id 有没有。
    pub fn set(&self, dir: &str, t: &Tag) -> R<Vec<String>> {
        let mut out = Vec::new();
        for id in ids(t)? {
            match id.strip_prefix('#') {
                Some(tag) => out.extend(self.members(dir, tag)?),
                None if self.book.loot.missing(dir, &id) => return unknown(dir, &id),
                None => out.push(id),
            }
        }
        Ok(out)
    }

    /// 物品的 `holderSet`。官方 jar 里有标签文件时次序和原版一样；没有时用引擎的标签。
    pub fn items(&self, t: &Tag) -> R<Vec<String>> {
        let mut out = Vec::new();
        for id in ids(t)? {
            let Some(tag) = id.strip_prefix('#') else {
                self.item(&id)?;
                out.push(id);
                continue;
            };
            match self.members("item", tag) {
                Ok(l) => out.extend(l),
                Err(why) => {
                    let m = self.book.item(tag).ok_or(why)?;
                    let named = reg().items.iter().filter(|i| m.has_item(i.id)).map(|i| i.ident.as_str().to_string());
                    out.extend(named);
                }
            }
        }
        Ok(out)
    }

    /// 查物品的 id 是不是引擎或者原版有的。
    pub fn item(&self, id: &str) -> R<()> {
        use crate::commands::ids::{Registry, vanilla};
        if reg().item(id).is_some() || vanilla(Registry::Item, id) { Ok(()) } else { Err(format!("Unknown registry key in minecraft:item: {id}")) }
    }

    pub fn make(&self, kind: Kind, id: &str, t: &Tag) -> R<Made> {
        Ok(match kind {
            Kind::Table => Made::Table(std::sync::Arc::new(self.table(t, Some(id))?)),
            Kind::Predicate => Made::Cond(self.cond_direct(t)?),
            Kind::Modifier => Made::Func(self.func_direct(t)?),
            Kind::Slots => Made::Slots(self.slots_direct(t)?),
            Kind::Int => Made::Int(self.int_direct(t)?),
            Kind::Float => Made::Float(self.float_direct(t)?),
            Kind::Enchantment => Made::Enchantment(std::sync::Arc::new(self.enchantment(id, t)?)),
            Kind::Advancement => Made::Advancement(std::sync::Arc::new(self.advancement(id, t)?)),
            Kind::Trade => Made::Trade(std::sync::Arc::new(self.villager_trade(t)?)),
            Kind::TradeSet => Made::TradeSet(std::sync::Arc::new(self.trade_set(t)?)),
        })
    }
}
