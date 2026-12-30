//! 能穿的东西（openspec 变更 warbornrenewed-mod D2，规格 mod-armor）：穿哪一格、多少护甲、穿上什么声音。
//! 模组的登记在物品属性里（`ItemProps::armor`）。

use crate::commands::EntityTags;
use crate::commands::nbt::Tag;
use crate::components;
use crate::item::Stack;
use world::BlockId;
use world::blocks::{ArmorProps, reg};

/// 这件东西的护甲数值，不是护甲的是 None。
pub fn armor(id: BlockId) -> Option<ArmorProps> {
    reg().item_of(id)?.armor
}

/// 这一叠穿在第 `k` 个盔甲格，物品默认的护甲数值。穿错格子的没有；坏了的、自己写了修饰符组件的也没有，
/// 它写的另外加（[`crate::item_modifiers::changes`]）。
pub fn worn_in(s: &crate::item::Slot, k: usize) -> Option<ArmorProps> {
    let s = s.as_ref().filter(|s| crate::item_modifiers::has_defaults(s))?;
    armor(s.id).filter(|a| a.slot == k)
}

/// 组件 `equippable` 说的格子（`EquipmentSlot` 的名字）。
pub fn equip_slot(s: &Stack) -> Option<String> {
    Some(components::get(s, EQUIPPABLE)?.as_compound()?.get("slot")?.as_str()?.to_string())
}

/// 右键能换到身上（`Equippable.swappable`，不写是能）。
pub fn swappable(s: &Stack) -> bool {
    components::get(s, EQUIPPABLE).is_some_and(|t| t.as_compound().is_some_and(|c| c.get("swappable").is_none_or(|v| v.as_i64() != 0)))
}

const EQUIPPABLE: &str = "minecraft:equippable";

/// 装备的格子（`EquipmentSlot`）的名字。前六个和 [`crate::mob::monster::EquipmentSlot::ALL`] 一样排。
pub const SLOTS: [&str; 8] = ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"];
/// [`SLOTS`] 里的鞍那一格。
pub const SADDLE: usize = 7;

/// 组件 `equippable` 里发射器要看的几样（`Equippable`）。
pub struct Equippable {
    /// [`SLOTS`] 里第几格。
    pub slot: usize,
    pub dispensable: bool,
    /// 穿上的声音（完整 id）。
    pub sound: String,
    /// 只有这些能穿；没写的谁都能。
    allowed: Option<Vec<String>>,
}

impl Equippable {
    /// 能穿的东西。组件里没有、模组登记成护甲的，照登记的算。
    pub fn of(s: &Stack) -> Option<Self> {
        let Some(tag) = components::get(s, EQUIPPABLE) else {
            // 补丁里去掉了组件的不能穿
            let a = armor(s.id).filter(|_| !components::patch(s.comps).contains_key(EQUIPPABLE))?;
            return Some(Self { slot: a.slot + 2, dispensable: true, sound: full(a.equip_sound.unwrap_or(GENERIC)), allowed: None });
        };
        let c = tag.as_compound()?;
        let name = c.get("slot")?.as_str()?;
        let sound = match c.get("equip_sound") {
            // 直接写出来的声音（`SoundEvent.DIRECT_CODEC`）
            Some(Tag::Compound(c)) => c.get("sound_id").and_then(Tag::as_str),
            other => other.and_then(Tag::as_str),
        };
        let allowed = c.get("allowed_entities").map(|t| match t {
            Tag::List(l) => l.iter().filter_map(Tag::as_str).map(full).collect(),
            t => t.as_str().map(full).into_iter().collect(),
        });
        Some(Self {
            slot: SLOTS.iter().position(|n| *n == name)?,
            dispensable: c.get("dispensable").is_none_or(|v| v.as_i64() != 0),
            sound: full(sound.unwrap_or(GENERIC)),
            allowed,
        })
    }

    /// `canBeEquippedBy`：`kind` 是实体种类的完整 id。
    pub fn can_be_equipped_by(&self, kind: &str, tags: &EntityTags) -> bool {
        self.allowed.as_ref().is_none_or(|l| l.iter().any(|a| a.strip_prefix('#').map_or(a == kind, |tag| tags.has(tag, kind))))
    }
}

/// `Equippable` 没写声音时的（`SoundEvents.ARMOR_EQUIP_GENERIC`）。
const GENERIC: &str = "item.armor.equip_generic";

/// 补上省掉的 `minecraft:`；标签的 # 留在最前面。
fn full(id: &str) -> String {
    let (mark, name) = id.strip_prefix('#').map_or(("", id), |n| ("#", n));
    if name.contains(':') { id.to_string() } else { format!("{mark}minecraft:{name}") }
}

/// 身上护甲加起来（只算盔甲格里的：护甲的属性修饰符只对自己那个盔甲格生效）。
/// 原版属性的上下限：护甲 0..30、韧性 0..20、击退抗性 0..1。
pub fn guard(worn: &[crate::item::Slot]) -> crate::vitals::Guard {
    let mut g = crate::vitals::Guard::default();
    for (k, s) in worn.iter().enumerate() {
        if let Some(a) = worn_in(s, k) {
            g.armor += a.defense;
            g.toughness += a.toughness;
            g.knockback += a.knockback_resistance;
        }
    }
    g.armor = g.armor.clamp(0.0, 30.0);
    g.toughness = g.toughness.clamp(0.0, 20.0);
    g.knockback = g.knockback.clamp(0.0, 1.0);
    g.lower = worn[..2].iter().filter(|s| s.is_some()).count() as u8;
    g
}
