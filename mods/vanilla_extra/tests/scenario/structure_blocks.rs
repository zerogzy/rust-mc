//! 结构里的方块和点火。玩家受伤走完整的游戏刻，点火、放方块走手持物品右键。
//! 掉落表、方块标签和 Play 的命令环境要读官方 26.3 jar。

use crate::banners::{at, game as play_game, use_on};
use crate::enchantment_effects_jar::{FEET, Play};
use crate::vanilla_extra::{game, kind, setup};
use game::Action;
use game::access::EditWorld;
use glam::{DVec3, IVec3};
use modtest::commandhost::CommandGame;
use modtest::sim;
use modtest::{Game, block, stack};
use sim::hooks::{DeathSource, Living, LivingDeath, ModDef, Prio, Registrar};
use sim::level::{Event, View};
use sim::mob::monster::check_mob_spawn_rules;
use sim::mob::types::SpawnCtx;
use sim::mob::Kind;
use sim::place::{E, Edits, UP, vec};
use sim::player::{GameMode, Keys};
use sim::rules::mine_speed;
use sim::vitals::Cause;
use std::cell::Cell;
use world::{AIR, BlockId, STONE, reg};

const AT: IVec3 = IVec3::new(3, 65, 0);

/// 从相邻一格的指定面点进 AT。
fn click(g: &mut Game, item: &str, face: usize) {
    g.held = Some(stack(item, 1));
    click_face(g, AT - vec(face), face);
}

fn click_face(g: &mut Game, on: IVec3, face: usize) {
    g.right_click(on, face, on.as_dvec3() + 0.5 + vec(face).as_dvec3() * 0.5);
}

/// 只换支撑，不挖它，以免支撑自己的掉落物混进来。让邻居更新跑完。
fn replace(g: &mut Game, p: IVec3, state: BlockId) {
    let list = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.set(p, state);
        e.flush();
        e.finish()
    };
    for (at, s) in list {
        g.world.set(at.into(), s);
    }
    assert_eq!(g.world.block(p), state);
}

// vanilla-extra-structures / 灵魂火 / 点出哪种火
#[test]
fn ignite() {
    for (base, want) in [("soul_sand", "soul_fire"), ("soul_soil", "soul_fire"), ("stone", "fire")] {
        let (mut g, _rules) = game();
        let support = AT - IVec3::Y;
        if base == "soul_soil" {
            g.world.set(support - IVec3::Y, STONE);
            g.world.set(support, AIR);
            g.held = Some(stack("soul_soil", 1));
            click_face(&mut g, support - IVec3::Y, UP);
            assert_eq!(g.world.block(support), block("soul_soil"));
            assert!(g.held.is_none(), "放下一块灵魂土");
        } else {
            g.world.set(support, block(base));
        }
        for (item, count, sound) in [("flint_and_steel", 1, "item.flintandsteel.use"), ("fire_charge", 2, "item.firecharge.use")] {
            g.world.set(AT, AIR);
            g.lv.events.clear();
            let before = stack(item, count);
            g.held = Some(before.clone());
            click_face(&mut g, support, UP);
            assert_eq!(reg().block(g.world.block(AT)).name, want, "{item} 点在 {base} 上");
            let mut after = before;
            if item == "fire_charge" {
                after.count -= 1;
            } else {
                after.damage += 1;
            }
            assert_eq!(g.held.as_ref(), Some(&after), "{item} 点火成功的消耗");
            assert!(g.lv.events.iter().any(|event| matches!(event,
                Event::Sound { pos, name, volume, pitch }
                    if *pos == AT.as_dvec3() + 0.5 && name == sound && *volume == 1.0 && (0.8..=1.2).contains(pitch)
            )), "{item} 在火的位置发出点火声");

            g.lv.events.clear();
            click_face(&mut g, support, UP);
            assert_eq!(reg().block(g.world.block(AT)).name, want);
            assert_eq!(g.held.as_ref(), Some(&after), "{item} 点不着时不消耗");
            assert!(!g.lv.events.iter().any(|event| matches!(event, Event::Sound { name, .. } if name == sound)));
        }
    }
}

// vanilla-extra-structures / 灵魂火 / 火焰弹点燃方块
#[test]
fn fire_charge_lights_blocks() {
    let (mut g, _rules) = game();
    g.world.set(AT - IVec3::Y, STONE);
    for name in ["candle", "candle_cake", "campfire"] {
        let unlit = reg().with(block(name), "lit", "false");
        assert_eq!(reg().get(unlit, "lit"), Some("false"));
        g.world.set(AT, unlit);
        g.held = Some(stack("fire_charge", 1));
        click_face(&mut g, AT, UP);
        assert_eq!(g.world.block(AT), reg().with(unlit, "lit", "true"));
        assert_eq!(reg().get(g.world.block(AT), "lit"), Some("true"));
        assert_eq!(g.world.block(AT + IVec3::Y), AIR);
        assert!(g.held.is_none(), "点燃 {name} 后火焰弹用完");
    }

    g.world.set(AT, block("tnt"));
    g.held = Some(stack("fire_charge", 1));
    g.lv.events.clear();
    click_face(&mut g, AT, UP);
    assert_eq!(g.world.block(AT), AIR);
    assert_eq!(g.world.block(AT + IVec3::Y), AIR);
    assert_eq!(g.lv.tnt.len(), 1);
    assert!(g.held.is_none());
    let sounds: Vec<_> = g.lv.events.iter().filter_map(|event| match event {
        Event::Sound { name, .. } => Some(name.as_str()),
        _ => None,
    }).collect();
    assert_eq!(sounds, ["entity.tnt.primed"]);
}

// vanilla-extra-structures / 灵魂火 / 火焰弹点火失败时不试副手（功能审查第 3 轮）
#[test]
fn failed_fire_charge_stops_offhand_placement() {
    let (mut g, mut w) = play_game(GameMode::Survival);
    let normal = -IVec3::X;
    let target = AT + normal;
    let cobblestone = block("cobblestone");
    let offhand = Some(stack("cobblestone", 1));
    w.apply(&[(AT.into(), STONE)]);

    // 点悬空石头的侧面。目标格下方是空气，能放圆石，但没有火的支撑。
    assert_eq!(at(&w, target - IVec3::Y), AIR);
    g.inv.offhand = offhand.clone();
    use_on(&mut g, &mut w, AT, normal);
    assert_eq!(at(&w, target), cobblestone, "主手空着时副手能在这里放圆石");
    assert_eq!(g.inv.offhand, None, "放下圆石后副手应清空");

    w.apply(&[(target.into(), AIR)]);
    let charge = Some(stack("fire_charge", 2));
    g.inv.items[0] = charge.clone();
    g.inv.offhand = offhand.clone();
    use_on(&mut g, &mut w, AT, normal);
    assert_eq!(at(&w, target), AIR, "点火失败后不能再试副手放置");
    assert_eq!(g.inv.items[0], charge, "点火失败不消耗火焰弹");
    assert_eq!(g.inv.offhand, offhand, "点火失败不消耗副手的圆石");
}

// vanilla-extra-structures / 灵魂火 / 下面换掉
#[test]
fn remove_soul_fire_base() {
    let (mut g, _rules) = game();
    g.world.set(AT - IVec3::Y, block("soul_sand"));
    g.world.set(AT + IVec3::X, block("oak_planks"));
    click(&mut g, "flint_and_steel", UP);
    let fire = block("soul_fire");
    assert_eq!(g.world.block(AT), fire);
    assert_eq!(reg().state(fire).light, 10);
    assert!(reg().collision(fire).is_empty());
    g.tick(200);
    assert_eq!(g.world.block(AT), fire, "不会自己熄灭");
    assert_eq!(g.world.block(AT + IVec3::X), block("oak_planks"), "没有烧掉旁边的木板");
    replace(&mut g, AT - IVec3::Y, STONE);
    assert_eq!(g.world.block(AT), AIR);
    assert!(g.drops().is_empty());
}

// vanilla-extra-structures / 灵魂火 / 只能在灵魂火基底上留存
#[test]
fn jar_setblock_soul_fire_checks_base() {
    let mut p = Play::new();
    p.w.apply(&[([3, 63, 0], block("soul_sand"))]);
    p.ok("setblock 3 64 0 minecraft:soul_fire");
    p.ok("setblock 4 64 0 minecraft:soul_fire");
    assert_eq!(sim::Blocks::block(&p.w, 3, 64, 0), block("soul_fire"));
    assert_eq!(sim::Blocks::block(&p.w, 4, 64, 0), AIR);
}

// vanilla-extra-structures / 灵魂火 / 烧到人
#[test]
fn jar_first_fire_damage() {
    for (base, fire, damage) in [("soul_sand", "soul_fire", 2.0), ("stone", "fire", 1.0)] {
        for resistant in [false, true] {
            let mut p = Play::new();
            if resistant {
                p.ok("effect give @s minecraft:fire_resistance 100");
            }
            assert!(p.g.inv.armor.iter().all(Option::is_none));
            assert_eq!(p.g.player.vitals.health, 20.0);
            assert!(p.g.player.vitals.fire <= 0);
            // 玩家离开火时计数为 -20。接触火的第一刻就受伤，每刻加一，到零才着火。
            p.g.player.vitals.fire = -20;
            p.w.apply(&[([0, 63, 0], block(base)), ([0, 64, 0], block(fire))]);
            for i in 1..=20 {
                p.tick();
                let v = &p.g.player.vitals;
                if i == 1 || resistant {
                    assert_eq!(20.0 - v.health, if resistant { 0.0 } else { damage }, "{fire} 第 {i} 刻，抗火 {resistant}");
                }
                if !resistant {
                    assert_eq!(v.fire > 0, i == 20, "{fire} 第 {i} 刻的着火状态");
                }
            }
        }
    }
}

// vanilla-extra-structures / 灵魂火 / 烧到人（需求正文也包括生物）
#[test]
fn soul_fire_burns_mobs() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(Kind::Cow, g.player.pos + DVec3::X * 4.0, false, false);
    let cow = g.mobs.get(id).unwrap();
    // 原版牛离火时的计数是零，碰火的第一刻就着火。
    assert_eq!(cow.fire, 0);
    assert!(!cow.fire_immune());
    let feet = cow.pos.floor().as_ivec3();
    let health = cow.health;
    g.world.set(feet - IVec3::Y, block("soul_sand"));
    g.world.set(feet, block("soul_fire"));
    g.mob_ticks(1);
    let cow = g.mobs.get(id).unwrap();
    assert_eq!(health - cow.health, 2.0);
    assert!(cow.on_fire());
}

// vanilla-extra-structures / 灵魂火 / 烧到静止生物
#[test]
fn soul_fire_touches_body_above_soul_sand() {
    for (mob_kind, immune) in [(Kind::Cow, false), (kind("magma_cube"), true)] {
        let (mut g, _rules) = game();
        let feet = (g.player.pos + DVec3::X * 4.0).floor().as_ivec3();
        g.world.set(feet - IVec3::Y, block("soul_sand"));
        // 脚底在 14/16 高的灵魂沙上，旧的脚部取样仍在沙里，身体已经伸进火的那格。
        let at = feet.as_dvec3() + DVec3::new(0.5, -2.0 / 16.0, 0.5);
        let id = g.mobs.spawn(mob_kind, at, false, false);
        let m = g.mobs.get_mut(id).unwrap();
        m.set(sim::mob::flag::NO_AI, true);
        m.on_ground = true;
        let health = m.health;
        assert_eq!(m.cell(), feet - IVec3::Y);
        assert_eq!(m.fire_immune(), immune);
        g.mob_ticks(1);
        let m = g.mobs.get(id).unwrap();
        assert_eq!((m.pos, m.health, m.fire), (at, health, 0));
        g.world.set(feet, block("soul_fire"));
        g.mob_ticks(1);
        let m = g.mobs.get(id).unwrap();
        assert_eq!(health - m.health, if immune { 0.0 } else { 2.0 });
        assert_eq!(m.fire, if immune { 0 } else { 160 });
    }
}

// vanilla-extra-structures / 灵魂灯笼 / 挂着和立着
#[test]
fn hanging_or_standing() {
    for (pitch, top, bottom, want) in [
        (-80.0, true, true, Some("true")),
        (80.0, true, true, Some("false")),
        (-80.0, false, true, Some("false")),
        (80.0, true, false, Some("true")),
        (80.0, false, false, None),
    ] {
        let (mut g, _rules) = game();
        // 一律点侧面，免得点到的上下面优先于视线。
        g.world.set(AT - IVec3::X, STONE);
        if top {
            g.world.set(AT + IVec3::Y, STONE);
        }
        if bottom {
            g.world.set(AT - IVec3::Y, STONE);
        }
        g.player.x_rot = pitch;
        click(&mut g, "soul_lantern", E);
        let s = g.world.block(AT);
        let Some(hanging) = want else {
            assert_eq!(s, AIR, "上下都没支撑");
            continue;
        };
        let r = reg();
        assert_eq!(r.block(s).name, "soul_lantern");
        assert_eq!(r.get(s, "hanging"), want, "俯仰 {pitch}，上 {top}，下 {bottom}");
        assert_eq!(r.get(s, "waterlogged"), Some("false"));
        assert!(r.is(r.with(s, "waterlogged", "true"), "waterlogged", "true"));
        assert_eq!((r.state(s).light, r.block(s).hardness), (10, 3.5));
        let reference = r.with(block("lantern"), "hanging", hanging);
        assert_eq!(r.collision(s), r.collision(reference));
        assert_eq!(r.outline(s), r.outline(reference));
    }
}

// vanilla-extra-structures / 灵魂灯笼 / 支撑没了
#[test]
fn jar_lantern_drops_once() {
    assets::find_jar(None).expect("要读官方 26.3 jar 的掉落表");
    let (mut g, _rules) = game();
    g.world.set(AT + IVec3::Y, STONE);
    g.player.x_rot = -80.0;
    click(&mut g, "soul_lantern", sim::place::DOWN);
    let s = g.world.block(AT);
    assert_eq!(reg().block(s).name, "soul_lantern");
    assert!(reg().is(s, "hanging", "true"));
    assert!(g.drops().is_empty());
    replace(&mut g, AT + IVec3::Y, AIR);
    g.tick(2);
    assert_eq!(g.world.block(AT), AIR);
    assert_eq!(g.drops(), [stack("soul_lantern", 1)]);
}

// vanilla-extra-structures / 灵魂灯笼 / 含水与拆除
#[test]
fn waterlogged_lantern_leaves_source() {
    let (mut g, _rules) = game();
    let water = block("water");
    g.world.set(AT - IVec3::Y, STONE);
    g.world.set(AT, water);
    click(&mut g, "soul_lantern", UP);
    let s = g.world.block(AT);
    let r = reg();
    assert_eq!(r.block(s).name, "soul_lantern");
    assert!(r.is(s, "waterlogged", "true"));
    assert!(r.state(s).water());
    assert_eq!(r.state(s).fluid, r.state(water).fluid);
    let edits = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.destroy(AT, s, None, false);
        e.flush();
        e.finish()
    };
    for (at, s) in edits {
        g.world.set(at.into(), s);
    }
    assert_eq!(g.world.block(AT), water);
}

// vanilla-extra-structures / 磨制玄武岩和岩浆块 / 轴向
#[test]
fn basalt_axis() {
    for (face, axis) in [(E, "x"), (UP, "y")] {
        let (mut g, _rules) = game();
        g.world.set(AT - vec(face), STONE);
        click(&mut g, "polished_basalt", face);
        let s = g.world.block(AT);
        assert_eq!(reg().block(s).name, "polished_basalt");
        assert_eq!(reg().get(s, "axis"), Some(axis));
        assert_eq!((reg().block(s).hardness, reg().block(s).resistance), (1.25, 4.2));
    }
    let magma = block("magma_block");
    assert_eq!((reg().state(magma).light, reg().block(magma).hardness), (3, 0.5));
    for s in [magma, block("polished_basalt")] {
        assert!(mine_speed(Some(stack("iron_pickaxe", 1)), s) > mine_speed(None, s));
    }
}

thread_local! {
    static DEATH: Cell<Option<DeathSource>> = const { Cell::new(None) };
}

fn watch(r: &mut Registrar) {
    r.on::<LivingDeath>(Prio::Normal, |e, _| {
        if matches!(e.entity, Living::Player(_)) {
            DEATH.set(Some(e.source));
        }
    });
}

static WATCH: ModDef = ModDef { id: "rmc_test_hot_floor", deps: &[], init: watch };

// vanilla-extra-structures / 磨制玄武岩和岩浆块 / 烫脚
#[test]
fn jar_hot_floor() {
    setup();
    let jar = assets::find_jar(None).expect("Play 要读官方 26.3 jar");
    for shift in [false, true] {
        let mut p = Play::over(CommandGame::with_mods(&[&vanilla_extra::MOD, &WATCH], Some(&jar)));
        DEATH.set(None);
        let keys = Keys { shift, ..Default::default() };
        p.g.act(Action::PlayerInput { keys, aim: None, shift, look: None }, &mut p.w);
        // 静止时初速度为零。先在石头上积累一刻重力，再走一刻发生落地碰撞。
        p.tick();
        p.tick();
        assert!(p.g.player.on_ground && p.g.player.pos == FEET, "前提：玩家已落在石头上");
        p.w.apply(&[([0, 63, 0], block("magma_block"))]);
        for i in 1..=40 {
            let before = p.g.player.vitals.health;
            p.tick();
            let damage = before - p.g.player.vitals.health;
            assert!(damage == 0.0 || damage == 1.0, "第 {i} 刻受伤 {damage}");
            assert!(p.g.player.on_ground);
        }
        let hp = p.g.player.vitals.health;
        if shift {
            assert_eq!(hp, 20.0, "潜行不烫脚");
        } else {
            assert!(hp < 20.0 && hp > 0.0, "站着烫脚，剩 {hp}");
            // 另验致死的那一下，给事件留出下一刻分发的机会。
            p.g.player.vitals.health = 1.0;
            for _ in 0..40 {
                p.tick();
                if DEATH.get().is_some() {
                    break;
                }
            }
            assert_eq!(DEATH.get(), Some(DeathSource::Damage(Cause::HotFloor)));
        }
    }
}

// vanilla-extra-structures / 磨制玄武岩和岩浆块 / 生物也烫
#[test]
fn magma_under_mobs() {
    for (name, mob_kind, immune) in [("cow", Kind::Cow, false), ("magma_cube", kind("magma_cube"), true)] {
        let (mut g, _rules) = game();
        let id = g.mobs.spawn(mob_kind, g.player.pos + DVec3::X * 6.0, false, false);
        let m = g.mobs.get(id).unwrap();
        assert_eq!(m.fire_immune(), immune);
        let health = m.health;
        let floor = m.pos.floor().as_ivec3() - IVec3::Y;
        let magma = block("magma_block");
        for x in -8..=8 {
            for z in -8..=8 {
                g.world.set(floor + IVec3::new(x, 0, z), magma);
            }
        }
        let spawn = SpawnCtx::new(mob_kind, floor + IVec3::Y, &g.world);
        assert_eq!(check_mob_spawn_rules(&spawn), immune, "{name} 在岩浆块上的生成地面判定");
        let mut stepped = false;
        for i in 1..=40 {
            g.mob_ticks(1);
            let m = g.mobs.get(id).unwrap();
            let feet = m.pos.floor().as_ivec3();
            // 岩浆怪会跳。整个观察期都应在岩浆地面上方，落地时脚下也必须是岩浆块。
            let below = IVec3::new(feet.x, floor.y, feet.z);
            assert_eq!(g.world.block(below), magma, "{name} 第 {i} 刻离开了岩浆地面");
            if m.on_ground {
                assert_eq!(g.world.block(feet - IVec3::Y), magma);
                if !stepped {
                    assert_eq!(health - m.health, if immune { 0.0 } else { 1.0 }, "{name} 第一次踩上岩浆块");
                }
                stepped = true;
            }
        }
        assert!(stepped, "{name} 确实踩过岩浆块");
        let after = g.mobs.get(id).unwrap().health;
        if immune {
            assert_eq!(after, health, "{name} 踩过岩浆块，血量不变");
        } else {
            assert!(after < health, "{name} 踩过岩浆块，血量从 {health} 变到 {after}");
        }
    }
}
