//! 身上穿的护甲每刻算一遍数值，换了出声（openspec 变更 game-tick D5）。
//! 数值在 sim/src/armor.rs，伤害在 sim/src/vitals.rs。

use crate::inventory::Inventory;
use crate::wear::fits_armor;
use sim::armor::armor;
use sim::attribute::Attribute;
use sim::enchantment::Enchantments;
use sim::enchantment_helper::attributes;
use sim::item::{Slot, Stack};
use sim::player::Player;
use std::sync::Arc;
use world::Identifier;

/// 身上护甲加起来，见 [`sim::armor::guard`]。
pub fn guard(inv: &Inventory) -> sim::vitals::Guard {
    sim::armor::guard(&inv.armor)
}

/// 挨打掉的耐久写回手里、身上的东西。
pub fn settle(p: &mut Player, inv: &mut Inventory) {
    p.vitals.worn.settle(&mut inv.items[inv.selected], &mut inv.offhand, &mut inv.armor);
}

/// 盔甲格上一刻穿着什么、进世界几刻了。
#[derive(Default)]
pub struct Gear {
    last: [Slot; 4],
    /// 副手上一刻拿着什么。
    last_off: Slot,
    ticks: u32,
    /// 附魔加在身上的属性修饰符。
    added: Vec<(Attribute, Identifier)>,
    /// 踩着方块的附魔。
    pub(crate) ground: sim::enchantment_ground::Ground,
}

/// 盔甲格换了东西：(哪一格, 原来的, 现在的, 进世界第几刻)。
pub type Change = (usize, Slot, Slot, u32);

impl Gear {
    /// 装备上的物品自己写的属性、起作用的附魔和它们给的属性（`ItemStack.forEachModifier`）。东西没换时什么都不做。
    fn modifiers(&mut self, p: &mut sim::player::Player, inv: &Inventory, all: &Arc<Enchantments>) {
        let [feet, legs, chest, head] = inv.armor.clone();
        let gear = [inv.selected_stack(), inv.offhand.clone(), feet, legs, chest, head];
        let (mut old, mut new) = p.vitals.worn.swap_items(&gear);
        if p.vitals.worn.update(gear, all) {
            let list = attributes(&p.vitals.worn.list);
            old.append(&mut self.added);
            self.added = list.iter().map(|(a, m)| (*a, m.id)).collect();
            new.extend(list);
        }
        p.swap_attribute_modifiers(&old, &new);
    }

    /// 每刻：算护甲和手里的武器、换了护甲出声。返回哪几格换了。
    pub fn tick(&mut self, p: &mut sim::player::Player, inv: &Inventory, all: &Arc<Enchantments>) -> Vec<Change> {
        p.vitals.guard = guard(inv);
        p.vitals.weapon = sim::item_modifiers::weapon(inv.items[inv.selected].as_ref());
        self.modifiers(p, inv, all);
        self.ticks += 1;
        let mut changes = Vec::new();
        for k in 0..4 {
            let now = &inv.armor[k];
            if now == &self.last[k] {
                continue;
            }
            let was = std::mem::replace(&mut self.last[k], now.clone());
            if now.as_ref().map(|s| s.id) == was.as_ref().map(|s| s.id) {
                continue;
            }
            changes.push((k, was, now.clone(), self.ticks));
            // 进世界 20 刻以后，换了另一种东西才响；原版 Equipable 的声音只在穿上时响
            if self.ticks <= 20 {
                continue;
            }
            let Some(id) = now.as_ref().map(|s| s.id).filter(|&id| fits_armor(k, id)) else { continue };
            // 彩灯串不是护甲，也响皮革的
            if let Some(name) = armor(id).map_or(Some("item.armor.equip_leather"), |a| a.equip_sound) {
                p.sound(name, 1.0, 1.0, 0.0);
            }
        }
        // LivingEntity.onEquipItem：副手换上 `equippable` 说是副手的（盾牌）也响。掉耐久不算换
        if inv.offhand == self.last_off {
            return changes;
        }
        let was = std::mem::replace(&mut self.last_off, inv.offhand.clone());
        let same = |a: &Stack, b: Stack| a.same(&Stack { damage: a.damage, ..b });
        if self.ticks > 20 && inv.offhand.as_ref().is_some_and(|s| was.is_none_or(|o| !same(s, o)) && sim::armor::equip_slot(s).is_some_and(|k| k == "offhand")) {
            p.sound("item.armor.equip_generic", 1.0, 1.0, 0.0);
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// vanilla-extra-shields / 盾牌物品：换到副手上响一声，掉耐久、进世界时手里就有的不响。
    #[test]
    fn a_new_offhand_piece_is_heard() {
        let mut held = Stack::named("diamond_pickaxe", 1).unwrap();
        held.set_comps(sim::components::load(r#"{"minecraft:equippable":{"slot":"offhand","swappable":false}}"#));
        let (mut g, mut inv, mut p) = (Gear::default(), Inventory::default(), sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival));
        let mut heard = |inv: &Inventory, n: u32| {
            p.sounds.clear();
            (0..n).for_each(|_| drop(g.tick(&mut p, inv, &Default::default())));
            p.sounds.iter().map(|s| s.0.clone()).collect::<Vec<_>>()
        };
        inv.offhand = Some(held.clone());
        assert!(heard(&inv, 21).is_empty(), "进世界时就拿着");
        inv.offhand = Some(Stack { damage: 5, ..held.clone() });
        assert!(heard(&inv, 1).is_empty(), "掉耐久");
        inv.offhand = None;
        assert!(heard(&inv, 1).is_empty(), "拿走");
        inv.offhand = Stack::named("stick", 1);
        assert!(heard(&inv, 1).is_empty(), "不是副手的装备");
        inv.offhand = Some(held);
        assert_eq!(heard(&inv, 1), ["item.armor.equip_generic"]);
        assert!(heard(&inv, 3).is_empty(), "只响一声");
    }
}
