//! 身上穿的护甲每刻算一遍数值，换了出声（openspec 变更 game-tick D5；原来在 `client` 的 `warborn::State::tick`）。
//! 数值和物品表在 world/src/warborn.rs，伤害在 sim/src/vitals.rs。

use crate::inventory::Inventory;
use crate::wear::{fits_armor, piece, straw_hat};
use world::BlockId;
use world::warborn::{Attr, MATS};

/// 身上护甲加起来（只算盔甲格里的：护甲的属性修饰符只对自己那个盔甲格生效，饰品栏里的不算）。
/// 原版属性的上下限：护甲 0..30、韧性 0..20、击退抗性 0..1；WarBorn 的防弹 0..1、防护等级 0..6、爆炸倍率 0..2。
pub fn guard(inv: &Inventory) -> sim::vitals::Guard {
    let mut g = sim::vitals::Guard::default();
    let (mut bullet, mut class, mut blast) = (0.0, 0.0, 0.0);
    for (k, s) in inv.armor.iter().enumerate() {
        let Some(p) = s.and_then(|s| piece(s.id)).filter(|p| p.slot == k) else { continue };
        let m = &MATS[p.mat];
        g.armor += p.defense() as f32;
        g.toughness += m.toughness;
        g.knockback += m.knockback;
        bullet += p.attr(Attr::Bullet);
        class += p.attr(Attr::Class);
        blast += p.attr(Attr::Blast);
    }
    if inv.armor[3].is_some_and(|s| straw_hat(s.id).is_some()) {
        g.armor += 3.0;
    }
    // 屠宰工艺的衣服：BCArmorMaterial 每件护甲 1、韧性 0
    for (k, s) in inv.armor.iter().enumerate() {
        if s.is_some_and(|s| sim::food::bc::armor(s.id).is_some_and(|a| a.0 == k)) {
            g.armor += 1.0;
        }
    }
    g.armor = g.armor.clamp(0.0, 30.0);
    g.toughness = g.toughness.clamp(0.0, 20.0);
    g.knockback = g.knockback.clamp(0.0, 1.0);
    g.bullet = bullet.clamp(0.0, 1.0);
    g.class = class.clamp(0.0, 6.0) as u8;
    // blastResistance 存的是 −防爆率，ADD_MULTIPLIED_BASE：1 × (1 + Σ)
    g.blast = (1.0 - blast).clamp(0.0, 2.0);
    g.lower = inv.armor[..2].iter().filter(|s| s.is_some()).count() as u8;
    g
}

/// 盔甲格上一刻穿着什么、进世界几刻了。
#[derive(Default)]
pub struct Gear {
    last: [Option<BlockId>; 4],
    ticks: u32,
}

impl Gear {
    /// 每刻：算护甲和手里的武器、换了护甲出声。
    pub fn tick(&mut self, p: &mut sim::player::Player, inv: &Inventory) {
        p.vitals.guard = guard(inv);
        p.vitals.weapon = crate::access::weapon(inv.selected_stack().map_or("", |s| s.name()));
        self.ticks += 1;
        for k in 0..4 {
            let now = inv.armor[k].map(|s| s.id);
            let was = std::mem::replace(&mut self.last[k], now);
            // WarbornSoundHandler：进世界 20 刻以后，换了另一种东西才响；原版 Equipable 的声音只在穿上时响
            if now == was || self.ticks <= 20 {
                continue;
            }
            let head = k == 3;
            if was.and_then(piece).is_some() {
                p.sound(if head { "warborn.armor.helmet_unequip" } else { "warborn.armor.body_unequip" }, 1.0, 1.0, 0.0);
            }
            if let Some(n) = now.filter(|&id| fits_armor(k, id)) {
                let Some(pc) = piece(n) else {
                    // 草帽、屠宰工艺的衣服：原版 ArmorItem 穿上的声音（农夫材质 / BCArmorMaterial = 皮革）
                    p.sound("item.armor.equip_leather", 1.0, 1.0, 0.0);
                    continue;
                };
                p.sound(MATS[pc.mat].sound, 1.0, 1.0, 0.0);
                p.sound(if head { "warborn.armor.helmet_equip" } else { "warborn.armor.body_equip" }, 1.0, 1.0, 0.0);
            }
        }
    }
}
