//! 场景测试：vanilla-extra-polar-bear（specs/vanilla-extra-polar-bear/spec.md），不读官方 jar 的。

use crate::slime_bat::{Flat, born};
use crate::vanilla_extra::{kind, put, scene};
use modapi::{Attribute, DVec3, EntitySpawnReason as Why};
use modtest::sim::mob::PLAYER;
use modtest::{Game, block};
use vanilla_extra::polar_bear::PolarBearData;

const NOON: i64 = 6_000;
const MIDNIGHT: i64 = 18_000;

/// 离玩家 `at` 的地方放一只。
fn bear(g: &mut Game, at: [f64; 2], baby: bool) -> u32 {
    let id = put(g, "polar_bear", 0.0);
    let m = g.mobs.get_mut(id).unwrap();
    m.pos += DVec3::new(at[0], 0.0, at[1]);
    m.old = m.pos;
    m.set_baby(baby);
    id
}

fn target(g: &Game, id: u32) -> u32 {
    g.mobs.get(id).expect("还在").target
}

fn own(g: &Game, id: u32) -> PolarBearData {
    g.mobs.get(id).expect("还在").data::<PolarBearData>().expect("北极熊自己的字段").clone()
}

/// 走 `n` 刻，每刻前把这几只按回原地。
fn held(g: &mut Game, ids: &[u32], n: u32, mut each: impl FnMut(&Game)) {
    let at: Vec<DVec3> = ids.iter().map(|&id| g.mobs.get(id).unwrap().pos).collect();
    for _ in 0..n {
        for (&id, &p) in ids.iter().zip(&at) {
            if let Some(m) = g.mobs.get_mut(id) {
                m.pos = p;
            }
        }
        g.mob_ticks(1);
        each(g);
    }
}

/// 玩家打它一下。
fn hit(g: &mut Game, id: u32) {
    let i = g.mobs.find(id).unwrap();
    assert!(g.mobs.hurt(&g.world, i, 1.0, PLAYER, Some(g.player.pos), 0.0), "前提：打中了");
}

// vanilla-extra-polar-bear / 北极熊 / 名字和属性
#[test]
fn attributes_and_size() {
    let (mut g, _rules) = scene(NOON);
    for (baby, wide) in [(false, 1.4), (true, 0.7)] {
        let id = bear(&mut g, [5.0, 0.0], baby);
        let m = g.mobs.get(id).unwrap();
        assert_eq!(m.kind, kind("polar_bear"));
        let has = [Attribute::MaxHealth, Attribute::MovementSpeed, Attribute::AttackDamage, Attribute::FollowRange].map(|a| m.attribute_value(a));
        assert_eq!((m.health, has), (30.0, [30.0, 0.25, 6.0, 20.0]));
        assert!((m.width() - wide).abs() < 1e-6 && (m.height() - wide).abs() < 1e-6, "{} × {}", m.width(), m.height());
    }
}

// vanilla-extra-polar-bear / 北极熊 / 存了再读
#[test]
fn anger_survives_a_save() {
    let (mut g, _rules) = scene(NOON);
    let id = bear(&mut g, [5.0, 0.0], false);
    g.mobs.get_mut(id).unwrap().data_mut::<PolarBearData>().unwrap().anger.time = 333;
    let saved = g.mobs.get(id).unwrap().save_ext();
    let copy = bear(&mut g, [6.0, 0.0], false);
    let hooks = g.hooks.clone();
    g.mobs.get_mut(copy).unwrap().load_ext(&saved, &hooks);
    assert_eq!(own(&g, copy).anger.time, 333);
}

// vanilla-extra-polar-bear / 护着小熊 / 没有小熊
#[test]
fn alone_it_minds_its_own_business() {
    let (mut g, _rules) = scene(NOON);
    let id = bear(&mut g, [5.0, 0.0], false);
    held(&mut g, &[id], 400, |g| assert_eq!(target(g, id), 0));
    assert!(g.struck.is_empty());
}

// vanilla-extra-polar-bear / 护着小熊 / 有小熊
#[test]
fn it_guards_its_cub() {
    let (mut g, _rules) = scene(NOON);
    let (big, cub) = (bear(&mut g, [5.0, 0.0], false), bear(&mut g, [8.0, 0.0], true));
    for _ in 0..600 {
        g.mob_ticks(1);
        assert_eq!(target(&g, cub), 0, "小的不打人");
        if let Some(&(by, damage, _)) = g.struck.first() {
            assert_eq!((by, damage), (kind("polar_bear"), 6.0));
            assert_eq!(target(&g, big), PLAYER);
            return;
        }
    }
    panic!("600 刻没打到玩家");
}

// vanilla-extra-polar-bear / 护着小熊 / 玩家离得远
#[test]
fn it_ignores_players_past_ten_blocks() {
    let (mut g, _rules) = scene(NOON);
    let (big, cub) = (bear(&mut g, [14.0, 0.0], false), bear(&mut g, [17.0, 0.0], true));
    held(&mut g, &[big, cub], 400, |g| assert_eq!(target(g, big), 0));
}

// vanilla-extra-polar-bear / 护着小熊 / 打小熊
#[test]
fn a_hurt_cub_calls_the_grown_ones() {
    let (mut g, _rules) = scene(NOON);
    // 都离玩家 12 格以外：不会因为靠近小熊就打人
    let cub = bear(&mut g, [12.0, 0.0], true);
    let other = bear(&mut g, [15.0, 3.0], true);
    let grown = [bear(&mut g, [15.0, 0.0], false), bear(&mut g, [15.0, -3.0], false)];
    let from = g.mobs.get(cub).unwrap().pos;
    hit(&mut g, cub);
    let mut called = [false; 2];
    let mut far = 0.0f64;
    for _ in 0..60 {
        g.mob_ticks(1);
        assert_eq!((target(&g, cub), target(&g, other)), (0, 0), "小的不还手");
        for (c, id) in called.iter_mut().zip(grown) {
            *c |= target(&g, id) == PLAYER;
        }
        far = far.max(g.mobs.get(cub).unwrap().pos.distance(from));
    }
    assert_eq!(called, [true; 2], "大的都来了");
    assert!(far > 3.0, "挨打的跑开：{far:.1} 格");
}

// vanilla-extra-polar-bear / 护着小熊 / 打大熊
#[test]
fn a_hurt_bear_fights_alone() {
    let (mut g, _rules) = scene(NOON);
    let (a, b) = (bear(&mut g, [12.0, 0.0], false), bear(&mut g, [14.0, 2.0], false));
    hit(&mut g, a);
    let start = g.mobs.get(a).unwrap().pos.distance(g.player.pos);
    let mut angry = false;
    for _ in 0..60 {
        g.mob_ticks(1);
        angry |= target(&g, a) == PLAYER;
        assert_eq!(target(&g, b), 0, "不叫别的熊");
        assert!(g.mobs.get(a).unwrap().pos.distance(g.player.pos) < start + 0.1, "不逃跑");
    }
    assert!(angry && own(&g, a).anger.at.is_some_and(|e| e.is_player()));
}

// vanilla-extra-polar-bear / 护着小熊 / 狐狸
#[test]
fn grown_ones_hunt_foxes() {
    for baby in [false, true] {
        let (mut g, _rules) = scene(NOON);
        let id = bear(&mut g, [30.0, 0.0], baby);
        let at = g.mobs.get(id).unwrap().pos + DVec3::new(4.0, 0.0, 0.0);
        let fox = g.mobs.spawn(modtest::sim::mob::Kind::Fox, at, false, false);
        let mut hunted = false;
        held(&mut g, &[id, fox], 200, |g| hunted |= target(g, id) == fox);
        assert_eq!(hunted, !baby, "小的：{baby}");
    }
}

// vanilla-extra-polar-bear / 站起来吼 / 站起来又放下
#[test]
fn it_rears_up_and_roars() {
    let (mut g, _rules) = scene(NOON);
    let id = bear(&mut g, [3.0, 0.0], false);
    g.mobs.get_mut(id).unwrap().target = PLAYER;
    let (mut roars, mut up) = (Vec::new(), 0);
    let mut t = 0;
    held(&mut g, &[id], 200, |g| {
        let n = g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains("entity.polar_bear.warning")).count();
        roars.extend((roars.len()..n).map(|_| t));
        up = up.max(own(g, id).stand[1]);
        t += 1;
    });
    assert!(g.struck.is_empty(), "前提：够不着");
    assert_eq!(up, 6, "完全站起来");
    assert!(roars.len() >= 2 && roars.windows(2).all(|w| w[1] - w[0] >= 40), "{roars:?}");
    // 目标没了：先等它站着，再看 6 刻里放平
    for _ in 0..40 {
        if own(&g, id).stand[1] == 6 {
            break;
        }
        held(&mut g, &[id], 1, |_| ());
    }
    assert_eq!(own(&g, id).stand[1], 6, "前提：站着");
    g.prey = false;
    held(&mut g, &[id], 8, |_| ());
    assert_eq!((own(&g, id).standing, own(&g, id).stand[1]), (false, 0));
}

// vanilla-extra-polar-bear / 刷在哪 / 一群
#[test]
fn the_rest_of_the_group_are_cubs() {
    let (mut g, _rules) = scene(NOON);
    let mut group = None;
    let cubs = [0; 4].map(|_| {
        let id = put(&mut g, "polar_bear", 6.0);
        g.mobs.finalize_spawn(id, Why::Natural, &mut group);
        g.mobs.get(id).unwrap().baby()
    });
    assert_eq!(cubs, [false, true, true, true]);
}

// vanilla-extra-polar-bear / 刷在哪 / 冰上
#[test]
fn it_spawns_on_ice_in_frozen_oceans() {
    let at = |frozen: bool, floor: &str| {
        let floor = block(floor);
        let tag = frozen.then_some("minecraft:polar_bears_spawn_on_alternate_blocks");
        !born("polar_bear", "creature", NOON, tag, 6000, 64, |biomes| Flat { biomes, floor, y: 64, roof: -100, light: [15, 0] }).is_empty()
    };
    assert_eq!([(true, "ice"), (true, "grass_block"), (false, "grass_block"), (false, "ice")].map(|(f, b)| at(f, b)), [true, false, true, false]);
}

// vanilla-extra-polar-bear / 刷在哪 / 冰上没有别的
#[test]
fn others_do_not_spawn_on_ice() {
    let at = |name: &str, floor: &str| {
        let floor = block(floor);
        !born(name, "monster", MIDNIGHT, None, 3000, 64, |biomes| Flat { biomes, floor, y: 64, roof: -100, light: [0, 0] }).is_empty()
    };
    assert_eq!(["ice", "stone"].map(|b| at("zombie", b)), [false, true]);
}
