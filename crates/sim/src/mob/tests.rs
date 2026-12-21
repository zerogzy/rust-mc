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

fn env(pos: DVec3) -> Env {
    Env { pos, eye: pos + DVec3::Y * 1.62, bbox: Aabb::at_feet(pos, 0.6, 1.8), seen: true, prey: true, sneaking: false, held: None, off: None, worn: [None; 4], staff: false, day: 6000.0, radius: 8, rain: false }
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
    assert_eq!(m.list.len(), 23);
    let moved = m.list.iter().zip(&from).filter(|(a, b)| a.pos.distance(**b) > 1.0).count();
    assert!(moved >= 14, "只有 {moved} 只动过");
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
    // 头一口认人，吃饱了再喂才求偶
    for i in [0, 1, 0, 1] {
        assert_eq!(m.interact(i, Some("wheat"), &e, &none), Used::Spend);
    }
    assert!(m.list[0].trusted() && m.list[0].care.food == 10);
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
    m.hurt(0, 1.0, PLAYER, None, 0.4);
    for _ in 0..200 {
        m.tick(&v, &far);
    }
    assert!(m.get(1).is_none_or(|s| s.health < 7.0));
}

#[test]
fn fights_back_and_drops() {
    let (v, mut m) = (Flat::default(), empty());
    let e = env(at(0.5, 0.5));
    m.spawn(Kind::Boar, at(3.5, 0.5), false, false);
    m.tick(&v, &e);
    m.hurt(0, 2.0, PLAYER, Some(e.pos), 0.4);
    let mut hits = 0;
    for _ in 0..200 {
        m.tick(&v, &e);
        hits += std::mem::take(&mut m.out.hits).len();
    }
    assert!(hits >= 3, "只咬了 {hits} 下");
    m.out.events.clear();
    m.hurt(0, 99.0, PLAYER, Some(e.pos), 0.4);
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
        m.spawn(kind::ALL[i % 23], at((i % 40) as f64 * 5.0 - 100.0, (i / 40) as f64 * 8.0 - 100.0), false, false);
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
    assert!(m.tie(post) && !m.tie(post));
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
    for _ in 0..400 {
        m.tick(&v, &e);
    }
    assert!(m.hives.is_empty() && m.out.hits.len() == 3, "蜇了 {}", m.out.hits.len());
    for _ in 0..1400 {
        m.tick(&v, &e);
    }
    assert!(m.list.is_empty(), "还剩 {}", m.list.len());
}

/// 走 n 刻，动物改的方块写回去。
fn run(v: &mut Flat, m: &mut Mobs, e: &Env, n: u32) {
    for _ in 0..n {
        m.tick(v, e);
        for (p, id) in std::mem::take(&mut m.out.blocks) {
            v.0.insert(p.into(), id);
        }
    }
}

fn count(v: &Flat, name: &str) -> usize {
    v.0.values().filter(|id| reg().block(**id).name == name).count()
}

#[test]
fn wild_ones_run_and_kept_ones_eat() {
    let (mut v, mut m) = (Flat::default(), empty());
    // 野牛躲人；蹲着拿小麦就不躲
    m.spawn(Kind::Cow, at(4.5, 0.5), false, false);
    let mut e = env(at(0.5, 0.5));
    run(&mut v, &mut m, &e, 100);
    assert!(m.list[0].pos.distance(e.pos) > 10.0, "{}", m.list[0].pos);
    m.list[0].pos = at(3.5, 0.5);
    m.list[0].stop();
    (e.sneaking, e.held) = (true, Some("wheat"));
    run(&mut v, &mut m, &e, 100);
    assert!(m.list[0].pos.distance(e.pos) < 5.0);
    assert_eq!(m.interact(0, Some("wheat"), &e, &none), Used::Spend);
    assert!(m.list[0].kept());
    // 饿：6000 刻掉 2 点，地上一坨粪便
    (e.held, e.sneaking) = (None, false);
    run(&mut v, &mut m, &e, 6010);
    assert_eq!(m.list[0].care.food, 8);
    let dung = count(&v, "dung_block") + m.out.events.iter().filter(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "dung_block")).count();
    assert_eq!(dung, 1);
    // 槽里有小麦：自己走过去吃一层
    let r = reg();
    let trough = r.with(r.with(r.default_of("trough").unwrap(), "feed_type", "hay"), "level", "2");
    let p = m.list[0].pos.floor().as_ivec3() + IVec3::new(4, 0, 0);
    v.0.insert(p, trough);
    run(&mut v, &mut m, &e, 500);
    assert_eq!((m.list[0].care.food, r.get(v.block(p), "level")), (10, Some("1")));
    v.0.remove(&p);
    // 一直不喂会饿死
    run(&mut v, &mut m, &e, 6000 * 5);
    let thin = m.list.first().is_none_or(|m| m.care.food < 10);
    assert!(thin);
}

#[test]
fn milking() {
    let (mut v, mut m) = (Flat::default(), empty());
    let mut e = env(at(0.5, 0.5));
    m.spawn(Kind::Cow, at(2.5, 0.5), false, false);
    run(&mut v, &mut m, &e, 1);
    // 野的：顶人
    assert_eq!(m.interact(0, None, &e, &none), Used::Done);
    let mut hits = 0;
    for _ in 0..100 {
        run(&mut v, &mut m, &e, 1);
        hits += std::mem::take(&mut m.out.hits).len();
    }
    assert!((2..=5).contains(&hits), "顶了 {hits} 下");
    assert_eq!(m.interact(0, Some("wheat"), &e, &none), Used::Spend);
    run(&mut v, &mut m, &e, 20);
    e.sneaking = true;
    assert_eq!(m.interact(0, Some("bucket"), &e, &none), Used::Spend);
    assert_eq!(m.pails.len(), 1);
    e.sneaking = false;
    let mut got = 0;
    for _ in 0..3 {
        m.list[0].pos = m.pails[0].pos;
        assert_eq!(m.interact(0, None, &e, &none), Used::Done);
        if m.pails[0].spilt > 0 {
            m.pails[0] = farm::Pail::new(m.pails[0].pos, got + 1);
        }
        got += 1;
        assert_eq!(m.pails[0].milk, got);
    }
    assert_eq!((m.list[0].milk_left(), m.list[0].care.milk), (0, 24000));
    assert_eq!(m.use_pail(0, "glass_bottle", false), Used::Trade("milk_bottle"));
    assert_eq!(m.use_pail(0, "", true), Used::Give("partial_milk_bucket_2"));
}

#[test]
fn hens_lay_and_pests_steal() {
    let (mut v, mut m) = (Flat::default(), empty());
    let r = reg();
    let mut e = env(at(30.5, 0.5));
    m.add_hen(at(0.5, 0.5), false, 5, 4.0);
    m.list[0].care.egg = 190;
    v.0.insert(IVec3::new(4, 64, 1), r.default_of("hay_block").unwrap());
    run(&mut v, &mut m, &e, 250);
    assert_eq!(r.block(v.block(IVec3::new(4, 65, 1))).name, "laid_chicken_egg");
    // 狐狸来踩蛋
    m.list.clear();
    let fox = m.spawn(Kind::Fox, at(1.5, 6.5), false, false);
    (m.list[0].full, e.day) = (9000, 15000.0);
    run(&mut v, &mut m, &e, 300);
    assert!(m.out.crush.contains(&IVec3::new(4, 65, 1)));
    assert!(m.get(fox).is_some());
    // 麻雀啄麦子，稻草人赶走它
    (m.list, v.0, e.day) = (Vec::new(), HashMap::new(), 6000.0);
    let ripe = r.with(r.default_of("wheat").unwrap(), "age", "7");
    for x in 0..3 {
        v.0.insert(IVec3::new(x, 63, 0), r.default_of("farmland").unwrap());
        v.0.insert(IVec3::new(x, 64, 0), ripe);
    }
    let bird = m.spawn(Kind::Sparrow, at(8.5, 3.5), false, false);
    run(&mut v, &mut m, &e, 1500);
    assert!((0..3).any(|x| v.block(IVec3::new(x, 64, 0)) != ripe), "没啄，在 {}", m.get(bird).unwrap().pos);
    let from = m.get(bird).unwrap().pos;
    m.spawn(Kind::Scarecrow, at(from.x, from.z + 2.0), false, false);
    run(&mut v, &mut m, &e, 600);
    let far = m.get(bird).unwrap().pos.distance(from);
    assert!(far > 50.0, "只躲了 {far}");
    let i = m.list.iter().position(|m| m.kind == Kind::Scarecrow).unwrap();
    m.hurt(i, 1.0, PLAYER, None, 0.4);
    run(&mut v, &mut m, &e, 2);
    assert!(m.list.len() == 2);
    m.hurt(i, 1.0, PLAYER, None, 0.4);
    run(&mut v, &mut m, &e, 1);
    assert!(m.list.len() == 1);
    // 老鼠翻箱子，猫抓老鼠
    (m.list, v.0) = (Vec::new(), HashMap::new());
    let chest = IVec3::new(0, 64, 0);
    v.0.insert(chest, r.default_of("chest").unwrap());
    m.stores.push(chest);
    m.spawn(Kind::Rat, at(5.5, 3.5), false, false);
    run(&mut v, &mut m, &e, 900);
    assert!(m.out.pilfer == [chest], "{:?}", m.list[0].pos);
    let opens = m.out.events.iter().filter(|e| matches!(e, Event::Lid { .. })).count();
    assert_eq!(opens, 2);
    let at_ = m.list[0].pos;
    let cat = m.spawn(Kind::Cat, at_ + DVec3::X * 4.0, false, false);
    m.list[1].set(flag::TAME | flag::KEEP, true);
    (m.list[1].full, e.seen, e.prey) = (0, false, false);
    run(&mut v, &mut m, &e, 900);
    assert!(m.list.len() == 1 && m.get(cat).is_some(), "{:?}", m.list.iter().map(|m| (m.kind, m.pos, m.full, m.target)).collect::<Vec<_>>());
}

#[test]
fn herding() {
    let (mut v, mut m) = (Flat::default(), empty());
    let mut e = env(at(0.5, 0.5));
    for i in 0..6 {
        m.spawn(Kind::Sheep, at(6.5 + (i % 3) as f64 * 8.0, (i / 3) as f64 * 14.0 - 6.5), false, false);
        m.list[i].trust();
    }
    let spread = |m: &Mobs| {
        let p: Vec<DVec3> = m.list.iter().filter(|m| m.kind == Kind::Sheep).map(|m| m.pos).collect();
        let c = p.iter().sum::<DVec3>() / p.len() as f64;
        p.iter().map(|p| p.distance(c)).fold(0.0, f64::max)
    };
    let before = spread(&m);
    m.spawn(Kind::Wolf, at(1.5, 1.5), false, false);
    m.list[6].set(flag::TAME | flag::KEEP, true);
    m.list[6].full = 9000;
    m.toggle_herding(&e);
    let mut best = before;
    for _ in 0..1300 {
        run(&mut v, &mut m, &e, 1);
        best = best.min(spread(&m));
    }
    assert!(best < before * 0.6, "{before} → {best}");
    run(&mut v, &mut m, &e, 400);
    assert!(!m.list[6].has(flag::HERD));
    // 夜里来狼：跑够多个晚上总有一次
    let mut came = false;
    for _ in 0..40 {
        e.day = 6000.0;
        run(&mut v, &mut m, &e, 1);
        for i in 0..6 {
            m.list[i].pos = at(6.5 + i as f64, 3.5);
        }
        e.day = 15000.0;
        run(&mut v, &mut m, &e, 81);
        came |= m.list.iter().any(|m| m.kind == Kind::Wolf && !m.has(flag::TAME));
    }
    assert!(came, "{:?}", m.list.iter().map(|m| (m.kind, m.pos, m.trusted())).collect::<Vec<_>>());
}
