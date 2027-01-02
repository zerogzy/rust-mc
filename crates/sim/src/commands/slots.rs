//! 槽，照原版 26.3 `world/inventory/SlotRanges`、`world/item/slot/*`、各种实体的 `getSlot`（design.md D7）。
//! 参考 Horizon 833aa39ae 的 `items/slot_access.rs`、`execute.rs`（`crates/horizon-client/src/game/administration/commands` 下）。
//! 改动：用 `Ctx::beside` 访问实体槽，沿用本项目的玩家换位、槽编号和方块槽访问方式。
//!
//! 一格写成“谁的第几格”：[`Place`] 是谁，编号照 `SlotRanges`。槽来源先算出一串格子，再逐个读写。

use super::entities::ThingKind;
use super::entity::EntityId;
use super::exec::Ctx;
use super::item_nbt;
use super::item_test::ItemPredicate;
use super::loot::read::{P, R, id, int, map, need, opt, string, unknown};
use super::loot::{Env, HOLDING, Item, Kind, Made, Who, fits};
use super::nbt::{Compound, Tag};
use super::{ARMOR_SLOT, MAIN_SLOTS, OFFHAND_SLOT};
use crate::components;
use crate::item::Slot;
use crate::mob::monster::EquipmentSlot;
use glam::IVec3;
use std::sync::Arc;

pub(crate) const MAIN_HAND: i32 = 98;
pub(crate) const OFF_HAND: i32 = 99;
const FEET: i32 = 100;
const HEAD: i32 = 103;
const BODY: i32 = 105;
const SADDLE: i32 = 106;
const ENDER: i32 = 200;

/// 一串的那些（`SlotRanges.addSlotRange`）：名字、第一格、几格。
const RUNS: [(&str, i32, i32); 7] =
    [("container", 0, 54), ("hotbar", 0, 9), ("inventory", 9, 27), ("enderchest", ENDER, 27), ("mob.inventory", 300, 8), ("horse", 500, 15), ("player.crafting", 500, 4)];
/// 单独的那些。
const SINGLE: [(&str, &[i32]); 14] = [
    ("contents", &[0]),
    ("weapon", &[MAIN_HAND]),
    ("weapon.mainhand", &[MAIN_HAND]),
    ("weapon.offhand", &[OFF_HAND]),
    ("weapon.*", &[MAIN_HAND, OFF_HAND]),
    ("armor.head", &[HEAD]),
    ("armor.chest", &[102]),
    ("armor.legs", &[101]),
    ("armor.feet", &[FEET]),
    ("armor.body", &[BODY]),
    ("armor.*", &[HEAD, 102, 101, FEET, BODY]),
    ("saddle", &[SADDLE]),
    ("horse.chest", &[499]),
    ("player.cursor", &[499]),
];

/// `SlotRanges.nameToIds`：名字对应哪几格；不认识是 None。
pub(crate) fn named(name: &str) -> Option<Vec<i32>> {
    if let Some((_, l)) = SINGLE.iter().find(|(n, _)| *n == name) {
        return Some(l.to_vec());
    }
    let (kind, n) = name.rsplit_once('.')?;
    let (_, from, len) = RUNS.iter().find(|r| r.0 == kind)?;
    if n == "*" {
        return Some((*from..from + len).collect());
    }
    let i = n.parse::<i32>().ok().filter(|v| v.to_string() == n && (0..*len).contains(v))?;
    Some(vec![from + i])
}

/// 生物身上的装备在 `equipment` 里叫什么。
fn worn(i: i32) -> Option<&'static str> {
    Some(match i {
        MAIN_HAND => "mainhand",
        OFF_HAND => "offhand",
        FEET => "feet",
        101 => "legs",
        102 => "chest",
        HEAD => "head",
        BODY => "body",
        SADDLE => "saddle",
        _ => return None,
    })
}

/// `LivingEntity.createEquipmentSlotAccess`：头和手什么都收，别的只收能装备到那一格的。
fn wearable(i: i32, s: &Slot) -> bool {
    let (Some(s), Some(name)) = (s, worn(i)) else { return true };
    if matches!(i, MAIN_HAND | OFF_HAND | HEAD) {
        return true;
    }
    let slot = components::get(s, "minecraft:equippable").and_then(|t| t.as_compound()?.get("slot")?.as_str().map(str::to_string));
    slot.as_deref() == Some(name)
}

/// 玩家的格子在引擎里是第几格。
fn player_slot(c: &Ctx, i: i32) -> Option<usize> {
    Some(match i {
        0..=35 => i as usize,
        MAIN_HAND => c.host.selected(),
        OFF_HAND => OFFHAND_SLOT,
        FEET..=HEAD => ARMOR_SLOT + (HEAD - i) as usize,
        _ => return None,
    })
}

/// 实体第几格里的东西；外层 None = 没有这一格。
pub(crate) fn entity_item(c: &mut Ctx, who: EntityId, i: i32) -> Option<Slot> {
    c.beside(who, |c| Ok(entity_item_here(c, who, i))).ok().flatten()
}

fn entity_item_here(c: &mut Ctx, who: EntityId, i: i32) -> Option<Slot> {
    match who {
        EntityId::Player(n) if c.host.body(n).is_some() => c.on_here(who, |c| match i {
            ENDER..=226 => Some(c.host.level().ender.get((i - ENDER) as usize).cloned().flatten()),
            BODY | SADDLE => Some(None),
            _ => player_slot(c, i).map(|n| c.host.slot(n)),
        }),
        EntityId::Mob(n) => {
            let key = worn(i)?;
            let m = c.host.mobs().get(n)?;
            if let Some(at) = EquipmentSlot::named(key) {
                return Some(m.item_by_slot(at));
            }
            let t = c.cmds.extra.get(&who).and_then(|e| e.get("equipment")?.as_compound()?.get(key)?.as_compound().cloned());
            Some(t.and_then(|t| item_nbt::read(&t)))
        }
        EntityId::Item(n) if i == 0 => c.host.item(n).map(|v| Some(v.stack)),
        EntityId::Thing(n) if i == 0 => {
            let t = c.cmds.thing(n).filter(|t| t.kind == ThingKind::ItemDisplay)?;
            Some(t.data.get("item").and_then(Tag::as_compound).and_then(item_nbt::read))
        }
        _ => None,
    }
}

/// `SlotAccess.set`；没有这一格、放不进去是 false。
fn set_entity_item(c: &mut Ctx, who: EntityId, i: i32, s: Slot) -> bool {
    c.beside(who, |c| Ok(set_entity_item_here(c, who, i, s))).unwrap_or(false)
}

fn set_entity_item_here(c: &mut Ctx, who: EntityId, i: i32, s: Slot) -> bool {
    match who {
        EntityId::Player(n) if c.host.body(n).is_some() => c.on_here(who, |c| {
            if i == BODY || i == SADDLE {
                // 玩家穿不了，原版放进去也不起作用
                return s.is_none();
            }
            if let ENDER..=226 = i {
                let ender = &mut c.host.level_mut().ender;
                return ender.get_mut((i - ENDER) as usize).map(|x| *x = s).is_some();
            }
            let Some(n) = player_slot(c, i).filter(|_| i < MAIN_SLOTS as i32 || wearable(i, &s)) else { return false };
            c.host.set_slot(n, s);
            true
        }),
        EntityId::Mob(n) => {
            let Some(key) = worn(i).filter(|_| wearable(i, &s)) else { return false };
            if c.host.mobs().get(n).is_none() {
                return false;
            }
            // 手里、身上的在它自己那里（画面、护甲、掉落都看那份）；别的格子没有用处，只记着
            if let Some(at) = EquipmentSlot::named(key) {
                c.host.with_mobs(&mut |mobs, _| {
                    if let Some(m) = mobs.get_mut(n) {
                        m.set_item_slot(at, s.clone());
                    }
                });
                return true;
            }
            let extra = c.cmds.extra.entry(who).or_default();
            let mut all = extra.get("equipment").and_then(Tag::as_compound).cloned().unwrap_or_default();
            match s {
                Some(s) => all.insert(key.into(), Tag::Compound(item_nbt::write(&s))),
                None => all.remove(key),
            };
            if all.is_empty() { extra.remove("equipment") } else { extra.insert("equipment".into(), Tag::Compound(all)) };
            true
        }
        // 掉落物不能是空的，设成空的就没了
        EntityId::Item(n) if i == 0 => {
            let Some(mut v) = c.host.item(n) else { return false };
            match s {
                Some(s) => {
                    v.stack = s;
                    c.host.set_item(&v);
                }
                None => c.host.remove_item(n),
            }
            true
        }
        EntityId::Thing(n) if i == 0 => {
            let Some(t) = c.cmds.thing_mut(n).filter(|t| t.kind == ThingKind::ItemDisplay) else { return false };
            match s {
                Some(s) => t.data.insert("item".into(), Tag::Compound(item_nbt::write(&s))),
                None => t.data.remove("item"),
            };
            true
        }
        _ => false,
    }
}

/// 谁的格子。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    Entity(EntityId),
    Block(IVec3),
}

impl Place {
    pub fn slot(self, i: i32) -> SlotRef {
        SlotRef { place: self, slot: i, inside: Vec::new() }
    }

    /// 装着物品的方块（`Container`）：有几格。不是容器是 None。
    pub fn size(self, c: &Ctx) -> Option<usize> {
        let Place::Block(p) = self else { return None };
        let id = c.host.view().block(p);
        // 蓝图架的九格只供蓝图交互和存档使用，不是命令能读写的通用容器。
        if crate::level::kind(id) == crate::level::Kind::Tech && crate::tech::tk(id) == crate::tech::Tk::BpShelf {
            return None;
        }
        Some(crate::level::slot_count(id)).filter(|n| *n > 0)
    }
}

/// 一格，或者一格物品里面装着的第几个。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotRef {
    place: Place,
    slot: i32,
    /// 一层一层往里：哪个组件的第几个。
    inside: Vec<(&'static str, usize)>,
}

impl SlotRef {
    /// 这一格现在的东西；没有这一格是 None。
    pub fn read(&self, c: &mut Ctx) -> Option<Slot> {
        let outer = self.outer(c)?;
        if self.inside.is_empty() {
            return Some(outer);
        }
        let mut now = Item::of(&outer?);
        for (key, n) in &self.inside {
            now = now.inside(key).into_iter().nth(*n)??;
        }
        Some(now.stack())
    }

    pub fn get(&self, c: &mut Ctx) -> Slot {
        self.read(c).flatten()
    }

    fn outer(&self, c: &mut Ctx) -> Option<Slot> {
        match self.place {
            Place::Entity(who) => entity_item(c, who, self.slot),
            Place::Block(p) => {
                let i = usize::try_from(self.slot).ok().filter(|i| self.place.size(c).is_some_and(|n| *i < n))?;
                Some(c.host.level().entities.get(&p).and_then(|b| b.items.get(i).cloned().flatten()))
            }
        }
    }

    /// 放进去；没有这一格、放不进去是 false。
    pub fn set(&self, c: &mut Ctx, s: Slot) -> bool {
        if self.inside.is_empty() {
            return self.set_outer(c, s);
        }
        let Some(Some(outer)) = self.outer(c) else { return false };
        /// 把最里面的换掉，一层一层写回来。
        fn put(i: &mut Item, path: &[(&'static str, usize)], s: Slot) -> bool {
            let Some(((key, n), rest)) = path.split_first() else { return false };
            let mut list = i.inside(key);
            let Some(at) = list.get_mut(*n) else { return false };
            if rest.is_empty() {
                *at = s.as_ref().map(Item::of);
            } else if !at.as_mut().is_some_and(|i| put(i, rest, s)) {
                return false;
            }
            i.put_inside(key, list);
            true
        }
        let mut i = Item::of(&outer);
        put(&mut i, &self.inside, s) && self.set_outer(c, i.stack())
    }

    fn set_outer(&self, c: &mut Ctx, s: Slot) -> bool {
        match self.place {
            Place::Entity(who) => set_entity_item(c, who, self.slot, s),
            Place::Block(p) => {
                let Some(i) = usize::try_from(self.slot).ok().filter(|i| self.place.size(c).is_some_and(|n| *i < n)) else { return false };
                c.host.edit(&mut |e| {
                    let id = e.world.block(p);
                    let b = e.lv.entities.entry(p).or_default();
                    b.items.resize(b.items.len().max(crate::level::slot_count(id)), None);
                    b.items[i] = s.clone();
                });
                true
            }
        }
    }
}

// ---------------- 槽来源 ----------------

/// `SlotSource.provide`
pub(crate) type SlotSource = Arc<dyn Fn(&mut Env) -> Vec<SlotRef> + Send + Sync>;

pub(super) fn follow(id: String) -> SlotSource {
    Arc::new(move |e| {
        e.follow(Kind::Slots, &id, Vec::new(), |e, m| match m {
            Made::Slots(f) => f(e),
            _ => Vec::new(),
        })
    })
}

impl P<'_> {
    pub(crate) fn slots(&self, t: &Tag) -> R<SlotSource> {
        self.holder(Kind::Slots, t, |t| self.slots_direct(t), follow)
    }

    fn group(&self, t: &Tag) -> R<SlotSource> {
        let list = self.holders(Kind::Slots, t, |t| self.slots_typed(map(t)?), follow)?;
        Ok(Arc::new(move |e| list.iter().flat_map(|f| f(e)).collect()))
    }

    pub(crate) fn slots_direct(&self, t: &Tag) -> R<SlotSource> {
        match t {
            Tag::Compound(c) => self.slots_typed(c),
            // 直接写一列就是 `group`
            t => self.group(t),
        }
    }

    fn slots_typed(&self, c: &Compound) -> R<SlotSource> {
        let from = || self.slots(need(c, "slot_source")?);
        Ok(match self.kind(c, "type")?.as_str() {
            "empty" => Arc::new(|_| Vec::new()),
            "group" => self.group(need(c, "terms")?)?,
            "filtered" => {
                let (from, test) = (from()?, ItemPredicate::read(need(c, "item_filter")?, self.book)?);
                Arc::new(move |e| {
                    let mut l = from(e);
                    l.retain(|s| fits(&test, &s.get(e.c)));
                    l
                })
            }
            "limit_slots" => {
                let (from, n) = (from()?, int(need(c, "limit")?)?);
                if n < 1 {
                    return Err(format!("Value must be positive: {n}"));
                }
                Arc::new(move |e| {
                    let mut l = from(e);
                    l.truncate(n as usize);
                    l
                })
            }
            "slot_range" => {
                let name = string(need(c, "slots")?)?;
                let slots = named(&name).ok_or_else(|| format!("Unknown element name:{name}"))?;
                /// 从谁身上拿。
                enum Whose {
                    Container,
                    Block,
                    Entity(Who),
                }
                let whose = match opt(c, "source", string)?.as_deref() {
                    None | Some("container") => Whose::Container,
                    Some("block_entity") => Whose::Block,
                    Some(s) => Whose::Entity(Who::parse(s).ok_or_else(|| format!("Unknown element name:{s}"))?),
                };
                Arc::new(move |e| {
                    let place = match &whose {
                        Whose::Container => e.p.container,
                        Whose::Block => e.p.block_entity.map(Place::Block),
                        Whose::Entity(w) => e.who(*w).map(Place::Entity),
                    };
                    place.map_or(Vec::new(), |p| existing(e.c, p, &slots))
                })
            }
            "contents" => {
                let from = from()?;
                let key = id(need(c, "component")?)?;
                let key = HOLDING.into_iter().find(|k| *k == key).ok_or("No items in component")?;
                Arc::new(move |e| {
                    let mut out = Vec::new();
                    for s in from(e) {
                        let Some(i) = s.get(e.c) else { continue };
                        for n in 0..Item::of(&i).inside(key).len() {
                            let mut one = s.clone();
                            one.inside.push((key, n));
                            out.push(one);
                        }
                    }
                    out
                })
            }
            k => return unknown("slot_source_type", k),
        })
    }
}

/// `SlotProvider.getSlotsFromRange`：有的那些格子。
pub(crate) fn existing(c: &mut Ctx, p: Place, slots: &[i32]) -> Vec<SlotRef> {
    slots.iter().map(|i| p.slot(*i)).filter(|s| s.outer(c).is_some()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(named("contents"), Some(vec![0]));
        assert_eq!(named("container.53"), Some(vec![53]));
        assert_eq!(named("container.54"), None);
        assert_eq!(named("inventory.0"), Some(vec![9]));
        assert_eq!(named("enderchest.*").map(|l| (l[0], l.len())), Some((200, 27)));
        assert_eq!(named("mob.inventory.7"), Some(vec![307]));
        assert_eq!(named("armor.*"), Some(vec![103, 102, 101, 100, 105]));
        assert_eq!(named("hotbar.01"), None);
        assert_eq!(named("weapon.*"), Some(vec![98, 99]));
        assert_eq!(named(""), None);
    }
}
