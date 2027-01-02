//! 命令用的战利品表、谓词、物品修饰器、槽来源（openspec 变更 commands-items design.md D4～D8），照原版 26.3
//! `world/level/storage/loot`。和 `sim::loot`（给模组 jar 掉落用的旧引擎）是两回事。
//!
//! 每一份都解析成闭包。引用别的 id 时只记 id，用到时再去 [`Loot`] 里找，所以可以互相引用；绕回自己时写警告、当没有。

pub(super) mod arg;
mod cond;
pub(crate) mod effect;
mod ench;
mod entry;
mod explore;
mod func;
mod item;
mod number;
pub(crate) mod disk;
mod predicate;
pub(crate) mod read;
mod trade;

pub(super) use arg::SlotsArg;
pub(super) use cond::{Cond, Who, fits};
pub(super) use ench::Definitions;
pub(super) use crate::enchantment::Enchantment;
pub(super) use entry::Table;
pub(super) use func::Func;
pub(super) use item::{HOLDING, Item};
pub(super) use read::P;

use super::advancement::Advancement;
use super::entity::EntityId;
use super::exec::Ctx;
use super::full_id;
use super::function::{TagBook, members, tag_files};
use super::slots::{Place, SlotSource};
use crate::components;
use crate::damage_type::{self, DamageType};
use crate::enchantment::Enchantments;
use crate::enchantment_provider::Provider;
use crate::item::{Slot, Stack};
use glam::{DVec3, IVec3};
use levelgen::RandomSource;
use modjar::pack::Pack;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use world::BlockId;
use world::log::warn;
use world::tag::Entry;

/// 附魔的标签在 `tags/` 下的哪个目录。
const ENCHANTMENT: &str = "enchantment";

/// 数据文件的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Table,
    Predicate,
    Modifier,
    Slots,
    Int,
    Float,
    Enchantment,
    /// 进度（变更 advancements）：全部由 `commands/advancement` 载入时读。
    Advancement,
    /// 一笔交易、一级里有哪些交易（变更 vanilla-extra-villager-mob）。
    Trade,
    TradeSet,
}

impl Kind {
    const ALL: [Kind; 10] = [
        Kind::Table,
        Kind::Predicate,
        Kind::Modifier,
        Kind::Slots,
        Kind::Int,
        Kind::Float,
        Kind::Enchantment,
        Kind::Advancement,
        Kind::Trade,
        Kind::TradeSet,
    ];

    /// 数据包里的目录，也是注册表的名字。
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Table => "loot_table",
            Kind::Predicate => "predicate",
            Kind::Modifier => "item_modifier",
            Kind::Slots => "slot_source",
            Kind::Int => "context_int_provider",
            Kind::Float => "context_float_provider",
            Kind::Enchantment => "enchantment",
            Kind::Advancement => "advancement",
            Kind::Trade => "villager_trade",
            Kind::TradeSet => "trade_set",
        }
    }
}

/// 读好的一份。
#[derive(Clone)]
pub(crate) enum Made {
    Table(Arc<Table>),
    Cond(Cond),
    Func(Func),
    Slots(SlotSource),
    Int(number::Int),
    Float(number::Float),
    Enchantment(Arc<Enchantment>),
    Advancement(Arc<Advancement>),
    Trade(Arc<trade::VillagerTrade>),
    TradeSet(Arc<trade::TradeSet>),
}

type Tags = HashMap<(String, String), Option<Arc<Vec<String>>>>;

/// 官方 jar、模组 jar、世界的数据包里的全部内容；后面的盖前面的。jar 里的用到时才解析。
#[derive(Default)]
pub(crate) struct Loot {
    generation: u32,
    // 未装包的默认命令库仍提供原版配方。
    vanilla_disabled: bool,
    vanilla_at: usize,
    pub(crate) world_table: crate::rules::WorldRules,
    vanilla: Option<Arc<Pack>>,
    packs: Arc<Vec<Pack>>,
    /// 在第几个包（0 是官方 jar，后面是 `packs`）的哪个文件。
    files: HashMap<(Kind, String), (usize, String)>,
    made: Mutex<HashMap<(Kind, String), Option<Made>>>,
    /// 写得不对的，和原因。
    bad: Mutex<Vec<(Kind, String, String)>>,
    tags: Mutex<Tags>,
    /// 能学会的配方：完整 id → 在配方书里有几条。
    recipes: OnceLock<BTreeMap<String, i32>>,
    /// 打开世界时读到的伤害种类，不在 `files` 里。
    damages: Arc<Damages>,
    /// 伤害种类的标签，展开了的。
    damage_tags: OnceLock<HashMap<String, Arc<Vec<String>>>>,
    /// 附魔的定义，不在 `files` 里。
    enchants: Arc<Definitions>,
    /// 刚打开世界，不是重读。
    opening: bool,
    /// 官方 jar 里的附魔算不算登记（`Registrar::vanilla_enchantments`）。
    official_enchantments: bool,
}

/// 文件里的伤害种类，标签没填；写错了的是 None。
pub(crate) type Damages = BTreeMap<String, Option<DamageType>>;

/// 伤害种类只在打开世界时读（`RegistryDataLoader.WORLD_REGISTRIES`），标签每次重读。
fn read_damages(vanilla: Option<&Pack>, packs: &[Pack]) -> Damages {
    let mut files = BTreeMap::new();
    for p in vanilla.into_iter().chain(packs) {
        files.extend(p.data(DAMAGE_TYPE, ".json").map(|(id, file)| (id, (p, file))));
    }
    let read = |(id, (p, file)): (String, (&Pack, String))| {
        let made = p.read(&file).ok_or_else(|| "读不出来".to_string()).and_then(|b| json(&b)).and_then(|v| read::damage_type(&id, &components::of_json(&v)));
        let made = made.map_err(|e| warn(format!("数据包 {} 的 {file} 写得不对，当作没有：{e}", p.name))).ok();
        (id, made)
    };
    files.into_iter().map(read).collect()
}

/// 伤害种类在数据包里的目录，也是注册表的名字。
const DAMAGE_TYPE: &str = "damage_type";

/// 原版能学会的配方：(名字, 几条, 工作台合成出来的物品)（`tools/命令导出/recipes.py` 导出）。
fn vanilla_recipes() -> impl Iterator<Item = (&'static str, i32, Option<Crafting>)> {
    include_str!("../../../data/vanilla_recipes.txt").lines().filter_map(|l| {
        let mut w = l.split(' ');
        let (name, shows) = (w.next()?, w.next()?.parse().ok()?);
        let made = w.next().map(|out| Crafting { id: name, out, need: w.next() });
        Some((name, shows, made))
    })
}

/// 工作台上的一个原版配方。
#[derive(Clone, Copy)]
struct Crafting {
    id: &'static str,
    out: &'static str,
    /// 每一份材料能用哪些物品，`a|b;c`；个数不固定的没写。
    need: Option<&'static str>,
}

impl Crafting {
    /// 这些材料能不能一份对一份配上（不看摆法：产物一样的几个配方，材料都不一样）。
    fn fits(&self, grid: &[&str]) -> bool {
        fn pair(need: &[&str], grid: &[&str], used: &mut Vec<bool>) -> bool {
            let Some((want, rest)) = need.split_first() else { return true };
            (0..grid.len()).any(|i| {
                if used[i] || !want.split('|').any(|w| w == grid[i]) {
                    return false;
                }
                used[i] = true;
                let ok = pair(rest, grid, used);
                used[i] = false;
                ok
            })
        }
        self.need.is_none_or(|need| {
            let need: Vec<&str> = need.split(';').collect();
            need.len() == grid.len() && pair(&need, grid, &mut vec![false; grid.len()])
        })
    }
}

/// 工作台上用这些材料合成出这种物品的原版配方（完整 id）。
pub(super) fn crafted_by(item: &str, grid: &[&str]) -> Vec<String> {
    static BY: OnceLock<HashMap<&'static str, Vec<Crafting>>> = OnceLock::new();
    let by = BY.get_or_init(|| {
        let mut by: HashMap<_, Vec<_>> = HashMap::new();
        for made in vanilla_recipes().filter_map(|r| r.2) {
            by.entry(made.out).or_default().push(made);
        }
        by
    });
    by.get(item).into_iter().flatten().filter(|r| r.fits(grid)).map(|r| full_id(r.id)).collect()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 顺着 `uses` 从 `from` 走得到 `to`，或者就是它。
fn reaches(uses: &HashMap<&str, Vec<&str>>, from: &str, to: &str) -> bool {
    let (mut todo, mut seen) = (vec![from], HashSet::new());
    while let Some(t) = todo.pop() {
        if t == to {
            return true;
        }
        if seen.insert(t) {
            todo.extend(uses.get(t).into_iter().flatten());
        }
    }
    false
}

fn json(b: &[u8]) -> Result<serde_json::Value, String> {
    serde_json::from_slice(modjar::strip_bom(b)).map_err(|e| e.to_string())
}

impl Loot {
    /// `before`：重读之前的，伤害种类和附魔的定义接着用它的；None 就是现在才打开世界，从这些包里读。
    pub fn new(vanilla: Option<Arc<Pack>>, packs: Arc<Vec<Pack>>, vanilla_at: Option<usize>, official_enchantments: bool, before: Option<&Loot>) -> Self {
        let opening = before.is_none();
        let damages = before.map_or_else(|| Arc::new(read_damages(vanilla.as_deref(), &packs)), |b| b.damages.clone());
        let enchants = before.map_or_else(|| Arc::new(ench::definitions(vanilla.as_deref(), &packs)), |b| b.enchants.clone());
        let mut files = HashMap::new();
        for (i, p) in vanilla.iter().map(|p| &**p).chain(packs.iter()).enumerate() {
            let i = i + vanilla.is_none() as usize;
            for kind in Kind::ALL.into_iter().filter(|k| *k != Kind::Enchantment) {
                files.extend(p.data(kind.dir(), ".json").map(|(id, file)| ((kind, id), (i, file))));
            }
        }
        let generation = before.map_or(1, |old| old.generation.wrapping_add(1).max(1));
        let mut world_table = crate::rules::WorldRules(crate::rules::jar::world_table(&packs, vanilla_at));
        if let Some(rules) = world_table.0.as_mut().and_then(Arc::get_mut) {
            rules.generation = generation;
        }
        Self { vanilla, packs, files, damages, enchants, opening, official_enchantments, world_table, generation,
            vanilla_disabled: vanilla_at.is_none(), vanilla_at: vanilla_at.unwrap_or(0), ..Self::default() }
    }

    fn pack(&self, i: usize) -> Option<&Pack> {
        match i.checked_sub(1) {
            None => self.vanilla.as_deref(),
            Some(i) => self.packs.get(i),
        }
    }

    fn all_packs(&self) -> impl Iterator<Item = &Pack> {
        self.vanilla.iter().map(|p| &**p).chain(self.packs.iter())
    }

    /// 世界数据包里的现在就读，写错的写警告（`SimpleJsonResourceReloadListener`）。
    pub fn check(&self, book: &TagBook) {
        for ((kind, id), (i, _)) in &self.files {
            if *i > 0 && self.pack(*i).is_some_and(|p| !p.is_mod()) {
                self.get(*kind, id, book);
            }
        }
        // 载入不了的标签也现在就说
        self.damage_tags();
    }

    /// 全部读一遍：有几份，和写得不对的。
    pub fn check_all(&self, book: &TagBook) -> (usize, Vec<String>) {
        let all = || self.files.keys().map(|k| (k.0, &k.1)).chain(self.enchants.keys().map(|id| (Kind::Enchantment, id)));
        let mut bad: Vec<String> = all().filter(|(k, id)| self.get(*k, id, book).is_none()).map(|(k, id)| format!("{} {id}", k.dir())).collect();
        bad.extend(self.damages.iter().filter(|d| d.1.is_none()).map(|(id, _)| format!("{DAMAGE_TYPE} {id}")));
        bad.sort();
        (all().count() + self.damages.len(), bad)
    }

    /// 有没有这个文件（写没写错不管）。
    pub fn has(&self, kind: Kind, id: &str) -> bool {
        if kind == Kind::Enchantment { self.enchants.contains_key(id) } else { self.files.contains_key(&(kind, id.to_string())) }
    }

    /// 有哪些，排好序。
    pub fn ids(&self, kind: Kind) -> Vec<&str> {
        if kind == Kind::Enchantment {
            return self.enchants.keys().map(String::as_str).collect();
        }
        let mut v: Vec<&str> = self.files.keys().filter(|k| k.0 == kind).map(|k| k.1.as_str()).collect();
        v.sort_unstable();
        v
    }

    /// 完整 id 对应的那一份；没有、写错了是 None。
    pub fn get(&self, kind: Kind, id: &str, book: &TagBook) -> Option<Made> {
        let key = (kind, id.to_string());
        if let Some(m) = lock(&self.made).get(&key) {
            return m.clone();
        }
        let kept = if kind == Kind::Enchantment { Some(self.enchants.get(id)?) } else { None };
        if kept.is_some_and(|d| d.broken.load(Relaxed)) {
            return None;
        }
        let (name, file, old, data) = match kept {
            Some(d) => (&d.pack, &d.file, d.old, d.data.clone()),
            None => {
                let (i, file) = self.files.get(&key)?;
                let pack = self.pack(*i)?;
                (&pack.name, file, pack.is_mod(), pack.read(file))
            }
        };
        let p = P { book, old };
        let made = data.ok_or_else(|| "读不出来".to_string()).and_then(|b| json(&b)).and_then(|v| p.make(kind, id, &components::of_json(&v)));
        let before = kept.and_then(|d| lock(&d.last).clone());
        let made = match (made, before) {
            // 标签重读以后没有了：`HolderSet.Named` 里还是原来的（`MappedRegistry.prepareTagReload` 只重绑还在的）
            (Err(_), Some(e)) => Some(Made::Enchantment(e)),
            (Err(e), None) => {
                warn(format!("数据包 {name} 的 {file} 写得不对，当作没有：{e}"));
                lock(&self.bad).push((kind, id.to_string(), e));
                if let Some(d) = kept.filter(|_| self.opening) {
                    d.broken.store(true, Relaxed);
                }
                None
            }
            (Ok(m), _) => Some(m),
        };
        if let (Some(d), Some(Made::Enchantment(e))) = (kept, &made) {
            *lock(&d.last) = Some(e.clone());
        }
        lock(&self.made).insert(key, made.clone());
        made
    }

    /// 读过的里面写得不对的：(名字, 原因)，按名字排。
    pub fn bad(&self, kind: Kind) -> Vec<(String, String)> {
        let mut all: Vec<_> = lock(&self.bad).iter().filter(|b| b.0 == kind).map(|b| (b.1.clone(), b.2.clone())).collect();
        all.sort();
        all
    }

    pub fn table(&self, id: &str, book: &TagBook) -> Option<Arc<Table>> {
        match self.get(Kind::Table, id, book)? {
            Made::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn enchantment(&self, id: &str, book: &TagBook) -> Option<Arc<Enchantment>> {
        match self.get(Kind::Enchantment, id, book)? {
            Made::Enchantment(d) => Some(d),
            _ => None,
        }
    }

    /// 伤害种类，标签填好。没有官方 jar 时原版的那些用导出的表；没有这种、文件写错了是 None。
    pub fn damage_type(&self, id: &str) -> Option<&'static DamageType> {
        let known = damage_type::vanilla().iter().find(|t| t.id == id);
        let mut t = match self.damages.get(id) {
            Some(t) => t.clone()?,
            None => known?.clone(),
        };
        let listed = |tag: &str| self.tag(DAMAGE_TYPE, &format!("minecraft:{tag}")).is_some_and(|l| l.iter().any(|x| x == id));
        t.tags = damage_type::TAGS.into_iter().filter(|tag| listed(tag)).collect();
        Some(damage_type::intern(t))
    }

    /// 伤害种类的标签照 `TagLoader` 展开：成员只能是打开世界时读到的。没有官方 jar 时原版的那些用导出的表。
    fn damage_tags(&self) -> &HashMap<String, Arc<Vec<String>>> {
        self.damage_tags.get_or_init(|| {
            let mut all = HashMap::new();
            match &self.vanilla {
                Some(p) => _ = tag_files(std::slice::from_ref(&**p), DAMAGE_TYPE, &mut all),
                None => {
                    let entries = |l: Vec<String>| l.into_iter().map(|id| Entry { id, tag: false, required: true }).collect();
                    all.extend(damage_type::vanilla_tags().into_iter().map(|(tag, l)| (tag, entries(l))));
                }
            }
            tag_files(&self.packs, DAMAGE_TYPE, &mut all);
            let known = |id: &str| self.damages.get(id).map_or_else(|| damage_type::vanilla().iter().any(|t| t.id == id), Option::is_some);
            members(&all, known, "伤害种类标签").into_iter().map(|(n, l)| (n, Arc::new(l))).collect()
        })
    }

    /// 有哪些伤害种类（补全用）。
    pub fn damage_types(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.damages.keys().map(String::as_str).collect();
        v.extend(damage_type::vanilla().iter().map(|t| t.id.as_str()));
        v.sort_unstable();
        v.dedup();
        v
    }

    /// 标签 `tags/<dir>/` 里的 id，展开了、按写的次序；没有这个标签是 None。
    pub fn tag(&self, dir: &str, id: &str) -> Option<Arc<Vec<String>>> {
        if dir == DAMAGE_TYPE {
            return self.damage_tags().get(id).cloned();
        }
        self.known_tag(dir, id).unwrap_or_else(|| {
            self.build_tags(dir, id);
            self.known_tag(dir, id).flatten()
        })
    }

    /// 算过的；没算过是外层的 None。
    fn known_tag(&self, dir: &str, id: &str) -> Option<Option<Arc<Vec<String>>>> {
        lock(&self.tags).get(&(dir.to_string(), id.to_string())).cloned()
    }

    /// 算出这个标签和它用到的全部标签，照 `TagLoader.build`、`DependencySorter`：先连必需的引用，再连不是必需的，
    /// 会连成环的不连；每个标签等它引用的都算完了再算，只算一次。没连上的引用算的时候还没有，就是找不到。
    /// 原版连的先后跟着哈希表走，这里按名字排：只有环里断在哪一处可能和原版不同，从哪个标签问起结果都一样。
    fn build_tags(&self, dir: &str, id: &str) {
        let mut files = BTreeMap::new();
        let mut todo = vec![id.to_string()];
        while let Some(t) = todo.pop() {
            if files.contains_key(&t) || self.known_tag(dir, &t).is_some() {
                continue;
            }
            let entries = self.tag_entries(dir, &t);
            todo.extend(entries.iter().flatten().filter(|e| e.tag).map(|e| e.id.clone()));
            files.insert(t, entries);
        }
        let mut uses: HashMap<&str, Vec<&str>> = HashMap::new();
        for required in [true, false] {
            for (t, entries) in &files {
                // 同一个引用写几遍也只连一次（`HashMultimap`）
                let refs: BTreeSet<&str> = entries.iter().flatten().filter(|e| e.tag && e.required == required).map(|e| e.id.as_str()).collect();
                for r in refs {
                    if files.contains_key(r) && !reaches(&uses, r, t) {
                        uses.entry(t).or_default().push(r);
                    }
                }
            }
        }
        let mut made: HashMap<&str, Option<Arc<Vec<String>>>> = HashMap::new();
        let mut seen = HashSet::new();
        // 第二项：它引用的都算完了
        let mut stack: Vec<(&str, bool)> = files.keys().map(|t| (t.as_str(), false)).collect();
        while let Some((t, ready)) = stack.pop() {
            if ready {
                let get = |r: &str| made.get(r).cloned().or_else(|| self.known_tag(dir, r)).flatten();
                let list = files[t].as_ref().and_then(|entries| self.expand(dir, t, entries, get)).map(Arc::new);
                made.insert(t, list);
            } else if seen.insert(t) {
                stack.push((t, true));
                stack.extend(uses.get(t).into_iter().flatten().map(|u| (*u, false)));
            }
        }
        lock(&self.tags).extend(made.into_iter().map(|(t, list)| ((dir.to_string(), t.to_string()), list)));
    }

    /// 各个包里写的条目，照包的先后接起来；哪个包都没有是 None。是 JSON、但写得不对的文件也算有，里面的不要（`TagLoader.load`）。
    fn tag_entries(&self, dir: &str, id: &str) -> Option<Vec<world::tag::Entry>> {
        let (ns, path) = id.split_once(':')?;
        let file = format!("data/{ns}/tags/{dir}/{path}.json");
        let mut all = None;
        for p in self.all_packs() {
            let Some(j) = p.read(&file).and_then(|b| json(&b).ok()) else { continue };
            let entries: &mut Vec<_> = all.get_or_insert_default();
            let Ok(f) = world::tag::parse(&j) else { continue };
            if f.replace {
                entries.clear();
            }
            entries.extend(f.values);
        }
        all
    }

    /// `TagLoader.tryBuildTag`。`get`：引用的标签。
    fn expand(&self, dir: &str, id: &str, entries: &[world::tag::Entry], get: impl Fn(&str) -> Option<Arc<Vec<String>>>) -> Option<Vec<String>> {
        let (mut out, mut have) = (Vec::new(), HashSet::new());
        for e in entries {
            let members = if e.tag { get(&e.id) } else { (!self.missing(dir, &e.id)).then(|| Arc::new(vec![e.id.clone()])) };
            match members {
                Some(l) => out.extend(l.iter().filter(|m| have.insert((*m).clone())).cloned()),
                None if e.required && dir == ENCHANTMENT && self.official() => {
                    // 缺一个必需的，整个标签就没有
                    warn(format!("标签 {id} 里的 {e} 找不到，整个标签当作没有"));
                    return None;
                }
                None => {}
            }
        }
        Some(out)
    }

    /// 是附魔，而且没有这一份。别的注册表不查；没有官方 jar 时缺的可能是原版的，也不算。
    fn missing(&self, dir: &str, id: &str) -> bool {
        dir == ENCHANTMENT && self.official() && !self.has(Kind::Enchantment, id)
    }

    /// 给没给官方 jar。
    pub fn official(&self) -> bool {
        self.vanilla.is_some()
    }

    /// 附魔登没登记：官方 jar 里的要有模组打开才算（《内容取舍》）。
    pub fn registered(&self, id: &str) -> bool {
        self.enchants.get(id).is_some_and(|d| self.official_enchantments || !d.official)
    }

    /// 登记了的附魔全部读出来，连标签一起。写错了的没有（警告在读的时候写过）。
    pub fn enchantments(&self, book: &TagBook) -> Enchantments {
        let list: Vec<_> = self.ids(Kind::Enchantment).into_iter().filter(|id| self.registered(id)).filter_map(|id| self.enchantment(id, book)).collect();
        if list.is_empty() {
            return Enchantments::default();
        }
        let names: std::collections::BTreeSet<String> = self.all_packs().flat_map(|p| p.data("tags/enchantment", ".json").map(|(id, _)| id)).collect();
        let tags = names.into_iter().filter_map(|t| self.tag("enchantment", &t).map(|l| (t, l.to_vec()))).collect();
        Enchantments::new(list, tags)
    }

    /// 各个包里的附魔提供器，后面的包盖掉前面的。写错了的写警告，当作没有。
    pub fn enchantment_providers(&self) -> BTreeMap<String, Provider> {
        let mut all = BTreeMap::new();
        for p in self.all_packs() {
            for (id, file) in p.data("enchantment_provider", ".json") {
                match p.read(&file).ok_or_else(|| "读不出来".to_string()).and_then(|b| Provider::parse(&json(&b)?)) {
                    Ok(made) => _ = all.insert(id, made),
                    Err(e) => {
                        warn(format!("数据包 {} 的 {file} 写得不对，当作没有：{e}", p.name));
                        all.remove(&id);
                    }
                }
            }
        }
        all
    }

    /// `EnchantCommand` 里往物品上附的那一步；不能附是 None。
    pub fn enchant(&self, book: &TagBook, s: &Stack, id: &str, level: i32) -> Slot {
        let e = self.enchantment(id, book)?;
        let mut i = Item::of(s);
        let have = i.get(ench::component(&i)).and_then(|t| t.as_compound().map(|c| c.keys().cloned().collect::<Vec<_>>())).unwrap_or_default();
        if !e.supports(&i.id) || have.iter().any(|h| h == id || self.enchantment(h, book).is_some_and(|o| !e.compatible(&o))) {
            return None;
        }
        ench::upgrade(&mut i, id, level);
        i.stack()
    }

    /// 能学会的配方（`RecipeManager.getLearnableRecipes`）：完整 id → 配方书里有几条。
    pub fn recipes(&self) -> &BTreeMap<String, i32> {
        self.recipes.get_or_init(|| {
            let mut all = BTreeMap::new();
            let rules = self.world_rules();
            for i in 0..=self.packs.len() {
                if !self.vanilla_disabled && self.vanilla_at == i {
                    all.extend(vanilla_recipes().map(|(n, shows, _)| (full_id(n), shows)));
                }
                let Some(p) = self.packs.get(i) else { break };
                for (id, _) in p.data("recipe", ".json") {
                    if rules.loaded_recipes.contains(&id) {
                        all.insert(id, 1);
                    } else {
                        all.remove(&id);
                    }
                }
            }
            all
        })
    }

    /// 熔炼配方（`RecipeType.SMELTING`）：(产物, 个数)。
    pub fn smelted(&self, id: &str) -> Option<(String, i32)> {
        let registry = world::blocks::reg();
        let (stack, _) = self.world_rules().cook_in("furnace", registry.item(id)?)?;
        Some((registry.item_ident(stack.id)?.as_str().to_owned(), i32::from(stack.count)))
    }

    pub(crate) fn world_rules(&self) -> &crate::rules::Rules {
        &self.world_table
    }

    /// 服务端不能发布客户端装不下的表。整表超限时连同命令名单一起保留。
    pub(super) fn check_recipe_sync(&mut self, before: Option<&Loot>) -> bool {
        if self.world_table.0.is_none() || self.world_table.recipe_bytes().is_some() {
            return true;
        }
        warn("世界配方表超出同步上限，保留原有配方和名单");
        self.world_table = before.map(|old| old.world_table.clone()).unwrap_or_default();
        let names = before.map(|old| old.recipes().clone()).unwrap_or_else(||
            vanilla_recipes().map(|(n, shows, _)| (full_id(n), shows)).collect());
        let _ = self.recipes.set(names);
        false
    }

    /// CookingFuel 的燃烧刻数取自数字提供器。按炉种分别求值，常量不能再除以二。
    pub(super) fn load_fuels(&mut self, book: &TagBook) {
        use super::numbers::{Kind as Provider, NumCtx};
        let Some(rules) = self.world_table.0.as_mut().and_then(Arc::get_mut) else { return };
        let changed: HashSet<_> = self.packs.iter().flat_map(|p| p.data("context_int_provider", ".json"))
            .filter_map(|(name, _)| name.strip_prefix("minecraft:cooking/").map(str::to_owned)).collect();
        rules.speed_provider = self.packs.iter().any(|p| p.data("context_float_provider", ".json")
            .any(|(name, _)| name.starts_with("minecraft:cooking/")));
        if rules.speed_provider {
            for station in ["furnace", "blast_furnace", "smoker"] {
                let Some(block) = world::blocks::reg().default_of(station) else { continue };
                let branch = if station == "furnace" { "minecraft:cooking/normal_speed_multiplier" } else { "minecraft:cooking/fast_speed_multiplier" };
                let mut cx = NumCtx {
                    budget: Some((65536, 0)),
                    book, block: Some(block), scoreboard: &Default::default(), storage: &Default::default(),
                    this: None, target: None, clock: 0, raining: false, thundering: false, random: 0,
                };
                if let Some(n) = book.numbers.get(Provider::Float, "minecraft:cooking/speed_default").or_else(|| book.numbers.get(Provider::Float, branch)) {
                    match cx.float(n) {
                        Ok(speed) if speed.is_finite() => { rules.speeds.insert(station, speed); }
                        _ => warn(format!("烧制速度提供器在 {station} 求值失败，界面沿用默认倍率")),
                    }
                }
            }
        }
        if changed.is_empty() {
            return;
        }
        let Ok(data) = serde_json::from_str::<serde_json::Value>(include_str!("../../../data/cooking_sources.json")) else {
            return warn("炉子燃料表损坏，保留内置燃烧时间");
        };
        let Some(fuel) = data["fuel"].as_object() else { return warn("炉子燃料表缺少 fuel") };
        for (name, items) in fuel {
            let source = format!("minecraft:cooking/{name}");
            let Some(provider) = book.numbers.get(Provider::Int, &source) else {
                if changed.contains(name) {
                    warn(format!("燃料提供器 {source} 无法加载，保留内置燃烧时间"));
                }
                continue;
            };
            for station in ["furnace", "blast_furnace", "smoker"] {
                let Some(block) = world::blocks::reg().default_of(station) else { continue };
                let mut cx = NumCtx {
                    budget: Some((65536, 0)),
                    book, block: Some(block), scoreboard: &Default::default(), storage: &Default::default(),
                    this: None, target: None, clock: 0, raining: false, thundering: false, random: 0,
                };
                let ticks = cx.int(provider).unwrap_or_else(|e| {
                    warn(format!("燃料提供器 minecraft:cooking/{name} 在 {station} 求值失败，按 0 刻处理：{e}"));
                    0
                }).max(0);
                for id in items.as_array().into_iter().flatten().filter_map(|v| world::blocks::reg().item(v.as_str()?)) {
                    rules.fuel_sources.insert(id, source.clone());
                    rules.set_fuel(station, id, ticks);
                }
            }
        }
    }
}

// ---------------- 掷的时候 ----------------

/// `LootContextParams`；没有的是 None。
#[derive(Clone, Default)]
pub(crate) struct Params {
    pub origin: DVec3,
    pub this: Option<EntityId>,
    pub attacker: Option<EntityId>,
    pub direct_attacker: Option<EntityId>,
    pub attacking_player: Option<EntityId>,
    pub target: Option<EntityId>,
    pub interacting: Option<EntityId>,
    pub block: Option<BlockId>,
    /// 方块实体的位置。
    pub block_entity: Option<IVec3>,
    /// 外层 None = 没有工具；里层 None = 空手。
    pub tool: Option<Slot>,
    pub radius: Option<f32>,
    /// 伤害的种类（完整 id）。
    pub damage: Option<String>,
    pub container: Option<Place>,
    /// `ENCHANTMENT_LEVEL`
    pub level: i32,
    /// `ENCHANTMENT_ACTIVE`
    pub active: Option<bool>,
    pub luck: f32,
    /// `ADDITIONAL_COST_COMPONENT_ALLOWED`：正在掷交易，附魔函数要把附加价记在物品上。
    pub trade: bool,
}

/// `LootContext`
pub(crate) struct Env<'e, 'a> {
    pub c: &'e mut Ctx<'a>,
    pub rng: RandomSource,
    pub p: Params,
    pub book: Arc<TagBook>,
    /// 正在进去的那几份（`visitedElements`）。
    path: Vec<(Kind, String)>,
}

impl Env<'_, '_> {
    /// 进到 id 引用的那一份里；没有、绕回来了是 `other`。
    pub(super) fn follow<T>(&mut self, kind: Kind, id: &str, other: T, f: impl FnOnce(&mut Self, Made) -> T) -> T {
        let book = self.book.clone();
        let Some(m) = book.loot.get(kind, id, &book) else { return other };
        self.enter(kind, id, other, |e| f(e, m))
    }

    fn enter<T>(&mut self, kind: Kind, id: &str, other: T, f: impl FnOnce(&mut Self) -> T) -> T {
        if self.path.iter().any(|(k, i)| *k == kind && i == id) {
            warn(format!("{} 里的 {id} 绕回了自己", kind.dir()));
            return other;
        }
        self.path.push((kind, id.to_string()));
        let out = f(self);
        self.path.pop();
        out
    }

    /// 工具的附魔等级；没有工具是 None。
    fn tool_level(&self, id: &str) -> Option<i32> {
        let s = self.p.tool.as_ref()?;
        Some(s.as_ref().map_or(0, |s| item::level(components::get(s, "minecraft:enchantments").as_ref(), id)))
    }
}

impl<'a> Ctx<'a> {
    /// 建上下文（`LootContext.Builder.create`）：给了种子（不是 0）用种子，否则用随机序列，都没有用世界的随机数。
    pub(super) fn env<T>(&mut self, p: Params, seed: i64, sequence: Option<&str>, f: impl FnOnce(&mut Env<'_, 'a>) -> T) -> T {
        let world = self.host.level().seed;
        let sequence = sequence.filter(|_| seed == 0);
        let rng = match sequence {
            _ if seed != 0 => RandomSource::legacy(seed),
            Some(id) => self.cmds.sequences.take(id, world),
            None => {
                let lv = self.host.level_mut();
                RandomSource::xoroshiro(((lv.random() as i64) << 32) | lv.random() as i64)
            }
        };
        let book = self.cmds.lib.book.clone();
        let mut e = Env { c: self, rng, p, book, path: Vec::new() };
        let out = f(&mut e);
        let rng = e.rng;
        if let Some(id) = sequence {
            self.cmds.sequences.put(id, &rng);
        }
        out
    }

    /// `LootTable.getRandomItems`：掷一次，拆成一叠一叠的；引擎没有的物品不在里面。
    pub(crate) fn roll(&mut self, t: &Table, p: Params, seed: i64) -> Vec<Stack> {
        self.env(p, seed, t.sequence.as_deref(), |e| t.items(e)).iter().filter_map(Item::stack).collect()
    }

    /// `LootTable.fill`：掷出来的打散，放进 `free` 这些空格子。返回 (第几格, 物品)。
    pub(crate) fn roll_into(&mut self, t: &Table, p: Params, seed: i64, free: Vec<usize>) -> Vec<(usize, Stack)> {
        self.env(p, seed, t.sequence.as_deref(), |e| t.fill(e, free))
    }

    pub(crate) fn test_loot(&mut self, cond: &Cond, p: Params) -> bool {
        self.env(p, 0, None, |e| cond(e))
    }

    /// 把一叠物品过一遍修饰器（`ItemCommands.applyModifier`）：按最大堆叠截。
    pub(crate) fn modify(&mut self, f: &Func, s: &Stack, p: Params) -> Slot {
        let mut out = self.env(p, 0, None, |e| f(e, Item::of(s)));
        out.count = out.count.min(out.max_stack());
        out.stack()
    }
}

#[cfg(test)]
mod tests;
