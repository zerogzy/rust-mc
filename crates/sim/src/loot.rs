//! 模组 jar 的战利品表和全局战利品修改器（openspec 变更 mod-recipes-loot，design.md D3～D8）。
//!
//! 照 26.3 的 `net.minecraft.world.level.storage.loot`（`LootTable`、`LootPool`、`entries`、`functions`、`predicates`、
//! `providers/number`）和 NeoForge 的 `common/loot`。原版和老模块的方块仍用规则表里的内部写法（`rules.rs`）。

use crate::hooks::{DataTypes, Registrar};
use crate::item::{Slot, Stack, max_stack};
use crate::recipes::RecipeCx;
use crate::rules::{Loot, Rules, jar};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use world::BlockId;
use world::blocks::reg;
use world::log::warn;

// ---------------- 给模组用的 ----------------

/// 全局战利品修改器（NeoForge `LootModifier`）。json 里的 `condition`、`priority` 由框架处理，条件成立才调。
pub trait LootModifier: Send + Sync + 'static {
    /// 改掉落的列表（`doApply`），返回改过的。
    fn apply(&self, loot: Vec<Stack>, cx: &mut LootCx) -> Vec<Stack>;
}

/// 掷战利品表时的上下文（26.3 `LootContext`）。
pub struct LootCx<'a> {
    pub(crate) rules: &'a Rules,
    pub(crate) table: String,
    pub(crate) block: Option<BlockId>,
    /// `None` = 上下文里没有工具（生物的战利品）；`Some(None)` = 空手。
    pub(crate) tool: Option<Slot>,
    pub(crate) by_player: bool,
    pub(crate) radius: Option<f32>,
    pub(crate) random: &'a mut dyn FnMut() -> f64,
    /// 正在掷的表，防止绕回来。
    pub(crate) visiting: Vec<String>,
    /// 生物的战利品：死的和打死它的（`entity_properties` 用）；方块的是空的。
    pub(crate) deaths: Deaths,
}

/// 战利品上下文里的几个实体（`LootContextParams.THIS_ENTITY`、`ATTACKING_ENTITY`、`DIRECT_ATTACKING_ENTITY`）。
#[derive(Clone, Default)]
pub(crate) struct Deaths {
    pub this: Option<Seen>,
    pub attacker: Option<Seen>,
    pub direct: Option<Seen>,
    /// `attacker` 身上每种附魔的最高等级，只算这种附魔管的格子（`EnchantmentHelper.getEnchantmentLevel`）。
    pub levels: Vec<(String, i32)>,
    /// 登记了的附魔：谓词里的附魔标签照它的算，数据包改过的也认。
    pub enchantments: Option<std::sync::Arc<crate::enchantment::Enchantments>>,
}

/// 条件看得到的一个实体。
#[derive(Clone)]
pub(crate) struct Seen {
    /// 类型全名。
    pub id: String,
    pub baby: bool,
    /// 个头（`AbstractCubeMob.getSize`）；没有这回事的是 None。
    pub size: Option<i64>,
    pub fire: bool,
    /// 手里那件上的附魔。
    pub weapon: Vec<(String, i32)>,
}

impl Seen {
    pub fn player() -> Self {
        Self { id: "minecraft:player".into(), baby: false, size: None, fire: false, weapon: Vec::new() }
    }
}

impl LootCx<'_> {
    /// 正在掷哪张表的 id，例如 `minecraft:blocks/dirt`（`getQueriedLootTableId`）。
    pub fn table(&self) -> &str {
        &self.table
    }

    /// 挖掉的方块；生物的战利品是 `None`。
    pub fn block(&self) -> Option<BlockId> {
        self.block
    }

    /// 手里的工具。
    pub fn tool(&self) -> Slot {
        self.tool.clone().flatten()
    }

    /// 生物是不是玩家打死的。
    pub fn killed_by_player(&self) -> bool {
        self.by_player
    }

    /// 0..1 的随机数。
    pub fn random(&mut self) -> f64 {
        (self.random)()
    }

    /// `random.nextInt(n)`
    fn below(&mut self, n: i64) -> i64 {
        ((self.random() * n as f64) as i64).min(n - 1).max(0)
    }

    /// 掷另一张表，不过修改器（照 `AddTableLootModifier` 用的 `getRandomItemsRaw`）。没有这张表时是空的。
    pub fn roll_table(&mut self, id: &str) -> Vec<Stack> {
        let mut raw = Vec::new();
        roll_id(&full(id), self, &mut raw);
        split(raw)
    }
}

/// 抹掉类型的修改器解析函数。
pub(crate) type ModifierParser = Arc<dyn Fn(&Value, &RecipeCx) -> Result<Box<dyn LootModifier>, String> + Send + Sync>;

impl Registrar<'_> {
    /// 登记修改器的种类 `<模组 id>:<path>`（NeoForge `GLOBAL_LOOT_MODIFIER_SERIALIZERS`）：`data/<命名空间>/loot_modifiers/`
    /// 下 `type` 是它的 json 交给 `parse`。重名时启动报错。
    pub fn loot_modifier<M: LootModifier>(&mut self, path: &str, parse: impl Fn(&Value, &RecipeCx) -> Result<M, String> + Send + Sync + 'static) {
        let Some(id) = self.own_id("战利品修改器", path) else { return };
        if self.ext::<DataTypes>().modifiers.iter().any(|m| m.0 == id) {
            self.error(format!("模组 {}：战利品修改器 {id} 登记了两次", self.mod_id()));
            return;
        }
        self.ext::<DataTypes>().modifiers.push((id, Arc::new(move |v, cx| parse(v, cx).map(|m| Box::new(m) as Box<dyn LootModifier>))));
    }
}

/// `neoforge:add_table`（`AddTableLootModifier`）。
struct AddTable(String);

impl LootModifier for AddTable {
    fn apply(&self, mut loot: Vec<Stack>, cx: &mut LootCx) -> Vec<Stack> {
        loot.extend(cx.roll_table(&self.0));
        loot
    }
}

// ---------------- 解析好的表 ----------------

/// `LootTable`。空的 = 什么都不掉。
#[derive(Default)]
struct Table {
    pools: Vec<Pool>,
    modifier: Vec<Func>,
}

struct Pool {
    entries: Vec<Entry>,
    cond: Option<Cond>,
    modifier: Vec<Func>,
    rolls: Num,
}

struct Entry {
    kind: Kind,
    cond: Option<Cond>,
    modifier: Vec<Func>,
    /// 幸运是 0，`quality` 不起作用。
    weight: i64,
}

enum Kind {
    Empty,
    Item([BlockId; 1]),
    /// 物品、`expand`。
    Tag(Vec<BlockId>, bool),
    Table(Vec<TableRef>, bool),
    Alternatives(Vec<Entry>),
    Sequence(Vec<Entry>),
    Group(Vec<Entry>),
}

enum TableRef {
    Id(String),
    Inline(Table),
}

struct Func {
    kind: FuncKind,
    cond: Option<Cond>,
}

enum FuncKind {
    SetCount(Num, bool),
    ExplosionDecay,
    Limit(Option<Num>, Option<Num>),
    /// `use_input_count`。
    Smelt(bool),
    Discard,
    SetItem(BlockId),
    SetPotion(crate::alchemy::Potion),
    /// `set_random_potion`：从这些里抽一种。
    RandomPotion(Vec<crate::alchemy::Potion>),
    Sequence(Vec<Func>),
    /// `apply_bonus`：按工具上这种附魔的等级加。
    Bonus(String, Bonus),
    /// `enchanted_count_increase`：附魔、每级加多少、最多几个（0 = 不限）。
    Increase(String, Num, i64),
    /// 没有药水时官方表里的 `set_potion`。
    Nothing,
}

/// `ApplyBonusCount.Formula`
enum Bonus {
    OreDrops,
    /// `bonusMultiplier`
    Uniform(i64),
    /// `extra`、`probability`：没有附魔时也掷 `extra` 次。
    Binomial(i64, f64),
}

/// `LevelBasedValue` 里战利品表用到的两种。
enum Leveled {
    Constant(f64),
    Linear { base: f64, above_first: f64 },
}

impl Leveled {
    fn at(&self, level: i32) -> f64 {
        match self {
            Leveled::Constant(v) => *v,
            Leveled::Linear { base, above_first } => base + above_first * f64::from(level - 1),
        }
    }
}

/// `EnchantmentPredicate`：哪几种（`None` = 哪种都行）、等级的上下限。
struct Enchanted {
    ids: Option<Vec<OneOf>>,
    levels: [i32; 2],
}

enum OneOf {
    Id(String),
    /// 标签（不带 `#`）和官方 jar 里它的成员；手边没有登记了的附魔时用后面的。
    Tag(String, Vec<String>),
}

impl Enchanted {
    fn fits(&self, have: &[(String, i32)], all: Option<&crate::enchantment::Enchantments>) -> bool {
        let is = |o: &OneOf, id: &String| match o {
            OneOf::Id(x) => x == id,
            OneOf::Tag(t, l) => all.map_or_else(|| l.contains(id), |all| all.has_tag(t, id)),
        };
        have.iter().any(|(id, n)| self.ids.as_ref().is_none_or(|l| l.iter().any(|o| is(o, id))) && (self.levels[0]..=self.levels[1]).contains(n))
    }
}

/// 这件东西上的附魔（附魔书里存着的不算）。
fn enchants(s: Option<&Stack>) -> Vec<(String, i32)> {
    s.filter(|s| !s.comps().is_empty()).map_or_else(Vec::new, |s| crate::enchantment::read(s, crate::enchantment::ENCHANTMENTS))
}

fn level(have: &[(String, i32)], id: &str) -> i32 {
    have.iter().find(|h| h.0 == id).map_or(0, |h| h.1)
}

enum Cond {
    Not(Box<Cond>),
    Any(Vec<Cond>),
    All(Vec<Cond>),
    Chance(Num),
    KilledByPlayer,
    Block { blocks: Option<Vec<BlockId>>, state: Vec<(String, Match)> },
    /// `random_chance_with_enchanted_bonus`：附魔、没有时的概率、有时的概率。
    KillerChance(String, f64, Leveled),
    /// `table_bonus`：附魔、每一级的概率。
    ToolChance(String, Vec<f64>),
    /// 工具是其中之一（物品的短名），带着这些附魔；`None` = 谓词没写物品。
    Tool(Option<Vec<&'static str>>, Vec<Enchanted>),
    Explosion,
    TableId(String),
    /// `entity_properties`：看哪个实体、类型（`None` = 没写）、着没着火、是不是幼体、手里那件的附魔；`never` = 写了引擎里不会成立的
    /// （坐骑：生物不骑生物）。
    Entity { who: Who, ids: Option<Vec<String>>, fire: Option<bool>, baby: Option<bool>, size: Option<[i64; 2]>, weapon: Vec<Enchanted>, never: bool },
}

/// `LootContext.EntityTarget`。
#[derive(Clone, Copy)]
enum Who {
    This,
    Attacker,
    Direct,
}

/// `StatePropertiesPredicate.ValueMatcher`。
enum Match {
    Exact(String),
    Range(Option<i64>, Option<i64>),
}

/// 数值提供器。整数的和小数的共用一份，解析时分开认。
enum Num {
    Const(f64),
    /// 小数的 `uniform`；整数的是 [`Num::UniformInt`]（两头都取得到）。
    Uniform(Box<Num>, Box<Num>),
    UniformInt(Box<Num>, Box<Num>),
    Binomial(Box<Num>, Box<Num>),
    /// `from_float`：去掉小数部分。
    Trunc(Box<Num>),
    Add(Vec<Num>),
    Mul(Vec<Num>),
    Min(Vec<Num>),
    Max(Vec<Num>),
    Sub(Box<Num>, Box<Num>),
}

/// 坏数据（`rolls` 写成几亿）时最多掷这么多次、一堆最多这么多个：原版会一直算下去，这里不让游戏卡死。
const MOST: i64 = 10_000;

// ---------------- 掷 ----------------

/// 掷出来、还没拆堆的一堆。
#[derive(Clone, Copy)]
struct Pile {
    id: BlockId,
    n: i64,
    potion: Option<crate::alchemy::Potion>,
}

impl Num {
    fn get(&self, cx: &mut LootCx) -> f64 {
        match self {
            Num::Const(v) => *v,
            Num::Uniform(a, b) => {
                let (a, b) = (a.get(cx), b.get(cx));
                if a >= b { a } else { cx.random() * (b - a) + a }
            }
            Num::UniformInt(a, b) => {
                let (a, b) = (a.get(cx), b.get(cx));
                if a >= b { a } else { (a + (cx.random() * (b - a + 1.0)).floor()).min(b) }
            }
            Num::Binomial(n, p) => {
                let (n, p) = (n.get(cx), p.get(cx));
                binomial(n as i64, p, cx) as f64
            }
            Num::Trunc(v) => v.get(cx).trunc(),
            Num::Add(l) => l.iter().map(|v| v.get(cx)).sum(),
            Num::Mul(l) => l.iter().map(|v| v.get(cx)).product(),
            Num::Min(l) => l.iter().map(|v| v.get(cx)).fold(f64::INFINITY, f64::min),
            Num::Max(l) => l.iter().map(|v| v.get(cx)).fold(f64::NEG_INFINITY, f64::max),
            Num::Sub(a, b) => a.get(cx) - b.get(cx),
        }
    }

    /// 整数；算出来不在 int 范围里的是 0（`ContextIntProvider.getInt`）。
    fn int(&self, cx: &mut LootCx) -> i64 {
        let v = self.get(cx);
        if (i32::MIN as f64..=i32::MAX as f64).contains(&v) { v as i64 } else { 0 }
    }
}

fn binomial(n: i64, p: f64, cx: &mut LootCx) -> i64 {
    (0..n.min(MOST)).filter(|_| cx.random() < p).count() as i64
}

impl Cond {
    fn test(&self, cx: &mut LootCx) -> bool {
        match self {
            Cond::Not(c) => !c.test(cx),
            Cond::Any(l) => l.iter().any(|c| c.test(cx)),
            Cond::All(l) => l.iter().all(|c| c.test(cx)),
            Cond::Chance(p) => {
                let p = p.get(cx);
                cx.random() < p
            }
            Cond::KilledByPlayer => cx.by_player,
            Cond::Block { blocks, state } => {
                let Some(b) = cx.block else { return false };
                let r = reg();
                blocks.as_ref().is_none_or(|l| l.iter().any(|&x| r.same_block(x, b)))
                    && state.iter().all(|(k, m)| {
                        r.get(b, k).is_some_and(|v| match m {
                            Match::Exact(x) => v == x,
                            Match::Range(lo, hi) => v.parse::<i64>().is_ok_and(|v| lo.is_none_or(|l| v >= l) && hi.is_none_or(|h| v <= h)),
                        })
                    })
            }
            Cond::KillerChance(id, plain, more) => {
                let n = level(&cx.deaths.levels, id);
                cx.random() < if n > 0 { more.at(n) } else { *plain }
            }
            Cond::ToolChance(id, chances) => {
                let n = level(&enchants(cx.tool().as_ref()), id).max(0) as usize;
                cx.random() < chances[n.min(chances.len() - 1)]
            }
            Cond::Tool(names, enchanted) => match &cx.tool {
                None => false,
                Some(tool) => names.as_ref().is_none_or(|l| tool.as_ref().is_some_and(|t| l.contains(&t.name()))) && (enchanted.is_empty() || { let have = enchants(tool.as_ref()); enchanted.iter().all(|e| e.fits(&have, cx.deaths.enchantments.as_deref())) }),
            },
            Cond::Explosion => match cx.radius {
                None => true,
                Some(r) => cx.random() <= 1.0 / r as f64,
            },
            Cond::TableId(id) => cx.table == *id,
            Cond::Entity { who, ids, fire, baby, size, weapon, never } => {
                let e = match who {
                    Who::This => &cx.deaths.this,
                    Who::Attacker => &cx.deaths.attacker,
                    Who::Direct => &cx.deaths.direct,
                };
                let sized = |e: &Seen| size.is_none_or(|[lo, hi]| e.size.is_some_and(|n| (lo..=hi).contains(&n)));
                !never && e.as_ref().is_some_and(|e| ids.as_ref().is_none_or(|l| l.contains(&e.id)) && fire.is_none_or(|f| f == e.fire) && baby.is_none_or(|b| b == e.baby) && sized(e) && weapon.iter().all(|w| w.fits(&e.weapon, cx.deaths.enchantments.as_deref())))
            }
        }
    }
}

impl Func {
    fn apply(&self, p: &mut Pile, cx: &mut LootCx) {
        if self.cond.as_ref().is_some_and(|c| !c.test(cx)) {
            return;
        }
        match &self.kind {
            FuncKind::SetCount(n, add) => p.n = (if *add { p.n } else { 0 }) + n.int(cx),
            FuncKind::ExplosionDecay => {
                if let Some(r) = cx.radius {
                    p.n = (0..p.n).filter(|_| cx.random() <= 1.0 / r as f64).count() as i64;
                }
            }
            FuncKind::Limit(lo, hi) => {
                let lo = lo.as_ref().map(|v| v.int(cx));
                let hi = hi.as_ref().map(|v| v.int(cx));
                p.n = p.n.max(lo.unwrap_or(i64::MIN)).min(hi.unwrap_or(i64::MAX));
            }
            FuncKind::Smelt(input) => {
                if p.n > 0
                    && let Some((out, _)) = cx.rules.cook_in("furnace", p.id)
                {
                    let n = if *input { p.n } else { 1 } * out.count as i64;
                    *p = Pile { id: out.id, n: n.min(max_stack(out.id) as i64), potion: None };
                }
            }
            FuncKind::Discard => p.n = 0,
            FuncKind::SetItem(id) => p.id = *id,
            FuncKind::SetPotion(potion) => p.potion = Some(*potion),
            FuncKind::RandomPotion(l) if l.is_empty() => {}
            FuncKind::RandomPotion(l) => p.potion = l.get((cx.random() * l.len() as f64) as usize).copied().or(p.potion),
            FuncKind::Sequence(l) => l.iter().for_each(|f| f.apply(p, cx)),
            FuncKind::Bonus(id, formula) => {
                if cx.tool.is_some() {
                    let n = i64::from(level(&enchants(cx.tool().as_ref()), id));
                    // 等级是 0 的不掷随机数，结果一样
                    match formula {
                        Bonus::OreDrops if n > 0 => p.n *= (cx.below(n + 2) - 1).max(0) + 1,
                        Bonus::Uniform(k) if n > 0 => p.n += cx.below(k * n + 1),
                        Bonus::Binomial(extra, chance) => p.n += binomial(n + extra, *chance, cx),
                        _ => {}
                    }
                }
            }
            FuncKind::Increase(id, count, limit) => {
                let n = level(&cx.deaths.levels, id);
                if n != 0 {
                    // Math.round
                    p.n += (f64::from(n) * count.get(cx) + 0.5).floor() as i64;
                    if *limit > 0 {
                        p.n = p.n.min(*limit);
                    }
                }
            }
            FuncKind::Nothing => {}
        }
        p.n = p.n.clamp(0, MOST);
    }
}

/// 展开出来的一个候选（`LootPoolEntry`）。
struct Pick<'t> {
    weight: i64,
    items: &'t [BlockId],
    tables: &'t [TableRef],
    /// 从里到外的函数：条目自己的，再是包着它的组合条目的。
    funcs: Vec<&'t [Func]>,
}

impl Entry {
    /// `LootPoolEntryContainer.expand`：把候选加进 `out`，返回成没成。
    fn expand<'t>(&'t self, cx: &mut LootCx, out: &mut Vec<Pick<'t>>) -> bool {
        if self.cond.as_ref().is_some_and(|c| !c.test(cx)) {
            return false;
        }
        let from = out.len();
        let mut one = |items: &'t [BlockId], tables: &'t [TableRef]| out.push(Pick { weight: self.weight, items, tables, funcs: Vec::new() });
        let ok = match &self.kind {
            Kind::Empty => {
                one(&[], &[]);
                true
            }
            Kind::Item(i) => {
                one(i, &[]);
                true
            }
            Kind::Tag(l, false) => {
                one(l, &[]);
                true
            }
            Kind::Tag(l, true) => {
                l.chunks(1).for_each(|i| one(i, &[]));
                true
            }
            Kind::Table(l, false) => {
                one(&[], l);
                true
            }
            Kind::Table(l, true) => {
                l.chunks(1).for_each(|t| one(&[], t));
                true
            }
            Kind::Alternatives(l) => l.iter().any(|e| e.expand(cx, out)),
            Kind::Sequence(l) => l.iter().all(|e| e.expand(cx, out)),
            Kind::Group(l) => {
                l.iter().for_each(|e| {
                    e.expand(cx, out);
                });
                true
            }
        };
        if !self.modifier.is_empty() {
            out[from..].iter_mut().for_each(|p| p.funcs.push(&self.modifier));
        }
        ok
    }
}

impl Table {
    /// `getRandomItemsRaw`。
    fn roll(&self, cx: &mut LootCx, out: &mut Vec<Pile>) {
        for pool in &self.pools {
            if pool.cond.as_ref().is_some_and(|c| !c.test(cx)) {
                continue;
            }
            // bonus_rolls 乘幸运，幸运是 0
            for _ in 0..pool.rolls.int(cx).min(MOST) {
                let mut picks = Vec::new();
                for e in &pool.entries {
                    e.expand(cx, &mut picks);
                }
                picks.retain(|p| p.weight > 0);
                let total: i64 = picks.iter().map(|p| p.weight).sum();
                let pick = match &picks[..] {
                    [] => continue,
                    [one] => one,
                    all => {
                        let mut k = ((cx.random() * total as f64) as i64).min(total - 1);
                        all.iter().find(|p| {
                            k -= p.weight;
                            k < 0
                        }).expect("k 小于总权重")
                    }
                };
                let mut got: Vec<Pile> = pick.items.iter().map(|&id| Pile { id, n: 1, potion: None }).collect();
                for t in pick.tables {
                    match t {
                        TableRef::Id(id) => roll_id(id, cx, &mut got),
                        TableRef::Inline(t) => t.roll(cx, &mut got),
                    }
                }
                for mut p in got {
                    for f in pick.funcs.iter().copied().flatten().chain(&pool.modifier).chain(&self.modifier) {
                        f.apply(&mut p, cx);
                    }
                    out.push(p);
                }
            }
        }
    }
}

/// 掷 jar 里 id（全名）是 `id` 的表。没有、绕回来时写警告，不掉东西。
fn roll_id(id: &str, cx: &mut LootCx, out: &mut Vec<Pile>) {
    let rules = cx.rules;
    let Some(t) = rules.jar_loot.tables.get(id) else {
        warn(format!("战利品表 {} 用到的表 {id} 不存在（只找模组 jar 里的）", cx.table));
        return;
    };
    if cx.visiting.iter().any(|v| v == id) {
        warn(format!("战利品表 {id} 绕回了自己，这一层不掉东西"));
        return;
    }
    cx.visiting.push(id.to_string());
    t.roll(cx, out);
    cx.visiting.pop();
}

/// `LootTable.createStackSplitter`：按最大堆叠数拆开，空的丢掉。
fn split(l: Vec<Pile>) -> Vec<Stack> {
    let mut out = Vec::new();
    for mut p in l {
        let max = max_stack(p.id).max(1);
        while p.n > 0 {
            let n = p.n.min(max as i64);
            out.push(p.potion.map_or_else(|| Stack::new(p.id, n as u8), |x| x.stack(p.id, n as u8)));
            p.n -= n;
        }
    }
    out
}

// ---------------- 读 jar ----------------

/// 模组 jar 里的战利品表和修改器。
#[derive(Default)]
pub(crate) struct JarLoot {
    /// 全名（`rmc_test_a:blocks/widget`）→ 表。
    tables: HashMap<String, Table>,
    /// 方块名（[`world::blocks::Block::name`]）→ 表的全名。
    blocks: HashMap<String, String>,
    /// 引擎原有的、官方的表提到附魔的方块：方块名 → 表的全名。工具上有附魔时才用（enchantment-loot design.md D2）。
    enchanted: HashMap<String, String>,
    /// 按先后排好。
    modifiers: Vec<Modifier>,
}

struct Modifier {
    id: String,
    priority: i64,
    cond: Option<Cond>,
    run: Box<dyn LootModifier>,
}

/// 补上 `minecraft:`。
fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// 读 `data/<命名空间>/loot_table/`、`loot_modifiers/`。`j` 是规则表的 json（查物品标签）。
pub(crate) fn load(j: &Value, jars: &modjar::Jars, types: &DataTypes) -> JarLoot {
    let mut all = JarLoot::default();
    for f in jars.data_files("loot_table") {
        let id = format!("{}:{}", f.namespace, f.path);
        let Some(v) = jar::parse(&f.bytes, &format!("战利品表 {id}"), &f.jar) else { continue };
        let block = f.path.strip_prefix("blocks/");
        let table = (Parse { j, block: block.is_some(), official: false }).table(&v).unwrap_or_else(|e| {
            warn(format!("战利品表 {id} 用了不支持的写法 {e}，这张表不掉东西"));
            Table::default()
        });
        if let Some(path) = block {
            let b = format!("{}:{path}", f.namespace);
            all.blocks.insert(reg().find(&b).map_or(b, |b| b.name.to_string()), id.clone());
        }
        all.tables.insert(id, table);
    }
    official(j, &mut all);
    if types.enchantments {
        enchanted_blocks(j, &mut all);
    }
    let cx = RecipeCx::new(j);
    // 同一个 id 后面的 jar 盖掉前面的（资源包的规矩）
    let mut mods: HashMap<String, Modifier> = HashMap::new();
    for f in jars.data_files("loot_modifiers") {
        let id = format!("{}:{}", f.namespace, f.path);
        let Some(v) = jar::parse(&f.bytes, &format!("战利品修改器 {id}"), &f.jar) else { continue };
        let ty = full(v["type"].as_str().unwrap_or(""));
        let made = if ty == "neoforge:add_table" {
            v["table"].as_str().map(|t| Box::new(AddTable(full(t))) as Box<dyn LootModifier>).ok_or_else(|| "没有 table".to_string())
        } else if let Some((_, parse)) = types.modifiers.iter().find(|m| m.0.as_str() == ty) {
            parse(&v, &cx)
        } else {
            warn(format!("战利品修改器 {id} 的种类 {ty} 没有模组登记，跳过"));
            continue;
        };
        let made = made.and_then(|run| {
            jar::no_conditions(&v)?;
            let priority = v.get("priority").map_or(Ok(1000), |p| p.as_i64().ok_or(format!("priority {p}")))?;
            Ok(Modifier { id: id.clone(), priority, cond: Parse { j, block: false, official: false }.cond_of(&v)?, run })
        });
        match made {
            Ok(m) => {
                mods.insert(id, m);
            }
            Err(e) => warn(format!("战利品修改器 {id}（{ty}）不加载：{e}")),
        }
    }
    all.modifiers = mods.into_values().collect();
    all.modifiers.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    all
}

/// 注册到 `minecraft` 的模组生物的表（掉落，有的还有剪下来的）、模组方块的表，从官方 jar 读（vanilla-extra-mobs design.md D3、
/// vanilla-extra-workstations design.md D3）；模组 jar 里有同名的用模组的。
fn official(j: &Value, all: &mut JarLoot) {
    let own = crate::mob::types::all().iter().filter(|t| t.id.namespace() == "minecraft");
    let mobs = own.flat_map(|t| ["entities", "shearing"].map(|d| format!("minecraft:{d}/{}", t.id.path())));
    let r = reg();
    let added = r.blocks.iter().enumerate().filter(|(i, b)| b.ident.namespace() == "minecraft" && crate::behavior::of(*i as u16).is_some());
    let blocks = added.map(|(_, b)| format!("minecraft:blocks/{}", b.ident.path()));
    let ids: Vec<String> = mobs.chain(blocks).filter(|id| !all.tables.contains_key(id)).collect();
    if ids.is_empty() {
        return;
    }
    let names: Vec<String> = ids.iter().map(|id| format!("data/minecraft/loot_table/{}.json", &id["minecraft:".len()..])).collect();
    let Some(files) = modjar::read_official(&names) else {
        let count = |d: &str| ids.iter().filter(|id| id.starts_with(d)).count();
        warn(format!("读不到官方 jar，{} 种原版生物、{} 种原版方块什么都不掉", count("minecraft:entities/"), count("minecraft:blocks/")));
        return;
    };
    for (id, bytes) in ids.into_iter().zip(files) {
        let Some(v) = bytes.and_then(|b| jar::parse(&b, &format!("战利品表 {id}"), "官方 jar")) else { continue };
        let block = id.strip_prefix("minecraft:blocks/");
        match (Parse { j, block: block.is_some(), official: true }).table(&v) {
            Ok(t) => {
                if let Some(b) = block {
                    all.blocks.insert(b.to_string(), id.clone());
                }
                all.tables.insert(id, t);
            }
            Err(e) => warn(format!("官方 jar 的战利品表 {id} 用了不支持的写法 {e}，这张表不掉东西")),
        }
    }
}

/// 引擎原有的方块里官方的表提到附魔的（精准采集、时运），读一份进 `enchanted`。没有附魔时照旧用规则表里的内部写法。
fn enchanted_blocks(j: &Value, all: &mut JarLoot) {
    // 看全部方块，不看规则表：只有精准采集才掉的（玻璃、冰、蜂巢）规则表里没有
    let names: Vec<&str> = reg().blocks.iter().filter(|b| b.ident.namespace() == "minecraft" && !all.blocks.contains_key(b.name)).map(|b| b.name).collect();
    let files: Vec<String> = names.iter().map(|n| format!("data/minecraft/loot_table/blocks/{n}.json")).collect();
    let Some(files) = modjar::read_official(&files) else {
        warn("读不到官方 jar，附了魔的工具挖原版方块和没有附魔时掉的一样");
        return;
    };
    for (name, bytes) in names.into_iter().zip(files) {
        let Some(bytes) = bytes.filter(|b| ["tool/can_silk_touch", "minecraft:fortune"].iter().any(|w| b.windows(w.len()).any(|x| x == w.as_bytes()))) else { continue };
        let id = format!("minecraft:blocks/{name}");
        let Some(v) = jar::parse(&bytes, &format!("战利品表 {id}"), "官方 jar") else { continue };
        match (Parse { j, block: true, official: true }).table(&v) {
            Ok(t) => {
                all.enchanted.insert(name.to_string(), id.clone());
                all.tables.entry(id).or_insert(t);
            }
            Err(e) => warn(format!("官方 jar 的战利品表 {id} 用了不支持的写法 {e}，附了魔的工具挖它和没有附魔时掉的一样")),
        }
    }
}

/// `enchantment` 那一项的完整 id。
fn enchantment(v: &Value) -> Result<String, String> {
    v["enchantment"].as_str().map(full).ok_or_else(|| "（没有 enchantment）".to_string())
}

/// 物品谓词的 `predicates`：只认 `minecraft:enchantments`，一列 `EnchantmentPredicate`，每个都要对上。
fn enchanted(v: &Value) -> Result<Vec<Enchanted>, String> {
    let all = v.as_object().ok_or("（predicates 不是对象）")?;
    if let Some(k) = all.keys().find(|k| full(k) != "minecraft:enchantments") {
        return Err(format!("（物品谓词的 {k}）"));
    }
    let id = |s: &str| match s.strip_prefix('#') {
        Some(t) => official_tag("enchantment", t).map(|l| OneOf::Tag(full(t), l)).ok_or_else(|| format!("（附魔标签 {s} 读不到）")),
        None => Ok(OneOf::Id(full(s))),
    };
    let ids = |v: &Value| match v {
        Value::String(s) => Ok(vec![id(s)?]),
        Value::Array(l) => l.iter().map(|s| id(s.as_str().ok_or("（附魔谓词的 enchantments）")?)).collect::<Result<Vec<_>, String>>(),
        _ => Err("（附魔谓词的 enchantments）".to_string()),
    };
    let one = |v: &Value| -> Result<Enchanted, String> {
        let side = |k: &str, none: i32| v["levels"].get(k).map_or(Ok(none), |n| n.as_i64().map(|n| n as i32).ok_or("（附魔谓词的 levels）"));
        let levels = match &v["levels"] {
            Value::Null | Value::Object(_) => [side("min", i32::MIN)?, side("max", i32::MAX)?],
            n => [n.as_i64().ok_or("（附魔谓词的 levels）")? as i32; 2],
        };
        Ok(Enchanted { ids: v.get("enchantments").map(ids).transpose()?, levels })
    };
    all.values().map(|l| l.as_array().ok_or("（附魔谓词不是列表）")).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().map(one).collect()
}

/// 官方 jar 里 `tags/<dir>/` 下的标签 `tag`（不带 `#`）的成员，标签套标签的展开。读不到是 None。
pub(crate) fn official_tag(dir: &str, tag: &str) -> Option<Vec<String>> {
    let (mut out, mut todo, mut seen) = (Vec::new(), vec![full(tag)], Vec::new());
    while let Some(t) = todo.pop() {
        if seen.contains(&t) {
            continue;
        }
        let path = t.strip_prefix("minecraft:")?;
        let b = modjar::read_official(&[format!("data/minecraft/tags/{dir}/{path}.json")])?.pop()??;
        let v: Value = serde_json::from_slice(&b).ok()?;
        for e in v["values"].as_array()?.iter().filter_map(Value::as_str) {
            match e.strip_prefix('#') {
                Some(t) => todo.push(full(t)),
                None => out.push(full(e)),
            }
        }
        seen.push(t);
    }
    Some(out)
}

/// 解析用的。出错时返回那个不支持的写法。
struct Parse<'a> {
    j: &'a Value,
    /// 方块的表：旧键里只有点名的几种忽略，`random_chance` 不支持（design.md D3）。
    block: bool,
    /// 官方 jar 里的表：引擎没有的物品、标签只空掉那一项，不让整张表作废。
    official: bool,
}

/// 带种类的对象的种类，补上 `minecraft:`；引用注册表的写法（字符串）不支持。
fn kind_of(v: &Value) -> Result<String, String> {
    match v {
        Value::Object(m) => m.get("type").and_then(Value::as_str).map(full).ok_or_else(|| "（没有 type）".to_string()),
        Value::String(s) => Err(format!("（引用 {s}）")),
        _ => Err("（不是对象）".to_string()),
    }
}

fn list<'v>(v: &'v Value, key: &str) -> Result<&'v Vec<Value>, String> {
    v[key].as_array().ok_or_else(|| format!("（{key} 不是列表）"))
}

/// 可以省略的布尔。
fn flag(v: &Value, key: &str, default: bool) -> Result<bool, String> {
    v.get(key).map_or(Ok(default), |b| b.as_bool().ok_or_else(|| format!("（{key} 不是布尔）")))
}

fn item(v: &Value) -> Result<BlockId, String> {
    let n = v.as_str().ok_or("（物品 id 不是字符串）")?;
    reg().item(n).ok_or_else(|| format!("（物品 {n} 不存在）"))
}

impl Parse<'_> {
    fn table(&self, v: &Value) -> Result<Table, String> {
        if !v.is_object() {
            return Err("（表不是对象）".into());
        }
        jar::no_conditions(v)?;
        self.old_functions(v)?;
        let pools = if v.get("pools").is_some() { list(v, "pools")?.iter().map(|p| self.pool(p)).collect::<Result<_, _>>()? } else { Vec::new() };
        Ok(Table { pools, modifier: self.modifier(v)? })
    }

    fn pool(&self, v: &Value) -> Result<Pool, String> {
        self.old_functions(v)?;
        let entries = list(v, "entries")?.iter().map(|e| self.entry(e)).collect::<Result<_, _>>()?;
        if let Some(b) = v.get("bonus_rolls") {
            num(b, false)?;
        }
        let rolls = num(v.get("rolls").ok_or("（池没有 rolls）")?, true)?;
        Ok(Pool { entries, cond: self.conditions(v)?, modifier: self.modifier(v)?, rolls })
    }

    fn entry(&self, v: &Value) -> Result<Entry, String> {
        let ty = kind_of(v)?;
        let children = || -> Result<Vec<Entry>, String> {
            if v.get("children").is_none() {
                return Ok(Vec::new());
            }
            list(v, "children")?.iter().map(|e| self.entry(e)).collect()
        };
        let kind = match ty.as_str() {
            "minecraft:empty" => Kind::Empty,
            "minecraft:item" => match item(&v["name"]) {
                Ok(i) => Kind::Item([i]),
                Err(e) if self.official => {
                    warn(format!("官方 jar 的战利品表里{e}，这一项不掉"));
                    Kind::Empty
                }
                Err(e) => return Err(e),
            },
            "minecraft:tag" => match jar::item_ids(self.j, &v["items"]) {
                Ok(l) => Kind::Tag(l, flag(v, "expand", false)?),
                Err(e) if self.official => {
                    warn(format!("官方 jar 的战利品表里{e}，这一项不掉"));
                    Kind::Empty
                }
                Err(e) => return Err(e),
            },
            "minecraft:loot_table" => {
                let one = |t: &Value| match t {
                    Value::String(s) if s.starts_with('#') => Err(format!("（战利品表的标签 {s}）")),
                    Value::String(s) => Ok(TableRef::Id(full(s))),
                    t => self.table(t).map(TableRef::Inline),
                };
                let l = match &v["value"] {
                    Value::Array(l) => l.iter().map(one).collect::<Result<_, _>>()?,
                    t => vec![one(t)?],
                };
                Kind::Table(l, flag(v, "expand", false)?)
            }
            "minecraft:alternatives" => Kind::Alternatives(children()?),
            "minecraft:sequence" => Kind::Sequence(children()?),
            "minecraft:group" => Kind::Group(children()?),
            _ => return Err(ty),
        };
        self.old_functions(v)?;
        let weight = v.get("weight").map_or(Ok(1), |w| w.as_i64().ok_or("（weight 不是整数）"))?;
        Ok(Entry { kind, cond: self.conditions(v)?, modifier: self.modifier(v)?, weight: weight.clamp(0, i32::MAX as i64) })
    }

    /// `modifier`：一个函数，或者一个列表。
    fn modifier(&self, v: &Value) -> Result<Vec<Func>, String> {
        match v.get("modifier") {
            None => Ok(Vec::new()),
            Some(Value::Array(l)) => l.iter().map(|f| self.func(f)).collect(),
            Some(f) => Ok(vec![self.func(f)?]),
        }
    }

    fn func(&self, v: &Value) -> Result<Func, String> {
        // 列表里还能再套列表（SequenceFunction.INLINE_CODEC）
        if let Value::Array(l) = v {
            return Ok(Func { kind: FuncKind::Sequence(l.iter().map(|f| self.func(f)).collect::<Result<_, _>>()?), cond: None });
        }
        let ty = kind_of(v)?;
        let kind = match ty.as_str() {
            "minecraft:set_count" => FuncKind::SetCount(num(&v["count"], true)?, flag(v, "add", false)?),
            "minecraft:explosion_decay" => FuncKind::ExplosionDecay,
            "minecraft:limit_count" => {
                let l = v["limit"].as_object().ok_or("（limit 不是对象）")?;
                let side = |k: &str| l.get(k).map(|n| num(n, true)).transpose();
                FuncKind::Limit(side("min")?, side("max")?)
            }
            "minecraft:furnace_smelt" => FuncKind::Smelt(flag(v, "use_input_count", true)?),
            "minecraft:discard" => FuncKind::Discard,
            "minecraft:set_item" => FuncKind::SetItem(item(&v["item"])?),
            "minecraft:sequence" => FuncKind::Sequence(list(v, "functions")?.iter().map(|f| self.func(f)).collect::<Result<_, _>>()?),
            "minecraft:apply_bonus" => {
                let p = &v["parameters"];
                let formula = match full(v["formula"].as_str().unwrap_or("")).as_str() {
                    "minecraft:ore_drops" => Bonus::OreDrops,
                    "minecraft:uniform_bonus_count" => Bonus::Uniform(p["bonusMultiplier"].as_i64().ok_or("（apply_bonus 的 bonusMultiplier）")?),
                    "minecraft:binomial_with_bonus_count" => Bonus::Binomial(p["extra"].as_i64().ok_or("（apply_bonus 的 extra）")?, p["probability"].as_f64().ok_or("（apply_bonus 的 probability）")?),
                    f => return Err(format!("（apply_bonus 的 formula {f}）")),
                };
                FuncKind::Bonus(enchantment(v)?, formula)
            }
            "minecraft:enchanted_count_increase" => {
                let limit = v.get("limit").map_or(Ok(0), |l| l.as_i64().ok_or("（enchanted_count_increase 的 limit）"))?;
                FuncKind::Increase(enchantment(v)?, num(&v["count"], false)?, limit)
            }
            // 没有模组登记药水时官方表里会带药水的物品也没有，那一项已经空了
            "minecraft:set_potion" if self.official && !crate::alchemy::any() => FuncKind::Nothing,
            "minecraft:set_potion" if crate::alchemy::any() => {
                let id = full(v["id"].as_str().ok_or("（set_potion 的 id）")?);
                FuncKind::SetPotion(crate::alchemy::Potion::parse(&id).ok_or_else(|| format!("（set_potion 的药水 {id}）"))?)
            }
            // options 不写是全部，写成一个或者一串 id；标签还不认（debt.md）
            "minecraft:set_random_potion" if crate::alchemy::any() => {
                let one = |v: &Value| {
                    let id = full(v.as_str().ok_or("（set_random_potion 的 options）")?);
                    crate::alchemy::Potion::parse(&id).ok_or_else(|| format!("（set_random_potion 的药水 {id}）"))
                };
                FuncKind::RandomPotion(match v.get("options") {
                    None => crate::alchemy::all().collect(),
                    Some(Value::Array(l)) => l.iter().map(one).collect::<Result<_, _>>()?,
                    Some(v) => vec![one(v)?],
                })
            }
            // 起过的名字带在掉落上由引擎管（和引擎的熔炉、箱子一样），不走战利品表
            "minecraft:copy_components" if self.official && self.block && v["source"] == "block_entity" && v["include"] == serde_json::json!(["minecraft:custom_name"]) => FuncKind::Nothing,
            // 蜂巢、蜂箱里的蜜蜂和蜂蜜由 `Edits::drops` 写到物品上（enchantment-loot design.md D6）
            "minecraft:copy_components" if self.official && self.block && v["source"] == "block_entity" && v["include"] == serde_json::json!(["minecraft:bees"]) => FuncKind::Nothing,
            "minecraft:copy_state" if self.official && self.block && v["properties"] == serde_json::json!(["honey_level"]) => FuncKind::Nothing,
            _ => return Err(ty),
        };
        Ok(Func { kind, cond: self.cond_of(v)? })
    }

    /// 池、条目的条件：新键 `condition`，加上方块表里旧键的 `match_tool`（design.md D3）。
    fn conditions(&self, v: &Value) -> Result<Option<Cond>, String> {
        let new = self.cond_of(v)?;
        let old = self.old_conditions(v)?;
        Ok(match (new, old.is_empty()) {
            (new, true) => new,
            (new, false) => Some(Cond::All(new.into_iter().chain(old).collect())),
        })
    }

    fn cond_of(&self, v: &Value) -> Result<Option<Cond>, String> {
        v.get("condition").map(|c| self.cond(c)).transpose()
    }

    fn cond(&self, v: &Value) -> Result<Cond, String> {
        // 引用：只认官方 jar 里的这两个（`data/minecraft/predicate/tool/`，enchantment-loot design.md D4）
        match v.as_str().map(full).as_deref() {
            Some("minecraft:tool/can_shear") => return Ok(Cond::Tool(Some(vec!["shears"]), Vec::new())),
            Some("minecraft:tool/can_silk_touch") => {
                return Ok(Cond::Tool(None, vec![Enchanted { ids: Some(vec![OneOf::Id("minecraft:silk_touch".into())]), levels: [1, i32::MAX] }]));
            }
            _ => {}
        }
        let ty = kind_of(v)?;
        let terms = || list(v, "terms")?.iter().map(|c| self.cond(c)).collect::<Result<Vec<_>, String>>();
        Ok(match ty.as_str() {
            "minecraft:inverted" => Cond::Not(Box::new(self.cond(&v["term"])?)),
            "minecraft:any_of" => Cond::Any(terms()?),
            "minecraft:all_of" => Cond::All(terms()?),
            "minecraft:random_chance" if !self.block || self.official => Cond::Chance(num(&v["chance"], false)?),
            "minecraft:random_chance_with_enchanted_bonus" => {
                let more = &v["enchanted_chance"];
                let more = match more.as_f64() {
                    Some(n) => Leveled::Constant(n),
                    None if kind_of(more)? == "minecraft:linear" => {
                        let part = |k: &str| more[k].as_f64().ok_or_else(|| format!("（linear 的 {k}）"));
                        Leveled::Linear { base: part("base")?, above_first: part("per_level_above_first")? }
                    }
                    None => return Err(format!("（enchanted_chance {more}）")),
                };
                Cond::KillerChance(enchantment(v)?, v["unenchanted_chance"].as_f64().ok_or("（unenchanted_chance）")?, more)
            }
            "minecraft:table_bonus" => {
                let chances = list(v, "chances")?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>().filter(|l| !l.is_empty());
                Cond::ToolChance(enchantment(v)?, chances.ok_or("（table_bonus 的 chances）")?)
            }
            "minecraft:killed_by_player" => Cond::KilledByPlayer,
            "minecraft:survives_explosion" => Cond::Explosion,
            "minecraft:match_tool" => self.tool(v)?,
            "minecraft:match_block" => self.block_cond(v)?,
            "minecraft:entity_properties" => self.entity_cond(v)?,
            // `DamageSourcePredicate`：只认打死它的是谁
            "minecraft:damage_source_properties" => match v["predicate"].as_object().filter(|p| p.keys().all(|k| k == "source_entity")) {
                Some(p) => self.entity_cond(&serde_json::json!({ "entity": "attacker", "predicate": p.get("source_entity") }))?,
                None => return Err("（damage_source_properties 的写法）".into()),
            },
            "neoforge:loot_table_id" => Cond::TableId(full(v["loot_table_id"].as_str().ok_or("（没有 loot_table_id）")?)),
            _ => return Err(ty),
        })
    }

    /// `match_tool` 的谓词照 `ItemPredicate`：只认 `items` 和 `predicates` 里的附魔，不认识的键忽略（窗户马赛克玻璃的
    /// `enchantments` 就是这样）。
    fn tool(&self, v: &Value) -> Result<Cond, String> {
        let Some(p) = v.get("predicate") else { return Ok(Cond::Tool(None, Vec::new())) };
        let p = p.as_object().ok_or("（match_tool 的谓词不是对象）")?;
        if let Some(k) = ["count", "components"].into_iter().find(|k| p.contains_key(*k)) {
            return Err(format!("（match_tool 谓词的 {k}）"));
        }
        let enchanted = p.get("predicates").map_or(Ok(Vec::new()), enchanted)?;
        let names = |l: Vec<BlockId>| l.into_iter().filter_map(|i| reg().item_of(i)).map(|i| i.name).collect();
        Ok(Cond::Tool(p.get("items").map(|x| self.tool_items(x)).transpose()?.map(names), enchanted))
    }

    /// 谓词的 `items`。规则表里只有引擎用到的标签，官方的表用到别的（紫水晶簇的 `cluster_max_harvestables`）时从 jar 里读。
    fn tool_items(&self, v: &Value) -> Result<Vec<BlockId>, String> {
        jar::item_ids(self.j, v).or_else(|e| {
            let tag = v.as_str().and_then(|s| s.strip_prefix('#')).filter(|_| self.official);
            let all = tag.and_then(|t| official_tag("item", t)).ok_or(e)?;
            Ok(all.iter().filter_map(|id| reg().item(id)).collect())
        })
    }

    /// `entity_properties`（`LootItemEntityPropertyCondition`、`EntityPredicate`）：只认生物的表用到的几样。
    fn entity_cond(&self, v: &Value) -> Result<Cond, String> {
        let who = match v["entity"].as_str().unwrap_or("") {
            "this" => Who::This,
            "attacker" => Who::Attacker,
            "direct_attacker" => Who::Direct,
            e => return Err(format!("（entity_properties 的 entity {e}）")),
        };
        let (mut ids, mut fire, mut baby, mut size, mut weapon, mut never) = (None, None, None, None, Vec::new(), false);
        for (k, x) in v.get("predicate").and_then(Value::as_object).into_iter().flatten() {
            match full(k).as_str() {
                "minecraft:entity_type" => {
                    let one = |s: &str| match s.strip_prefix('#') {
                        Some(t) => official_tag("entity_type", t).ok_or_else(|| format!("（实体标签 {s} 读不到）")),
                        None => Ok(vec![full(s)]),
                    };
                    let names: Vec<&str> = x.as_array().map_or_else(|| x.as_str().into_iter().collect(), |l| l.iter().filter_map(Value::as_str).collect());
                    ids = Some(names.into_iter().map(one).collect::<Result<Vec<_>, _>>()?.concat());
                }
                "minecraft:flags" => {
                    for (f, on) in x.as_object().ok_or("（flags 不是对象）")? {
                        let on = on.as_bool().ok_or_else(|| format!("（flags 的 {f}）"))?;
                        match f.as_str() {
                            "is_on_fire" => fire = Some(on),
                            "is_baby" => baby = Some(on),
                            _ => return Err(format!("（flags 的 {f}）")),
                        }
                    }
                }
                // `CubeMobPredicate`
                "minecraft:type_specific/cube_mob" => {
                    size = match x.get("size") {
                        None => Some([1, i64::MAX]),
                        Some(Value::Object(o)) => Some([o.get("min").and_then(Value::as_i64).unwrap_or(i64::MIN), o.get("max").and_then(Value::as_i64).unwrap_or(i64::MAX)]),
                        Some(n) => Some([n.as_i64().ok_or("（cube_mob 的 size 写法）")?; 2]),
                    }
                }
                // 生物不骑生物
                "minecraft:vehicle" => never = true,
                // 只有青蛙的花色用到，引擎没有青蛙
                "minecraft:components" if x.as_object().is_some_and(|o| o.keys().all(|k| k == "minecraft:frog/variant")) => never = true,
                // 只认主手的附魔
                "minecraft:equipment" => match (x.as_object(), x.pointer("/mainhand/predicates")) {
                    (Some(all), Some(p)) if all.len() == 1 && x["mainhand"].as_object().is_some_and(|m| m.len() == 1) => weapon = enchanted(p)?,
                    _ => return Err("（entity_properties 的 equipment 写法）".into()),
                },
                k => return Err(format!("（entity_properties 的 {k}）")),
            }
        }
        Ok(Cond::Entity { who, ids, fire, baby, size, weapon, never })
    }

    /// `match_block`（`BlockPredicate`）：`blocks`、`state`。
    fn block_cond(&self, v: &Value) -> Result<Cond, String> {
        if let Some(k) = ["nbt", "components", "predicates"].into_iter().find(|k| v.get(*k).is_some()) {
            return Err(format!("（match_block 的 {k}）"));
        }
        let r = reg();
        let one = |x: &Value| -> Result<Vec<BlockId>, String> {
            let s = x.as_str().ok_or("（match_block 的 blocks 写法）")?;
            match s.strip_prefix('#') {
                Some(t) => {
                    let t = t.strip_prefix("minecraft:").unwrap_or(t);
                    let l: Vec<BlockId> = r.blocks.iter().map(|b| b.base).filter(|&b| r.tag(b, t)).collect();
                    if l.is_empty() { Err(format!("（方块标签 {s} 不存在）")) } else { Ok(l) }
                }
                None => r.default_of(s).map(|b| vec![b]).ok_or_else(|| format!("（方块 {s} 不存在）")),
            }
        };
        let blocks = match v.get("blocks") {
            None => None,
            Some(Value::Array(l)) => Some(l.iter().map(one).collect::<Result<Vec<_>, _>>()?.concat()),
            Some(x) => Some(one(x)?),
        };
        let mut state = Vec::new();
        if let Some(s) = v.get("state") {
            for (k, x) in s.as_object().ok_or("（match_block 的 state 不是对象）")? {
                let side = |n: &str| x.get(n).map(|v| v.as_str().and_then(|s| s.parse().ok()).ok_or_else(|| format!("（state 的 {k} 的 {n}）"))).transpose();
                let m = match x {
                    Value::String(s) => Match::Exact(s.clone()),
                    Value::Object(_) => Match::Range(side("min")?, side("max")?),
                    _ => return Err(format!("（state 的 {k} 不是字符串）")),
                };
                state.push((k.clone(), m));
            }
        }
        Ok(Cond::Block { blocks, state })
    }

    /// 旧键 `conditions`（1.21）：26.3 不认，忽略。方块表里 `match_tool` 照旧算、别的没点名的照旧报不支持，等用户定
    /// （现行规格 mod-resources「方块战利品表」的场景，design.md D3）。
    fn old_conditions(&self, v: &Value) -> Result<Vec<Cond>, String> {
        let mut out = Vec::new();
        if !self.block {
            return Ok(out);
        }
        for c in v.get("conditions").and_then(Value::as_array).into_iter().flatten() {
            let ty = full(c["condition"].as_str().unwrap_or(""));
            match ty.as_str() {
                "minecraft:survives_explosion" | "minecraft:block_state_property" => {}
                "minecraft:match_tool" => out.push(self.tool(c)?),
                _ => return Err(ty),
            }
        }
        Ok(out)
    }

    /// 旧键 `functions`（1.21）：同上，`set_count`、`explosion_decay` 忽略，别的照旧报不支持。
    fn old_functions(&self, v: &Value) -> Result<(), String> {
        if !self.block {
            return Ok(());
        }
        for f in v.get("functions").and_then(Value::as_array).into_iter().flatten() {
            let ty = full(f["function"].as_str().unwrap_or(""));
            if !matches!(ty.as_str(), "minecraft:set_count" | "minecraft:explosion_decay") {
                return Err(ty);
            }
        }
        Ok(())
    }
}

/// 数值提供器；`int` = 要整数的地方（`ContextIntProvider`），否则是小数的（`ContextFloatProvider`）。
fn num(v: &Value, int: bool) -> Result<Num, String> {
    // Codec.INT 对写成小数的数去掉小数部分
    let cut = |n: f64| if int { n.trunc() } else { n };
    if let Some(n) = v.as_f64() {
        return Ok(Num::Const(cut(n)));
    }
    let ty = kind_of(v).map_err(|e| format!("（数值 {v}：{e}）"))?;
    let at = |k: &str, int: bool| v.get(k).ok_or_else(|| format!("（{ty} 没有 {k}）")).and_then(|x| num(x, int)).map(Box::new);
    let inputs = || -> Result<Vec<Num>, String> {
        let l = match &v["inputs"] {
            Value::Array(l) => l.iter().map(|x| num(x, int)).collect::<Result<Vec<_>, _>>()?,
            Value::Null => Vec::new(),
            x => vec![num(x, int)?],
        };
        if l.is_empty() { Err(format!("（{ty} 没有 inputs）")) } else { Ok(l) }
    };
    Ok(match ty.as_str() {
        "minecraft:constant" => Num::Const(cut(v["value"].as_f64().ok_or("（constant 没有 value）")?)),
        "minecraft:uniform" if int => Num::UniformInt(at("min", true)?, at("max", true)?),
        "minecraft:uniform" => Num::Uniform(at("min", false)?, at("max", false)?),
        "minecraft:binomial" if int => Num::Binomial(at("n", true)?, at("p", false)?),
        "minecraft:from_float" if int => Num::Trunc(at("input", false)?),
        "minecraft:from_int" if !int => *at("input", true)?,
        "minecraft:add" => Num::Add(inputs()?),
        "minecraft:mul" => Num::Mul(inputs()?),
        "minecraft:min" => Num::Min(inputs()?),
        "minecraft:max" => Num::Max(inputs()?),
        "minecraft:sub" => Num::Sub(at("left", int)?, at("right", int)?),
        _ => return Err(ty),
    })
}

// ---------------- 掉落入口 ----------------

impl JarLoot {
    fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.modifiers.is_empty()
    }

    /// 依次过修改器（`CommonHooks.modifyLoot`）：条件成立的才调；panic 的记错误，用它之前的列表接着做。
    fn modify(&self, mut loot: Vec<Stack>, cx: &mut LootCx) -> Vec<Stack> {
        for m in &self.modifiers {
            if m.cond.as_ref().is_some_and(|c| !c.test(cx)) {
                continue;
            }
            let before = loot.clone();
            loot = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.run.apply(loot, cx))) {
                Ok(l) => l,
                Err(_) => {
                    cx.visiting.clear();
                    world::log::error(format!("战利品修改器 {} 处理 {} 时出错，这次跳过它", m.id, cx.table));
                    before
                }
            };
        }
        loot.retain(|s| s.count > 0);
        loot
    }
}

impl Rules {
    /// 挖掉、炸掉方块掉什么：jar 的表，没有时用原有的表，再过修改器（design.md D6、D8）。
    pub(crate) fn block_loot(&self, c: Loot, radius: Option<f32>) -> Vec<Stack> {
        let standing = self.standing_table(c.block);
        let name = standing.as_deref().unwrap_or(reg().block(c.block).name);
        // 没有附魔的工具只多看这一眼
        let special = || self.jar_loot.enchanted.get(name).filter(|_| !enchants(c.tool.as_ref()).is_empty());
        let special = if c.tool.as_ref().is_some_and(|t| !t.comps().is_empty()) { special() } else { None };
        if self.jar_loot.is_empty() && special.is_none() {
            return self.table(name, c);
        }
        let own = self.jar_loot.blocks.get(name).or(special);
        let Loot { block, tool, above, random } = c;
        let base = if own.is_none() { self.table(name, Loot { block, tool: tool.clone(), above, random: &mut *random }) } else { Vec::new() };
        if own.is_none() && self.jar_loot.modifiers.is_empty() {
            return base;
        }
        let table = own.cloned().unwrap_or_else(|| {
            let id = reg().block_ident(block);
            format!("{}:blocks/{}", id.namespace(), standing.as_deref().unwrap_or(id.path()))
        });
        // 附了魔的工具只有玩家拿着挖：雪的表要有 `this`
        let deaths = Deaths { this: special.map(|_| Seen::player()), ..Deaths::default() };
        let mut cx = LootCx { rules: self, table, block: Some(block), tool: Some(tool), by_player: false, radius, random, visiting: Vec::new(), deaths };
        let list = match own {
            Some(id) => cx.roll_table(id),
            None => base,
        };
        self.jar_loot.modify(list, &mut cx)
    }

    /// 贴墙的（火把、告示牌、旗帜、头颅、珊瑚扇）自己没有表时，用立着的那种的（`Blocks.wallVariant`）。
    fn standing_table(&self, block: BlockId) -> Option<String> {
        let own = reg().block(block).name;
        let has = |n: &str| self.loot.contains_key(n) || self.jar_loot.blocks.contains_key(n) || self.jar_loot.enchanted.contains_key(n);
        (own.contains("wall_") && !has(own)).then(|| own.replacen("wall_", "", 1)).filter(|n| has(n))
    }

    /// 这个方块的掉落是不是按 jar 的表掷的。
    pub(crate) fn has_jar_block_loot(&self, block: BlockId) -> bool {
        !self.jar_loot.is_empty() && self.jar_loot.blocks.contains_key(self.standing_table(block).as_deref().unwrap_or(reg().block(block).name))
    }

    /// 工具附了魔时改用官方的表的方块（引擎原有的）。
    pub fn enchanted_tables(&self) -> impl Iterator<Item = &str> {
        self.jar_loot.enchanted.keys().map(String::as_str)
    }

    /// 这个名字的方块的掉落是不是一直按 jar 的表掷。
    pub fn has_mod_table(&self, name: &str) -> bool {
        self.jar_loot.blocks.contains_key(name)
    }

    /// 有没有全局修改器。
    pub(crate) fn has_loot_modifiers(&self) -> bool {
        !self.jar_loot.modifiers.is_empty()
    }

    /// 掷模组 jar 里的一张表 `id`（全名），不过修改器（照 `LootTable.getRandomItemsRaw`）。没有这张表时是空的。
    pub fn roll_table(&self, id: &str, tool: Slot, random: &mut dyn FnMut() -> f64) -> Vec<Stack> {
        LootCx { rules: self, table: id.to_string(), block: None, tool: Some(tool), by_player: true, radius: None, random, visiting: Vec::new(), deaths: Deaths::default() }.roll_table(id)
    }

    /// 生物死了掉什么（表 `id`，全名）：`base` 是原有生物已经掷出来的；`None` 时掷 jar 里的表（没有就是空的）。再过修改器。
    pub(crate) fn mob_loot(&self, id: String, base: Option<Vec<Stack>>, by_player: bool, deaths: Deaths, random: &mut dyn FnMut() -> f64) -> Vec<Stack> {
        let mut cx = LootCx { rules: self, table: id.clone(), block: None, tool: None, by_player, radius: None, random, visiting: Vec::new(), deaths };
        let list = match base {
            Some(l) => l,
            None if self.jar_loot.tables.contains_key(&id) => cx.roll_table(&id),
            None => Vec::new(),
        };
        self.jar_loot.modify(list, &mut cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(v: Value) -> Result<Table, String> {
        Parse { j: &json!({ "tags": {} }), block: true, official: false }.table(&v)
    }

    // monsters / 原版的战利品表 / 表里有引擎没有的物品
    #[test]
    fn official_table_skips_missing_items() {
        let v = json!({ "pools": [
            { "rolls": 1, "entries": [{ "type": "minecraft:item", "name": "minecraft:rmc_test_nothing" }] },
            { "rolls": 1, "entries": [{ "type": "minecraft:tag", "items": "#minecraft:rmc_test_nothing", "expand": true }] },
            { "rolls": 1, "entries": [{ "type": "minecraft:item", "name": "minecraft:bone" }] },
        ] });
        let j = json!({ "tags": {} });
        assert!(Parse { j: &j, block: false, official: false }.table(&v).is_err(), "模组的表照旧整张不用");
        assert_eq!(roll(&Parse { j: &j, block: false, official: true }.table(&v).unwrap(), 0.5), [("bone", 1)]);
    }

    /// `entity_properties` 只看写了的几样；坐骑、附魔武器在引擎里不会成立。
    #[test]
    fn entity_conditions() {
        let j = json!({ "tags": {} });
        let p = Parse { j: &j, block: false, official: true };
        let seen = |id: &str, baby: bool| Some(Seen { id: id.into(), baby, ..Seen::player() });
        let deaths = Deaths { this: seen("minecraft:zombie", true), attacker: seen("minecraft:skeleton", false), ..Deaths::default() };
        for (who, predicate, want) in [
            ("this", json!({ "minecraft:flags": { "is_baby": true } }), true),
            ("this", json!({ "minecraft:flags": { "is_on_fire": true } }), false),
            ("this", json!({ "minecraft:flags": { "is_baby": true }, "minecraft:vehicle": { "minecraft:entity_type": "minecraft:chicken" } }), false),
            ("attacker", json!({ "minecraft:entity_type": "minecraft:skeleton" }), true),
            ("attacker", json!({ "minecraft:entity_type": ["minecraft:stray", "minecraft:zombie"] }), false),
            ("direct_attacker", json!({}), false),
        ] {
            let c = p.cond(&json!({ "type": "minecraft:entity_properties", "entity": who, "predicate": predicate })).unwrap();
            let mut random = || 0.5;
            let mut cx = LootCx { rules: crate::rules::rules(), table: "minecraft:entities/zombie".into(), block: None, tool: None, by_player: false, radius: None, random: &mut random, visiting: Vec::new(), deaths: deaths.clone() };
            assert_eq!(c.test(&mut cx), want, "{who} {predicate}");
        }
        assert!(p.cond(&json!({ "type": "minecraft:entity_properties", "entity": "this", "predicate": { "minecraft:nbt": "{}" } })).is_err());
    }

    /// 掷一次，随机数总是 `r`。
    fn roll(t: &Table, r: f64) -> Vec<(&'static str, u8)> {
        let mut random = || r;
        let mut cx = LootCx { rules: crate::rules::rules(), table: "minecraft:blocks/dirt".into(), block: None, tool: Some(None), by_player: false, radius: None, random: &mut random, visiting: Vec::new(), deaths: Deaths::default() };
        let mut out = Vec::new();
        t.roll(&mut cx, &mut out);
        split(out).iter().map(|s| (s.name(), s.count)).collect()
    }

    fn dirt(count: Value) -> Value {
        json!({ "pools": [{ "rolls": 1, "entries": [{ "type": "minecraft:item", "name": "minecraft:dirt", "modifier": { "type": "minecraft:set_count", "count": count } }] }] })
    }

    #[test]
    fn number_providers() {
        for (v, r, want) in [
            (json!(3), 0.5, 3),
            // Codec.INT 去掉小数部分
            (json!(3.9), 0.5, 3),
            (json!({"type": "minecraft:constant", "value": 5}), 0.5, 5),
            (json!({"type": "uniform", "min": 2, "max": 4}), 0.0, 2),
            (json!({"type": "uniform", "min": 2, "max": 4}), 0.999, 4),
            (json!({"type": "minecraft:binomial", "n": 6, "p": 0.5}), 0.4, 6),
            (json!({"type": "minecraft:from_float", "input": 2.75}), 0.5, 2),
            (json!({"type": "minecraft:from_float", "input": {"type": "uniform", "min": 1.0, "max": 4.0}}), 0.5, 2),
            (json!({"type": "minecraft:from_float", "input": {"type": "from_int", "input": 7}}), 0.5, 7),
            (json!({"type": "minecraft:add", "inputs": [2, 3]}), 0.5, 5),
            (json!({"type": "minecraft:mul", "inputs": [2, 3]}), 0.5, 6),
            (json!({"type": "minecraft:min", "inputs": [2, 3]}), 0.5, 2),
            (json!({"type": "minecraft:max", "inputs": [2, 3]}), 0.5, 3),
            (json!({"type": "minecraft:sub", "left": 9, "right": 5}), 0.5, 4),
        ] {
            assert_eq!(roll(&parse(dirt(v.clone())).unwrap_or_else(|e| panic!("{v}：{e}")), r), [("dirt", want)], "{v}");
        }
        // 负数、0 不掉；超出 int 的是 0（ContextIntProvider.getInt）
        for v in [json!(0), json!(-3), json!({"type": "minecraft:binomial", "n": 6, "p": 0.4}), json!({"type": "minecraft:mul", "inputs": [2_000_000_000, 2]})] {
            assert_eq!(roll(&parse(dirt(v.clone())).unwrap(), 0.5), [], "{v}");
        }
        for v in [json!("ns:id"), json!({"type": "minecraft:score"}), json!({"type": "minecraft:add", "inputs": []}), json!({"min": 1, "max": 2}), json!(null), json!([1])] {
            assert!(parse(dirt(v.clone())).is_err(), "{v} 应报错");
        }
    }

    /// 坏 json 返回错误或者不掉，不 panic、不卡死。
    #[test]
    fn broken_tables() {
        let item = json!({ "type": "minecraft:item", "name": "minecraft:dirt" });
        for v in [
            json!(1),
            json!([]),
            json!({ "pools": 3 }),
            json!({ "pools": [7] }),
            json!({ "pools": [{ "entries": [item] }] }),
            json!({ "pools": [{ "rolls": 1 }] }),
            json!({ "pools": [{ "rolls": 1, "entries": ["x"] }] }),
            json!({ "pools": [{ "rolls": 1, "entries": [{ "type": "minecraft:item" }] }] }),
            json!({ "pools": [{ "rolls": 1, "entries": [{ "type": "minecraft:item", "name": "rmc_test_x:nothing" }] }] }),
            json!({ "pools": [{ "rolls": 1, "entries": [item], "condition": "ns:id" }] }),
            json!({ "pools": [{ "rolls": 1, "entries": [item], "condition": { "type": "minecraft:any_of" } }] }),
            json!({ "pools": [{ "rolls": 1, "entries": [item], "modifier": [3] }] }),
        ] {
            assert!(parse(v.clone()).is_err(), "{v} 应报错");
        }
        let rolls = |n: Value| parse(json!({ "pools": [{ "rolls": n, "entries": [item] }] })).unwrap();
        assert_eq!(roll(&rolls(json!(-5)), 0.5), []);
        assert_eq!(roll(&rolls(json!(2_000_000_000)), 0.5).len(), MOST as usize);
        assert_eq!(roll(&parse(json!({})).unwrap(), 0.5), []);
        // 权重加起来是 0、随机数取到边上
        let all = |w: i64| parse(json!({ "pools": [{ "rolls": 1, "entries": [{ "type": "item", "name": "dirt", "weight": w }, { "type": "item", "name": "stone", "weight": w }] }] })).unwrap();
        assert_eq!(roll(&all(0), 0.5), []);
        assert_eq!(roll(&all(-4), 0.5), []);
        assert_eq!(roll(&all(1), 1.0), [("stone", 1)]);
        assert_eq!(roll(&all(i64::MAX), 0.0), [("dirt", 1)]);
    }

    /// 旧键：点名的几种忽略，`match_tool` 照旧算，别的报不支持（design.md D3）；新键的 `random_chance` 方块表不支持。
    #[test]
    fn old_keys() {
        let pool = |k: &str, v: Value| {
            let mut p = json!({ "rolls": 1, "entries": [{ "type": "minecraft:item", "name": "minecraft:dirt" }] });
            p[k] = v;
            json!({ "pools": [p] })
        };
        for c in ["survives_explosion", "block_state_property"] {
            assert_eq!(roll(&parse(pool("conditions", json!([{ "condition": format!("minecraft:{c}") }]))).unwrap(), 0.5), [("dirt", 1)]);
        }
        let tool = pool("conditions", json!([{ "condition": "minecraft:match_tool", "predicate": { "items": "minecraft:stick" } }]));
        assert_eq!(roll(&parse(tool).unwrap(), 0.5), []);
        assert_eq!(parse(pool("conditions", json!([{ "condition": "minecraft:random_chance", "chance": 1.0 }]))).err().as_deref(), Some("minecraft:random_chance"));
        assert_eq!(parse(pool("condition", json!({ "type": "minecraft:random_chance", "chance": 1.0 }))).err().as_deref(), Some("minecraft:random_chance"));
        assert_eq!(parse(pool("functions", json!([{ "function": "minecraft:set_potion" }]))).err().as_deref(), Some("minecraft:set_potion"));
        let other = Parse { j: &json!({ "tags": {} }), block: false, official: false };
        assert_eq!(roll(&other.table(&pool("condition", json!({ "type": "minecraft:random_chance", "chance": 0.3 }))).unwrap(), 0.5), []);
        assert_eq!(roll(&other.table(&pool("functions", json!([{ "function": "minecraft:set_potion" }]))).unwrap(), 0.5), [("dirt", 1)]);
    }

    /// 场景没覆盖到的函数、条件、条目。
    #[test]
    fn other_kinds() {
        let one = |entry: Value| parse(json!({ "pools": [{ "rolls": 1, "entries": [entry] }] })).unwrap_or_else(|e| panic!("{entry}：{e}"));
        let func = |f: Value| one(json!({ "type": "minecraft:item", "name": "minecraft:dirt", "modifier": [{ "type": "minecraft:set_count", "count": 3 }, f] }));
        let bonus = |formula: &str, p: Value| func(json!({ "type": "minecraft:apply_bonus", "enchantment": "minecraft:fortune", "formula": formula, "parameters": p }));
        assert_eq!(roll(&func(json!({ "type": "minecraft:discard" })), 0.5), []);
        assert_eq!(roll(&func(json!({ "type": "minecraft:set_item", "item": "minecraft:stone" })), 0.5), [("stone", 3)]);
        let add = json!({ "type": "minecraft:set_count", "count": 1, "add": true });
        assert_eq!(roll(&func(json!({ "type": "minecraft:sequence", "functions": [add, [add]] })), 0.5), [("dirt", 5)]);
        assert_eq!(roll(&bonus("minecraft:ore_drops", json!({})), 0.9), [("dirt", 3)]);
        assert_eq!(roll(&bonus("minecraft:uniform_bonus_count", json!({ "bonusMultiplier": 2 })), 0.9), [("dirt", 3)]);
        // 没有附魔也掷 extra 次
        assert_eq!(roll(&bonus("minecraft:binomial_with_bonus_count", json!({ "extra": 2, "probability": 0.6 })), 0.5), [("dirt", 5)]);
        assert_eq!(roll(&bonus("minecraft:binomial_with_bonus_count", json!({ "extra": 2, "probability": 0.6 })), 0.7), [("dirt", 3)]);

        let cond = |c: Value| one(json!({ "type": "minecraft:item", "name": "minecraft:dirt", "condition": c }));
        let table = cond(json!({ "type": "minecraft:table_bonus", "enchantment": "minecraft:fortune", "chances": [0.2, 1.0] }));
        assert_eq!((roll(&table, 0.1).len(), roll(&table, 0.3).len()), (1, 0));
        let looting = cond(json!({ "type": "minecraft:random_chance_with_enchanted_bonus", "enchantment": "minecraft:looting", "unenchanted_chance": 0.2, "enchanted_chance": 1.0 }));
        assert_eq!((roll(&looting, 0.1).len(), roll(&looting, 0.3).len()), (1, 0));
        let id = |id: &str| cond(json!({ "type": "neoforge:loot_table_id", "loot_table_id": id }));
        assert_eq!((roll(&id("minecraft:blocks/dirt"), 0.5).len(), roll(&id("minecraft:blocks/stone"), 0.5).len()), (1, 0));

        assert_eq!(roll(&one(json!({ "type": "minecraft:empty" })), 0.5), []);
        // expand 为真：每种各算一个候选
        let tag = |expand: bool| one(json!({ "type": "minecraft:tag", "items": ["minecraft:dirt", "minecraft:stone"], "expand": expand }));
        assert_eq!(roll(&tag(false), 0.9), [("dirt", 1), ("stone", 1)]);
        assert_eq!((roll(&tag(true), 0.1), roll(&tag(true), 0.9)), (vec![("dirt", 1)], vec![("stone", 1)]));
        // 组合条目的函数做在子条目的后面
        let group = one(json!({ "type": "minecraft:group", "children": [{ "type": "minecraft:item", "name": "minecraft:dirt", "modifier": { "type": "minecraft:set_count", "count": 3 } }], "modifier": { "type": "minecraft:limit_count", "limit": { "max": 2 } } }));
        assert_eq!(roll(&group, 0.5), [("dirt", 2)]);
    }
}
