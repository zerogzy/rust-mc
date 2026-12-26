//! 命令里写的物品和物品条件（openspec 变更 commands-items），照原版 26.3 `commands/arguments/item/{ItemParser,ItemInput,
//! ItemPredicateArgument,ComponentPredicateParser}`、`advancements/predicates/{ItemPredicate,DataComponentMatchers,Collection*Predicate}`、
//! `core/component/predicates`。
//!
//! 改动：烟花、书、纹饰这几种谓词没有逐个字段写，按“谓词里写的键，组件里都有而且对得上”比（`debt.md`）。

use super::args::{Bounds, Members, read_id};
use super::function::TagBook;
use super::ids::{Registry, vanilla};
use super::item_nbt;
use super::nbt::{Compound, Tag};
use super::tree::Missing;
use super::{Host, err, full_id, snbt, stack_name};
use crate::components::{self, Patch};
use crate::hooks::command::CommandError;
use crate::hooks::command::reader::Reader;
use crate::item::{Slot, Stack};
use world::{AIR, BlockId};
use world::blocks::reg;

type Res<T> = Result<T, CommandError>;

// ---------------- 写出来的物品 ----------------

/// `ItemInput`
#[derive(Clone, Debug)]
pub(crate) struct ItemInput {
    pub id: BlockId,
    patch: Patch,
}

impl ItemInput {
    /// 一叠，不管超没超过最大堆叠数。
    pub fn stack(&self, count: u8) -> Stack {
        let mut s = Stack::new(self.id, count);
        components::apply(&mut s, &self.patch);
        s
    }

    /// `createItemStack`；`air` 造出来的是空的一叠，最多叠 1 个（空的没有组件）。
    pub fn create(&self, count: i32) -> Res<Slot> {
        let air = self.id == AIR;
        let max = if air { 1 } else { self.stack(1).max() as i32 };
        if count > max {
            let id = if air { "minecraft:air" } else { reg().item_ident(self.id).map_or("", |i| i.as_str()) };
            return Err(err("arguments.item.overstacked", &[id, &max.to_string()]));
        }
        Ok((!air).then(|| self.stack(count as u8)))
    }

    /// 反馈里的名字（`ItemStack.getDisplayName`）。
    pub fn shown(&self, host: &dyn Host) -> String {
        let name = if self.id == AIR { host.translate("block.minecraft.air", &[]) } else { stack_name(host, &self.stack(1)) };
        format!("[{name}]")
    }
}

/// 物品 id；原版有、引擎没有的是 None，并记下来。
fn item_id(r: &mut Reader, start: usize, missing: &mut Vec<String>) -> Res<Option<BlockId>> {
    let id = read_id(r)?;
    let item = reg().item(&id);
    if item.is_none() {
        if !vanilla(Registry::Item, &id) {
            return Err(r.error_at(start, "argument.item.id.invalid", &[&id]));
        }
        missing.push(format!("物品 {id}"));
    }
    Ok(item)
}

/// `ItemParser.parse`；引擎没有这种物品是 None。
pub(crate) fn read_item(r: &mut Reader, missing: &mut Missing) -> Res<Option<ItemInput>> {
    let start = r.cursor;
    // 引擎的物品表里没有 `air`，不算缺
    let air = read_id(r).is_ok_and(|id| id == "minecraft:air");
    let id = if air {
        Some(AIR)
    } else {
        r.cursor = start;
        item_id(r, start, &mut missing.fatal)?
    };
    let patch = read_components(r)?;
    Ok(id.map(|id| ItemInput { id, patch }))
}

/// `ItemParser.State.readComponents`：`[名字=值,!名字]`。
fn read_components(r: &mut Reader) -> Res<Patch> {
    let mut out = Patch::new();
    if r.peek() != Some('[') {
        return Ok(out);
    }
    r.cursor += 1;
    let name = |r: &mut Reader| {
        if !r.can_read(1) {
            return Err(r.error("arguments.item.component.expected", &[]));
        }
        let at = r.cursor;
        let id = read_id(r)?;
        if components::is_component(&id) { Ok(id) } else { Err(r.error_at(at, "arguments.item.component.unknown", &[&id])) }
    };
    while r.peek().is_some_and(|c| c != ']') {
        r.skip_whitespace();
        let gone = r.peek() == Some('!');
        if gone {
            r.cursor += 1;
        }
        let id = name(r)?;
        if out.contains_key(&id) {
            return Err(err("arguments.item.component.repeated", &[&id]));
        }
        r.skip_whitespace();
        let mut value = None;
        if !gone {
            r.expect('=')?;
            r.skip_whitespace();
            let at = r.cursor;
            let v = snbt::read_tag(r)?;
            value = Some(components::check(&id, v).map_err(|why| r.error_at(at, "arguments.item.component.malformed", &[&id, &why]))?);
            r.skip_whitespace();
        }
        out.insert(id, value);
        if r.peek() != Some(',') {
            break;
        }
        r.cursor += 1;
        r.skip_whitespace();
        if !r.can_read(1) {
            return Err(r.error("arguments.item.component.expected", &[]));
        }
    }
    r.expect(']')?;
    Ok(out)
}

// ---------------- 命令里的物品条件 ----------------

/// `ItemPredicateArgument`
#[derive(Clone, Debug)]
pub(crate) struct ItemTest {
    /// None = `*`
    what: Option<What>,
    /// 每一组里过一个就行：(反过来, 条件)。
    tests: Vec<Vec<(bool, Check)>>,
}

#[derive(Clone, Debug)]
enum What {
    /// 引擎没有的是 None，选不到东西。
    Item(Option<BlockId>),
    Tag(Members),
}

impl What {
    fn has(&self, s: &Stack) -> bool {
        match self {
            What::Item(id) => *id == Some(s.id),
            What::Tag(t) => t.has_item(s.id),
        }
    }
}

#[derive(Clone, Debug)]
enum Check {
    Count(Bounds<i32>),
    Has(String),
    Equal(String, Tag),
    Pred(Pred),
    /// 只写 `count`：总成立。
    Always,
}

impl Check {
    fn has(&self, s: &Stack) -> bool {
        match self {
            Check::Count(b) => b.has(s.count as i32),
            Check::Has(k) => components::get(s, k).is_some(),
            Check::Equal(k, want) => equals(s, k, want),
            Check::Pred(p) => p.has(s),
            Check::Always => true,
        }
    }
}

/// 组件正好等于这个值。`custom_data` 是原样的 NBT，数字的类型也要一样。
fn equals(s: &Stack, key: &str, want: &Tag) -> bool {
    components::get(s, key).is_some_and(|v| if key == "minecraft:custom_data" { v == *want } else { components::equal(&v, want) })
}

impl ItemTest {
    pub fn has(&self, s: &Stack) -> bool {
        self.what.as_ref().is_none_or(|w| w.has(s)) && self.tests.iter().all(|any| any.iter().any(|(not, c)| c.has(s) != *not))
    }

    /// `ComponentPredicateParser`：`*`、`#标签`、物品，后面跟 `[条件,条件|条件]`。
    pub fn read(r: &mut Reader, tags: &TagBook, missing: &mut Missing) -> Res<Self> {
        let start = r.cursor;
        let what = match r.peek() {
            Some('*') => {
                r.cursor += 1;
                None
            }
            Some('#') => {
                r.cursor += 1;
                let id = read_id(r)?;
                Some(What::Tag(tags.item(&id).ok_or_else(|| r.error_at(start, "arguments.item.tag.unknown", &[&id]))?))
            }
            // 没有的物品选不到东西，照样能执行
            _ => Some(What::Item(item_id(r, start, &mut missing.ignored)?)),
        };
        let mut tests = Vec::new();
        if r.peek() == Some('[') {
            r.cursor += 1;
            r.skip_whitespace();
            while r.peek().is_some_and(|c| c != ']') {
                let mut any = Vec::new();
                loop {
                    r.skip_whitespace();
                    let not = r.peek() == Some('!');
                    if not {
                        r.cursor += 1;
                        r.skip_whitespace();
                    }
                    any.push((not, check(r, tags)?));
                    r.skip_whitespace();
                    if r.peek() != Some('|') {
                        break;
                    }
                    r.cursor += 1;
                }
                tests.push(any);
                if r.peek() != Some(',') {
                    break;
                }
                r.cursor += 1;
                r.skip_whitespace();
            }
            r.expect(']')?;
        }
        Ok(Self { what, tests })
    }
}

/// `组件`、`组件=值`、`谓词~值`。
fn check(r: &mut Reader, tags: &TagBook) -> Res<Check> {
    let at = r.cursor;
    let id = read_id(r)?;
    r.skip_whitespace();
    let op = r.peek().filter(|c| matches!(c, '=' | '~'));
    let count = id == "minecraft:count";
    if op != Some('~') && !count && !components::is_component(&id) {
        return Err(r.error_at(at, "arguments.item.component.unknown", &[&id]));
    }
    let known = count || components::is_predicate(&id) || components::is_component(&id);
    if !known {
        return Err(r.error_at(at, "arguments.item.predicate.unknown", &[&id]));
    }
    let Some(op) = op else { return Ok(if count { Check::Always } else { Check::Has(id) }) };
    r.cursor += 1;
    r.skip_whitespace();
    let at = r.cursor;
    let v = snbt::read_tag(r)?;
    let bad = if op == '=' { "arguments.item.component.malformed" } else { "arguments.item.predicate.malformed" };
    let made = if count {
        bounds(&v).map(Check::Count)
    } else if op == '=' {
        components::check(&id, v).map(|v| Check::Equal(id.clone(), v))
    } else {
        Pred::read(&id, &v, tags).map(Check::Pred)
    };
    made.map_err(|why| r.error_at(at, bad, &[&id, &why]))
}

/// `MinMaxBounds.Ints.CODEC`：一个数，或者 `{min:…,max:…}`。
pub(crate) fn bounds(t: &Tag) -> Result<Bounds<i32>, String> {
    let int = |t: &Tag| t.as_f64().map(|v| v as i32).ok_or_else(|| format!("Not a number: {t}"));
    let b = match t {
        Tag::Compound(c) => Bounds { min: c.get("min").map(int).transpose()?, max: c.get("max").map(int).transpose()? },
        t => {
            let v = int(t)?;
            Bounds { min: Some(v), max: Some(v) }
        }
    };
    match (b.min, b.max) {
        (Some(a), Some(z)) if a > z => Err(format!("Swapped bounds in range: {a} is higher than {z}")),
        _ => Ok(b),
    }
}

const ANY: Bounds<i32> = Bounds { min: None, max: None };

/// 可以不写的范围。
fn opt_bounds(c: &Compound, key: &str) -> Result<Bounds<i32>, String> {
    c.get(key).map_or(Ok(ANY), bounds)
}

fn map(t: &Tag) -> Result<&Compound, String> {
    t.as_compound().ok_or_else(|| format!("Not a map: {t}"))
}

fn list(t: &Tag) -> Result<&[Tag], String> {
    match t {
        Tag::List(l) => Ok(l),
        _ => Err(format!("Not a list: {t}")),
    }
}

// ---------------- 组件谓词 ----------------

/// `DataComponentPredicates` 里的一种。
#[derive(Clone, Debug)]
enum Pred {
    /// 有这个组件就行（谓词的名字其实是组件的名字）。
    Exists(String),
    Damage { durability: Bounds<i32>, damage: Bounds<i32> },
    CustomData(Tag),
    /// 哪个组件；每一条都要有。
    Enchantments(String, Vec<Enchantment>),
    /// `container`、`bundle_contents`。
    Items(String, Option<Collection>),
    /// `potion_contents`、`villager/variant` 这类：组件的 id 是其中之一。
    OneOf(String, Option<Vec<String>>),
    Rest(String, Tag),
}

/// `EnchantmentPredicate`：None = 哪种都行。
#[derive(Clone, Debug)]
struct Enchantment {
    ids: Option<Vec<String>>,
    levels: Bounds<i32>,
}

impl Enchantment {
    fn has(&self, have: &Compound) -> bool {
        let level = |id: &String| have.get(id).map_or(0, |t| t.as_i64() as i32);
        match &self.ids {
            Some(ids) => ids.iter().map(level).any(|l| l != 0 && self.levels.has(l)),
            None if self.levels == ANY => !have.is_empty(),
            None => have.keys().map(level).any(|l| self.levels.has(l)),
        }
    }
}

/// `RegistryCodecs.holderSet`：一个 id、一个 `#标签` 或一串 id，都补成全名。
fn ids(t: &Tag) -> Result<Vec<String>, String> {
    let one = |t: &Tag| {
        let s = t.as_str().ok_or_else(|| format!("Not a string: {t}"))?;
        Ok(s.strip_prefix('#').map_or_else(|| full_id(s), |s| format!("#{}", full_id(s))))
    };
    match t {
        Tag::List(l) => l.iter().map(one).collect(),
        t => Ok(vec![one(t)?]),
    }
}

/// `CollectionPredicate<ItemInstance, ItemPredicate>`
#[derive(Clone, Debug)]
struct Collection {
    contains: Vec<ItemPredicate>,
    count: Vec<(ItemPredicate, Bounds<i32>)>,
    size: Bounds<i32>,
}

impl Collection {
    fn read(t: &Tag, tags: &TagBook) -> Result<Self, String> {
        let c = map(t)?;
        let entry = |t: &Tag| {
            let c = map(t)?;
            let need = |k: &str| c.get(k).ok_or_else(|| format!("No key {k} in {t}"));
            Ok((ItemPredicate::read(need("test")?, tags)?, bounds(need("count")?)?))
        };
        Ok(Self {
            contains: c.get("contains").map_or(Ok(&[][..]), list)?.iter().map(|t| ItemPredicate::read(t, tags)).collect::<Result<_, _>>()?,
            count: c.get("count").map_or(Ok(&[][..]), list)?.iter().map(entry).collect::<Result<_, String>>()?,
            size: opt_bounds(c, "size")?,
        })
    }

    fn has(&self, items: &[Stack]) -> bool {
        self.contains.iter().all(|p| items.iter().any(|s| p.has(s)))
            && self.count.iter().all(|(p, n)| n.has(items.iter().filter(|s| p.has(s)).count() as i32))
            && self.size.has(items.len() as i32)
    }
}

impl Pred {
    fn read(id: &str, v: &Tag, tags: &TagBook) -> Result<Self, String> {
        if !components::is_predicate(id) {
            return map(v).map(|_| Pred::Exists(id.to_string()));
        }
        let one_of = |key: &str| Ok::<_, String>(Pred::OneOf(id.to_string(), map(v)?.get(key).map(ids).transpose()?));
        match id {
            "minecraft:damage" => {
                let c = map(v)?;
                Ok(Pred::Damage { durability: opt_bounds(c, "durability")?, damage: opt_bounds(c, "damage")? })
            }
            // `TagParser.LENIENT_CODEC`：也收写成文字的
            "minecraft:custom_data" => components::check(id, v.clone()).map(Pred::CustomData),
            "minecraft:enchantments" | "minecraft:stored_enchantments" => {
                let one = |t: &Tag| {
                    let c = map(t)?;
                    let which = c.get("enchantments").map(ids).transpose()?;
                    if let Some(bad) = which.iter().flatten().find(|i| !i.starts_with('#') && !components::is_enchantment(i)) {
                        return Err(format!("Failed to get element {bad}"));
                    }
                    Ok(Enchantment { ids: which, levels: opt_bounds(c, "levels")? })
                };
                Ok(Pred::Enchantments(id.to_string(), list(v)?.iter().map(one).collect::<Result<_, String>>()?))
            }
            "minecraft:container" | "minecraft:bundle_contents" => Ok(Pred::Items(id.to_string(), map(v)?.get("items").map(|t| Collection::read(t, tags)).transpose()?)),
            "minecraft:potion_contents" => one_of("potions"),
            "minecraft:jukebox_playable" => one_of("song"),
            "minecraft:villager/variant" => Ok(Pred::OneOf(id.to_string(), Some(ids(v)?))),
            _ => map(v).map(|_| Pred::Rest(id.to_string(), v.clone())),
        }
    }

    fn has(&self, s: &Stack) -> bool {
        match self {
            Pred::Exists(k) => components::get(s, k).is_some(),
            Pred::Damage { durability, damage } => {
                let Some(d) = components::get(s, "minecraft:damage").map(|t| t.as_i64() as i32) else { return false };
                let max = components::get(s, "minecraft:max_damage").map_or(0, |t| t.as_i64() as i32);
                durability.has(max - d) && damage.has(d)
            }
            Pred::CustomData(want) => want.matches(Some(&components::get(s, "minecraft:custom_data").unwrap_or_else(Tag::compound))),
            Pred::Enchantments(k, want) => match components::get(s, k) {
                Some(Tag::Compound(have)) => want.iter().all(|e| e.has(&have)),
                _ => false,
            },
            Pred::Items(k, want) => components::get(s, k).is_some_and(|t| want.as_ref().is_none_or(|w| w.has(&inside(&t)))),
            Pred::OneOf(k, want) => components::get(s, k).is_some_and(|t| {
                let Some(want) = want else { return true };
                // `{potion:"…"}`、`{song:"…"}` 或者只写 id
                let id = match &t {
                    Tag::Compound(c) => c.get("potion").or_else(|| c.get("song")).and_then(Tag::as_str),
                    t => t.as_str(),
                };
                id.is_some_and(|id| want.contains(&full_id(id)))
            }),
            Pred::Rest(k, want) => want.matches(components::get(s, k).as_ref()),
        }
    }
}

/// `container`（`[{slot, item}]`）、`bundle_contents`（`[物品]`）里的东西。
fn inside(t: &Tag) -> Vec<Stack> {
    let Tag::List(l) = t else { return Vec::new() };
    l.iter().filter_map(Tag::as_compound).filter_map(|c| item_nbt::read(c.get("item").and_then(Tag::as_compound).unwrap_or(c))).collect()
}

// ---------------- 数据文件里的物品谓词 ----------------

/// 物品编号散到 64 位里的一位。
pub(crate) fn item_bit(id: BlockId) -> u64 {
    1 << (id.wrapping_mul(0x9E37_79B9) >> 26)
}

/// `ItemPredicate`：谓词文件、战利品表、槽来源里用的。
#[derive(Clone, Debug)]
pub(crate) struct ItemPredicate {
    items: Option<Vec<What>>,
    count: Bounds<i32>,
    exact: Vec<(String, Tag)>,
    partial: Vec<Pred>,
}

impl ItemPredicate {
    pub fn read(t: &Tag, tags: &TagBook) -> Result<Self, String> {
        let c = map(t)?;
        let what = |id: String| match id.strip_prefix('#') {
            Some(tag) => tags.item(tag).map(What::Tag).ok_or_else(|| format!("Missing tag: '{tag}' in 'minecraft:item'")),
            None => {
                let item = reg().item(&id);
                if item.is_none() && !vanilla(Registry::Item, &id) {
                    return Err(format!("Failed to get element {id}"));
                }
                Ok(What::Item(item))
            }
        };
        let exact = |(k, v): (&String, &Tag)| {
            let id = full_id(k);
            if !components::is_component(&id) {
                return Err(format!("Unknown registry key in minecraft:data_component_type: {id}"));
            }
            let v = components::check(&id, v.clone())?;
            Ok((id, v))
        };
        let partial = |(k, v): (&String, &Tag)| {
            let id = full_id(k);
            if !components::is_predicate(&id) && !components::is_component(&id) {
                return Err(format!("Unknown registry key in minecraft:data_component_predicate_type: {id}"));
            }
            Pred::read(&id, v, tags)
        };
        let none = Compound::new();
        Ok(Self {
            items: c.get("items").map(|t| ids(t)?.into_iter().map(what).collect()).transpose()?,
            count: opt_bounds(c, "count")?,
            exact: c.get("components").map_or(Ok(&none), map)?.iter().map(exact).collect::<Result<_, _>>()?,
            partial: c.get("predicates").map_or(Ok(&none), map)?.iter().map(partial).collect::<Result<_, _>>()?,
        })
    }

    /// 粗筛用：和物品的 [`item_bit`] 没有共同的位时一定不成立。写了标签的不筛。
    pub fn mask(&self) -> u64 {
        let one = |w: &What| match w {
            What::Item(id) => id.map_or(0, item_bit),
            What::Tag(_) => !0,
        };
        self.items.as_ref().map_or(!0, |l| l.iter().fold(0, |m, w| m | one(w)))
    }

    /// 空的格子（个数是 0 的空气）算不算。
    pub fn has_nothing(&self) -> bool {
        self.items.is_none() && self.count.has(0) && self.exact.is_empty() && self.partial.is_empty()
    }

    pub fn has(&self, s: &Stack) -> bool {
        self.items.as_ref().is_none_or(|l| l.iter().any(|w| w.has(s)))
            && self.count.has(s.count as i32)
            && self.exact.iter().all(|(k, v)| equals(s, k, v))
            && self.partial.iter().all(|p| p.has(s))
    }
}
