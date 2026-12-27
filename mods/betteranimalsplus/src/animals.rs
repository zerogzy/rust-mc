//! 十二种动物：类型、属性、刷怪蛋，和行为用的数值。
//!
//! 照抄 Better Animals Plus 1.21.1 common/entity/Entity{Deer,Reindeer,Gazelle,Boar,BearNeutral,BlackBear,FeralWolf,Coyote,Badger,Squirrel,Pheasant,Turkey}.java
//! 的属性和 Goal 参数
//! 改动：行为走引擎自带的那套，Goal 的速度、距离写成 [`Spec`] 里的数。

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Fodder, Hostile, ItemProps, Kind, Mob, MobCategory, Registrar, Shy, Sounds, Spec, Tame, Voice, Wild};

/// 一种动物。`spec` 里的名字、尺寸、血、速度、伤害、食物不看，用这里的。
pub struct Animal {
    pub name: &'static str,
    size: [f32; 2],
    hp: f64,
    speed: f64,
    damage: f64,
    food: &'static [&'static str],
    sounds: Sounds,
    wild: Wild,
}

const WILD: Wild = Wild::DEFAULT;
/// 没有自己的叫声，只有受伤的闷响。
const QUIET: Sounds = sounds("", "entity.generic.hurt", "entity.generic.hurt");
const BIRD: Sounds = sounds("", "entity.chicken.hurt", "entity.chicken.death");
const PIG: Sounds = sounds("entity.pig.ambient", "entity.pig.hurt", "entity.pig.death");
const WOLF: Sounds = sounds("entity.wolf.ambient", "entity.wolf.hurt", "entity.wolf.death");
const BEAR: Sounds = Sounds { baby_ambient: "entity.polar_bear.ambient_baby", ..sounds("entity.polar_bear.ambient", "entity.polar_bear.hurt", "entity.polar_bear.death") };

const fn sounds(ambient: &'static str, hurt: &'static str, death: &'static str) -> Sounds {
    Sounds { ambient, baby_ambient: "", hurt, death }
}

/// 脚步声、音量；平常、受伤、死的叫声在 [`Sounds`] 里。
const fn steps(step: &'static str, volume: f32) -> Voice {
    Voice { step, volume, ..Spec::WILD.voice }
}

/// 野狼、郊狼：有仇人时低吼，驯服了的喘气、伤重时呜咽。
const FERAL_V: Voice = Voice { angry: "entity.wolf.growl", whine: "entity.wolf.whine", tame: "entity.wolf.pant", ..steps("entity.wolf.step", 0.4) };
const COYOTE_V: Voice = Voice { angry: "entity.wolf.growl", ..steps("entity.wolf.step", 0.4) };

const HERBS: &[&str] = &["minecraft:apple", "minecraft:golden_apple", "minecraft:carrot", "minecraft:golden_carrot", "minecraft:wheat"];
const ROOTS: &[&str] = &["minecraft:carrot", "minecraft:potato", "minecraft:beetroot"];
const FISH: &[&str] = &["minecraft:salmon", "minecraft:cod"];
const PUMPKIN: &[&str] = &["minecraft:pumpkin_seeds"];
const MEAT: &[&str] = &[
    "minecraft:beef", "minecraft:cooked_beef", "minecraft:porkchop", "minecraft:cooked_porkchop", "minecraft:mutton", "minecraft:cooked_mutton", "minecraft:chicken", "minecraft:cooked_chicken",
    "minecraft:rotten_flesh", "betteranimalsplus:venison_raw", "betteranimalsplus:venison_cooked", "betteranimalsplus:pheasant_raw", "betteranimalsplus:pheasant_cooked",
    "betteranimalsplus:turkey_leg_raw", "betteranimalsplus:turkey_leg_cooked",
];
/// 驯鹿跟马一样喂。
const HORSE_FODDER: &[Fodder] = &[("minecraft:sugar", 1.0, 600), ("minecraft:wheat", 2.0, 400), ("minecraft:apple", 3.0, 1200), ("minecraft:hay_block", 20.0, 3600)];

/// 野狼的花色，也是皮毛和掉落表的名字。
pub const FERAL: [&str; 6] = ["black", "snowy", "timber", "arctic", "brown", "red"];
/// 黑熊的花色。
pub const BLACK_BEAR: [&str; 2] = ["black", "kermode"];

/// 八分之一是白的（科莫德熊）。
fn bear_coat(_: bool, n: &mut dyn FnMut(u32) -> u32) -> u8 {
    (n(8) == 0) as u8
}

/// 雪地里的是雪狼、白狼，别处是黑、丛林、棕、红。
fn wolf_coat(cold: bool, n: &mut dyn FnMut(u32) -> u32) -> u8 {
    [[0, 2, 4, 5], [1, 3, 1, 3]][cold as usize][n(4) as usize]
}

fn bear_loot(m: &Mob) -> &'static str {
    ["blackbear_black", "blackbear_kermode"][m.variant as usize % 2]
}

fn wolf_loot(m: &Mob) -> &'static str {
    ["feralwolf_black", "feralwolf_snowy", "feralwolf_timber", "feralwolf_arctic", "feralwolf_brown", "feralwolf_red"][m.variant as usize % 6]
}

pub static ANIMALS: [Animal; 12] = [
    Animal {
        name: "deer", size: [1.2, 1.6], hp: 15.0, speed: 0.45, damage: 0.0, food: HERBS, sounds: QUIET,
        wild: Wild {
            spec: Spec { stroll: 0.45, panic: 0.65, tempt: 0.45, parent: 0.5, shy: Some(Shy { range: 20.0, far: 0.55, near: 0.7 }), graze: true, variants: 4, herd: [1, 4], ..Spec::WILD },
            ..WILD
        },
    },
    Animal {
        name: "reindeer", size: [1.396, 1.8], hp: 53.0, speed: 0.225, damage: 0.0, food: &["minecraft:golden_apple", "minecraft:golden_carrot"],
        sounds: sounds("entity.horse.ambient", "entity.horse.hurt", "entity.horse.death"),
        wild: Wild {
            spec: Spec {
                stroll: 0.7, panic: 1.2, parent: 1.0, graze: true, safe_fall: 6.0, fall: 0.5, variants: 4, herd: [1, 4], voice: steps("entity.horse.step", 0.8), step: 1.0, ride: true,
                fodder: HORSE_FODDER, ..Spec::WILD
            },
            ..WILD
        },
    },
    Animal {
        name: "gazelle", size: [1.0, 1.5], hp: 15.0, speed: 0.45, damage: 0.0, food: HERBS, sounds: QUIET,
        wild: Wild {
            spec: Spec {
                stroll: 0.45, panic: 0.65, tempt: 0.45, parent: 0.5, shy: Some(Shy { range: 20.0, far: 0.55, near: 0.7 }), graze: true, safe_fall: 8.0, variants: 5, herd: [1, 4], alike: true,
                ..Spec::WILD
            },
            ..WILD
        },
    },
    Animal {
        name: "boar", size: [0.9, 0.9], hp: 12.0, speed: 0.38, damage: 3.5, food: ROOTS, sounds: PIG,
        wild: Wild {
            spec: Spec { stroll: 0.6, parent: 0.8, chase: 0.85, variants: 3, herd: [1, 4], voice: steps("entity.pig.step", 1.0), pack: true, knock: 0.8, kin: Some(Kind::Pig), ..Spec::WILD },
            ..WILD
        },
    },
    Animal {
        name: "brownbear", size: [2.0, 2.0], hp: 30.0, speed: 0.3, damage: 6.0, food: FISH, sounds: BEAR,
        wild: Wild {
            spec: Spec { stroll: 0.7, parent: 1.0, chase: 1.25, herd: [1, 2], voice: steps("entity.polar_bear.step", 1.0), step: 1.0, hostile: Hostile::Cubs, rears: true, ..Spec::WILD },
            prey: &["betteranimalsplus:deer", "minecraft:pig", "minecraft:fox", "minecraft:chicken", "betteranimalsplus:pheasant"],
            ..WILD
        },
    },
    Animal {
        name: "blackbear", size: [2.0, 1.5], hp: 30.0, speed: 0.3, damage: 6.0, food: FISH, sounds: BEAR,
        wild: Wild {
            spec: Spec {
                stroll: 0.7, parent: 1.0, chase: 1.25, variants: 2, coat: Some(bear_coat), herd: [1, 2], voice: steps("entity.polar_bear.step", 1.0), step: 1.0, hostile: Hostile::Cubs, rears: true,
                ..Spec::WILD
            },
            prey: &["minecraft:chicken", "betteranimalsplus:pheasant", "minecraft:fox"],
            loot: Some(bear_loot),
            ..WILD
        },
    },
    Animal {
        name: "feralwolf", size: [1.35, 1.5], hp: 10.0, speed: 0.3, damage: 5.0, food: MEAT, sounds: WOLF,
        wild: Wild {
            spec: Spec {
                parent: 1.1, chase: 1.1, variants: 6, coat: Some(wolf_coat), herd: [1, 6], voice: FERAL_V, hostile: Hostile::Near, pack: true, leaps: true,
                tame: Some(Tame { hp: 30.0, bait: &["minecraft:bone"], chance: 0.15, by_day: false }), ..Spec::WILD
            },
            prey: &["minecraft:sheep", "minecraft:chicken", "betteranimalsplus:deer"],
            loot: Some(wolf_loot),
            ..WILD
        },
    },
    Animal {
        name: "coyote", size: [0.8, 0.9], hp: 10.0, speed: 0.3, damage: 5.0,
        food: &["minecraft:chicken", "minecraft:cooked_chicken", "betteranimalsplus:pheasant_raw", "betteranimalsplus:pheasant_cooked"], sounds: WOLF,
        wild: Wild {
            spec: Spec {
                parent: 1.1, chase: 1.1, herd: [1, 6], voice: COYOTE_V, hostile: Hostile::Night, pack: true, leaps: true,
                tame: Some(Tame { hp: 30.0, bait: &[], chance: 1.0 / 3.0, by_day: true }), ..Spec::WILD
            },
            prey: &["minecraft:chicken", "betteranimalsplus:pheasant"],
            ..WILD
        },
    },
    Animal {
        name: "badger", size: [0.8, 0.8], hp: 12.0, speed: 0.4, damage: 2.5, food: &["minecraft:carrot", "minecraft:beetroot"], sounds: QUIET,
        wild: Wild {
            spec: Spec { stroll: 0.4, parent: 0.5, chase: 0.8, variants: 3, herd: [1, 2], voice: steps("", 1.0), digs: true, ..Spec::WILD },
            prey: &["minecraft:chicken", "betteranimalsplus:pheasant"],
            ..WILD
        },
    },
    Animal {
        name: "squirrel", size: [0.5, 0.5], hp: 4.5, speed: 0.5, damage: 0.0, food: &["minecraft:wheat_seeds"], sounds: QUIET,
        wild: Wild {
            spec: Spec {
                stroll: 0.4, panic: 0.72, tempt: 0.5, parent: 0.5, shy: Some(Shy { range: 10.0, far: 0.55, near: 0.7 }), safe_fall: f32::MAX, variants: 3, herd: [1, 3], voice: steps("", 0.6),
                climbs: true, ..Spec::WILD
            },
            ..WILD
        },
    },
    Animal {
        name: "pheasant", size: [1.0, 1.0], hp: 4.0, speed: 0.25, damage: 0.0, food: PUMPKIN, sounds: BIRD,
        wild: Wild {
            spec: Spec {
                panic: 1.4, tempt: 1.0, parent: 1.1, egg: Some("betteranimalsplus:pheasant_egg"), safe_fall: f32::MAX, variants: 2, herd: [1, 3], voice: steps("entity.chicken.step", 1.0), ..Spec::WILD
            },
            ..WILD
        },
    },
    Animal {
        name: "turkey", size: [1.0, 1.0], hp: 6.5, speed: 0.25, damage: 1.0, food: PUMPKIN, sounds: BIRD,
        wild: Wild {
            spec: Spec {
                panic: 1.4, tempt: 1.0, parent: 1.1, chase: 1.1, egg: Some("betteranimalsplus:turkey_egg"), safe_fall: f32::MAX, variants: 4, herd: [1, 3], voice: steps("entity.chicken.step", 1.0),
                fickle: true, ..Spec::WILD
            },
            ..WILD
        },
    },
];

/// 注册十二种类型、属性、刷怪蛋（蛋放进原版的刷怪蛋页），返回名字和类型。
pub fn register(r: &mut Registrar) -> Vec<(&'static str, EntityKey)> {
    let mut all = Vec::new();
    for a in &ANIMALS {
        let class = EntityClass::animal().food(a.food).sounds(a.sounds).wild(a.wild);
        let key = r.entity_type(a.name, EntityTypeBuilder::of(class, MobCategory::Creature).sized(a.size[0], a.size[1]));
        let attributes = AttributeSupplier::animal().add(Attribute::MaxHealth, a.hp).add(Attribute::MovementSpeed, a.speed).add(Attribute::AttackDamage, a.damage);
        r.entity_attributes(key, attributes);
        let egg = r.spawn_egg_item(&format!("{}_spawn_egg", a.name), ItemProps::of(), key);
        r.creative_tab_accept("minecraft:spawn_eggs", egg);
        all.push((a.name, key));
    }
    all
}
