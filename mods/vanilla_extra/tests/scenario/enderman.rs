//! 场景测试：vanilla-extra-enderman（specs/vanilla-extra-enderman/spec.md），不读官方 jar 的。

use crate::vanilla_extra::{kind, put, scene};
use modapi::{Attribute, Cause, DVec3, IVec3};
use modtest::sim;
use modtest::{Game, block, stack};
use sim::level::{Event, View};
use sim::mob::flag;
use vanilla_extra::enderman::EndermanData;
use world::{AIR, STONE};

const NOON: i64 = 6_000;
const MIDNIGHT: i64 = 18_000;

fn own(g: &Game, id: u32) -> EndermanData {
    g.mobs.get(id).expect("还在").data::<EndermanData>().expect("末影人自己的字段").clone()
}

/// 玩家盯着它的眼睛看。
fn stare(g: &mut Game, id: u32) {
    let d = g.mobs.get(id).unwrap().eye() - (g.player.pos + DVec3::new(0.0, 1.62, 0.0));
    let want = d.normalize();
    g.player.y_rot = (-want.x).atan2(want.z).to_degrees() as f32;
    g.player.x_rot = (-want.y).asin().to_degrees() as f32;
    let look = g.player.look_vector().as_dvec3();
    assert!(look.dot(want) > 0.9999, "前提：真的看着它：{look} {want}");
}

/// 走一刻，它搬方块的命令也做掉。
fn step(g: &mut Game) {
    g.mob_ticks(1);
    let cmds = g.take_cmds();
    g.apply(cmds);
}

/// 盯 `n` 刻，看它有没有盯上玩家。
fn provoked(g: &mut Game, id: u32, n: u32) -> bool {
    for _ in 0..n {
        stare(g, id);
        step(g);
        if g.mobs.get(id).unwrap().target != 0 {
            return true;
        }
    }
    false
}

// vanilla-extra-enderman / 盯着它看 / 盯它的眼睛
#[test]
fn staring_makes_it_angry() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "enderman", 12.0);
    let calm = g.mobs.get(id).unwrap().attribute_value(Attribute::MovementSpeed);
    assert!((calm - 0.3).abs() < 1e-6, "{calm}");
    assert!(provoked(&mut g, id, 60), "60 刻里该盯上玩家");
    let d = own(&g, id);
    assert!(d.creepy && d.stared_at, "{d:?}");
    let fast = g.mobs.get(id).unwrap().attribute_value(Attribute::MovementSpeed);
    assert!((fast - 0.45).abs() < 1e-6, "跑得快 0.15：{fast}");
    let heard = g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains("entity.enderman.stare")).count();
    assert_eq!(heard, 1, "盯人声响一次");
}

// vanilla-extra-enderman / 盯着它看 / 不看它、戴着南瓜头
#[test]
fn it_leaves_you_alone_otherwise() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "enderman", 12.0);
    g.player.x_rot = 90.0;
    for _ in 0..100 {
        step(&mut g);
        assert_eq!(g.mobs.get(id).unwrap().target, 0, "没人看它");
    }
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "enderman", 12.0);
    g.armor[3] = Some(stack("carved_pumpkin", 1));
    assert!(!provoked(&mut g, id, 60), "戴着雕刻南瓜看它没事");
}

// vanilla-extra-enderman / 传送 / 射它
#[test]
fn arrows_never_land() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let mut moved = 0;
    for _ in 0..20 {
        let id = put(&mut g, "enderman", 8.0);
        // 生物认得有哪些玩家要先走一刻
        g.mob_ticks(1);
        let (i, from) = (g.mobs.find(id).unwrap(), g.mobs.get(id).unwrap().pos);
        assert!(!g.mobs.hurt_from(&g.world, i, 6.0, Cause::PlayerArrow, sim::mob::PLAYER, None, 0.0), "箭不算打中");
        let m = g.mobs.get(id).unwrap();
        assert_eq!(m.health, 40.0);
        moved += (m.pos.distance(from) > 1.0) as u32;
        if m.pos != from {
            assert_eq!(m.pos.y, 64.0, "落在地面上");
            assert!((m.pos - from).abs().max_element() <= 32.0, "四面 32 格以内");
        }
        g.mobs.list.clear();
    }
    assert!(moved >= 19, "20 次里传送了 {moved} 次");
    // 传送留下一路粒子，两头各响一声
    let trails = g.mobs.out.events.iter().filter(|e| matches!(e, Event::TeleportTrail { .. })).count() as u32;
    let sounds = g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains("entity.enderman.teleport")).count() as u32;
    assert!(trails >= moved && sounds == trails * 2, "{trails} 路粒子，{sounds} 声");
}

// vanilla-extra-enderman / 传送 / 淋雨
#[test]
fn water_hurts_it() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = put(&mut g, "enderman", 8.0);
    let at = g.mobs.get(id).unwrap().pos.floor().as_ivec3();
    for x in -1..=1 {
        for z in -1..=1 {
            g.world.set(at + IVec3::new(x, 0, z), block("water"));
        }
    }
    step(&mut g);
    step(&mut g);
    assert_eq!(g.mobs.get(id).unwrap().health, 39.0, "泡着水受 1 点");
    for _ in 0..40 {
        step(&mut g);
    }
    let m = g.mobs.get(id).unwrap();
    assert!(!m.wet && m.pos.distance(at.as_dvec3()) > 1.5, "自己传走了：{}", m.pos);
}

// vanilla-extra-enderman / 搬方块 / 拿起来再放下
#[test]
fn it_carries_blocks_around() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let id = put(&mut g, "enderman", 8.0);
    // 周围一圈南瓜，别的够得着的都不能拿
    let at = g.mobs.get(id).unwrap().pos.floor().as_ivec3();
    let pumpkin = block("pumpkin");
    let ring: Vec<IVec3> = (-2..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z))).filter(|p| p.x.abs().max(p.z.abs()) == 2).map(|p| at + p).collect();
    ring.iter().for_each(|&p| g.world.set(p, pumpkin));
    let left = |g: &Game| ring.iter().filter(|&&p| View::block(&g.world, p) == pumpkin).count();
    let all = left(&g);
    let mut n = 0;
    while own(&g, id).carried.is_none() {
        step(&mut g);
        n += 1;
        assert!(n < 4000, "一直没拿");
    }
    assert_eq!(own(&g, id).carried, Some(pumpkin));
    assert_eq!(left(&g), all - 1, "拿走的那一格空了");
    // 抱着东西的不消失
    let m = g.mobs.get(id).unwrap();
    assert!(!m.has(flag::KEEP));
    // 存盘再读，还抱着
    let saved = m.save_ext();
    let copy = put(&mut g, "enderman", 20.0);
    let hooks = g.hooks.clone();
    g.mobs.get_mut(copy).unwrap().load_ext(&saved, &hooks);
    assert_eq!(own(&g, copy).carried, Some(pumpkin));
    // 打死了掉出来
    let drops = g.kill(copy, true);
    assert_eq!(drops.iter().filter(|s| s.name() == "pumpkin").map(|s| s.count).sum::<u8>(), 1, "{drops:?}");
    // 放下：南瓜回到世界里，手空了
    let mut n = 0;
    while own(&g, id).carried.is_some() {
        step(&mut g);
        n += 1;
        assert!(n < 100_000, "一直没放");
    }
}

// vanilla-extra-enderman / 搬方块 / 用命令给它方块
#[test]
fn commands_hand_it_a_block() {
    let _setup = scene(MIDNIGHT);
    let mut g = modtest::commandhost::CommandGame::new();
    g.ok(r#"summon minecraft:enderman 5 64 5 {carriedBlockState:{Name:"minecraft:oak_log",Properties:{axis:"x"}}}"#);
    let carried = |g: &modtest::commandhost::CommandGame| g.host.game.mobs.list.iter().find(|m| m.kind == kind("enderman")).expect("召唤出来了").data::<EndermanData>().unwrap().carried;
    let log = world::reg().parse("minecraft:oak_log[axis=x]").expect("横着的橡木原木");
    assert_eq!(carried(&g), Some(log));
    // 换一块；再拿走
    g.ok(r#"data merge entity @e[type=minecraft:enderman,limit=1] {carriedBlockState:{Name:"minecraft:pumpkin"}}"#);
    assert_eq!(carried(&g).map(|b| world::reg().block(b).name), Some("pumpkin"));
    g.ok("data remove entity @e[type=minecraft:enderman,limit=1] carriedBlockState");
    assert_eq!(carried(&g), None);
}

// vanilla-extra-enderman / 搬方块 / 关了 mob_griefing
#[test]
fn griefing_off_keeps_the_ground() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    assert!(g.lv.game_rules.set(sim::gamerules::Rule::MOB_GRIEFING, 0));
    g.world.grass = true;
    let id = put(&mut g, "enderman", 8.0);
    // 走远了也不消失
    g.mobs.get_mut(id).unwrap().set(flag::KEEP, true);
    for _ in 0..2000 {
        step(&mut g);
    }
    assert_eq!(own(&g, id).carried, None);
}

// vanilla-extra-enderman / 名字和属性
#[test]
fn it_is_registered() {
    let (mut g, _rules) = scene(NOON);
    let id = put(&mut g, "enderman", 8.0);
    let m = g.mobs.get(id).unwrap();
    assert_eq!((m.kind, m.health, m.max_hp()), (kind("enderman"), 40.0, 40.0));
    assert_eq!((m.attribute_value(Attribute::AttackDamage), m.attribute_value(Attribute::FollowRange)), (7.0, 64.0));
    assert!((m.height() - 2.9).abs() < 1e-6 && (m.width() - 0.6).abs() < 1e-6);
    // 三格高的地方才站得下
    for (roof, ok) in [(66, false), (67, true)] {
        let (mut g, _rules) = scene(NOON);
        g.prey = false;
        for x in -40..=40 {
            for z in -40..=40 {
                g.world.set(IVec3::new(x, roof, z), STONE);
                g.world.set(IVec3::new(x, roof + 1, z), AIR);
            }
        }
        let id = g.mobs.spawn(kind("enderman"), DVec3::new(8.5, roof as f64 + 1.0, 0.5), false, false);
        for _ in 0..8 {
            let i = g.mobs.find(id).unwrap();
            g.mobs.hurt_from(&g.world, i, 1.0, Cause::PlayerArrow, 0, None, 0.0);
            let y = g.mobs.get(id).unwrap().pos.y;
            assert!(ok || y > 66.0, "两格高的缝里站不下：y {y}");
        }
    }
}
