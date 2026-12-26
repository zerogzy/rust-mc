//! 属性的值和修饰符（openspec 变更 mod-entity-ai，design.md D8）。
//!
//! 照原版 26.3 `world/entity/ai/attributes/AttributeInstance.java`（`calculateValue`）、`AttributeModifier.java`、
//! `Attributes.java`（范围）和 `world/damagesource/CombatRules.java`（`getDamageAfterAbsorb`）。
//! 种类登记的基础值在 [`super::types::AttributeSupplier`]。

use super::Mob;
use super::types::{self, Attribute};
use world::Identifier;

/// 修饰符怎么算（`AttributeModifier.Operation`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierOperation {
    /// `add_value`：加到基础值上。
    AddValue,
    /// `add_multiplied_base`：加上（基础值加全部 `AddValue`）乘它。
    AddMultipliedBase,
    /// `add_multiplied_total`：最后逐个乘 1 加它。
    AddMultipliedTotal,
}

impl ModifierOperation {
    /// 存档里的写法（`getSerializedName`）。
    pub fn name(self) -> &'static str {
        match self {
            Self::AddValue => "add_value",
            Self::AddMultipliedBase => "add_multiplied_base",
            Self::AddMultipliedTotal => "add_multiplied_total",
        }
    }

    pub fn named(s: &str) -> Option<Self> {
        [Self::AddValue, Self::AddMultipliedBase, Self::AddMultipliedTotal].into_iter().find(|o| o.name() == s)
    }
}

/// 一个修饰符（`AttributeModifier`）。同一种属性上一个 id 只有一个。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeModifier {
    pub id: Identifier,
    pub amount: f64,
    pub operation: ModifierOperation,
}

/// 挂在生物上的一个修饰符。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Attached {
    pub(crate) attribute: Attribute,
    pub(crate) modifier: AttributeModifier,
    /// 随存档（`addPermanentModifier`）；否则是临时的（`addTransientModifier`）。
    pub(crate) permanent: bool,
}

impl Attribute {
    /// 原版的 id。
    pub fn id(self) -> &'static str {
        match self {
            Attribute::MaxHealth => "minecraft:max_health",
            Attribute::MovementSpeed => "minecraft:movement_speed",
            Attribute::FollowRange => "minecraft:follow_range",
            Attribute::TemptRange => "minecraft:tempt_range",
            Attribute::AttackDamage => "minecraft:attack_damage",
            Attribute::Armor => "minecraft:armor",
            Attribute::ArmorToughness => "minecraft:armor_toughness",
            Attribute::KnockbackResistance => "minecraft:knockback_resistance",
            Attribute::Other(n) => n,
        }
    }

    /// 引擎用得上的属性，按 id 查（读档用）；别的是 None。
    pub fn from_id(id: &str) -> Option<Attribute> {
        [
            Attribute::MaxHealth,
            Attribute::MovementSpeed,
            Attribute::FollowRange,
            Attribute::TemptRange,
            Attribute::AttackDamage,
            Attribute::Armor,
            Attribute::ArmorToughness,
            Attribute::KnockbackResistance,
        ]
        .into_iter()
        .find(|a| a.id() == id)
    }

    /// (默认值, 最小, 最大)，照 `Attributes.java`。别的属性不夹。
    fn range(self) -> (f64, f64, f64) {
        match self {
            Attribute::MaxHealth => (20.0, 1.0, 1024.0),
            Attribute::MovementSpeed => (0.7, 0.0, 1024.0),
            Attribute::FollowRange => (32.0, 0.0, 2048.0),
            Attribute::TemptRange => (10.0, 0.0, 2048.0),
            Attribute::AttackDamage => (2.0, 0.0, 2048.0),
            Attribute::Armor => (0.0, 0.0, 30.0),
            Attribute::ArmorToughness => (0.0, 0.0, 20.0),
            Attribute::KnockbackResistance => (0.0, -2.0, 1.0),
            Attribute::Other(_) => (0.0, f64::MIN, f64::MAX),
        }
    }
}

/// `AttributeInstance.calculateValue`：基础值和挂着的修饰符算出来的值。
pub fn calculate_value(attribute: Attribute, base: f64, modifiers: impl Iterator<Item = AttributeModifier> + Clone) -> f64 {
    let of = |op| modifiers.clone().filter(move |m| m.operation == op).map(|m| m.amount);
    let base = base + of(ModifierOperation::AddValue).sum::<f64>();
    let mut v = base;
    for a in of(ModifierOperation::AddMultipliedBase) {
        v += base * a;
    }
    for a in of(ModifierOperation::AddMultipliedTotal) {
        v *= 1.0 + a;
    }
    let (_, min, max) = attribute.range();
    // RangedAttribute.sanitizeValue：NaN 当最小值
    if v.is_nan() { min } else { v.clamp(min, max) }
}

/// `CombatRules.getDamageAfterAbsorb`：护甲、韧性挡掉以后剩下的伤害。
pub fn damage_after_absorb(damage: f32, armor: f32, toughness: f32) -> f32 {
    crate::vitals::Guard { armor, toughness, ..Default::default() }.absorb(damage)
}

impl Mob {
    /// 没有修饰符时的值（`getAttributeBaseValue`）。模组类型取登记的，原有种类取数值表。
    pub fn attribute_base_value(&self, a: Attribute) -> f64 {
        let spec = self.kind.spec();
        match a {
            Attribute::MaxHealth if self.has(super::flag::TAME) => self.kind.tame_hp() as f64,
            Attribute::MaxHealth => spec.hp as f64,
            Attribute::MovementSpeed => spec.speed as f64,
            _ if self.kind.is_builtin() => match a {
                Attribute::AttackDamage => spec.damage as f64,
                // Mob.createMobAttributes
                Attribute::FollowRange => 16.0,
                _ => a.range().0,
            },
            _ => types::get(self.kind).and_then(|t| t.attributes.get(a)).unwrap_or(a.range().0),
        }
    }

    /// 属性现在的值（`getAttributeValue`）。
    pub fn attribute_value(&self, a: Attribute) -> f64 {
        let list = self.ext.as_ref().map_or(&[][..], |e| &e.modifiers);
        calculate_value(a, self.attribute_base_value(a), list.iter().filter(|m| m.attribute == a).map(|m| m.modifier))
    }

    /// 挂在这种属性上的修饰符。
    pub fn modifiers(&self, a: Attribute) -> impl Iterator<Item = AttributeModifier> + '_ {
        self.ext.iter().flat_map(|e| &e.modifiers).filter(move |m| m.attribute == a).map(|m| m.modifier)
    }

    /// 这种属性上有没有修饰符。
    pub(super) fn modified(&self, a: Attribute) -> bool {
        self.ext.as_ref().is_some_and(|e| e.modifiers.iter().any(|m| m.attribute == a))
    }

    /// 移动速度（没有修饰符时就是种类的速度，不绕 f64）。
    pub(super) fn move_speed(&self) -> f32 {
        if self.modified(Attribute::MovementSpeed) { self.attribute_value(Attribute::MovementSpeed) as f32 } else { self.kind.spec().speed }
    }

    /// 护甲挡掉以后剩下的伤害。没有护甲时原样返回。
    pub(super) fn after_armor(&self, damage: f32) -> f32 {
        if self.ext.is_none() {
            return damage; // 原有种类没加过修饰符：没有护甲
        }
        let armor = self.attribute_value(Attribute::Armor) as f32;
        if armor <= 0.0 { damage } else { damage_after_absorb(damage, armor, self.attribute_value(Attribute::ArmorToughness) as f32) }
    }

    /// 击退还剩几成（`knockback` 里的 `1 - KNOCKBACK_RESISTANCE`）。
    pub(super) fn knockback_left(&self) -> f64 {
        if self.ext.is_none() { 1.0 } else { 1.0 - self.attribute_value(Attribute::KnockbackResistance) }
    }

    /// 加修饰符，同一个 id 的换掉（`addOrUpdateTransientModifier`、`addOrReplacePermanentModifier`）。
    /// 最大生命变小时血量跟着压下来（`LivingEntity.onAttributeUpdated`）。
    pub fn add_modifier(&mut self, attribute: Attribute, modifier: AttributeModifier, permanent: bool) {
        let list = &mut self.ext_mut().modifiers;
        list.retain(|m| m.attribute != attribute || m.modifier.id != modifier.id);
        list.push(Attached { attribute, modifier, permanent });
        self.attribute_updated(attribute);
    }

    /// 去掉修饰符；没有这个 id 时返回 false。
    pub fn remove_modifier(&mut self, attribute: Attribute, id: Identifier) -> bool {
        let Some(e) = &mut self.ext else { return false };
        let n = e.modifiers.len();
        e.modifiers.retain(|m| m.attribute != attribute || m.modifier.id != id);
        let gone = e.modifiers.len() < n;
        if gone {
            self.attribute_updated(attribute);
        }
        gone
    }

    fn attribute_updated(&mut self, a: Attribute) {
        if a == Attribute::MaxHealth {
            self.health = self.health.min(self.max_hp());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::Kind;

    fn m(id: &str, amount: f64, operation: ModifierOperation) -> AttributeModifier {
        AttributeModifier { id: Identifier::parse(id).unwrap(), amount, operation }
    }

    #[test]
    fn order_of_operations_and_clamp() {
        use ModifierOperation::*;
        // 26.3 AttributeInstance.calculateValue：(4+2) + 6×0.5 = 9，再 ×2 = 18；登记的先后不影响
        let list = [m("t:c", 1.0, AddMultipliedTotal), m("t:b", 0.5, AddMultipliedBase), m("t:a", 2.0, AddValue)];
        assert_eq!(calculate_value(Attribute::AttackDamage, 4.0, list.into_iter()), 18.0);
        assert_eq!(calculate_value(Attribute::Armor, 20.0, [m("t:a", 100.0, AddValue)].into_iter()), 30.0);
        assert_eq!(calculate_value(Attribute::KnockbackResistance, 0.0, [m("t:a", -9.0, AddValue)].into_iter()), -2.0);
        assert_eq!(calculate_value(Attribute::MaxHealth, f64::NAN, [].into_iter()), 1.0);
    }

    #[test]
    fn builtin_values_come_from_spec_and_max_health_caps_health() {
        let mut cow = Mob { kind: Kind::Cow, health: 10.0, ..Default::default() };
        assert_eq!((cow.attribute_value(Attribute::MaxHealth), cow.attribute_value(Attribute::Armor), cow.attribute_value(Attribute::FollowRange)), (10.0, 0.0, 16.0));
        assert_eq!((cow.after_armor(5.0), cow.knockback_left(), cow.move_speed()), (5.0, 1.0, Kind::Cow.spec().speed));
        cow.add_modifier(Attribute::MaxHealth, m("t:a", -6.0, ModifierOperation::AddValue), false);
        assert_eq!((cow.max_hp(), cow.health), (4.0, 4.0));
        // 同一个 id 换掉，去掉以后回到基础值；血量不会自己加回来
        cow.add_modifier(Attribute::MaxHealth, m("t:a", 10.0, ModifierOperation::AddValue), true);
        assert_eq!((cow.max_hp(), cow.health), (20.0, 4.0));
        assert!(cow.remove_modifier(Attribute::MaxHealth, Identifier::parse("t:a").unwrap()));
        assert!(!cow.remove_modifier(Attribute::MaxHealth, Identifier::parse("t:a").unwrap()));
        assert_eq!(cow.max_hp(), 10.0);
    }
}
