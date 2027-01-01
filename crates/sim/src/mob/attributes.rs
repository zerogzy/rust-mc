//! 属性的值和修饰符（openspec 变更 mod-entity-ai，design.md D8）。
//!
//! 照原版 26.3 `world/entity/ai/attributes/AttributeInstance.java`（`calculateValue`）、`AttributeModifier.java`、
//! `Attributes.java`（范围）和 `world/damagesource/CombatRules.java`（`getDamageAfterAbsorb`）。
//! 种类登记的基础值在 [`super::types::AttributeSupplier`]。

use super::Mob;
use super::types::{self, Attribute};
use crate::attribute::{self, Attrs, TABLE};
use crate::vitals::Cause;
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

    /// 原版的属性，按 id 查；别的是 None。
    pub fn from_id(id: &str) -> Option<Attribute> {
        let own = [
            Attribute::MaxHealth,
            Attribute::MovementSpeed,
            Attribute::FollowRange,
            Attribute::TemptRange,
            Attribute::AttackDamage,
            Attribute::Armor,
            Attribute::ArmorToughness,
            Attribute::KnockbackResistance,
        ];
        let row = TABLE.iter().find(|r| r.0 == id)?;
        Some(own.into_iter().find(|a| a.id() == id).unwrap_or(Attribute::Other(row.0)))
    }

    /// (默认值, 最小, 最大)，照 `Attributes.java`。模组自己的属性不夹。
    pub(crate) fn range(self) -> (f64, f64, f64) {
        TABLE.binary_search_by(|r| r.0.cmp(self.id())).map_or((0.0, f64::MIN, f64::MAX), |i| (TABLE[i].1, TABLE[i].2, TABLE[i].3))
    }
}

/// `AttributeInstance.calculateValue`：基础值和挂着的修饰符算出来的值。
pub fn calculate_value(attribute: Attribute, base: f64, modifiers: impl Iterator<Item = AttributeModifier> + Clone) -> f64 {
    calculate(attribute, base, modifiers, 1.0)
}

/// 同上，最后再乘 `times`（引擎自己的 `add_multiplied_total`，比如效果）。
pub(crate) fn calculate(attribute: Attribute, base: f64, modifiers: impl Iterator<Item = AttributeModifier> + Clone, times: f64) -> f64 {
    let of = |op| modifiers.clone().filter(move |m| m.operation == op).map(|m| m.amount);
    let base = base + of(ModifierOperation::AddValue).sum::<f64>();
    let mut v = base;
    for a in of(ModifierOperation::AddMultipliedBase) {
        v += base * a;
    }
    for a in of(ModifierOperation::AddMultipliedTotal) {
        v *= 1.0 + a;
    }
    v *= times;
    let (_, min, max) = attribute.range();
    // RangedAttribute.sanitizeValue：NaN 当最小值
    if v.is_nan() { min } else { v.clamp(min, max) }
}

/// `CombatRules.getDamageAfterAbsorb`：护甲、韧性挡掉以后剩下的伤害。
pub fn damage_after_absorb(damage: f32, armor: f32, toughness: f32) -> f32 {
    crate::vitals::Guard { armor, toughness, ..Default::default() }.absorb(damage)
}

impl Mob {
    /// 没有修饰符时的值（`getAttributeBaseValue`）。
    pub fn attribute_base_value(&self, a: Attribute) -> f64 {
        self.attrs().and_then(|t| t.base(a)).unwrap_or_else(|| self.default_base(a))
    }

    /// 没改过时的基础值。模组类型取登记的，原有种类取数值表。
    fn default_base(&self, a: Attribute) -> f64 {
        let spec = self.kind.spec();
        match a {
            Attribute::MaxHealth if self.has(super::flag::TAME) => self.kind.tame_hp() as f64,
            Attribute::MaxHealth => spec.hp as f64,
            Attribute::MovementSpeed => spec.speed as f64,
            _ if self.kind.is_builtin() => match a {
                Attribute::AttackDamage => spec.damage as f64,
                // Mob.createMobAttributes
                Attribute::FollowRange => 16.0,
                _ if a == attribute::STEP_HEIGHT => spec.step,
                _ if a == attribute::SAFE_FALL_DISTANCE => spec.safe_fall as f64,
                _ => a.range().0,
            },
            _ => types::get(self.kind).and_then(|t| t.attributes.get(a)).unwrap_or(a.range().0),
        }
    }

    /// 有没有这种属性（`AttributeSupplier.hasAttribute`）。
    pub fn has_attribute(&self, a: Attribute) -> bool {
        let spec = self.kind.spec();
        attribute::living_has(a)
            || a == Attribute::FollowRange
            || match types::get(self.kind).filter(|_| !self.kind.is_builtin()) {
                Some(t) => t.attributes.get(a).is_some(),
                None => (a == Attribute::AttackDamage && spec.damage > 0.0) || (a == Attribute::TemptRange && !spec.food.is_empty()),
            }
    }

    /// 改过的属性；一种也没改过时可能是 None。
    pub fn attrs(&self) -> Option<&Attrs> {
        self.ext.as_ref().map(|e| &e.attrs)
    }

    /// 属性现在的值（`getAttributeValue`）。
    pub fn attribute_value(&self, a: Attribute) -> f64 {
        match self.attrs() {
            Some(t) => t.value(a, self.default_base(a), self.gear_bonus(a), 1.0),
            None => calculate_value(a, self.default_base(a), std::iter::empty()),
        }
    }

    /// 这种属性改过没有：换过基础值，或者挂着修饰符。
    pub(super) fn modified(&self, a: Attribute) -> bool {
        self.attrs().is_some_and(|t| t.touched(a))
    }

    /// 移动速度（没改过时就是种类的速度，不绕 f64）。
    pub(super) fn move_speed(&self) -> f32 {
        if self.modified(Attribute::MovementSpeed) { self.attribute_value(Attribute::MovementSpeed) as f32 } else { self.kind.spec().speed }
    }

    /// 改过这种属性时是它的值，没改过是引擎原来的 `was`。
    pub(super) fn attribute_or(&self, a: Attribute, was: f64) -> f64 {
        if self.modified(a) { self.attribute_value(a) } else { was }
    }

    /// 换基础值（`AttributeInstance.setBaseValue`）；血比新的上限多时不在这里压。
    pub fn set_base_value(&mut self, a: Attribute, v: f64) {
        self.ext_mut().attrs.set_base(a, Some(v));
    }

    /// 能摔多高不受伤。
    pub(super) fn safe_fall(&self) -> f32 {
        self.attribute_or(attribute::SAFE_FALL_DISTANCE, self.kind.spec().safe_fall as f64) as f32
    }

    /// 没算护甲的 `raw` 这一下要扣多少、是不是完整的一下（`LivingEntity.hurtServer`）：还在无敌时间里时，
    /// 不比上一下重的不算，更重的只补差额。
    pub(super) fn part_of(&self, raw: f32, cause: Cause) -> Option<(f32, bool)> {
        if self.invul <= 10 || cause.bypasses_cooldown() {
            return Some((raw, true));
        }
        (raw > self.last_hurt).then(|| (raw - self.last_hurt, false))
    }

    /// 护甲挡掉以后剩下的伤害。没有护甲时原样返回。
    pub(super) fn after_armor(&self, damage: f32) -> f32 {
        if self.ext.is_none() {
            return damage; // 原有种类没改过属性：没有护甲
        }
        let armor = self.attribute_value(Attribute::Armor) as f32;
        if armor <= 0.0 { damage } else { damage_after_absorb(damage, armor, self.attribute_value(Attribute::ArmorToughness) as f32) }
    }

    /// 击退还剩几成（`knockback` 里的 `1 - KNOCKBACK_RESISTANCE`）。
    pub(super) fn knockback_left(&self) -> f64 {
        if self.ext.is_none() { 1.0 } else { 1.0 - self.attribute_value(Attribute::KnockbackResistance) }
    }

    /// 换基础值；None 是还原（`resetBaseValue`）。
    pub fn set_attribute_base(&mut self, a: Attribute, v: Option<f64>) {
        self.ext_mut().attrs.set_base(a, v);
        self.attribute_updated(a);
    }

    /// `AttributeInstance.getModifier`
    pub fn get_modifier(&self, attribute: Attribute, id: Identifier) -> Option<AttributeModifier> {
        self.ext.as_ref()?.attrs.modifier(attribute, id)
    }

    /// 加修饰符，同一个 id 的换掉（`addOrUpdateTransientModifier`、`addOrReplacePermanentModifier`）。
    /// 最大生命变小时血量跟着压下来（`LivingEntity.onAttributeUpdated`）。
    pub fn add_modifier(&mut self, attribute: Attribute, modifier: AttributeModifier, permanent: bool) {
        self.ext_mut().attrs.add(attribute, modifier, permanent);
        self.attribute_updated(attribute);
    }

    /// 去掉修饰符；没有这个 id 时返回 false。
    pub fn remove_modifier(&mut self, attribute: Attribute, id: Identifier) -> bool {
        let gone = self.ext.as_mut().is_some_and(|e| e.attrs.remove(attribute, id));
        if gone {
            self.attribute_updated(attribute);
        }
        gone
    }

    pub(crate) fn attribute_updated(&mut self, a: Attribute) {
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
