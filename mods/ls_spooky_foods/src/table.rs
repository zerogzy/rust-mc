// 照抄 Spooky Foods 1.0.3（ls_spooky_foods-1.0.3-neoforge-26.3.jar）
//   com/leon/spooky_foods/init/LsSpookyFoodsModItems.java、LsSpookyFoodsModTabs.java、
//   com/leon/spooky_foods/item/*Item.java（构造函数里的 Item.Properties）、
//   com/leon/spooky_foods/procedures/*Procedure.java（吃完给的药水效果）
// 改动：注册调用和过程类换成表，表由字节码（javap -p -c）整理出来；`Math.random()` 换成物品行为的确定随机数；
//   过程类里药水效果以外的分支（生成生物、爆炸、点燃、冻结、粒子、声音）和引擎没有的效果（虚弱）没有移植，见 debt.md。

//! 14 种食物的数据。顺序照 jar 里 `LsSpookyFoodsModItems` 的注册顺序（也是物品页的顺序）。

use modapi::Effect::{self, *};

/// 吃完给的一个药水效果：(效果, 刻, amplifier, 概率)。概率 1.0 是必得；小于 1 的照 `Math.random() < p`。
pub type Gain = (Effect, i32, u8, f32);

/// 一种食物。
pub struct Food {
    pub name: &'static str,
    /// `stacksTo`，没写是 64。
    pub max_stack: u8,
    pub nutrition: i32,
    pub saturation_modifier: f32,
    /// `alwaysEdible`。
    pub always: bool,
    /// `Consumable.consumeSeconds`，没写是 1.6。
    pub seconds: f32,
    /// `usingConvertsTo`。
    pub converts_to: Option<&'static str>,
    /// 吃完过程类给的药水效果，按过程类里的先后。
    pub gains: &'static [Gain],
    /// 出自哪个过程类（测试的对照表里注明）。
    pub procedure: &'static str,
}

const fn food(name: &'static str, max_stack: u8, nutrition: i32, saturation_modifier: f32, gains: &'static [Gain], procedure: &'static str) -> Food {
    Food { name, max_stack, nutrition, saturation_modifier, always: false, seconds: 1.6, converts_to: None, gains, procedure }
}

/// `LsSpookyFoodsModItems` 注册的 14 个物品。
pub static FOODS: [Food; 14] = [
    // SpiderEyeSoupItem：stacksTo(1)、Consumables.defaultFood().consumeSeconds(1.5)、usingConvertsTo(BOWL)
    Food { seconds: 1.5, converts_to: Some("minecraft:bowl"), ..food("spider_eye_soup", 1, 4, 1.2, &[(NightVision, 400, 1, 1.0), (Poison, 140, 1, 1.0)], "SpiderEyeSoupPlayerFinishesUsingItemProcedure") },
    // CreeperCakeItem：stacksTo(1)；过程类另有 Level.explode（没移植）
    food("creeper_cake", 1, 14, 5.0, &[(Resistance, 60, 10, 1.0)], "CreeperCakePlayerFinishesUsingItemProcedure"),
    food("rotten_apple", 64, 2, 0.8, &[(Hunger, 220, 1, 1.0), (Nausea, 140, 1, 1.0), (Resistance, 500, 0, 1.0)], "RottenApplePlayerFinishesUsingItemProcedure"),
    food("slimy_honeycomb", 64, 4, 1.0, &[(Slowness, 240, 0, 1.0), (JumpBoost, 440, 1, 1.0)], "SlimyHoneycombPlayerFinishesUsingItemProcedure"),
    // SkeletonBoneBrothItem：stacksTo(1)、usingConvertsTo(BOWL)；过程类只有 20% 生成骷髅（没移植）
    Food { converts_to: Some("minecraft:bowl"), ..food("skeleton_bone_broth", 1, 6, 7.2, &[], "SkeletonBoneBrothPlayerFinishesUsingItemProcedure") },
    food("ashen_apple", 64, 4, 1.2, &[(FireResistance, 400, 1, 1.0), (Poison, 140, 1, 0.3)], "AshenApplePlayerFinishesUsingItemProcedure"),
    // MagmaCookiePlayerFinishesUsingItemProcedure：先 igniteForSeconds(15)（没移植），抗火用 queueServerWork 延后 80 刻（这里吃完立刻加，见 debt.md）
    food("magma_cookie", 64, 3, 0.6, &[(FireResistance, 540, 1, 1.0)], "MagmaCookiePlayerFinishesUsingItemProcedure"),
    // 过程类另有 setTicksFrozen(240)（没移植）
    food("frozen_rotten_flesh", 64, 4, 0.8, &[(Resistance, 340, 1, 1.0)], "FrozenRottenFleshPlayerFinishesUsingItemProcedure"),
    // 过程类另有虚弱 700 刻 amplifier 0（引擎没有虚弱，没移植）和 10% 生成生物
    food("mud_bread", 64, 6, 5.5, &[(Haste, 340, 1, 1.0)], "MudbreadeatingfinshedProcedure"),
    // SpoiledChickenBowlItem：stacksTo(1)，没有 usingConvertsTo；过程类另有 10% 生成生物
    food("spoiled_chicken_bowl", 1, 4, 0.8, &[(Poison, 100, 0, 1.0), (Hunger, 140, 0, 1.0), (Strength, 600, 0, 1.0)], "SpoiledChickenBowlEatingfinishedProcedure"),
    // EnderEggItem：stacksTo(16)；过程类另有 40% 生成末影人、20% 生成末影螨（没移植）
    food("ender_egg", 16, 5, 1.5, &[(NightVision, 800, 1, 1.0)], "EnderEggEatingFinishedProcedure"),
    // PhantomGhastDrinkItem：stacksTo(1)、alwaysEdible、usingConvertsTo(GLASS_BOTTLE)；过程类另有 20% 生成生物
    Food { always: true, converts_to: Some("minecraft:glass_bottle"), ..food("phantom_ghast_drink", 1, 3, 0.8, &[(SlowFalling, 800, 1, 1.0), (Hunger, 200, 0, 1.0), (Regeneration, 240, 0, 1.0)], "PhantomGhastDrinkfinishedeatingProcedure") },
    // 过程类另有 20% 生成生物
    food("fireball_lollipop", 64, 4, 0.7, &[(FireResistance, 1000, 1, 1.0), (Speed, 800, 1, 1.0)], "FireballLollipopFinishedEatingProcedure"),
    // 过程类另有 SONIC_BOOM 粒子、4% 生成监守者（没移植）
    food("sculk_steak", 64, 12, 12.0, &[(NightVision, 800, 1, 1.0), (Regeneration, 200, 0, 1.0)], "SculkSteakFinishedEatingProcedure"),
];

/// 物品页 `ls_spooky_foods:spooky_foods` 的标题翻译键（`LsSpookyFoodsModTabs`）。
pub const TAB_TITLE: &str = "item_group.ls_spooky_foods.spooky_foods";
/// 物品页的图标（`LsSpookyFoodsModTabs` 的 `icon`）。
pub const TAB_ICON: &str = "creeper_cake";
/// 物品页里的先后（`displayItems` 里 `accept` 的顺序），和注册顺序一样。
pub static TAB: [&str; 14] = [
    "spider_eye_soup",
    "creeper_cake",
    "rotten_apple",
    "slimy_honeycomb",
    "skeleton_bone_broth",
    "ashen_apple",
    "magma_cookie",
    "frozen_rotten_flesh",
    "mud_bread",
    "spoiled_chicken_bowl",
    "ender_egg",
    "phantom_ghast_drink",
    "fireball_lollipop",
    "sculk_steak",
];
