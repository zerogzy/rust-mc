//! 物品修饰器，照原版 26.3 `world/level/storage/loot/functions`。
//!
//! 原版里没有内容的那几样照原版注册表里没有时的样子（design.md D6）：乐器、药水按写的 id 记到组件里。
//! 参考 Horizon 833aa39ae 的 `crates/horizon-client/src/game/administration/commands/execute.rs`。
//! 改动：名字和 NBT 从实际实体读取，动态文字仍在战利品上下文的世界解析。

use super::cond::Who;
use super::entry::split;
use super::item::HOLDING;
use super::number::Int;
use super::read::{P, R, all, boolean, float, id, int, list, map, need, opt, string, unknown};
use super::{Env, Item, Kind, Made};
use crate::commands::item_test::ItemPredicate;
use crate::commands::nbt::{Compound, Tag, merge};
use crate::commands::path::NbtPath;
use crate::commands::source::Source;
use crate::commands::{block_nbt, component, entity, entity_nbt, item_nbt};
use crate::components;
use std::sync::Arc;
use world::blocks::reg;

pub(crate) type Func = Arc<dyn Fn(&mut Env, Item) -> Item + Send + Sync>;

pub(super) fn follow(id: String) -> Func {
    Arc::new(move |e, i| {
        let keep = i.clone();
        e.follow(Kind::Modifier, &id, keep, |e, m| match m {
            Made::Func(f) => f(e, i),
            _ => i,
        })
    })
}

/// 依次过一遍。
fn chain(list: Vec<Func>) -> Func {
    Arc::new(move |e, i| list.iter().fold(i, |i, f| f(e, i)))
}

/// 染料的颜色（`DyeColor.textureDiffuseColor`），按编号。
const DYES: [i32; 16] =
    [16383998, 16351261, 13061821, 3847130, 16701501, 8439583, 15961002, 4673362, 10329495, 1481884, 8991416, 3949738, 8606770, 6192150, 11546150, 1908001];

/// `DyedItemColor.applyDyes`
fn mix(old: Option<i32>, dyes: &[i32]) -> i32 {
    let (mut sum, mut bright, mut n) = ([0; 3], 0, 0);
    for c in old.iter().chain(dyes) {
        let rgb = [c >> 16 & 255, c >> 8 & 255, c & 255];
        bright += rgb.iter().max().unwrap_or(&0);
        sum.iter_mut().zip(rgb).for_each(|(s, v)| *s += v);
        n += 1;
    }
    let mean = sum.map(|s| s / n);
    let (want, have) = (bright as f32 / n as f32, *mean.iter().max().unwrap_or(&0) as f32);
    let [r, g, b] = mean.map(|v| (v as f32 * want / have) as i32);
    r << 16 | g << 8 | b
}

// ---------------- 改列表 ----------------

/// `ListOperation`
enum Mode {
    All,
    Section(usize, Option<usize>),
    Insert(usize),
    Append,
}

impl Mode {
    fn read(c: &Compound, max: usize) -> R<Self> {
        let n = |k: &str| {
            let v = opt(c, k, int)?;
            v.map(|v| usize::try_from(v).map_err(|_| format!("Value must be non-negative: {v}"))).transpose()
        };
        Ok(match string(need(c, "mode")?)?.as_str() {
            "replace_all" => Mode::All,
            "replace_section" => {
                let size = n("size")?;
                if size.is_some_and(|s| s > max) {
                    return Err(format!("Size value too large: {}, max size is {max}", size.unwrap_or(0)));
                }
                Mode::Section(n("offset")?.unwrap_or(0), size)
            }
            "insert" => Mode::Insert(n("offset")?.unwrap_or(0)),
            "append" => Mode::Append,
            m => return Err(format!("Unknown element name:{m}")),
        })
    }

    fn apply(&self, old: Vec<Tag>, new: Vec<Tag>, max: usize) -> Vec<Tag> {
        let (at, cut) = match self {
            Mode::All => return new,
            Mode::Section(at, size) => (*at, size.unwrap_or(new.len())),
            Mode::Insert(at) => (*at, 0),
            Mode::Append => (old.len(), 0),
        };
        if at > old.len() {
            world::log::warn(format!("列表操作的位置 {at} 超过了长度 {}", old.len()));
            return old;
        }
        let end = (at + cut).min(old.len());
        if old.len() - (end - at) + new.len() > max {
            world::log::warn(format!("列表操作之后超过了 {max} 项"));
            return old;
        }
        let mut out = old;
        out.splice(at..end, new);
        out
    }
}

type Tags = Arc<dyn Fn(&mut Env) -> Vec<Tag> + Send + Sync>;
/// 旧的一列 → 新的一列。
type ListOp = Arc<dyn Fn(&mut Env, Vec<Tag>) -> Vec<Tag> + Send + Sync>;

/// `ListOperation.StandAlone`：`{values, mode…}`。
fn stand_alone(t: &Tag, max: usize, read: impl Fn(&Tag) -> R<Tags>) -> R<ListOp> {
    let c = map(t)?;
    let values = all(need(c, "values")?, read)?;
    let mode = Mode::read(c, max)?;
    Ok(Arc::new(move |e: &mut Env, old| {
        let new = values.iter().flat_map(|f| f(e)).collect();
        mode.apply(old, new, max)
    }))
}

fn fixed(t: Tag) -> Tags {
    Arc::new(move |_| vec![t.clone()])
}

/// 组件里的一个列表；没有是空的。
fn tags(c: &Compound, k: &str) -> Vec<Tag> {
    match c.get(k) {
        Some(Tag::List(l)) => l.clone(),
        _ => Vec::new(),
    }
}

fn listed(i: &Item, k: &str) -> Vec<Tag> {
    match i.get(k) {
        Some(Tag::List(l)) => l,
        _ => Vec::new(),
    }
}

/// `Filterable`：直接写的变成 `{raw}`。
fn page(t: &Tag) -> Tag {
    match t {
        Tag::Compound(c) if c.contains_key("raw") => t.clone(),
        t => Tag::Compound(Compound::from([("raw".to_string(), t.clone())])),
    }
}

// ---------------- 从哪里抄 ----------------

/// `LootContextArg`
#[derive(Clone, Copy)]
enum From {
    Entity(Who),
    Block,
    Tool,
}

impl From {
    fn read(t: &Tag, old: bool) -> R<Self> {
        let s = string(t)?;
        Ok(match s.as_str() {
            "block_entity" => From::Block,
            "tool" => From::Tool,
            // 1.21.1 的名字
            "killer" if old => From::Entity(Who::Attacker),
            "direct_killer" if old => From::Entity(Who::DirectAttacker),
            "killer_player" | "last_damage_player" if old => From::Entity(Who::AttackingPlayer),
            _ => From::Entity(Who::read(t)?),
        })
    }
}

type Data = Arc<dyn Fn(&mut Env) -> Option<Tag> + Send + Sync>;

impl Env<'_, '_> {
    /// 方块实体的 NBT（`saveWithFullMetadata`）。
    fn block_data(&mut self) -> Option<Compound> {
        let p = self.p.block_entity?;
        let mut got = None;
        self.c.host.edit(&mut |e| got = block_nbt::save(e, p));
        got
    }

    /// 实体、方块实体的自定义名字；外层 None = 没有这个目标。
    fn custom_name(&mut self, from: From) -> Option<Option<Tag>> {
        match from {
            From::Entity(w) => {
                let who = self.who(w)?;
                self.read_entity(who, |c, _| entity_nbt::save(c.cmds, c.host, who).and_then(|c| c.get("CustomName").cloned()))
            }
            From::Block => Some(self.block_data()?.get("CustomName").cloned()),
            From::Tool => None,
        }
    }

    /// `SetNameFunction.createResolver`：给了实体的，拿它当执行者把文字算好；没有要算的原样留着。
    fn resolve(&mut self, who: Option<Who>, t: &Tag) -> Tag {
        fn live(t: &Tag) -> bool {
            match t {
                Tag::Compound(c) => ["selector", "score", "nbt"].iter().any(|k| c.contains_key(*k)) || c.values().any(live),
                Tag::List(l) => l.iter().any(live),
                _ => false,
            }
        }
        let Some(who) = who.and_then(|w| self.who(w)).filter(|_| live(t)) else { return t.clone() };
        let Some(e) = self.read_entity(who, |_, e| e) else { return t.clone() };
        let s = Source::server(self.c.host).at(&e).with(|s| s.entity = Some(who));
        match component::resolve(self.c, &s, t) {
            Ok(text) => components::of_json(&text.to_json()),
            Err(_) => {
                world::log::warn(format!("战利品里的文字算不出来：{t}"));
                t.clone()
            }
        }
    }
}

fn text(t: &Tag) -> R<Tag> {
    components::check("minecraft:custom_name", t.clone())
}

fn holding(t: &Tag) -> R<String> {
    let id = id(t)?;
    if HOLDING.contains(&id.as_str()) { Ok(id) } else { Err("No items in component".into()) }
}

impl P<'_> {
    pub fn func(&self, t: &Tag) -> R<Func> {
        self.holder(Kind::Modifier, t, |t| self.func_direct(t), follow)
    }

    /// 别的东西上的 `modifier` 字段；旧写法是列表 `functions`。
    pub fn modifier(&self, c: &Compound) -> R<Option<Func>> {
        if let Some(t) = c.get("functions").filter(|_| self.old) {
            return Ok(Some(chain(all(t, |t| self.func(t))?)));
        }
        opt(c, "modifier", |t| self.func(t))
    }

    pub fn func_direct(&self, t: &Tag) -> R<Func> {
        // 直接写一列就是 `sequence`
        if let Tag::List(_) = t {
            return Ok(chain(self.holders(Kind::Modifier, t, |t| self.func_direct(t), follow)?));
        }
        let c = map(t)?;
        let kind = self.kind(c, "function")?;
        let f = self.func_kind(&kind, c)?;
        Ok(match self.condition(c)? {
            Some(cond) => Arc::new(move |e, i| if cond(e) { f(e, i) } else { i }),
            None => f,
        })
    }

    fn options(&self, c: &Compound, dir: &str) -> R<Option<Vec<String>>> {
        opt(c, "options", |t| self.set(dir, t))
    }

    fn func_kind(&self, kind: &str, c: &Compound) -> R<Func> {
        let who = || opt(c, "entity", Who::read);
        Ok(match kind {
            "sequence" => chain(self.holders(Kind::Modifier, need(c, "functions")?, |t| self.func_direct(t), follow)?),
            "reference" if self.old => follow(id(need(c, "name")?)?),
            "discard" => Arc::new(|_, mut i| {
                i.count = 0;
                i
            }),
            "filtered" => {
                let test = ItemPredicate::read(need(c, "item_filter")?, self.book)?;
                let yes = opt(c, if self.old && c.contains_key("modifier") { "modifier" } else { "on_pass" }, |t| self.func(t))?;
                let no = opt(c, "on_fail", |t| self.func(t))?;
                Arc::new(move |e, i| match if i.fits(&test) { &yes } else { &no } {
                    Some(f) => f(e, i),
                    None => i,
                })
            }

            // ---- 个数 ----
            "set_count" => {
                let (count, add) = (self.int(need(c, "count")?)?, opt(c, "add", boolean)?.unwrap_or(false));
                Arc::new(move |e, mut i| {
                    let base = if add { i.count } else { 0 };
                    i.count = base.wrapping_add(e.int(&count));
                    i
                })
            }
            "limit_count" => {
                let limit = self.limit(need(c, "limit")?)?;
                Arc::new(move |e, mut i| {
                    i.count = limit(e, i.count);
                    i
                })
            }
            "explosion_decay" => Arc::new(|e, mut i| {
                if let Some(r) = e.p.radius {
                    let p = 1.0 / r;
                    i.count = (0..i.count).filter(|_| e.rng.next_float() <= p).count() as i32;
                }
                i
            }),
            "apply_bonus" => self.apply_bonus(c)?,
            "enchanted_count_increase" => {
                let enchantment = id(need(c, "enchantment")?)?;
                let (count, limit) = (self.float(need(c, "count")?)?, opt(c, "limit", int)?.unwrap_or(0));
                Arc::new(move |e, mut i| {
                    let level = e.killer_level(&enchantment).unwrap_or(0);
                    if level != 0 {
                        let more = level as f32 * e.float(&count);
                        i.count = i.count.wrapping_add((more + 0.5).floor() as i32);
                        if limit > 0 {
                            i.count = i.count.min(limit);
                        }
                    }
                    i
                })
            }

            // ---- 换物品 ----
            "set_item" => {
                let to = id(need(c, "item")?)?;
                self.item(&to)?;
                Arc::new(move |_, i| i.transmute(&to))
            }
            "furnace_smelt" => {
                let use_count = opt(c, "use_input_count", boolean)?.unwrap_or(true);
                Arc::new(move |e, i| {
                    if i.empty() {
                        return i;
                    }
                    let Some((to, n)) = e.book.loot.smelted(&i.id) else {
                        world::log::warn(format!("没有把 {} 烧成别的的配方", i.id));
                        return i;
                    };
                    let mut out = Item::new(&to);
                    out.count = (if use_count { i.count } else { 1 } * n).min(out.max_stack());
                    out
                })
            }

            // ---- 附魔 ----
            "enchant_with_levels" => {
                let (levels, options) = (self.int(need(c, "levels")?)?, self.options(c, "enchantment")?);
                let cost = opt(c, "include_additional_cost_component", boolean)?.unwrap_or(false);
                Arc::new(move |e, i| {
                    let levels = e.int(&levels);
                    let mut out = e.enchant_with_levels(i, levels, options.as_deref());
                    if cost && e.p.trade && !out.empty() && levels > 0 {
                        out.set(super::trade::ADDITIONAL_TRADE_COST, Some(Tag::Int(levels)));
                    }
                    out
                })
            }
            "enchant_randomly" => {
                let (options, only) = (self.options(c, "enchantment")?, opt(c, "only_compatible", boolean)?.unwrap_or(true));
                let cost = opt(c, "include_additional_cost_component", boolean)?.unwrap_or(false);
                Arc::new(move |e, i| e.enchant_randomly(i, options.as_deref(), only, cost))
            }
            "set_enchantments" => {
                let one = |(k, t): (&String, &Tag)| {
                    let id = crate::commands::full_id(k);
                    if !self.book.knows_enchantment(&id) {
                        return Err(format!("Failed to get element {id}"));
                    }
                    Ok((id, self.int(t)?))
                };
                let list = opt(c, "enchantments", |t| map(t)?.iter().map(one).collect::<R<Vec<_>>>())?.unwrap_or_default();
                let add = opt(c, "add", boolean)?.unwrap_or(false);
                Arc::new(move |e, i| {
                    let mut i = super::ench::book(i, true);
                    let key = super::ench::component(&i);
                    if i.get(key).is_none() {
                        return i;
                    }
                    for (id, level) in &list {
                        let old = if add { super::item::level(i.get(key).as_ref(), id) } else { 0 };
                        let level = old.wrapping_add(e.int(level)).clamp(0, 255);
                        i.edit(key, |c| {
                            if level > 0 { c.insert(id.clone(), Tag::Int(level)) } else { c.remove(id) };
                        });
                    }
                    i
                })
            }

            // ---- 组件 ----
            "set_components" => {
                let c = map(need(c, "components")?)?;
                for (k, t) in c {
                    let id = crate::commands::full_id(k.strip_prefix('!').unwrap_or(k));
                    if !components::is_component(&id) {
                        return unknown("data_component_type", &id);
                    }
                    if !k.starts_with('!') {
                        self.book.check(&id, t.clone())?;
                    }
                }
                let patch = item_nbt::patch(c);
                Arc::new(move |_, mut i| {
                    i.apply(&patch);
                    i
                })
            }
            "copy_components" => self.copy_components(c)?,
            "set_custom_data" => {
                let Tag::Compound(more) = components::check("minecraft:custom_data", need(c, "tag")?.clone())? else { return Err("Not a map".into()) };
                Arc::new(move |_, mut i| {
                    custom_data(&mut i, |t| {
                        if let Tag::Compound(c) = t {
                            merge(c, &more);
                        }
                    });
                    i
                })
            }
            "copy_custom_data" => self.copy_custom_data(c)?,
            "set_damage" => {
                let (damage, add) = (self.float(need(c, "damage")?)?, opt(c, "add", boolean)?.unwrap_or(false));
                Arc::new(move |e, mut i| {
                    let max = i.int("minecraft:max_damage").unwrap_or(0);
                    if max <= 0 || i.get("minecraft:unbreakable").is_some() || i.get("minecraft:damage").is_none() {
                        world::log::warn(format!("{} 不会坏，设不了耐久", i.id));
                        return i;
                    }
                    let base = if add { 1.0 - i.int("minecraft:damage").unwrap_or(0) as f32 / max as f32 } else { 0.0 };
                    let worn = 1.0 - (e.float(&damage) + base).clamp(0.0, 1.0);
                    i.set("minecraft:damage", Some(Tag::Int((worn * max as f32).floor() as i32)));
                    i
                })
            }
            "set_attributes" => self.set_attributes(c)?,
            "set_name" => {
                let (name, who) = (opt(c, "name", text)?, who()?);
                let key = match opt(c, "target", string)?.as_deref() {
                    None | Some("custom_name") => "minecraft:custom_name",
                    Some("item_name") => "minecraft:item_name",
                    Some(s) => return Err(format!("Unknown element name:{s}")),
                };
                Arc::new(move |e, mut i| {
                    if let Some(name) = &name {
                        let name = e.resolve(who, name);
                        i.set(key, Some(name));
                    }
                    i
                })
            }
            "copy_name" => {
                // 1.21.1 的 `source: this|killer|…|block_entity`
                let from = From::read(need(c, "source")?, self.old)?;
                Arc::new(move |e, mut i| {
                    if let Some(name) = e.custom_name(from) {
                        i.set("minecraft:custom_name", name);
                    }
                    i
                })
            }
            "set_lore" => {
                let (lore, mode, who) = (all(need(c, "lore")?, text)?, Mode::read(c, 256)?, who()?);
                Arc::new(move |e, mut i| {
                    let new = lore.iter().map(|t| e.resolve(who, t)).collect();
                    let old = listed(&i, "minecraft:lore");
                    i.set("minecraft:lore", Some(Tag::List(mode.apply(old, new, 256))));
                    i
                })
            }
            "copy_state" => {
                let block = id(need(c, "block")?)?;
                let props = all(need(c, "properties")?, string)?;
                Arc::new(move |e, mut i| {
                    let Some(b) = e.p.block else { return i };
                    // 编解码时就把方块没有的属性去掉了
                    let known = reg().find(&block).is_some_and(|d| props.iter().any(|p| d.props.iter().any(|x| x.name == p)));
                    let now: Vec<(String, Tag)> = props.iter().filter(|_| known).filter_map(|p| Some((p.clone(), Tag::String(reg().get(b, p)?.to_string())))).collect();
                    i.edit("minecraft:block_state", |c| c.extend(now));
                    i
                })
            }
            "set_loot_table" => {
                let table = id(need(c, "loot_table_id").or_else(|e| c.get("name").filter(|_| self.old).ok_or(e))?)?;
                let seed = opt(c, "seed", |t| Ok(t.as_i64()))?.unwrap_or(0);
                let mut v = Compound::from([("loot_table".to_string(), Tag::String(table))]);
                if seed != 0 {
                    v.insert("seed".into(), Tag::Long(seed));
                }
                Arc::new(move |_, mut i| {
                    if !i.empty() {
                        i.set("minecraft:container_loot", Some(Tag::Compound(v.clone())));
                    }
                    i
                })
            }
            "set_contents" => {
                let (key, entries) = (holding(need(c, "component")?)?, self.entries(need(c, "entries")?)?);
                Arc::new(move |e, mut i| {
                    if i.empty() {
                        return i;
                    }
                    let mut made = Vec::new();
                    for entry in &entries {
                        let mut choices = Vec::new();
                        entry(e, &mut choices);
                        for c in choices {
                            (c.make)(e,&mut |_, i| split(i, &mut made));
                        }
                    }
                    i.put_inside(&key, made.into_iter().map(Some).collect());
                    i
                })
            }
            "modify_contents" => {
                let (key, f) = (holding(need(c, "component")?)?, self.func(need(c, "modifier")?)?);
                Arc::new(move |e, mut i| {
                    if i.empty() || i.get(&key).is_none() {
                        return i;
                    }
                    let one = |i: Option<Item>| {
                        let mut i = f(e, i.filter(|i| !i.empty())?);
                        i.count = i.count.min(i.max_stack());
                        Some(i)
                    };
                    let list = i.inside(&key).into_iter().map(one).collect();
                    i.put_inside(&key, list);
                    i
                })
            }
            "toggle_tooltips" => {
                let one = |(k, t): (&String, &Tag)| {
                    let id = crate::commands::full_id(k);
                    if components::is_component(&id) { Ok((id, boolean(t)?)) } else { unknown("data_component_type", &id) }
                };
                let toggles = map(need(c, "toggles")?)?.iter().map(one).collect::<R<Vec<_>>>()?;
                Arc::new(move |_, mut i| {
                    i.edit("minecraft:tooltip_display", |c| {
                        let mut hidden = tags(c, "hidden_components");
                        for (id, show) in &toggles {
                            hidden.retain(|t| t.as_str() != Some(id));
                            if !show {
                                hidden.push(Tag::String(id.clone()));
                            }
                        }
                        c.insert("hidden_components".into(), Tag::List(hidden));
                    });
                    i
                })
            }
            "set_custom_model_data" => {
                let max = i32::MAX as usize;
                let floats = opt(c, "floats", |t| {
                    stand_alone(t, max, |t| {
                        let f = self.float(t)?;
                        Ok(Arc::new(move |e: &mut Env| vec![Tag::Float(e.float(&f))]) as Tags)
                    })
                })?;
                let flags = opt(c, "flags", |t| stand_alone(t, max, |t| Ok(fixed(Tag::Byte(boolean(t)? as i8)))))?;
                let strings = opt(c, "strings", |t| stand_alone(t, max, |t| Ok(fixed(Tag::String(string(t)?)))))?;
                let colors = opt(c, "colors", |t| {
                    stand_alone(t, max, |t| {
                        // 也可以写成 `[红, 绿, 蓝]`，都是 0..1
                        if let Tag::List(l) = t {
                            let [r, g, b] = &l[..] else { return Err(format!("Not a color: {t}")) };
                            let part = |t: &Tag| Ok::<_, String>((float(t)? * 255.0).floor() as i32 & 255);
                            return Ok(fixed(Tag::Int(part(r)? << 16 | part(g)? << 8 | part(b)?)));
                        }
                        let f = self.int(t)?;
                        Ok(Arc::new(move |e: &mut Env| vec![Tag::Int(e.int(&f))]) as Tags)
                    })
                })?;
                Arc::new(move |e, mut i| {
                    let mut c = i.get("minecraft:custom_model_data").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
                    let mut put = |k: &str, new: Option<Vec<Tag>>| new.map(|l| c.insert(k.into(), Tag::List(l)));
                    let old = i.get("minecraft:custom_model_data").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
                    put("floats", floats.as_ref().map(|f| f(e, tags(&old, "floats"))));
                    put("flags", flags.as_ref().map(|f| f(e, tags(&old, "flags"))));
                    put("strings", strings.as_ref().map(|f| f(e, tags(&old, "strings"))));
                    put("colors", colors.as_ref().map(|f| f(e, tags(&old, "colors"))));
                    i.set("minecraft:custom_model_data", Some(Tag::Compound(c)));
                    i
                })
            }
            _ => return self.func_content(kind, c),
        })
    }

    /// 只改某一种物品的内容的那些：炖菜、药水、旗帜、书、烟花、乐器……
    fn func_content(&self, kind: &str, c: &Compound) -> R<Func> {
        /// 改一个装着几项的组件里的几个键。
        fn put(key: &'static str, empty: Compound, new: Vec<(&'static str, Option<Tag>)>) -> Func {
            Arc::new(move |_, mut i| {
                i.edit(key, |c| {
                    for (k, v) in &empty {
                        c.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                    c.extend(new.iter().filter_map(|(k, v)| Some((k.to_string(), v.clone()?))));
                });
                i
            })
        }
        /// `WrittenBookContent.EMPTY`
        fn book() -> Compound {
            Compound::from([("title".to_string(), page(&Tag::String(String::new()))), ("author".to_string(), Tag::String(String::new()))])
        }
        let ints = |k: &str| opt(c, k, |t| Ok(Tag::List(all(t, |t| Ok(Tag::Int(int(t)?)))?)));
        let within = |k: &str, max: i32| {
            opt(c, k, |t| {
                let v = int(t)?;
                if (0..=max).contains(&v) { Ok(Tag::Int(v)) } else { Err(format!("Value {v} outside of range [0:{max}]")) }
            })
        };
        Ok(match kind {
            "exploration_map" => super::explore::read(c)?,
            "set_stew_effect" => {
                let one = |t: &Tag| {
                    let c = map(t)?;
                    let id = id(need(c, "type")?)?;
                    if !crate::commands::ids::vanilla(crate::commands::ids::Registry::Effect, &id) {
                        return unknown("mob_effect", &id);
                    }
                    Ok((id, self.int(need(c, "duration")?)?))
                };
                let effects: Vec<(String, Int)> = opt(c, "effects", |t| all(t, one))?.unwrap_or_default();
                Arc::new(move |e, mut i| {
                    if !i.is("suspicious_stew") || effects.is_empty() {
                        return i;
                    }
                    let (id, ticks) = &effects[e.rng.next_int_bounded(effects.len() as i32) as usize];
                    let mut ticks = e.int(ticks);
                    if !["minecraft:instant_health", "minecraft:instant_damage", "minecraft:saturation"].contains(&id.as_str()) {
                        ticks = ticks.wrapping_mul(20);
                    }
                    let mut list = listed(&i, "minecraft:suspicious_stew_effects");
                    let mut one = Compound::from([("id".to_string(), Tag::String(id.clone()))]);
                    // 160 是默认值，不写出来
                    if ticks != 160 {
                        one.insert("duration".into(), Tag::Int(ticks));
                    }
                    list.push(Tag::Compound(one));
                    i.set("minecraft:suspicious_stew_effects", Some(Tag::List(list)));
                    i
                })
            }
            "set_potion" => {
                let id = id(need(c, "id")?)?;
                if crate::alchemy::any() && crate::alchemy::Potion::parse(&id).is_none() {
                    return Err(format!("Failed to get element {id}"));
                }
                put("minecraft:potion_contents", Compound::new(), vec![("potion", Some(Tag::String(id)))])
            }
            "set_random_potion" => {
                // 没写就从登记过的全部里抽；没有模组登记药水时是空的，什么都不做
                let options = match self.options(c, "potion")? {
                    Some(l) => l,
                    None => crate::alchemy::all().map(|p| p.get().id.as_str().to_string()).collect(),
                };
                Arc::new(move |e, mut i| {
                    if !options.is_empty() {
                        let id = options[e.rng.next_int_bounded(options.len() as i32) as usize].clone();
                        i.edit("minecraft:potion_contents", |c| {
                            c.insert("potion".into(), Tag::String(id));
                        });
                    }
                    i
                })
            }
            "set_instrument" => {
                let options = self.set("instrument", need(c, "options")?)?;
                Arc::new(move |e, mut i| {
                    if !options.is_empty() {
                        let id = options[e.rng.next_int_bounded(options.len() as i32) as usize].clone();
                        i.set("minecraft:instrument", Some(Tag::String(id)));
                    }
                    i
                })
            }
            "set_random_dyes" => {
                let n = self.int(need(c, "number_of_dyes")?)?;
                Arc::new(move |e, mut i| {
                    let n = e.int(&n);
                    if n <= 0 {
                        return i;
                    }
                    let dyes: Vec<i32> = (0..n).map(|_| DYES[e.rng.next_int_bounded(16) as usize]).collect();
                    let color = mix(i.int("minecraft:dyed_color"), &dyes);
                    i.count = 1;
                    i.set("minecraft:dyed_color", Some(Tag::Int(color)));
                    i
                })
            }
            "set_banner_pattern" => {
                let one = |t: &Tag| {
                    let c = map(t)?;
                    need(c, "pattern")?;
                    let color = string(need(c, "color")?)?;
                    if crate::commands::block_nbt::DYES.contains(&color.as_str()) { Ok(t.clone()) } else { Err(format!("Unknown element name:{color}")) }
                };
                let (patterns, append) = (all(need(c, "patterns")?, one)?, boolean(need(c, "append")?)?);
                Arc::new(move |_, mut i| {
                    let mut l = if append { listed(&i, "minecraft:banner_patterns") } else { Vec::new() };
                    l.extend(patterns.iter().cloned());
                    i.set("minecraft:banner_patterns", Some(Tag::List(l)));
                    i
                })
            }
            "fill_player_head" => {
                let who = Who::read(need(c, "entity")?)?;
                Arc::new(move |e, mut i| {
                    let player = e.who(who).filter(|p| i.is("player_head") && p.is_player());
                    if let Some(name) = player.and_then(|p| e.read_entity(p, |c, _| entity::plain_name(c.cmds, c.host, p))) {
                        i.set("minecraft:profile", Some(Tag::Compound(Compound::from([("name".to_string(), Tag::String(name))]))));
                    }
                    i
                })
            }
            "set_fireworks" => {
                let more = opt(c, "explosions", |t| {
                    stand_alone(t, 256, |t| {
                        need(map(t)?, "shape")?;
                        Ok(fixed(t.clone()))
                    })
                })?;
                let flight = within("flight_duration", 255)?;
                Arc::new(move |e, mut i| {
                    i.edit("minecraft:fireworks", |c| {
                        if let Some(f) = &more {
                            let new = f(e, tags(c, "explosions"));
                            c.insert("explosions".into(), Tag::List(new));
                        }
                        c.extend(flight.iter().map(|v| ("flight_duration".to_string(), v.clone())));
                    });
                    i
                })
            }
            "set_firework_explosion" => {
                let flag = |k: &str| opt(c, k, |t| Ok(Tag::Byte(boolean(t)? as i8)));
                let shape = opt(c, "shape", |t| {
                    let s = string(t)?;
                    if ["small_ball", "large_ball", "star", "creeper", "burst"].contains(&s.as_str()) { Ok(Tag::String(s)) } else { Err(format!("Unknown element name:{s}")) }
                })?;
                let new = vec![("shape", shape), ("colors", ints("colors")?), ("fade_colors", ints("fade_colors")?), ("has_trail", flag("trail")?), ("has_twinkle", flag("twinkle")?)];
                put("minecraft:firework_explosion", Compound::from([("shape".to_string(), Tag::String("small_ball".into()))]), new)
            }
            "set_book_cover" => {
                let title = opt(c, "title", |t| Ok(page(t)))?;
                let long = title.as_ref().and_then(|t| t.as_compound()?.get("raw")?.as_str().map(|s| s.encode_utf16().count() > 32));
                if long == Some(true) {
                    return Err("String is too long, must be at most 32".into());
                }
                let author = opt(c, "author", |t| string(t).map(Tag::String))?;
                put("minecraft:written_book_content", book(), vec![("title", title), ("author", author), ("generation", within("generation", 3)?)])
            }
            "set_written_book_pages" | "set_writable_book_pages" => {
                let written = kind == "set_written_book_pages";
                let max = if written { i32::MAX as usize } else { 100 };
                let pages: Vec<Tag> = list(need(c, "pages")?)?.iter().map(page).collect();
                if pages.len() > max {
                    return Err(format!("List is too long: {}, expected range [0-{max}]", pages.len()));
                }
                let mode = Mode::read(c, max)?;
                let (key, empty) = if written { ("minecraft:written_book_content", book()) } else { ("minecraft:writable_book_content", Compound::new()) };
                Arc::new(move |_, mut i| {
                    i.edit(key, |c| {
                        for (k, v) in &empty {
                            c.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                        let new = mode.apply(tags(c, "pages"), pages.clone(), max);
                        c.insert("pages".into(), Tag::List(new));
                    });
                    i
                })
            }
            "set_ominous_bottle_amplifier" => {
                let f = self.int(need(c, "amplifier")?)?;
                Arc::new(move |e, mut i| {
                    let v = e.int(&f).clamp(0, 4);
                    i.set("minecraft:ominous_bottle_amplifier", Some(Tag::Int(v)));
                    i
                })
            }
            k => return unknown("loot_function_type", k),
        })
    }

    /// `ApplyBonusCount`
    fn apply_bonus(&self, c: &Compound) -> R<Func> {
        enum Formula {
            Binomial(i32, f32),
            Ore,
            Uniform(i32),
        }
        let enchantment = id(need(c, "enchantment")?)?;
        let kind = id(need(c, "formula")?)?;
        let part = |k: &str| need(map(need(c, "parameters")?)?, k);
        let formula = match kind.as_str() {
            "minecraft:binomial_with_bonus_count" => Formula::Binomial(int(part("extra")?)?, float(part("probability")?)?),
            "minecraft:ore_drops" => Formula::Ore,
            "minecraft:uniform_bonus_count" => Formula::Uniform(int(part("bonusMultiplier")?)?),
            k => return Err(format!("No formula type with id: '{k}'")),
        };
        Ok(Arc::new(move |e, mut i| {
            let Some(level) = e.tool_level(&enchantment) else { return i };
            i.count = match &formula {
                Formula::Binomial(extra, p) => i.count + (0..level + extra).filter(|_| e.rng.next_float() < *p).count() as i32,
                Formula::Ore if level > 0 => i.count * (e.rng.next_int_bounded(level + 2) - 1).max(0).wrapping_add(1),
                Formula::Ore => i.count,
                Formula::Uniform(more) => i.count + e.rng.next_int_bounded(more * level + 1),
            };
            i
        }))
    }

    /// `SetAttributesFunction`
    fn set_attributes(&self, c: &Compound) -> R<Func> {
        const SLOTS: [&str; 11] = ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];
        let one = |t: &Tag| {
            let c = map(t)?;
            let slots = match need(c, "slot")? {
                t @ Tag::List(_) => all(t, string)?,
                t => vec![string(t)?],
            };
            if slots.is_empty() {
                return Err("List must have contents".into());
            }
            if let Some(s) = slots.iter().find(|s| !SLOTS.contains(&s.as_str())) {
                return Err(format!("Unknown element name:{s}"));
            }
            let operation = string(need(c, "operation")?)?;
            if !["add_value", "add_multiplied_base", "add_multiplied_total"].contains(&operation.as_str()) {
                return Err(format!("Unknown element name:{operation}"));
            }
            Ok((id(need(c, "id")?)?, id(need(c, "attribute")?)?, operation, self.float(need(c, "amount")?)?, slots))
        };
        let (list, replace) = (all(need(c, "modifiers")?, one)?, opt(c, "replace", boolean)?.unwrap_or(true));
        Ok(Arc::new(move |e, mut i| {
            let mut out = if replace { Vec::new() } else { listed(&i, "minecraft:attribute_modifiers") };
            for (id, attribute, operation, amount, slots) in &list {
                let slot = &slots[e.rng.next_int_bounded(slots.len() as i32) as usize];
                let amount = e.float(amount) as f64;
                out.retain(|t| {
                    let is = |k: &str, v: &str| t.as_compound().and_then(|c| c.get(k)?.as_str()).is_some_and(|s| crate::commands::full_id(s) == v);
                    !(is("type", attribute) && is("id", id))
                });
                let mut one = Compound::from([
                    ("type".to_string(), Tag::String(attribute.clone())),
                    ("id".to_string(), Tag::String(id.clone())),
                    ("amount".to_string(), Tag::Double(amount)),
                    ("operation".to_string(), Tag::String(operation.clone())),
                ]);
                if slot != "any" {
                    one.insert("slot".into(), Tag::String(slot.clone()));
                }
                out.push(Tag::Compound(one));
            }
            i.set("minecraft:attribute_modifiers", Some(Tag::List(out)));
            i
        }))
    }

    /// `CopyComponentsFunction`。引擎的实体、方块实体不带组件：方块实体只有名字和装着的东西。
    fn copy_components(&self, c: &Compound) -> R<Func> {
        let from = From::read(need(c, "source")?, self.old)?;
        let ids = |k: &str| {
            opt(c, k, |t| {
                all(t, |t| {
                    let id = id(t)?;
                    if components::is_component(&id) { Ok(id) } else { unknown("data_component_type", &id) }
                })
            })
        };
        let (include, exclude) = (ids("include")?, ids("exclude")?);
        Ok(Arc::new(move |e, mut i| {
            let have = match from {
                From::Tool => match &e.p.tool {
                    Some(Some(s)) => {
                        let mut all = components::of_stack(s);
                        // 工具的全部组件都抄，写明要哪些时连默认的也要
                        for k in include.iter().flatten() {
                            all.entry(k.clone()).or_insert_with(|| components::get(s, k));
                        }
                        all
                    }
                    _ => return i,
                },
                From::Block => {
                    let name = e.custom_name(from).flatten();
                    let items: Vec<Option<Item>> = match e.p.block_entity.and_then(|p| e.c.host.level().entities.get(&p)) {
                        Some(b) => b.items.iter().map(|s| s.as_ref().map(Item::of)).collect(),
                        None => return i,
                    };
                    let mut holder = Item::new("minecraft:air");
                    holder.put_inside(HOLDING[0], items);
                    let mut all = components::Patch::new();
                    all.extend(name.map(|n| ("minecraft:custom_name".to_string(), Some(n))));
                    all.extend(holder.get(HOLDING[0]).map(|t| (HOLDING[0].to_string(), Some(t))));
                    all
                }
                From::Entity(_) => {
                    let name = e.custom_name(from).flatten();
                    name.map(|n| ("minecraft:custom_name".to_string(), Some(n))).into_iter().collect()
                }
            };
            for (k, v) in have {
                if v.is_some() && include.as_ref().is_none_or(|l| l.contains(&k)) && !exclude.as_ref().is_some_and(|l| l.contains(&k)) {
                    i.set(&k, v);
                }
            }
            i
        }))
    }

    /// `NbtProviders`：目标的名字，或者 `{type: storage, source}`、`{type: context, target}`。
    fn data(&self, t: &Tag) -> R<Data> {
        let context = |t: &Tag| -> R<Data> {
            Ok(match From::read(t, self.old)? {
                From::Entity(w) => Arc::new(move |e| {
                    let who = e.who(w)?;
                    e.read_entity(who, |c, _| entity_nbt::for_test(c.cmds, c.host, who)).flatten().map(Tag::Compound)
                }),
                From::Block => Arc::new(|e| e.block_data().map(Tag::Compound)),
                From::Tool => return Err("Unknown element name:tool".into()),
            })
        };
        if t.as_str().is_some() {
            return context(t);
        }
        let c = map(t)?;
        match self.kind(c, "type")?.as_str() {
            "storage" => {
                let id = id(need(c, "source")?)?;
                Ok(Arc::new(move |e| Some(e.c.cmds.storage.get(&id).cloned().unwrap_or_else(Tag::compound))))
            }
            "context" => context(need(c, "target")?),
            k => unknown("loot_nbt_provider_type", k),
        }
    }

    /// `CopyCustomDataFunction`
    fn copy_custom_data(&self, c: &Compound) -> R<Func> {
        #[derive(Clone, Copy)]
        enum Op {
            Replace,
            Append,
            Merge,
        }
        let from = self.data(need(c, "source")?)?;
        let path = |t: &Tag| {
            let s = string(t)?;
            NbtPath::parse(&s).map_err(|_| format!("Failed to parse path {s}"))
        };
        let ops = all(need(c, "ops")?, |t| {
            let c = map(t)?;
            let op = match string(need(c, "op")?)?.as_str() {
                "replace" => Op::Replace,
                "append" => Op::Append,
                "merge" => Op::Merge,
                s => return Err(format!("Unknown element name:{s}")),
            };
            Ok((path(need(c, "source")?)?, path(need(c, "target")?)?, op))
        })?;
        Ok(Arc::new(move |e, mut i| {
            let Some(data) = from(e) else { return i };
            custom_data(&mut i, |to| {
                for (source, target, op) in &ops {
                    // 没找到、放不进去的跳过
                    let Ok(found) = source.get(&data) else { continue };
                    let Some(last) = found.last() else { continue };
                    let _ = match op {
                        Op::Replace => target.set(to, last),
                        Op::Append => target.insert(to, -1, &found),
                        Op::Merge => found.iter().filter_map(Tag::as_compound).try_fold(0, |n, c| Ok(n + target.merge(to, c)?)),
                    };
                }
            });
            i
        }))
    }
}

/// 改 `custom_data`；改完是空的就去掉（`CustomData.set`）。
fn custom_data(i: &mut Item, f: impl FnOnce(&mut Tag)) {
    let mut t = i.get("minecraft:custom_data").filter(|t| t.as_compound().is_some()).unwrap_or_else(Tag::compound);
    f(&mut t);
    let empty = t.as_compound().is_none_or(|c| c.is_empty());
    i.set("minecraft:custom_data", (!empty).then_some(t));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(l: &[i32]) -> Vec<Tag> {
        l.iter().map(|v| Tag::Int(*v)).collect()
    }

    #[test]
    fn list_operations() {
        let run = |m: Mode, max| m.apply(tags(&[1, 2, 3]), tags(&[8, 9]), max);
        assert_eq!(run(Mode::All, 9), tags(&[8, 9]));
        assert_eq!(run(Mode::Section(1, None), 9), tags(&[1, 8, 9]));
        assert_eq!(run(Mode::Section(0, Some(1)), 9), tags(&[8, 9, 2, 3]));
        assert_eq!(run(Mode::Insert(1), 9), tags(&[1, 8, 9, 2, 3]));
        assert_eq!(run(Mode::Append, 9), tags(&[1, 2, 3, 8, 9]));
        // 越界、装不下：原样
        assert_eq!(run(Mode::Insert(4), 9), tags(&[1, 2, 3]));
        assert_eq!(run(Mode::Append, 4), tags(&[1, 2, 3]));
    }

    #[test]
    fn dyes_mix() {
        assert_eq!(mix(None, &[DYES[14]]), DYES[14]);
        assert_eq!(mix(Some(0xFF0000), &[0x0000FF]), 0xFF00FF);
    }
}
