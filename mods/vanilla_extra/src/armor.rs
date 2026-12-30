//! 六套盔甲。
//!
//! 照抄原版 26.3 net/minecraft/world/item/Items.java、equipment/ArmorMaterials.java、ArmorType.java 里这六套
//! 改动：附魔能力、修理材料、皮革染色没有（debt.md）。

use modapi::{ArmorProps, ItemProps, Rarity, Registrar};

/// `ArmorMaterial`：名字、耐久倍数、护甲值（脚、腿、胸、头）、韧性、穿上的声音。
pub struct Material {
    pub name: &'static str,
    pub durability: u16,
    pub defense: [f32; 4],
    pub toughness: f32,
    pub sound: &'static str,
}

pub const MATERIALS: [Material; 6] = [
    Material { name: "leather", durability: 5, defense: [1.0, 2.0, 3.0, 1.0], toughness: 0.0, sound: "item.armor.equip_leather" },
    Material { name: "copper", durability: 11, defense: [1.0, 3.0, 4.0, 2.0], toughness: 0.0, sound: "item.armor.equip_copper" },
    Material { name: "chainmail", durability: 15, defense: [1.0, 4.0, 5.0, 2.0], toughness: 0.0, sound: "item.armor.equip_chain" },
    Material { name: "iron", durability: 15, defense: [2.0, 5.0, 6.0, 2.0], toughness: 0.0, sound: "item.armor.equip_iron" },
    Material { name: "diamond", durability: 33, defense: [3.0, 6.0, 8.0, 3.0], toughness: 2.0, sound: "item.armor.equip_diamond" },
    Material { name: "golden", durability: 7, defense: [1.0, 3.0, 5.0, 2.0], toughness: 0.0, sound: "item.armor.equip_gold" },
];

/// `ArmorType`：物品名后半、盔甲格（0 脚、1 腿、2 胸、3 头）、耐久底数。
pub const PIECES: [(&str, usize, u16); 4] = [("helmet", 3, 11), ("chestplate", 2, 16), ("leggings", 1, 15), ("boots", 0, 13)];

pub fn register(r: &mut Registrar) {
    for m in &MATERIALS {
        for (piece, slot, base) in PIECES {
            let armor = ArmorProps { slot, defense: m.defense[slot], toughness: m.toughness, knockback_resistance: 0.0, equip_sound: Some(m.sound) };
            let mut p = ItemProps::of().armor(armor).durability(base * m.durability);
            if m.name == "chainmail" {
                p = p.rarity(Rarity::Uncommon);
            }
            let item = r.item(&format!("{}_{piece}", m.name), p);
            r.vanilla_tab_insert_before("combat", "minecraft:tnt", item);
        }
    }
}
