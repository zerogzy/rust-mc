//! 活物的属性（openspec 变更 player-attributes）：玩家和生物一个样子，给 `attribute` 命令用；
//! NBT 的 `attributes`，照原版 26.3 `AttributeInstance.Packed`、`AttributeMap.apply`。

use super::Host;
use super::entity::EntityId;
use super::nbt::{Compound, Tag};
use crate::attribute::{Attribute, Attrs, player_base, player_has};
use crate::mob::Mob;
use crate::mob::attributes::{AttributeModifier, ModifierOperation};
use crate::player::Player;
use world::Identifier;

/// 有属性的实体（`LivingEntity.getAttributes`）。
pub(crate) trait Living {
    fn has(&self, a: Attribute) -> bool;
    fn value(&self, a: Attribute) -> f64;
    fn base(&self, a: Attribute) -> f64;
    fn set_base(&mut self, a: Attribute, v: Option<f64>);
    fn modifier(&self, a: Attribute, id: Identifier) -> Option<AttributeModifier>;
    /// `addPermanentModifier`；同一个 id 的换掉。
    fn add(&mut self, a: Attribute, m: AttributeModifier);
    fn remove(&mut self, a: Attribute, id: Identifier) -> bool;
}

impl Living for Player {
    fn has(&self, a: Attribute) -> bool {
        player_has(a)
    }
    fn value(&self, a: Attribute) -> f64 {
        self.attribute_value(a)
    }
    fn base(&self, a: Attribute) -> f64 {
        self.attribute_base_value(a)
    }
    fn set_base(&mut self, a: Attribute, v: Option<f64>) {
        self.set_attribute_base(a, v.filter(|v| *v != player_base(a)));
    }
    fn modifier(&self, a: Attribute, id: Identifier) -> Option<AttributeModifier> {
        self.vitals.attrs.modifier(a, id)
    }
    fn add(&mut self, a: Attribute, m: AttributeModifier) {
        self.add_attribute_modifier(a, m, true);
    }
    fn remove(&mut self, a: Attribute, id: Identifier) -> bool {
        self.remove_attribute_modifier(a, id)
    }
}

impl Living for Mob {
    fn has(&self, a: Attribute) -> bool {
        self.has_attribute(a)
    }
    fn value(&self, a: Attribute) -> f64 {
        self.attribute_value(a)
    }
    fn base(&self, a: Attribute) -> f64 {
        self.attribute_base_value(a)
    }
    fn set_base(&mut self, a: Attribute, v: Option<f64>) {
        self.set_attribute_base(a, None);
        if v.is_some_and(|v| v != self.attribute_base_value(a)) {
            self.set_attribute_base(a, v);
        }
    }
    fn modifier(&self, a: Attribute, id: Identifier) -> Option<AttributeModifier> {
        self.attrs()?.modifier(a, id)
    }
    fn add(&mut self, a: Attribute, m: AttributeModifier) {
        self.add_modifier(a, m, true);
    }
    fn remove(&mut self, a: Attribute, id: Identifier) -> bool {
        self.remove_modifier(a, id)
    }
}

/// 对着一个活物做一件事；不是活物、没有这个实体是 None。
pub(crate) fn with_living<R>(host: &mut dyn Host, id: EntityId, f: impl FnOnce(&mut dyn Living) -> R) -> Option<R> {
    match id {
        EntityId::Player(n) => host.body_mut(n).map(|p| f(p)),
        EntityId::Mob(n) => {
            let (mut f, mut out) = (Some(f), None);
            host.with_mobs(&mut |mobs, _| {
                if let Some(i) = mobs.find(n)
                    && let Some(f) = f.take()
                {
                    out = Some(f(&mut mobs.list[i]));
                }
            });
            out
        }
        _ => None,
    }
}

/// 改过的那些写成 `attributes`；一种也没改过是 None。临时的修饰符不写。
pub(crate) fn write(attrs: &Attrs, base: impl Fn(Attribute) -> f64) -> Option<Tag> {
    let one = |a: Attribute| {
        let mut c = Compound::from([("id".to_string(), Tag::String(a.id().into())), ("base".to_string(), Tag::Double(base(a)))]);
        let list: Vec<Tag> = attrs
            .permanent(a)
            .map(|m| {
                Tag::Compound(Compound::from([
                    ("id".to_string(), Tag::String(m.id.to_string())),
                    ("amount".to_string(), Tag::Double(m.amount)),
                    ("operation".to_string(), Tag::String(m.operation.name().into())),
                ]))
            })
            .collect();
        if !list.is_empty() {
            c.insert("modifiers".into(), Tag::List(list));
        }
        Tag::Compound(c)
    };
    let list: Vec<Tag> = attrs.changed().into_iter().map(one).collect();
    (!list.is_empty()).then_some(Tag::List(list))
}

/// 把 `attributes` 套到一个活物上（`AttributeMap.apply`）：写了的那些换基础值、加修饰符，没写的不动。
/// 不认识的、它没有的跳过；`base` 没写是 0。
pub(crate) fn apply(t: &Tag, to: &mut dyn Living) {
    let Tag::List(l) = t else { return };
    for c in l.iter().filter_map(Tag::as_compound) {
        let id = |c: &Compound| c.get("id").and_then(Tag::as_str).map(super::full_id);
        let Some(a) = id(c).and_then(|id| Attribute::from_id(&id)).filter(|a| to.has(*a)) else { continue };
        to.set_base(a, Some(c.get("base").and_then(Tag::as_f64).unwrap_or(0.0)));
        let Some(Tag::List(mods)) = c.get("modifiers") else { continue };
        for m in mods.iter().filter_map(Tag::as_compound) {
            let made = (id(m).and_then(|s| Identifier::parse(&s).ok()), m.get("amount").and_then(Tag::as_f64), m.get("operation").and_then(Tag::as_str).and_then(ModifierOperation::named));
            if let (Some(id), Some(amount), Some(operation)) = made {
                to.add(a, AttributeModifier { id, amount, operation });
            }
        }
    }
}
