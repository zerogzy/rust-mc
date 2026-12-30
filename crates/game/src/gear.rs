//! 身上穿的护甲每刻算一遍数值，换了出声（openspec 变更 game-tick D5）。
//! 数值在 sim/src/armor.rs，伤害在 sim/src/vitals.rs。

use crate::inventory::Inventory;
use crate::wear::fits_armor;
use sim::armor::armor;
use sim::item::Slot;

/// 身上护甲加起来（只算盔甲格里的：护甲的属性修饰符只对自己那个盔甲格生效）。
/// 原版属性的上下限：护甲 0..30、韧性 0..20、击退抗性 0..1。
pub fn guard(inv: &Inventory) -> sim::vitals::Guard {
    let mut g = sim::vitals::Guard::default();
    for (k, s) in inv.armor.iter().enumerate() {
        let Some(id) = s.clone().map(|s| s.id) else { continue };
        if let Some(a) = armor(id).filter(|a| a.slot == k) {
            g.armor += a.defense;
            g.toughness += a.toughness;
            g.knockback += a.knockback_resistance;
        }
    }
    g.armor = g.armor.clamp(0.0, 30.0);
    g.toughness = g.toughness.clamp(0.0, 20.0);
    g.knockback = g.knockback.clamp(0.0, 1.0);
    g.lower = inv.armor[..2].iter().filter(|s| s.is_some()).count() as u8;
    g
}

/// 盔甲格上一刻穿着什么、进世界几刻了。
#[derive(Default)]
pub struct Gear {
    last: [Slot; 4],
    ticks: u32,
}

/// 盔甲格换了东西：(哪一格, 原来的, 现在的, 进世界第几刻)。
pub type Change = (usize, Slot, Slot, u32);

impl Gear {
    /// 每刻：算护甲和手里的武器、换了护甲出声。返回哪几格换了。
    pub fn tick(&mut self, p: &mut sim::player::Player, inv: &Inventory) -> Vec<Change> {
        p.vitals.guard = guard(inv);
        p.vitals.weapon = crate::access::weapon(inv.selected_stack().map_or("", |s| s.name()));
        self.ticks += 1;
        let mut changes = Vec::new();
        for k in 0..4 {
            let now = inv.armor[k].clone();
            let was = std::mem::replace(&mut self.last[k], now.clone());
            if now.clone().map(|s| s.id) == was.clone().map(|s| s.id) {
                continue;
            }
            changes.push((k, was, now.clone(), self.ticks));
            // 进世界 20 刻以后，换了另一种东西才响；原版 Equipable 的声音只在穿上时响
            if self.ticks <= 20 {
                continue;
            }
            let Some(id) = now.map(|s| s.id).filter(|&id| fits_armor(k, id)) else { continue };
            // 彩灯串不是护甲，也响皮革的
            if let Some(name) = armor(id).map_or(Some("item.armor.equip_leather"), |a| a.equip_sound) {
                p.sound(name, 1.0, 1.0, 0.0);
            }
        }
        changes
    }
}
