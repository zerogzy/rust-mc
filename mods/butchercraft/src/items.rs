//! 物品：方块的、肉和内脏、工具、衣服、肥皂、屠宰刀；创造栏那一页。

use modapi::player::Player;
use modapi::{
    ArmorProps, BlockCtx, BlockKey, Cmd, CreativeTab, DVec3, FinishUse, FoodProps, HoverText, InteractionResult, ItemBehaviour, ItemCtx, ItemProps, ItemUse, Kind, Level, Mob, MobDrops, Prio, Registrar, Slot, Stack, mob_flag as flag,
};
use std::cell::Cell;

use crate::effects::Fx;
use crate::table::{Dose, NS, TABLE, effect, own, roll};

/// 提示的深紫色（ChatFormatting.DARK_PURPLE）。
const PURPLE: u32 = 0xFFAA_00AA;

/// 吃完有几率上效果的。
struct Risky(&'static [Dose]);

impl ItemBehaviour for Risky {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        for (e, t, a, chance) in self.0 {
            if c.random_float() < *chance
                && let Some(e) = effect(e)
            {
                c.cmd(Cmd::Potion(e, *t, *a));
            }
        }
    }
}

/// 刀头：提示一行（ToolTipItem）。
struct Tip;

impl ItemBehaviour for Tip {
    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable("butchercraft.tooltip.grinder_tip", PURPLE);
    }
}

/// 肥皂（SoapItem）：冒一个泡，搓 32 刻，洗掉沾上的，磨 1 点。
struct Soap(Fx);

impl ItemBehaviour for Soap {
    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        c.puff("bubble_pop", u.player().pos + DVec3::new(0.5, 1.0, 0.5), DVec3::new(0.25, 0.5, 0.25), 1);
        u.start_consuming()
    }

    fn on_use_tick(&self, _: &Stack, p: &Player, lv: &mut Level, _: u32) {
        lv.puff("bubble_pop", p.pos + DVec3::Y, DVec3::new(0.5, 1.0, 0.5), 10);
        if p.water > 0.0 {
            lv.puff("bubble", p.pos + DVec3::Y, DVec3::new(0.5, 1.0, 0.5), 10);
        }
    }

    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        for e in self.0.soapable() {
            f.cmd(Cmd::RemoveEffect(e));
        }
        if !f.creative() {
            let left = f.stack().and_then(|s| s.wear(1));
            f.set_stack(left);
        }
        f.stack()
    }
}

/// 屠宰刀宰得了哪些（`butchercraft:butcher_knife_animals` 里这里有的）。
fn table(k: Kind) -> Option<&'static str> {
    match k {
        Kind::Cow => Some("butchercraft:butcher_knife/cow"),
        Kind::Sheep => Some("butchercraft:butcher_knife/sheep"),
        Kind::Pig => Some("butchercraft:butcher_knife/pig"),
        Kind::Chicken => Some("butchercraft:butcher_knife/chicken"),
        _ => None,
    }
}

const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

thread_local! {
    /// 正被屠宰刀宰的那只的编号，掉东西时认它。宰和掉东西在同一个线程里一口气做完；一个进程里可以有几局（测试、单人的客户端和服务端），不能共用一个。
    static MARK: Cell<u32> = const { Cell::new(0) };
}

/// 屠宰刀（ButcherKnifeItem）：能剪的先剪，再一刀宰了。
struct Knife;

impl ItemBehaviour for Knife {
    fn interact_living_entity(&self, c: &mut BlockCtx, _: &mut ItemUse, m: &mut Mob) -> InteractionResult {
        if table(m.kind).is_none() || !m.alive() {
            return InteractionResult::Pass;
        }
        if m.kind == Kind::Sheep && !m.baby() && !m.has(flag::SHEARED) {
            m.set(flag::SHEARED | flag::KEEP, true);
            c.sound_at(m.pos, "entity.sheep.shear", 1.0, 1.0);
            let n = 1 + c.random(3) as u8;
            if let Some(stack) = Stack::named(&format!("{}_wool", DYES[m.color as usize & 15]), n) {
                c.edits().lv.events.push(modapi::building::sim::level::Event::Throw { pos: m.pos + DVec3::Y, vel: DVec3::new(0.0, 0.2, 0.0), stack });
            }
        }
        c.sound_at(m.pos, "entity.player.attack.sweep", 1.0, 1.0);
        let id = m.id;
        c.cmd(Cmd::edit_mobs(move |cx| {
            if let Some(i) = cx.mobs.find(id) {
                MARK.set(id);
                cx.mobs.hurt(&*cx.edits, i, 99999.0, cx.id, None, 0.0);
                MARK.set(0);
            }
        }));
        InteractionResult::Success
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable("butchercraft.butcherknife.rightclick", PURPLE);
    }
}

/// 穿戴（ArmorItem）。
pub struct Wear {
    /// 3 头 2 胸 1 腿 0 脚。
    pub slot: usize,
    /// `tables/boxes.json` 里 `BcArmor.` 后面那段。
    pub model: &'static str,
    /// 贴图 `textures/models/armor/<这个>.png`。
    pub texture: String,
    /// 头套：身子那块也画。
    pub hood: bool,
}

/// 物品 `name` 是不是穿的。
pub fn wear(name: &str) -> Option<Wear> {
    let of = |slot, model, texture: &str, hood| Some(Wear { slot, model, texture: texture.into(), hood });
    match name {
        "mask" => of(3, "MaskModel", "wool_layer_1", false),
        "paper_hat" => of(3, "PaperHatModel", "paper_layer_1", false),
        "apron" => of(1, "ApronModel", "wool_layer_2", false),
        "gloves" => of(2, "GlovesModel", "wool_layer_1", false),
        "boots" => of(0, "BootsModel", "wool_layer_1", false),
        "pig_hood" => of(3, "PigHoodModel", "pig_hood_layer_1", true),
        "cow_hood" => of(3, "CowHoodModel", "cow_hood_layer_1", true),
        "sheep_hood" => of(3, "SheepHoodModel", "sheep_hood_layer_1", true),
        "goat_hood" => of(3, "GoatHoodModel", "goat_hood_layer_1", true),
        "chicken_mask" => of(3, "ChickenMaskModel", "chicken_mask_layer_1", true),
        _ => match name.split_once("_bunny_")? {
            (c, "ears") => of(3, "BunnyEarsModel", &format!("bunny_{c}_layer_1"), false),
            (c, "tail") => of(1, "BunnyTailModel", &format!("bunny_{c}_layer_2"), false),
            _ => None,
        },
    }
}

pub fn register(r: &mut Registrar, blocks: &[(&'static str, BlockKey)], fx: Fx) {
    let mut list = Vec::new();
    for it in &TABLE.items {
        let mut p = ItemProps::of();
        if let Some(n) = it.stack {
            p = p.stacks_to(n);
        }
        if let Some(d) = it.wear {
            p = p.durability(d);
        }
        // `KnifeItem`：SwordItem，自己给的 Tool 每个方块 1 点
        if matches!(it.name.as_str(), "butcher_knife" | "skinning_knife" | "bone_saw" | "gut_knife") {
            p = p.damage_per_block(1).damage_per_attack(1);
        }
        if let Some(l) = &it.left {
            p = p.craft_remainder(l);
        }
        if let Some((n, sat, always, secs)) = it.food {
            // 表里是饱和本身，原版的系数 = 饱和 / 营养 / 2
            let f = FoodProps::of(n, sat / n as f32 / 2.0);
            p = p.food(if always { f.always_edible() } else { f }).consume_seconds(secs);
        }
        if let Some(w) = wear(&it.name) {
            p = p.armor(ArmorProps { slot: w.slot, defense: 1.0, toughness: 0.0, knockback_resistance: 0.0, equip_sound: Some("item.armor.equip_leather") });
        }
        let name = it.name.as_str();
        let key = if let Some(b) = &it.block {
            let b = blocks.iter().find(|x| x.0 == b).unwrap_or_else(|| panic!("物品 {name} 的方块 {b} 不在表里")).1;
            r.block_item_named(name, b, p)
        } else if !it.effects.is_empty() {
            r.item_with(name, p, Risky(&it.effects))
        } else {
            match name {
                "soap" => r.item_with(name, p.food(FoodProps::of(0, 0.0).always_edible()).consume_seconds(1.6).no_use_animation(), Soap(fx)),
                "butcher_knife" => r.item_with(name, p, Knife),
                "extruder_tip" | "grinder_tip" => r.item_with(name, p, Tip),
                _ => r.item(name, p),
            }
        };
        list.push((name, key.item));
    }
    let icon = list.iter().find(|i| i.0 == TABLE.icon).map_or(list[0].1, |i| i.1);
    r.creative_tab("items", CreativeTab { title: "itemGroup.butchercraft.items".into(), icon, items: list.iter().map(|i| i.1).collect() });

    // 屠宰刀宰的：整张表换掉，缰绳、鞍照掉，小的什么都没有
    r.on::<MobDrops>(Prio::First, move |ev, ctx| {
        let m = &ev.mob.0;
        let Some(t) = table(ev.kind).filter(|_| MARK.get() == m.id && m.id != 0) else { return };
        let (leash, saddle) = (m.leash.is_some(), m.has(flag::SADDLE));
        ev.drops.retain(|s| leash && s.name() == "lead" || saddle && s.name() == "saddle");
        if !ev.baby {
            ev.drops.extend(roll(t, None, &mut || ctx.random() as f64));
        }
    });
}

/// 尸体（CarcassItem）。
pub fn is_carcass(s: &Stack) -> bool {
    own(s).is_some_and(|n| n.ends_with("_carcass"))
}

/// 自己的物品，`n` 个。
pub fn st(name: &str, n: u8) -> Slot {
    Stack::named(&format!("{NS}{name}"), n)
}
