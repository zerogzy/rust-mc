//! 走引擎自带动物行为（`EntityClass::wild`）的两种测试生物，数值照 Better Animals Plus 的野狼、野猪：
//! 要"会主动打人的""挨打成群还手的"动物时用，免得依赖那个模组。

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityTypeBuilder, Hostile, MobCategory, Registrar, Spec, Wild};

fn put(r: &mut Registrar, name: &str, hp: f64, damage: f64, speed: f64, spec: Spec) {
    let class = EntityClass::animal().should_drop_loot(false).wild(Wild { spec, prey: &[], loot: None });
    let key = r.entity_type(name, EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.9, 0.9));
    r.entity_attributes(key, AttributeSupplier::animal().add(Attribute::MaxHealth, hp).add(Attribute::MovementSpeed, speed).add(Attribute::AttackDamage, damage));
}

/// `<模组 id>:wolf`：人离它 12 格以内就打。
pub fn wolf(r: &mut Registrar) {
    put(r, "wolf", 10.0, 5.0, 0.3, Spec { parent: 1.1, chase: 1.1, hostile: Hostile::Near, pack: true, leaps: true, ..Spec::WILD });
}

/// `<模组 id>:boar`：不招惹不打人，挨了打就还手。
pub fn boar(r: &mut Registrar) {
    put(r, "boar", 12.0, 3.5, 0.38, Spec { stroll: 0.6, parent: 0.8, chase: 0.85, pack: true, knock: 0.8, ..Spec::WILD });
}
