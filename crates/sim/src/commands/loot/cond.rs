//! 条件，照原版 26.3 `world/level/storage/loot/predicates`。

use super::read::{P, R, all, boolean, float, id, int, map, need, opt, string, unknown};
use super::{Env, Kind, Made};
use crate::commands::entity::EntityId;
use crate::commands::item_test::ItemPredicate;
use crate::commands::nbt::{Compound, Tag};
use glam::DVec3;
use std::sync::Arc;

pub(crate) type Cond = Arc<dyn Fn(&mut Env) -> bool + Send + Sync>;
/// 上下文里的一个名字，比如计分的名字；没有是 None。
pub(super) type Name = Arc<dyn Fn(&mut Env) -> Option<String> + Send + Sync>;

/// `LootContext.EntityTarget`
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Who {
    This,
    Attacker,
    DirectAttacker,
    AttackingPlayer,
    Target,
    Interacting,
}

impl Who {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "this" => Who::This,
            "attacker" => Who::Attacker,
            "direct_attacker" => Who::DirectAttacker,
            "attacking_player" => Who::AttackingPlayer,
            "target_entity" => Who::Target,
            "interacting_entity" => Who::Interacting,
            _ => return None,
        })
    }

    pub fn read(t: &Tag) -> R<Self> {
        let s = string(t)?;
        Who::parse(&s).ok_or_else(|| format!("Unknown element name:{s}"))
    }
}

impl Env<'_, '_> {
    pub(crate) fn who(&self, w: Who) -> Option<EntityId> {
        match w {
            Who::This => self.p.this,
            Who::Attacker => self.p.attacker,
            Who::DirectAttacker => self.p.direct_attacker,
            Who::AttackingPlayer => self.p.attacking_player,
            Who::Target => self.p.target,
            Who::Interacting => self.p.interacting,
        }
    }

    /// 凶手身上某种附魔的最高等级（`EnchantmentHelper.getEnchantmentLevel`）；没有凶手是 None。
    pub(super) fn killer_level(&mut self, id: &str) -> Option<i32> {
        let who = self.p.attacker?;
        let book = self.book.clone();
        let slots = book.loot.enchantment(id, &book).map(|e| e.slots.clone()).unwrap_or_default();
        // `EquipmentSlotGroup` 里有哪几格（`slots.rs` 的编号）
        let mut at: Vec<i32> = Vec::new();
        for s in &slots {
            at.extend_from_slice(match s.as_str() {
                "any" => &[98, 99, 100, 101, 102, 103, 105, 106],
                "mainhand" => &[98],
                "offhand" => &[99],
                "hand" => &[98, 99],
                "feet" => &[100],
                "legs" => &[101],
                "chest" => &[102],
                "head" => &[103],
                "armor" => &[100, 101, 102, 103],
                "body" => &[105],
                "saddle" => &[106],
                _ => &[],
            });
        }
        let best = at.into_iter().filter_map(|i| crate::commands::slots::entity_item(self.c, who, i)?).map(|s| super::Item::of(&s).enchantment(id)).max();
        Some(best.unwrap_or(0))
    }
}

/// `ItemPredicate` 比一格；空的格子当个数是 0 的空气。
pub(crate) fn fits(p: &ItemPredicate, s: &crate::item::Slot) -> bool {
    s.as_ref().map_or_else(|| p.has_nothing(), |s| p.has(s))
}

impl P<'_> {
    pub fn cond(&self, t: &Tag) -> R<Cond> {
        self.holder(Kind::Predicate, t, |t| self.cond_direct(t), follow)
    }

    fn conds(&self, t: &Tag) -> R<Vec<Cond>> {
        self.holders(Kind::Predicate, t, |t| self.cond_direct(t), follow)
    }

    /// 别的东西上的 `condition` 字段；旧写法是列表 `conditions`。
    pub fn condition(&self, c: &Compound) -> R<Option<Cond>> {
        if let Some(t) = c.get("conditions").filter(|_| self.old) {
            let list = all(t, |t| self.cond(t))?;
            return Ok(Some(Arc::new(move |e| list.iter().all(|c| c(e)))));
        }
        opt(c, "condition", |t| self.cond(t))
    }

    pub fn cond_direct(&self, t: &Tag) -> R<Cond> {
        // 旧写法的谓词文件可以是一列，都要成立
        if let Tag::List(_) = t {
            if !self.old {
                return Err(format!("Not a map: {t}"));
            }
            let list = all(t, |t| self.cond(t))?;
            return Ok(Arc::new(move |e| list.iter().all(|c| c(e))));
        }
        let c = map(t)?;
        Ok(match self.kind(c, "condition")?.as_str() {
            "inverted" => {
                let f = self.cond(need(c, "term")?)?;
                Arc::new(move |e| !f(e))
            }
            "any_of" => {
                let list = self.conds(need(c, "terms")?)?;
                Arc::new(move |e| list.iter().any(|f| f(e)))
            }
            "all_of" => {
                let list = self.conds(need(c, "terms")?)?;
                Arc::new(move |e| list.iter().all(|f| f(e)))
            }
            // 旧写法里引用别的谓词是一种条件，26.3 直接写 id
            "reference" if self.old => {
                let to = id(need(c, "name")?)?;
                follow(to)
            }
            "random_chance" => {
                let f = self.float(need(c, "chance")?)?;
                Arc::new(move |e| {
                    let chance = e.float(&f);
                    e.rng.next_float() < chance
                })
            }
            "random_chance_with_enchanted_bonus" => {
                let plain = float(need(c, "unenchanted_chance")?)?;
                let more = self.leveled(need(c, "enchanted_chance")?)?;
                let enchantment = id(need(c, "enchantment")?)?;
                Arc::new(move |e| {
                    let level = e.killer_level(&enchantment).unwrap_or(0);
                    let chance = if level > 0 { more(level) } else { plain };
                    e.rng.next_float() < chance
                })
            }
            "entity_properties" => {
                let who = Who::read(need(c, "entity")?)?;
                let test = opt(c, "predicate", |t| self.entity_test(t))?;
                Arc::new(move |e| {
                    let Some(test) = &test else { return true };
                    let at = e.p.origin;
                    e.who(who).is_some_and(|w| test(e, w, Some(at)))
                })
            }
            "killed_by_player" => Arc::new(|e| e.p.attacking_player.is_some()),
            "entity_scores" => {
                let who = Who::read(need(c, "entity")?)?;
                let scores = map(need(c, "scores")?)?.iter().map(|(k, t)| Ok((k.clone(), self.in_ints(t)?))).collect::<R<Vec<_>>>()?;
                Arc::new(move |e| {
                    let Some(w) = e.who(who) else { return false };
                    let name = e.c.cmds.scoreboard_name(e.c.host, w);
                    scores.iter().all(|(o, test)| e.c.cmds.scoreboard.get(&name, o).is_some_and(|v| test(e, v)))
                })
            }
            "match_block" => {
                let test = self.block_test(t)?;
                Arc::new(move |e| {
                    let Some(b) = e.p.block else { return false };
                    test.state(b) && (!test.needs_entity() || e.p.block_entity.is_some_and(|p| test.entity(e.c, p)))
                })
            }
            // 旧写法：`match_block` 那时叫这个，键是 block、properties
            "block_state_property" if self.old => {
                let mut new = Compound::from([("blocks".to_string(), need(c, "block")?.clone())]);
                new.extend(c.get("properties").map(|t| ("state".to_string(), t.clone())));
                let test = self.block_test(&Tag::Compound(new))?;
                Arc::new(move |e| e.p.block.is_some_and(|b| test.state(b)))
            }
            "match_tool" => {
                let test = opt(c, "predicate", |t| ItemPredicate::read(t, self.book))?;
                Arc::new(move |e| e.p.tool.as_ref().is_some_and(|s| test.as_ref().is_none_or(|t| fits(t, s))))
            }
            "table_bonus" => {
                let enchantment = id(need(c, "enchantment")?)?;
                let chances = all(need(c, "chances")?, float)?;
                if chances.is_empty() {
                    return Err("List must have contents".into());
                }
                Arc::new(move |e| {
                    let level = e.tool_level(&enchantment).unwrap_or(0).max(0) as usize;
                    e.rng.next_float() < chances[level.min(chances.len() - 1)]
                })
            }
            "survives_explosion" => Arc::new(|e| match e.p.radius {
                Some(r) => e.rng.next_float() <= 1.0 / r,
                None => true,
            }),
            "damage_source_properties" => {
                let test = opt(c, "predicate", |t| self.damage_test(t))?;
                Arc::new(move |e| {
                    let at = e.p.origin;
                    e.p.damage.is_some() && test.as_ref().is_none_or(|f| f(e, at))
                })
            }
            "location_check" => {
                let test = opt(c, "predicate", |t| self.place_test(t))?;
                let off = |k: &str| opt(c, k, int).map(|v| v.unwrap_or(0) as f64);
                let off = DVec3::new(off("offsetX")?, off("offsetY")?, off("offsetZ")?);
                Arc::new(move |e| {
                    let at = e.p.origin + off;
                    test.as_ref().is_none_or(|f| f(e, at))
                })
            }
            "weather_check" => {
                let (rain, thunder) = (opt(c, "raining", boolean)?, opt(c, "thundering", boolean)?);
                Arc::new(move |e| {
                    let w = &e.c.host.level().weather;
                    rain.is_none_or(|v| v == w.is_raining()) && thunder.is_none_or(|v| v == w.is_thundering())
                })
            }
            "time_check" => {
                // 旧写法没有 `clock`，是主世界的时刻
                let clock = match c.get("clock") {
                    None if self.old => crate::commands::clock::OVERWORLD.to_string(),
                    _ => id(need(c, "clock")?)?,
                };
                let end = clock == crate::commands::clock::THE_END;
                if !end && clock != crate::commands::clock::OVERWORLD {
                    return unknown("world_clock", &clock);
                }
                let period = opt(c, "period", |t| t.as_f64().map(|v| v as i64).ok_or_else(|| format!("Not a number: {t}")))?;
                let test = self.in_ints(need(c, "value")?)?;
                Arc::new(move |e| {
                    let now = if end { e.c.cmds.clocks.the_end.ticks } else { e.c.host.clock() };
                    let now = period.map_or(now, |p| now.checked_rem(p).unwrap_or(0));
                    test(e, now as i32)
                })
            }
            "int_value_check" => {
                let (v, test) = (self.int(need(c, "value")?)?, self.in_ints(need(c, "test")?)?);
                Arc::new(move |e| {
                    let v = e.int(&v);
                    test(e, v)
                })
            }
            "float_value_check" => {
                let (v, test) = (self.float(need(c, "value")?)?, self.in_floats(need(c, "test")?)?);
                Arc::new(move |e| {
                    let v = e.float(&v);
                    test(e, v)
                })
            }
            "value_check" if self.old => {
                let (v, test) = (self.float(need(c, "value")?)?, self.in_floats(need(c, "range")?)?);
                Arc::new(move |e| {
                    let v = e.float(&v);
                    test(e, v)
                })
            }
            "enchantment_active_check" => {
                let want = boolean(need(c, "active")?)?;
                Arc::new(move |e| e.p.active == Some(want))
            }
            // 引擎没有环境属性（design.md D6）
            "environment_attribute_check" => {
                id(need(c, "attribute")?)?;
                need(c, "value")?;
                Arc::new(|_| false)
            }
            k => return unknown("loot_condition_type", k),
        })
    }

    /// `ScoreboardNameProviders`：目标的名字，或者 `{type: fixed, name}`、`{type: context, target}`。
    pub fn score_name(&self, t: &Tag) -> R<Name> {
        let of = |w: Who| -> Name { Arc::new(move |e| e.who(w).map(|w| e.c.cmds.scoreboard_name(e.c.host, w))) };
        if t.as_str().is_some() {
            return Who::read(t).map(of);
        }
        let c = map(t)?;
        match self.kind(c, "type")?.as_str() {
            "fixed" => {
                let name = string(need(c, "name")?)?;
                Ok(Arc::new(move |_| Some(name.clone())))
            }
            "context" => Who::read(need(c, "target")?).map(of),
            k => unknown("loot_score_provider_type", k),
        }
    }
}

pub(super) fn follow(id: String) -> Cond {
    Arc::new(move |e| {
        e.follow(Kind::Predicate, &id, false, |e, m| match m {
            Made::Cond(f) => f(e),
            _ => false,
        })
    })
}
