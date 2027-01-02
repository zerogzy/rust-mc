use super::*;
use std::collections::HashMap;

/// y < 64 是草方块。
#[derive(Default)]
struct Flat(HashMap<IVec3, BlockId>);

impl View for Flat {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.get(&p).copied().unwrap_or(if p.y < 64 { world::GRASS } else { world::AIR })
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

#[test]
fn lethal_thorns_credits_wolf_owner_before_loot() {
    let mut mobs = empty();
    mobs.world.drops = true;
    let wolf = mobs.spawn(Kind::Wolf, at(1.0, 0.0), false, false);
    let i = mobs.find(wolf).unwrap();
    mobs.list[i].set(flag::TAME, true);
    mobs.list[i].owner = Some([1, 2, 3, 4]);
    let cow = mobs.spawn(Kind::Cow, at(2.0, 0.0), false, false);
    let mut m = mobs.list.pop().unwrap();
    assert_eq!(m.id, cow);
    let owner = Owner { by: By::Mob(Kind::Wolf), id: wolf, pos: at(1.0, 0.0) };
    let ty = crate::damage_type::vanilla().iter().find(|t| t.id == "minecraft:thorns").unwrap();
    mobs.suffer_held(&Flat::default(), &mut m, &After::Hurt { damage: 50.0, ty }, &owner);
    assert!(!m.alive());
    assert_eq!(m.player_credit, Some(([1, 2, 3, 4], 100)));
    assert!(mobs.out.events.iter().any(|e| matches!(e, Event::Xp { amount: 1..=3, .. })));
}

fn env(pos: DVec3) -> Env {
    Env { who: PLAYER, pos, eye: pos + DVec3::Y * 1.62, bbox: Aabb::at_feet(pos, 0.6, 1.8), seen: true, prey: true, sneaking: false, held: None, off: None, worn: [None; 4], look: DVec3::Z, aim: None, day: 6000.0, radius: 8, rain: false, thunder: false, clock: 6000, time: 0 }
}

fn none(_: IVec3) -> BlockId {
    world::AIR
}

fn at(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, 64.0, z)
}

/// 不自己放动物的。
fn empty() -> Mobs {
    let mut m = Mobs::new(7);
    m.skip = true;
    m.tick = 1000;
    for x in -12..=12 {
        for z in -12..=12 {
            m.seen.insert((x, z));
        }
    }
    m
}

#[test]
fn stays_on_the_ground_and_wanders() {
    let (v, mut m) = (Flat::default(), empty());
    for (i, k) in kind::ALL.into_iter().enumerate() {
        m.spawn(k, at(i as f64 * 5.0 - 40.0, 10.5), false, false);
    }
    let from: Vec<DVec3> = m.list.iter().map(|m| m.pos).collect();
    let mut e = env(at(0.5, 60.5));
    e.prey = false;
    for _ in 0..1200 {
        m.tick(&v, &e);
    }
    let all = kind::ALL.len();
    assert_eq!(m.list.len(), all);
    let moved = m.list.iter().zip(&from).filter(|(a, b)| a.pos.distance(**b) > 1.0).count();
    // 23 种时要 14 只以上，照这个比例
    assert!(moved * 23 >= all * 14, "{all} 只里只有 {moved} 只动过");
    assert!(m.list.iter().all(|m| (m.pos.y - 64.0).abs() < 1.0 || m.kind == Kind::Bee && m.pos.y < 74.0), "{:?}", m.list.iter().map(|m| m.pos.y).collect::<Vec<_>>());
}

#[test]
fn cow_follows_wheat_around_a_wall() {
    let (mut v, mut m) = (Flat::default(), empty());
    for x in -3..=3 {
        for y in 64..67 {
            v.0.insert(IVec3::new(x, y, 5), world::STONE);
        }
    }
    m.spawn(Kind::Cow, at(0.5, 8.5), false, false);
    let mut e = env(at(0.5, 0.5));
    (e.held, e.sneaking) = (Some("wheat"), true);
    for _ in 0..600 {
        m.tick(&v, &e);
    }
    let d = m.list[0].pos.distance(e.pos);
    assert!(d < 4.0, "离人还有 {d}，在 {}", m.list[0].pos);
}

/// 受惊的牛撞着两格高的玻璃墙不往上跳（`MoveControl.tick`：下一个路点比脚高才跳），也不会顶着墙不走了。
#[test]
fn scared_cow_does_not_jump_at_a_wall() {
    let mut v = Flat::default();
    let glass = world::id_of("glass").unwrap();
    for k in -4..=4 {
        for p in [(k, -4), (k, 4), (-4, k), (4, k)] {
            for y in 64..66 {
                v.0.insert(IVec3::new(p.0, y, p.1), glass);
            }
        }
    }
    let (mut bumps, mut cells) = (0, HashSet::new());
    for n in 0..8 {
        let mut m = empty();
        m.spawn(Kind::Cow, at(0.5 + n as f64 * 0.1, 0.5), false, false);
        let mut e = env(at(0.5, 60.5));
        e.prey = false;
        for _ in 0..600 {
            m.list[0].scare = 100;
            m.tick(&v, &e);
            let c = &m.list[0];
            assert!(c.pos.y == 64.0, "跳起来了：{}", c.pos);
            bumps += c.has(flag::BUMP) as u32;
            cells.insert((n, c.cell()));
        }
    }
    assert!(bumps > 20, "前提：撞着过墙，{bumps} 刻");
    // 里面是 7 × 7，每只都到处跑
    assert!(cells.len() > 8 * 20, "一共只到过 {} 格", cells.len());
}

/// 一格高的台阶照样跳上去。
#[test]
fn cow_jumps_up_a_block() {
    let (mut v, mut m) = (Flat::default(), empty());
    for x in -6..=6 {
        for z in -6..=4 {
            v.0.insert(IVec3::new(x, 64, z), world::STONE);
        }
    }
    m.spawn(Kind::Cow, at(0.5, 8.5), false, false);
    let mut e = env(DVec3::new(0.5, 65.0, 0.5));
    (e.held, e.sneaking) = (Some("wheat"), true);
    for _ in 0..300 {
        m.tick(&v, &e);
    }
    let pos = m.list[0].pos;
    assert!(pos.y == 65.0 && pos.distance(e.pos) < 4.0, "在 {pos}");
}

/// 斜着顶着墙、还在贴着墙滑，不算走不动。
#[test]
fn sliding_along_a_wall_is_not_stuck() {
    let (mut v, mut m) = (Flat::default(), empty());
    for x in -12..=12 {
        for y in 64..66 {
            v.0.insert(IVec3::new(x, y, 2), world::STONE);
        }
    }
    m.spawn(Kind::Cow, at(-6.5, 0.5), false, false);
    let mut e = env(at(0.5, 60.5));
    e.prey = false;
    let (mut bumps, mut stuck) = (0, 0);
    for _ in 0..100 {
        let c = &mut m.list[0];
        // 一直朝墙那边斜着走
        c.path.clear();
        (c.pace, c.goal) = (1.0, Some(c.pos + DVec3::new(8.0, 0.0, 8.0)));
        m.tick(&v, &e);
        bumps += m.list[0].has(flag::BUMP) as u32;
        stuck = stuck.max(m.list[0].stuck);
    }
    let pos = m.list[0].pos;
    assert!(bumps > 20 && pos.x > -4.0, "前提：顶着墙 {bumps} 刻，走到 {pos}");
    // 刚撞上的那一两刻还没滑起来
    assert!(stuck <= 6, "攒了 {stuck}");
}

/// 顶着什么才跳：最多高 1.125 格（`WalkNodeEvaluator.getMobJumpHeight`），贴着旁边的墙也照样看前面。
#[test]
fn what_a_cow_jumps_onto() {
    let id = |n: &str| world::id_of(n).unwrap_or_else(|| panic!("前提：有方块 {n}"));
    let snow = |n: &str| world::reg().with(id("snow"), "layers", n);
    let stone = world::STONE;
    // 连着北边的栅栏，横杆伸到牛跟前
    let fence = world::reg().with(id("oak_fence"), "north", "true");
    // 门楣：底面高 66.5，站在 65 上的牛离它只有 0.1
    let lintel = world::reg().with(id("stone_slab"), "type", "top");
    // 牛宽 0.9、高 1.4，南边 z = 1 是前面，东边 x = 1 是旁边。(说明, 脚高, 放什么, 往东偏多少, 跳不跳)
    let cases: [(&str, f64, Vec<([i32; 3], BlockId)>, f64, bool); 13] = [
        ("矮门洞", 64.0, vec![([0, 64, 1], stone), ([0, 66, 1], lintel)], 0.0, true),
        ("从土径上矮门洞", 63.9375, vec![([0, 63, 0], id("dirt_path")), ([0, 64, 1], stone), ([0, 66, 1], lintel)], 0.0, true),
        ("一格", 64.0, vec![([0, 64, 1], stone)], 0.0, true),
        ("两格", 64.0, vec![([0, 64, 1], stone), ([0, 65, 1], stone)], 0.0, false),
        ("栅栏", 64.0, vec![([0, 64, 1], fence)], 0.0, false),
        ("从土径上一格", 63.9375, vec![([0, 63, 0], id("dirt_path")), ([0, 64, 1], stone)], 0.0, true),
        ("方块上铺着地毯", 64.0, vec![([0, 64, 1], stone), ([0, 65, 1], id("white_carpet"))], 0.0, true),
        ("方块上两层雪", 64.0, vec![([0, 64, 1], stone), ([0, 65, 1], snow("2"))], 0.0, true),
        ("方块上三层雪", 64.0, vec![([0, 64, 1], stone), ([0, 65, 1], snow("3"))], 0.0, false),
        ("头顶矮", 64.0, vec![([0, 64, 1], stone), ([0, 66, 0], stone)], 0.0, false),
        ("贴着墙斜着上一格", 64.0, vec![([0, 64, 1], stone), ([1, 64, 0], stone), ([1, 65, 0], stone)], 0.3, true),
        ("贴着墙，前面也是墙", 64.0, vec![([0, 64, 1], stone), ([0, 65, 1], stone), ([1, 64, 0], stone), ([1, 65, 0], stone)], 0.3, false),
        ("前面空着", 64.0, vec![], 0.0, false),
    ];
    for (what, y, blocks, east, want) in cases {
        let (mut v, mut m) = (Flat::default(), empty());
        v.0.extend(blocks.into_iter().map(|(p, b)| (IVec3::from_array(p), b)));
        // 顶着前面和旁边的，离 1 只差一点
        m.spawn(Kind::Cow, DVec3::new(0.549, y, 0.549), false, false);
        let mut cow = m.list[0].clone();
        assert_eq!(cow.width(), 0.9, "前提");
        cow.set(flag::BUMP, true);
        let dir = DVec3::new(east, 0.0, 1.0).normalize();
        let blocked = !collide::no_collision(&Land(&v), &cow.bbox().offset(dir * 0.3), Ctx::default());
        assert_eq!(blocked, what != "前面空着", "前提：{what}");
        assert_eq!(m.ledge(&Land(&v), &cow, dir), want, "{what}");
        cow.set(flag::BUMP, false);
        assert!(!m.ledge(&Land(&v), &cow, dir), "{what}：没顶着");
    }
}

#[test]
fn breeding_shearing_taming() {
    let (v, mut m) = (Flat::default(), empty());
    let e = env(at(0.5, 0.5));
    for x in [2.5, 4.5] {
        m.spawn(Kind::Sheep, at(x, 2.5), false, false);
    }
    m.grid.build(&m.list);
    m.list[0].color = 14;
    m.list[1].color = 14;
    assert_eq!(m.interact(0, Some("shears"), &e, &none), Used::Wear);
    assert!(m.out.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "red_wool")));
    assert_eq!(m.interact(0, Some("shears"), &e, &none), Used::Pass);
    // 喂一口就求偶
    for i in [0, 1] {
        assert_eq!(m.interact(i, Some("wheat"), &e, &none), Used::Spend);
    }
    for _ in 0..400 {
        m.tick(&v, &e);
    }
    assert_eq!(m.list.len(), 3);
    assert!(m.list[2].baby() && m.list[2].color == 14);
    // 狼：喂到认主，坐下，再点站起来
    let id = m.spawn(Kind::Wolf, at(1.5, -3.5), false, false);
    let i = m.find(id).unwrap();
    for _ in 0..40 {
        if m.list[i].has(flag::TAME) {
            break;
        }
        assert_eq!(m.interact(i, Some("bone"), &e, &none), Used::Spend);
    }
    assert!(m.list[i].has(flag::TAME) && m.list[i].has(flag::SIT) && m.list[i].health == 40.0);
    assert_eq!(m.interact(i, None, &e, &none), Used::Done);
    assert!(!m.list[i].has(flag::SIT));
    // 打羊，狗上去帮忙
    let far = env(at(0.5, 0.5));
    m.hurt(&v, 0, 1.0, PLAYER, None, 0.4);
    for _ in 0..200 {
        m.tick(&v, &far);
    }
    assert!(m.get(1).is_none_or(|s| s.health < 7.0));
}

#[test]
fn fights_back_and_drops() {
    let (v, mut m) = (Flat::default(), empty());
    let e = env(at(0.5, 0.5));
    m.spawn(Kind::Wolf, at(3.5, 0.5), false, false);
    m.tick(&v, &e);
    m.hurt(&v, 0, 2.0, PLAYER, Some(e.pos), 0.4);
    let mut hits = 0;
    for _ in 0..200 {
        m.tick(&v, &e);
        hits += std::mem::take(&mut m.out.hits).len();
    }
    assert!(hits >= 3, "只咬了 {hits} 下");
    m.hurt(&v, 0, 99.0, PLAYER, Some(e.pos), 0.4);
    m.spawn(Kind::Pig, at(5.5, 0.5), false, false);
    m.out.events.clear();
    m.hurt(&v, 1, 99.0, PLAYER, Some(e.pos), 0.4);
    assert!(m.out.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "porkchop")));
    for _ in 0..25 {
        m.tick(&v, &e);
    }
    assert!(m.list.is_empty());
}

#[test]
fn herds_are_repeatable_and_leave() {
    let v = Flat::default();
    let mut m = Mobs::new(42);
    let mut e = env(at(0.5, 0.5));
    for _ in 0..80 {
        m.tick(&v, &e);
    }
    let first: Vec<(Kind, u8)> = m.list.iter().map(|m| (m.kind, m.variant)).collect();
    assert!((20..200).contains(&first.len()), "放了 {}", first.len());
    e.pos = at(5000.5, 0.5);
    for _ in 0..200 {
        m.tick(&v, &e);
    }
    assert!(m.list.iter().all(|m| m.pos.x > 3000.0));
}

/// 一千只挤在范围里，一刻要多久（打印出来看，不当硬指标）。
#[test]
fn thousand_is_cheap() {
    let (v, mut m) = (Flat::default(), empty());
    for i in 0..1000 {
        m.spawn(kind::ALL[i % kind::ALL.len()], at((i % 40) as f64 * 5.0 - 100.0, (i / 40) as f64 * 8.0 - 100.0), false, false);
    }
    let e = env(at(0.5, 0.5));
    for _ in 0..40 {
        m.tick(&v, &e);
    }
    let t = std::time::Instant::now();
    for _ in 0..200 {
        m.tick(&v, &e);
        m.out = Out::default();
    }
    println!("{} 只，每刻 {:.3} ms", m.list.len(), t.elapsed().as_secs_f64() * 1000.0 / 200.0);
}

#[test]
fn leads_and_saddles() {
    let (mut v, mut m) = (Flat::default(), empty());
    let cow = m.spawn(Kind::Cow, at(0.5, 2.5), false, false);
    let mut e = env(at(0.5, 0.5));
    assert_eq!(m.interact(0, Some("lead"), &e, &none), Used::Spend);
    // 牵着走：跟得上，不会绷断
    for k in 0..200 {
        e = env(at(0.5 + k as f64 * 0.15, 0.5));
        m.tick(&v, &e);
    }
    for _ in 0..80 {
        m.tick(&v, &e);
    }
    let c = m.get(cow).unwrap();
    assert!(c.leash == Some(Tie::Player) && c.pos.distance(e.pos) < 7.0, "{:?} {}", c.leash, c.pos);
    // 拴到栅栏上，人走了它不跑远
    let post = IVec3::new(32, 64, 2);
    v.0.insert(post, reg().default_of("oak_fence").unwrap());
    assert!(m.tie(post, PLAYER) && !m.tie(post, PLAYER));
    assert!(m.pick_knot(DVec3::new(32.5, 64.6, 5.0), DVec3::NEG_Z, 4.0).is_some_and(|k| k.0 == post));
    e = env(at(60.5, 0.5));
    for _ in 0..1500 {
        m.tick(&v, &e);
        assert!(m.get(cow).unwrap().pos.distance(leash::knot(post)) < 9.0);
    }
    // 栅栏没了：绳子掉下来
    v.0.remove(&post);
    m.out.events.clear();
    m.tick(&v, &e);
    assert!(m.list[0].leash.is_none() && m.out.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "lead")));
    // 猪：上鞍才能骑，拿钓竿才听话
    let pig = m.spawn(Kind::Pig, at(50.5, 0.5), false, false);
    let i = m.find(pig).unwrap();
    assert_eq!(m.interact(i, None, &e, &none), Used::Pass);
    assert_eq!(m.interact(i, Some("saddle"), &e, &none), Used::Spend);
    assert_eq!(m.interact(i, None, &e, &none), Used::Ride(pig));
    let run = |m: &mut Mobs| {
        let a = m.get(pig).unwrap().pos;
        for _ in 0..60 {
            let p = m.get(pig).unwrap().pos;
            assert!(m.steer(pig, 90.0, 0.0, 0.0, 0.0, true));
            m.tick(&v, &env(p + DVec3::Y * 3.0));
        }
        a.x - m.get(pig).unwrap().pos.x
    };
    let slow = run(&mut m);
    assert!(m.spur(pig) && !m.spur(pig));
    let fast = run(&mut m);
    assert!((4.0..12.0).contains(&slow) && fast > slow * 1.1, "{slow} {fast}");
}

#[test]
fn bees_make_honey_and_sting() {
    let (mut v, mut m) = (Flat::default(), empty());
    let r = reg();
    let hive = IVec3::new(0, 66, 0);
    let honey = |v: &Flat| r.get(v.block(hive), "honey_level").unwrap().parse::<i32>().unwrap();
    v.0.insert(hive, r.with(r.default_of("bee_nest").unwrap(), "facing", "south"));
    for x in 3..9 {
        v.0.insert(IVec3::new(x, 64, 4), r.default_of("poppy").unwrap());
    }
    v.0.insert(IVec3::new(3, 63, 2), r.default_of("wheat").unwrap());
    m.add_hive(hive);
    for k in 0..3 {
        m.spawn(Kind::Bee, at(k as f64, 4.5), false, false);
    }
    let mut e = env(at(10.5, 10.5));
    let mut out = 0;
    for _ in 0..14000 {
        m.tick(&v, &e);
        for (p, id) in std::mem::take(&mut m.out.blocks) {
            v.0.insert(p.into(), id);
        }
        m.out.events.clear();
        out += (m.list.len() < 3) as u32;
    }
    assert!(honey(&v) >= 2 && out > 2000, "蜜 {} 在巢里 {out}", honey(&v));
    assert_eq!(m.list.len() + m.hives[&hive].bees.len(), 3);
    // 晚上都回去
    e.day = 15000.0;
    for _ in 0..3000 {
        m.tick(&v, &e);
        m.out.blocks.clear();
    }
    assert_eq!((m.list.len(), m.hives[&hive].bees.len()), (0, 3));
    // 拆了巢：全出来追着蜇，蜇完会死
    v.0.remove(&hive);
    m.out.hits.clear();
    m.out.hit_by.clear();
    let mut stings = 0;
    for _ in 0..400 {
        m.tick(&v, &e);
        // 和游戏里一样：打伤了告诉它
        let by = std::mem::take(&mut m.out.hit_by);
        for (i, h) in std::mem::take(&mut m.out.hits).into_iter().enumerate() {
            stings += 1;
            by.iter().filter(|b| b.0 == i).for_each(|b| m.landed(h.3, b.1));
        }
    }
    assert!(m.hives.is_empty() && stings == 3, "蜇了 {stings}");
    for _ in 0..1400 {
        m.tick(&v, &e);
    }
    assert!(m.list.is_empty(), "还剩 {}", m.list.len());
}

/// 站着的牛一直朝 `look` 度看，每刻走完以后的 (头, 身体)，走 `n` 刻。牛自己会想起来走开，用头一个一直站着的种子。
fn standing(head: f32, look: f32, n: usize) -> Vec<(f32, f32)> {
    let e = env(at(0.5, 60.5));
    (0..200)
        .find_map(|seed| {
            let mut m = Mobs::new(seed);
            m.skip = true;
            m.spawn(Kind::Cow, at(0.5, 0.5), false, false);
            let c = &mut m.list[0];
            (c.yaw, c.yaw_o, c.head, c.head_o) = (0.0, 0.0, head, head);
            (c.gaze, c.look, c.look_left) = (2, look, 200);
            let mut turns = Vec::new();
            for _ in 0..n {
                m.tick(&Flat::default(), &e);
                let c = m.list.first()?;
                if c.goal.is_some() || c.pos != c.old {
                    return None;
                }
                turns.push((c.head, c.yaw));
            }
            Some(turns)
        })
        .expect("前提：有一直站着的牛")
}

// mod-entity-ai / Goal 选择器 / 原有生物不受影响（站着的牛身体跟着头转，照 `BodyRotationControl.clientTick`）
#[test]
fn standing_body_follows_the_head() {
    // 第 0 刻是头转过去的那一刻
    for (t, (head, yaw)) in standing(50.0, 50.0, 31).into_iter().enumerate() {
        assert!((head - 50.0).abs() < 1e-3, "第 {t} 刻头应不动，在 {head}");
        // 停了 10 刻以后，头能偏的度数从 75 每刻少 7.5
        let off = if t <= 13 { 50.0 } else { (75.0 - 7.5 * (t as f32 - 10.0)).max(0.0) };
        assert!((wrap(head - yaw) - off).abs() < 1e-3, "第 {t} 刻头离身体 {}，应是 {off}", wrap(head - yaw));
    }
}

// mod-entity-ai / Goal 选择器 / 原有生物不受影响（站着的牛往身后看：身体被头带着转。
// 头每转过 15 度才收一次身体，一刻转 10 度，所以两次之间头最多离开 75 + 10 度）
#[test]
fn standing_body_is_dragged_by_the_head() {
    let turns = standing(0.0, 170.0, 50);
    for (t, (head, yaw)) in turns.iter().enumerate() {
        assert!(wrap(head - yaw).abs() <= 85.001, "第 {t} 刻头离身体 {}", wrap(head - yaw));
    }
    let (head, yaw) = turns[turns.len() - 1];
    assert!(wrap(head - 170.0).abs() < 1e-3 && wrap(yaw - 170.0).abs() < 1e-3, "头和身体都转到了 170 度，实际 {head} {yaw}");
}

/// 走着的时候头离身体最多 75 度（`BodyRotationControl.rotateHeadIfNecessary`），身体朝着走的方向。
#[test]
fn head_stays_on_the_body_while_walking() {
    for k in [Kind::Cow, Kind::Sheep, Kind::Pig, Kind::Chicken, Kind::Wolf, Kind::Cat] {
        let (v, mut m) = (Flat::default(), empty());
        let e = env(at(0.5, 60.5));
        m.spawn(k, at(0.5, 0.5), false, false);
        // 背对着要去的地方（正西是 90 度）
        let c = &mut m.list[0];
        (c.yaw, c.yaw_o, c.head, c.head_o) = (-90.0, -90.0, -90.0, -90.0);
        (c.goal, c.pace) = (Some(at(-9.5, 0.5)), 1.0);
        let (mut turned, mut faced) = (0.0f32, false);
        for t in 0..60 {
            m.tick(&v, &e);
            let c = &m.list[0];
            let (step, off) = ((c.pos - c.old).with_y(0.0), wrap(c.head - c.yaw).abs());
            if step.length() < 0.02 {
                continue;
            }
            assert!(off <= 75.001, "{k:?} 第 {t} 刻头离身体 {off} 度");
            turned = turned.max(wrap(c.yaw + 90.0).abs());
            faced |= wrap(c.yaw - (-step.x).atan2(step.z).to_degrees() as f32).abs() < 5.0;
        }
        assert!(turned > 150.0, "前提：{k:?} 掉了头，只转了 {turned} 度");
        assert!(faced, "{k:?} 的身体没有朝着走的方向");
    }
}

/// 这一刻不走的（没有玩家、停着），交来的碰撞箱变了的格子不留着，也叫世界别再记。
#[test]
fn drops_shape_changes_when_nobody_ticks() {
    let v = Flat::default();
    for (freeze, players) in [(false, vec![]), (true, vec![env(at(0.5, 0.5))])] {
        let mut m = empty();
        m.freeze = freeze;
        m.minds = true;
        m.shape_changes.push(IVec3::ZERO);
        m.tick_all(&v, &players);
        assert!(m.shape_changes.is_empty() && !m.minds, "停着 {freeze}");
    }
}

/// 玩家走了，编号会给下一个人：在打他的、挨过他打的都不记着他。
#[test]
fn forgets_a_player_who_left() {
    let mut m = empty();
    m.spawn(Kind::Cow, at(0.5, 0.5), false, false);
    m.spawn(Kind::Cow, at(3.5, 0.5), false, false);
    for (i, who) in [PLAYER, PLAYER - 1].into_iter().enumerate() {
        let c = &mut m.list[i];
        (c.target, c.attacker) = (who, who);
        let e = c.ext_mut();
        (e.last_damage_by, e.last_hurt_by) = (Some(ai::EntityRef::Human(who)), Some((ai::EntityRef::Human(who), 5)));
    }
    m.forget(PLAYER);
    let left = |c: &Mob| (c.target, c.attacker, c.ext.as_ref().and_then(|e| e.last_damage_by), c.ext.as_ref().and_then(|e| e.last_hurt_by.map(|h| h.0)));
    assert_eq!(left(&m.list[0]), (0, 0, None, None), "走了的那个");
    let other = Some(ai::EntityRef::Human(PLAYER - 1));
    assert_eq!(left(&m.list[1]), (PLAYER - 1, PLAYER - 1, other, other), "还在的那个");
}

/// 离原点两千万格找出来的路和原点附近的一样：f32 在那里分不清相邻的两格。
#[test]
fn finds_the_same_path_far_from_the_origin() {
    let v = Flat::default();
    let find = |x: i32, to: IVec3| {
        let from = IVec3::new(x, 64, 0);
        let to = [from + to];
        let s = path::Search { tall: 2, from, to: &to, reach: 0, length: 12.0, nodes: 400, doors: false };
        let (nodes, _, reached) = path::Finder::default().search(&Land(&v), &s);
        (nodes.into_iter().map(|p| p - from).collect::<Vec<_>>(), reached)
    };
    for to in [IVec3::new(5, 0, 0), IVec3::new(7, 0, 3), IVec3::new(-6, 0, 4), IVec3::new(11, 0, 0)] {
        let near = find(1, to);
        assert!(near.1, "前提：原点附近走得到 {to}");
        assert_eq!(find(20_000_001, to), near, "去 {to}");
    }
}

// enchantment-loot / 抢夺、火焰附加烤熟掉落（没有附魔时不变）
/// 牛、猪、羊、鸡各掷 200 次，着火的、没着火的，掉的东西合成一个数，和加抢夺之前（`43c50c59d`）的一样。
#[test]
fn plain_animal_drops_stay_the_same() {
    // FNV-1a
    let mut sum = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |b: &[u8]| b.iter().for_each(|x| sum = (sum ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3));
    let mut piles = 0;
    for kind in [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken] {
        for fire in [0, 100] {
            let mut m = empty();
            m.spawn(kind, at(0.5, 0.5), false, false);
            m.list[0].fire = fire;
            let dead = m.list[0].clone();
            assert_eq!(dead.on_fire(), fire > 0, "前提：着没着火");
            for _ in 0..200 {
                m.out.events.clear();
                let nobody = m.killer(0, Cause::Generic);
                m.builtin_loot(&dead, &nobody);
                for e in &m.out.events {
                    let Event::Throw { stack, .. } = e else { continue };
                    add(stack.name().as_bytes());
                    add(&[stack.count]);
                    piles += 1;
                }
                add(&[0xFF]);
            }
        }
    }
    assert_eq!((piles, sum), (2504, 7_131_881_942_206_152_849), "掉了几堆、掉落");
}
