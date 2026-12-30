//! 药水：46 种药水、底层没有的六种效果、药水瓶和药箭这几样物品（openspec 变更 vanilla-extra-potions）。
//!
//! 照抄原版 26.3 net/minecraft/world/item/alchemy/Potions.java、net/minecraft/world/effect/{MobEffects,HealOrHarmMobEffect}.java、
//! net/minecraft/world/item/{PotionItem,SplashPotionItem,LingeringPotionItem,TippedArrowItem,Items}.java
//! 改动：喷溅、滞留的还扔不出去，药箭射不出药效，蓄风、编织、渗浆、寄生死的时候、挨打的时候做的事还没有（变更的 debt.md，后面几个变更做）。

use modapi::{
    BlockCtx, Cmd, Effect, EffectCtx, FoodProps, Hit, HoverText, InteractionResult, ItemBehaviour, ItemCtx, ItemKey, ItemProps, ItemUse, MobEffect, MobEffectCategory, MobEffectInstance,
    MobEffectProps, PotionContents, Registrar, Stack, alchemy,
};

// ---------------- 效果 ----------------

/// `HealOrHarmMobEffect`；`harm` 是伤害。
struct HealOrHarm {
    harm: bool,
}

impl MobEffect for HealOrHarm {
    fn is_instantaneous(&self) -> bool {
        true
    }

    /// 加到身上的每刻作用一次；加血的量最低是 0，和当场作用的不一样。
    fn apply_effect_tick(&self, c: &mut EffectCtx, amplifier: u8) -> bool {
        // Java 的移位只看低 5 位；伤害是负的当 0（LivingEntity.hurtServer）
        let amount = |base: i32| base.wrapping_shl(amplifier as u32).max(0) as f32;
        if self.harm == c.inverted_heal_and_harm() { c.heal(amount(4)) } else { c.hurt(amount(6)) }
        true
    }

    fn apply_instantaneous_effect(&self, c: &mut EffectCtx, amplifier: u8, scale: f64) {
        let amount = |base: i32| (scale * base.wrapping_shl(amplifier as u32) as f64 + 0.5) as i32 as f32;
        if self.harm == c.inverted_heal_and_harm() {
            // 等级大到移位溢出成负的，原版照样「加」
            c.heal(amount(4));
        } else {
            c.hurt(amount(6).max(0.0));
        }
    }
}

/// 只有名字和颜色的效果。
struct Plain;

impl MobEffect for Plain {}

struct Effects {
    health: Effect,
    damage: Effect,
    wind_charged: Effect,
    weaving: Effect,
    oozing: Effect,
    infested: Effect,
}

fn effects(r: &mut Registrar) -> Effects {
    use MobEffectCategory::{Beneficial, Harmful};
    Effects {
        health: r.mob_effect("instant_health", MobEffectProps::of(Beneficial, 16262179), HealOrHarm { harm: false }),
        damage: r.mob_effect("instant_damage", MobEffectProps::of(Harmful, 11101546), HealOrHarm { harm: true }),
        wind_charged: r.mob_effect("wind_charged", MobEffectProps::of(Harmful, 12438015), Plain),
        weaving: r.mob_effect("weaving", MobEffectProps::of(Harmful, 7891290), Plain),
        oozing: r.mob_effect("oozing", MobEffectProps::of(Harmful, 10092451), Plain),
        infested: r.mob_effect("infested", MobEffectProps::of(Harmful, 9214860), Plain),
    }
}

// ---------------- 药水 ----------------

/// `Potions`，次序照原版（创造模式物品栏照它排）。
fn potions(r: &mut Registrar, x: &Effects) {
    use Effect::*;
    // (id, 翻译键的后半, [(效果, 刻数, 等级)])
    type Row = (&'static str, &'static str, Vec<(Effect, i32, u8)>);
    let table: Vec<Row> = vec![
        ("water", "water", vec![]),
        ("mundane", "mundane", vec![]),
        ("thick", "thick", vec![]),
        ("awkward", "awkward", vec![]),
        ("night_vision", "night_vision", vec![(NightVision, 3600, 0)]),
        ("long_night_vision", "night_vision", vec![(NightVision, 9600, 0)]),
        ("invisibility", "invisibility", vec![(Invisibility, 3600, 0)]),
        ("long_invisibility", "invisibility", vec![(Invisibility, 9600, 0)]),
        ("leaping", "leaping", vec![(JumpBoost, 3600, 0)]),
        ("long_leaping", "leaping", vec![(JumpBoost, 9600, 0)]),
        ("strong_leaping", "leaping", vec![(JumpBoost, 1800, 1)]),
        ("fire_resistance", "fire_resistance", vec![(FireResistance, 3600, 0)]),
        ("long_fire_resistance", "fire_resistance", vec![(FireResistance, 9600, 0)]),
        ("swiftness", "swiftness", vec![(Speed, 3600, 0)]),
        ("long_swiftness", "swiftness", vec![(Speed, 9600, 0)]),
        ("strong_swiftness", "swiftness", vec![(Speed, 1800, 1)]),
        ("slowness", "slowness", vec![(Slowness, 1800, 0)]),
        ("long_slowness", "slowness", vec![(Slowness, 4800, 0)]),
        ("strong_slowness", "slowness", vec![(Slowness, 400, 3)]),
        ("turtle_master", "turtle_master", vec![(Slowness, 400, 3), (Resistance, 400, 2)]),
        ("long_turtle_master", "turtle_master", vec![(Slowness, 800, 3), (Resistance, 800, 2)]),
        ("strong_turtle_master", "turtle_master", vec![(Slowness, 400, 5), (Resistance, 400, 3)]),
        ("water_breathing", "water_breathing", vec![(WaterBreathing, 3600, 0)]),
        ("long_water_breathing", "water_breathing", vec![(WaterBreathing, 9600, 0)]),
        ("healing", "healing", vec![(x.health, 1, 0)]),
        ("strong_healing", "healing", vec![(x.health, 1, 1)]),
        ("harming", "harming", vec![(x.damage, 1, 0)]),
        ("strong_harming", "harming", vec![(x.damage, 1, 1)]),
        ("poison", "poison", vec![(Poison, 900, 0)]),
        ("long_poison", "poison", vec![(Poison, 1800, 0)]),
        ("strong_poison", "poison", vec![(Poison, 432, 1)]),
        ("regeneration", "regeneration", vec![(Regeneration, 900, 0)]),
        ("long_regeneration", "regeneration", vec![(Regeneration, 1800, 0)]),
        ("strong_regeneration", "regeneration", vec![(Regeneration, 450, 1)]),
        ("strength", "strength", vec![(Strength, 3600, 0)]),
        ("long_strength", "strength", vec![(Strength, 9600, 0)]),
        ("strong_strength", "strength", vec![(Strength, 1800, 1)]),
        ("weakness", "weakness", vec![(Weakness, 1800, 0)]),
        ("long_weakness", "weakness", vec![(Weakness, 4800, 0)]),
        ("luck", "luck", vec![(Luck, 6000, 0)]),
        ("slow_falling", "slow_falling", vec![(SlowFalling, 1800, 0)]),
        ("long_slow_falling", "slow_falling", vec![(SlowFalling, 4800, 0)]),
        ("wind_charged", "wind_charged", vec![(x.wind_charged, 3600, 0)]),
        ("weaving", "weaving", vec![(x.weaving, 3600, 0)]),
        ("oozing", "oozing", vec![(x.oozing, 3600, 0)]),
        ("infested", "infested", vec![(x.infested, 3600, 0)]),
    ];
    for (id, name, list) in table {
        let list: Vec<_> = list.into_iter().map(|(e, ticks, level)| MobEffectInstance::new(e, ticks, level)).collect();
        r.potion(id, name, &list);
    }
}

// ---------------- 物品 ----------------

/// 四种物品共用的：名字、提示、创造模式物品栏里每种药水一个。
struct Holder {
    /// 名字的前半（`descriptionId` 加 `.effect.`）。
    prefix: &'static str,
    /// 能喝的那一种。
    drink: bool,
}

impl ItemBehaviour for Holder {
    fn name(&self, s: &Stack) -> Option<String> {
        PotionContents::of(s).map(|c| c.name_key(self.prefix))
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        if let Some(c) = PotionContents::of(s) {
            c.tooltip(alchemy::duration_scale(s), t);
        }
    }

    fn creative_stacks(&self, item: modapi::BlockId) -> Option<Vec<Stack>> {
        Some(alchemy::all().map(|p| p.stack(item, 1)).collect())
    }

    /// 喷溅、滞留的和药箭对空右键什么都不做。
    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        if self.drink { u.start_consuming() } else { InteractionResult::Pass }
    }

    /// `PotionItem.useOn`：水瓶把土浇成泥巴。喷溅、滞留的也是 `PotionItem`，一样能浇。
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let water = self.prefix != ARROW && u.stack().is_some_and(|s| PotionContents::of(&s).is_some_and(|c| c.is("minecraft:water")));
        if !water || hit.face == DOWN || !modapi::reg().tag(c.get(hit.pos), "minecraft:convertible_to_mud") {
            return InteractionResult::Pass;
        }
        let Some(mud) = modapi::reg().default_of("mud") else { return InteractionResult::Pass };
        c.edits().lv.sound(hit.pos, "entity.generic.splash", 1.0, 1.0);
        // createFilledResult：改过最大堆叠数的一叠只用掉一个，玻璃瓶另给
        match u.stack().filter(|s| s.count > 1 && !u.creative()) {
            Some(_) => {
                u.consume(1);
                for item in Stack::named("glass_bottle", 1) {
                    u.cmd(Cmd::InventoryAdd { item, count: 1, or_else: vec![Cmd::SpawnAtPlayer { item, count: 1, dy: 1.05 }] });
                }
            }
            None => u.transform_to(Stack::named("glass_bottle", 1)),
        }
        for _ in 0..5 {
            let (x, z) = (c.random_float() as f64, c.random_float() as f64);
            c.puff("splash", hit.pos.as_dvec3() + glam::DVec3::new(x, 1.0, z), glam::DVec3::ZERO, 1);
        }
        c.edits().lv.sound(hit.pos, "item.bottle.empty", 1.0, 1.0);
        c.set(hit.pos, mud);
        InteractionResult::Success
    }

    /// `PotionContents.onConsume`。
    fn finish_using_item(&self, c: &mut ItemCtx) {
        let Some(contents) = PotionContents::of(c.stack()) else { return };
        let scale = alchemy::duration_scale(c.stack());
        let list: Vec<_> = contents.consumed(scale).collect();
        list.into_iter().for_each(|x| c.cmd(x));
    }
}

const ARROW: &str = "item.minecraft.tipped_arrow.effect.";

/// 点到底面（方向编号 E W UP DOWN S N）。
const DOWN: usize = 3;

/// 登记好的四种物品。
#[derive(Clone, Copy)]
pub struct Items {
    pub potion: ItemKey,
    pub splash_potion: ItemKey,
    pub lingering_potion: ItemKey,
    pub tipped_arrow: ItemKey,
}

impl Items {
    pub fn named(&self) -> [(&'static str, ItemKey); 4] {
        [("potion", self.potion), ("splash_potion", self.splash_potion), ("lingering_potion", self.lingering_potion), ("tipped_arrow", self.tipped_arrow)]
    }
}

pub fn register(r: &mut Registrar) -> Items {
    let x = effects(r);
    potions(r, &x);
    // Consumables.DEFAULT_DRINK（1.6 秒，不饿也能喝）、usingConvertsTo(GLASS_BOTTLE)
    let sip = ItemProps::of().stacks_to(1).food(FoodProps::of(0, 0.0).always_edible()).drink().using_converts_to("minecraft:glass_bottle");
    // 滞留药水、药箭的时长折扣（1/4、1/8）是物品的默认组件，在 vanilla_components.txt 里
    let potion = r.item_with("potion", sip, Holder { prefix: "item.minecraft.potion.effect.", drink: true });
    let bottle = |r: &mut Registrar, name, prefix| r.item_with(name, ItemProps::of().stacks_to(1), Holder { prefix, drink: false });
    let splash_potion = bottle(r, "splash_potion", "item.minecraft.splash_potion.effect.");
    let lingering_potion = bottle(r, "lingering_potion", "item.minecraft.lingering_potion.effect.");
    let tipped_arrow = r.item_with("tipped_arrow", ItemProps::of(), Holder { prefix: ARROW, drink: false });
    // CreativeModeTabs：食物与饮品页末尾依次是三种药水；药箭在战斗用品页末尾，等盔甲都放好了由 `init` 放
    for i in [potion, splash_potion, lingering_potion] {
        r.vanilla_tab_accept("food_and_drinks", i);
    }
    Items { potion, splash_potion, lingering_potion, tipped_arrow }
}
