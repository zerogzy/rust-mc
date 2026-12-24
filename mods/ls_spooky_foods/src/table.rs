// 照抄 Spooky Foods 1.0.3（ls_spooky_foods-1.0.3-neoforge-26.3.jar）
//   com/leon/spooky_foods/init/LsSpookyFoodsModItems.java、LsSpookyFoodsModTabs.java、
//   com/leon/spooky_foods/item/*Item.java（构造函数里的 Item.Properties）、
//   com/leon/spooky_foods/procedures/*Procedure.java（吃完做的事）
// 改动：注册调用和过程类换成表，表由字节码（javap -p -c）整理出来；`Math.random()` 换成物品行为的确定随机数。

//! 14 种食物的数据。顺序照 jar 里 `LsSpookyFoodsModItems` 的注册顺序（也是物品页的顺序）。

use modapi::Effect::{self, *};

/// 过程类里的一步。
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// `addEffect(new MobEffectInstance(效果, 刻, amplifier))`。
    Give(Effect, i32, u8),
    /// `if (Math.random() < p) { … }`：每次都取一个随机数。
    Chance(f32, &'static Step),
    /// `EntityTypes.X.spawn(level, BlockPos.containing(x, y, z), EntitySpawnReason.MOB_SUMMONED)`。
    Spawn(&'static str),
    /// `igniteForSeconds(秒)`。
    Ignite(i32),
    /// `setTicksFrozen(刻)`。
    Freeze(i32),
    /// `queueServerWork(刻, () -> …)`。
    Later(i32, &'static Step),
    /// `level.explode(null, x, y, z, 威力, ExplosionInteraction.TNT)`。
    ExplodeTnt(f32),
    /// `level.addParticle(粒子, x, y, z, xd, yd, zd)`。
    AddParticle(&'static str, [f64; 3]),
}

use Step::*;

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
    /// 吃完过程类做的事，按字节码里的先后。
    pub steps: &'static [Step],
    /// 出自哪个过程类（测试的对照表里注明）。
    pub procedure: &'static str,
}

const fn food(name: &'static str, max_stack: u8, nutrition: i32, saturation_modifier: f32, steps: &'static [Step], procedure: &'static str) -> Food {
    Food { name, max_stack, nutrition, saturation_modifier, always: false, seconds: 1.6, converts_to: None, steps, procedure }
}

/// `LsSpookyFoodsModItems` 注册的 14 个物品。
pub static FOODS: [Food; 14] = [
    // SpiderEyeSoupItem：stacksTo(1)、Consumables.defaultFood().consumeSeconds(1.5)、usingConvertsTo(BOWL)
    Food { seconds: 1.5, converts_to: Some("minecraft:bowl"), ..food("spider_eye_soup", 1, 4, 1.2, &[Give(NightVision, 400, 1), Give(Poison, 140, 1)], "SpiderEyeSoupPlayerFinishesUsingItemProcedure") },
    // CreeperCakeItem：stacksTo(1)；先给抗性再炸，所以自己不掉血
    food("creeper_cake", 1, 14, 5.0, &[Give(Resistance, 60, 10), ExplodeTnt(2.0)], "CreeperCakePlayerFinishesUsingItemProcedure"),
    food("rotten_apple", 64, 2, 0.8, &[Give(Hunger, 220, 1), Give(Nausea, 140, 1), Give(Resistance, 500, 0)], "RottenApplePlayerFinishesUsingItemProcedure"),
    food("slimy_honeycomb", 64, 4, 1.0, &[Give(Slowness, 240, 0), Give(JumpBoost, 440, 1)], "SlimyHoneycombPlayerFinishesUsingItemProcedure"),
    // SkeletonBoneBrothItem：stacksTo(1)、usingConvertsTo(BOWL)
    Food { converts_to: Some("minecraft:bowl"), ..food("skeleton_bone_broth", 1, 6, 7.2, &[Chance(0.2, &Spawn("minecraft:skeleton"))], "SkeletonBoneBrothPlayerFinishesUsingItemProcedure") },
    food("ashen_apple", 64, 4, 1.2, &[Give(FireResistance, 400, 1), Chance(0.3, &Give(Poison, 140, 1))], "AshenApplePlayerFinishesUsingItemProcedure"),
    food("magma_cookie", 64, 3, 0.6, &[Ignite(15), Later(80, &Give(FireResistance, 540, 1))], "MagmaCookiePlayerFinishesUsingItemProcedure"),
    food("frozen_rotten_flesh", 64, 4, 0.8, &[Freeze(240), Give(Resistance, 340, 1)], "FrozenRottenFleshPlayerFinishesUsingItemProcedure"),
    food("mud_bread", 64, 6, 5.5, &[Give(Haste, 340, 1), Give(Weakness, 700, 0), Chance(0.1, &Spawn("minecraft:silverfish"))], "MudbreadeatingfinshedProcedure"),
    // SpoiledChickenBowlItem：stacksTo(1)，没有 usingConvertsTo
    food("spoiled_chicken_bowl", 1, 4, 0.8, &[Give(Poison, 100, 0), Give(Hunger, 140, 0), Give(Strength, 600, 0), Chance(0.1, &Spawn("minecraft:chicken"))], "SpoiledChickenBowlEatingfinishedProcedure"),
    // EnderEggItem：stacksTo(16)
    food("ender_egg", 16, 5, 1.5, &[Give(NightVision, 800, 1), Chance(0.4, &Spawn("minecraft:enderman")), Chance(0.2, &Spawn("minecraft:endermite"))], "EnderEggEatingFinishedProcedure"),
    // PhantomGhastDrinkItem：stacksTo(1)、alwaysEdible、usingConvertsTo(GLASS_BOTTLE)
    Food {
        always: true,
        converts_to: Some("minecraft:glass_bottle"),
        ..food("phantom_ghast_drink", 1, 3, 0.8, &[Give(SlowFalling, 800, 1), Give(Hunger, 200, 0), Give(Regeneration, 240, 0), Chance(0.2, &Spawn("minecraft:phantom"))], "PhantomGhastDrinkfinishedeatingProcedure")
    },
    food("fireball_lollipop", 64, 4, 0.7, &[Give(FireResistance, 1000, 1), Give(Speed, 800, 1), Chance(0.2, &Spawn("minecraft:blaze"))], "FireballLollipopFinishedEatingProcedure"),
    food(
        "sculk_steak",
        64,
        12,
        12.0,
        &[Give(NightVision, 800, 1), Give(Regeneration, 200, 0), AddParticle("minecraft:sonic_boom", [0.0, 2.0, 0.0]), Chance(0.04, &Spawn("minecraft:warden"))],
        "SculkSteakFinishedEatingProcedure",
    ),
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
