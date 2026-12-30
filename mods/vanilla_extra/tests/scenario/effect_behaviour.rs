//! 场景测试：死的时候起作用的效果、蜘蛛网里的编织（openspec 变更 vanilla-extra-thrown-potions，specs/mob-effect-behaviour/spec.md）。
//!
//! 期望值抄自 26.3 `WeavingMobEffect`、`OozingMobEffect`、`WindChargedMobEffect`、`WebBlock`、`ServerExplosion`、
//! `SimpleExplosionDamageCalculator`、`LivingEntity.tickDeath`（躺满 20 刻才算没了）。

use crate::clouds::pen;
use crate::potions::{Flat, inst, state};
use crate::thrown_potions::{SPOT, field, tick};
use crate::vanilla_extra::kind;
use game::access::Sight;
use game::{Action, Game, Show};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::Blocks;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::mob::{Kind, flag};
use sim::player::{GameMode, Keys};
use sim::vitals::Cause;
use vanilla_extra::creeper::CreeperData;
use world::reg;

/// 一下打死，不带击退：身体就倒在原地。
fn strike(g: &mut Game, w: &Flat, id: u32) {
    let i = g.mobs.find(id).expect("还在");
    g.mobs.hurt_from(&Sight(w), i, 1000.0, Cause::Magic, 0, None, 0.0);
    assert!(!g.mobs.get(id).unwrap().alive(), "前提：打死了");
}

/// 打死，走到身体没了，再走几刻。返回这些刻的声音和粒子、身体没了以前在哪。
fn kill(g: &mut Game, w: &mut Flat, id: u32) -> (Vec<Show>, DVec3) {
    strike(g, w, id);
    let (mut shows, mut at) = (Vec::new(), DVec3::NAN);
    for _ in 0..24 {
        at = g.mobs.get(id).map_or(at, |m| m.pos);
        shows.extend(tick(g, w));
    }
    assert!(g.mobs.get(id).is_none(), "前提：身体没了");
    (shows, at)
}

/// 一头带着 `name` 的牛。
fn cow_with(g: &mut Game, name: &str, at: DVec3) -> u32 {
    let id = g.mobs.spawn(Kind::Cow, at, false, false);
    g.mobs.get_mut(id).unwrap().effects.push(inst(name, 1000, 0));
    id
}

/// 离 `at` 那一格不到 3 格的蜘蛛网。
fn webs(w: &Flat, at: DVec3) -> Vec<IVec3> {
    let (web, at) = (state("cobweb"), cell(at));
    w.0.iter().filter(|b| *b.1 == web).map(|b| IVec3::from_array(*b.0)).filter(|p| (*p - at).abs().max_element() < 3).collect()
}

fn cell(at: DVec3) -> IVec3 {
    at.floor().as_ivec3()
}

fn slimes(g: &Game) -> Vec<(i32, f32, DVec3)> {
    g.mobs.list.iter().filter(|m| m.kind == kind("slime")).map(|m| (vanilla_extra::slime::size(m), m.health, m.pos)).collect()
}

/// 互不相干的 16 个地方，都离玩家不远。
fn spots() -> impl Iterator<Item = DVec3> {
    (0..16).map(|i| SPOT + DVec3::new((i % 4) as f64, 0.0, (i / 4) as f64) * 6.0)
}

// mob-effect-behaviour / 死的时候起作用的效果 / 编织
#[test]
fn weaving_leaves_cobwebs() {
    let (mut g, mut w) = field();
    let mut counts = Vec::new();
    for spot in spots() {
        let cow = cow_with(&mut g, "weaving", spot);
        let (shows, at) = kill(&mut g, &mut w, cow);
        let mut list = webs(&w, at);
        assert!(list.iter().all(|p| p.y == 64 && (*p - cell(at)).abs().max_element() <= 1), "死在 {at}：{list:?}");
        let mut told: Vec<IVec3> = shows.iter().filter_map(|s| if let Show::LevelEvent { event: 3018, pos, .. } = s { Some(cell(*pos)) } else { None }).collect();
        for l in [&mut list, &mut told] {
            l.sort_by_key(|p| p.to_array());
        }
        assert_eq!(told, list, "每个网发一次 3018");
        counts.push(list.len());
    }
    // 要 2 个或 3 个，可只试 15 格，27 格里平地上只有 9 格放得下：不到 2 个的机会是 2.8%
    assert!(counts.iter().all(|&n| n <= 3) && counts.iter().filter(|&&n| n >= 2).count() >= 13, "{counts:?}");
    assert!(counts.contains(&2) && counts.contains(&3), "2 个、3 个都有：{counts:?}");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 编织（需求正文：要能替换、下面托得住）
#[test]
fn cobwebs_need_room_and_support() {
    let (mut g, mut w) = field();
    let mut total = 0;
    for spot in spots() {
        // 中间一层雪（能替换），一圈栅栏：不能替换，顶上也托不住东西，只剩中间放得下
        let mid = cell(spot);
        let ring: Vec<IVec3> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z))).filter(|d| *d != IVec3::ZERO).map(|d| mid + d).collect();
        w.0.insert(mid.to_array(), state("snow"));
        w.0.extend(ring.iter().map(|p| (p.to_array(), state("oak_fence"))));
        let cow = cow_with(&mut g, "weaving", spot);
        let (_, at) = kill(&mut g, &mut w, cow);
        assert_eq!(cell(at), mid, "前提：死在中间");
        let list = webs(&w, at);
        assert!(list.iter().all(|p| *p == mid), "只有中间放得下：{list:?}");
        assert!(ring.iter().all(|p| reg().block(w.block(p.x, p.y, p.z)).name == "oak_fence"), "栅栏都在");
        total += list.len();
    }
    assert!(total > 0, "雪能替换");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 规则关着不放网
#[test]
fn no_cobwebs_without_griefing() {
    let (mut g, mut w) = field();
    g.lv.game_rules.set(Rule::MOB_GRIEFING, 0);
    // 几头都没有才算：开着的时候一个网都不放的机会是 0.2%
    for spot in spots().take(4) {
        let cow = cow_with(&mut g, "weaving", spot);
        let (_, at) = kill(&mut g, &mut w, cow);
        assert_eq!(webs(&w, at), []);
    }
}

// mob-effect-behaviour / 死的时候起作用的效果（需求正文：玩家也算，不看规则）
#[test]
fn weaving_works_on_players() {
    // 有编织的玩家刚死；规则关着
    let dead = || {
        let (mut g, w) = field();
        g.lv.game_rules.set(Rule::MOB_GRIEFING, 0);
        g.player.add_effect(inst("weaving", 1000, 0));
        g.player.hurt(Cause::Magic, 1000.0);
        assert!(!g.player.alive(), "前提：死了");
        (g, w)
    };
    let near = |w: &Flat, at: DVec3| {
        let list = webs(w, at);
        // 见 `weaving_leaves_cobwebs`：偶尔只有 1 个
        assert!((1..=3).contains(&list.len()) && list.iter().all(|p| p.y == 64 && (*p - cell(at)).abs().max_element() <= 1), "死在 {at}：{list:?}");
        list.len()
    };
    let (mut g, mut w) = dead();
    (0..18).for_each(|_| _ = tick(&mut g, &mut w));
    let at = g.player.pos;
    assert_eq!(webs(&w, at), [], "躺满 20 刻才算没了");
    (0..4).for_each(|_| _ = tick(&mut g, &mut w));
    let n = near(&w, at);
    g.respawn();
    (0..5).for_each(|_| _ = tick(&mut g, &mut w));
    assert_eq!(webs(&w, at).len(), n, "重生不再来一次");

    // 没躺满就重生：那时候旧身体才拿走（`PlayerList.respawn` → `removePlayerImmediately(KILLED)`）
    let (mut g, mut w) = dead();
    (0..3).for_each(|_| _ = tick(&mut g, &mut w));
    let at = g.player.pos;
    assert_eq!(webs(&w, at), [], "前提：刚死");
    g.respawn();
    tick(&mut g, &mut w);
    near(&w, at);
}

// mob-effect-behaviour / 死的时候起作用的效果 / 渗浆
#[test]
fn oozing_leaves_slimes() {
    let (mut g, mut w) = field();
    let cow = cow_with(&mut g, "oozing", SPOT);
    let (_, at) = kill(&mut g, &mut w, cow);
    let list = slimes(&g);
    // Slime.setSize：血是大小的平方
    assert_eq!(list.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), [(2, 4.0); 2]);
    assert!(list.iter().all(|s| s.2.distance(at) < 1.5), "死在 {at}：{list:?}");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 渗浆（需求正文：周围 2 格的史莱姆已经到 max_entity_cramming 时少冒）
#[test]
fn oozing_minds_the_crowd() {
    // (规则, 早有的一只离多远, 最后一共几只)；0 是不限，4 格外的不算
    for (most, away, want) in [(1, 2.0, 1), (2, 2.0, 2), (0, 2.0, 3), (1, 4.0, 2)] {
        let (mut g, mut w) = field();
        pen(&mut w);
        let cow = cow_with(&mut g, "oozing", SPOT);
        let near = g.mobs.spawn(kind("slime"), SPOT + DVec3::X * away, false, false);
        g.lv.game_rules.set(Rule::MAX_ENTITY_CRAMMING, most);
        strike(&mut g, &w, cow);
        for _ in 0..24 {
            // 一直待在那，不跳走
            let m = g.mobs.get_mut(near).expect("早有的那只还在");
            (m.pos, m.vel) = (SPOT + DVec3::X * away, DVec3::ZERO);
            tick(&mut g, &mut w);
        }
        assert!(g.mobs.get(cow).is_none(), "前提：身体没了");
        assert_eq!(slimes(&g).len(), want, "最多 {most} 只，早有的一只在 {away} 格外");
    }
}

// mob-effect-behaviour / 死的时候起作用的效果 / 消失的不算
//
// 原版的牛离得再远也不消失（`Animal.removeWhenFarAway`），所以消失的那只用僵尸。
#[test]
fn only_when_killed() {
    let (mut g, mut w) = field();
    let cow = cow_with(&mut g, "oozing", SPOT);
    g.execute("tp @e[type=minecraft:cow] 8.5 64 28.5", PermissionLevel::Gamemasters, &mut w);
    assert!(g.mobs.get(cow).unwrap().pos.distance(SPOT + DVec3::Z * 20.0) < 1e-6, "前提：送走了");
    // 离玩家 128 格以外的怪物当刻消失
    let away = DVec3::new(300.5, 64.0, 0.5);
    let far = g.mobs.spawn(kind("zombie"), away, false, false);
    g.mobs.get_mut(far).unwrap().effects.extend([inst("oozing", 1000, 0), inst("weaving", 1000, 0)]);
    for _ in 0..40 {
        tick(&mut g, &mut w);
        // 每刻都看：冒在那么远的史莱姆自己也会马上消失
        assert_eq!(slimes(&g), []);
    }
    assert!(g.mobs.get(far).is_none() && g.mobs.get(cow).is_some(), "前提：远的消失了，送走的还在");
    assert_eq!(webs(&w, away), [], "网不会自己没，看得更准");
}

// mob-effect-behaviour / 死的时候起作用的效果（需求正文：蓄风炸一次风爆：不伤人、不拆方块、推开旁边的、拨动门和拉杆、一声响）
#[test]
fn wind_charged_bursts() {
    let (mut g, mut w) = field();
    let r = reg();
    let (door, iron, lever, glass) = (IVec3::new(8, 64, 10), IVec3::new(8, 64, 6), IVec3::new(10, 64, 10), IVec3::new(6, 64, 10));
    for (p, name) in [(door, "oak_door"), (iron, "iron_door")] {
        w.0.insert(p.to_array(), r.with(state(name), "half", "lower"));
        w.0.insert((p + IVec3::Y).to_array(), r.with(state(name), "half", "upper"));
    }
    w.0.insert(lever.to_array(), r.with(state("lever"), "face", "floor"));
    w.0.insert(glass.to_array(), state("glass"));
    g.player.pos = SPOT + DVec3::X * 3.0;
    let cow = cow_with(&mut g, "wind_charged", SPOT);
    let hen = g.mobs.spawn(Kind::Chicken, SPOT - DVec3::X * 2.0, false, false);
    g.mobs.get_mut(hen).unwrap().set(flag::NO_AI, true);
    strike(&mut g, &w, cow);
    let (mut shows, mut pushed, mut knocked) = (Vec::new(), DVec3::ZERO, DVec3::ZERO);
    for _ in 0..24 {
        if g.mobs.get(cow).is_some() {
            // 炸以前鸡不走开
            let m = g.mobs.get_mut(hen).expect("鸡还在");
            (m.pos, m.vel) = (SPOT - DVec3::X * 2.0, DVec3::ZERO);
        }
        shows.extend(tick(&mut g, &mut w));
        let v = g.mobs.get(hen).expect("鸡还在").vel;
        if g.mobs.get(cow).is_none() && v.x < pushed.x {
            pushed = v;
        }
        if g.player.delta.length() > knocked.length() {
            knocked = g.player.delta;
        }
    }
    assert!(g.mobs.get(cow).is_none(), "前提：身体没了");
    // 威力 r 是 3～5，中心在牛的半高。推的力气是 1 - 距离 / 2r：鸡离 2.12 格，0.65～0.79；玩家离 3.08 格，0.49～0.69，
    // 朝着眼睛，横着占 0.956。看到以前最多已经在地上走过一刻（乘 0.546）
    assert!((-0.79..=-0.35).contains(&pushed.x), "鸡往外推：{pushed}");
    assert!((0.25..=0.67).contains(&knocked.x) && knocked.y > 0.0 && knocked.z.abs() < 1e-3, "玩家往外、往上推：{knocked}");
    assert_eq!((g.player.vitals.health, g.mobs.get(hen).unwrap().health), (20.0, 4.0), "不伤人");
    let is = |p: IVec3, prop: &str| r.is(w.block(p.x, p.y, p.z), prop, "true");
    assert!(is(door, "open") && is(door + IVec3::Y, "open"), "木门开了");
    assert!(!is(iron, "open"), "铁门不开");
    assert!(is(lever, "powered"), "拉杆拨了");
    assert_eq!(w.block(glass.x, glass.y, glass.z), state("glass"), "玻璃没碎");
    let bang = shows.iter().filter(|s| matches!(s, Show::Sound { sound, volume, .. } if sound == "entity.breeze.wind_burst" && *volume == 4.0)).count();
    let gust = shows.iter().filter(|s| matches!(s, Show::Particles(p) if p.particle.as_str() == "minecraft:gust_emitter_large")).count();
    assert_eq!((bang, gust), (1, 1));
}

// mob-effect-behaviour / 死的时候起作用的效果（需求正文：风爆拨动的别的方块。`TrapDoorBlock`、`FenceGateBlock`、`ButtonBlock`、
// `AbstractCandleBlock` 的 `onExplosionHit`；铁活板门 `BlockSetType.canOpenByWindCharge` 是 false）
#[test]
fn wind_burst_triggers_blocks() {
    let (mut g, mut w) = field();
    let r = reg();
    let lit = |name: &str| r.with(state(name), "lit", "true");
    let cell = |x: i32, z: i32| IVec3::new(8 + x, 64, 8 + z);
    // (在哪, 放什么, 看哪个属性, 炸以后)。两两不挨着，按钮不会给别的供电
    let table = [
        (cell(2, 0), state("oak_trapdoor"), "open", "true"),
        (cell(-2, 0), r.with(state("oak_trapdoor"), "open", "true"), "open", "false"),
        (cell(0, 2), state("iron_trapdoor"), "open", "false"),
        (cell(0, -2), state("oak_fence_gate"), "open", "true"),
        (cell(2, 2), r.with(state("oak_button"), "face", "floor"), "powered", "true"),
        (cell(-2, 2), lit("candle"), "lit", "false"),
        (cell(2, -2), lit("candle_cake"), "lit", "false"),
        // 灯不归它管
        (cell(-2, -2), lit("redstone_lamp"), "lit", "true"),
    ];
    w.0.extend(table.map(|(p, id, ..)| (p.to_array(), id)));
    let cow = cow_with(&mut g, "wind_charged", SPOT);
    strike(&mut g, &w, cow);
    for _ in 0..24 {
        for (p, id, ..) in table {
            assert_eq!(w.block(p.x, p.y, p.z), id, "前提：炸以前没变");
        }
        // 不走开
        let m = g.mobs.get_mut(cow).expect("还在");
        (m.pos, m.vel) = (SPOT, DVec3::ZERO);
        tick(&mut g, &mut w);
        if g.mobs.get(cow).is_none() {
            // 按钮过一会儿自己弹起来，当刻就看
            for (p, id, prop, want) in table {
                let now = w.block(p.x, p.y, p.z);
                assert_eq!((r.block(now).name, r.get(now, prop)), (r.block(id).name, Some(want)), "{prop}");
            }
            return;
        }
    }
    panic!("前提：身体没了");
}

/// [`SPOT`] 那一格的石头压力板按下去了没有。
fn pressed(w: &Flat) -> bool {
    let p = cell(SPOT);
    let id = w.block(p.x, p.y, p.z);
    assert_eq!(reg().block(id).name, "stone_pressure_plate", "前提：板还在");
    reg().is(id, "powered", "true")
}

// 源码对照：`BasePressurePlateBlock.getEntityCount` 数的是还没拿走的，刚死的也算；石头板每 20 刻重看一次
#[test]
fn a_dying_mob_holds_the_plate_down() {
    let (mut g, mut w) = field();
    w.0.insert(cell(SPOT).to_array(), state("stone_pressure_plate"));
    let cow = g.mobs.spawn(Kind::Cow, SPOT, false, false);
    let mut dying = 0;
    for t in 0..60 {
        if t == 8 {
            assert!(pressed(&w), "前提：踩下去了");
            strike(&mut g, &w, cow);
        }
        // 不走开
        let Some(m) = g.mobs.get_mut(cow) else { break };
        (m.pos, m.vel) = (SPOT, DVec3::ZERO);
        tick(&mut g, &mut w);
        if t >= 8 && g.mobs.get(cow).is_some() {
            dying += 1;
            assert!(pressed(&w), "死了 {dying} 刻，身体还在");
        }
    }
    assert!(g.mobs.get(cow).is_none() && dying >= 15, "前提：躺了 {dying} 刻，中间重看过一次");
    (0..21).for_each(|_| _ = tick(&mut g, &mut w));
    assert!(!pressed(&w), "身体没了就弹起来");
}

// 源码对照：同上，换成玩家。躺满 20 刻以后停在死亡画面上，身体已经不在世界里了（`LivingEntity.tickDeath` → `remove(KILLED)`）
#[test]
fn a_dying_player_holds_the_plate_down() {
    let (mut g, mut w) = field();
    w.0.insert(cell(SPOT).to_array(), state("stone_pressure_plate"));
    // 死的时候会往旁边倒一点：按在原地
    let stay = |g: &mut Game| (g.player.pos, g.player.delta, g.player.on_ground) = (SPOT, DVec3::ZERO, true);
    for _ in 0..8 {
        stay(&mut g);
        tick(&mut g, &mut w);
    }
    assert!(pressed(&w), "前提：踩下去了");
    g.player.hurt(Cause::Magic, 1000.0);
    assert!(!g.player.alive(), "前提：死了");
    for t in 1..=18 {
        stay(&mut g);
        tick(&mut g, &mut w);
        assert!(pressed(&w), "死了 {t} 刻，身体还在");
    }
    for _ in 0..25 {
        stay(&mut g);
        tick(&mut g, &mut w);
    }
    assert!(!g.player.alive(), "前提：没有重生");
    assert!(!pressed(&w), "身体没了就弹起来");
}

/// 一头牛被杀，名单里排在它后面的三只鸡（南边、西边、北边，西边那只在玻璃后面）和东边一个每刻往南走 0.25 的玩家。
/// 效果起作用的那一刻走完时，鸡的速度和玩家的速度。`burst` = 牛有没有蓄风，`mode` = 玩家的模式。
fn beside_the_cow(burst: bool, mode: GameMode) -> ([DVec3; 3], DVec3) {
    let (mut g, mut w) = field();
    g.player.set_mode(mode);
    for (y, z) in (64..67).flat_map(|y| (5..12).map(move |z| (y, z))) {
        w.0.insert([6, y, z], state("glass"));
    }
    let cow = g.mobs.spawn(Kind::Cow, SPOT, false, false);
    if burst {
        g.mobs.get_mut(cow).unwrap().effects.push(inst("wind_charged", 1000, 0));
    }
    let hens = [DVec3::Z * 3.0, DVec3::NEG_X * 4.0, DVec3::NEG_Z * 3.0].map(|d| (g.mobs.spawn(Kind::Chicken, SPOT + d, false, false), SPOT + d));
    for (id, _) in hens {
        // 不自己走动：速度只有推的
        g.mobs.get_mut(id).unwrap().set(flag::NO_AI, true);
    }
    assert_eq!(g.mobs.list.iter().map(|m| m.id).collect::<Vec<_>>(), [cow, hens[0].0, hens[1].0, hens[2].0], "前提：牛排在鸡前面");
    strike(&mut g, &w, cow);
    for _ in 0..24 {
        // 炸以前谁也不走开
        for (id, at) in hens.into_iter().chain([(cow, SPOT)]) {
            let m = g.mobs.get_mut(id).expect("还在");
            (m.pos, m.vel) = (at, DVec3::ZERO);
        }
        let p = &mut g.player;
        p.pos = SPOT + DVec3::X * 3.0;
        (p.old_pos, p.delta, p.on_ground) = (p.pos, DVec3::Z * 0.25, true);
        tick(&mut g, &mut w);
        if g.mobs.get(cow).is_none() {
            let list = hens.map(|h| g.mobs.get(h.0).expect("鸡还在"));
            assert_eq!((g.player.vitals.health, list.map(|m| m.health)), (20.0, [4.0; 3]), "没有东西受伤");
            return (list.map(|m| m.vel), g.player.delta);
        }
    }
    panic!("前提：身体没了");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 蓄风推开周围的（玩家自己的速度在真的连接上加没加对，见
// `crates/client/src/scenario_vanilla_extra.rs` 的 `a_burst_adds_to_a_runner`）
#[test]
fn wind_burst_pushes_the_exposed() {
    let (calm, walking) = beside_the_cow(false, GameMode::Survival);
    assert!(calm.iter().all(|v| v.with_y(0.0).length() < 1e-6), "前提：没有风爆时鸡不动：{calm:?}");
    let ([south, west, north], player) = beside_the_cow(true, GameMode::Survival);
    // 威力 r 是 3～5，离中心 3.08 格：1 - 3.08 / 2r 是 0.487～0.692
    assert!((0.48..=0.7).contains(&south.z) && south.x.abs() < 1e-6, "南边的往南：{south}");
    assert!((0.48..=0.7).contains(&-north.z) && north.x.abs() < 1e-6, "北边的往北：{north}");
    assert!((south.z + north.z).abs() < 1e-6, "一样远，推得一样多：{south}、{north}");
    assert!(west.with_y(0.0).length() < 1e-6, "玻璃后面的不动：{west}");
    // 往东推，往南的速度还在；至多在地上走过一刻（乘 0.546）
    assert!((0.25..=0.67).contains(&(player.x - walking.x)), "玩家往东：{player}，没有风爆时 {walking}");
    assert!(walking.z > 0.1 && (player.z - walking.z).abs() < 0.01, "往前的速度留着：{player}，没有风爆时 {walking}");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 蓄风推开周围的（在场的只有旁观的玩家时：生物照样看挡没挡住，旁观的推不动）
#[test]
fn wind_burst_beside_a_spectator() {
    let (_, calm) = beside_the_cow(false, GameMode::Spectator);
    let ([south, west, north], player) = beside_the_cow(true, GameMode::Spectator);
    assert!((0.48..=0.7).contains(&south.z) && (0.48..=0.7).contains(&-north.z), "露着的推开：{south}、{north}");
    assert!(west.with_y(0.0).length() < 1e-6, "玻璃后面的不动：{west}");
    assert_eq!(player, calm, "旁观的推不动");
}

// 同上，换成爆炸（`ServerExplosion.hurtEntities`；挡住的也受 1 点：(k² + k) / 2 × 7 × 2r + 1，k = 0）
#[test]
fn explosion_beside_a_spectator() {
    let (mut g, mut w) = field();
    g.lv.game_rules.set(Rule::MOB_GRIEFING, 0);
    g.player.set_mode(GameMode::Spectator);
    g.player.pos = SPOT + DVec3::X * 2.0;
    let from = (g.player.pos, g.player.delta);
    for (y, z) in (64..67).flat_map(|y| (5..12).map(move |z| (y, z))) {
        w.0.insert([6, y, z], state("obsidian"));
    }
    let creeper = g.mobs.spawn(kind("creeper"), SPOT, false, false);
    let [west, south] = [DVec3::NEG_X * 4.0, DVec3::Z * 3.0].map(|d| {
        let id = g.mobs.spawn(Kind::Chicken, SPOT + d, false, false);
        g.mobs.get_mut(id).unwrap().set(flag::NO_AI, true);
        id
    });
    blow_up(&mut g, &mut w, creeper);
    assert_eq!(g.mobs.get(west).expect("还在").health, 3.0, "黑曜石后面的只受 1 点");
    assert!(g.mobs.get(south).is_none_or(|m| !m.alive()), "露着的炸死了");
    assert_eq!((g.player.pos, g.player.delta, g.player.vitals.health), (from.0, from.1, 20.0), "旁观的不受伤、推不动");
}

/// 点着这只苦力怕，走到它炸完。返回炸以前在哪。
pub(crate) fn blow_up(g: &mut Game, w: &mut Flat, creeper: u32) -> DVec3 {
    g.mobs.get_mut(creeper).unwrap().data_mut::<CreeperData>().expect("是苦力怕").ignited = true;
    let mut at = DVec3::NAN;
    for _ in 0..60 {
        at = g.mobs.get(creeper).map_or(at, |m| m.pos);
        let shows = tick(g, w);
        if g.mobs.get(creeper).is_none() {
            assert!(shows.iter().any(|s| matches!(s, Show::Explode { radius, .. } if *radius == 3.0)), "前提：是炸没的");
            return at;
        }
    }
    panic!("前提：60 刻里该炸了");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 苦力怕炸开也算（`Creeper.explodeCreeper` → `triggerOnDeathMobEffects(KILLED)`）
#[test]
fn exploding_creeper_counts_as_killed() {
    for (oozing, want) in [(true, vec![(2, 4.0); 2]), (false, vec![])] {
        let (mut g, mut w) = field();
        let creeper = g.mobs.spawn(kind("creeper"), SPOT, false, false);
        if oozing {
            g.mobs.get_mut(creeper).unwrap().effects.push(inst("oozing", 1000, 0));
        }
        let at = blow_up(&mut g, &mut w, creeper);
        // 史莱姆下一刻才放出来；多走几刻，看有没有再来一次
        (0..5).for_each(|_| _ = tick(&mut g, &mut w));
        let list = slimes(&g);
        assert_eq!(list.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), want, "渗浆 {oozing}");
        assert!(list.iter().all(|s| s.2.distance(at) < 4.0), "炸在 {at}：{list:?}");
    }
}

/// 一群有渗浆的牛都站在 [`SPOT`]，第 n 头在第 `when[n]` 刻被打死；全没了以后有几只史莱姆。
fn die_together(when: &[u32], most: i32) -> usize {
    let (mut g, mut w) = field();
    g.lv.game_rules.set(Rule::MAX_ENTITY_CRAMMING, most);
    let cows: Vec<u32> = when.iter().map(|_| cow_with(&mut g, "oozing", SPOT)).collect();
    for t in 0..when.iter().max().unwrap() + 24 {
        for (&cow, _) in cows.iter().zip(when).filter(|c| *c.1 == t) {
            strike(&mut g, &w, cow);
        }
        for &cow in &cows {
            // 不挤开
            if let Some(m) = g.mobs.get_mut(cow) {
                (m.pos, m.vel) = (SPOT, DVec3::ZERO);
            }
        }
        tick(&mut g, &mut w);
        let left = cows.iter().filter(|&&c| g.mobs.get(c).is_some()).count();
        if left == 0 {
            // 最后一头的下一刻才放出来
            tick(&mut g, &mut w);
            return slimes(&g).len();
        }
    }
    panic!("前提：牛都没了");
}

// mob-effect-behaviour / 死的时候起作用的效果 / 一起死不超过上限（原版一头一头来，前 12 头各冒两只，正好 24）
#[test]
fn dying_together_minds_the_crowd() {
    assert_eq!(die_together(&[0; 30], 24), 24);
}

// mob-effect-behaviour / 死的时候起作用的效果（需求正文：已经到上限时少冒。前一头冒的两只，后一头晚一两刻死也要数到）
#[test]
fn dying_a_tick_apart_minds_the_crowd() {
    for later in [1, 2] {
        assert_eq!(die_together(&[0, later], 2), 2, "晚 {later} 刻");
    }
}

/// 一根蜘蛛网柱子（往前 12 格、高 20 格）里的玩家从 `y` 高处走 13 刻，头 3 刻不算（第一刻还没被缠住），返回之后每刻挪了多少。
fn in_webs(weaving: bool, y: f64, forward: bool) -> Vec<DVec3> {
    let (mut g, mut w) = field();
    for z in 0..12 {
        for y in 64..84 {
            w.0.insert([0, y, z], state("cobweb"));
        }
    }
    if weaving {
        g.player.add_effect(inst("weaving", 1000, 0));
    }
    (g.player.pos.y, g.player.on_ground) = (y, y == 64.0);
    g.act(Action::PlayerInput { keys: Keys { forward, ..Default::default() }, aim: None, shift: false, look: None }, &mut w);
    let mut steps = Vec::new();
    for _ in 0..13 {
        let from = g.player.pos;
        tick(&mut g, &mut w);
        steps.push(g.player.pos - from);
    }
    steps.split_off(3)
}

// mob-effect-behaviour / 编织在网里走得快 / 走过蜘蛛网（每刻的速度；被缠住的每刻速度清零，所以不会越走越快）
#[test]
fn weaving_walks_through_cobwebs() {
    let (with, without) = (in_webs(true, 64.0, true), in_webs(false, 64.0, true));
    for (a, b) in with.iter().zip(&without) {
        // 走路一刻加 0.1 × 0.98
        assert!((a.z - 0.098 * 0.5).abs() < 1e-3 && (b.z - 0.098 * 0.25).abs() < 1e-3, "有编织 {a}，没有 {b}");
        assert!((a.z / b.z - 2.0).abs() < 1e-3, "两倍：有编织 {a}，没有 {b}");
    }
}

// mob-effect-behaviour / 编织在网里走得快（需求正文：竖着 0.25 对 0.05）
#[test]
fn weaving_falls_faster_through_cobwebs() {
    let (with, without) = (in_webs(true, 78.0, false), in_webs(false, 78.0, false));
    for (a, b) in with.iter().zip(&without) {
        // 重力一刻 0.08 × 0.98
        assert!((a.y + 0.0784 * 0.25).abs() < 1e-4 && (b.y + 0.0784 * 0.05).abs() < 1e-4, "有编织 {a}，没有 {b}");
    }
}
