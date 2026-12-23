//! 场景测试：ls-spooky-foods 能力（openspec 变更 mod-item-blockentity，
//! 规格 `openspec/changes/mod-item-blockentity/specs/ls-spooky-foods/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 模组列表、创造模式物品页、jar 资源、按住使用键吃、吃完换成的物品这些场景在 client，不在本文件。
//!
//! 约定：
//! - 全局注册表和物品行为表由 [`install`] 在本测试二进制里装一次（`modtest::install_mods(&[&ls_spooky_foods::MOD])`）；
//! - 吃完走 `sim::item_behavior::settle`（加饥饿值和饱和、调物品行为，返回交出的命令不执行），
//!   测试里把返回的 `Cmd::Potion` 用 `Player::affect` 加到玩家身上，再看 `vitals.effects`；
//! - 期望值一律来自规格和 jar 里过程类的字节码，写死在本文件里，不从 `ls_spooky_foods::table` 读
//!   （只抄过程类名），这样 table 写错能抓出来。

use modapi::{BlockId, DVec3, Effect, reg};
use modtest::sim::hooks::Cmd;
use modtest::sim::item_behavior::settle;
use modtest::sim::level::Level;
use modtest::sim::player::{GameMode, Player};

// ---------------- 辅助 ----------------

/// 规格里的 14 个物品（不带前缀）。
const NAMES: [&str; 14] = [
    "ashen_apple",
    "creeper_cake",
    "ender_egg",
    "fireball_lollipop",
    "frozen_rotten_flesh",
    "magma_cookie",
    "mud_bread",
    "phantom_ghast_drink",
    "rotten_apple",
    "sculk_steak",
    "skeleton_bone_broth",
    "slimy_honeycomb",
    "spider_eye_soup",
    "spoiled_chicken_bowl",
];

/// 装上只有 Spooky Foods 的全局注册表，一个进程只装一次；装不上时 panic。
fn install() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&ls_spooky_foods::MOD])) {
        panic!("装不上 Spooky Foods：{e}");
    }
}

/// `ls_spooky_foods:<name>` 的物品编号；查不到时 panic。
fn item(name: &str) -> BlockId {
    install();
    let full = format!("ls_spooky_foods:{name}");
    reg().item(&full).unwrap_or_else(|| panic!("查不到物品 {full}"))
}

/// 生存玩家，饥饿值和饱和按给的设。
fn player(food: i32, saturation: f32) -> Player {
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    p.vitals.food = food;
    p.vitals.saturation = saturation;
    p.vitals.effects.clear();
    p
}

/// 吃完一个：settle，再把交出的药水效果命令加到玩家身上。交出药水效果以外的命令时 panic（规格：别的分支没移植）。
fn eat(p: &mut Player, it: BlockId, lv: &mut Level) {
    for c in settle(p, it, lv) {
        match c {
            Cmd::Potion(e, t, a) => p.affect(e, t, a),
            other => panic!("吃完交出了药水效果以外的命令：{other:?}"),
        }
    }
}

/// 身上有没有这一条效果（种类、剩余刻、amplifier 都一样）。
fn has(p: &Player, e: Effect, t: i32, a: u8) -> bool {
    p.vitals.effects.iter().any(|x| x.0 == e && x.1 == t && x.2 == a)
}

// ---------------- 模组和物品注册 ----------------

// ls-spooky-foods / 模组和物品注册 / 14 个物品都查得到
#[test]
fn fourteen_items_registered() {
    for n in NAMES {
        item(n);
    }
    let ours: Vec<&str> = reg().items.iter().filter(|i| i.ident.namespace() == "ls_spooky_foods").map(|i| i.ident.as_str()).collect();
    assert_eq!(ours.len(), 14, "ls_spooky_foods: 命名空间下应正好 14 个物品，实际：{ours:?}");
}

// ls-spooky-foods / 模组和物品注册 / 最多叠多少
#[test]
fn max_stack_sizes() {
    let one = ["creeper_cake", "phantom_ghast_drink", "skeleton_bone_broth", "spider_eye_soup", "spoiled_chicken_bowl"];
    for n in NAMES {
        let want = if one.contains(&n) {
            1
        } else if n == "ender_egg" {
            16
        } else {
            64
        };
        let it = item(n); // 先装注册表，再取 reg()
        let got = reg().item_of(it).unwrap().max_stack;
        assert_eq!(got, want, "{n} 最多叠多少");
    }
}

// ---------------- 食物数值 ----------------

// ls-spooky-foods / 食物数值 / 营养和饱和系数
#[test]
fn nutrition_and_saturation_modifier() {
    let want: [(&str, i32, f32); 14] = [
        ("ashen_apple", 4, 1.2),
        ("creeper_cake", 14, 5.0),
        ("ender_egg", 5, 1.5),
        ("fireball_lollipop", 4, 0.7),
        ("frozen_rotten_flesh", 4, 0.8),
        ("magma_cookie", 3, 0.6),
        ("mud_bread", 6, 5.5),
        ("phantom_ghast_drink", 3, 0.8),
        ("rotten_apple", 2, 0.8),
        ("sculk_steak", 12, 12.0),
        ("skeleton_bone_broth", 6, 7.2),
        ("slimy_honeycomb", 4, 1.0),
        ("spider_eye_soup", 4, 1.2),
        ("spoiled_chicken_bowl", 4, 0.8),
    ];
    for (n, nutrition, modifier) in want {
        let it = item(n); // 先装注册表，再取 reg()
        let f = reg().item_of(it).unwrap().food.unwrap_or_else(|| panic!("{n} 没有食物数值"));
        assert_eq!(f.food.nutrition, nutrition, "{n} 的营养");
        assert!((f.food.saturation_modifier - modifier).abs() < 1e-6, "{n} 的饱和系数应是 {modifier}，实际 {}", f.food.saturation_modifier);
    }
}

// ls-spooky-foods / 食物数值 / 吃岩浆曲奇
#[test]
fn eat_magma_cookie() {
    let it = item("magma_cookie");
    let mut lv = Level::new(1);
    let mut p = player(10, 0.0);
    eat(&mut p, it, &mut lv);
    assert_eq!(p.vitals.food, 13, "饥饿值");
    assert!((p.vitals.saturation - 3.6).abs() < 1e-4, "饱和应是 3.6，实际 {}", p.vitals.saturation);
}

// ls-spooky-foods / 食物数值 / 吃幽匿牛排时饱和封顶
#[test]
fn eat_sculk_steak_saturation_capped() {
    let it = item("sculk_steak");
    let mut lv = Level::new(1);
    let mut p = player(0, 0.0);
    eat(&mut p, it, &mut lv);
    assert_eq!(p.vitals.food, 12, "饥饿值");
    assert!((p.vitals.saturation - 12.0).abs() < 1e-4, "饱和应是 12，实际 {}", p.vitals.saturation);
}

// ---------------- 吃完得到的药水效果 ----------------

// ls-spooky-foods / 吃完得到的药水效果 / 灰烬苹果给抗火
#[test]
fn ashen_apple_gives_fire_resistance() {
    let it = item("ashen_apple");
    let mut lv = Level::new(1);
    let mut p = player(10, 0.0);
    eat(&mut p, it, &mut lv);
    assert!(has(&p, Effect::FireResistance, 400, 1), "应有抗火 400 刻 amplifier 1，实际：{:?}", p.vitals.effects);
}

// ls-spooky-foods / 吃完得到的药水效果 / 灰烬苹果三成概率中毒
#[test]
fn ashen_apple_poison_thirty_percent() {
    let it = item("ashen_apple");
    let mut lv = Level::new(12345);
    let mut p = player(10, 0.0);
    let mut poisoned = 0;
    for i in 0..1000 {
        p.vitals.effects.clear();
        p.vitals.food = 10;
        eat(&mut p, it, &mut lv);
        if let Some(x) = p.vitals.effects.iter().find(|x| x.0 == Effect::Poison) {
            assert_eq!((x.1, x.2), (140, 1), "第 {i} 次中毒应是 140 刻 amplifier 1");
            poisoned += 1;
        }
    }
    assert!((240..=360).contains(&poisoned), "1000 次里中毒 {poisoned} 次，应在 240..=360");
}

// ls-spooky-foods / 吃完得到的药水效果 / 苦力怕蛋糕给抗性提升
#[test]
fn creeper_cake_gives_resistance() {
    let it = item("creeper_cake");
    let mut lv = Level::new(1);
    let mut p = player(0, 0.0);
    eat(&mut p, it, &mut lv);
    assert!(has(&p, Effect::Resistance, 60, 10), "应有抗性提升 60 刻 amplifier 10，实际：{:?}", p.vitals.effects);
}

// ls-spooky-foods / 吃完得到的药水效果 / 幽匿牛排给生命恢复
#[test]
fn sculk_steak_gives_regeneration() {
    let it = item("sculk_steak");
    let mut lv = Level::new(1);
    let mut p = player(0, 0.0);
    eat(&mut p, it, &mut lv);
    assert!(has(&p, Effect::Regeneration, 200, 0), "应有生命恢复 200 刻 amplifier 0，实际：{:?}", p.vitals.effects);
}

// ls-spooky-foods / 吃完得到的药水效果 / 14 个物品的必得效果和对照表一致
#[test]
fn guaranteed_effects_match_table() {
    use Effect::*;
    // (物品, 必得效果 (效果, 刻, amplifier), 出自 jar 里哪个过程类)。数值照字节码，概率小于 1 的不算必得。
    let table: [(&str, &[(Effect, i32, u8)], &str); 14] = [
        ("spider_eye_soup", &[(NightVision, 400, 1), (Poison, 140, 1)], "SpiderEyeSoupPlayerFinishesUsingItemProcedure"),
        ("creeper_cake", &[(Resistance, 60, 10)], "CreeperCakePlayerFinishesUsingItemProcedure"),
        ("rotten_apple", &[(Hunger, 220, 1), (Nausea, 140, 1), (Resistance, 500, 0)], "RottenApplePlayerFinishesUsingItemProcedure"),
        ("slimy_honeycomb", &[(Slowness, 240, 0), (JumpBoost, 440, 1)], "SlimyHoneycombPlayerFinishesUsingItemProcedure"),
        // 过程类只有概率生成骷髅（没移植），没有药水效果
        ("skeleton_bone_broth", &[], "SkeletonBoneBrothPlayerFinishesUsingItemProcedure"),
        // 另有 30% 中毒 140 刻 amplifier 1（概率效果，不算必得，允许多出它）
        ("ashen_apple", &[(FireResistance, 400, 1)], "AshenApplePlayerFinishesUsingItemProcedure"),
        ("magma_cookie", &[(FireResistance, 540, 1)], "MagmaCookiePlayerFinishesUsingItemProcedure"),
        ("frozen_rotten_flesh", &[(Resistance, 340, 1)], "FrozenRottenFleshPlayerFinishesUsingItemProcedure"),
        // 字节码里还有虚弱 700 刻 amplifier 0：引擎没有虚弱，没移植
        ("mud_bread", &[(Haste, 340, 1)], "MudbreadeatingfinshedProcedure"),
        ("spoiled_chicken_bowl", &[(Poison, 100, 0), (Hunger, 140, 0), (Strength, 600, 0)], "SpoiledChickenBowlEatingfinishedProcedure"),
        ("ender_egg", &[(NightVision, 800, 1)], "EnderEggEatingFinishedProcedure"),
        ("phantom_ghast_drink", &[(SlowFalling, 800, 1), (Hunger, 200, 0), (Regeneration, 240, 0)], "PhantomGhastDrinkfinishedeatingProcedure"),
        ("fireball_lollipop", &[(FireResistance, 1000, 1), (Speed, 800, 1)], "FireballLollipopFinishedEatingProcedure"),
        ("sculk_steak", &[(NightVision, 800, 1), (Regeneration, 200, 0)], "SculkSteakFinishedEatingProcedure"),
    ];
    let mut lv = Level::new(1);
    let mut bad = Vec::new();
    for (n, want, procedure) in table {
        let it = item(n);
        let mut p = player(0, 0.0);
        eat(&mut p, it, &mut lv);
        let mut got = p.vitals.effects.clone();
        if n == "ashen_apple" {
            got.retain(|x| *x != (Poison, 140, 1));
        }
        let missing: Vec<_> = want.iter().filter(|w| !got.contains(w)).collect();
        let extra: Vec<_> = got.iter().filter(|g| !want.contains(g)).collect();
        if !missing.is_empty() || !extra.is_empty() {
            bad.push(format!("{n}（{procedure}）：少了 {missing:?}，多了 {extra:?}"));
        }
    }
    assert!(bad.is_empty(), "和对照表不一致：\n{}", bad.join("\n"));
}
