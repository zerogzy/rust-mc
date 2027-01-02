//! 物品组件（openspec 变更 commands-items，design.md D1～D3），照原版 26.3 `core/component/{DataComponentPatch,PatchedDataComponentMap}`。
//!
//! [`Stack`](crate::item::Stack) 的数据里放共享的补丁（[`Comps`]，默认是没有）。同样的补丁只有一份，比指针就是比内容；
//! 没有物品拿着就释放。耐久和名字的纯文字不在补丁里，`Stack` 另外记着。组件名都是全名（`minecraft:lore`）。

use crate::alchemy::PotionContents;
use crate::commands::nbt::{Compound, Tag};
use crate::item::{Name, Stack};
use crate::shared::{Kind, Shared, Table};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, OnceLock};
use world::blocks::{Item, Rarity, RepairItems, reg};

/// `DataComponentPatch`：组件 → 值，`None` = 去掉默认的。
pub type Patch = BTreeMap<String, Option<Tag>>;

/// 一份补丁和常用的几样（不用每次去翻）。
struct Entry {
    patch: Patch,
    /// 补丁写成的文字，内容一样就是它一样：`Tag` 里的小数没法直接比（NaN、正负 0）。
    key: String,
    max_stack: Option<u8>,
    /// 外层 `None` = 照默认；里层 `None` = 去掉了。
    max_damage: Option<Option<u16>>,
    unbreakable: bool,
    /// 读好的药水内容，第一次问时读。
    potion: OnceLock<PotionContents>,
}

impl Kind for Entry {
    fn table() -> &'static Table<Self> {
        static T: Table<Entry> = Table::new();
        &T
    }

    fn same(&self, o: &Self) -> bool {
        self.key == o.key
    }

    fn feed(&self, h: &mut impl Hasher) {
        self.key.hash(h);
    }
}

/// 物品带的补丁；默认是没有。
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Comps(Option<Shared<Entry>>);

impl Comps {
    pub(crate) const NONE: Self = Self(None);

    /// 空的补丁就是没有。
    pub fn new(p: Patch) -> Self {
        Self((!p.is_empty()).then(|| Shared::new(Entry::new(p))))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }
}

impl std::fmt::Debug for Comps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&save(self))
    }
}

impl Entry {
    fn new(patch: Patch) -> Self {
        let mut key = String::new();
        for (k, v) in &patch {
            let _ = match v {
                Some(v) => write!(key, "{k}={v},"),
                None => write!(key, "!{k},"),
            };
        }
        let int = |k: &str| patch.get(k).map(|v| v.as_ref().map(Tag::as_i64));
        Entry {
            max_stack: int("minecraft:max_stack_size").map(|v| v.map_or(1, |v| v.clamp(1, 99) as u8)),
            max_damage: int("minecraft:max_damage").map(|v| v.map(|v| v.clamp(1, u16::MAX as i64) as u16)),
            unbreakable: matches!(patch.get("minecraft:unbreakable"), Some(Some(_))),
            potion: OnceLock::new(),
            key,
            patch,
        }
    }
}

fn entry(c: &Comps) -> Option<&Entry> {
    c.0.as_deref()
}

/// 活着的补丁有几份（[`crate::item::live_data`]）。
pub(crate) fn live() -> usize {
    Entry::table().live()
}

/// 补丁的内容；没有补丁的是空的。
pub fn patch(c: &Comps) -> &Patch {
    static NONE: Patch = Patch::new();
    entry(c).map_or(&NONE, |e| &e.patch)
}

/// 补丁里的药水内容，读过一次就记住：外层 `None` = 补丁没写，照默认；里层 `None` = 去掉了。
pub(crate) fn potion(c: &Comps) -> Option<Option<&PotionContents>> {
    let e = entry(c)?;
    let own = e.patch.get(crate::alchemy::POTION_CONTENTS)?;
    Some(own.as_ref().map(|t| e.potion.get_or_init(|| PotionContents::read(t))))
}

/// 补丁写进存档的样子（`DataComponentPatch.CODEC` 的 SNBT）；没有补丁是空的。
pub fn save(c: &Comps) -> String {
    if c.is_empty() { String::new() } else { write_text(patch(c)) }
}

fn write_text(p: &Patch) -> String {
    Tag::Compound(crate::commands::item_nbt::write_patch(p)).to_string()
}

/// 补丁写成 NBT（`DataComponentPatch.CODEC`）。
pub fn to_nbt(c: &Comps) -> crate::commands::nbt::Compound {
    crate::commands::item_nbt::write_patch(patch(c))
}

/// NBT → 补丁；读不懂的组件丢掉。
pub fn from_nbt(c: &crate::commands::nbt::Compound) -> Comps {
    Comps::new(crate::commands::item_nbt::patch(c))
}

/// 存档里的样子 → 补丁；读不懂的当没有。
pub fn load(s: &str) -> Comps {
    match parse(s) {
        Some((p, true)) => Comps::new(p),
        p => {
            if !s.is_empty() {
                world::log::warn(format!("物品的组件有读不懂的，扔掉了：{}", s.chars().take(300).collect::<String>()));
            }
            p.map_or(Comps::default(), |(p, _)| Comps::new(p))
        }
    }
}

/// 同 [`load`]，但是有一个组件读不懂就是 `None`，不悄悄扔掉；统一写法（[`save`]）超过 `max` 个 UTF-16 单位的也不收：
/// 药水的效果短的写成长的，会长几倍，收下就发不出去了。
pub fn try_load(s: &str, max: usize) -> Option<Comps> {
    accept(s, max).map(Comps::new)
}

/// [`try_load`] 收不收。
pub fn readable(s: &str, max: usize) -> bool {
    accept(s, max).is_some()
}

fn accept(s: &str, max: usize) -> Option<Patch> {
    let (p, whole) = parse(s)?;
    let fits = s.len() <= max / 16 || write_text(&p).encode_utf16().count() <= max;
    (whole && fits).then_some(p)
}

/// 有没有物品正拿着这份补丁（[`save`] 那样写的）。测试用。
pub fn is_registered(s: &str) -> bool {
    let p = parse(s).expect("补丁写得不对").0;
    Entry::table().any(|e| e.patch == p)
}

/// 补丁，和是不是每一个组件都读懂了。
fn parse(s: &str) -> Option<(Patch, bool)> {
    let Ok(Tag::Compound(c)) = crate::commands::snbt::parse(s) else { return None };
    let p = crate::commands::item_nbt::patch(&c);
    let whole = p.len() == c.iter().count();
    Some((p, whole))
}

/// 补丁改过的最大堆叠数。
pub(crate) fn max_stack(c: &Comps) -> Option<u8> {
    entry(c)?.max_stack
}

/// 物品本来的耐久是 `own` 时，带着补丁的耐久；不会坏的是 0（`ItemStack.isDamageableItem`）。
pub(crate) fn durability(c: &Comps, own: u16) -> u16 {
    match entry(c) {
        None => own,
        Some(e) if e.unbreakable => 0,
        Some(e) => e.max_damage.map_or(own, |v| v.unwrap_or(0)),
    }
}

// ---------------- 原版的名字和默认值 ----------------

/// `data/vanilla_components.txt`，由 `tools/命令导出/components.py` 导出。
struct Vanilla {
    components: HashSet<&'static str>,
    predicates: HashSet<&'static str>,
    enchantments: HashSet<&'static str>,
    common: Compound,
    items: HashMap<&'static str, Compound>,
}

static VANILLA: LazyLock<Vanilla> = LazyLock::new(|| {
    let mut v = Vanilla { components: HashSet::new(), predicates: HashSet::new(), enchantments: HashSet::new(), common: Compound::new(), items: HashMap::new() };
    for line in include_str!("../data/vanilla_components.txt").lines() {
        let mut words = line.split('\t');
        let kind = words.next().unwrap_or_default();
        let mut value = || {
            let name = format!("minecraft:{}", words.next().unwrap_or_default());
            let json: Value = serde_json::from_str(words.next().unwrap_or_default()).unwrap_or_else(|e| panic!("vanilla_components.txt 的 {name} 坏了：{e}"));
            (name, of_json(&json))
        };
        match kind {
            "component" => v.components = words.collect(),
            "predicate" => v.predicates = words.collect(),
            "enchantment" => v.enchantments = words.collect(),
            "common" => v.common.extend([value()]),
            "item" => {
                let (name, tag) = value();
                for item in words {
                    v.items.entry(item).or_default().insert(name.clone(), tag.clone());
                }
            }
            _ => panic!("vanilla_components.txt 里的 {kind} 不认识"),
        }
    }
    v
});

/// json → NBT（`JsonOps` 转 `NbtOps`）：真假是字节，整数放得下就是 int。空值没有对应，当空字符串。
pub(crate) fn of_json(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::String(String::new()),
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i32::try_from(i).map_or(Tag::Long(i), Tag::Int),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(l) => Tag::List(l.iter().map(of_json).collect()),
        Value::Object(m) => Tag::Compound(m.iter().map(|(k, v)| (k.clone(), of_json(v))).collect()),
    }
}

/// NBT → json（`NbtOps` 转 `JsonOps`）。
pub(crate) fn to_json(t: &Tag) -> Value {
    match t {
        Tag::Byte(n) => (*n).into(),
        Tag::Short(n) => (*n).into(),
        Tag::Int(n) => (*n).into(),
        Tag::Long(n) => (*n).into(),
        Tag::Float(n) => (*n).into(),
        Tag::Double(n) => (*n).into(),
        Tag::String(s) => s.clone().into(),
        Tag::ByteArray(l) => l.iter().copied().collect(),
        Tag::IntArray(l) => l.iter().copied().collect(),
        Tag::LongArray(l) => l.iter().copied().collect(),
        Tag::List(l) => l.iter().map(to_json).collect(),
        Tag::Compound(c) => Value::Object(c.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
    }
}

fn known(set: &HashSet<&'static str>, id: &str) -> bool {
    id.strip_prefix("minecraft:").is_some_and(|n| set.contains(n))
}

/// 能写在命令里的组件（全名）。
pub fn is_component(id: &str) -> bool {
    known(&VANILLA.components, id)
}

/// `~` 用的谓词（全名）。
pub fn is_predicate(id: &str) -> bool {
    known(&VANILLA.predicates, id)
}

/// 原版的附魔（全名）。只认名字，不管登没登记；数据包里的看 `TagBook::knows_enchantment`。
pub fn is_vanilla_enchantment(id: &str) -> bool {
    known(&VANILLA.enchantments, id)
}

/// 这种物品默认的某个组件（`Item.components`）。
pub fn default_of(id: world::BlockId, key: &str) -> Option<Tag> {
    item_default(reg().item_of(id)?, key)
}

fn item_default(item: &Item, key: &str) -> Option<Tag> {
    let own = item.ident.as_str().strip_prefix("minecraft:").and_then(|n| VANILLA.items.get(n));
    match key {
        "minecraft:max_stack_size" => return Some(Tag::Int(item.max_stack as i32)),
        "minecraft:max_damage" => return (item.durability > 0).then_some(Tag::Int(item.durability as i32)),
        "minecraft:damage" => return (item.durability > 0).then_some(Tag::Int(0)),
        "minecraft:item_model" => return Some(Tag::String(item.ident.as_str().to_string())),
        "minecraft:damage_resistant" if own.is_none() && item.fire_resistant => {
            return Some(Tag::Compound(Compound::from([("types".into(), Tag::String("#minecraft:is_fire".into()))])));
        }
        "minecraft:enchantable" if own.is_none() => {
            return Some(Tag::Compound(Compound::from([("value".into(), Tag::Int(item.enchantable?))])));
        }
        "minecraft:repairable" if own.is_none() => {
            let items = match item.repairable? {
                RepairItems::Item(id) => id.to_string(),
                RepairItems::Tag(id) => format!("#{id}"),
            };
            return Some(Tag::Compound(Compound::from([("items".into(), Tag::String(items))])));
        }
        "minecraft:item_name" => {
            let kind = if item.block.is_some() { "block" } else { "item" };
            let key = format!("{kind}.{}.{}", item.ident.namespace(), item.ident.path().replace('/', "."));
            return Some(Tag::Compound(Compound::from([("translate".to_string(), Tag::String(key))])));
        }
        _ => {}
    }
    if key == "minecraft:equippable"
        && own.is_none()
        && let Some(a) = &item.armor
    {
        // `ArmorMaterial.humanoidProperties` 给护甲都加上这个组件；和手里穿上看的是同一个格子
        let slot = ["feet", "legs", "chest", "head"].get(a.slot)?;
        let sound = a.equip_sound.map(|s| ("equip_sound".to_string(), Tag::String(if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") })));
        return Some(Tag::Compound(std::iter::once(("slot".to_string(), Tag::String(slot.to_string()))).chain(sound).collect()));
    }
    if key == crate::item_modifiers::KEY
        && own.is_none()
        && let Some(t) = crate::item_modifiers::of_item(item)
    {
        return Some(t);
    }
    own.and_then(|c| c.get(key)).or_else(|| VANILLA.common.get(key)).cloned()
}

/// 按完整 id 查默认组件；引擎没有的原版物品也查得到。
pub(crate) fn default_named(id: &str, key: &str) -> Option<Tag> {
    match reg().item(id) {
        Some(id) => default_of(id, key),
        None => VANILLA.items.get(id.strip_prefix("minecraft:")?).and_then(|c| c.get(key)).or_else(|| VANILLA.common.get(key)).cloned(),
    }
}

// ---------------- 一叠物品的组件 ----------------

/// 物品现在的某个组件：补丁盖过默认的。
pub fn get(s: &Stack, key: &str) -> Option<Tag> {
    match key {
        "minecraft:damage" if s.damage > 0 => return Some(Tag::Int(s.damage as i32)),
        "minecraft:custom_name" => return custom_name(s),
        MAP_ID if crate::map::is_map(s) => return map_number(s),
        _ => {}
    }
    match patch(s.comps()).get(key) {
        Some(v) => v.clone(),
        None => default_of(s.id, key),
    }
}

/// 这种伤害能否伤到这叠物品（ItemStack.canBeHurtBy）。
pub fn can_be_hurt_by(_s: &Stack, _cause: crate::vitals::Cause) -> bool {
    todo!()
}

/// 地图的编号在 `Stack::tag` 里，不在补丁里（1 起，没有 0 号）；不是地图的物品照普通组件留在补丁里。
const MAP_ID: &str = "minecraft:map_id";

fn map_number(s: &Stack) -> Option<Tag> {
    let id = crate::rules::map_id(s.tag);
    (id != 0).then_some(Tag::Int(id as i32))
}

/// 起的名字：纯文字以 `title` 为准（铁砧改的是它），文字没变时用补丁里带颜色的那份。
fn custom_name(s: &Stack) -> Option<Tag> {
    if s.title().is_empty() {
        return None;
    }
    let text = s.title().as_str();
    let rich = patch(s.comps()).get("minecraft:custom_name").and_then(Option::as_ref);
    Some(rich.filter(|t| plain(t) == text).cloned().unwrap_or_else(|| Tag::String(text.to_string())))
}

/// 文字组件的纯文字；要翻译的是它的键。
fn plain(t: &Tag) -> String {
    show(t, &|key, _| key.to_string()).0
}

/// 文字组件写出来的字和第一个颜色。`tr` 查语言表（键，参数）。物品上的文字不解析选择器、分数这些要执行者的内容。
pub fn show(t: &Tag, tr: &dyn Fn(&str, &[String]) -> String) -> (String, Option<u32>) {
    match t {
        Tag::String(s) => (s.clone(), None),
        Tag::List(l) => l.iter().map(|t| show(t, tr)).fold((String::new(), None), |a, b| (a.0 + &b.0, a.1.or(b.1))),
        Tag::Compound(c) => {
            let word = |k: &str| c.get(k).and_then(Tag::as_str);
            let own = if let Some(s) = word("text") {
                s.to_string()
            } else if let Some(key) = word("translate") {
                let args: Vec<String> = match c.get("with") {
                    Some(Tag::List(l)) => l.iter().map(|t| show(t, tr).0).collect(),
                    _ => Vec::new(),
                };
                let s = tr(key, &args);
                word("fallback").filter(|_| s == key).map_or(s, str::to_string)
            } else {
                String::new()
            };
            let more = c.get("extra").map_or((String::new(), None), |t| show(t, tr));
            (own + &more.0, word("color").and_then(crate::commands::text_color).or(more.1))
        }
        t => (t.as_f64().map_or_else(String::new, |v| v.to_string()), None),
    }
}

/// 同 [`name`]，不翻译。
pub fn name_text(s: &Stack) -> Option<crate::text::Text> {
    use crate::text::Text;
    let by_item = || crate::item_behavior::name(s).map(Text::key);
    if s.title().is_empty() && s.comps().is_empty() {
        return by_item();
    }
    if let Some(t) = custom_name(s) {
        return Some(Text::of_tag(&t));
    }
    let own = patch(s.comps());
    let title = own.get("minecraft:written_book_content").and_then(|t| book_title(t.as_ref()?));
    title.map(Text::from).or_else(by_item).or_else(|| own.get("minecraft:item_name").map(|t| t.as_ref().map_or_else(Default::default, Text::of_tag)))
}

/// 去掉玩家起的名字的样子，别的不变（铁砧比「改没改名」用）。
pub fn unnamed(s: &Stack) -> Stack {
    let mut s = s.clone().with_title(Name::default());
    if patch(s.comps()).contains_key("minecraft:custom_name") {
        let mut p = patch(s.comps()).clone();
        p.remove("minecraft:custom_name");
        s.set_comps(Comps::new(p));
    }
    s
}

/// 书名；`title` 可以是文字，也可以是 {raw: 文字}。
fn book_title(book: &Tag) -> Option<&str> {
    let title = book.as_compound()?.get("title")?;
    title.as_str().or_else(|| title.as_compound()?.get("raw")?.as_str()).filter(|t| !t.trim().is_empty())
}

/// 内容给的名字（`getHoverName`）：起的名字、书名、物品按内容起的、改过的 `item_name`；都没有是 None，用物品本来的名字。
pub fn name(s: &Stack, tr: &dyn Fn(&str, &[String]) -> String) -> Option<(String, Option<u32>)> {
    if let Some(t) = custom_name(s) {
        return Some(show(&t, tr));
    }
    let own = patch(s.comps());
    if let Some(t) = own.get("minecraft:written_book_content").and_then(|t| book_title(t.as_ref()?)) {
        return Some((t.to_string(), None));
    }
    // 药水按内容起名，不看 item_name（PotionItem.getName）
    if let Some(key) = crate::item_behavior::name(s) {
        return Some((tr(&key, &[]), None));
    }
    own.get("minecraft:item_name").map(|t| t.as_ref().map_or_else(Default::default, |t| show(t, tr)))
}

/// 照 `ItemStack.applyComponents` 把 `more` 加到物品上。和默认一样的不留在补丁里。
pub fn apply(s: &mut Stack, more: &Patch) {
    let mut now = patch(s.comps()).clone();
    for (k, v) in more {
        match (k.as_str(), v) {
            ("minecraft:damage", Some(v)) => {
                s.damage = v.as_i64().clamp(0, u16::MAX as i64) as u16;
                now.remove(k);
                continue;
            }
            (MAP_ID, v) if crate::map::is_map(s) => {
                s.tag = v.as_ref().map_or(0, |v| crate::rules::map_id(v.as_i64().clamp(0, i32::MAX as i64) as u32));
                continue;
            }
            ("minecraft:damage", None) => s.damage = 0,
            ("minecraft:custom_name", v) => {
                s.set_title(v.as_ref().map_or(Name::default(), |t| Name::new(&plain(t))));
                now.remove(k);
                // 纯文字的 `title` 里已经有了；去掉名字就是没有名字
                if let Some(t) = v.as_ref().filter(|t| !matches!(t, Tag::String(_))) {
                    now.insert(k.clone(), Some(t.clone()));
                }
                continue;
            }
            _ => {}
        }
        let own = default_of(s.id, k);
        let same = match (v, &own) {
            (Some(a), Some(b)) => equal(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            now.remove(k);
        } else {
            now.insert(k.clone(), v.clone());
        }
    }
    s.set_comps(Comps::new(now));
}

/// 物品身上和默认不一样的全部组件（`ItemStack.getComponentsPatch`），耐久、名字、地图的编号也在里面。
pub fn of_stack(s: &Stack) -> Patch {
    let mut p = patch(s.comps()).clone();
    if s.damage > 0 {
        p.insert("minecraft:damage".into(), Some(Tag::Int(s.damage as i32)));
    }
    if crate::map::is_map(s) {
        match map_number(s) {
            Some(id) => drop(p.insert(MAP_ID.into(), Some(id))),
            None => drop(p.remove(MAP_ID)),
        }
    }
    match custom_name(s) {
        Some(t) => drop(p.insert("minecraft:custom_name".into(), Some(t))),
        None => drop(p.remove("minecraft:custom_name")),
    }
    p
}

/// `ItemStack.getRarity`：附了魔的，普通、少见变稀有，稀有变史诗；附魔书存着的不算。
pub fn rarity(s: &Stack) -> Rarity {
    const KEY: &str = "minecraft:rarity";
    let own = reg().item_of(s.id).map_or(Rarity::Common, |i| i.rarity);
    let base = if own != Rarity::Common && !patch(s.comps()).contains_key(KEY) {
        own
    } else {
        match get(s, KEY).as_ref().and_then(Tag::as_str) {
            Some("uncommon") => Rarity::Uncommon,
            Some("rare") => Rarity::Rare,
            Some("epic") => Rarity::Epic,
            _ => Rarity::Common,
        }
    };
    match base {
        _ if crate::enchantment::read(s, crate::enchantment::ENCHANTMENTS).is_empty() => base,
        Rarity::Common | Rarity::Uncommon => Rarity::Rare,
        Rarity::Rare | Rarity::Epic => Rarity::Epic,
    }
}

/// 整个提示框都不给看（`TooltipDisplay.hideTooltip`）。
pub fn hides_tooltip(s: &Stack) -> bool {
    matches!(get(s, "minecraft:tooltip_display"), Some(Tag::Compound(c)) if c.get("hide_tooltip").is_some_and(|t| t.as_i64() != 0))
}

/// 这个组件（完整 id）在提示框里写不写（`TooltipDisplay.shows`）。
pub fn shown(s: &Stack, component: &str) -> bool {
    let Some(Tag::Compound(c)) = get(s, "minecraft:tooltip_display") else { return true };
    let hidden = matches!(c.get("hidden_components"), Some(Tag::List(l)) if l.iter().filter_map(Tag::as_str).any(|k| crate::commands::full_id(k) == component));
    !hidden && !hides_tooltip(s)
}

/// 蜂巢里有几只蜜蜂（`Bees.addToTooltip`）：(字, 颜色)。`ItemStack.addDetailsToTooltip` 里排在附魔前面。
pub fn bees_tooltip(s: &Stack, tr: &dyn Fn(&str, &[String]) -> String) -> Option<(String, u32)> {
    let Some(Tag::List(l)) = get(s, "minecraft:bees") else { return None };
    shown(s, "minecraft:bees").then(|| (tr("container.beehive.bees", &[l.len().to_string(), crate::mob::bee::ROOM.to_string()]), 0xAAAAAA))
}

/// 提示框里组件写的那几行（`ItemStack.addDetailsToTooltip` 里的 `lore`、`attribute_modifiers`、`unbreakable`、`block_state`，
/// 按这个先后）：(字, 颜色, 斜不斜)。`base_speed` 是玩家的基础攻击速度，`all` 是这个世界的附魔。
/// 附魔的名字在这几行前面，见 [`crate::enchantment::tooltip`]。
pub fn tooltip(s: &Stack, base_speed: f64, all: &crate::enchantment::Enchantments, tr: &dyn Fn(&str, &[String]) -> String) -> Vec<(String, u32, bool)> {
    let mut out = Vec::new();
    if !s.comps().is_empty()
        && shown(s, "minecraft:lore")
        && let Some(Tag::List(l)) = get(s, "minecraft:lore")
    {
        for t in &l {
            // ItemLore.LORE_STYLE：深紫斜体，自己写了的照自己的
            let upright = t.as_compound().and_then(|c| c.get("italic")).is_some_and(|v| v.as_i64() == 0);
            let (text, color) = show(t, tr);
            out.push((text, color.unwrap_or(0xAA00AA), !upright));
        }
    }
    out.extend(crate::item_modifiers::lines(s, base_speed, all, tr).into_iter().map(|(text, color)| (text, color, false)));
    if entry(s.comps()).is_some_and(|e| e.unbreakable) && shown(s, "minecraft:unbreakable") {
        out.push((tr("item.unbreakable", &[]), 0x5555FF, false));
    }
    if let Some(Tag::Compound(c)) = get(s, "minecraft:block_state")
        && let Some(honey) = c.get("honey_level").and_then(Tag::as_str)
        && shown(s, "minecraft:block_state")
    {
        out.push((tr("container.beehive.honey", &[honey.to_string(), "5".into()]), 0xAAAAAA, false));
    }
    out
}

/// 两个组件的值一不一样。原版比的是解析好的对象，所以数字不看类型。
pub fn equal(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Compound(a), Tag::Compound(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| equal(v, w))),
        (Tag::List(a), Tag::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(v, w)| equal(v, w)),
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => a == b,
            _ => a == b,
        },
    }
}

// ---------------- 检查写法 ----------------

/// 查组件的值，返回统一了写法的值（design.md D3：只查起作用的和战利品表要看的，别的原样收下）。
/// 附魔只认原版的；命令和数据包里写的用 `TagBook::check`，这个世界的数据包里的也认。
pub fn check(key: &str, v: Tag) -> Result<Tag, String> {
    check_with(key, v, &is_vanilla_enchantment)
}

/// 同 [`check`]，查存档里的、NBT 里的、网络上来的：不认得的附魔也留着，只要名字合格。这时候数据包可能还没读，扔掉就再也没有了。
pub(crate) fn check_kept(key: &str, v: Tag) -> Result<Tag, String> {
    check_with(key, v, &|id| is_name(id))
}

/// 是不是合格的完整 id，不登记这个名字：登记了的永远不释放，客户端可以一直发新的。长度照原版网络上的 id（`Identifier.STREAM_CODEC`）。
fn is_name(id: &str) -> bool {
    id.len() <= 32767 && id.split_once(':').is_some_and(|(ns, path)| world::id::valid_namespace(ns) && world::id::valid_path(path))
}

pub(crate) fn check_with(key: &str, v: Tag, enchantment: &dyn Fn(&str) -> bool) -> Result<Tag, String> {
    let int = |lo: i64, hi: i64| {
        let n = v.as_f64().ok_or_else(|| format!("Not a number: {v}"))? as i64;
        if (lo..=hi).contains(&n) { Ok(Tag::Int(n as i32)) } else { Err(format!("Value must be within range [{lo};{hi}]: {n}")) }
    };
    match key {
        "minecraft:max_stack_size" => int(1, 99),
        "minecraft:max_damage" => int(1, i32::MAX as i64),
        "minecraft:damage" => int(0, i32::MAX as i64),
        "minecraft:unbreakable" => v.as_compound().map(|_| Tag::compound()).ok_or_else(|| format!("Not a map: {v}")),
        "minecraft:custom_name" | "minecraft:item_name" => text(&v).map(|()| v),
        "minecraft:lore" => match &v {
            Tag::List(l) if l.len() > 256 => Err(format!("Got {} lines, but maximum is 256", l.len())),
            Tag::List(l) => l.iter().try_for_each(text).map(|()| v),
            _ => Err(format!("Not a list: {v}")),
        },
        // `CustomData.CODEC`：也收写成文字的
        "minecraft:custom_data" => match &v {
            Tag::Compound(_) => Ok(v),
            Tag::String(s) => match crate::commands::snbt::parse(s) {
                Ok(t @ Tag::Compound(_)) => Ok(t),
                _ => Err(format!("Not a map: {v}")),
            },
            _ => Err(format!("Not a map: {v}")),
        },
        "minecraft:enchantments" | "minecraft:stored_enchantments" => {
            let mut out = Compound::new();
            for (k, l) in v.as_compound().ok_or_else(|| format!("Not a map: {v}"))? {
                let id = crate::commands::full_id(k);
                if !enchantment(&id) {
                    return Err(format!("Failed to get element {id}"));
                }
                let l = l.as_f64().ok_or_else(|| format!("Not a number: {l}"))? as i64;
                if !(1..=255).contains(&l) {
                    return Err(format!("Value must be within range [1;255]: {l}"));
                }
                out.insert(id, Tag::Int(l as i32));
            }
            Ok(Tag::Compound(out))
        }
        "minecraft:potion_contents" => crate::alchemy::check(v),
        // `Enchantable`：正整数
        "minecraft:enchantable" => match v.as_compound().and_then(|c| c.get("value")).and_then(Tag::as_f64) {
            Some(n) if n >= 1.0 => Ok(v),
            _ => Err(format!("Not a map with a positive value: {v}")),
        },
        "minecraft:container" => match &v {
            Tag::List(l) if l.iter().all(|t| t.as_compound().is_some_and(|c| c.contains_key("slot") && c.get("item").is_some_and(|i| i.as_compound().is_some()))) => Ok(v),
            _ => Err(format!("Not a list of slots: {v}")),
        },
        _ => Ok(v),
    }
}

/// 文字组件的写法：字符串、列表、带内容的对象。
fn text(t: &Tag) -> Result<(), String> {
    crate::commands::check_text(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str) -> Stack {
        Stack::named(name, 1).unwrap()
    }

    fn set(s: &mut Stack, k: &str, v: Option<Tag>) {
        apply(s, &Patch::from([(format!("minecraft:{k}"), v)]));
    }

    #[test]
    fn vanilla_enchantable_uses_exported_value() {
        let mut sword = reg().item_of(stack("minecraft:iron_sword").id).unwrap().clone();
        sword.enchantable = Some(99);
        assert_eq!(item_default(&sword, "minecraft:enchantable"),
            Some(Tag::Compound(Compound::from([("value".into(), Tag::Int(14))]))));
    }

    /// 和默认一样的不留，同样的补丁同一个编号。
    #[test]
    fn patches_are_interned_without_defaults() {
        let (mut a, mut b) = (stack("stone"), stack("stone"));
        set(&mut a, "max_stack_size", Some(Tag::Int(64)));
        assert_eq!(*a.comps(), Comps::default());
        set(&mut a, "rarity", Some(Tag::String("epic".into())));
        assert!(!a.same(&b));
        set(&mut b, "rarity", Some(Tag::String("epic".into())));
        assert!(a.same(&b));
        set(&mut a, "rarity", Some(Tag::String("common".into())));
        assert_eq!(*a.comps(), Comps::default());
    }

    #[test]
    fn stack_size_and_durability_follow_components() {
        let mut s = stack("iron_pickaxe");
        let own = s.durability();
        assert_eq!((s.max(), get(&s, "minecraft:max_damage")), (1, Some(Tag::Int(own as i32))));
        set(&mut s, "max_damage", Some(Tag::Int(3)));
        assert_eq!(s.clone().wear(2).map(|s| s.damage), Some(2));
        assert_eq!(s.clone().wear(3), None);
        set(&mut s, "unbreakable", Some(Tag::compound()));
        assert_eq!(s.clone().wear(100), Some(s));
        // 去掉默认的：没有耐久了
        let mut s = stack("iron_pickaxe");
        set(&mut s, "max_damage", None);
        assert_eq!((s.durability(), get(&s, "minecraft:max_damage")), (0, None));
        let mut s = stack("stone");
        set(&mut s, "max_stack_size", Some(Tag::Int(16)));
        assert_eq!(s.max(), 16);
    }

    /// 带颜色的名字读得回来；铁砧改过名以后以改的为准。
    #[test]
    fn rich_name_yields_to_a_new_title() {
        let rich = Tag::Compound(Compound::from([("text".into(), Tag::String("x".into())), ("color".into(), Tag::String("red".into()))]));
        let mut s = stack("stone");
        set(&mut s, "custom_name", Some(rich.clone()));
        assert_eq!((s.title().as_str(), get(&s, "minecraft:custom_name")), ("x", Some(rich)));
        s.set_title(Name::new("y"));
        assert_eq!(get(&s, "minecraft:custom_name"), Some(Tag::String("y".into())));
        set(&mut s, "custom_name", None);
        assert_eq!((s.title(), s.comps()), (&Name::default(), &Comps::default()));
    }

    /// 导出的默认值和引擎自己的堆叠数、耐久对得上，不然条件和实际不一致。
    #[test]
    fn exported_defaults_match_the_engine() {
        let mut bad = Vec::new();
        for i in &reg().items {
            let Some(c) = i.ident.as_str().strip_prefix("minecraft:").and_then(|n| VANILLA.items.get(n)) else { continue };
            let max = c.get("minecraft:max_stack_size").map_or(64, Tag::as_i64);
            let damage = c.get("minecraft:max_damage").map_or(0, Tag::as_i64);
            if (max, damage) != (i.max_stack as i64, i.durability as i64) {
                bad.push(format!("{}：原版 {max}/{damage}，引擎 {}/{}", i.ident.as_str(), i.max_stack, i.durability));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn saved_enchantments_survive_without_their_pack() {
        let text = r#"{"minecraft:enchantments":{"rmc_nopack:zap":2,"minecraft:sharpness":5}}"#;
        let comps = try_load(text, usize::MAX).expect("每一个组件都读懂了");
        assert_eq!(try_load(&save(&comps), usize::MAX).as_ref(), Some(&comps), "再存一次还是它");
        let have = patch(&comps)["minecraft:enchantments"].clone().unwrap();
        assert_eq!(have, Tag::Compound(Compound::from([("rmc_nopack:zap".into(), Tag::Int(2)), ("minecraft:sharpness".into(), Tag::Int(5))])));
        // 对照：名字不合格的不要，命令里写的照旧要认得
        assert!(try_load(r#"{"minecraft:enchantments":{"Bad Name":2}}"#, usize::MAX).is_none());
        assert!(check("minecraft:enchantments", have.clone()).is_err());
        assert!(check_with("minecraft:enchantments", have, &|id| id == "rmc_nopack:zap" || is_vanilla_enchantment(id)).is_ok());
    }

    #[test]
    fn dropped_components_are_logged() {
        let log = world::log::Capture::start();
        load(r#"{"minecraft:max_stack_size":16,"minecraft:custom_data":{rmc_log:"good"}}"#);
        assert!(!log.has("rmc_log"), "读得懂的不写");
        let comps = load(r#"{"minecraft:enchantments":{"minecraft:sharpness":0},"minecraft:custom_data":{rmc_log:"bad"}}"#);
        assert!(log.has("rmc_log"));
        assert_eq!(patch(&comps).keys().collect::<Vec<_>>(), ["minecraft:custom_data"], "别的留着");
    }

    #[test]
    fn long_or_new_enchantment_names_are_not_interned() {
        let one = |id: &str| try_load(&format!(r#"{{"minecraft:enchantments":{{"{id}":1}}}}"#), usize::MAX);
        assert!(one("rmc_never_seen:zap").is_some());
        assert_eq!(world::Identifier::get("rmc_never_seen:zap"), None, "不登记");
        // 命名空间超过 65535 个字的，登记的时候会崩
        for n in [32767, 70_000] {
            assert_eq!(one(&format!("{}:x", "a".repeat(n))), None, "{n}");
        }
    }

    #[test]
    fn checks_values() {
        assert_eq!(check("minecraft:max_stack_size", Tag::Byte(16)), Ok(Tag::Int(16)));
        for (k, v) in [
            ("max_stack_size", Tag::Int(0)),
            ("max_stack_size", Tag::Int(100)),
            ("max_damage", Tag::Int(0)),
            ("unbreakable", Tag::Int(1)),
            ("lore", Tag::String("a".into())),
            ("custom_data", Tag::Int(1)),
            ("enchantable", Tag::Int(5)),
            ("enchantable", Tag::Compound(Compound::from([("value".into(), Tag::Int(0))]))),
            ("enchantable", Tag::Compound(Compound::from([("value".into(), Tag::Int(-8))]))),
            ("enchantments", Tag::Compound(Compound::from([("nosuch".into(), Tag::Int(1))]))),
            ("enchantments", Tag::Compound(Compound::from([("sharpness".into(), Tag::Int(0))]))),
        ] {
            assert!(check(&format!("minecraft:{k}"), v.clone()).is_err(), "{k}={v} 应报错");
        }
        let e = check("minecraft:enchantments", Tag::Compound(Compound::from([("silk_touch".into(), Tag::Byte(1))])));
        assert_eq!(e, Ok(Tag::Compound(Compound::from([("minecraft:silk_touch".into(), Tag::Int(1))]))));
    }
}
