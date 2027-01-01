//! 六套盔甲和海龟壳。
//!
//! 照抄原版 26.3 net/minecraft/world/item/Items.java、equipment/ArmorMaterials.java、ArmorType.java 里这六套
//! 改动：附魔能力、修理材料、皮革染色没有（debt.md）。

use modapi::{ArmorProps, Cmd, Ctx, DVec3, Effect, ItemKey, ItemProps, MobEffectInstance, PlayerTick, Prio, Rarity, Registrar};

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

/// 只有头盔。
pub const TURTLE: Material = Material { name: "turtle", durability: 25, defense: [2.0, 5.0, 6.0, 2.0], toughness: 0.0, sound: "item.armor.equip_turtle" };

/// `ArmorType`：物品名后半、盔甲格（0 脚、1 腿、2 胸、3 头）、耐久底数。
pub const PIECES: [(&str, usize, u16); 4] = [("helmet", 3, 11), ("chestplate", 2, 16), ("leggings", 1, 15), ("boots", 0, 13)];

fn props(m: &Material, (_, slot, base): (&str, usize, u16)) -> ItemProps {
    let armor = ArmorProps { slot, defense: m.defense[slot], toughness: m.toughness, knockback_resistance: 0.0, equip_sound: Some(m.sound) };
    ItemProps::of().armor(armor).durability(base * m.durability)
}

/// 眼睛现在在不在水里（`isEyeInFluid`）：`Player::eye_water` 在 `PlayerTick` 之后才算，还是上一刻的。
fn eye_in_water(p: &modapi::player::Player, ctx: &Ctx) -> bool {
    let eye = p.pos + DVec3::Y * f64::from(p.eye_height_target());
    let at = eye.floor().as_ivec3();
    let get = |p| ctx.block(p);
    modapi::combat::fluid_of(get(at)).is_some_and(|f| f.water()) && eye.y <= f64::from(at.y) + f64::from(modapi::combat::fluid_height(&get, at))
}

/// 返回海龟壳。
pub fn register(r: &mut Registrar) -> ItemKey {
    for m in &MATERIALS {
        for kind in PIECES {
            let piece = kind.0;
            let mut p = props(m, kind);
            if m.name == "chainmail" {
                p = p.rarity(Rarity::Uncommon);
            }
            let item = r.item(&format!("{}_{piece}", m.name), p);
            r.vanilla_tab_insert_before("combat", "minecraft:tnt", item);
        }
    }
    let turtle = r.item("turtle_helmet", props(&TURTLE, PIECES[0]));
    r.combat_tab_accept(turtle);
    // Player.turtleHelmetTick：给 200 刻。原版在效果倒数之后给，PlayerTick 在倒数之前，多给 1 刻
    r.on::<PlayerTick>(Prio::Normal, |ev, ctx| {
        if ev.actor.armor[3].clone().is_some_and(|s| s.name() == "turtle_helmet") && !eye_in_water(ev.actor.player, ctx) {
            ctx.cmd(Cmd::AddEffect(MobEffectInstance::new(Effect::WaterBreathing, 201, 0).visible(false).show_icon(true)));
        }
    });
    turtle
}
