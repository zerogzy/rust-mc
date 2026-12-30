//! 场景测试：滞留药水留下的药水云（openspec 变更 vanilla-extra-thrown-potions，specs/area-effect-cloud/spec.md）。
//!
//! 「存了再读」「另一个客户端看到」在 `crates/client/src/scenario_vanilla_extra.rs`。期望值抄自 26.3 `AreaEffectCloud`、`ThrownLingeringPotion`。

use crate::potions::{Flat, assert_on_me, filled, inst, item, potion};
use crate::effect_behaviour::blow_up;
use crate::thrown_potions::{SPOT, field, join_as, on_mob, smash, tick};
use crate::vanilla_extra::kind;
use game::Game;
use glam::{DVec3, IVec3};
use modapi::{Attribute, Cloud, PotionContents};
use modtest::sim;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::GameMode;
use world::STONE;

/// `AreaEffectCloud.setRadiusPerTick(-3 / 600)`
const SHRINK: f32 = 3.0 / 600.0;

/// 一朵刚留下的云，还没走过。
fn put(g: &mut Game, at: DVec3, potion: &str) {
    g.lv.clouds.push(Cloud::lingering(at, filled("lingering_potion", potion), 0));
}

fn run(g: &mut Game, w: &mut Flat, n: u32) {
    for _ in 0..n {
        tick(g, w);
    }
}

#[track_caller]
fn assert_radius(g: &Game, want: f32) {
    let [c] = &g.lv.clouds[..] else { panic!("应正好有一朵云：{:?}", g.lv.clouds) };
    assert!((c.radius - want).abs() < 1e-3, "半径是 {}，应是 {want}", c.radius);
}

// area-effect-cloud / 滞留药水留下云 / 留下云
#[test]
fn leaves_a_cloud() {
    let (mut g, mut w) = field();
    let bottle = filled("lingering_potion", "swiftness");
    // 碎的那一刻才有，再走的那一刻是它的第一刻
    smash(&mut g, &mut w, bottle.clone(), SPOT);
    let [c] = &g.lv.clouds[..] else { panic!("应正好有一朵云：{:?}", g.lv.clouds) };
    assert!(c.pos.distance(SPOT) < 0.01, "在碎的地方：{}", c.pos);
    assert_eq!((c.radius, c.age, c.waiting(), c.item.clone()), (3.0, 1, true, bottle));
    // 迅捷 3402751（MobEffects）
    assert_eq!(c.color() & 0xFF_FFFF, 3_402_751);
    run(&mut g, &mut w, 8);
    assert_radius(&g, 3.0);
    run(&mut g, &mut w, 1);
    assert_radius(&g, 3.0 - SHRINK);
    run(&mut g, &mut w, 10);
    assert_radius(&g, 3.0 - SHRINK * 11.0);
}

// area-effect-cloud / 滞留药水留下云（需求正文：砸中生物的在它脚下；水瓶、没有效果的不留云）
#[test]
fn under_whoever_was_hit() {
    let (mut g, mut w) = field();
    let cow = g.mobs.spawn(Kind::Cow, SPOT, false, false);
    // 砸在牛背上偏一边
    smash(&mut g, &mut w, filled("lingering_potion", "swiftness"), SPOT + DVec3::new(0.3, 1.4, 0.0));
    let feet = g.mobs.get(cow).unwrap().pos;
    let [c] = &g.lv.clouds[..] else { panic!("应正好有一朵云：{:?}", g.lv.clouds) };
    assert!(c.pos.distance(feet) < 0.1, "应在牛脚下 {feet}：{}", c.pos);

    for name in ["water", "awkward"] {
        let (mut g, mut w) = field();
        smash(&mut g, &mut w, filled("lingering_potion", name), SPOT);
        assert!(g.lv.clouds.is_empty(), "{name} 不留云");
    }
}

// area-effect-cloud / 滞留药水留下云 / 自己散掉
#[test]
fn fades_away() {
    let (mut g, mut w) = field();
    put(&mut g, SPOT, "swiftness");
    // 第 10 刻起每刻缩 0.005，缩 500 次到 0.5，单精度算出来是 0.49998，小于 0.5：第 509 刻没
    run(&mut g, &mut w, 508);
    assert_radius(&g, 3.0 - SHRINK * 499.0);
    run(&mut g, &mut w, 1);
    assert!(g.lv.clouds.is_empty(), "{:?}", g.lv.clouds);
    // 不缩的到期限才没：等的 10 刻加 600 刻
    put(&mut g, SPOT, "swiftness");
    g.lv.clouds[0].radius_per_tick = 0.0;
    run(&mut g, &mut w, 609);
    assert_radius(&g, 3.0);
    run(&mut g, &mut w, 1);
    assert!(g.lv.clouds.is_empty());
}

// area-effect-cloud / 云起作用 / 等的时候不起作用
#[test]
fn waits_first() {
    let (mut g, mut w) = field();
    let at = g.player.pos;
    put(&mut g, at, "swiftness");
    run(&mut g, &mut w, 9);
    assert!(g.player.vitals.effects.is_empty());
    assert_radius(&g, 3.0);
}

// area-effect-cloud / 云起作用 / 用一次缩一圈
#[test]
fn shrinks_when_used() {
    let (mut g, mut w) = field();
    let at = g.player.pos;
    put(&mut g, at, "swiftness");
    run(&mut g, &mut w, 10);
    // 3600 刻的四分之一
    assert_on_me(&g, "speed", 900, 0);
    assert_radius(&g, 3.0 - SHRINK - 0.5);
    run(&mut g, &mut w, 5);
    assert_radius(&g, 3.0 - SHRINK * 6.0 - 0.5);
}

/// 围住 (8, 64, 8) 这一格，里面的走不开。
pub(crate) fn pen(w: &mut Flat) {
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        for y in 64..67 {
            w.0.insert((IVec3::new(8, y, 8) + d).to_array(), STONE);
        }
    }
}

// area-effect-cloud / 云起作用（需求正文：圈里的生物；在场的只有旁观的玩家时照样，旁观的不算）
#[test]
fn works_with_only_a_spectator_around() {
    let (mut g, mut w) = field();
    g.player.set_mode(GameMode::Spectator);
    g.player.pos = SPOT;
    pen(&mut w);
    let cow = g.mobs.spawn(Kind::Cow, SPOT, false, false);
    put(&mut g, SPOT, "swiftness");
    // 第 10 刻给，牛身上下一刻才有
    run(&mut g, &mut w, 11);
    assert!(on_mob(&g, cow, "speed").is_some(), "牛有迅捷");
    assert!(g.player.vitals.effects.is_empty(), "旁观的没有");
    assert_eq!(g.lv.clouds[0].uses, 1);
    assert_radius(&g, 3.0 - SHRINK * 2.0 - 0.5);
}

// area-effect-cloud / 云起作用 / 隔 20 刻再给
#[test]
fn every_twenty_ticks() {
    let (mut g, mut w) = field();
    pen(&mut w);
    let cow = g.mobs.spawn(Kind::Cow, SPOT, false, false);
    let m = g.mobs.get_mut(cow).unwrap();
    m.set_base_value(Attribute::MaxHealth, 200.0);
    m.health = 200.0;
    put(&mut g, SPOT, "harming");
    let (mut last, mut hurts) = (200.0, Vec::new());
    for t in 1..=60 {
        tick(&mut g, &mut w);
        let now = g.mobs.get(cow).unwrap().health;
        if now != last {
            hurts.push((t, last - now));
        }
        last = now;
    }
    // 瞬间伤害 6 的一半
    assert!(hurts.iter().all(|h| h.1 == 3.0), "{hurts:?}");
    assert_eq!(hurts.len(), 3, "第 10、30、50 刻：{hurts:?}");
    assert!(hurts.windows(2).all(|h| h[1].0 - h[0].0 == 20), "{hurts:?}");
}

// area-effect-cloud / 云起作用 / 用光了
#[test]
fn used_up() {
    let (mut g, mut w) = field();
    pen(&mut w);
    let hens: Vec<u32> = (0..8).map(|_| g.mobs.spawn(Kind::Chicken, SPOT, false, false)).collect();
    put(&mut g, SPOT, "swiftness");
    run(&mut g, &mut w, 12);
    assert!(g.lv.clouds.is_empty(), "{:?}", g.lv.clouds);
    // 2.995 → 2.495 → 1.995 → 1.495 → 0.995 → 0.495
    assert_eq!(hens.iter().map(|&h| on_mob(&g, h, "speed").is_some()).collect::<Vec<_>>(), [true, true, true, true, true, false, false, false]);
}

// area-effect-cloud / 云起作用 / 死了的不用掉（`LivingEntity.isAffectedByPotions`）
#[test]
fn the_dead_do_not_use_it() {
    let (mut g, mut w) = field();
    // 四面围住：伤他的云就在脚下，往哪边击退是随机的（`LivingEntity.knockback`），不围住会飞出圈
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        for y in 64..67 {
            w.0.insert((IVec3::new(0, y, 0) + d).to_array(), STONE);
        }
    }
    g.player.vitals.health = 3.0;
    let at = g.player.pos;
    put(&mut g, at, "harming");
    run(&mut g, &mut w, 10);
    assert!(!g.player.alive(), "前提：第 10 刻扣 3 点，死了");
    assert_radius(&g, 3.0 - SHRINK - 0.5);
    // 活着的话第 30、50 刻又各用一次；身体第 20 刻以后才拿走
    run(&mut g, &mut w, 50);
    // 圈的半径一直在 2.2 以上
    assert!(!g.player.alive() && g.player.pos.distance(at) < 0.5, "前提：还停在死亡画面上，没有重生，还在圈里：{}", g.player.pos);
    assert_eq!(g.lv.clouds[0].uses, 1);
    assert_radius(&g, 3.0 - SHRINK * 51.0 - 0.5);
}

// area-effect-cloud / 云起作用 / 苦力怕留下的（`Creeper.spawnLingeringCloud`）
#[test]
fn creepers_leave_one() {
    // 地面留着，后面要站人
    let field = || {
        let (mut g, w) = field();
        g.lv.game_rules.set(Rule::MOB_GRIEFING, 0);
        (g, w)
    };
    let (mut g, mut w) = field();
    let creeper = g.mobs.spawn(kind("creeper"), SPOT, false, false);
    blow_up(&mut g, &mut w, creeper);
    assert!(g.lv.clouds.is_empty(), "没有效果的不留");

    let (mut g, mut w) = field();
    let creeper = g.mobs.spawn(kind("creeper"), SPOT, false, false);
    g.mobs.get_mut(creeper).unwrap().effects.push(inst("speed", 3600, 0));
    let at = blow_up(&mut g, &mut w, creeper);
    let [c] = &g.lv.clouds[..] else { panic!("应正好有一朵云：{:?}", g.lv.clouds) };
    let shrink = 2.5 / 300.0;
    assert!(c.pos.distance(at) < 0.3, "炸在 {at}：{}", c.pos);
    assert_eq!((c.radius, c.duration, c.wait_time, c.radius_on_use, c.by, c.owner), (2.5, 300, 10, -0.5, 0, None));
    assert!((c.radius_per_tick + shrink).abs() < 1e-6, "{}", c.radius_per_tick);
    assert_eq!(c.color() & 0xFF_FFFF, 3_402_751);

    // 踩进去：苦力怕身上剩的时长的四分之一。30 刻炸，剩 3570 左右
    let pos = c.pos;
    g.player.pos = pos;
    g.player.old_pos = pos;
    // 等的 10 刻走完，头一次就给
    run(&mut g, &mut w, 10);
    assert_on_me(&g, "speed", 892, 0);
    let c = &g.lv.clouds[0];
    assert_eq!(c.uses, 1);
    assert_radius(&g, 2.0 - shrink * (c.age - 9) as f32);
}

/// 乙留下一朵伤害药水的云，走了，丙进来用了他的编号；`back` = 乙又回来。甲在云里死了，返回死亡消息。
fn killed_after_the_thrower_left(back: bool) -> String {
    let (mut g, mut w) = field();
    let far = SPOT + DVec3::Z * 20.0;
    let yi = join_as(&mut g, Me::new("乙", 2), far, GameMode::Survival);
    let at = g.player.pos;
    g.player.vitals.health = 3.0;
    g.lv.clouds.push(Cloud::lingering(at, filled("lingering_potion", "harming"), yi));
    run(&mut g, &mut w, 2);
    assert_eq!(g.lv.clouds[0].by, yi, "前提：是乙的");
    g.leave(yi).expect("乙在场");
    let bing = join_as(&mut g, Me::new("丙", 3), far, GameMode::Survival);
    assert_eq!(bing, yi, "前提：丙用了乙的编号");
    run(&mut g, &mut w, 2);
    assert_ne!(g.lv.clouds[0].by, bing, "不是丙的");
    if back {
        let again = join_as(&mut g, Me::new("乙", 2), far, GameMode::Survival);
        assert_ne!(again, yi, "前提：乙换了编号");
        run(&mut g, &mut w, 1);
        assert_eq!(g.lv.clouds[0].by, again, "又是乙的");
    }
    assert!(g.player.alive(), "前提：云还在等");
    run(&mut g, &mut w, 8);
    g.player.vitals.dead.clone().expect("前提：甲死在云里")
}

// area-effect-cloud / 云随存档和联机（design.md D9：玩家走了，云不再算他的编号；按 UUID 等他回来）
#[test]
fn kills_are_not_credited_to_a_newcomer() {
    let dead = killed_after_the_thrower_left(false);
    // 没有凶手的说是那朵云（`DamageSource.getLocalizedDeathMessage`）
    assert_eq!(dead, "death.attack.indirectMagic:minecraft:area_effect_cloud");
}

// area-effect-cloud / 云随存档和联机（同上：回来了又是他的）
#[test]
fn a_returning_thrower_gets_the_credit() {
    assert_eq!(killed_after_the_thrower_left(true), "death.attack.indirectMagic:@乙");
}

// area-effect-cloud / 云起作用（需求正文：一样都加不上的不算用掉，有一样加得上的算）
#[test]
fn not_used_by_the_immune() {
    let mut mixed = Stack::new(item("lingering_potion"), 1);
    PotionContents { potion: Some(potion("poison")), custom_effects: vec![inst("speed", 400, 0)], ..Default::default() }.put(&mut mixed);
    for (bottle, speed) in [(filled("lingering_potion", "poison"), false), (mixed, true)] {
        let (mut g, mut w) = field();
        pen(&mut w);
        let zombie = g.mobs.spawn(kind("zombie"), SPOT, false, false);
        g.lv.clouds.push(Cloud::lingering(SPOT, bottle, 0));
        run(&mut g, &mut w, 20);
        let m = g.mobs.get(zombie).unwrap();
        assert_eq!((on_mob(&g, zombie, "poison"), m.health), (None, 20.0), "亡灵不中毒");
        assert_eq!(on_mob(&g, zombie, "speed").is_some(), speed);
        assert_radius(&g, 3.0 - SHRINK * 11.0 - if speed { 0.5 } else { 0.0 });
    }
}

// area-effect-cloud / 云起作用（需求正文：圈里的才给；云是圆的、高 0.5）
#[test]
fn only_inside_the_circle() {
    // 云的中心离玩家的脚多远。盒子是方的、圈是圆的：(2.4, 2.4) 离 3.39 格，(2.0, 2.0) 离 2.83 格
    let table = [(DVec3::new(2.4, 0.0, 2.4), false), (DVec3::new(2.0, 0.0, 2.0), true), (DVec3::NEG_Y * 0.6, false), (DVec3::NEG_Y * 0.4, true)];
    for (off, given) in table {
        let (mut g, mut w) = field();
        let at = g.player.pos + off;
        put(&mut g, at, "swiftness");
        run(&mut g, &mut w, 10);
        assert_eq!(!g.player.vitals.effects.is_empty(), given, "云在 {off}");
        assert_radius(&g, 3.0 - SHRINK - if given { 0.5 } else { 0.0 });
    }
}
