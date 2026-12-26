//! 参数类型：怎么读，读成什么。照抄原版 26.3 `commands/arguments/*`、`advancements/…/MinMaxBounds` 和 brigadier 1.3.10 的
//! `arguments/*`（design.md D1、D5）。

use super::coords::{self, Anchor, Coords};
use super::dialog::Dialog;
use super::function::TagBook;
use super::ids::{Registry, vanilla};
use super::nbt::{Compound, Tag};
use super::numbers::{Kind, Num, Ref};
use super::path::NbtPath;
use super::selector::{self, Selector};
use super::tree::{Args, Missing};
use super::{err, snbt};
use crate::hooks::command::CommandError;
use crate::hooks::command::reader::Reader;
use crate::item::Stack;
use super::entity::EType;
use crate::player::GameMode;
use crate::vitals::Effect;
use std::str::FromStr;
use std::sync::Arc;
use world::blocks::reg;
use world::{BlockId, Identifier};

type Res<T> = Result<T, CommandError>;

/// 参数类型（`ArgumentType`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ty {
    Bool,
    Int(i32, i32),
    Float(f32, f32),
    Double,
    DoubleIn(f64, f64),
    /// `StringArgumentType.word`
    Word,
    /// `StringArgumentType.string`：可以加引号。
    Str,
    /// 数值提供器：名字，或者直接写的内容（`ResourceOrIdArgument`）。
    Provider(Kind),
    /// 数据包的名字，补全时列启用的或者没启用的。
    Pack { enabled: bool },
    /// 后面整行，不检查（没做的命令用）。
    Rest,
    Id,
    /// 注册表里的一项：(注册表, 全部的 id)（`ResourceArgument`）。
    Resource(&'static str, &'static [&'static str]),
    /// 刻数，至少这么多（`TimeArgument`）。
    Time(i32),
    IntRange,
    FloatRange,
    /// `EntityArgument`
    Target { single: bool, players: bool },
    /// `ScoreHolderArgument`
    Holder { multiple: bool },
    /// 记分项的名字，执行时才查（`ObjectiveArgument`）。
    Objective,
    /// 队伍的名字，执行时才查（`TeamArgument`）。
    Team,
    TeamColor,
    Criteria,
    DisplaySlot,
    Operation,
    BlockPos,
    /// x、z 两个整数（`ColumnPosArgument`）；y 是执行者的。
    ColumnPos,
    /// x、z（`Vec2Argument.vec2()`）；y 是执行者的。
    Vec2,
    Vec3,
    /// 整数不挪到格子中间的（`Vec3Argument.vec3(false)`）。
    Delta,
    Rotation,
    Swizzle,
    Anchor,
    /// `goes` 为真时要去那个维度（没有的算缺），为假时只是比一比。
    Dimension { goes: bool },
    Heightmap,
    Biome,
    /// id 或 `#标签`，执行时才查有没有（`ResourceOrTagKeyArgument`）。
    IdOrTag,
    Block,
    BlockTest,
    Item,
    ItemTest,
    Slots,
    Kind,
    Effect,
    Particle,
    GameMode,
    Component,
    /// 文字的样式（`StyleArgument`）；只认颜色，别的照收。
    Style,
    Tag,
    Compound,
    /// `summon` 的 NBT。
    EntityNbt,
    /// 谓词等：id 或者写在这里的一段数据（`ResourceOrIdArgument`）。
    Inline,
    Path,
    Message,
    Function,
    Uuid,
    /// 自己定的 id，执行时才查，补全时列现有的。
    Named(Named),
    /// `HexColorArgument`：三位或六位十六进制。
    HexColor,
    /// 对话框：id 或者写在这里的内容（`ResourceOrIdArgument.dialog`）。
    Dialog,
}

/// [`Ty::Named`] 是哪一种。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Named {
    BossBar,
    Stopwatch,
    PostEffect,
}

/// 读到的值。
#[derive(Clone, Debug)]
pub(crate) enum Arg {
    Bool(bool),
    Int(i32),
    Num(f64),
    Str(String),
    Ints(Bounds<i32>),
    Doubles(Bounds<f64>),
    Dialog(Arc<Dialog>),
    Target(Arc<Selector>),
    Holder(Holder),
    Pos(Coords),
    Anchor(Anchor),
    Block(BlockArg),
    BlockTest(Arc<BlockTest>),
    Provider(Arc<Ref<Num>>),
    Item(Option<BlockId>),
    ItemTest(Arc<ItemTest>),
    Slots(Slots),
    Kind(Option<EType>),
    Effect(Option<Effect>),
    Particle(Identifier),
    Mode(Option<GameMode>),
    Tag(Arc<Tag>),
    Path(Arc<NbtPath>),
    Message(Arc<Message>),
    Function { tag: bool, id: String },
}

/// `MinMaxBounds`
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds<T> {
    pub min: Option<T>,
    pub max: Option<T>,
}

impl<T: Copy + PartialOrd + FromStr> Bounds<T> {
    /// `swapped`：大小写反了要报错（角度可以反着写）。
    pub fn read(r: &mut Reader, invalid: &'static str, swapped: bool) -> Res<Self> {
        let start = r.cursor;
        let empty = |r: &Reader| r.error_at(start, "argument.range.empty", &[]);
        if !r.can_read(1) {
            return Err(empty(r));
        }
        let min = Self::number(r, start, invalid)?;
        let max = if r.text[r.cursor..].starts_with(&['.', '.']) {
            r.cursor += 2;
            Self::number(r, start, invalid)?
        } else {
            min
        };
        if min.is_none() && max.is_none() {
            return Err(empty(r));
        }
        if swapped && min.zip(max).is_some_and(|(a, b)| a > b) {
            return Err(r.error_at(start, "argument.range.swapped", &[]));
        }
        Ok(Self { min, max })
    }

    fn number(r: &mut Reader, start: usize, invalid: &'static str) -> Res<Option<T>> {
        let from = r.cursor;
        while let Some(c) = r.peek() {
            // 一个点是小数点，连着两个是区间
            let dot = c == '.' && r.text.get(r.cursor + 1) != Some(&'.');
            if !(c.is_ascii_digit() || c == '-' || dot) {
                break;
            }
            r.cursor += 1;
        }
        let s: String = r.text[from..r.cursor].iter().collect();
        if s.is_empty() {
            return Ok(None);
        }
        s.parse().map(Some).map_err(|_| r.error_at(start, invalid, &[&s]))
    }

    pub fn has(&self, v: T) -> bool {
        self.min.is_none_or(|m| m <= v) && self.max.is_none_or(|m| v <= m)
    }
}

impl Bounds<f64> {
    /// 拿平方比（`matchesSqr`）。
    pub fn has_square(&self, v: f64) -> bool {
        self.min.is_none_or(|m| m * m <= v) && self.max.is_none_or(|m| v <= m * m)
    }
}

/// 记分板里的名字（`ScoreHolder`）。
#[derive(Clone, Debug)]
pub(crate) enum Holder {
    Target(Arc<Selector>),
    Name(String),
    /// `*`
    All,
}

/// 一组实体种类。
#[derive(Clone, Debug, Default)]
pub(crate) struct KindSet(pub Vec<EType>);

impl KindSet {
    pub fn has(&self, t: EType) -> bool {
        self.0.contains(&t)
    }
}

/// `BlockInput`：方块状态，和写明了的属性。
#[derive(Clone, Debug)]
pub(crate) struct BlockArg {
    /// None = 引擎没有这种方块。
    pub state: Option<BlockId>,
    pub props: Vec<(String, String)>,
    /// 后面跟的 `{…}`：放下以后载入方块实体。
    pub nbt: Option<Compound>,
}

/// `BlockPredicateArgument`
#[derive(Clone, Debug)]
pub(crate) struct BlockTest {
    /// 方块，或者标签的名字。
    what: Result<Option<BlockId>, Members>,
    props: Vec<(String, String)>,
    /// 后面跟的 `{…}`：这一格要有方块实体，它的 NBT 里要有这些。
    nbt: Option<Compound>,
}

impl BlockTest {
    /// 连方块实体的 NBT 一起比。
    pub fn has_at(&self, e: &mut crate::place::Edits, p: glam::IVec3) -> bool {
        let id = e.get(p);
        self.has(id)
            && self.nbt.as_ref().is_none_or(|want| {
                let have = super::block_nbt::save(e, p);
                have.is_some_and(|h| Tag::Compound(want.clone()).matches(Some(&Tag::Compound(h))))
            })
    }

    pub fn needs_nbt(&self) -> bool {
        self.nbt.is_some()
    }

    pub fn has(&self, id: BlockId) -> bool {
        let r = reg();
        (match &self.what {
            Ok(b) => b.is_some_and(|b| r.same_block(b, id)),
            Err(tag) => tag.has_block(id),
        }) && self.props.iter().all(|(k, v)| r.get(id, k) == Some(v))
    }
}

/// 一个方块标签或物品标签里有什么。
#[derive(Clone, Debug)]
pub(crate) enum Members {
    /// 引擎自己的标签（完整名字）。
    Engine(String),
    /// 数据包改过的：完整 id。
    Pack(Arc<std::collections::HashSet<String>>),
}

impl Members {
    pub fn has_block(&self, id: BlockId) -> bool {
        match self {
            Members::Engine(t) => reg().tag(id, t),
            Members::Pack(s) => s.contains(reg().block_ident(id).as_str()),
        }
    }
    fn has_item(&self, id: BlockId) -> bool {
        match self {
            Members::Engine(t) => crate::rules::rules().tag(t.strip_prefix("minecraft:").unwrap_or(t)).contains(&id),
            Members::Pack(s) => reg().item_ident(id).is_some_and(|i| s.contains(i.as_str())),
        }
    }
}

/// `ItemPredicateArgument`
#[derive(Clone, Debug)]
pub(crate) struct ItemTest {
    /// None = `*`
    what: Option<Result<Option<BlockId>, Members>>,
    /// 每一组里过一个就行：(反过来, 个数)。
    counts: Vec<Vec<(bool, Bounds<i32>)>>,
}

impl ItemTest {
    pub fn has(&self, s: &Stack) -> bool {
        (match &self.what {
            None => true,
            Some(Ok(id)) => *id == Some(s.id),
            Some(Err(tag)) => tag.has_item(s.id),
        }) && self.counts.iter().all(|any| any.iter().any(|(not, b)| b.has(s.count as i32) != *not))
    }
}

/// `MessageArgument.Message`：原文，和里面的选择器（从第几个字到第几个字）。
#[derive(Clone, Debug)]
pub(crate) struct Message {
    pub text: Vec<char>,
    pub parts: Vec<(usize, usize, Selector)>,
}

/// 玩家身上的格子（`SlotRanges`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Slots {
    /// 物品栏里从第几格起几格（0～35，快捷栏在前）。
    Items(usize, usize),
    MainHand,
    /// 盔甲第几格起几格（头、胸、腿、脚），再加不加副手、主手。
    Worn { armor: (usize, usize), off: bool, main: bool },
    /// 有这个名字，但玩家身上没有。
    None,
}

fn slots(name: &str) -> Option<Slots> {
    let worn = |a, n| Slots::Worn { armor: (a, n), off: false, main: false };
    Some(match name {
        "contents" => Slots::Items(0, 1),
        "container.*" => Slots::Items(0, 36),
        "hotbar.*" => Slots::Items(0, 9),
        "inventory.*" => Slots::Items(9, 27),
        "weapon" | "weapon.mainhand" => Slots::MainHand,
        "weapon.offhand" => Slots::Worn { armor: (0, 0), off: true, main: false },
        "weapon.*" => Slots::Worn { armor: (0, 0), off: true, main: true },
        "armor.head" => worn(0, 1),
        "armor.chest" => worn(1, 1),
        "armor.legs" => worn(2, 1),
        "armor.feet" => worn(3, 1),
        "armor.*" => worn(0, 4),
        "armor.body" | "saddle" | "horse.chest" | "player.cursor" | "enderchest.*" | "mob.inventory.*" | "horse.*" | "player.crafting.*" => Slots::None,
        _ => {
            let (kind, n) = name.rsplit_once('.')?;
            let n = n.parse::<usize>().ok().filter(|v| v.to_string() == n)?;
            match kind {
                "container" if n < 36 => Slots::Items(n, 1),
                "container" if n < 54 => Slots::None,
                "hotbar" if n < 9 => Slots::Items(n, 1),
                "inventory" if n < 27 => Slots::Items(9 + n, 1),
                "enderchest" if n < 27 => Slots::None,
                "mob.inventory" if n < 8 => Slots::None,
                "horse" if n < 15 => Slots::None,
                "player.crafting" if n < 4 => Slots::None,
                _ => return None,
            }
        }
    })
}

impl Slots {
    /// 是 `Host::slot` 的第几格；`selected` 是手里拿的那格。
    pub fn indices(self, selected: usize) -> Vec<usize> {
        match self {
            Slots::Items(from, n) => (from..from + n).collect(),
            Slots::MainHand => vec![selected],
            Slots::Worn { armor: (from, n), off, main } => {
                let armor = super::ARMOR_SLOT + from;
                main.then_some(selected).into_iter().chain(armor..armor + n).chain(off.then_some(super::OFFHAND_SLOT)).collect()
            }
            Slots::None => Vec::new(),
        }
    }
}

/// `Identifier.read`：读成完整 id。
pub(crate) fn read_id(r: &mut Reader) -> Res<String> {
    let start = r.cursor;
    while r.peek().is_some_and(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | ':' | '/' | '.' | '-')) {
        r.cursor += 1;
    }
    let s: String = r.text[start..r.cursor].iter().collect();
    match Identifier::try_parse(&s) {
        Some(id) => Ok(id.as_str().to_string()),
        None => Err(r.error_at(start, "argument.id.invalid", &[])),
    }
}

fn number<T: FromStr + Copy + PartialOrd + ToString>(r: &mut Reader, keys: [&'static str; 4], min: T, max: T) -> Res<T> {
    let start = r.cursor;
    let v = r.read_number::<T>(keys[0], keys[1])?;
    if v < min {
        return Err(r.error_at(start, keys[2], &[&min.to_string(), &v.to_string()]));
    }
    if v > max {
        return Err(r.error_at(start, keys[3], &[&max.to_string(), &v.to_string()]));
    }
    Ok(v)
}

fn word(r: &mut Reader) -> String {
    let start = r.cursor;
    while r.peek().is_some_and(|c| c != ' ') {
        r.cursor += 1;
    }
    r.text[start..r.cursor].iter().collect()
}

/// `[k=v,…]`。`check` 查一个 (键的位置, 键, 值的位置, 值)。
fn props(r: &mut Reader, id: &str, vague: bool, check: &dyn Fn(&Reader, usize, &str, Option<(usize, &str)>) -> Res<()>) -> Res<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    if r.peek() != Some('[') {
        return Ok(out);
    }
    r.cursor += 1;
    r.skip_whitespace();
    while r.peek().is_some_and(|c| c != ']') {
        r.skip_whitespace();
        let at = r.cursor;
        let k = r.read_string()?;
        check(r, at, &k, None)?;
        if out.iter().any(|p| p.0 == k) {
            return Err(r.error_at(at, "argument.block.property.duplicate", &[id, &k]));
        }
        r.skip_whitespace();
        if r.peek() != Some('=') {
            let at = if vague { at } else { r.cursor };
            return Err(r.error_at(at, "argument.block.property.novalue", &[id, &k]));
        }
        r.cursor += 1;
        r.skip_whitespace();
        let from = r.cursor;
        let v = r.read_string()?;
        check(r, at, &k, Some((from, &v)))?;
        out.push((k, v));
        r.skip_whitespace();
        match r.peek() {
            Some(',') => r.cursor += 1,
            Some(']') | None => break,
            _ => return Err(r.error("argument.block.property.unclosed", &[])),
        }
    }
    if r.peek() != Some(']') {
        return Err(r.error("argument.block.property.unclosed", &[]));
    }
    r.cursor += 1;
    Ok(out)
}

/// `BlockStateParser.readBlock`、`readProperties`
fn block(r: &mut Reader, missing: &mut Missing) -> Res<BlockArg> {
    let start = r.cursor;
    let id = read_id(r)?;
    let engine = reg().find(&id);
    if engine.is_none() {
        if !vanilla(Registry::Block, &id) {
            return Err(r.error_at(start, "argument.block.id.invalid", &[&id]));
        }
        missing.fatal.push(format!("方块 {id}"));
    }
    let list = props(r, &id, false, &|r, at, k, v| {
        let Some(b) = engine else { return Ok(()) };
        let Some(p) = b.props.iter().find(|p| p.name == k) else {
            return Err(r.error_at(at, "argument.block.property.unknown", &[&id, k]));
        };
        match v {
            Some((at, v)) if !p.values.contains(&v) => Err(r.error_at(at, "argument.block.property.invalid", &[&id, v, k])),
            _ => Ok(()),
        }
    })?;
    let state = engine.map(|b| list.iter().fold(b.base, |s, (k, v)| reg().with(s, k, v)));
    Ok(BlockArg { state, props: list, nbt: None })
}

/// `ItemParser.readComponents`：`[名字=值,!名字]`，返回写了哪些组件。
fn components(r: &mut Reader) -> Res<Vec<String>> {
    let mut out = Vec::new();
    if r.peek() != Some('[') {
        return Ok(out);
    }
    r.cursor += 1;
    let name = |r: &mut Reader| if r.can_read(1) { read_id(r) } else { Err(r.error("arguments.item.component.expected", &[])) };
    while r.peek().is_some_and(|c| c != ']') {
        r.skip_whitespace();
        let gone = r.peek() == Some('!');
        if gone {
            r.cursor += 1;
        }
        let id = name(r)?;
        if out.contains(&id) {
            return Err(err("arguments.item.component.repeated", &[&id]));
        }
        r.skip_whitespace();
        if !gone {
            r.expect('=')?;
            r.skip_whitespace();
            snbt::read_tag(r)?;
            r.skip_whitespace();
        }
        out.push(id);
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

/// 物品 id；原版有、引擎没有的是 None，并记下来。
fn item_id(r: &mut Reader, start: usize, missing: &mut Missing) -> Res<Option<BlockId>> {
    let id = read_id(r)?;
    let item = reg().item(&id);
    if item.is_none() {
        if !vanilla(Registry::Item, &id) {
            return Err(r.error_at(start, "argument.item.id.invalid", &[&id]));
        }
        missing.fatal.push(format!("物品 {id}"));
    }
    Ok(item)
}

/// `ComponentPredicateParser`：`*`、`#标签`、物品，后面跟 `[条件,条件|条件]`。
fn item_test(r: &mut Reader, tags: &TagBook, missing: &mut Missing) -> Res<ItemTest> {
    let start = r.cursor;
    let what = match r.peek() {
        Some('*') => {
            r.cursor += 1;
            None
        }
        Some('#') => {
            r.cursor += 1;
            let id = read_id(r)?;
            Some(Err(tags.item(&id).ok_or_else(|| r.error_at(start, "arguments.item.tag.unknown", &[&id]))?))
        }
        // 没有的物品选不到东西，照样能执行
        _ => {
            let mut lost = Missing::default();
            let id = item_id(r, start, &mut lost)?;
            missing.ignored.append(&mut lost.fatal);
            Some(Ok(id))
        }
    };
    let mut counts = Vec::new();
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
                let id = read_id(r)?;
                r.skip_whitespace();
                let value = match r.peek() {
                    Some('=' | '~') => {
                        r.cursor += 1;
                        r.skip_whitespace();
                        Some(snbt::read_tag(r)?)
                    }
                    _ => None,
                };
                match value.as_ref().filter(|_| id == "minecraft:count").and_then(count_bounds) {
                    Some(b) => any.push((not, b)),
                    None => missing.fatal.push(format!("物品条件 {id}")),
                }
                r.skip_whitespace();
                if r.peek() != Some('|') {
                    break;
                }
                r.cursor += 1;
            }
            counts.push(any);
            if r.peek() != Some(',') {
                break;
            }
            r.cursor += 1;
            r.skip_whitespace();
        }
        r.expect(']')?;
    }
    Ok(ItemTest { what, counts })
}

/// `MinMaxBounds.Ints.CODEC`：一个数，或者 `{min:…,max:…}`。
fn count_bounds(t: &Tag) -> Option<Bounds<i32>> {
    let int = |t: &Tag| t.as_f64().map(|v| v as i32);
    match t {
        Tag::Compound(c) => Some(Bounds { min: c.get("min").and_then(int), max: c.get("max").and_then(int) }),
        t => int(t).map(|v| Bounds { min: Some(v), max: Some(v) }),
    }
}

/// `MessageArgument.Message.parseText`
fn message(r: &mut Reader, tags: &TagBook, missing: &mut Missing) -> Res<Message> {
    // `getRemainingLength`：按 UTF-16 数
    let left: usize = r.text[r.cursor..].iter().map(|c| c.len_utf16()).sum();
    if left > 256 {
        return Err(err("argument.message.too_long", &[&left.to_string(), "256"]));
    }
    let (offset, text) = (r.cursor, r.text[r.cursor..].to_vec());
    let mut parts = Vec::new();
    if missing.plain {
        r.cursor = r.text.len();
        return Ok(Message { text, parts });
    }
    while let Some(c) = r.peek() {
        let start = r.cursor;
        if c != '@' {
            r.cursor += 1;
            continue;
        }
        match selector::read(r, tags, missing) {
            Ok(s) => parts.push((start - offset, r.cursor - offset, s)),
            Err(e) if matches!(e.key(), Some("argument.entity.selector.missing" | "argument.entity.selector.unknown")) => r.cursor = start + 1,
            Err(e) => return Err(e),
        }
    }
    Ok(Message { text, parts })
}

/// 出错时退回去（各参数的 `setCursor(start)`）。
fn one_of<T: Copy>(r: &mut Reader, name: &str, list: &[(&str, T)], key: &'static str, start: usize) -> Res<T> {
    list.iter().find(|x| x.0 == name).map(|x| x.1).ok_or_else(|| r.error_at(start, key, &[name]))
}

const INT: [&str; 4] = ["parsing.int.expected", "parsing.int.invalid", "argument.integer.low", "argument.integer.big"];
const FLOAT: [&str; 4] = ["parsing.float.expected", "parsing.float.invalid", "argument.float.low", "argument.float.big"];

impl Ty {
    pub const INT: Ty = Ty::Int(i32::MIN, i32::MAX);
    pub const ENTITY: Ty = Ty::Target { single: true, players: false };
    pub const ENTITIES: Ty = Ty::Target { single: false, players: false };
    pub const PLAYER: Ty = Ty::Target { single: true, players: true };
    pub const PLAYERS: Ty =Ty::Target { single: false, players: true };

    pub fn read(&self, r: &mut Reader, tags: &TagBook, missing: &mut Missing) -> Res<Arg> {
        let start = r.cursor;
        Ok(match *self {
            Ty::Bool => Arg::Bool(r.read_bool()?),
            Ty::Int(min, max) => Arg::Int(number(r, INT, min, max)?),
            Ty::Float(min, max) => Arg::Num(number(r, FLOAT, min, max)? as f64),
            Ty::Double => Arg::Num(r.read_number::<f64>("parsing.double.expected", "parsing.double.invalid")?),
            Ty::Word | Ty::Objective | Ty::Team =>Arg::Str(r.read_unquoted()),
            Ty::Str | Ty::Pack { .. } => Arg::Str(r.read_string()?),
            Ty::Provider(kind) => {
                // 先当名字读，读不成才是内容：`7` 是名字 `minecraft:7`，原版也这样
                let id_char = |c: char| c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | ':' | '/' | '.' | '-');
                let id = r.peek().is_some_and(id_char).then(|| read_id(r)).transpose().unwrap_or_default();
                let lost = |r: &Reader, kind: Kind, id: &str| r.error("argument.resource_or_id.no_such_element", &[id, &format!("minecraft:{}", kind.folder())]);
                Arg::Provider(Arc::new(match id {
                    Some(id) if tags.numbers.get(kind, &id).is_none() => return Err(lost(r, kind, &id)),
                    Some(id) => Ref::Name(id),
                    None => {
                        r.cursor = start;
                        let t = snbt::read_tag(r)?;
                        let n = Num::read(&t, kind).map_err(|why| r.error("argument.resource_or_id.failed_to_parse", &[&why]))?;
                        if let Some((k, id)) = tags.numbers.missing(&n, kind) {
                            let why = format!("没有 {} {id}", k.folder());
                            return Err(r.error("argument.resource_or_id.failed_to_parse", &[&why]));
                        }
                        Ref::Inline(Box::new(n))
                    }
                }))
            }
            Ty::TeamColor => {
                let name = r.read_unquoted();
                if !super::component::COLORS.iter().any(|c| c.0 == name) {
                    return Err(r.error("argument.color.invalid", &[&name]));
                }
                Arg::Str(name)
            }
            Ty::Rest => Arg::Str(r.rest()),
            Ty::Id | Ty::Named(_) => Arg::Str(read_id(r)?),
            Ty::Resource(registry, all) => {
                let id = read_id(r)?;
                if !all.contains(&id.as_str()) {
                    return Err(r.error_at(start, "argument.resource.not_found", &[&id, registry]));
                }
                Arg::Str(id)
            }
            Ty::Time(min) => {
                let v = r.read_number::<f32>("parsing.float.expected", "parsing.float.invalid")?;
                let unit = r.read_unquoted();
                let k = one_of(r, &unit, &[("d", 24000), ("s", 20), ("t", 1), ("", 1)], "argument.time.invalid_unit", r.cursor)?;
                // Math.round
                let ticks = (v as f64 * k as f64 + 0.5).floor() as i32;
                if ticks < min {
                    return Err(r.error("argument.time.tick_count_too_low", &[&min.to_string(), &ticks.to_string()]));
                }
                Arg::Int(ticks)
            }
            Ty::IntRange => Arg::Ints(Bounds::read(r, "parsing.int.invalid", true)?),
            Ty::FloatRange => Arg::Doubles(Bounds::read(r, "parsing.double.invalid", true)?),
            Ty::HexColor => {
                let s = r.read_unquoted();
                let v = u32::from_str_radix(&s, 16).ok().filter(|_| s.chars().all(|c| c.is_ascii_hexdigit()));
                Arg::Int(match (s.len(), v) {
                    (6, Some(v)) => v as i32,
                    (3, Some(v)) => ((v >> 8) * 0x11_0000 + (v >> 4 & 15) * 0x1100 + (v & 15) * 0x11) as i32,
                    _ => return Err(r.error("argument.hexcolor.invalid", &[&s])),
                })
            }
            Ty::Dialog => match r.peek() {
                Some('{') => {
                    let t = snbt::read_tag(r)?;
                    Arg::Dialog(tags.dialogs.read(&t).map_err(|why| r.error("argument.resource_or_id.failed_to_parse", &[&why]))?)
                }
                _ => {
                    let id = read_id(r)?;
                    let d = tags.dialogs.get(&id).ok_or_else(|| r.error("argument.resource_or_id.no_such_element", &[&id, "minecraft:dialog"]))?;
                    Arg::Dialog(d.clone())
                }
            },
            Ty::Target { .. } if missing.plain && r.peek() == Some('@') => return Err(r.error("argument.entity.selector.not_allowed", &[])),
            Ty::Target { single, players } => Arg::Target(Arc::new(selector::read_target(r, single, players, tags, missing)?)),
            Ty::Holder { multiple } => Arg::Holder(if r.peek() == Some('@') {
                let s = selector::read(r, tags, missing)?;
                if !multiple && !s.is_single() {
                    return Err(r.error("argument.entity.toomany", &[]));
                }
                Holder::Target(Arc::new(s))
            } else {
                match word(r) {
                    s if s == "*" => Holder::All,
                    s => Holder::Name(s),
                }
            }),
            Ty::Criteria => {
                let name = word(r);
                match name.as_str() {
                    "dummy" | "trigger" | "deathCount" | "playerKillCount" | "totalKillCount" | "health" | "food" | "air" | "armor" => {}
                    n if n.strip_prefix("teamkill.").or_else(|| n.strip_prefix("killedByTeam.")).is_some_and(|c| super::component::COLOR_NAMES.contains(&c)) => {}
                    n if n.contains(':') || matches!(n, "xp" | "level") => {
                        missing.ignored.push(format!("记分准则 {name}（分数不会自己变）"));
                    }
                    _ => return Err(r.error_at(start, "argument.criteria.invalid", &[&name])),
                }
                Arg::Str(name)
            }
            Ty::DisplaySlot => {
                let name = r.read_unquoted();
                if !matches!(name.as_str(), "list" | "sidebar" | "below_name") && !name.strip_prefix("sidebar.team.").is_some_and(|c| super::component::COLOR_NAMES.contains(&c)) {
                    return Err(r.error("argument.scoreboardDisplaySlot.invalid", &[&name]));
                }
                if !name.starts_with("sidebar") {
                    missing.ignored.push(format!("记分板显示在 {name}"));
                }
                Arg::Str(name)
            }
            Ty::Operation => {
                let name = word(r);
                if !["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"].contains(&name.as_str()) {
                    return Err(r.error("arguments.operation.invalid", &[]));
                }
                Arg::Str(name)
            }
            Ty::DoubleIn(min, max) => {
                const DOUBLE: [&str; 4] = ["parsing.double.expected", "parsing.double.invalid", "argument.double.low", "argument.double.big"];
                Arg::Num(number(r, DOUBLE, min, max)?)
            }
            Ty::BlockPos => Arg::Pos(coords::read(r, true, false)?),
            Ty::ColumnPos => Arg::Pos(coords::read_flat(r, true)?),
            Ty::Vec2 => Arg::Pos(coords::read_flat(r, false)?),
            Ty::Vec3 => Arg::Pos(coords::read(r, false, true)?),
            Ty::Delta => Arg::Pos(coords::read(r, false, false)?),
            Ty::Rotation => Arg::Pos(coords::read_rotation(r)?),
            Ty::Swizzle => {
                let s = word(r);
                let twice = |c| s.matches(c).count() > 1;
                if s.chars().any(|c| !"xyz".contains(c)) || twice('x') || twice('y') || twice('z') {
                    return Err(r.error("arguments.swizzle.invalid", &[]));
                }
                Arg::Str(s)
            }
            Ty::Anchor => {
                let s = r.read_unquoted();
                Arg::Anchor(one_of(r, &s, &[("feet", Anchor::Feet), ("eyes", Anchor::Eyes)], "argument.anchor.invalid", start)?)
            }
            Ty::Dimension { goes } => {
                let id = read_id(r)?;
                if goes && matches!(id.as_str(), "minecraft:the_nether" | "minecraft:the_end") {
                    missing.fatal.push(format!("维度 {id}"));
                }
                Arg::Str(id)
            }
            Ty::Heightmap => {
                let s = r.read_unquoted();
                const ALL: [&str; 4] = ["world_surface", "ocean_floor", "motion_blocking", "motion_blocking_no_leaves"];
                if !ALL.contains(&s.as_str()) {
                    return Err(r.error("argument.enum.invalid", &[&s]));
                }
                Arg::Str(s)
            }
            Ty::Biome => {
                let tag = r.peek() == Some('#');
                r.cursor += tag as usize;
                let id = read_id(r)?;
                if !tag {
                    // 真实地球和超平坦只有五个气候带，没有原版的群系；解析时还不知道在哪个世界里跑
                    missing.ignored.push(format!("群系 {id}"));
                }
                Arg::Function { tag, id }
            }
            Ty::IdOrTag => {
                let tag = r.peek() == Some('#');
                r.cursor += tag as usize;
                Arg::Function { tag, id: read_id(r)? }
            }
            Ty::Block => {
                if r.peek() == Some('#') {
                    return Err(r.error("argument.block.tag.disallowed", &[]));
                }
                let mut b = block(r, missing)?;
                if r.peek() == Some('{') {
                    b.nbt = Some(snbt::read_compound(r)?);
                }
                Arg::Block(b)
            }
            Ty::BlockTest => {
                let mut test = if r.peek() == Some('#') {
                    r.cursor += 1;
                    let id = read_id(r)?;
                    let tag = tags.block(&id).ok_or_else(|| r.error_at(start, "arguments.block.tag.unknown", &[&id]))?;
                    BlockTest { what: Err(tag), props: props(r, "minecraft:", true, &|_, _, _, _| Ok(()))?, nbt: None }
                } else {
                    // 引擎没有的方块：世界里不会有，条件就是不通过，不算执行不了
                    let mut lost = Missing::default();
                    let b = block(r, &mut lost)?;
                    missing.ignored.append(&mut lost.fatal);
                    BlockTest { what: Ok(b.state), props: b.props, nbt: None }
                };
                if r.peek() == Some('{') {
                    test.nbt = Some(snbt::read_compound(r)?);
                }
                Arg::BlockTest(Arc::new(test))
            }
            Ty::Item => {
                let id = item_id(r, start, missing)?;
                missing.ignored.extend(components(r)?.into_iter().map(|c| format!("物品组件 {c}")));
                Arg::Item(id)
            }
            Ty::ItemTest => Arg::ItemTest(Arc::new(item_test(r, tags, missing)?)),
            Ty::Slots => {
                let name = word(r);
                let s = slots(&name).ok_or_else(|| r.error("slot.unknown", &[&name]))?;
                if s == Slots::None {
                    missing.ignored.push(format!("格子 {name}"));
                }
                Arg::Slots(s)
            }
            Ty::Kind => {
                let id = read_id(r)?;
                let kind = EType::parse(&id).map_err(|()| r.error("argument.resource.not_found", &[&id, "minecraft:entity_type"]))?;
                if kind.is_none() {
                    missing.fatal.push(format!("实体 {id}"));
                }
                Arg::Kind(kind)
            }
            Ty::Effect => {
                let id = read_id(r)?;
                let e = effect(&id);
                if e.is_none() {
                    if !vanilla(Registry::Effect, &id) {
                        return Err(r.error("argument.resource.not_found", &[&id, "minecraft:mob_effect"]));
                    }
                    missing.fatal.push(format!("状态效果 {id}"));
                }
                Arg::Effect(e)
            }
            Ty::Particle => {
                let id = read_id(r)?;
                if !vanilla(Registry::Particle, &id) && !tags.has_particle(&id) {
                    return Err(r.error("particle.notFound", &[&id]));
                }
                if r.peek() == Some('{') {
                    snbt::read_compound(r)?;
                    missing.ignored.push(format!("粒子 {id} 的参数"));
                }
                Arg::Particle(Identifier::try_parse(&id).unwrap_or(Identifier::AIR))
            }
            Ty::GameMode => {
                let s = r.read_unquoted();
                let m = one_of(
                    r,
                    &s,
                    &[("survival", Some(GameMode::Survival)), ("creative", Some(GameMode::Creative)), ("adventure", None), ("spectator", Some(GameMode::Spectator))],
                    "argument.gamemode.invalid",
                    r.cursor,
                )?;
                if m.is_none() {
                    missing.fatal.push("冒险模式".into());
                }
                Arg::Mode(m)
            }
            Ty::Component => {
                let t = snbt::read_tag(r)?;
                super::component::check(&t, missing).map_err(|why| r.error_at(start, "argument.component.invalid", &[&why]))?;
                Arg::Tag(Arc::new(t))
            }
            Ty::Style => {
                let t = snbt::read_tag(r)?;
                let bad = |why: String| r.error_at(start, "argument.style.invalid", &[&why]);
                let Some(c) = t.as_compound() else { return Err(bad(format!("不是样式：{t}"))) };
                if let Some(v) = c.get("color").filter(|v| v.as_str().and_then(super::component::color).is_none()) {
                    return Err(bad(format!("没有颜色 {v}")));
                }
                Arg::Tag(Arc::new(t))
            }
            Ty::Tag => Arg::Tag(Arc::new(snbt::read_tag(r)?)),
            Ty::Compound => Arg::Tag(Arc::new(Tag::Compound(snbt::read_compound(r)?))),
            Ty::EntityNbt => {
                Arg::Tag(Arc::new(Tag::Compound(snbt::read_compound(r)?)))
            }
            Ty::Inline => match r.peek() {
                Some('{' | '[') => Arg::Tag(Arc::new(snbt::read_tag(r)?)),
                _ => Arg::Str(read_id(r)?),
            },
            // `UuidArgument.parse`
            Ty::Uuid => {
                let s: String = r.text[start..].iter().take_while(|c| c.is_ascii_hexdigit() || **c == '-').collect();
                let id = super::entities::parse_uuid(&s).ok_or_else(|| r.error("argument.uuid.invalid", &[]))?;
                r.cursor += s.len();
                Arg::Str(super::entities::uuid_text(id))
            }
            Ty::Path => Arg::Path(Arc::new(NbtPath::read(r)?)),
            Ty::Message => Arg::Message(Arc::new(message(r, tags, missing)?)),
            Ty::Function => {
                let tag = r.peek() == Some('#');
                r.cursor += tag as usize;
                Arg::Function { tag, id: read_id(r)? }
            }
        })
    }

    /// 补全时列出来的写法；能填玩家的，自己的名字由调用方加。
    pub fn examples(&self) -> &'static [&'static str] {
        match self {
            Ty::Bool => &["true", "false"],
            Ty::Target { players: true, .. } => &["@a", "@p", "@r", "@s"],
            Ty::Target { .. } | Ty::Holder { .. } => &["@a", "@e", "@n", "@p", "@r", "@s"],
            Ty::GameMode => &["survival", "creative", "spectator"],
            Ty::Anchor => &["feet", "eyes"],
            Ty::BlockPos | Ty::Vec3 => &["~ ~ ~"],
            Ty::Rotation | Ty::ColumnPos | Ty::Vec2 => &["~ ~"],
            Ty::Operation => &["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"],
            Ty::Heightmap => &["world_surface", "ocean_floor", "motion_blocking", "motion_blocking_no_leaves"],
            Ty::Criteria => &["dummy", "trigger"],
            Ty::TeamColor => super::component::COLOR_NAMES,
            Ty::Resource(_, all) => all,
            Ty::HexColor => &["F00", "FF0000"],
            _ => &[],
        }
    }
}

/// 引擎的状态效果：原版的按短名，别的按完整 id。
fn effect(id: &str) -> Option<Effect> {
    let (ns, path) = id.split_once(':')?;
    if ns == "minecraft" {
        return Effect::parse(path).filter(|e| e.key().starts_with("effect.minecraft."));
    }
    Effect::parse(id).or_else(|| Effect::parse(path).filter(|e| e.key() == format!("effect.{ns}.{}", path.replace('/', "."))))
}

// ---------------- 取参数 ----------------

/// 树和执行函数对不上时的错误：是写错了代码，不是玩家写错了命令。
fn lost(name: &str) -> CommandError {
    err("command.exception", &[&format!("没有参数 {name}")])
}

macro_rules! getters {
    ($($f:ident, $try:ident: $p:pat => $v:expr, $t:ty;)*) => {
        impl Args {
            $(
                #[allow(dead_code)]
                pub fn $f(&self, name: &str) -> Res<$t> {
                    self.$try(name).ok_or_else(|| lost(name))
                }
                /// 没写时是 None。
                #[allow(dead_code)]
                pub fn $try(&self, name: &str) -> Option<$t> {
                    match self.get(name)? {
                        $p => Some($v),
                        _ => None,
                    }
                }
            )*
        }
    };
}

getters! {
    bool, opt_bool: Arg::Bool(v) => *v, bool;
    int, opt_int: Arg::Int(v) => *v, i32;
    num, opt_num: Arg::Num(v) => *v, f64;
    str, opt_str: Arg::Str(v) => v, &str;
    ints, opt_ints: Arg::Ints(v) => *v, Bounds<i32>;
    doubles, opt_doubles: Arg::Doubles(v) => *v, Bounds<f64>;
    dialog, opt_dialog: Arg::Dialog(v) => v, &Arc<Dialog>;
    target, opt_target: Arg::Target(v) => v, &Arc<Selector>;
    holder, opt_holder: Arg::Holder(v) => v, &Holder;
    coords, opt_coords: Arg::Pos(v) => v, &Coords;
    anchor, opt_anchor: Arg::Anchor(v) => *v, Anchor;
    block, opt_block: Arg::Block(v) => v, &BlockArg;
    provider, opt_provider: Arg::Provider(v) => v, &Arc<Ref<Num>>;
    block_test, opt_block_test: Arg::BlockTest(v) => v, &Arc<BlockTest>;
    item, opt_item: Arg::Item(Some(v)) => *v, BlockId;
    item_test, opt_item_test: Arg::ItemTest(v) => v, &Arc<ItemTest>;
    slots, opt_slots: Arg::Slots(v) => *v, Slots;
    kind, opt_kind: Arg::Kind(Some(v)) => *v, EType;
    effect, opt_effect: Arg::Effect(Some(v)) => *v, Effect;
    particle, opt_particle: Arg::Particle(v) => *v, Identifier;
    mode, opt_mode: Arg::Mode(Some(v)) => *v, GameMode;
    tag, opt_tag: Arg::Tag(v) => v, &Arc<Tag>;
    path, opt_path: Arg::Path(v) => v, &Arc<NbtPath>;
    message, opt_message: Arg::Message(v) => v, &Arc<Message>;
}

impl Args {
    pub fn compound(&self, name: &str) -> Res<&Compound> {
        self.tag(name)?.as_compound().ok_or_else(|| lost(name))
    }
    /// (是不是标签, id)
    pub fn function(&self, name: &str) -> Res<(bool, &str)> {
        match self.get(name) {
            Some(Arg::Function { tag, id }) => Ok((*tag, id)),
            _ => Err(lost(name)),
        }
    }
}
