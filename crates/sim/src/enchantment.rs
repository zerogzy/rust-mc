//! 附魔的注册表（openspec 变更 vanilla-extra-enchantments，design.md D2），服务端和客户端共用一份。
//!
//! 照原版 26.3 `world/item/enchantment/{Enchantment,EnchantmentHelper}`。内容从官方 jar、模组 jar、数据包的 `enchantment/` 读；
//! 官方 jar 里的要有模组打开（`Registrar::vanilla_enchantments`）才算登记。

pub use crate::commands::loot::disk::{Disk, Sparks};
pub use crate::commands::loot::effect::{Act, Being, Effects, Modifier, Scene, Target, Value, When};
use crate::commands::nbt::{Compound, Tag};
use crate::commands::snbt;
use crate::components;
use crate::item::Stack;
use crate::text::{ChatFormatting, Style, Text};
use levelgen::RandomSource;
use std::collections::BTreeMap;
use std::sync::Arc;

/// 普通物品上的附魔（`DataComponents.ENCHANTMENTS`）。
pub const ENCHANTMENTS: &str = "minecraft:enchantments";
/// 附魔书里存着的（`DataComponents.STORED_ENCHANTMENTS`）。
pub const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";
pub const BOOK: &str = "minecraft:book";
pub const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";

/// `EnchantmentTags.CURSE`、`TOOLTIP_ORDER`。
pub const CURSE: &str = "minecraft:curse";
pub const TOOLTIP_ORDER: &str = "minecraft:tooltip_order";

/// 模组打开了官方 jar 里的附魔（`Registrar::vanilla_enchantments`）。
#[derive(Default)]
pub(crate) struct Official(pub bool);

impl crate::hooks::Registrar<'_> {
    /// 让官方 jar 里 `data/minecraft/enchantment/` 的附魔算登记了。原版里它们是数据包注册表的内容，一直都在；底层不做附魔
    /// （《内容取舍》），所以要有模组打开。
    pub fn vanilla_enchantments(&mut self) {
        self.ext::<Official>().0 = true;
        self.ext::<crate::hooks::DataTypes>().enchantments = true;
    }
}

/// `Enchantment.Cost`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub base: i32,
    pub per_level_above_first: i32,
}

impl Cost {
    pub fn calculate(self, level: i32) -> i32 {
        self.base.wrapping_add(self.per_level_above_first.wrapping_mul(level.wrapping_sub(1)))
    }
}

/// 一种附魔。
#[derive(Clone, Debug, PartialEq)]
pub struct Enchantment {
    pub id: String,
    /// 名字（文字组件）。
    pub description: Tag,
    pub weight: i32,
    pub max_level: i32,
    pub min_cost: Cost,
    pub max_cost: Cost,
    pub anvil_cost: i32,
    /// 能附在什么上，完整 id，标签已经展开。
    pub supported: Vec<String>,
    /// 附魔台上能附在什么上；没写是 None，等于 `supported`。
    pub primary: Option<Vec<String>>,
    /// 和哪些附魔互斥，标签已经展开。
    pub exclusive: Vec<String>,
    /// 在哪些格子上起作用（`EquipmentSlotGroup` 的名字）。
    pub slots: Vec<String>,
    /// 效果组件原来的写法，同步给客户端用。
    pub effects: Compound,
    /// 解释好的效果。全的只有服务端有；客户端收到的只有属性，提示框要写（[`crate::item_modifiers::lines`]）。
    pub works: Works,
}

/// 解释好的效果；比较附魔时不看它，看 [`Enchantment::effects`] 就够了。
#[derive(Clone, Debug, Default)]
pub struct Works(pub Arc<Effects>);

impl PartialEq for Works {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::ops::Deref for Works {
    type Target = Effects;
    fn deref(&self) -> &Effects {
        &self.0
    }
}

/// `EquipmentSlotGroup`
const SLOTS: [&str; 11] = ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];

type R<T> = Result<T, String>;

fn need<'t>(c: &'t Compound, k: &str) -> R<&'t Tag> {
    c.get(k).ok_or_else(|| format!("No key {k}"))
}

fn int(c: &Compound, k: &str, min: i32, max: i32) -> R<i32> {
    let t = need(c, k)?;
    let v = t.as_f64().ok_or_else(|| format!("Not a number: {t}"))? as i32;
    if (min..=max).contains(&v) { Ok(v) } else { Err(format!("Value must be within range [{min};{max}]: {v}")) }
}

fn cost(c: &Compound, k: &str) -> R<Cost> {
    let t = need(c, k)?;
    let c = t.as_compound().ok_or_else(|| format!("Not a map: {t}"))?;
    Ok(Cost { base: int(c, "base", i32::MIN, i32::MAX)?, per_level_above_first: int(c, "per_level_above_first", i32::MIN, i32::MAX)? })
}

fn names(l: &[String]) -> Tag {
    Tag::List(l.iter().cloned().map(Tag::String).collect())
}

impl Enchantment {
    /// `Enchantment.DIRECT_CODEC`。`items`、`others` 把物品、附魔的 `holderSet`（id、标签、一串 id）展开成完整 id。
    pub(crate) fn parse(id: &str, t: &Tag, items: &dyn Fn(&Tag) -> R<Vec<String>>, others: &dyn Fn(&Tag) -> R<Vec<String>>) -> R<Enchantment> {
        let c = t.as_compound().ok_or_else(|| format!("Not a map: {t}"))?;
        let description = need(c, "description")?.clone();
        crate::commands::check_text(&description)?;
        let slots = match need(c, "slots")? {
            Tag::List(l) => l.iter().map(|t| t.as_str().filter(|s| SLOTS.contains(s)).map(str::to_string).ok_or_else(|| format!("Unknown element name: {t}"))).collect::<R<_>>()?,
            t => return Err(format!("Not a list: {t}")),
        };
        let effects = match c.get("effects") {
            None => Compound::new(),
            Some(t) => t.as_compound().cloned().ok_or_else(|| format!("Not a map: {t}"))?,
        };
        Ok(Enchantment {
            id: id.to_string(),
            description,
            weight: int(c, "weight", 1, 1024)?,
            max_level: int(c, "max_level", 1, 255)?,
            min_cost: cost(c, "min_cost")?,
            max_cost: cost(c, "max_cost")?,
            anvil_cost: int(c, "anvil_cost", 0, i32::MAX)?,
            supported: items(need(c, "supported_items")?)?,
            primary: c.get("primary_items").map(items).transpose()?,
            exclusive: c.get("exclusive_set").map(others).transpose()?.unwrap_or_default(),
            slots,
            effects,
            works: Works::default(),
        })
    }

    /// 同步给客户端的样子：标签都展开了，客户端不用再查。
    pub fn to_bytes(&self) -> Vec<u8> {
        let cost = |c: Cost| Tag::Compound(Compound::from([("base".to_string(), Tag::Int(c.base)), ("per_level_above_first".to_string(), Tag::Int(c.per_level_above_first))]));
        let mut c = Compound::from([
            ("description".to_string(), self.description.clone()),
            ("weight".to_string(), Tag::Int(self.weight)),
            ("max_level".to_string(), Tag::Int(self.max_level)),
            ("min_cost".to_string(), cost(self.min_cost)),
            ("max_cost".to_string(), cost(self.max_cost)),
            ("anvil_cost".to_string(), Tag::Int(self.anvil_cost)),
            ("supported_items".to_string(), names(&self.supported)),
            ("exclusive_set".to_string(), names(&self.exclusive)),
            ("slots".to_string(), names(&self.slots)),
            ("effects".to_string(), Tag::Compound(self.effects.clone())),
        ]);
        if let Some(l) = &self.primary {
            c.insert("primary_items".to_string(), names(l));
        }
        Tag::Compound(c).to_string().into_bytes()
    }

    pub fn from_bytes(id: &str, data: &[u8]) -> R<Enchantment> {
        let text = std::str::from_utf8(data).map_err(|e| e.to_string())?;
        let t = snbt::parse(text).map_err(|e| format!("{e:?}"))?;
        // `HolderSetCodec`：只有一个时可以不写成列表
        let plain = |t: &Tag| match t {
            Tag::String(s) if !s.starts_with('#') => Ok(vec![s.clone()]),
            Tag::List(l) => l.iter().map(|t| t.as_str().map(str::to_string).ok_or_else(|| format!("Not a string: {t}"))).collect(),
            t => Err(format!("Not a list: {t}")),
        };
        let mut e = Self::parse(id, &t, &plain, &plain)?;
        e.works = Works(Arc::new(crate::commands::loot::effect::shown(&e.effects)?));
        Ok(e)
    }

    /// `canEnchant`
    pub fn supports(&self, item: &str) -> bool {
        self.supported.iter().any(|s| s == item)
    }

    /// `isPrimaryItem`
    pub fn is_primary(&self, item: &str) -> bool {
        self.supports(item) && self.primary.as_ref().is_none_or(|l| l.iter().any(|s| s == item))
    }

    /// `areCompatible`
    pub fn compatible(&self, other: &Enchantment) -> bool {
        self.id != other.id && !self.exclusive.contains(&other.id) && !other.exclusive.contains(&self.id)
    }
}

/// `Identifier.compareTo`：先比路径，再比命名空间。原版的注册表按它排（`ResourceManagerRegistryLoadTask.load`）。
pub(crate) fn by_id(a: &str, b: &str) -> std::cmp::Ordering {
    let (na, pa) = a.split_once(':').unwrap_or(("", a));
    let (nb, pb) = b.split_once(':').unwrap_or(("", b));
    pa.cmp(pb).then_with(|| na.cmp(nb))
}

/// 登记了的附魔和它们的标签。
#[derive(Clone, Debug, Default)]
pub struct Enchantments {
    /// 按 [`by_id`] 排；下标就是编号（`IdMap`）。
    list: Vec<Arc<Enchantment>>,
    /// 标签 → 成员的 id，按写的次序。
    tags: BTreeMap<String, Vec<String>>,
    /// 附魔提供器，打开世界时读的；只有服务端有。
    pub providers: BTreeMap<String, crate::enchantment_provider::Provider>,
}

/// 比两端都有的：提供器只在服务端，不算。
impl PartialEq for Enchantments {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list && self.tags == other.tags
    }
}

impl Enchantments {
    pub fn new(mut list: Vec<Arc<Enchantment>>, tags: BTreeMap<String, Vec<String>>) -> Self {
        list.sort_by(|a, b| by_id(&a.id, &b.id));
        list.dedup_by(|a, b| a.id == b.id);
        Self { list, tags, providers: BTreeMap::new() }
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Enchantment>> {
        self.index(id).map(|i| &self.list[i])
    }

    /// 编号。
    pub fn index(&self, id: &str) -> Option<usize> {
        self.list.binary_search_by(|e| by_id(&e.id, id)).ok()
    }

    pub fn by_index(&self, i: usize) -> Option<&Arc<Enchantment>> {
        self.list.get(i)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<Enchantment>> {
        self.list.iter()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn tags(&self) -> &BTreeMap<String, Vec<String>> {
        &self.tags
    }

    /// 标签里登记了的附魔，按写的次序；没有这个标签是空的。
    pub fn tagged(&self, tag: &str) -> impl Iterator<Item = &Arc<Enchantment>> {
        self.tags.get(tag).into_iter().flatten().filter_map(|id| self.get(id))
    }

    pub fn has_tag(&self, tag: &str, id: &str) -> bool {
        self.tags.get(tag).is_some_and(|l| l.iter().any(|x| x == id))
    }

    /// `Enchantment.getFullname`：诅咒是红的，别的是灰的，说明最外面自己写了样式的照它的；等级接在里面，样式跟着说明。
    pub fn full_name(&self, e: &Enchantment, level: i32) -> Text {
        let mut parts = vec![Text::of_tag(&e.description)];
        if level != 1 || e.max_level != 1 {
            parts.extend([" ".into(), Text::key(format!("enchantment.level.{level}"))]);
        }
        let color = if self.has_tag(CURSE, &e.id) { ChatFormatting::Red } else { ChatFormatting::Gray };
        Text::joined(parts).styled(root_style(&e.description).over(Style::color(color.rgb())))
    }
}

/// `EnchantmentHelper.getComponentType`
pub fn component_of(item: &str) -> &'static str {
    if item == ENCHANTED_BOOK { STORED_ENCHANTMENTS } else { ENCHANTMENTS }
}

/// 某个附魔组件里写着的：(id, 等级)，按 id 排。
pub fn read(s: &Stack, component: &str) -> Vec<(String, i32)> {
    let Some(Tag::Compound(c)) = components::get(s, component) else { return Vec::new() };
    c.iter().map(|(k, v)| (k.clone(), v.as_i64() as i32)).collect()
}

/// 提示框里的附魔，一行一种，写在说明（lore）前面（`ItemEnchantments.addToTooltip`）。`all` 里没有的不写。
/// 不在 `tooltip_order` 里的，原版的先后看哈希表，这里按 id。
pub fn tooltip(s: &Stack, all: &Enchantments) -> Vec<Text> {
    let mut out = Vec::new();
    for component in [STORED_ENCHANTMENTS, ENCHANTMENTS] {
        let have = read(s, component);
        if have.is_empty() || !components::shown(s, component) {
            continue;
        }
        let ordered = all.tagged(TOOLTIP_ORDER).filter_map(|e| have.iter().find(|h| h.0 == e.id).map(|h| (e, h.1)));
        let rest = have.iter().filter(|h| !all.has_tag(TOOLTIP_ORDER, &h.0)).filter_map(|h| Some((all.get(&h.0)?, h.1)));
        out.extend(ordered.chain(rest).filter(|(_, level)| *level > 0).map(|(e, level)| all.full_name(e, level)));
    }
    out
}

/// 文字组件最外面那层的样式；写成一列的是第一个的。
fn root_style(t: &Tag) -> Style {
    match t {
        Tag::List(l) => l.first().map_or_else(Style::default, root_style),
        t => Style::of_tag(t),
    }
}

/// `EnchantmentHelper.createBook`
pub fn create_book(id: &str, level: i32) -> Option<Stack> {
    let book = Stack::named(ENCHANTED_BOOK, 1)?;
    let stored = Tag::Compound(Compound::from([(id.to_string(), Tag::Int(level.min(255)))]));
    Some(Stack { comps: components::Comps::new(BTreeMap::from([(STORED_ENCHANTMENTS.to_string(), Some(stored))])), ..book })
}

/// `EnchantmentHelper.getAvailableEnchantmentResults`
fn available(power: i32, item: &str, options: &[Arc<Enchantment>]) -> Vec<(Arc<Enchantment>, i32)> {
    let book = item == BOOK;
    let fits = options.iter().filter(|e| book || e.is_primary(item));
    fits.filter_map(|e| Some((e.clone(), (1..=e.max_level).rev().find(|l| (e.min_cost.calculate(*l)..=e.max_cost.calculate(*l)).contains(&power))?))).collect()
}

/// `WeightedRandom.getRandomItem`；总权重是 0 时没有。
fn weighted(rng: &mut RandomSource, list: &[(Arc<Enchantment>, i32)]) -> Option<(Arc<Enchantment>, i32)> {
    let total: i32 = list.iter().map(|(e, _)| e.weight).sum();
    if total <= 0 {
        return None;
    }
    let mut n = rng.next_int_bounded(total);
    list.iter()
        .find(|(e, _)| {
            n -= e.weight;
            n < 0
        })
        .cloned()
}

/// `EnchantmentHelper.selectEnchantment`：`value` 是物品的 `Enchantable`，没有的一个也挑不出来。
pub fn select(rng: &mut RandomSource, item: &str, value: Option<i32>, mut power: i32, options: &[Arc<Enchantment>]) -> Vec<(Arc<Enchantment>, i32)> {
    let mut out = Vec::new();
    // 不是正数的原版读不出来，旧存档里可能有
    let Some(value) = value.filter(|v| *v > 0) else { return out };
    power = power.wrapping_add(1 + rng.next_int_bounded(value / 4 + 1) + rng.next_int_bounded(value / 4 + 1));
    let span = (rng.next_float() + rng.next_float() - 1.0) * 0.15;
    // `Math.round(float)` 加的 0.5 不能丢精度
    power = ((f64::from(power as f32 + power as f32 * span) + 0.5).floor() as i32).max(1);
    let mut list = available(power, item, options);
    if list.is_empty() {
        return out;
    }
    out.extend(weighted(rng, &list));
    while rng.next_int_bounded(50) <= power {
        if let Some((last, _)) = out.last() {
            list.retain(|(e, _)| last.compatible(e));
        }
        if list.is_empty() {
            break;
        }
        out.extend(weighted(rng, &list));
        power /= 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, exclusive: &[&str]) -> Enchantment {
        Enchantment {
            id: id.into(),
            description: Tag::String("x".into()),
            weight: 3,
            max_level: 4,
            min_cost: Cost { base: 1, per_level_above_first: 11 },
            max_cost: Cost { base: 12, per_level_above_first: 11 },
            anvil_cost: 2,
            supported: vec!["minecraft:iron_sword".into(), "minecraft:stone_sword".into()],
            primary: Some(vec!["minecraft:iron_sword".into()]),
            exclusive: exclusive.iter().map(|s| s.to_string()).collect(),
            slots: vec!["mainhand".into()],
            effects: Compound::from([("minecraft:damage".to_string(), Tag::List(vec![Tag::Double(0.5)]))]),
            works: Works::default(),
        }
    }

    #[test]
    fn bytes_round_trip() {
        let e = sample("t:a", &["t:b"]);
        assert_eq!(Enchantment::from_bytes("t:a", &e.to_bytes()), Ok(e.clone()));
        let plain = Enchantment { primary: None, ..e };
        assert_eq!(Enchantment::from_bytes("t:a", &plain.to_bytes()), Ok(plain));
        assert!(Enchantment::from_bytes("t:a", b"{").is_err());
        assert!(Enchantment::from_bytes("t:a", &[0xFF, 0xFE]).is_err());
        assert!(Enchantment::from_bytes("t:a", b"{description:\"x\"}").is_err());
    }

    #[test]
    fn enchantable_that_is_not_positive_gives_nothing() {
        let all = [Arc::new(sample("minecraft:sharpness", &[]))];
        for v in [0, -1, -8, i32::MIN] {
            assert!(select(&mut RandomSource::legacy(1), "minecraft:iron_sword", Some(v), 30, &all).is_empty(), "{v}");
        }
    }

    #[test]
    fn a_single_id_needs_no_list() {
        let text = String::from_utf8(sample("t:a", &["t:b"]).to_bytes()).unwrap();
        assert!(text.contains(r#"exclusive_set:["t:b"]"#), "{text}");
        let read = |new: &str| Enchantment::from_bytes("t:a", text.replace(r#"exclusive_set:["t:b"]"#, new).as_bytes());
        assert_eq!(read(r#"exclusive_set:"t:b""#), Ok(sample("t:a", &["t:b"])));
        assert!(read(r##"exclusive_set:"#t:b""##).is_err(), "标签在服务端就展开了");
    }

    /// `Enchantment.getFullname` 用 `mergeStyles` 只给最外面那层补颜色，等级接在里面。
    #[test]
    fn full_name_keeps_the_styles_of_the_description() {
        let tr = |k: &str, _: &[String]| k.trim_start_matches("enchantment.level.").to_string();
        let tags = BTreeMap::from([(CURSE.to_string(), vec!["t:c".to_string()])]);
        let runs = |id: &str, description: &str, level| {
            let e = Arc::new(Enchantment { description: snbt::parse(description).unwrap(), ..sample(id, &[]) });
            let all = Enchantments::new(vec![e.clone()], tags.clone());
            all.full_name(&e, level).runs(&tr).into_iter().map(|(s, st)| (s, st.color, st.bold)).collect::<Vec<_>>()
        };
        let run = |s: &str, color, bold| (s.to_string(), Some(color), bold);
        assert_eq!(runs("t:a", "'Zap'", 2), [run("Zap 2", 0xAAAAAA, None)]);
        assert_eq!(runs("t:c", "'Zap'", 2), [run("Zap 2", 0xFF5555, None)]);
        assert_eq!(runs("t:a", "{text:'Zap',color:'gold',bold:true}", 2), [run("Zap 2", 0xFFAA00, Some(true))], "等级跟着说明的样式");
        let parts = [run("Fire", 0xAAAAAA, None), run("!", 0xFF5555, None), run(" 2", 0xAAAAAA, None)];
        assert_eq!(runs("t:a", "{text:'Fire',extra:[{text:'!',color:'red'}]}", 2), parts, "里面一段的颜色不管别的");
        assert_eq!(runs("t:a", "[{text:'A',color:'gold'},'B']", 1), [run("AB 1", 0xFFAA00, None)], "一列里第一个管后面的");
    }

    #[test]
    fn compatible_looks_both_ways() {
        let (a, b, c) = (sample("t:a", &["t:b"]), sample("t:b", &[]), sample("t:c", &[]));
        assert!(!a.compatible(&b) && !b.compatible(&a), "写在哪一边都算互斥");
        assert!(a.compatible(&c) && !a.compatible(&a));
        assert!(a.is_primary("minecraft:iron_sword") && !a.is_primary("minecraft:stone_sword") && a.supports("minecraft:stone_sword"));
    }

    #[test]
    fn ids_follow_the_names() {
        let list = ["t:c", "t:a", "t:b"].map(|i| Arc::new(sample(i, &[]))).to_vec();
        let all = Enchantments::new(list, BTreeMap::from([("t:x".to_string(), vec!["t:c".to_string(), "t:gone".to_string(), "t:a".to_string()])]));
        assert_eq!((all.index("t:a"), all.index("t:c"), all.index("t:d")), (Some(0), Some(2), None));
        assert_eq!(all.tagged("t:x").map(|e| e.id.as_str()).collect::<Vec<_>>(), ["t:c", "t:a"], "没登记的跳过，次序照写的");
        assert!(all.has_tag("t:x", "t:a") && !all.has_tag("t:x", "t:b") && all.tagged("t:none").next().is_none());
    }

    #[test]
    fn path_before_namespace() {
        let list = ["minecraft:sharpness", "a:zap", "b:sharpness", "z:aim"].map(|i| Arc::new(sample(i, &[]))).to_vec();
        let all = Enchantments::new(list, BTreeMap::new());
        let ids: Vec<&str> = all.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["z:aim", "b:sharpness", "minecraft:sharpness", "a:zap"]);
        assert!(ids.iter().enumerate().all(|(i, id)| all.index(id) == Some(i)), "每一个都按编号找得到");
    }

    #[test]
    fn nothing_without_enchantable() {
        let mut rng = RandomSource::legacy(1);
        let options = [Arc::new(sample("t:a", &[]))];
        assert!(select(&mut rng, "minecraft:iron_sword", None, 30, &options).is_empty());
        assert!(!select(&mut rng, "minecraft:iron_sword", Some(14), 10, &options).is_empty());
        assert!(select(&mut rng, "minecraft:stone_sword", Some(5), 10, &options).is_empty(), "不是 primary 的附不上");
    }
}
