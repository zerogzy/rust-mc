//! 原版的 40 种属性，和一个实体身上改过的那些（openspec 变更 player-attributes）。
//!
//! 名字、默认值、上下限照抄原版 26.3 `world/entity/ai/attributes/Attributes.java`；取值照 `AttributeInstance.calculateValue`；
//! 哪种实体有哪些照 `LivingEntity.createLivingAttributes`、`Player.createAttributes`。

use crate::mob::attributes::{Attached, AttributeModifier, ModifierOperation, calculate};
use crate::mob::ext::SavedModifier;
pub use crate::mob::types::Attribute;
use crate::player::Player;
use crate::vitals::{Effect, Guard, Vitals};
use world::Identifier;

/// 原版的一种属性：(id, 默认值, 最小, 最大)。
type Row = (&'static str, f64, f64, f64);

/// 全部属性，按 id 排。单精度写的默认值照原版换成双精度。
pub const TABLE: [Row; 40] = [
    ("minecraft:air_drag_modifier", 1.0, 0.0, 2048.0),
    ("minecraft:armor", 0.0, 0.0, 30.0),
    ("minecraft:armor_toughness", 0.0, 0.0, 20.0),
    ("minecraft:attack_damage", 2.0, 0.0, 2048.0),
    ("minecraft:attack_knockback", 0.0, 0.0, 5.0),
    ("minecraft:attack_speed", 4.0, 0.0, 1024.0),
    ("minecraft:below_name_distance", 10.0, 0.0, 512.0),
    ("minecraft:block_break_speed", 1.0, 0.0, 1024.0),
    ("minecraft:block_interaction_range", 4.5, 0.0, 64.0),
    ("minecraft:bounciness", 0.0, 0.0, 1.0),
    ("minecraft:burning_time", 1.0, 0.0, 1024.0),
    ("minecraft:camera_distance", 4.0, 0.0, 32.0),
    ("minecraft:entity_interaction_range", 3.0, 0.0, 64.0),
    ("minecraft:explosion_knockback_resistance", 0.0, 0.0, 1.0),
    ("minecraft:fall_damage_multiplier", 1.0, 0.0, 100.0),
    ("minecraft:flying_speed", 0.4, 0.0, 1024.0),
    ("minecraft:follow_range", 32.0, 0.0, 2048.0),
    ("minecraft:friction_modifier", 1.0, 0.0, 2048.0),
    ("minecraft:gravity", 0.08, -1.0, 1.0),
    ("minecraft:jump_strength", 0.42f32 as f64, 0.0, 32.0),
    ("minecraft:knockback_resistance", 0.0, -2.0, 1.0),
    ("minecraft:luck", 0.0, -1024.0, 1024.0),
    ("minecraft:max_absorption", 0.0, 0.0, 2048.0),
    ("minecraft:max_health", 20.0, 1.0, 1024.0),
    ("minecraft:mining_efficiency", 0.0, 0.0, 1024.0),
    ("minecraft:movement_efficiency", 0.0, 0.0, 1.0),
    ("minecraft:movement_speed", 0.7, 0.0, 1024.0),
    ("minecraft:name_tag_distance", 64.0, 0.0, 512.0),
    ("minecraft:oxygen_bonus", 0.0, 0.0, 1024.0),
    ("minecraft:safe_fall_distance", 3.0, -1024.0, 1024.0),
    ("minecraft:scale", 1.0, 0.0625, 16.0),
    ("minecraft:sneaking_speed", 0.3, 0.0, 1.0),
    ("minecraft:spawn_reinforcements", 0.0, 0.0, 1.0),
    ("minecraft:step_height", 0.6, 0.0, 10.0),
    ("minecraft:submerged_mining_speed", 0.2, 0.0, 20.0),
    ("minecraft:sweeping_damage_ratio", 0.0, 0.0, 1.0),
    ("minecraft:tempt_range", 10.0, 0.0, 2048.0),
    ("minecraft:water_movement_efficiency", 0.0, 0.0, 1.0),
    ("minecraft:waypoint_receive_range", 0.0, 0.0, 6.0e7),
    ("minecraft:waypoint_transmit_range", 0.0, 0.0, 6.0e7),
];

/// `Attribute` 没有单独列出来的那些。
pub const ATTACK_KNOCKBACK: Attribute = Attribute::Other("minecraft:attack_knockback");
pub const ATTACK_SPEED: Attribute = Attribute::Other("minecraft:attack_speed");
pub const BLOCK_BREAK_SPEED: Attribute = Attribute::Other("minecraft:block_break_speed");
pub const BLOCK_INTERACTION_RANGE: Attribute = Attribute::Other("minecraft:block_interaction_range");
pub const BURNING_TIME: Attribute = Attribute::Other("minecraft:burning_time");
pub const SWEEPING_DAMAGE_RATIO: Attribute = Attribute::Other("minecraft:sweeping_damage_ratio");
pub const CAMERA_DISTANCE: Attribute = Attribute::Other("minecraft:camera_distance");
pub const ENTITY_INTERACTION_RANGE: Attribute = Attribute::Other("minecraft:entity_interaction_range");
pub const EXPLOSION_KNOCKBACK_RESISTANCE: Attribute = Attribute::Other("minecraft:explosion_knockback_resistance");
pub const FALL_DAMAGE_MULTIPLIER: Attribute = Attribute::Other("minecraft:fall_damage_multiplier");
pub const GRAVITY: Attribute = Attribute::Other("minecraft:gravity");
pub const JUMP_STRENGTH: Attribute = Attribute::Other("minecraft:jump_strength");
pub const LUCK: Attribute = Attribute::Other("minecraft:luck");
pub const MAX_ABSORPTION: Attribute = Attribute::Other("minecraft:max_absorption");
pub const MINING_EFFICIENCY: Attribute = Attribute::Other("minecraft:mining_efficiency");
pub const MOVEMENT_EFFICIENCY: Attribute = Attribute::Other("minecraft:movement_efficiency");
pub const OXYGEN_BONUS: Attribute = Attribute::Other("minecraft:oxygen_bonus");
pub const SAFE_FALL_DISTANCE: Attribute = Attribute::Other("minecraft:safe_fall_distance");
pub const SNEAKING_SPEED: Attribute = Attribute::Other("minecraft:sneaking_speed");
pub const STEP_HEIGHT: Attribute = Attribute::Other("minecraft:step_height");
pub const SUBMERGED_MINING_SPEED: Attribute = Attribute::Other("minecraft:submerged_mining_speed");
pub const WATER_MOVEMENT_EFFICIENCY: Attribute = Attribute::Other("minecraft:water_movement_efficiency");
pub const WAYPOINT_RECEIVE_RANGE: Attribute = Attribute::Other("minecraft:waypoint_receive_range");
pub const WAYPOINT_TRANSMIT_RANGE: Attribute = Attribute::Other("minecraft:waypoint_transmit_range");

/// `LivingEntity.createLivingAttributes`：活物都有的 26 种。
const LIVING: [&str; 26] = [
    "minecraft:max_health",
    "minecraft:knockback_resistance",
    "minecraft:movement_speed",
    "minecraft:armor",
    "minecraft:armor_toughness",
    "minecraft:max_absorption",
    "minecraft:step_height",
    "minecraft:scale",
    "minecraft:gravity",
    "minecraft:safe_fall_distance",
    "minecraft:fall_damage_multiplier",
    "minecraft:jump_strength",
    "minecraft:entity_interaction_range",
    "minecraft:oxygen_bonus",
    "minecraft:burning_time",
    "minecraft:explosion_knockback_resistance",
    "minecraft:water_movement_efficiency",
    "minecraft:movement_efficiency",
    "minecraft:attack_knockback",
    "minecraft:camera_distance",
    "minecraft:waypoint_transmit_range",
    "minecraft:bounciness",
    "minecraft:air_drag_modifier",
    "minecraft:friction_modifier",
    "minecraft:name_tag_distance",
    "minecraft:below_name_distance",
];

/// `Player.createAttributes` 另加的，基础值不是默认值的写在 [`player_base`]。
const PLAYER: [&str; 11] = [
    "minecraft:attack_damage",
    "minecraft:attack_speed",
    "minecraft:luck",
    "minecraft:block_interaction_range",
    "minecraft:block_break_speed",
    "minecraft:submerged_mining_speed",
    "minecraft:sneaking_speed",
    "minecraft:mining_efficiency",
    "minecraft:sweeping_damage_ratio",
    "minecraft:waypoint_transmit_range",
    "minecraft:waypoint_receive_range",
];

/// 不告诉客户端的（`Attributes.java` 里没有 `setSyncable(true)`）。
const SERVER_ONLY: [&str; 8] = [
    "minecraft:attack_damage",
    "minecraft:attack_knockback",
    "minecraft:follow_range",
    "minecraft:knockback_resistance",
    "minecraft:spawn_reinforcements",
    "minecraft:tempt_range",
    "minecraft:waypoint_receive_range",
    "minecraft:waypoint_transmit_range",
];

/// 线上的编号：在 [`TABLE`] 里排第几。
pub fn number(a: Attribute) -> Option<u32> {
    TABLE.iter().position(|r| r.0 == a.id()).map(|i| i as u32)
}

/// [`number`] 的反面。
pub fn numbered(n: u32) -> Option<Attribute> {
    Attribute::from_id(TABLE.get(n as usize)?.0)
}

/// 活物都有这种属性吗。
pub fn living_has(a: Attribute) -> bool {
    LIVING.contains(&a.id())
}

/// 玩家有这种属性吗。
pub fn player_has(a: Attribute) -> bool {
    living_has(a) || PLAYER.contains(&a.id())
}

/// 玩家没改过时的基础值（`Player.createAttributes`）。
pub fn player_base(a: Attribute) -> f64 {
    match a.id() {
        "minecraft:attack_damage" => 1.0,
        "minecraft:movement_speed" => 0.1f32 as f64,
        "minecraft:waypoint_transmit_range" | "minecraft:waypoint_receive_range" => 6.0e7,
        _ => a.range().0,
    }
}

/// 一个实体身上改过的属性。平时是空的。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attrs {
    pub(crate) bases: Vec<(Attribute, f64)>,
    pub(crate) modifiers: Vec<Attached>,
}

/// [`Attrs`] 在存档里的样子。
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedAttrs {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<(String, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<SavedModifier>,
}

impl SavedAttrs {
    pub fn is_empty(&self) -> bool {
        self.bases.is_empty() && self.modifiers.is_empty()
    }
}

impl Attrs {
    pub fn is_empty(&self) -> bool {
        self.bases.is_empty() && self.modifiers.is_empty()
    }

    /// 这种属性改过没有：换过基础值，或者挂着修饰符。没改过的一律走引擎原来的式子，一位不差。
    pub fn touched(&self, a: Attribute) -> bool {
        !self.is_empty() && (self.bases.iter().any(|b| b.0 == a) || self.modifiers.iter().any(|m| m.attribute == a))
    }

    /// 改过的基础值。
    pub fn base(&self, a: Attribute) -> Option<f64> {
        self.bases.iter().find(|b| b.0 == a).map(|b| b.1)
    }

    /// 换基础值；None 是还原（`resetBaseValue`）。
    pub fn set_base(&mut self, a: Attribute, v: Option<f64>) {
        self.bases.retain(|b| b.0 != a);
        self.bases.extend(v.map(|v| (a, v)));
    }

    pub fn modifiers(&self, a: Attribute) -> impl Iterator<Item = AttributeModifier> + Clone + '_ {
        self.modifiers.iter().filter(move |m| m.attribute == a).map(|m| m.modifier)
    }

    /// 随存档的那些修饰符。
    pub(crate) fn permanent(&self, a: Attribute) -> impl Iterator<Item = AttributeModifier> + '_ {
        self.modifiers.iter().filter(move |m| m.attribute == a && m.permanent).map(|m| m.modifier)
    }

    pub fn modifier(&self, a: Attribute, id: Identifier) -> Option<AttributeModifier> {
        self.modifiers(a).find(|m| m.id == id)
    }

    /// 加修饰符，同一个 id 的换掉。
    pub fn add(&mut self, attribute: Attribute, modifier: AttributeModifier, permanent: bool) {
        self.modifiers.retain(|m| m.attribute != attribute || m.modifier.id != modifier.id);
        self.modifiers.push(Attached { attribute, modifier, permanent });
    }

    /// 去掉修饰符；没有这个 id 时返回 false。
    pub fn remove(&mut self, a: Attribute, id: Identifier) -> bool {
        let n = self.modifiers.len();
        self.modifiers.retain(|m| m.attribute != a || m.modifier.id != id);
        self.modifiers.len() < n
    }

    /// 整条换掉（`ClientPacketListener.handleUpdateAttributes`）。`base` 和玩家没改过时一样、又没有修饰符的算没改过。
    pub fn replace(&mut self, a: Attribute, base: f64, modifiers: impl IntoIterator<Item = AttributeModifier>) {
        self.modifiers.retain(|m| m.attribute != a);
        modifiers.into_iter().for_each(|m| self.add(a, m, false));
        self.set_base(a, (base != player_base(a)).then_some(base));
    }

    /// 要告诉客户端的里面，哪些和 `was` 不一样。
    pub fn differs(&self, was: &Attrs) -> Vec<Attribute> {
        if self == was {
            return Vec::new();
        }
        let mut all = self.changed();
        all.extend(was.changed().into_iter().filter(|a| !self.touched(*a)));
        all.retain(|&a| !SERVER_ONLY.contains(&a.id()) && (self.base(a) != was.base(a) || !self.modifiers(a).eq(was.modifiers(a))));
        all
    }

    /// 值：`base` 是没改过时的基础值；`add`、`times` 是引擎自己加的和乘的（装备、效果），当成一个 `add_value` 和一个 `add_multiplied_total`。
    pub fn value(&self, a: Attribute, base: f64, add: f64, times: f64) -> f64 {
        calculate(a, self.base(a).unwrap_or(base) + add, self.modifiers(a), times)
    }

    /// 有哪些改过的属性，照改的先后。
    pub fn changed(&self) -> Vec<Attribute> {
        let mut out: Vec<Attribute> = Vec::new();
        for a in self.bases.iter().map(|b| b.0).chain(self.modifiers.iter().map(|m| m.attribute)) {
            if !out.contains(&a) {
                out.push(a);
            }
        }
        out
    }

    /// 不是有限数的不存：JSON 里写不出来，会让整份存档读不了。
    pub fn save(&self) -> SavedAttrs {
        SavedAttrs {
            bases: self.bases.iter().filter(|b| b.1.is_finite()).map(|b| (b.0.id().to_string(), b.1)).collect(),
            modifiers: (self.modifiers.iter().filter(|m| m.permanent && m.modifier.amount.is_finite()))
                .map(|m| SavedModifier { attribute: m.attribute.id().into(), id: m.modifier.id.to_string(), amount: m.modifier.amount, operation: m.modifier.operation.name().into() })
                .collect(),
        }
    }

    /// 读档：认不得的属性、算法写警告后跳过。
    pub fn load(s: &SavedAttrs) -> Attrs {
        let mut out = Attrs::default();
        for (id, v) in &s.bases {
            match Attribute::from_id(id) {
                Some(a) => out.set_base(a, Some(*v)),
                None => world::log::warn(format!("读档：属性 {id} 认不得，跳过")),
            }
        }
        for m in &s.modifiers {
            match (Attribute::from_id(&m.attribute), Identifier::parse(&m.id), ModifierOperation::named(&m.operation)) {
                (Some(a), Ok(id), Some(operation)) => out.add(a, AttributeModifier { id, amount: m.amount, operation }, true),
                _ => world::log::warn(format!("读档：属性修饰符 {}（{}，{}）认不得，跳过", m.id, m.attribute, m.operation)),
            }
        }
        out
    }

    /// 重生以后留下的：只有基础值（`ServerPlayer.restoreFrom` 的 `assignBaseValues`）。
    pub fn after_death(&self) -> Attrs {
        Attrs { bases: self.bases.clone(), modifiers: Vec::new() }
    }
}

impl Vitals {
    /// 改过的属性的值；没改过是 None，调用的地方照原来的式子算。`add`、`times` 见 [`Attrs::value`]。
    pub fn attribute(&self, a: Attribute, add: f64, times: f64) -> Option<f64> {
        self.attrs.touched(a).then(|| self.attrs.value(a, player_base(a), add, times))
    }

    /// 护甲、韧性、击退抗性，连同改过的属性。
    pub fn guard_now(&self) -> Guard {
        let g = self.guard;
        let of = |a, v: f32| self.attribute(a, v as f64, 1.0).map_or(v, |v| v as f32);
        Guard { armor: of(Attribute::Armor, g.armor), toughness: of(Attribute::ArmorToughness, g.toughness), knockback: of(Attribute::KnockbackResistance, g.knockback), ..g }
    }

    /// 一种属性变了以后（`LivingEntity.onAttributeUpdated`）：血、黄心不超过上限。
    fn attribute_updated(&mut self, a: Attribute) {
        if a == Attribute::MaxHealth {
            self.health = self.health.min(self.max_health());
        } else if a == MAX_ABSORPTION {
            self.cap_absorption();
        }
    }

    /// 改过 `max_absorption` 时，黄心不超过它（`setAbsorptionAmount`）。
    pub(crate) fn cap_absorption(&mut self) {
        if let Some(max) = self.attribute(MAX_ABSORPTION, self.absorption_bonus(), 1.0) {
            self.absorption = self.absorption.min(max as f32);
        }
    }

    /// 伤害吸收效果给上限加的（`MobEffects.ABSORPTION`：每级 4）。
    fn absorption_bonus(&self) -> f64 {
        self.amp(Effect::Absorption).map_or(0.0, |a| 4.0 * (a as f64 + 1.0))
    }
}

/// 玩家的属性。
impl Player {
    pub fn attribute_base_value(&self, a: Attribute) -> f64 {
        self.vitals.attrs.base(a).unwrap_or(player_base(a))
    }

    /// 起作用的值，连同装备和效果（`getAttributeValue`）。
    pub fn attribute_value(&self, a: Attribute) -> f64 {
        let v = &self.vitals;
        let add = match a {
            Attribute::MaxHealth => return v.max_health() as f64,
            Attribute::MovementSpeed => return self.movement_speed_attribute() as f64,
            Attribute::Armor => v.guard.armor as f64,
            Attribute::ArmorToughness => v.guard.toughness as f64,
            Attribute::KnockbackResistance => v.guard.knockback as f64,
            Attribute::AttackDamage => v.weapon.0 as f64 - 1.0 + v.attack_bonus() as f64,
            _ if a == ATTACK_SPEED => v.weapon.1 as f64 - 4.0,
            _ if a == BLOCK_INTERACTION_RANGE => return self.block_range(),
            _ if a == ENTITY_INTERACTION_RANGE => return self.entity_range(),
            _ if a == MAX_ABSORPTION => v.absorption_bonus(),
            _ => 0.0,
        };
        v.attrs.value(a, player_base(a), add, 1.0)
    }

    /// 够得着多远的方块：4.5，创造模式多 0.5。
    pub fn block_range(&self) -> f64 {
        let add = if self.mode == crate::player::GameMode::Creative { 0.5 } else { 0.0 };
        self.vitals.attribute(BLOCK_INTERACTION_RANGE, add, 1.0).unwrap_or(4.5 + add)
    }

    /// 够得着多远的实体：3，创造模式多 2。
    pub fn entity_range(&self) -> f64 {
        let add = if self.mode == crate::player::GameMode::Creative { 2.0 } else { 0.0 };
        self.vitals.attribute(ENTITY_INTERACTION_RANGE, add, 1.0).unwrap_or(3.0 + add)
    }

    pub fn set_attribute_base(&mut self, a: Attribute, v: Option<f64>) {
        self.vitals.attrs.set_base(a, v);
        self.vitals.attribute_updated(a);
    }

    pub fn add_attribute_modifier(&mut self, a: Attribute, m: AttributeModifier, permanent: bool) {
        self.vitals.attrs.add(a, m, permanent);
        self.vitals.attribute_updated(a);
    }

    /// 一批修饰符换成另一批（都不存档），全换完才看血、黄心超没超上限（`refreshDirtyAttributes`）。
    pub fn swap_attribute_modifiers(&mut self, old: &[(Attribute, Identifier)], new: &[(Attribute, AttributeModifier)]) {
        let v = &mut self.vitals;
        old.iter().for_each(|(a, id)| _ = v.attrs.remove(*a, *id));
        new.iter().for_each(|(a, m)| v.attrs.add(*a, *m, false));
        old.iter().map(|x| x.0).chain(new.iter().map(|x| x.0)).for_each(|a| v.attribute_updated(a));
    }

    pub fn remove_attribute_modifier(&mut self, a: Attribute, id: Identifier) -> bool {
        let gone = self.vitals.attrs.remove(a, id);
        if gone {
            self.vitals.attribute_updated(a);
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_sets_are_known() {
        assert!(TABLE.is_sorted_by(|a, b| a.0 < b.0));
        for id in LIVING.iter().chain(&PLAYER) {
            assert!(TABLE.iter().any(|r| r.0 == *id), "{id}");
        }
        // 单独列出来的和表里的是同一个
        for r in TABLE {
            assert_eq!(Attribute::from_id(r.0).map(Attribute::id), Some(r.0));
        }
        assert_eq!(Attribute::from_id("minecraft:max_health"), Some(Attribute::MaxHealth));
        assert_eq!(Attribute::from_id("minecraft:gravity"), Some(GRAVITY));
    }

    #[test]
    fn untouched_after_removing_everything() {
        let mut a = Attrs::default();
        let id = Identifier::parse("t:a").unwrap();
        a.add(GRAVITY, AttributeModifier { id, amount: 1.0, operation: ModifierOperation::AddValue }, true);
        a.set_base(GRAVITY, Some(0.5));
        assert!(a.touched(GRAVITY) && !a.touched(JUMP_STRENGTH));
        // 引擎加的和乘的：(0.5 + 0.1 + 1) × 2 夹到 1
        assert_eq!(a.value(GRAVITY, 0.08, 0.1, 2.0), 1.0);
        assert!(a.remove(GRAVITY, id) && !a.remove(GRAVITY, id));
        a.set_base(GRAVITY, None);
        assert_eq!(a, Attrs::default());
    }
}
