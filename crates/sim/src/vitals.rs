//! 活着这件事：血量、饥饿、氧气、着火、冰冻、食物带来的效果（原版 LivingEntity / Player / FoodData / Foods / Consumables）。
//!
//! 难度固定为“普通”：饿死停在半颗心。创造和旁观不受伤（掉出世界除外）。

use crate::attribute::{self, Attribute, Attrs};
use crate::collide::{Aabb, Blocks, Ctx, no_collision};
use crate::level::View;
use crate::player::{GameMode, Player, WIDTH};
use glam::{DVec3, IVec3};
use world::blocks::{flag, reg};

pub const MAX_HEALTH: f32 = 20.0;
pub const MAX_AIR: i32 = 300;
/// 完全冻住要多少刻。
pub const FREEZE: i32 = 140;
const FIRE_IMMUNE: i32 = 20;

/// 伤害的来源（damage_type/*.json）：死亡消息的键、消耗的体力、受伤的声音。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Fall,
    Stalagmite,
    Lava,
    InFire,
    OnFire,
    Cactus,
    BerryBush,
    Drown,
    InWall,
    Starve,
    Freeze,
    Anvil,
    Explosion,
    Lightning,
    Void,
    Magic,
    /// 飞着撞墙。
    Wall,
    /// 烟花炸的。
    Firework,
    /// 吊扇的叶片。
    Fan,
    /// 跑酷贴墙滑降磨伤（parcool:wall_slide）。
    WallSlide,
    /// 被动物打的。
    Mob(crate::mob::Kind),
    /// 踩在点着的农夫乐事炉灶上（farmersdelight:stove_burn）。
    StoveBurn,
    /// 碰到沉浸工程带电的裸线（immersiveengineering:wire_shock）。
    WireShock,
    /// 掉进沉浸工程的粉碎机（immersiveengineering:crushed）。
    Crushed,
    /// 锯木机（immersiveengineering:sawmill）。
    Sawmill,
    /// 刀片刺网扎的、通电的刺网电的（immersiveengineering:razor_wire / razor_shock）。
    RazorWire,
    RazorShock,
    /// 沉浸原油焚油烟囱（ipFlarestack）；站在火口里（hotFloor）。
    Flarestack,
    HotFloor,
    /// 通用机械：聚变反应堆里面（mekanismgenerators.fusion）。
    Fusion,
    /// 玩家打的（player_attack）。
    PlayerAttack,
    /// 说不上来的（generic）。
    Generic,
    /// 在世界边界外面（outside_border）。
    OutsideBorder,
    /// 按数据来的种类（`damage` 命令）：护甲、难度这些照它的标签算。
    Typed(crate::damage_type::Typed),
}

impl Cause {
    /// 护甲减不了（damage_type 标签 bypasses_armor）。
    pub fn bypasses_armor(self) -> bool {
        if let Cause::Typed(t) = self {
            return t.ty.is("bypasses_armor");
        }
        matches!(self, Cause::Fall | Cause::Stalagmite | Cause::OnFire | Cause::Drown | Cause::InWall | Cause::Starve | Cause::Freeze | Cause::Void | Cause::Magic | Cause::Wall | Cause::Generic | Cause::OutsideBorder)
    }

    /// 原版 `DamageType` 的 message id。
    pub fn id(self) -> &'static str {
        match self {
            Cause::Fall => "fall",
            Cause::Stalagmite => "stalagmite",
            Cause::Lava => "lava",
            Cause::InFire => "inFire",
            Cause::OnFire => "onFire",
            Cause::Cactus => "cactus",
            Cause::BerryBush => "sweetBerryBush",
            Cause::Drown => "drown",
            Cause::InWall => "inWall",
            Cause::Starve => "starve",
            Cause::Freeze => "freeze",
            Cause::Anvil => "anvil",
            Cause::Explosion => "explosion",
            Cause::Lightning => "lightningBolt",
            Cause::Void => "outOfWorld",
            Cause::Magic => "magic",
            Cause::Wall => "flyIntoWall",
            Cause::Firework => "fireworks",
            Cause::Fan => "ceiling_fan",
            Cause::WallSlide => "parcool.wall_slide",
            Cause::Mob(_) => "mob",
            Cause::StoveBurn => "farmersdelight.stove",
            Cause::WireShock => "ieWireShock",
            Cause::Crushed => "ieCrushed",
            Cause::Sawmill => "ieSawmill",
            Cause::RazorWire => "ieRazorWire",
            Cause::RazorShock => "ieRazorShock",
            Cause::Flarestack => "ipFlarestack",
            Cause::HotFloor => "hotFloor",
            Cause::Fusion => "mekanismgenerators.fusion",
            Cause::PlayerAttack => "player",
            Cause::Generic => "generic",
            Cause::OutsideBorder => "outsideBorder",
            Cause::Typed(t) => &t.ty.message_id,
        }
    }

    /// 伤害种类的完整 id（`DamageTypes`），数据包的谓词看它。
    pub fn kind_id(self) -> &'static str {
        match self {
            Cause::Fall => "minecraft:fall",
            Cause::Stalagmite => "minecraft:stalagmite",
            Cause::Lava => "minecraft:lava",
            Cause::InFire => "minecraft:in_fire",
            Cause::OnFire => "minecraft:on_fire",
            Cause::Cactus => "minecraft:cactus",
            Cause::BerryBush => "minecraft:sweet_berry_bush",
            Cause::Drown => "minecraft:drown",
            Cause::InWall => "minecraft:in_wall",
            Cause::Starve => "minecraft:starve",
            Cause::Freeze => "minecraft:freeze",
            Cause::Anvil => "minecraft:falling_anvil",
            Cause::Explosion => "minecraft:explosion",
            Cause::Lightning => "minecraft:lightning_bolt",
            Cause::Void => "minecraft:out_of_world",
            Cause::Magic => "minecraft:magic",
            Cause::Wall => "minecraft:fly_into_wall",
            Cause::Firework => "minecraft:fireworks",
            Cause::Fan => "minecraft:ceiling_fan",
            Cause::WallSlide => "parcool:wall_slide",
            Cause::Mob(crate::mob::Kind::Bee) => "minecraft:sting",
            Cause::Mob(_) => "minecraft:mob_attack",
            Cause::StoveBurn => "farmersdelight:stove_burn",
            Cause::WireShock => "immersiveengineering:wire_shock",
            Cause::Crushed => "immersiveengineering:crushed",
            Cause::Sawmill => "immersiveengineering:sawmill",
            Cause::RazorWire => "immersiveengineering:razor_wire",
            Cause::RazorShock => "immersiveengineering:razor_shock",
            Cause::Flarestack => "immersivepetroleum:flarestack",
            Cause::HotFloor => "minecraft:hot_floor",
            Cause::Fusion => "mekanismgenerators:fusion",
            Cause::PlayerAttack => "minecraft:player_attack",
            Cause::Generic => "minecraft:generic",
            Cause::OutsideBorder => "minecraft:outside_border",
            Cause::Typed(t) => &t.ty.id,
        }
    }

    fn exhaustion(self) -> f32 {
        match self {
            Cause::Lava | Cause::InFire | Cause::Cactus | Cause::BerryBush | Cause::Anvil | Cause::Explosion | Cause::Lightning | Cause::Firework | Cause::Fan | Cause::Mob(_) | Cause::StoveBurn | Cause::WireShock | Cause::Crushed | Cause::Sawmill | Cause::RazorWire | Cause::RazorShock | Cause::Flarestack | Cause::HotFloor | Cause::Fusion | Cause::PlayerAttack => 0.1,
            Cause::Typed(t) => t.ty.exhaustion,
            _ => 0.0,
        }
    }

    fn sound(self) -> &'static str {
        match self {
            Cause::Lava | Cause::InFire | Cause::OnFire | Cause::StoveBurn | Cause::HotFloor => "entity.player.hurt_on_fire",
            Cause::Drown => "entity.player.hurt_drown",
            Cause::BerryBush => "entity.player.hurt_sweet_berry_bush",
            Cause::Freeze => "entity.player.hurt_freeze",
            Cause::Typed(t) => t.ty.sound,
            _ => "entity.player.hurt",
        }
    }
}

/// 食物带来的效果（不做药水）。原版的照原版；后面是农夫乐事、森罗厨房的。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Regeneration,
    Absorption,
    Hunger,
    Poison,
    Speed,
    Haste,
    FireResistance,
    Nausea,
    Glowing,
    WaterBreathing,
    Blindness,
    JumpBoost,
    Luck,
    Unluck,
    MiningFatigue,
    Resistance,
    SlowFalling,
    /// 农夫乐事：不掉饥饿（要用饱和回血时让开）。
    Nourishment,
    /// 农夫乐事：没饱和时每 4 秒回 1 血。
    Comfort,
    /// 森罗厨房：附近有火（点着的方块、火、岩浆、岩浆块）每秒回 1 血。
    Warmth,
    /// 森罗厨房：饱食度 ≥ 4 时伤害全挡，改扣饥饿。
    SatiatedShield,
    /// 森罗厨房：按潜行往上蹿（放屁）。
    Flatulence,
    /// 森罗厨房：疾跑不消耗饥饿。
    Vigor,
    /// 森罗厨房：苦力怕躲着走（游戏里没有怪物，不起作用）。
    Mustard,
    /// 森罗厨房：打死成年动物会冒出一只幼崽。
    Vitality,
    /// 森罗厨房：幻翼不追（游戏里没有幻翼，不起作用）。
    Sulfur,
    /// 森罗厨房：在雪和冰上走得快，能站在细雪上。
    TundraStrider,
    /// 森罗厨房（铁观音）：挖矿掉的东西直接烧好。
    InstantSmelting,
    /// 森罗厨房（碧螺春、酥油茶）：被弹射物打中就躲开（游戏里没有朝人射的东西，不起作用）。
    ProjectileDodge,
    /// 森罗厨房（樱吹雪）：打中的生物缓慢 II 5 秒。
    Hinder,
    /// 原版：近战每级 +3。
    Strength,
    /// 原版：看得亮（光照贴图 NightVisionFactor）。
    NightVision,
    /// 森罗烧烤：麻（准星绕圈晃）。
    Numb,
    /// 森罗烧烤：重金属，死的时候留 1 血（像不死图腾），换成重金属中毒 10 分钟。
    HeavyMetal,
    /// 森罗烧烤：重金属中毒，这期间重金属不起作用。
    HeavyMetalPoisoning,
    /// 森罗烧烤：龙血，生命上限 +6（II 级 +10）。
    DragonBlood,
    /// 森罗烧烤：无敌，什么伤害都不吃。
    Invincible,
    /// 原版：不祥之兆（游戏里没有村庄袭击，只挂着）。
    BadOmen,
    /// 森罗酒馆：微醺（镜头左右晃）。
    SlightlyTipsy,
    /// 森罗酒馆：高跟鞋，能迈上 +0.5 格。
    HighHeels,
    /// 森罗酒馆：草丛潜行，蹲在草丛 / 熟了的庄稼里别的生物看不见。
    GrassStealth,
    /// 森罗酒馆：洞察，每 50 刻让周围的生物发光。
    Vision,
    /// 森罗酒馆：血腥玛丽，打死生物回它上限的 1/3。
    BloodyMary,
    /// 森罗酒馆：炽热，疾跑撞碎前面的一些方块。
    ArdentHeat,
    /// 森罗酒馆：长臂，够得着的距离 +3。
    LongReach,
    /// 森罗酒馆：盗墓者，打中会缴械（游戏里没有拿武器的怪，不起作用）。
    TombRaider,
    /// 森罗酒馆：经验吸取（游戏里没有经验，不起作用）。
    XpDrain,
    /// 森罗酒馆：颠倒，周围的生物倒过来（立刻生效）。
    UpsideDown,
    /// 森罗酒馆：天顶，在地下就传送到地面（立刻生效）。
    Zenith,
    /// 森罗酒馆：尖啸，朝看的方向放一道音波（立刻生效）。
    ShriekAttack,
    /// 原版：缓慢（ADD_MULTIPLIED_TOTAL 每级 −15%）。
    Slowness,
    /// 屠宰工艺：血污（BloodSplatteredEffect，身上往下滴血）。
    BloodSplatter,
    /// 屠宰工艺：恶臭（PungentReekEffect，吃不下东西，硬吃就反胃）。
    PungentReek,
    /// 屠宰工艺：血迹（BloodTrailEffect，脚下一路滴血）。
    BloodTrail,
    /// 屠宰工艺：手污（DirtyHandsEffect，吃完东西随机中毒 / 缓慢 / 饥饿）。
    DirtyHands,
    /// 屠宰工艺：嗜血（只有动物会得：怪物戴着它的头套时；游戏里没有怪物，不会出现）。
    BloodLust,
    /// 原版：虚弱，近战每级 −4。
    Weakness,
    /// 原版：隐身，生物不画、不出现在定位栏上（玩家自己身上还照样画）。
    Invisibility,
    /// 模组注册的效果，编号是注册顺序（`crate::effect`）。
    Mod(u16),
}

impl Effect {
    /// 引擎自带的（模组注册的在 [`crate::effect::all`]）。
    pub const ALL: [(Effect, &'static str); 58] = [
        (Effect::Regeneration, "regeneration"),
        (Effect::Absorption, "absorption"),
        (Effect::Hunger, "hunger"),
        (Effect::Poison, "poison"),
        (Effect::Speed, "speed"),
        (Effect::Haste, "haste"),
        (Effect::FireResistance, "fire_resistance"),
        (Effect::Nausea, "nausea"),
        (Effect::Glowing, "glowing"),
        (Effect::WaterBreathing, "water_breathing"),
        (Effect::Blindness, "blindness"),
        (Effect::JumpBoost, "jump_boost"),
        (Effect::Luck, "luck"),
        (Effect::Unluck, "unluck"),
        (Effect::MiningFatigue, "mining_fatigue"),
        (Effect::Resistance, "resistance"),
        (Effect::SlowFalling, "slow_falling"),
        (Effect::Nourishment, "nourishment"),
        (Effect::Comfort, "comfort"),
        (Effect::Warmth, "warmth"),
        (Effect::SatiatedShield, "satiated_shield"),
        (Effect::Flatulence, "flatulence"),
        (Effect::Vigor, "vigor"),
        (Effect::Mustard, "mustard"),
        (Effect::Vitality, "vitality"),
        (Effect::Sulfur, "sulfur"),
        (Effect::TundraStrider, "tundra_strider"),
        (Effect::InstantSmelting, "instant_smelting"),
        (Effect::ProjectileDodge, "projectile_dodge"),
        (Effect::Hinder, "hinder"),
        (Effect::Strength, "strength"),
        (Effect::NightVision, "night_vision"),
        (Effect::Numb, "numb"),
        (Effect::HeavyMetal, "heavy_metal"),
        (Effect::HeavyMetalPoisoning, "heavy_metal_poisoning"),
        (Effect::DragonBlood, "dragon_blood"),
        (Effect::Invincible, "invincible"),
        (Effect::BadOmen, "bad_omen"),
        (Effect::SlightlyTipsy, "slightly_tipsy"),
        (Effect::HighHeels, "high_heels"),
        (Effect::GrassStealth, "grass_stealth"),
        (Effect::Vision, "vision"),
        (Effect::BloodyMary, "bloody_mary"),
        (Effect::ArdentHeat, "ardent_heat"),
        (Effect::LongReach, "long_reach"),
        (Effect::TombRaider, "tomb_raider"),
        (Effect::XpDrain, "xp_drain"),
        (Effect::UpsideDown, "upside_down"),
        (Effect::Zenith, "zenith"),
        (Effect::ShriekAttack, "shriek_attack"),
        (Effect::Slowness, "slowness"),
        (Effect::BloodSplatter, "blood_splatter"),
        (Effect::PungentReek, "pungent_reek"),
        (Effect::BloodTrail, "blood_trail"),
        (Effect::DirtyHands, "dirty_hands"),
        (Effect::BloodLust, "blood_lust"),
        (Effect::Weakness, "weakness"),
        (Effect::Invisibility, "invisibility"),
    ];

    /// 名字；模组注册的是完整 id。
    pub fn name(self) -> &'static str {
        if let Effect::Mod(n) = self {
            return crate::effect::get(n).map_or("", |t| t.id.as_str());
        }
        Self::ALL.iter().find(|e| e.0 == self).map_or("", |e| e.1)
    }

    pub fn parse(n: &str) -> Option<Effect> {
        Self::ALL.iter().find(|e| e.1 == n).map(|e| e.0).or_else(|| crate::effect::parse(n))
    }

    /// 图标贴图（相对 textures/）；模组注册的是 `<命名空间>:mob_effect/<路径>`。
    pub fn icon(self) -> String {
        use Effect::*;
        if let Mod(n) = self {
            return crate::effect::get(n).map_or(String::new(), |t| format!("{}:mob_effect/{}", t.id.namespace(), t.id.path()));
        }
        let ns = match self {
            Nourishment | Comfort => "fd/",
            Warmth | SatiatedShield | Flatulence | Vigor | Mustard | Vitality | Sulfur | TundraStrider | InstantSmelting | ProjectileDodge | Hinder => "cookery/",
            Numb | HeavyMetal | HeavyMetalPoisoning | DragonBlood | Invincible => "grilling/",
            SlightlyTipsy | HighHeels | GrassStealth | Vision | BloodyMary | ArdentHeat | LongReach | TombRaider | XpDrain | UpsideDown | Zenith | ShriekAttack => "tavern/",
            BloodSplatter | PungentReek | BloodTrail | DirtyHands | BloodLust => "butcher/",
            _ => "",
        };
        format!("{ns}mob_effect/{}", self.name())
    }

    /// 名字的翻译键。
    pub fn key(self) -> String {
        use Effect::*;
        if let Mod(n) = self {
            // Util.makeDescriptionId
            return crate::effect::get(n).map_or(String::new(), |t| format!("effect.{}.{}", t.id.namespace(), t.id.path().replace('/', ".")));
        }
        let ns = match self {
            Nourishment | Comfort => "farmersdelight",
            Warmth | SatiatedShield | Flatulence | Vigor | Mustard | Vitality | Sulfur | TundraStrider | InstantSmelting | ProjectileDodge | Hinder => "kaleidoscope_cookery",
            Numb | HeavyMetal | HeavyMetalPoisoning | DragonBlood | Invincible => "kaleidoscope_grilling",
            SlightlyTipsy | HighHeels | GrassStealth | Vision | BloodyMary | ArdentHeat | LongReach | TombRaider | XpDrain | UpsideDown | Zenith | ShriekAttack => "kaleidoscope_tavern",
            BloodSplatter | PungentReek | BloodTrail | DirtyHands | BloodLust => "butchercraft",
            _ => "minecraft",
        };
        format!("effect.{ns}.{}", self.name())
    }

    /// 有益（MobEffectCategory.BENEFICIAL）；中性的（幸运、发光）也算这一排。
    pub fn good(self) -> bool {
        if let Effect::Mod(n) = self {
            return crate::effect::get(n).is_some_and(|t| t.props.category != crate::effect::MobEffectCategory::Harmful);
        }
        !matches!(
            self,
            Effect::Hunger
                | Effect::Poison
                | Effect::Nausea
                | Effect::Blindness
                | Effect::Unluck
                | Effect::MiningFatigue
                | Effect::HeavyMetalPoisoning
                | Effect::Slowness
                | Effect::BloodSplatter
                | Effect::PungentReek
                | Effect::BloodTrail
                | Effect::DirtyHands
                | Effect::BloodLust
                | Effect::Weakness
        )
    }

    /// 图标排在上面一排（`Hud` 按 `isBeneficial()` 分排）。模组的中性效果排下面；引擎自带的沿用 [`Self::good`]。
    pub fn beneficial(self) -> bool {
        match self {
            Effect::Mod(n) => crate::effect::get(n).is_some_and(|t| t.props.category == crate::effect::MobEffectCategory::Beneficial),
            e => e.good(),
        }
    }
}

/// 一种能吃的东西。
#[derive(Clone, Copy, Debug)]
pub struct Food {
    pub nutrition: i32,
    /// 饱和度系数（加的饱和 = 营养 × 系数 × 2）。
    pub modifier: f32,
    /// 不饿也能吃。
    pub always: bool,
    /// 吃多少刻。
    pub ticks: u32,
    pub drink: bool,
    /// 吃完剩下什么。
    pub left: Option<&'static str>,
    /// (效果, 刻数, 等级, 概率)
    pub effects: &'static [(Effect, i32, u8, f32)],
}

impl Food {
    /// 只有营养和饱和系数的。
    pub const fn plain(nutrition: i32, modifier: f32) -> Food {
        Food { nutrition, modifier, always: false, ticks: 32, drink: false, left: None, effects: &[] }
    }
}

/// 森罗摆在桌上一口口吃的菜（tools\食物导出 写的 food_bites.json：名字 → [营养, 饱和, 不饿也能吃, 效果]）。
pub fn bite_food(name: &str) -> Option<Food> {
    static T: std::sync::LazyLock<std::collections::HashMap<String, Food>> = std::sync::LazyLock::new(|| {
        let j: serde_json::Value = serde_json::from_str(include_str!("../data/food_bites.json")).expect("food_bites.json 坏了");
        j.as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| {
                let nutrition = v[0].as_i64().unwrap_or(0) as i32;
                let sat = v[1].as_f64().unwrap_or(0.0) as f32;
                let effects: Vec<_> = v[3]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| Effect::parse(e[0].as_str()?).map(|x| (x, e[1].as_i64().unwrap_or(0) as i32, e[2].as_u64().unwrap_or(0) as u8, e[3].as_f64().unwrap_or(1.0) as f32)))
                    .collect();
                let modifier = if nutrition > 0 { sat / (nutrition as f32 * 2.0) } else { 0.0 };
                (k.clone(), Food { always: v[2].as_bool().unwrap_or(false), effects: Box::leak(effects.into_boxed_slice()), ..Food::plain(nutrition, modifier) })
            })
            .collect()
    });
    T.get(name).copied()
}

/// Foods + Consumables。
pub fn food(name: &str) -> Option<Food> {
    let f = |nutrition, modifier| Food { nutrition, modifier, always: false, ticks: 32, drink: false, left: None, effects: &[] };
    let milk = Food { always: true, drink: true, ..f(1, 0.2) };
    Some(match name {
        "apple" => f(4, 0.3),
        "baked_potato" | "bread" | "cooked_cod" | "cooked_rabbit" => f(5, 0.6),
        "beef" | "porkchop" | "rabbit" => f(3, 0.3),
        "beetroot" => f(1, 0.6),
        "carrot" => f(3, 0.6),
        "chicken" | "mutton" | "melon_slice" => f(2, 0.3),
        "cod" | "salmon" | "cookie" | "sweet_berries" | "glow_berries" => f(2, 0.1),
        "tropical_fish" => f(1, 0.1),
        "potato" => f(1, 0.3),
        "cooked_beef" | "cooked_porkchop" => f(8, 0.8),
        "cooked_mutton" | "cooked_salmon" => f(6, 0.8),
        "cooked_chicken" => f(6, 0.6),
        "pumpkin_pie" => f(8, 0.3),
        "golden_carrot" => f(6, 1.2),
        // Better Animals Plus 的肉（整只火鸡在模组里是能切的方块，这里直接吃）
        "venison_raw" => f(4, 0.0),
        "venison_cooked" => f(8, 1.2),
        "pheasant_raw" | "turkey_raw" => f(3, 0.0),
        "pheasant_cooked" => f(7, 1.2),
        "turkey_leg_raw" => Food { ticks: 16, ..f(2, 0.0) },
        "turkey_leg_cooked" => Food { ticks: 16, ..f(4, 1.2) },
        "turkey_cooked" => f(12, 1.2),
        "chorus_fruit" => Food { always: true, ..f(4, 0.3) },
        "dried_kelp" => Food { ticks: 16, ..f(1, 0.3) },
        "beetroot_soup" | "mushroom_stew" => Food { left: Some("bowl"), ..f(6, 0.6) },
        "suspicious_stew" => Food { left: Some("bowl"), always: true, ..f(6, 0.6) },
        "rabbit_stew" => Food { left: Some("bowl"), ..f(10, 0.6) },
        "honey_bottle" => Food { left: Some("glass_bottle"), always: true, ticks: 40, drink: true, ..f(6, 0.1) },
        // 农夫琐事2：桶里的奶分三份喝，一瓶是一份
        "milk_bucket" if crate::farm::installed() => Food { left: Some("partial_milk_bucket_2"), ..milk },
        // 原版 Consumables.MILK_BUCKET：不顶饿，一口喝完还个空桶
        "milk_bucket" => Food { left: Some("bucket"), always: true, drink: true, ..f(0, 0.0) },
        "partial_milk_bucket_2" => Food { left: Some("partial_milk_bucket_1"), ..milk },
        "partial_milk_bucket_1" => Food { left: Some("bucket"), ..milk },
        "milk_bottle" => Food { left: Some("glass_bottle"), ..milk },
        "water_bottle" => Food { left: Some("glass_bottle"), always: true, drink: true, ..f(0, 0.0) },
        "fried_egg" => f(4, 0.4),
        // 重制版家具
        "bread_slice" => f(1, 0.2),
        "toast" => f(1, 0.3),
        "sweet_berry_jam_toast" | "glow_berry_jam_toast" => f(6, 0.6),
        "cheese" => f(2, 0.6),
        "cheese_sandwich" => f(6, 0.5),
        "cheese_toastie" => f(6, 0.7),
        "vegetable_pizza_slice" => f(5, 0.8),
        "meatlovers_pizza_slice" => f(8, 0.8),
        "truffle" => f(3, 0.6),
        "golden_apple" => Food { always: true, effects: &[(Effect::Regeneration, 100, 1, 1.0), (Effect::Absorption, 2400, 0, 1.0)], ..f(4, 1.2) },
        "poisonous_potato" => Food { effects: &[(Effect::Poison, 100, 0, 0.6)], ..f(2, 0.3) },
        "rotten_flesh" => Food { effects: &[(Effect::Hunger, 600, 0, 0.8)], ..f(4, 0.1) },
        "spider_eye" => Food { effects: &[(Effect::Poison, 100, 0, 1.0)], ..f(2, 0.8) },
        "pufferfish" => Food { effects: &[(Effect::Poison, 1200, 1, 1.0), (Effect::Hunger, 300, 2, 1.0)], ..f(1, 0.1) },
        // 固定表查不到再看物品自己带的食物数值（mod-item-blockentity design.md D1）
        _ => return mod_food(name).or_else(|| crate::item_behavior::registered_food(name)),
    })
}

/// 食物模组（tools\食物导出 写的 food_items.json）：名字 → [营养, 饱和, 不饿也能吃, 刻数, 剩下什么, 喝的, [[效果, 刻, 等级, 概率]]]。
/// 1.21 的饱和是绝对值，这里折回系数。
fn mod_food(name: &str) -> Option<Food> {
    static T: std::sync::LazyLock<std::collections::HashMap<String, Food>> = std::sync::LazyLock::new(|| {
        let j: serde_json::Value = serde_json::from_str(include_str!("../data/food_items.json")).expect("food_items.json 坏了");
        let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
        j.as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| {
                let nutrition = v[0].as_i64().unwrap_or(0) as i32;
                let sat = v[1].as_f64().unwrap_or(0.0) as f32;
                let effects: Vec<_> = v[6]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| {
                        let (n, t, l, p) = (e[0].as_str()?, e[1].as_i64()? as i32, e[2].as_u64()? as u8, e[3].as_f64()? as f32);
                        Effect::parse(n).map(|e| (e, t, l, p))
                    })
                    .collect();
                let f = Food {
                    nutrition,
                    modifier: if nutrition > 0 { sat / (nutrition as f32 * 2.0) } else { 0.0 },
                    always: v[2].as_bool().unwrap_or(false),
                    ticks: v[3].as_u64().unwrap_or(32) as u32,
                    drink: v[5].as_bool().unwrap_or(false),
                    left: v[4].as_str().map(leak),
                    effects: Box::leak(effects.into_boxed_slice()),
                };
                (k.clone(), f)
            })
            .collect()
    });
    T.get(name).copied()
}

/// 身上护甲加起来的数（WarBorn 护甲的属性；客户端每刻按穿着的东西算好放进来）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guard {
    /// 护甲值、韧性、击退抗性（原版属性 armor / armor_toughness / knockback_resistance）。
    pub armor: f32,
    pub toughness: f32,
    pub knockback: f32,
    /// 爆炸伤害倍率（blast_damage_multiplier：基础 1，每件减它的防爆率，夹在 0..2）。
    pub blast: f32,
    /// 防弹率 0..1、防护等级 0..6。
    pub bullet: f32,
    pub class: u8,
    /// 脚、腿两格穿了几件（刀片刺网按这个减伤）。
    pub lower: u8,
}

impl Default for Guard {
    fn default() -> Self {
        Self { armor: 0.0, toughness: 0.0, knockback: 0.0, blast: 1.0, bullet: 0.0, class: 0, lower: 0 }
    }
}

impl Guard {
    /// CombatRules.getDamageAfterAbsorb。
    pub fn absorb(&self, damage: f32) -> f32 {
        let f = 2.0 + self.toughness / 4.0;
        let a = (self.armor - damage / f).clamp(self.armor * 0.2, 20.0);
        damage * (1.0 - a / 25.0)
    }
}

#[derive(Clone, Debug)]
pub struct Vitals {
    pub health: f32,
    /// 金苹果给的黄心。
    pub absorption: f32,
    pub food: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub food_timer: i32,
    pub air: i32,
    /// > 0 = 还要烧多少刻；平时停在 −20（碰到火先撑 20 刻才点着）。
    pub fire: i32,
    pub frozen: i32,
    /// (效果, 剩几刻, 等级)
    pub effects: Vec<(Effect, i32, u8)>,
    /// 关了粒子或图标的效果（mod-effects-particles design.md D4）；不在这里的两个都开。
    pub flags: Vec<(Effect, crate::effect::EffectFlags)>,
    /// 死了：死亡消息的键。
    pub dead: Option<String>,
    /// 刚受过伤，这段时间里只补差额（原版 damageCooldownTime）。
    pub cooldown: i32,
    pub last_hurt: f32,
    /// 镜头歪一下（10 → 0）。
    pub hurt_time: i32,
    /// hurtDuration（0 = 原版默认 10）、hurtDir（180 = 往另一边歪）：地震勘测仪开枪时晃得久一点。
    pub hurt_len: i32,
    pub hurt_dir: f32,
    pub death_time: i32,
    /// 正在吃东西：走得慢、不能开始疾跑。
    pub using: bool,
    /// 躺在床上（不算卡在墙里）。
    pub asleep: bool,
    /// 溺水时冒一串泡泡。
    pub bubbles: bool,
    pub rng: u64,
    pub guard: Guard,
    /// 手里的东西打一下多疼、每秒能打几下（空手 1、4；和 `guard` 一样每刻按物品栏算好放进来）。
    pub weapon: (f32, f32),
    /// 改过的属性。
    pub attrs: Attrs,
    /// 龙血已经补过的血（dragon_blood_healed）。
    pub dragon: f32,
}

impl Default for Vitals {
    fn default() -> Self {
        Self {
            health: MAX_HEALTH,
            absorption: 0.0,
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            food_timer: 0,
            air: MAX_AIR,
            fire: -FIRE_IMMUNE,
            frozen: 0,
            effects: Vec::new(),
            flags: Vec::new(),
            dead: None,
            cooldown: 0,
            last_hurt: 0.0,
            hurt_time: 0,
            hurt_len: 0,
            hurt_dir: 0.0,
            death_time: 0,
            using: false,
            asleep: false,
            bubbles: false,
            rng: 0x2545_F491_4F6C_DD1D,
            guard: Guard::default(),
            weapon: (1.0, 4.0),
            attrs: Attrs::default(),
            dragon: 0.0,
        }
    }
}

impl Vitals {
    pub fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    /// 效果的等级（0 起）；没有就是 None。
    pub fn amp(&self, e: Effect) -> Option<u8> {
        self.effects.iter().find(|x| x.0 == e).map(|x| x.2)
    }

    pub fn has(&self, e: Effect) -> bool {
        self.effects.iter().any(|x| x.0 == e)
    }

    /// 效果的两个开关（冒不冒粒子、画不画图标）。
    pub fn effect_flags(&self, e: Effect) -> crate::effect::EffectFlags {
        self.flags.iter().find(|x| x.0 == e).map(|x| x.1).unwrap_or_default()
    }

    /// 回血（森罗酒馆的瞬间治疗）。
    pub fn heal_by(&mut self, n: f32) {
        self.heal(n);
    }

    fn heal(&mut self, n: f32) {
        if self.health > 0.0 {
            self.health = (self.health + n).min(self.max_health());
        }
    }

    /// 生命上限：20，龙血另加，再照改过的属性。
    pub fn max_health(&self) -> f32 {
        let blood = self.blood_bonus();
        self.attribute(Attribute::MaxHealth, blood as f64, 1.0).map_or(MAX_HEALTH + blood, |v| v as f32)
    }

    /// 龙血（AdvancedSeasoningHandler）给上限加的：I 级 +6、II 级 +10。
    fn blood_bonus(&self) -> f32 {
        self.amp(Effect::DragonBlood).map_or(0.0, |a| if a > 0 { 10.0 } else { 6.0 })
    }

    /// 效果给攻击伤害加的：力量每级 +3，虚弱每级 −4。
    pub fn attack_bonus(&self) -> f32 {
        self.amp(Effect::Strength).map_or(0.0, |a| 3.0 * (a as f32 + 1.0)) - self.amp(Effect::Weakness).map_or(0.0, |a| 4.0 * (a as f32 + 1.0))
    }

    /// 冻了多少（0..1）。
    pub fn frost(&self) -> f32 {
        self.frozen as f32 / FREEZE as f32
    }
}

impl Player {
    /// 会饿、会受伤的模式。
    pub fn mortal(&self) -> bool {
        self.mode == GameMode::Survival && !self.god
    }

    pub fn alive(&self) -> bool {
        self.vitals.dead.is_none()
    }

    /// Player.hasEnoughFoodToDoExhaustiveManoeuvres。
    pub(crate) fn enough_food(&self) -> bool {
        self.vitals.food > 6 || self.may_fly()
    }

    /// Player.canEat。
    pub fn can_eat(&self, always: bool) -> bool {
        // 农夫乐事 NourishmentAlwaysEatMixin：有滋养随时能吃
        always || !self.mortal() || self.vitals.food < 20 || self.vitals.has(Effect::Nourishment)
    }

    /// Player.causeFoodExhaustion。
    pub fn tire(&mut self, n: f32) {
        if self.mortal() {
            self.vitals.exhaustion = (self.vitals.exhaustion + n).min(40.0);
        }
    }

    /// FoodData.eat。
    pub fn feed(&mut self, food: i32, modifier: f32) {
        let v = &mut self.vitals;
        v.food = (v.food + food).clamp(0, 20);
        v.saturation = (v.saturation + food as f32 * modifier * 2.0).clamp(0.0, v.food as f32);
    }

    /// 吃下去一份（打嗝、饱食、效果）。
    pub fn consume(&mut self, name: &str, f: &Food) {
        if name == "clay_pot_milk_tea" {
            // ClayPotMilkTeaItem：只解掉有害的
            self.vitals.effects.retain(|e| e.0.good());
        } else if name.contains("milk_") {
            // 重金属中毒解不掉（GrillingMobEffect curable = false）
            self.vitals.effects.retain(|e| e.0 == Effect::HeavyMetalPoisoning);
            self.vitals.absorption = 0.0;
        }
        self.bite(f);
        // ChiliItem：吃辣椒掉血（魔法伤害，红 2 青 1）
        match name {
            "red_chili" => _ = self.hurt(Cause::Magic, 2.0),
            "green_chili" => _ = self.hurt(Cause::Magic, 1.0),
            _ => {}
        }
        if f.nutrition > 0 {
            self.sound("entity.player.burp", 0.5, 0.95, 0.05);
        }
    }

    /// FoodData.eat + 按概率上效果（方块上吃一口：蛋糕、派、森罗的菜，不打嗝）。
    pub fn bite(&mut self, f: &Food) {
        self.feed(f.nutrition, f.modifier);
        for &(e, ticks, amp, chance) in f.effects {
            if self.vitals.rand() < chance {
                self.affect(e, ticks, amp);
            }
        }
    }

    /// 加一个效果；已经有更强的就不动（addEffect）。
    pub fn affect(&mut self, e: Effect, ticks: i32, amp: u8) {
        self.add_effect(crate::effect::MobEffectInstance::new(e, ticks, amp));
    }

    /// LivingEntity.removeEffect：这种效果整个去掉（不分还剩多久、几级）；没有时什么都不做。黄心效果去掉时黄心跟着没了
    /// （和每刻"效果到时间黄心也没了"一样）。处理器的 `Cmd::RemoveEffect` 用（mod-interaction-events D10）。
    pub fn remove_effect(&mut self, e: Effect) {
        self.vitals.effects.retain(|x| x.0 != e);
        if e == Effect::Absorption {
            self.vitals.absorption = 0.0;
        }
    }

    pub fn sound(&mut self, name: impl Into<String>, volume: f32, pitch: f32, spread: f32) {
        self.sounds.push((name.into(), volume, pitch, spread));
    }

    /// 手里没有世界时用：同 [`Self::hurt_in`]，受伤事件的处理器看到的世界全是空气。
    pub fn hurt(&mut self, cause: Cause, damage: f32) -> bool {
        self.hurt_in(&|_: IVec3| world::AIR, cause, damage)
    }

    /// 同 [`Self::hurt_in`]，世界是碰撞用的那种（只有方块）。
    pub fn harm(&mut self, w: &impl Blocks, cause: Cause, damage: f32) -> bool {
        self.hurt_in(&|p: IVec3| w.block(p.x, p.y, p.z), cause, damage)
    }

    /// LivingEntity.hurtServer。返回有没有真的受伤。`view` 给受伤、死亡事件的处理器看（mod-entity-ai design.md D9）。
    pub fn hurt_in(&mut self, view: &dyn View, cause: Cause, damage: f32) -> bool {
        let safe = !self.mortal() && !cause.bypasses_invulnerability();
        if safe || damage <= 0.0 || !self.alive() || self.mode == GameMode::Spectator && cause == Cause::Void {
            return false;
        }
        // Player.isInvulnerableTo：溺水、摔落、火、冻伤四类各有一条规则管着（`Level::brief` 抄来的）
        let rules = &self.world;
        let on = if cause.rule_drown() {
            rules.drowning
        } else if cause.rule_fall() {
            rules.fall
        } else if cause.rule_fire() {
            rules.fire
        } else {
            rules.freeze || !cause.rule_freeze()
        };
        if !on {
            return false;
        }
        // Player.hurtServer：随难度变的伤害（生物打的、爆炸）；和平难度是 0，不算受伤
        let damage = if cause.scales() { rules.difficulty.scale(damage) } else { damage };
        if damage == 0.0 {
            return false;
        }
        // 抗火：is_fire 的伤害（火里、身上着火、岩浆）全免
        if self.vitals.has(Effect::FireResistance) && cause.is_fire() {
            return false;
        }
        // 森罗烧烤 InvincibleHandler：无敌时什么都不吃（/kill 除外），挡一下响盾牌声
        if self.vitals.has(Effect::Invincible) && !cause.bypasses_invulnerability() {
            if self.vitals.cooldown <= 14 {
                self.vitals.cooldown = 20;
                self.sound("item.shield.block", 0.7, 1.25, 0.0);
                // 身上半高处冒 8 颗电火花、4 颗末地烛光
                let b = self.bbox();
                let at = self.pos + DVec3::Y * ((b.max.y - b.min.y) * 0.55);
                self.puffs.push(("spark", at, DVec3::new(0.35, 0.45, 0.35), 8));
                self.puffs.push(("end_rod", at, DVec3::new(0.25, 0.35, 0.25), 4));
            }
            return false;
        }
        // 扩展说躲着：不穿甲的伤害躲得掉
        let bypass = cause.bypasses_armor();
        if !bypass && self.ask_ext(false, |e| e.dodging()) {
            return false;
        }
        let original = damage;
        let Some((damage, ticks)) = self.incoming(view, cause, damage) else { return false };
        let v = &mut self.vitals;
        let full = v.cooldown <= 10 || cause.bypasses_cooldown();
        let mut left = if full {
            v.cooldown = ticks;
            v.hurt_time = 10;
            v.hurt_len = 0;
            v.hurt_dir = 0.0;
            damage
        } else if damage <= v.last_hurt {
            return false;
        } else {
            damage - v.last_hurt
        };
        v.last_hurt = damage;
        // actuallyHurt：先减护甲（标了 bypasses_armor 的不减，和上面躲闪那张表是同一个标签），爆炸再乘防爆倍率
        if !bypass {
            left = v.guard_now().absorb(left);
        }
        if cause.is_explosion() {
            left *= v.guard.blast.clamp(0.0, 2.0);
        }
        // 抗性提升（getDamageAfterMagicAbsorb）：每级减 20%，虚空不减
        if let Some(a) = v.amp(Effect::Resistance)
            && !cause.bypasses_resistance()
        {
            left *= (1.0 - 0.2 * (a as f32 + 1.0)).max(0.0);
        }
        left = self.damage_pre(view, cause, original, left);
        let v = &mut self.vitals;
        let soaked = left.min(v.absorption);
        v.absorption -= soaked;
        left -= soaked;
        // 饱腹护盾（SatiatedShieldEvent，LivingDamageEvent.Pre）：饱食度 ≥ 4、身上没有饥饿，伤害全挡，
        // 每挡 1 点扣 2 点消耗（凋零、魔法、窒息、冰冻、爆炸、闪电翻倍）
        if left > 0.0 && cause != Cause::Void && v.has(Effect::SatiatedShield) && !v.has(Effect::Hunger) && v.food >= 4 {
            let weak = matches!(cause, Cause::Magic | Cause::InWall | Cause::Freeze | Cause::Explosion | Cause::Lightning | Cause::Firework);
            let cost = (left.min(64.0) * 2.0).round() * if weak { 2.0 } else { 1.0 };
            left = (left - 64.0).max(0.0);
            self.tire(cost);
        }
        let v = &mut self.vitals;
        if left > 0.0 {
            v.health = (v.health - left).max(0.0);
            self.tire(cause.exhaustion());
            // 受伤事件的账（mod-interaction-events D6）：持有玩家的一方每刻取走分发；满了丢最早的
            if self.hurts.len() >= crate::hooks::HURTS_MAX {
                self.hurts.remove(0);
            }
            self.hurts.push((cause, left, original));
        }
        // 森罗烧烤 AdvancedSeasoningHandler.onDeath：重金属顶一次，留 1 血，换成重金属中毒 10 分钟（不死图腾的动画和声音）
        if self.vitals.health <= 0.0 && self.vitals.has(Effect::HeavyMetal) && !self.vitals.has(Effect::HeavyMetalPoisoning) {
            self.vitals.effects.retain(|e| e.0 != Effect::HeavyMetal);
            self.vitals.health = 1.0;
            self.affect(Effect::HeavyMetalPoisoning, 12000, 0);
            self.sound("item.totem.use", 1.0, 1.0, 0.0);
        }
        if self.vitals.health <= 0.0 && !self.spared(view, cause) {
            self.die(cause);
        }
        if full {
            let s = if self.alive() { cause.sound() } else { "entity.player.death" };
            self.sound(s, 1.0, 1.0, 0.2);
        }
        true
    }

    fn die(&mut self, cause: Cause) {
        // CombatTracker：摔得高（> 5 格）时说从哪掉下来的
        let key = if cause != Cause::Fall || self.fall_distance <= 5.0 {
            format!("{}death.attack.{}", if cause == Cause::Fan { "furniture." } else { "" }, cause.id())
        } else {
            format!("death.fell.accident.{}", self.climbed.unwrap_or("generic"))
        };
        // 被谁打死的接在冒号后面
        self.vitals.dead = Some(if let Some(k) = cause.mob() { format!("{key}:{}", k.spec().name) } else { key });
        self.vitals.using = false;
        (self.flying, self.sprinting) = (false, false);
        let a = self.y_rot.to_radians();
        self.delta = DVec3::new(-a.cos() as f64 * 0.1, 0.1, -a.sin() as f64 * 0.1);
    }

    /// Block.fallOn → LivingEntity.causeFallDamage。
    pub(crate) fn land(&mut self, w: &impl Blocks) {
        let p = self.on_pos(w, 0.2f32 as f64);
        let d = self.fall_distance;
        self.landed = Some((p, d));
        let id = w.block(p.x, p.y, p.z);
        let b = reg().block(id);
        // 脚下有水就接住了（原版落地前会先更新泡在水里的状态）
        let wet = crate::fluid::fluid_of(self.in_block(w)).is_some_and(|f| reg().fluid_def(f.kind).ty.is_water_like);
        if self.may_fly() || wet || !self.alive() {
            return;
        }
        // LivingFallEvent
        let Some(m) = self.with_ext(Some(1.0), |e, p| e.fall(p, &crate::player::ext::DynBlocks(w), d)) else { return };
        let spike = b.name == "pointed_dripstone" && reg().is(id, "vertical_direction", "up") && reg().is(id, "thickness", "tip");
        let (d, k, cause) = match b.name {
            "hay_block" | "honey_block" => (d, 0.2, Cause::Fall),
            // BalloonBlock.fallOn：摔距清零
            "slime_block" | "powder_snow" | "balloon" => (d, 0.0, Cause::Fall),
            _ if b.is("TrampolineBlock") => (d, 0.0, Cause::Fall),
            // 沉浸工程 CushionBlock.fallOn：摔落距离清零
            _ if b.is("IeCushionBlock") => (d, 0.0, Cause::Fall),
            // 农夫乐事的安全网：不摔伤，弹起来
            _ if b.is("FdSafetyNetBlock") => (d, 0.0, Cause::Fall),
            _ if b.is("BedBlock") => (d * 0.5, 1.0, Cause::Fall),
            _ if spike => (d + 2.5, 2.0, Cause::Stalagmite),
            _ => (d, 1.0, Cause::Fall),
        };
        let k = k * m as f64;
        if b.name == "honey_block" {
            self.sound("block.honey_block.slide", 1.0, 1.0, 0.0);
        }
        self.cause_fall_damage(w, d, k, cause);
    }

    /// 按摔了 `d` 格、伤害乘 `k` 受伤，带摔伤的声音（LivingEntity.causeFallDamage）。能飞的不受伤。
    pub(crate) fn cause_fall_damage(&mut self, w: &impl Blocks, d: f64, k: f64, cause: Cause) {
        if self.may_fly() {
            return;
        }
        // 安全摔落距离 3，跳跃提升每级多 1（calculateFallDamage）
        let jump = self.vitals.amp(Effect::JumpBoost).map_or(0.0, |a| a as f64 + 1.0);
        let safe = self.vitals.attribute(attribute::SAFE_FALL_DISTANCE, jump, 1.0).unwrap_or(3.0 + jump);
        let k = k * self.vitals.attribute(attribute::FALL_DAMAGE_MULTIPLIER, 0.0, 1.0).unwrap_or(1.0);
        let dmg = ((d + 1.0e-6 - safe) * k).floor() as i32;
        if dmg > 0 {
            let p = self.on_pos(w, 0.2f32 as f64);
            let b = reg().block(w.block(p.x, p.y, p.z));
            self.sound(if dmg > 4 { "entity.generic.big_fall" } else { "entity.generic.small_fall" }, 1.0, 1.0, 0.0);
            self.sound(b.sounds[1].replace(".step", ".fall"), b.volume * 0.5, b.pitch * 0.75, 0.0);
            self.harm(w, cause, dmg as f32);
        }
    }

    /// 每刻一次，在移动之后：着火、溺水、窒息、踩到的东西、冰冻、效果、饥饿。
    pub fn live(&mut self, w: &impl Blocks) {
        let v = &mut self.vitals;
        v.bubbles = false;
        v.cooldown = (v.cooldown - 1).max(0);
        v.hurt_time = (v.hurt_time - 1).max(0);
        if v.dead.is_some() {
            v.death_time = (v.death_time + 1).min(20);
            v.fire = -FIRE_IMMUNE;
            return;
        }
        if self.mode == GameMode::Spectator {
            (v.fire, v.frozen, v.air) = (-FIRE_IMMUNE, 0, MAX_AIR);
            return;
        }
        if self.pos.y < w.height().void() {
            self.harm(w, Cause::Void, 4.0);
        }
        // Entity.baseTick：身上的火
        if self.vitals.fire > 0 {
            if self.vitals.fire % 20 == 0 && self.lava <= 0.0 {
                self.harm(w, Cause::OnFire, 1.0);
            }
            self.vitals.fire -= 1;
        }
        // LivingEntity.baseTick
        if !self.vitals.asleep && self.in_wall(w) {
            self.harm(w, Cause::InWall, 1.0);
        } else if !self.border.bounds().has_box(&self.bbox())
            && let Some(n) = self.border.damage(self.border.bounds().distance(self.pos.x, self.pos.z))
        {
            self.harm(w, Cause::OutsideBorder, n);
        }
        let eye = DVec3::new(self.pos.x, self.pos.y + self.eye_height_target() as f64, self.pos.z).floor().as_ivec3();
        if self.eye_water && reg().block(w.block(eye.x, eye.y, eye.z)).name != "bubble_column" {
            if self.mortal() && !self.vitals.has(Effect::WaterBreathing) {
                // decreaseAirSupply：氧气加成越大越可能这一刻不扣
                let bonus = self.vitals.attribute(attribute::OXYGEN_BONUS, 0.0, 1.0).unwrap_or(0.0);
                let spared = bonus > 0.0 && self.vitals.rand() as f64 >= 1.0 / (bonus + 1.0);
                self.vitals.air -= !spared as i32;
                if self.vitals.air <= -20 {
                    self.vitals.air = 0;
                    self.vitals.bubbles = true;
                    self.harm(w, Cause::Drown, 2.0);
                }
            }
        } else if !(self.eye_water && self.vitals.has(Effect::WaterBreathing)) {
            self.vitals.air = (self.vitals.air + 4).min(MAX_AIR);
        }
        self.touch_blocks(w);
        // InvincibleHandler.onPlayerTick：无敌时每 10 刻身边绕一颗电火花
        if self.tick_count % 10 == 0 && self.vitals.has(Effect::Invincible) {
            let a = self.vitals.rand() as f64 * std::f64::consts::TAU;
            let y = 0.3 + self.vitals.rand() as f64 * 1.4;
            self.puffs.push(("spark", self.pos + DVec3::new(a.cos() * 0.45, y, a.sin() * 0.45), DVec3::ZERO, 1));
        }
        // LivingEntity.aiStep：冰冻
        if self.vitals.frozen >= FREEZE && self.tick_count % 40 == 0 {
            self.harm(w, Cause::Freeze, 1.0);
        }
        self.tick_effects(w);
        self.effect_puffs();
        self.tire_moving(w);
        if self.mortal() && self.alive() {
            self.tick_food(w);
            self.tick_peaceful();
        }
    }

    /// Entity.isInWall：眼睛周围的小方块和会窒息的方块撞上了。
    fn in_wall(&self, w: &impl Blocks) -> bool {
        if self.ask_ext(false, |e| e.no_suffocate()) {
            return false;
        }
        let c = DVec3::new(self.pos.x, self.pos.y + self.eye_height_target() as f64, self.pos.z);
        let h = DVec3::new(WIDTH * 0.4, 5.0e-7, WIDTH * 0.4);
        let b = Aabb::new(c - h, c + h);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        let blocked = |x: i32, y: i32, z: i32| {
            let id = w.block(x, y, z);
            if !reg().state(id).flag(flag::SUFFOCATING) {
                return false;
            }
            let at = DVec3::new(x as f64, y as f64, z as f64);
            crate::collide::solid_boxes(id).iter().any(|q| {
                let f = |i: usize| DVec3::new(q[i] as f64, q[i + 1] as f64, q[i + 2] as f64) + at;
                Aabb::new(f(0), f(3)).intersects(&b)
            })
        };
        (lo.x..=hi.x).any(|x| (lo.z..=hi.z).any(|z| (lo.y..=hi.y).any(|y| blocked(x, y, z))))
    }

    /// Entity.thunderHit。
    pub fn zap(&mut self, view: &dyn View) {
        self.ignite(160);
        self.hurt_in(view, Cause::Lightning, 5.0);
    }

    /// FlarestackTileEntity.tickServer：点着 15 刻，再扣血。
    pub fn flare(&mut self, view: &dyn View, damage: f32) {
        self.ignite(15);
        self.hurt_in(view, Cause::Flarestack, damage);
    }

    fn ignite(&mut self, ticks: i32) {
        // LivingEntity.igniteForTicks
        let ticks = self.vitals.attribute(attribute::BURNING_TIME, 0.0, 1.0).map_or(ticks, |k| (ticks as f64 * k).ceil() as i32);
        self.vitals.fire = self.vitals.fire.max(ticks);
        self.vitals.frozen = 0;
    }

    /// Entity.applyEffectsFromBlocks：身体碰到的格子。
    fn touch_blocks(&mut self, w: &impl Blocks) {
        let before = self.vitals.fire;
        let b = self.bbox().deflate(1.0e-5);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        let moved = (self.pos - self.old_pos).abs();
        let (mut snow, mut fire, mut extinguish) = (false, false, self.water > 0.0 || self.rained);
        // PepperLeavesBlock.stepOn：踩在上面也扎
        let feet = (self.pos - DVec3::Y * 0.2).floor().as_ivec3();
        let mut sting = self.on_ground && reg().block(w.block(feet.x, feet.y, feet.z)).name == "pepper_leaves";
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let id = w.block(x, y, z);
                    match reg().block(id).name {
                        "fire" => fire = true,
                        "campfire" if reg().is(id, "lit", "true") => {
                            self.harm(w, Cause::InFire, 1.0);
                        }
                        "cactus" => {
                            self.harm(w, Cause::Cactus, 1.0);
                        }
                        "sweet_berry_bush" if !reg().is(id, "age", "0") && (moved.x >= 0.003 || moved.z >= 0.003) => {
                            self.harm(w, Cause::BerryBush, 1.0);
                        }
                        "pepper_leaves" => sting = true,
                        // FlarestackBlock.entityInside：上面那格（火口）烫脚
                        "flarestack" if reg().is(id, "slave", "true") => {
                            self.harm(w, Cause::HotFloor, 1.0);
                        }
                        // RazorWireBlockEntity.onEntityCollision：水平速度 /5，扎一下
                        "razor_wire" => {
                            self.delta.x /= 5.0;
                            self.delta.z /= 5.0;
                            self.harm(w, Cause::RazorWire, crate::tech::razor::damage(self.vitals.guard.lower));
                        }
                        "powder_snow" => {
                            extinguish = true;
                            snow |= IVec3::new(x, y, z) == self.pos.floor().as_ivec3();
                        }
                        _ => {}
                    }
                }
            }
        }
        // PepperLeavesBlock.sting：甜浆果丛的伤害 1 点，同一个人 20 刻最多扎一次
        if sting && (self.sting == 0 || self.tick_count + 1 - self.sting >= 20) && self.harm(w, Cause::BerryBush, 1.0) {
            self.sting = self.tick_count + 1;
        }
        let v = &mut self.vitals;
        v.frozen = if snow { (v.frozen + 1).min(FREEZE) } else { (v.frozen - 2).max(0) };
        if fire {
            // BaseFireBlock.fireIgnite
            v.fire += if v.fire < 0 { 1 } else { 1 + (v.rand() * 2.0) as i32 };
            v.frozen = 0;
            if v.fire >= 0 {
                self.ignite(160);
            }
            self.harm(w, Cause::InFire, 1.0);
        }
        if self.lava > 0.0 {
            self.ignite(300);
            if self.harm(w, Cause::Lava, 4.0) {
                self.sound("entity.generic.burn", 0.4, 2.2, 0.2);
            }
        } else if extinguish {
            self.vitals.fire = self.vitals.fire.min(0);
        }
        if before > 0 && self.vitals.fire <= 0 {
            self.sound("entity.generic.extinguish_fire", 0.7, 1.6, 0.4);
        }
        if self.vitals.fire <= 0 && self.vitals.fire <= before {
            self.vitals.fire = -FIRE_IMMUNE;
        }
    }

    fn tick_effects(&mut self, w: &impl Blocks) {
        for i in 0..self.vitals.effects.len() {
            // 模组效果的回调能扣血，扣死的那一下可能把效果表改短
            let Some(&(e, left, amp)) = self.vitals.effects.get(i) else { break };
            let mut keep = true;
            // Java 的 `n >> amp` 只取 amp 的低 5 位；wrapping_shr 一样，等级 ≥ 32 时 debug 构建也不 panic
            let every = |n: i32| n.wrapping_shr(amp as u32) <= 0 || left % n.wrapping_shr(amp as u32) == 0;
            let v = &self.vitals;
            let hurt = v.health < v.max_health();
            match e {
                Effect::Regeneration if every(50) => self.vitals.heal(1.0),
                Effect::Poison if every(25) && self.vitals.health > 1.0 => {
                    self.harm(w, Cause::Magic, 1.0);
                }
                Effect::Hunger => self.tire(0.005 * (amp as f32 + 1.0)),
                // NourishmentEffect：要拿饱和回血的时候让开
                Effect::Nourishment if !(hurt && v.saturation > 0.0) => self.vitals.exhaustion = 0.0,
                // ComfortEffect：每 80 刻，有再生或还有饱和就不管
                Effect::Comfort if left % 80 == 0 && !v.has(Effect::Regeneration) && v.saturation <= 0.0 && hurt => self.vitals.heal(1.0),
                // WarmthEffect：每 20 刻，周围 5×3×5 有点着的方块或火、岩浆、岩浆块
                Effect::Warmth if left % 20 == 0 && hurt && self.near_heat(w) => self.vitals.heal(1.0),
                // VigorEffect：疾跑时饥饿消耗清零
                Effect::Vigor if self.sprinting => self.vitals.exhaustion = 0.0,
                // ArdentHeatEffect：到时间给饥饿 30 秒
                Effect::ArdentHeat if left <= 1 => self.affect(Effect::Hunger, 600, 0),
                // GrassStealthEffect：每 10 刻，蹲在草丛里消耗一点饥饿（别的生物丢目标在客户端）
                Effect::GrassStealth if left % 10 == 0 && self.hidden_in_grass(w) => self.tire(0.1),
                Effect::Mod(n) => keep = self.tick_mod_effect(n, left, amp),
                _ => {}
            }
            if let Some(x) = self.vitals.effects.get_mut(i).filter(|x| x.0 == e) {
                x.1 = if keep { x.1 - 1 } else { 0 };
            }
        }
        self.hidden = self.vitals.has(Effect::GrassStealth) && self.hidden_in_grass(w);
        // EffectEvent.onPlayerTick：炽热时饿空了（饥饿 0、饱和 ≈ 0）就去掉，换成饥饿
        if self.vitals.has(Effect::ArdentHeat) && self.vitals.food <= 0 && self.vitals.saturation <= 0.01 {
            self.vitals.effects.retain(|x| x.0 != Effect::ArdentHeat);
            self.affect(Effect::Hunger, 600, 0);
        }
        // 黄心掉光了效果就没了，效果到时间黄心也没了
        let v = &mut self.vitals;
        let spent = v.absorption <= 0.0;
        v.effects.retain(|x| x.1 > 0 && !(spent && x.0 == Effect::Absorption));
        if !v.has(Effect::Absorption) {
            v.absorption = 0.0;
        }
        v.cap_absorption();
        // 龙血（AdvancedSeasoningHandler.onEntityTick）：上限加了多少就补多少血，只补一次；去掉后血不超过上限
        let bonus = v.blood_bonus();
        if bonus > v.dragon {
            v.heal(bonus - v.dragon);
        }
        v.dragon = bonus;
        v.health = v.health.min(v.max_health());
    }

    /// 森罗酒馆 GrassStealthEffect：蹲着，脚下或头上那格是草丛 / 熟了的庄稼。
    pub fn hidden_in_grass(&self, w: &impl Blocks) -> bool {
        let p = self.pos.floor().as_ivec3();
        self.keys.shift && [p, p + glam::IVec3::Y].iter().any(|q| crate::food::kt::stealth_plant(w.block(q.x, q.y, q.z)))
    }

    /// 温暖效果的热源（kaleidoscope_cookery:warmth_heat_source_blocks + 有 lit=true 的方块）。
    fn near_heat(&self, w: &impl Blocks) -> bool {
        let r = reg();
        let p = self.pos.floor().as_ivec3();
        (-2..=2).any(|x| {
            (-1..=1).any(|y| {
                (-2..=2).any(|z| {
                    let id = w.block(p.x + x, p.y + y, p.z + z);
                    r.is(id, "lit", "true") || matches!(r.block(id).name, "fire" | "soul_fire" | "lava" | "magma_block")
                })
            })
        })
    }

    /// ServerPlayer.checkMovementStatistics。
    fn tire_moving(&mut self, w: &impl Blocks) {
        let d = self.pos - self.old_pos;
        let flat = d.with_y(0.0).length() as f32;
        if self.swimming || self.eye_in_waterlike() {
            self.tire(0.01 * d.length() as f32);
        } else if self.wet() {
            self.tire(0.01 * flat);
        } else if self.on_ground && self.sprinting && !self.on_climbable(w) {
            self.tire(0.1 * flat);
        }
    }

    /// FoodData.tick。
    fn tick_food(&mut self, w: &impl Blocks) {
        use crate::gamerules::Difficulty;
        // 难度和规则 `natural_health_regeneration`（`Level::brief` 抄来的）
        let (difficulty, regen) = (self.world.difficulty, self.world.regen);
        let v = &mut self.vitals;
        if v.exhaustion > 4.0 {
            v.exhaustion -= 4.0;
            if v.saturation > 0.0 {
                v.saturation = (v.saturation - 1.0).max(0.0);
            } else if difficulty != Difficulty::Peaceful {
                v.food = (v.food - 1).max(0);
            }
        }
        let hurt = v.health < v.max_health();
        if regen && v.saturation > 0.0 && hurt && v.food >= 20 {
            v.food_timer += 1;
            if v.food_timer >= 10 {
                let spent = v.saturation.min(6.0);
                v.heal(spent / 6.0);
                v.food_timer = 0;
                self.tire(spent);
            }
        } else if regen && v.food >= 18 && hurt {
            v.food_timer += 1;
            if v.food_timer >= 80 {
                v.heal(1.0);
                v.food_timer = 0;
                self.tire(6.0);
            }
        } else if v.food <= 0 {
            v.food_timer += 1;
            if v.food_timer >= 80 {
                v.food_timer = 0;
                // 饿到几点血为止看难度：简单 10、普通 1、困难饿死
                if v.health > 10.0 || difficulty == Difficulty::Hard || v.health > 1.0 && difficulty == Difficulty::Normal {
                    self.harm(w, Cause::Starve, 1.0);
                }
            }
        } else {
            v.food_timer = 0;
        }
    }

    /// ServerPlayer.tickRegeneration：和平难度每秒回 1 点血和 1 点饱和，每半秒回 1 点饥饿。
    fn tick_peaceful(&mut self) {
        if self.world.difficulty != crate::gamerules::Difficulty::Peaceful || !self.world.regen {
            return;
        }
        let v = &mut self.vitals;
        if self.tick_count % 20 == 0 {
            if v.health < v.max_health() {
                v.heal(1.0);
            }
            if v.saturation < 20.0 {
                v.saturation += 1.0;
            }
        }
        if self.tick_count % 10 == 0 && v.food < 20 {
            v.food += 1;
        }
    }

    /// 紫颂果：在 16 格内随机找个能站的地方（TeleportRandomlyConsumeEffect）。
    pub fn teleport_randomly(&mut self, w: &impl Blocks) {
        for _ in 0..16 {
            let mut r = || (self.vitals.rand() as f64 - 0.5) * 16.0;
            let mut q = DVec3::new(r(), r(), r());
            q += self.pos;
            // 收进世界边界（`LivingEntity.randomTeleport`）
            q = self.border.bounds().clamp(q);
            let (x, z) = (q.x.floor() as i32, q.z.floor() as i32);
            if !w.column_loaded(x, z) {
                continue;
            }
            let bottom = w.height().min_y() as f64;
            while q.y > bottom &&!reg().state(w.block(x, (q.y - 1.0).floor() as i32, z)).flag(flag::BLOCKS_MOTION) {
                q.y -= 1.0;
            }
            if q.y <= bottom {
                continue;
            }
            let b = Aabb::at_feet(q, WIDTH, 1.8);
            let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
            let wet = (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| crate::fluid::fluid_of(w.block(x, y, z)).is_some())));
            if !wet && no_collision(w, &b, Ctx::default()) {
                (self.pos, self.old_pos, self.fall_distance) = (q, q, 0.0);
                self.sound("item.chorus_fruit.teleport", 1.0, 1.0, 0.0);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Keys, Options};
    use std::collections::HashMap;
    use world::{AIR, BlockId, STONE};

    #[derive(Default)]
    struct Flat(HashMap<[i32; 3], BlockId>);
    impl Blocks for Flat {
        fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
            self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    fn with(p: [i32; 3], name: &str) -> Flat {
        Flat(HashMap::from([(p, reg().default_of(name).unwrap())]))
    }
    fn at(y: f64) -> Player {
        Player::new(DVec3::new(0.5, y, 0.5), GameMode::Survival)
    }
    fn run(p: &mut Player, w: &Flat, keys: Keys, n: u32) {
        for _ in 0..n {
            p.tick(w, keys, &Options::default());
            p.live(w);
        }
    }

    /// 等级很高的效果（模组命令可以给到 255）：每刻结算不 panic。
    #[test]
    fn huge_amplifier_no_panic() {
        let w = Flat::default();
        for amp in [31, 32, 40, 127, 255] {
            let mut p = at(64.0);
            for e in [Effect::Regeneration, Effect::Poison, Effect::Absorption, Effect::Hunger] {
                p.affect(e, 40, amp);
            }
            run(&mut p, &w, Keys::default(), 40);
            assert!(p.vitals.health.is_finite());
        }
    }

    /// 食物模组带来的效果：饱腹护盾、温暖、抗性、抗火、跳跃提升、挖掘倍数。
    #[test]
    fn food_effects() {
        let w = Flat::default();
        // 饱腹护盾：伤害全挡，扣 2 倍消耗
        let mut p = at(64.0);
        p.affect(Effect::SatiatedShield, 200, 0);
        p.hurt(Cause::Cactus, 3.0);
        assert_eq!(p.vitals.health, MAX_HEALTH);
        assert!((p.vitals.exhaustion - 6.0 - Cause::Cactus.exhaustion()).abs() < 1e-4 || (p.vitals.exhaustion - 6.0).abs() < 1e-4);
        // 抗性提升 II：减 40%
        let mut p = at(64.0);
        p.affect(Effect::Resistance, 200, 1);
        p.hurt(Cause::Magic, 10.0);
        assert!((p.vitals.health - 14.0).abs() < 1e-4);
        // 抗火：岩浆不疼
        let mut p = at(64.0);
        p.affect(Effect::FireResistance, 200, 0);
        assert!(!p.hurt(Cause::Lava, 4.0));
        // 温暖：旁边有点着的营火，每 20 刻回 1 血
        let w2 = with([1, 64, 0], "campfire");
        let mut p = at(64.0);
        p.vitals.health = 10.0;
        p.vitals.saturation = 0.0;
        p.affect(Effect::Warmth, 41, 0);
        run(&mut p, &w2, Keys::default(), 41);
        assert!(p.vitals.health >= 12.0, "{}", p.vitals.health);
        // 跳跃提升 I：多 0.1，挖掘：急迫 II ×1.4
        let mut p = at(64.0);
        run(&mut p, &w, Keys::default(), 5);
        p.affect(Effect::Haste, 200, 1);
        assert!((p.dig_factor() - 1.4).abs() < 1e-5);
        p.affect(Effect::MiningFatigue, 200, 0);
        assert!((p.dig_factor() - 0.42).abs() < 1e-5);
    }

    /// 3 格不疼，4 格 1 点，10 格 7 点，23 格死；干草垫着只剩两成，水里不疼，创造不疼。
    #[test]
    fn falling() {
        let w = Flat::default();
        let lost = |w: &Flat, h: f64| {
            let mut p = at(64.0 + h);
            p.vitals.food = 10; // 不自动回血
            run(&mut p, w, Keys::default(), 80);
            (20.0 - p.vitals.health, p.vitals.dead)
        };
        assert_eq!(lost(&w, 3.0).0, 0.0);
        assert_eq!(lost(&w, 4.0).0, 1.0);
        assert_eq!(lost(&w, 10.0).0, 7.0);
        assert_eq!(lost(&w, 23.0).1.as_deref(), Some("death.fell.accident.generic"));
        assert_eq!(lost(&with([0, 63, 0], "hay_block"), 23.0).0, 4.0);
        assert_eq!(lost(&with([0, 63, 0], "water"), 20.0).0, 0.0);
        let mut p = at(100.0);
        p.mode = GameMode::Creative;
        run(&mut p, &w, Keys::default(), 100);
        assert_eq!(p.vitals.health, 20.0);
    }

    /// 岩浆每 10 刻 4 点；出来后还在烧，水能灭。
    #[test]
    fn lava_and_fire() {
        let mut w = Flat::default();
        for x in -2..3 {
            for z in -2..3 {
                w.0.insert([x, 64, z], reg().default_of("lava").unwrap());
            }
        }
        let mut p = at(64.0);
        p.vitals.food = 10;
        run(&mut p, &w, Keys::default(), 12);
        assert_eq!((p.vitals.health, p.vitals.fire), (12.0, 300));
        run(&mut p, &Flat::default(), Keys::default(), 45);
        assert!(p.vitals.fire > 200 && p.vitals.health < 12.0);
        p.sounds.clear();
        run(&mut p, &with([0, 64, 0], "water"), Keys::default(), 2);
        assert!(p.vitals.fire < 0 && p.sounds.iter().any(|s| s.0.contains("extinguish")));
    }

    /// 憋气 16 秒，之后每秒 2 点；头埋在石头里每半秒 1 点。
    #[test]
    fn drowning_and_suffocating() {
        let mut w = Flat::default();
        for y in 64..72 {
            for x in -1..2 {
                for z in -1..2 {
                    w.0.insert([x, y, z], reg().default_of("water").unwrap());
                }
            }
        }
        let down = Keys { shift: true, ..Default::default() };
        let mut p = at(64.0);
        p.vitals.food = 10;
        run(&mut p, &w, down, 319);
        assert_eq!(p.vitals.health, 20.0);
        run(&mut p, &w, down, 2);
        assert_eq!(p.vitals.health, 18.0);
        let mut p = at(60.0);
        p.vitals.food = 10;
        for _ in 0..21 {
            p.live(&Flat::default());
        }
        assert_eq!(p.vitals.health, 17.0);
    }

    /// 饱腹回血、饿到半颗心、食物和效果、饿了不能疾跑。
    #[test]
    fn hunger() {
        let w = Flat::default();
        let mut p = at(64.0);
        p.vitals.health = 10.0;
        run(&mut p, &w, Keys::default(), 11);
        assert!(p.vitals.health > 10.5);
        let mut p = at(64.0);
        (p.vitals.food, p.vitals.saturation) = (0, 0.0);
        run(&mut p, &w, Keys::default(), 80 * 25);
        assert_eq!((p.vitals.health, p.alive()), (1.0, true));
        p.consume("bread", &food("bread").unwrap());
        assert_eq!((p.vitals.food, p.vitals.saturation), (5, 5.0));
        p.consume("golden_apple", &food("golden_apple").unwrap());
        assert_eq!((p.vitals.food, p.vitals.absorption, p.vitals.effects.len()), (9, 4.0, 2));
        // 再生 II：100 刻回 4 点；黄心先挨打
        run(&mut p, &w, Keys::default(), 100);
        assert_eq!(p.vitals.health, 5.0);
        p.hurt(Cause::Cactus, 3.0);
        assert_eq!((p.vitals.health, p.vitals.absorption), (5.0, 1.0));
        let go = Keys { forward: true, sprint: true, ..Default::default() };
        p.vitals.food = 6;
        run(&mut p, &w, go, 5);
        assert!(!p.sprinting);
        p.vitals.food = 7;
        run(&mut p, &w, go, 5);
        assert!(p.sprinting && p.vitals.exhaustion > 0.0);
    }
}
