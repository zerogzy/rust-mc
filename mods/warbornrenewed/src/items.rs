//! 物品：登记、饰品格、提示文字，防爆和穿脱的声音。

use crate::table::{Attr, BINOCULAR, MATS, PIECES, Piece, REB};
use crate::{is_reb, piece, short};
use modapi::{ArmorProps, BlockId, Cmd, CreativeTab, EquipmentChange, GRAY, HoverArg, HoverText, Identifier, ItemBehaviour, ItemProps, LivingDamagePre, Prio, Rarity, Registrar, Slot, Stack};

const GOLD: u32 = 0xFFFF_AA00;
const AQUA: u32 = 0xFF55_FFFF;
const GREEN: u32 = 0xFF55_FF55;
const DARK_AQUA: u32 = 0xFF00_AAAA;

pub fn register(r: &mut Registrar) {
    let mut tab = Vec::new();
    for p in PIECES {
        let m = &MATS[p.mat];
        let armor = ArmorProps { slot: p.slot, defense: p.defense() as f32, toughness: m.toughness, knockback_resistance: m.knockback, equip_sound: Some(m.sound) };
        let rarity = [Rarity::Common, Rarity::Uncommon, Rarity::Rare, Rarity::Epic][p.rarity as usize];
        tab.push(r.item_with(p.name, ItemProps::of().armor(armor).rarity(rarity), Armor(p)).item);
    }
    tab.push(r.item(BINOCULAR, ItemProps::of().spyglass()).item);
    tab.extend(REB.map(|n| r.item_with(n, ItemProps::of().stacks_to(1), Reb).item));
    r.creative_tab("armor", CreativeTab { title: "itemGroup.warbornrenewed.armor".into(), icon: tab[0], items: tab });

    // data/curios/tags/item/*.json
    r.slot_items("curios:back", is_reb);
    for (slot, fits) in SLOTS {
        r.slot_items(slot, move |id| short(id).is_some_and(fits));
    }

    // blastResistance 存的是 −防爆率，ADD_MULTIPLIED_BASE：1 × (1 + Σ)；只算盔甲格里的
    r.on::<LivingDamagePre>(Prio::Normal, |ev, _| {
        let Some(who) = ev.entity.player().filter(|_| ev.source.is_explosion()) else { return };
        let less: f32 = who.armor.iter().enumerate().filter_map(|(k, s)| Some(worn_in(k, s.as_ref()?.id)?.attr(Attr::Blast))).sum();
        ev.new_damage *= (1.0 - less).clamp(0.0, 2.0);
    });

    // WarbornSoundHandler：进世界 20 刻以后，换了另一种东西才响
    r.on::<EquipmentChange>(Prio::Normal, |ev, ctx| {
        if ev.age <= 20 {
            return;
        }
        let part = if ev.slot == 3 { "helmet" } else { "body" };
        let mine = |s: Slot| s.is_some_and(|s| worn_in(ev.slot, s.id).is_some());
        for (on, what) in [(mine(ev.from.clone()), "unequip"), (mine(ev.to.clone()), "equip")] {
            if on {
                let name = Identifier::parse(&format!("{}:armor.{part}_{what}", crate::ID)).expect("写死的声音名");
                ctx.cmd(Cmd::PlaySound { name, pos: ev.actor.player.pos, volume: 1.0, pitch: 1.0 });
            }
        }
    });
}

const SLOTS: [(&str, fn(&str) -> bool); 5] = [
    ("curios:arms", |n| n == "arm_bandage"),
    ("curios:legs", |n| n == "leg_bandage"),
    ("curios:ghillie_hood", |n| n.starts_with("ghillie_helmet_")),
    ("curios:ghillie_top", |n| n.starts_with("ghillie_body_")),
    ("curios:ghillie_pants", |n| n.starts_with("ghillie_legs_")),
];

/// 穿在第 `k` 格才算数的护甲。
fn worn_in(k: usize, id: BlockId) -> Option<&'static Piece> {
    piece(id).filter(|p| p.slot == k)
}

/// 翻译了再套上颜色的参数。
fn tinted(before: &str, key: &str, after: &str) -> HoverArg {
    HoverArg::Key { before: before.into(), key: key.into(), after: after.into() }
}

/// WarbornArmorItem.appendHoverText。
struct Armor(&'static Piece);

impl ItemBehaviour for Armor {
    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        let p = self.0;
        t.literal("", GRAY);
        t.translatable_with("tooltip.warbornrenewed.material", vec![tinted("§6", &format!("material.warbornrenewed.{}", MATS[p.mat].name), "§7")], GRAY);
        if !p.attrs.is_empty() {
            t.literal("", GRAY);
            t.translatable("tooltip.warbornrenewed.attributes", AQUA);
        }
        for &(a, v) in p.attrs {
            // ArmorAttributeSpec：防爆存的是 −值（ADD_MULTIPLIED_BASE）
            let v = if a == Attr::Blast { -v } else { v } as f64;
            if a == Attr::Class {
                t.translatable_with("  %s", vec![HoverArg::Nested("tooltip.warbornrenewed.protection_class".into(), format!("§6{}§7", v as i32))], GRAY);
                continue;
            }
            let name = match a {
                Attr::Bullet => "bullet_resistance",
                Attr::Blast => "blast_damage_multiplier",
                _ => "armor_movement_speed",
            };
            let val = format!(": {}{:+.0}%", if v > 0.0 { "§a" } else { "§c" }, v * 100.0);
            t.translatable_with("  %s", vec![tinted("", &format!("attribute.warbornrenewed.{name}"), &val)], GRAY);
        }
        if p.vision > 0 {
            t.literal("", GRAY);
            t.translatable("tooltip.warbornrenewed.vision_capabilities", GOLD);
            t.translatable_with("  \u{25ba} %s", vec![tinted("", "tooltip.warbornrenewed.vision.nvg", "")], GREEN);
            let state = if s.tag & 1 != 0 { tinted("§a", "tooltip.warbornrenewed.nvg.down", "") } else { tinted("§c", "tooltip.warbornrenewed.nvg.up", "") };
            t.translatable_with("tooltip.warbornrenewed.nvg.status", vec![state], GRAY);
        }
    }
}

/// RebBackpackItem.appendHoverText。
struct Reb;

impl ItemBehaviour for Reb {
    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        let state = if s.tag & 1 != 0 { tinted("§a", "tooltip.warbornrenewed.reb.enabled", "") } else { tinted("§c", "tooltip.warbornrenewed.reb.disabled", "") };
        t.translatable_with("tooltip.warbornrenewed.reb.status", vec![state], GRAY);
        t.translatable_args("tooltip.warbornrenewed.reb.radius", &["30"], DARK_AQUA);
    }
}
