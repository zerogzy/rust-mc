//! 场景测试：铁傀儡（openspec 变更 vanilla-extra-iron-golem，specs/vanilla-extra-iron-golem/spec.md），不读官方 jar 的。
//! 掉落在 `iron_golem_jar`；存盘和贴图要走服务端的存档、客户端的模型，在 client 的 `scenario_vanilla_extra`。
//!
//! 打架、裂纹、递花用 `modtest::Game`（打中玩家的每一下都有记录）；堆、修补、村子、村民用村民测试的 [`Town`]（和平常玩一样走刻）。

use crate::vanilla_extra::{finalized, kind, put, scene};
use crate::villager::{FIND, Flat, ME, MORNING, Town, at, block, st, town};
use game::access::edit;
use game::{Action, NoHost, Show, Someone};
use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, sim};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::mob::brain_ai::Activity;
use sim::mob::brain_ai::memory as mem;
use sim::mob::types::Attribute;
use sim::mob::{Mob, PLAYER, flag};
use sim::player::{GameMode, Player};
use std::collections::BTreeSet;
use vanilla_extra::iron_golem::IronGolem;
use vanilla_extra::villager::gossip::GossipType;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

const NOON: i64 = 6_000;
const MIDNIGHT: i64 = 18_000;

// ---------------- 辅助 ----------------

/// 一局平地，没有别的生物生成。`prey` = 玩家打得着。
fn arena(clock: i64, prey: bool) -> (Game, RulesDir) {
    let (mut g, rules) = scene(clock);
    g.prey = prey;
    g.lv.game_rules.set(Rule::SPAWN_MOBS, 0);
    (g, rules)
}

fn own(m: &Mob) -> &IronGolem {
    m.data::<IronGolem>().expect("铁傀儡自己的字段")
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("生物 {id} 还在"))
}

fn golem_of(g: &mut Game, id: u32) -> &mut IronGolem {
    g.mobs.get_mut(id).and_then(|m| m.data_mut::<IronGolem>()).expect("铁傀儡自己的字段")
}

/// 玩家打它一下。
fn hit(g: &mut Game, id: u32) {
    let i = g.mobs.find(id).expect("还在");
    assert!(g.mobs.hurt(&g.world, i, 1.0, PLAYER, Some(g.player.pos), 0.0), "前提：打中了");
}

/// 到现在为止名字里有 `name` 的声音几声。
fn heard(g: &Game, name: &str) -> usize {
    g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains(name)).count()
}

/// 活着的铁傀儡。
fn golems(t: &Town) -> Vec<u32> {
    let k = kind("iron_golem");
    t.g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).map(|m| m.id).collect()
}

fn spawn(t: &mut Town, name: &str, p: DVec3) -> u32 {
    t.g.mobs.spawn(kind(name), p, false, false)
}

fn stand(t: &mut Town, p: DVec3) {
    (t.g.player.pos, t.g.player.old_pos) = (p, p);
}

fn cell(t: &Town, p: IVec3) -> BlockId {
    t.w.block(p.x, p.y, p.z)
}

/// 对着 `on` 的 `face` 那一面右键，用快捷栏第一格的东西。
fn use_on(t: &mut Town, on: IVec3, face: IVec3) {
    let hit = BlockHit { pos: on, normal: face, point: on.as_dvec3() + 0.5 + face.as_dvec3() * 0.5, inside: false };
    t.g.act(Action::UseItemOn { hit }, &mut t.w);
}

/// 走 `n` 刻，放了哪些声音。
fn listen(t: &mut Town, n: u32) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..n {
        let r = t.g.tick_all(&mut t.w, &mut [] as &mut [(u32, NoHost)]);
        out.extend(r.shows.into_iter().filter_map(|s| if let Show::Sound { sound, .. } = s { Some(sound) } else { None }));
    }
    out
}

// ---------------- 撞着东西时跳不跳 ----------------

/// 从 `from` 朝 `to` 走 `ticks` 刻，`wall` 先摆好；返回每一刻的位置，和头一次停下（算走不动、到了）是第几刻。
fn walk_to(name: &str, wall: &[IVec3], from: DVec3, to: DVec3, ticks: u32) -> (Vec<DVec3>, Option<u32>) {
    let (mut g, _rules) = arena(MIDNIGHT, false);
    wall.iter().for_each(|&p| g.world.set(p, STONE));
    g.player.pos = DVec3::new(0.5, 64.0, -20.5);
    let id = g.mobs.spawn(kind(name), from, false, false);
    let mut quit = None;
    let track = (0..ticks).map(|t| {
        let m = g.mobs.get_mut(id).expect("还在");
        if t == 0 {
            // 放出来时朝哪边是随机的
            m.yaw = 0.0;
        }
        // 它自己也会找事做：每刻都换回来
        m.stop();
        (m.goal, m.pace) = (Some(to), 1.0);
        g.mob_ticks(1);
        if mob(&g, id).goal.is_none() {
            quit.get_or_insert(t);
        }
        mob(&g, id).pos
    });
    (track.collect(), quit)
}

/// 从原点一直走 80 刻。
fn march(name: &str, wall: &[IVec3], to: DVec3) -> Vec<DVec3> {
    walk_to(name, wall, DVec3::new(0.5, 64.0, 0.5), to, 80).0
}

/// `z` 那一排，从 `x` 的一头到另一头，从地面起 `tall` 格高。
fn row(x: std::ops::RangeInclusive<i32>, z: i32, tall: i32) -> Vec<IVec3> {
    x.flat_map(|x| (0..tall).map(move |y| IVec3::new(x, 64 + y, z))).collect()
}

/// 能力 mod-entity-ai / 需求「撞着东西时跳不跳」 / 场景「高墙」
#[test]
fn 高墙() {
    for name in ["iron_golem", "zombie"] {
        let track = march(name, &row(-6..=6, 3, 3), DVec3::new(0.5, 64.0, 8.5));
        let near = track.iter().map(|p| p.z).fold(0.0, f64::max);
        assert!(near > 1.5, "前提：{name} 走到了墙跟前，最近 {near}");
        assert!(track.iter().all(|p| p.y == 64.0), "{name} 顶着三格高的墙不跳：{track:?}");
    }
}

/// 能力 mod-entity-ai / 需求「撞着东西时跳不跳」 / 场景「一格高的台阶」
#[test]
fn 一格高的台阶() {
    let step: Vec<IVec3> = (3..=9).flat_map(|z| row(-6..=6, z, 1)).collect();
    // 僵尸跳上去，傀儡直接迈上去
    for (name, jumps) in [("zombie", true), ("iron_golem", false)] {
        let track = march(name, &step, DVec3::new(0.5, 65.0, 8.5));
        assert_eq!(track.last().map(|p| p.y), Some(65.0), "{name} 上去了：{track:?}");
        assert_eq!(track.iter().any(|p| p.y > 65.0), jumps, "{name} 跳没跳：{track:?}");
    }
    // 贴着侧墙走的也跳得上去
    let mut side = step;
    side.extend((-1..=9).flat_map(|z| row(1..=1, z, 4)));
    let track = march("zombie", &side, DVec3::new(3.5, 65.0, 8.5));
    assert_eq!(track.last().map(|p| p.y), Some(65.0), "贴着侧墙的僵尸也上去了：{track:?}");
    // 舍入让它碰进侧墙一点点的也一样
    let x = 0.7000000000000002;
    assert!(x + 0.3 > 1.0, "前提：碰进去了");
    let track = walk_to("zombie", &side, DVec3::new(x, 64.0, 1.5), DVec3::new(x, 65.0, 8.5), 80).0;
    assert_eq!(track.last().map(|p| p.y), Some(65.0), "紧挨着侧墙的僵尸也上去了：{track:?}");
}

/// 能力 mod-entity-ai / 需求「撞着东西时跳不跳」 / 场景「顺着墙走」
#[test]
fn 顺着墙走() {
    for name in ["iron_golem", "zombie"] {
        let (track, quit) = walk_to(name, &row(-3..=44, 3, 3), DVec3::new(0.5, 64.0, 1.5), DVec3::new(40.5, 64.0, 12.5), 160);
        assert!(track.iter().any(|p| p.z > 2.2), "前提：{name} 碰着墙了：{track:?}");
        let far = track.iter().map(|p| p.x).fold(0.0, f64::max);
        assert!(quit.is_none() && far > 12.0, "{name} 顺着墙一直滑过去，不停在半路，第 {quit:?} 刻停下，走到 {far}：{track:?}");
        // 正对着墙的顶住 100 刻才算了
        let (track, quit) = walk_to(name, &row(-6..=6, 3, 3), DVec3::new(0.5, 64.0, 1.5), DVec3::new(0.5, 64.0, 8.5), 160);
        assert!(quit.is_some_and(|t| (95..130).contains(&t)), "{name} 第 {quit:?} 刻停下：{track:?}");
    }
}

// ---------------- 铁傀儡 ----------------

/// 能力 vanilla-extra-iron-golem / 需求「铁傀儡」 / 场景「放一只」
#[test]
fn 放一只() {
    let mut t = town(Flat::default(), MORNING);
    stand(&mut t, DVec3::new(0.5, 64.0, 0.5));
    t.g.inv.items[0] = Some(st("iron_golem_spawn_egg", 1));
    use_on(&mut t, IVec3::new(2, 63, 0), IVec3::Y);
    let [id] = golems(&t)[..] else { panic!("刷怪蛋应放出一只铁傀儡") };
    let m = t.mob(id);
    assert!((m.width() - 1.4).abs() < 1e-6 && (m.height() - 2.7).abs() < 1e-6, "{} × {}", m.width(), m.height());
    let has = [Attribute::MaxHealth, Attribute::MovementSpeed, Attribute::AttackDamage, Attribute::KnockbackResistance].map(|a| m.attribute_value(a));
    assert_eq!((m.health, has), (100.0, [100.0, 0.25, 15.0, 1.0]));
    assert!(!own(m).player_created, "不是玩家堆的");

    // 30 格高
    let m = t.g.mobs.get_mut(id).expect("还在");
    m.pos.y = 94.0;
    (m.old, m.on_ground) = (m.pos, false);
    let landed = (1..200).find(|_| {
        t.tick();
        (t.mob(id).pos.y - 64.0).abs() < 1e-6 && t.mob(id).on_ground
    });
    // 自由落体 30 格要三十多刻
    assert!(landed.is_some_and(|n| n > 20), "前提：从高处落到了地上：{landed:?}");
    assert_eq!(t.mob(id).health, 100.0, "摔不疼");

    // 五格深的水井，爬不出来
    let water = block("water");
    let well: Vec<_> = (0..45).map(|n| (IVec3::new(10 + n % 3, 59 + n / 9, n / 3 % 3), water)).collect();
    t.set(&well);
    let m = t.g.mobs.get_mut(id).expect("还在");
    m.pos = DVec3::new(11.5, 59.0, 1.5);
    m.old = m.pos;
    for n in 0..1200 {
        t.tick();
        let m = t.mob(id);
        assert!(m.eye().y < 63.5, "前提：第 {n} 刻眼睛在水下：{}", m.eye());
        assert_eq!(m.health, 100.0, "第 {n} 刻：不会淹死");
    }
}

// ---------------- 打架 ----------------

/// 能力 vanilla-extra-iron-golem / 需求「打架」 / 场景「打僵尸」
#[test]
fn 打僵尸() {
    // 玩家打不着：僵尸和苦力怕不会去找他
    let (mut g, _rules) = arena(MIDNIGHT, false);
    let id = put(&mut g, "iron_golem", 12.0);
    let start = mob(&g, id).pos;
    let zombie = g.mobs.spawn(kind("zombie"), start + DVec3::Z * 8.0, false, false);
    let creeper = g.mobs.spawn(kind("creeper"), start - DVec3::Z * 8.0, false, false);
    // 一下最多 21.5：多给些血，好看它挨了头一下以后飞多高
    g.mobs.get_mut(zombie).unwrap().health = 40.0;
    let untouched = |g: &Game| {
        assert_ne!(mob(g, id).target, creeper, "不盯苦力怕");
        assert_eq!(mob(g, creeper).health, 20.0, "不碰苦力怕");
    };
    let (mut top, mut walked, mut dead) = (64.0f64, 0.0f64, false);
    for _ in 0..1200 {
        g.mob_ticks(1);
        untouched(&g);
        walked = walked.max((mob(&g, id).pos - start).length());
        match g.mobs.get(zombie).filter(|m| m.alive()) {
            Some(m) => top = top.max(m.pos.y),
            None => {
                dead = true;
                break;
            }
        }
    }
    assert!(dead, "1200 刻里该打死僵尸");
    assert!(walked > 1.0, "它走过去的，走了 {walked:.2} 格");
    // 平常的击退往上 0.4，飞不到 1.2 格；再加 0.4 飞三格多
    assert!(top > 66.0, "僵尸往上飞，最高 {top:.2}");
    // 僵尸没了，只剩苦力怕
    for _ in 0..400 {
        g.mob_ticks(1);
        untouched(&g);
    }
}

/// 能力 vanilla-extra-iron-golem / 需求「打架」 / 场景「还手」
#[test]
fn 还手() {
    let (mut g, _rules) = arena(NOON, true);
    let id = put(&mut g, "iron_golem", 2.0);
    // 没惹它时不打人
    for _ in 0..100 {
        g.mob_ticks(1);
        assert_eq!(mob(&g, id).target, 0, "前提：没惹它");
    }
    let mut n = 0;
    while g.struck.len() < 40 {
        assert!(n < 4000, "4000 刻里只打了 {} 下", g.struck.len());
        if n % 200 == 0 {
            hit(&mut g, id);
        }
        g.mob_ticks(1);
        n += 1;
        if g.struck.len() == 1 {
            // 测试世界里玩家自己不走，往上的速度只有它给的；挨第二下之前一直是这个数
            assert!((g.player.delta.y - 0.4).abs() < 1e-6, "打中了往上抛 0.4：{}", g.player.delta);
        }
    }
    let k = kind("iron_golem");
    let mut seen = BTreeSet::new();
    for &(by, damage, _) in &g.struck {
        // 15 / 2 + nextInt(15)
        assert!(by == k && (7.5..=21.5).contains(&damage) && (damage - 7.5).fract() == 0.0, "{by:?} 打了 {damage}");
        seen.insert((damage - 7.5) as i32);
    }
    assert!(seen.len() >= 5, "每一下有大有小：{seen:?}");

    // 自己堆的
    let (mut g, _rules) = arena(NOON, true);
    let id = put(&mut g, "iron_golem", 2.0);
    golem_of(&mut g, id).player_created = true;
    g.mob_ticks(1);
    for n in 0..400 {
        if n % 100 == 0 {
            hit(&mut g, id);
        }
        g.mob_ticks(1);
        assert_eq!(mob(&g, id).target, 0, "自己堆的不还手");
    }
    assert!(g.struck.is_empty(), "{:?}", g.struck);
}

/// 能力 vanilla-extra-iron-golem / 需求「打架」 / 场景「怪物也打它」
#[test]
fn 怪物也打它() {
    for (name, fights) in [("zombie", true), ("skeleton", true), ("spider", true), ("slime", true), ("creeper", false), ("enderman", false)] {
        // 玩家在 20 格外，打不着
        let (mut g, _rules) = arena(MIDNIGHT, false);
        let id = put(&mut g, "iron_golem", 20.0);
        // 它不动手：怪物盯上它只能是自己挑的，不是还手
        g.mobs.get_mut(id).unwrap().set(flag::NO_AI, true);
        // 骷髅的弓在 `finalizeSpawn` 里拿
        let foe = if name == "skeleton" { finalized(&mut g, name, 24.0) } else { put(&mut g, name, 24.0) };
        if name == "slime" {
            // 最小的不伤人
            vanilla_extra::slime::set_size(g.mobs.get_mut(foe).unwrap(), 4);
        }
        let mut aimed = false;
        for _ in 0..1200 {
            g.mob_ticks(1);
            aimed |= mob(&g, foe).target == id;
            if aimed && mob(&g, id).health < 100.0 {
                break;
            }
        }
        assert_eq!((aimed, mob(&g, id).health < 100.0), (fights, fights), "{name}：盯上它、打伤它");
    }
}

// ---------------- 护着村民 ----------------

/// 一间屋子里有铁傀儡、村民和生存模式的玩家，村民对玩家的名声是 `-gossip`。
fn grudge(gossip: i32, player_created: bool) -> (Town, u32) {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 4);
    stand(&mut t, DVec3::new(0.5, 64.0, 2.5));
    let villager = t.villager(at(-2, 0));
    t.edit(villager, |v| v.gossips.add(ME, GossipType::MinorNegative, gossip));
    assert_eq!(t.v(villager).gossips.reputation(ME), -gossip, "前提：名声");
    let id = spawn(&mut t, "iron_golem", DVec3::new(2.5, 64.0, 0.5));
    t.g.mobs.get_mut(id).and_then(|m| m.data_mut::<IronGolem>()).expect("铁傀儡自己的字段").player_created = player_created;
    assert_eq!(t.g.player.vitals.health, 20.0, "前提：玩家满血");
    (t, id)
}

/// 能力 vanilla-extra-iron-golem / 需求「护着村民」 / 场景「名声坏的」
#[test]
fn 名声坏的() {
    let (mut t, id) = grudge(100, false);
    let hurt = (0..400).any(|_| {
        t.tick();
        t.g.player.vitals.health < 20.0
    });
    assert!(hurt, "名声 -100：打玩家");
    assert!(t.mob(id).target_ref().is_some_and(|e| e.is_player()) || !t.g.player.alive(), "打的是玩家");

    // 差一点的，和玩家堆的
    for (gossip, player_created) in [(99, false), (100, true)] {
        let (mut t, id) = grudge(gossip, player_created);
        for _ in 0..400 {
            t.tick();
            assert_eq!((t.mob(id).target, t.g.player.vitals.health), (0, 20.0), "名声 -{gossip}、玩家堆的 {player_created}：不打");
        }
    }
}

// ---------------- 在村里走 ----------------

/// 村子：(0, 0) 有一个占着的堆肥桶，所在的区段是中心，隔一个区段以内算村里（x 到 31）。玩家站在两群铁傀儡中间，都离他 32 格以内。
fn village() -> Town {
    let mut t = town(Flat::default(), MORNING);
    stand(&mut t, DVec3::new(24.5, 64.0, 20.5));
    t.set(&[(at(0, 0), block("composter"))]);
    t.tick();
    let taken = t.g.mobs.poi.take(|_| true, |_, _| true, at(0, 0), 2);
    assert_eq!(taken, Some(at(0, 0)), "前提：堆肥桶占得到");
    t.tick();
    assert_eq!([0, 16, 32].map(|x| t.g.mobs.poi.sections_to_village(at(x, 0))), [0, 1, 2], "前提：离中心几个区段");
    t
}

/// 能力 vanilla-extra-iron-golem / 需求「在村里走」 / 场景「走回村子」
#[test]
fn 走回村子() {
    let mut t = village();
    let id = spawn(&mut t, "iron_golem", DVec3::new(44.5, 64.0, 8.5));
    assert!(!t.g.mobs.poi.is_village(t.mob(id).cell()), "前提：在村外");
    let entered = (0..4000).any(|_| {
        t.tick();
        t.g.mobs.poi.is_village(t.mob(id).cell())
    });
    assert!(entered, "走回了村子，现在在 {}", t.mob(id).pos);

    // 村外的每两刻五分之一的机会往回走，村里的只剩 240 刻一次的闲逛：同样 60 刻里动身的只数差得多
    let set_off = |xs: [i32; 5]| {
        let mut t = village();
        let ids: Vec<u32> = (0..20).map(|n| spawn(&mut t, "iron_golem", at(xs[n % 5], 1 + 4 * (n / 5) as i32).as_dvec3() + DVec3::new(0.5, 0.0, 0.5))).collect();
        let mut gone = BTreeSet::new();
        for _ in 0..60 {
            t.tick();
            gone.extend(ids.iter().copied().filter(|id| !t.mob(*id).navigation_done()));
        }
        gone.len()
    };
    let (outside, inside) = (set_off([34, 37, 40, 43, 46]), set_off([3, 6, 9, 12, 15]));
    assert!(outside >= 16, "村外 20 只里动身的有 {outside} 只");
    assert!(inside <= 11, "村里不往回赶，20 只里动身的有 {inside} 只");
}

/// 一片水，水里隔开的一格格石头上站着 20 只铁傀儡，各有一个村民在 3 格外（不会动）。
/// 闲逛只肯去能站的地方，四面是水就哪儿也不去，不然它多半会打断递花（原版闲逛的优先级更高）。
fn islets(clock: i64) -> (Game, RulesDir, Vec<(u32, u32)>) {
    let (mut g, rules) = arena(clock, false);
    let water = block("water");
    for x in -38..=38 {
        for z in -38..=38 {
            g.world.set(IVec3::new(x, 63, z), water);
        }
    }
    let mut pairs = Vec::new();
    // 都离玩家 32 格以内：再远的隔刻才想一次
    for (i, j) in (-2..=2).flat_map(|i| (-2..=2).map(move |j| (i, j))).filter(|(i, j): &(i32, i32)| (1..4).contains(&(i.abs() + j.abs()))) {
        let mut put = |name: &str, z: i32| {
            let p = at(i * 12, j * 12 + z);
            g.world.set(p - IVec3::Y, STONE);
            g.mobs.spawn(kind(name), p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), false, false)
        };
        let (golem, villager) = (put("iron_golem", 0), put("villager", 3));
        g.mobs.get_mut(villager).unwrap().set(flag::NO_AI, true);
        pairs.push((golem, villager));
    }
    assert_eq!(pairs.len(), 20);
    (g, rules, pairs)
}

/// 能力 vanilla-extra-iron-golem / 需求「在村里走」 / 场景「递花」
#[test]
fn 递花() {
    let (mut g, _rules, pairs) = islets(NOON);
    // 每只递了几刻、上一刻还剩多少
    let mut runs = vec![(0u32, 0i32); pairs.len()];
    let mut whole = None;
    // 每只平均 16000 刻掷中一次，20 只一共大约 800 刻一次
    for _ in 0..20_000 {
        g.mob_ticks(1);
        for (run, &(golem, villager)) in runs.iter_mut().zip(&pairs) {
            let (a, b) = (mob(&g, golem), mob(&g, villager));
            let left = own(a).flower_tick;
            if left <= 0 {
                // 偶尔被闲逛打断的不算
                if run.0 >= 398 {
                    whole = Some(run.0);
                }
                *run = (0, 0);
                continue;
            }
            if run.0 == 0 {
                assert!((399..=400).contains(&left), "从 400 数起：{left}");
            } else {
                assert_eq!(left, run.1 - 1, "一刻数一下");
            }
            *run = (run.0 + 1, left);
            // 头一刻转 30 度，早就转过来了
            if run.0 > 60 {
                let d = b.pos - a.pos;
                let want = (-d.x).atan2(d.z).to_degrees() as f32;
                let off = ((a.head - want + 540.0).rem_euclid(360.0) - 180.0).abs();
                assert!(off < 15.0, "看着村民，差 {off} 度");
                assert!((a.pos - a.old).with_y(0.0).length() < 1e-3, "站着不动");
            }
        }
        if whole.is_some() {
            break;
        }
    }
    let ticks = whole.expect("20000 刻里该有一只递完一朵");
    // 举着的有 400 刻；开始和放下在一刻的前头还是后头，数出来差一两刻（原版自己是 399）
    assert!((398..=401).contains(&ticks), "递了 {ticks} 刻");

    // 夜里：同样的摆法，白天该递十来次
    let (mut g, _rules, pairs) = islets(MIDNIGHT);
    for _ in 0..8_000 {
        g.mob_ticks(1);
        assert!(pairs.iter().all(|p| own(mob(&g, p.0)).flower_tick == 0), "夜里不递");
    }
}

// ---------------- 修补和裂纹 ----------------

/// 能力 vanilla-extra-iron-golem / 需求「修补和裂纹」 / 场景「修补」
#[test]
fn 修补() {
    let mut t = town(Flat::default(), MORNING);
    let id = spawn(&mut t, "iron_golem", DVec3::new(0.5, 64.0, 0.5));
    t.tick();
    t.g.mobs.get_mut(id).expect("还在").health = 60.0;
    t.g.inv.items[0] = Some(st("iron_ingot", 5));
    let after = [0; 3].map(|_| {
        t.click(id);
        (t.mob(id).health, t.g.inv.items[0].as_ref().map_or(0, |s| s.count))
    });
    assert_eq!(after, [(85.0, 4), (100.0, 3), (100.0, 3)], "每次以后的血和剩下的铁锭");
}

/// 能力 vanilla-extra-iron-golem / 需求「修补和裂纹」 / 场景「裂纹的声音」
#[test]
fn 裂纹的声音() {
    let (mut g, _rules) = arena(NOON, false);
    let id = put(&mut g, "iron_golem", 5.0);
    g.mob_ticks(1);
    for (damage, left, sounds) in [(20.0, 80.0, 0), (10.0, 70.0, 1)] {
        let i = g.mobs.find(id).unwrap();
        assert!(g.mobs.hurt(&g.world, i, damage, 0, None, 0.0), "前提：打中了");
        // 挨过一下以后 20 刻里不再受伤
        g.mob_ticks(21);
        assert_eq!(mob(&g, id).health, left, "前提：没有护甲");
        assert_eq!(heard(&g, "entity.iron_golem.damage"), sounds, "剩 {left} 血时响过几声");
    }
}

// ---------------- 堆出来 ----------------

/// 下面那块铁块在这里，身子在上面一格，头再上面一格。
const FOOT: IVec3 = at(2, 0);
const BODY: IVec3 = IVec3::new(2, 65, 0);
const HEAD: IVec3 = IVec3::new(2, 66, 0);

/// 玩家站在 [`FOOT`] 南边 3 格，手里拿着一个 `held`。
fn builder(held: &str) -> Town {
    let mut t = town(Flat::default(), MORNING);
    stand(&mut t, DVec3::new(2.5, 64.0, 3.5));
    t.g.inv.items[0] = Some(st(held, 1));
    t
}

/// 四块铁块的位置，胳膊朝 `arm` 和反方向伸。
fn tee(arm: IVec3) -> [IVec3; 4] {
    [FOOT, BODY, BODY + arm, BODY - arm]
}

fn irons(cells: &[IVec3]) -> Vec<(IVec3, BlockId)> {
    cells.iter().map(|p| (*p, block("iron_block"))).collect()
}

/// 正好一只玩家堆的，站在下面那块铁块的位置，五块都没了。
#[track_caller]
fn built(t: &Town, arm: IVec3) {
    let [id] = golems(t)[..] else { panic!("应正好一只铁傀儡：{:?}", golems(t)) };
    let m = t.mob(id);
    assert!(own(m).player_created, "是玩家堆的");
    let want = FOOT.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    // 原版放在高 0.05 的地方，自己落下去
    assert!((m.pos - want).with_y(0.0).length() < 0.1 && (64.0..=64.06).contains(&m.pos.y), "站在 {}，应在 {want}", m.pos);
    for p in tee(arm).into_iter().chain([HEAD]) {
        assert_eq!(cell(t, p), AIR, "{p} 的方块没了");
    }
}

/// 能力 vanilla-extra-iron-golem / 需求「堆出来」 / 场景「堆一只」
#[test]
fn 堆一只() {
    for (head, arm) in [("carved_pumpkin", IVec3::X), ("jack_o_lantern", IVec3::Z)] {
        let mut t = builder(head);
        t.set(&irons(&tee(arm)));
        t.tick();
        assert!(golems(&t).is_empty(), "前提：没有头还不算");
        use_on(&mut t, BODY, IVec3::Y);
        t.tick();
        t.tick();
        built(&t, arm);
    }
    // 谁放的南瓜都算：命令放的
    let mut t = builder("carved_pumpkin");
    t.set(&irons(&tee(IVec3::X)));
    let out = t.g.execute("setblock 2 66 0 minecraft:carved_pumpkin", PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "setblock 报错：{:?}", out.error);
    t.tick();
    t.tick();
    built(&t, IVec3::X);
}

/// 能力 vanilla-extra-iron-golem / 需求「堆出来」 / 场景「堆不成」
#[test]
fn 堆不成() {
    // 手臂底下、头旁边有石头
    for stone in [FOOT + IVec3::X, HEAD - IVec3::X] {
        let mut t = builder("carved_pumpkin");
        t.set(&irons(&tee(IVec3::X)));
        t.set(&[(stone, STONE)]);
        use_on(&mut t, BODY, IVec3::Y);
        for _ in 0..5 {
            t.tick();
        }
        assert!(golems(&t).is_empty(), "{stone} 有石头：没有铁傀儡");
        assert_eq!(reg().block(cell(&t, HEAD)).name, "carved_pumpkin", "南瓜放上了，还在");
        assert!(tee(IVec3::X).iter().all(|p| cell(&t, *p) == block("iron_block")) && cell(&t, stone) == STONE, "{stone} 有石头：方块还在");
    }
    // 先放南瓜，最后放铁块
    let mut t = builder("iron_block");
    let last = BODY - IVec3::X;
    t.set(&[(HEAD, block("carved_pumpkin"))]);
    t.set(&irons(&[FOOT, BODY, BODY + IVec3::X]));
    use_on(&mut t, BODY, -IVec3::X);
    assert_eq!(cell(&t, last), block("iron_block"), "前提：玩家放上了最后一块");
    for _ in 0..5 {
        t.tick();
    }
    assert!(golems(&t).is_empty(), "先放南瓜的不算");
    assert!(tee(IVec3::X).iter().all(|p| cell(&t, *p) == block("iron_block")), "铁块还在");
    assert_eq!(cell(&t, HEAD), block("carved_pumpkin"), "南瓜还在");
}

/// 能力 vanilla-extra-iron-golem / 需求「堆出来」 / 场景「发射器放南瓜」
#[test]
fn 发射器放南瓜() {
    let mut t = builder("stick");
    let (dispenser, power) = (HEAD - IVec3::Z, HEAD - IVec3::Z * 2);
    let facing = reg().with(block("dispenser"), "facing", "south");
    assert!(reg().is(facing, "facing", "south"), "前提：朝南，对着头那一格");
    t.set(&irons(&tee(IVec3::X)));
    t.set(&[(dispenser, facing)]);
    edit(&mut t.w, &mut t.g.lv, |e| e.entity(dispenser).items[0] = Some(st("carved_pumpkin", 2)));
    let inside = |t: &Town| t.g.lv.entities[&dispenser].items.iter().flatten().map(|s| (s.name(), s.count)).collect::<Vec<_>>();
    let failed = |sounds: &[String]| sounds.iter().filter(|s| s.contains("block.dispenser.fail")).count();

    // 发射器晚 4 刻才动
    t.set(&[(power, block("redstone_block"))]);
    let sounds = listen(&mut t, 8);
    built(&t, IVec3::X);
    assert_eq!((inside(&t), failed(&sounds)), (vec![("carved_pumpkin", 1)], 0), "头一次用掉一个");

    t.set(&[(power, AIR)]);
    listen(&mut t, 8);
    t.set(&[(power, block("redstone_block"))]);
    let sounds = listen(&mut t, 8);
    assert_eq!((inside(&t), failed(&sounds)), (vec![("carved_pumpkin", 1)], 1), "第二次没成，南瓜还在里面");
    assert_eq!(golems(&t).len(), 1, "没有多出来");
    assert_eq!(cell(&t, HEAD), AIR, "没有放下去");
}

// ---------------- 村民叫铁傀儡 ----------------

/// 一间屋子里 `n` 个村民，都在 10 格以内；`slept` = 刚睡过觉。
fn crowd(n: usize, slept: bool) -> (Town, Vec<u32>) {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 4);
    let ids: Vec<u32> = [(-2, -2), (2, -2), (-2, 2), (2, 2), (0, 2)][..n].iter().map(|(x, z)| t.villager(at(*x, *z))).collect();
    // 走过一刻才有记忆
    t.tick();
    let now = t.g.lv.time as i64;
    for id in &ids {
        let b = t.g.mobs.get_mut(*id).and_then(Mob::brain_mut).expect("有 Brain");
        if slept {
            b.set_memory(&mem::LAST_SLEPT, now);
        }
        assert_eq!(b.memory(&mem::LAST_SLEPT).copied(), slept.then_some(now), "前提：睡没睡过");
        assert!(!b.has_memory(&mem::GOLEM_DETECTED_RECENTLY), "前提：没见过铁傀儡");
    }
    (t, ids)
}

/// 聊得起来的时限，和「传开」一样。
const CHAT: u32 = 6000;

/// 聊过天也没叫出来：有谁听到了别人的闲话，再过 1200 刻（又轮到聊一次）还是没有铁傀儡。
/// 聊一次只有一边听另一边的（`Villager.gossip`），所以每只各有一条自己的，哪两只聊、谁听谁的都看得出来。
fn nobody_calls(mut t: Town, ids: &[u32]) {
    let who = |k: usize| [77, 0, 0, k as i32];
    for (k, id) in ids.iter().enumerate() {
        t.edit(*id, |v| v.gossips.add(who(k), GossipType::MinorNegative, 25));
    }
    let heard = |t: &Town| ids.iter().enumerate().any(|(k, id)| (0..ids.len()).any(|o| o != k && t.v(*id).gossips.value(who(o), GossipType::MinorNegative) > 0));
    let mut chatted = None;
    for n in 0..CHAT + 1200 {
        t.live(Activity::IDLE);
        assert!(golems(&t).is_empty(), "第 {n} 刻：不该有铁傀儡");
        if chatted.is_none() && heard(&t) {
            chatted = Some(n);
        }
        if chatted.is_some_and(|at| n >= at + 1200) {
            return;
        }
    }
    panic!("前提：{CHAT} 刻里该聊过天（{chatted:?}）");
}

/// 能力 vanilla-extra-iron-golem / 需求「村民叫铁傀儡」 / 场景「聊天叫的」
#[test]
fn 聊天叫的() {
    let (mut t, _) = crowd(5, true);
    t.until(Activity::IDLE, CHAT, "叫出一只铁傀儡", |t| !golems(t).is_empty());
    let [id] = golems(&t)[..] else { panic!("只叫一只：{:?}", golems(&t)) };
    assert!(!own(t.mob(id)).player_created, "不是玩家堆的");
    assert_ne!(t.mob(id).attribute_value(Attribute::FollowRange), 16.0, "叫出来的走过 finalizeSpawn，跟踪距离加了一点");
    // 见过铁傀儡记 599 刻，这段时间里别的几对照样聊天
    for n in 0..590 {
        t.live(Activity::IDLE);
        assert_eq!(golems(&t), [id], "叫出来以后第 {n} 刻：不再多");
    }

    let (t, ids) = crowd(4, true);
    nobody_calls(t, &ids);
}

/// 能力 vanilla-extra-iron-golem / 需求「村民叫铁傀儡」 / 场景「吓得叫的」
#[test]
fn 吓得叫的() {
    // 屋子中间一只不会动的僵尸；晒不到太阳，不然不到一分钟就烧死了
    let scared = |n: usize| {
        let (mut t, ids) = crowd(n, true);
        t.w.shade = true;
        let zombie = spawn(&mut t, "zombie", DVec3::new(0.5, 64.0, 0.5));
        t.g.mobs.get_mut(zombie).expect("刚放的").set(flag::NO_AI, true);
        (t, ids, zombie)
    };
    let panicking = |t: &Town, ids: &[u32]| ids.iter().all(|id| t.mob(*id).brain().is_some_and(|b| b.is_active(Activity::PANIC)));

    let (mut t, ids, _) = scared(3);
    let mut waited = 0;
    while golems(&t).is_empty() {
        assert!(waited < FIND, "{FIND} 刻里该叫出一只，都在逃命：{}", panicking(&t, &ids));
        t.tick();
        waited += 1;
    }
    let [id] = golems(&t)[..] else { panic!("只叫一只：{:?}", golems(&t)) };
    assert!(!own(t.mob(id)).player_created, "不是玩家堆的");
    assert_ne!(t.mob(id).attribute_value(Attribute::FollowRange), 16.0, "叫出来的走过 finalizeSpawn，跟踪距离加了一点");
    for _ in 0..300 {
        t.tick();
        assert_eq!(golems(&t), [id], "不再多");
    }

    let (mut t, ids, zombie) = scared(2);
    // 看得见谁 20 刻看一次
    for _ in 0..60 {
        t.tick();
    }
    assert!(panicking(&t, &ids), "前提：都在逃命");
    for n in 0..FIND {
        t.tick();
        assert!(golems(&t).is_empty(), "第 {n} 刻：两只叫不出来");
    }
    assert!(t.mob(zombie).alive() && panicking(&t, &ids), "前提：一直在逃命");
}

/// 能力 vanilla-extra-iron-golem / 需求「村民叫铁傀儡」 / 场景「没睡过的」
#[test]
fn 没睡过的() {
    let (t, ids) = crowd(5, false);
    nobody_calls(t, &ids);
}

// ---------------- 和原版源码对照补的 ----------------

/// 隐身、没穿盔甲的玩家要近到两格左右才看得见（`getVisibilityPercent`），名声再坏也找不到他。
#[test]
fn 隐身的找不到() {
    for unseen in [false, true] {
        let mut t = town(Flat::default(), MORNING);
        stand(&mut t, DVec3::new(0.5, 64.0, 0.5));
        let villager = t.villager(at(0, 3));
        t.edit(villager, |v| v.gossips.add(ME, GossipType::MinorNegative, 100));
        t.g.mobs.get_mut(villager).expect("刚放的").set(flag::NO_AI, true);
        let id = spawn(&mut t, "iron_golem", DVec3::new(8.5, 64.0, 0.5));
        if unseen {
            let out = t.g.execute("effect give @a minecraft:invisibility infinite", PermissionLevel::Owners, &mut t.w);
            assert!(out.error.is_none(), "前提：{:?}", out.error);
        }
        let mut aimed = false;
        for _ in 0..20 {
            t.tick();
            aimed |= t.mob(id).target != 0;
        }
        assert_eq!(aimed, !unseen, "隐身 {unseen}");
    }
}

/// 打死了就不恨了（规则 `forgive_dead_players`，默认开着），重生在旁边也不接着打；规则关着的接着恨。
#[test]
fn 打死了就算了() {
    for forgive in [true, false] {
        let mut t = town(Flat::default(), MORNING);
        t.g.lv.game_rules.set(Rule::FORGIVE_DEAD_PLAYERS, forgive as i32);
        stand(&mut t, DVec3::new(0.5, 64.0, 0.5));
        let id = spawn(&mut t, "iron_golem", DVec3::new(6.5, 64.0, 0.5));
        let i = t.g.mobs.find(id).expect("刚放的");
        assert!(t.g.mobs.hurt(&game::access::Sight(&t.w), i, 1.0, PLAYER, Some(t.g.player.pos), 0.0), "前提：打中了");
        for _ in 0..5 {
            t.tick();
        }
        assert_eq!(t.mob(id).target, PLAYER, "前提：恨上了");
        t.g.player.vitals.dead = Some(String::new());
        for _ in 0..5 {
            t.tick();
        }
        t.g.player.vitals.dead = None;
        stand(&mut t, DVec3::new(0.5, 64.0, 0.5));
        t.tick();
        assert_eq!(own(t.mob(id)).anger.at.is_none(), forgive, "规则 {forgive}：还恨不恨");
    }
}

/// 脚步声的音量是 1（`playStepSound`）；叫出来的走过 `finalizeSpawn`，跟踪距离各不一样，堆出来的不走。
#[test]
fn 脚步声和跟踪距离() {
    let (mut g, _rules) = arena(NOON, false);
    let id = put(&mut g, "iron_golem", 3.0);
    let far = mob(&g, id).pos + DVec3::X * 20.0;
    g.mobs.spawn(kind("zombie"), far - DVec3::X * 8.0, false, false);
    let mut steps = Vec::new();
    for _ in 0..200 {
        g.mob_ticks(1);
        steps.extend(g.mobs.out.events.drain(..).filter_map(|e| match e {
            sim::level::Event::Cry { name: "minecraft:entity.iron_golem.step", volume, .. } => Some(volume),
            _ => None,
        }));
    }
    assert!(!steps.is_empty() && steps.iter().all(|v| *v == 1.0), "{steps:?}");

    let ranges: BTreeSet<u64> = (0..5)
        .map(|_| {
            let id = finalized(&mut g, "iron_golem", 10.0);
            mob(&g, id).attribute_value(Attribute::FollowRange).to_bits()
        })
        .collect();
    assert_eq!(ranges.len(), 5, "每只加一点随机的跟踪距离");
    assert_eq!(mob(&g, id).attribute_value(Attribute::FollowRange), 16.0);
}

// ---------------- 审查第 1 轮补的 ----------------

fn command(t: &mut Town, line: &str) {
    let out = t.g.execute(line, PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：{line} 报错：{:?}", out.error);
}

/// `who` 打它一下。
fn punch(t: &mut Town, id: u32, who: u32) {
    let i = t.g.mobs.find(id).expect("还在");
    let from = t.g.player.pos;
    assert!(t.g.mobs.hurt(&game::access::Sight(&t.w), i, 1.0, who, Some(from), 0.0), "前提：打中了");
}

/// 一个不会动、打不死的 `name`。
fn dummy(t: &mut Town, name: &str, p: DVec3) -> u32 {
    let id = spawn(t, name, p);
    let m = t.g.mobs.get_mut(id).expect("刚放的");
    m.set(flag::NO_AI, true);
    m.health = 10_000.0;
    id
}

/// 平常玩的那条路上，打中玩家以后先击退、再往上抛 0.4：比光是击退（往上最多 0.4）快得多。
#[test]
fn 把玩家抛起来() {
    let mut t = town(Flat::default(), MORNING);
    stand(&mut t, DVec3::new(0.5, 64.0, 0.5));
    // 一下最多 21.5，不然打死了
    command(&mut t, "effect give @a minecraft:resistance infinite 2");
    let id = spawn(&mut t, "iron_golem", DVec3::new(4.5, 64.0, 0.5));
    punch(&mut t, id, PLAYER);
    let hit = (0..200).any(|_| {
        t.tick();
        t.g.player.vitals.health < 20.0
    });
    assert!(hit && t.g.player.alive(), "前提：打中了，没死");
    assert!(t.g.player.delta.y > 0.6, "往上抛：{}", t.g.player.delta);
}

/// 隔着墙的不盯；盯上以后看不见了也不放弃（`NearestAttackableTargetGoal(…, mustSee = false)`）。
#[test]
fn 隔着墙的怪物() {
    let mut t = town(shady(), MORNING);
    let zombie = dummy(&mut t, "zombie", on(12, 0));
    // 四面和顶上围起来，留僵尸站的那一格
    let shell: Vec<IVec3> = (-1..=1).flat_map(|x| (0..3).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(12 + x, 64 + y, z)))).filter(|p| (p.x, p.z) != (12, 0) || p.y == 66).collect();
    let walls = |id: BlockId| shell.iter().map(|p| (*p, id)).collect::<Vec<_>>();
    t.set(&walls(STONE));
    let id = spawn(&mut t, "iron_golem", on(0, 0));
    for n in 0..200 {
        t.tick();
        assert_eq!(t.mob(id).target, 0, "第 {n} 刻：隔着墙看不见");
        put_back(&mut t, id, on(0, 0));
    }
    t.set(&walls(AIR));
    let seen = (0..200).any(|_| {
        t.tick();
        put_back(&mut t, id, on(0, 0));
        t.mob(id).target == zombie
    });
    assert!(seen, "墙没了就盯上");
    t.set(&walls(STONE));
    for n in 0..200 {
        t.tick();
        put_back(&mut t, id, on(0, 0));
        assert_eq!(t.mob(id).target, zombie, "第 {n} 刻：看不见了也不放弃");
    }
}

fn on(x: i32, z: i32) -> DVec3 {
    DVec3::new(x as f64 + 0.5, 64.0, z as f64 + 0.5)
}

/// 平地，晒不到太阳。
fn shady() -> Flat {
    let mut w = Flat::default();
    w.shade = true;
    w
}

/// 挪回原地。
fn put_back(t: &mut Town, id: u32, p: DVec3) {
    let m = t.g.mobs.get_mut(id).expect("还在");
    (m.pos, m.old) = (p, p);
}

/// 一格高的台阶走着就上去，不跳。
#[test]
fn 一步上一格() {
    let mut t = town(shady(), MORNING);
    let stage: Vec<_> = (-6..=6).flat_map(|x| (4..16).map(move |z| (IVec3::new(x, 64, z), STONE))).collect();
    t.set(&stage);
    dummy(&mut t, "zombie", on(0, 10) + DVec3::Y);
    let id = spawn(&mut t, "iron_golem", on(0, 0));
    let mut fastest = 0.0f64;
    let up = (0..400).any(|_| {
        t.tick();
        let m = t.mob(id);
        fastest = fastest.max(m.vel.y);
        m.pos.y >= 65.0
    });
    assert!(up, "走上了台子：{}", t.mob(id).pos);
    assert!(fastest < 0.2, "没有跳：{fastest}");
}

/// 挨着的怪物有二十分之一的机会被盯上（`doPush`），不管是不是一队的；目标选择器从不挑一队的。
#[test]
fn 挨着的怪物() {
    for (gap, aimed) in [(0.0, true), (4.0, false)] {
        let mut t = town(shady(), MORNING);
        let id = dummy(&mut t, "iron_golem", on(0, 0));
        // 目标选择器照常跑，才看得出它不挑一队的
        t.g.mobs.get_mut(id).expect("还在").set(flag::NO_AI, false);
        let zombie = dummy(&mut t, "zombie", on(0, 0) + DVec3::X * gap);
        command(&mut t, "team add rmc");
        command(&mut t, "team join rmc @e[type=!minecraft:player]");
        let hit = (0..400).any(|_| {
            put_back(&mut t, id, on(0, 0));
            put_back(&mut t, zombie, on(0, 0) + DVec3::X * gap);
            t.tick();
            t.mob(id).target == zombie
        });
        assert_eq!(hit, aimed, "离 {gap} 格");
    }
}

/// 规则 `universal_anger` 开着时被玩家打了，不直接盯上他（`HurtByTargetGoal`），要看得见才打；关着时看不见也盯上。
#[test]
fn 对所有玩家恼怒() {
    for universal in [false, true] {
        let mut t = town(Flat::default(), MORNING);
        t.g.lv.game_rules.set(Rule::UNIVERSAL_ANGER, universal as i32);
        stand(&mut t, on(8, 0));
        let shell: Vec<_> = (-1..=1).flat_map(|x| (0..3).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(8 + x, 64 + y, z)))).filter(|p| (p.x, p.z) != (8, 0) || p.y == 66).map(|p| (p, STONE)).collect();
        t.set(&shell);
        let id = spawn(&mut t, "iron_golem", on(0, 0));
        t.tick();
        punch(&mut t, id, PLAYER);
        let aimed = (0..60).any(|_| {
            t.tick();
            put_back(&mut t, id, on(0, 0));
            t.mob(id).target == PLAYER
        });
        assert_eq!(aimed, !universal, "规则 {universal}");
        if universal {
            // 看得见了就打
            t.set(&shell.iter().map(|p| (p.0, AIR)).collect::<Vec<_>>());
            let angry = (0..60).any(|_| {
                t.tick();
                put_back(&mut t, id, on(0, 0));
                t.mob(id).target == PLAYER
            });
            assert!(angry, "对玩家恼怒");
        }
    }
}

/// 恨的玩家退出以后，编号给了下一个进来的人：不打他；原来那个回来了，还在气头上的接着打。
#[test]
fn 编号给了下一个人() {
    let enter = |t: &mut Town, name: &str, n: u128| {
        let mut s = Someone::new(Me::new(name, n), GameMode::Survival);
        s.player = Player::new(on(6, 0), GameMode::Survival);
        (s.player.on_ground, s.spawned) = (true, true);
        t.g.join(s)
    };
    // 因为名声恨他的、因为挨打恨他的
    for gossip in [true, false] {
        let mut t = town(Flat::default(), MORNING);
        // 不会动，免得打死他
        let id = dummy(&mut t, "iron_golem", on(0, 0));
        t.g.mobs.get_mut(id).expect("还在").set(flag::NO_AI, false);
        let hates = |t: &mut Town, who: u32, ticks: u32| {
            (0..ticks).any(|_| {
                put_back(t, id, on(0, 0));
                t.tick();
                t.mob(id).target == who
            })
        };
        let bad = enter(&mut t, "乙", 2);
        if gossip {
            let v = t.villager(at(0, 3));
            t.g.mobs.get_mut(v).expect("刚放的").set(flag::NO_AI, true);
            t.edit(v, |v| v.gossips.add([0, 0, 0, 2], GossipType::MinorNegative, 100));
        } else {
            punch(&mut t, id, bad);
        }
        assert!(hates(&mut t, bad, 40), "前提：恨上了乙");
        // 一刻都没走
        t.g.leave(bad);
        assert_eq!(enter(&mut t, "丙", 3), bad, "前提：编号给了丙");
        assert!(!hates(&mut t, bad, 100), "不打丙");
        t.g.leave(bad);
        assert_eq!(enter(&mut t, "乙", 2), bad);
        assert!(hates(&mut t, bad, 40), "乙回来了接着打");
        // 丙还在，乙回来换了个编号
        t.g.leave(bad);
        assert_eq!(enter(&mut t, "丙", 3), bad);
        let new = enter(&mut t, "乙", 2);
        assert_ne!(new, bad, "前提：换了编号");
        assert!(hates(&mut t, new, 40), "换了编号也认得");
    }
}

/// 改坏的数不崩：恼怒的刻数是负的、很大的；村民睡觉的时刻早得离谱。
#[test]
fn 写坏的存档() {
    let mut t = town(Flat::default(), MORNING);
    for (x, n) in [(0, "-2147483648"), (4, "2147483648L"), (8, "-9223372036854775808L")] {
        command(&mut t, &format!("summon minecraft:iron_golem {x} 64 0 {{AngerTime:{n}}}"));
    }
    let ids = golems(&t);
    assert_eq!(ids.len(), 3, "前提：放了三只");
    for id in &ids {
        assert!(own(t.mob(*id)).anger.time >= 0, "不是负的");
    }
    for _ in 0..3 {
        t.tick();
    }

    let (mut t, ids) = crowd(5, true);
    for id in &ids {
        t.g.mobs.get_mut(*id).and_then(Mob::brain_mut).expect("有 Brain").set_memory(&mem::LAST_SLEPT, i64::MIN);
    }
    nobody_calls(t, &ids);
}
