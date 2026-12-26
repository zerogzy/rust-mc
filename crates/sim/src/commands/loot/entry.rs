//! 表、池、条目，照原版 26.3 `LootTable`、`LootPool`、`entries/*`。

use super::number::{Float, Int};
use super::read::{P, R, all, boolean, id, int, map, need, opt, unknown};
use super::{Cond, Env, Func, Item, Kind, Made};
use crate::commands::nbt::{Compound, Tag};
use crate::item::Stack;
use std::sync::Arc;

/// 收掷出来的物品。
pub(super) type Out<'x> = dyn FnMut(&mut Env, Item) + 'x;
type Make = Arc<dyn Fn(&mut Env, &mut Out<'_>) + Send + Sync>;

/// 展开后的一个选项（`LootPoolEntry`）：权重、选中时掉什么。
pub(super) struct Choice {
    weight: i32,
    pub make: Make,
}

/// 展开一个条目（`LootPoolEntryContainer.expand`），返回算不算成功。
pub(super) type Entry = Arc<dyn Fn(&mut Env, &mut Vec<Choice>) -> bool + Send + Sync>;

struct Pool {
    entries: Vec<Entry>,
    cond: Option<Cond>,
    modifier: Option<Func>,
    rolls: Int,
    bonus: Option<Float>,
}

/// `LootTable`
pub(crate) struct Table {
    /// 写在文件里的有 id。
    id: Option<String>,
    pub sequence: Option<String>,
    pools: Vec<Pool>,
    modifier: Option<Func>,
}

/// 过一遍修饰器再给下一个（`LootItemFunction.decorate`）。
fn through(e: &mut Env, f: Option<&Func>, i: Item, out: &mut Out) {
    let i = match f {
        Some(f) => f(e, i),
        None => i,
    };
    out(e, i);
}

impl Table {
    /// `getRandomItemsRaw`
    fn raw(&self, e: &mut Env, out: &mut Out) {
        let mut run = |e: &mut Env| {
            for p in &self.pools {
                p.roll(e, &mut |e, i| through(e, self.modifier.as_ref(), i, out));
            }
        };
        match &self.id {
            Some(id) => e.enter(Kind::Table, id, (), run),
            None => run(e),
        }
    }

    /// 全部掉落，按最大堆叠拆开（`getRandomItems`）。
    pub fn items(&self, e: &mut Env) -> Vec<Item> {
        let mut all = Vec::new();
        self.raw(e, &mut |_, i| split(i, &mut all));
        all
    }

    /// `fill`：`free` 是空格子。
    pub fn fill(&self, e: &mut Env, mut free: Vec<usize>) -> Vec<(usize, Stack)> {
        let mut list = self.items(e);
        shuffle(e, &mut free);
        shuffle_and_split(e, &mut list, free.len());
        let mut out = Vec::new();
        for i in list {
            let Some(at) = free.pop() else {
                world::log::warn("战利品放不下了");
                break;
            };
            out.extend(i.stack().map(|s| (at, s)));
        }
        out
    }
}

/// `LootTable.createStackSplitter`
pub(super) fn split(i: Item, out: &mut Vec<Item>) {
    let max = i.max_stack();
    if i.count < max {
        out.push(i);
        return;
    }
    let mut left = i.count;
    while left > 0 {
        let mut one = i.clone();
        one.count = left.min(max);
        left -= one.count;
        out.push(one);
    }
}

/// `Util.shuffle`
fn shuffle<T>(e: &mut Env, list: &mut [T]) {
    for i in (2..=list.len()).rev() {
        let to = e.rng.next_int_bounded(i as i32) as usize;
        list.swap(i - 1, to);
    }
}

/// `LootTable.shuffleAndSplitItems`
fn shuffle_and_split(e: &mut Env, list: &mut Vec<Item>, free: usize) {
    let (mut many, mut done): (Vec<Item>, Vec<Item>) = std::mem::take(list).into_iter().filter(|i| !i.empty()).partition(|i| i.count > 1);
    while free as i64 - done.len() as i64 - many.len() as i64 > 0 && !many.is_empty() {
        let n = e.between(0, many.len() as i32 - 1) as usize;
        let mut rest = many.remove(n);
        let mut part = rest.clone();
        part.count = e.between(1, rest.count / 2);
        rest.count -= part.count;
        for i in [rest, part] {
            if i.count > 1 && e.rng.next_boolean() { many.push(i) } else { done.push(i) }
        }
    }
    done.append(&mut many);
    shuffle(e, &mut done);
    *list = done;
}

impl Pool {
    /// `LootPool.addRandomItems`
    fn roll(&self, e: &mut Env, out: &mut Out) {
        if !self.cond.as_ref().is_none_or(|c| c(e)) {
            return;
        }
        let rolls = e.int(&self.rolls);
        let bonus = self.bonus.as_ref().map_or(0.0, |f| e.float(f)) * e.p.luck;
        for _ in 0..rolls.wrapping_add(bonus.floor() as i32) {
            self.one(e, &mut |e, i| through(e, self.modifier.as_ref(), i, out));
        }
    }

    /// `addRandomItem`
    fn one(&self, e: &mut Env, out: &mut Out) {
        let mut list = Vec::new();
        for entry in &self.entries {
            entry(e, &mut list);
        }
        list.retain(|c| c.weight > 0);
        let n = match list.len() {
            0 => return,
            1 => 0,
            _ => {
                let weights: Vec<i32> = list.iter().map(|c| c.weight).collect();
                match e.weighted(&weights) {
                    Some(n) => n,
                    None => return,
                }
            }
        };
        (list[n].make)(e, out);
    }
}

impl P<'_> {
    pub fn table(&self, t: &Tag, id: Option<&str>) -> R<Table> {
        let c = map(t)?;
        Ok(Table {
            id: id.map(str::to_string),
            sequence: opt(c, "random_sequence", super::read::id)?,
            pools: opt(c, "pools", |t| all(t, |t| self.pool(t)))?.unwrap_or_default(),
            modifier: self.modifier(c)?,
        })
    }

    fn pool(&self, t: &Tag) -> R<Pool> {
        let c = map(t)?;
        Ok(Pool {
            entries: self.entries(need(c, "entries")?)?,
            cond: self.condition(c)?,
            modifier: self.modifier(c)?,
            rolls: self.int(need(c, "rolls")?)?,
            bonus: opt(c, "bonus_rolls", |t| self.float(t))?,
        })
    }

    pub(super) fn entries(&self, t: &Tag) -> R<Vec<Entry>> {
        all(t, |t| self.entry(t))
    }

    /// 写在里面的表，或者 id。
    fn tables(&self, t: &Tag) -> R<Vec<Make>> {
        let direct = |t: &Tag| {
            let table = self.table(t, None)?;
            Ok(Arc::new(move |e: &mut Env, out: &mut Out<'_>| table.raw(e, out)) as Make)
        };
        let follow = |id: String| {
            Arc::new(move |e: &mut Env, out: &mut Out<'_>| {
                let book = e.book.clone();
                if let Some(Made::Table(t)) = book.loot.get(Kind::Table, &id, &book) {
                    t.raw(e, out);
                }
            }) as Make
        };
        self.holders(Kind::Table, t, direct, follow)
    }

    fn entry(&self, t: &Tag) -> R<Entry> {
        let c = map(t)?;
        let kind = self.kind(c, "type")?;
        let raw: Entry = match kind.as_str() {
            "alternatives" | "sequence" | "group" => {
                let list = opt(c, "children", |t| self.entries(t))?.unwrap_or_default();
                match kind.as_str() {
                    "alternatives" => Arc::new(move |e, out| list.iter().any(|x| x(e, out))),
                    "sequence" => Arc::new(move |e, out| list.iter().all(|x| x(e, out))),
                    _ => Arc::new(move |e, out| {
                        let mut last = true;
                        for x in &list {
                            last = x(e, out);
                        }
                        // 只有一个时就是它的结果
                        list.len() != 1 || last
                    }),
                }
            }
            k => {
                let makes = self.leaf(k, c)?;
                let weight = opt(c, "weight", int)?.unwrap_or(1);
                let quality = opt(c, "quality", int)?.unwrap_or(0);
                Arc::new(move |e, out| {
                    let weight = ((weight as f32 + quality as f32 * e.p.luck).floor() as i32).max(0);
                    out.extend(makes.iter().map(|m| Choice { weight, make: m.clone() }));
                    true
                })
            }
        };
        let (cond, modifier) = (self.condition(c)?, self.modifier(c)?);
        Ok(match (cond, modifier) {
            (None, None) => raw,
            (cond, modifier) => Arc::new(move |e, out| {
                if !cond.as_ref().is_none_or(|c| c(e)) {
                    return false;
                }
                let from = out.len();
                let ok = raw(e, out);
                if let Some(f) = &modifier {
                    for choice in &mut out[from..] {
                        let (f, inner) = (f.clone(), choice.make.clone());
                        choice.make = Arc::new(move |e, out| inner(e, &mut |e, i| through(e, Some(&f), i, out)));
                    }
                }
                ok
            }),
        })
    }

    /// 不再往下分的条目：有哪些选项。
    fn leaf(&self, kind: &str, c: &Compound) -> R<Vec<Make>> {
        let expand = || opt(c, "expand", boolean).map(|v| v.unwrap_or(false));
        // `ExpandableContainerBase`：展开时一个一个选项，不展开时一次全给
        let expanded = |list: Vec<Make>, yes: bool| -> Vec<Make> {
            if yes {
                return list;
            }
            vec![Arc::new(move |e, out| list.iter().for_each(|m| m(e, out)))]
        };
        let single = |id: String| Arc::new(move |e: &mut Env, out: &mut Out<'_>| out(e, Item::new(&id))) as Make;
        Ok(match kind {
            "empty" => vec![Arc::new(|_, _| {})],
            "item" => {
                let id = id(need(c, "name")?)?;
                self.item(&id)?;
                vec![single(id)]
            }
            "loot_table" => expanded(self.tables(need(c, "value")?)?, if self.old { false } else { expand()? }),
            "tag" => {
                // 旧写法是 `name`，里面只写标签的 id
                let list = match c.get("name").filter(|_| self.old && !c.contains_key("items")) {
                    Some(t) => self.items(&Tag::String(format!("#{}", id(t)?)))?,
                    None => self.items(need(c, "items")?)?,
                };
                expanded(list.into_iter().map(single).collect(), expand()?)
            }
            "slots" => {
                let from = self.slots(need(c, "slot_source")?)?;
                vec![Arc::new(move |e, out| {
                    for at in from(e) {
                        if let Some(s) = at.get(e.c) {
                            out(e, Item::of(&s));
                        }
                    }
                })]
            }
            // 容器里的东西（`contents`）、陶罐的陶片（`sherds`）：命令挖方块时才有
            "dynamic" => {
                let name = id(need(c, "name")?)?;
                vec![Arc::new(move |e, out| {
                    for i in dynamic(e, &name) {
                        out(e, i);
                    }
                })]
            }
            k => return unknown("loot_pool_entry_type", k),
        })
    }
}

/// `getDrops` 时方块自己加的掉落：潜影盒的 `contents`、陶罐的 `sherds`（空的一面是砖）。
fn dynamic(e: &Env, name: &str) -> Vec<Item> {
    let Some(b) = e.p.block_entity.and_then(|p| e.c.host.level().entities.get(&p)) else { return Vec::new() };
    let kind = e.p.block.map(crate::level::kind);
    match (name, kind) {
        ("minecraft:contents", Some(crate::level::Kind::Shulker)) => b.items.iter().flatten().map(Item::of).collect(),
        _ => Vec::new(),
    }
}
