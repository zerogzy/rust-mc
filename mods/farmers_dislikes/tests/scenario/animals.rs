//! 能力 farmers-dislikes（`specs/farmers-dislikes/spec.md`）里动物那几条：养熟和挨饿、挤奶、下蛋和鸡笼、夜里来偷的、老鼠麻雀稻草人。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use crate::stage::*;
use farmers_dislikes::animals::{self, Pail};
use game::{Action, Show, Someone};
use glam::{DVec3, IVec3};
use sim::commands::Me;
use sim::mob::{Kind, PLAYER, flag};
use sim::player::GameMode;
use world::blocks::reg;

fn name_at(f: &Farm, p: IVec3) -> &'static str {
    reg().block(f.block(p)).name
}

fn pail(f: &mut Farm) -> (u32, Pail) {
    let l = f.all(kind("milk_pail"));
    assert_eq!(l.len(), 1, "应有一只桶");
    (l[0].id, animals::pail_of(l[0]))
}

// farmers-dislikes / 装上才有 / 默认不装
#[test]
fn off_by_default() {
    assert!(modlist::optional("farmers_dislikes"));
    assert!(modlist::selected(None).unwrap().iter().all(|m| m.id != "farmers_dislikes"));
}

// farmers-dislikes / 装上才有 / 名字和数值
#[test]
fn names_and_numbers() {
    let s = kind("scarecrow").spec();
    assert_eq!((s.size.map(|v| (v * 100.0).round()), s.hp), ([80.0, 235.0], 20.0));
    assert!(kind("rat").spec().hp > 0.0 && kind("sparrow").spec().hp > 0.0);
    for n in ["rat_spawn_egg", "sparrow_spawn_egg", "water_bottle"] {
        assert!(reg().item(&own(n)).is_some(), "{n}");
    }
    for (n, wear) in [("wooden", 59), ("stone", 131), ("copper", 190), ("iron", 250), ("golden", 32), ("diamond", 1561)] {
        let s = stack(&own(&format!("{n}_sickle")), 1).unwrap();
        assert_eq!(s.durability(), wear, "{n}");
    }
}

// farmers-dislikes / 养熟和挨饿 / 野的躲人，喂过就不躲
#[test]
fn wild_ones_run() {
    let mut f = Farm::new();
    let cow = f.spawn(Kind::Cow, at(4.5, 0.5));
    f.run(100);
    let far = f.mob(cow).pos.distance(f.g.player.pos);
    assert!(far > 10.0, "只躲到 {far}");
    f.mob(cow).pos = at(3.5, 0.5);
    f.mob(cow).stop();
    f.hold(stack("wheat", 2), true);
    for _ in 0..100 {
        f.g.player.crouching = true;
        f.tick();
    }
    let near = f.mob(cow).pos.distance(f.g.player.pos);
    assert!(near < 5.0, "跑到 {near}");
    assert!(!animals::kept(f.mob(cow)));
    assert_eq!(f.click(cow, stack("wheat", 2), true), stack("wheat", 1));
    assert!(animals::kept(f.mob(cow)));
}

// farmers-dislikes / 养熟和挨饿 / 饿了、拉了、自己去吃
#[test]
fn kept_ones_eat() {
    let mut f = Farm::new();
    f.g.player.pos = at(20.5, 0.5);
    let cow = f.kept(Kind::Cow, FEET);
    f.run(6010);
    assert_eq!(f.care(cow).food, 8);
    let dung = own("dung_block");
    let there = f.w.over.values().filter(|id| reg().block(**id).name == dung).count() as u32;
    assert_eq!(there + f.dropped(&dung), 1, "一坨粪便");
    let p = f.mob(cow).pos.floor().as_ivec3() + IVec3::new(4, 0, 0);
    f.set(p, state(&own("trough"), &[("feed_type", "hay"), ("level", "2")]));
    f.run(500);
    assert_eq!((f.care(cow).food, reg().get(f.block(p), "level")), (10, Some("1")));
    // 一直不喂会瘦、会饿死
    f.set(p, world::AIR);
    f.run(6000 * 5);
    assert!(!f.alive(cow) || f.care(cow).food < 10);
    // 人跟着它：离人 128 格外的冻住，不会再饿
    for _ in 0..12 {
        if f.alive(cow) {
            f.g.player.pos = f.mob(cow).pos + DVec3::X * 20.0;
        }
        f.run(6000);
    }
    assert!(!f.alive(cow), "应饿死了，{:?}", f.care(cow));
}

// farmers-dislikes / 挤奶 / 野牛顶人
#[test]
fn wild_cow_charges() {
    let mut f = Farm::new();
    let cow = f.spawn(Kind::Cow, at(2.5, 0.5));
    f.tick();
    f.click(cow, None, false);
    let mut hits = 0;
    for _ in 0..100 {
        f.tick();
        // 每刻开头血都补满
        hits += (f.g.player.vitals.health < 20.0) as u32;
        (f.g.player.pos, f.g.player.delta) = (FEET, DVec3::ZERO);
    }
    assert!((2..=5).contains(&hits), "顶了 {hits} 下");
}

/// 一头养熟的牛，肚子下面放了桶，挤一轮；中途踢翻了是 None。
fn milked() -> Option<(Farm, u32, u32)> {
    thread_local!(static SEED: std::cell::Cell<u64> = const { std::cell::Cell::new(1) });
    let seed = SEED.with(|s| s.replace(s.get() + 1));
    let mut f = Farm::new();
    f.g.mobs = sim::mob::Mobs::new(seed);
    f.g.mobs.set_hooks(hooks());
    let cow = f.kept(Kind::Cow, at(2.5, 0.5));
    f.run(20);
    assert_eq!(f.click(cow, stack("bucket", 1), true), None, "桶放下去了");
    for n in 1..=3 {
        let (id, _) = pail(&mut f);
        let under = f.mob(id).pos;
        f.mob(cow).pos = under;
        f.click(cow, None, false);
        let (_, p) = pail(&mut f);
        if p.spilt > 0 {
            return None;
        }
        assert_eq!(p.milk, n);
    }
    let id = pail(&mut f).0;
    Some((f, cow, id))
}

// farmers-dislikes / 挤奶 / 一轮三份
#[test]
fn three_servings() {
    // 每份 15% 的机会踢翻：换个种子再来
    let (mut f, cow, id) = (0..20).find_map(|_| milked()).expect("20 轮里总有一轮没踢翻");
    assert_eq!((animals::milk_left(f.mob(cow)), f.care(cow).milk), (0, 24000));
    f.click(cow, None, false);
    assert_eq!(pail(&mut f).1.milk, 3, "挤不出了");
    // 挪开牛，免得点着它
    f.mob(cow).pos = at(20.5, 0.5);
    assert_eq!(f.click(id, stack("glass_bottle", 1), false), stack(&own("milk_bottle"), 1));
    assert_eq!(pail(&mut f).1.milk, 2);
    // 桶里有地方了、牛也不饿，还是要等到下一轮
    let by_pail = f.mob(id).pos;
    let away = std::mem::replace(&mut f.mob(cow).pos, by_pail);
    f.care(cow).food = animals::FULL;
    f.click(cow, None, false);
    assert_eq!(pail(&mut f).1.milk, 2, "24000 刻以后才有下一轮");
    f.mob(cow).pos = away;
    f.hit(id);
    f.run(2);
    assert!(f.all(kind("milk_pail")).is_empty());
    assert_eq!(f.dropped(&own("partial_milk_bucket_2")) + f.has(&own("partial_milk_bucket_2")), 1);
}

// farmers-dislikes / 挤奶（需求正文：空手潜行拿走，带着剩下的奶）
#[test]
fn take_the_pail() {
    let (mut f, cow, id) = (0..20).find_map(|_| milked()).expect("20 轮里总有一轮没踢翻");
    f.mob(cow).pos = at(20.5, 0.5);
    f.click(id, stack("glass_bottle", 1), false);
    f.click(id, None, true);
    f.run(2);
    assert_eq!(f.has(&own("partial_milk_bucket_2")), 1);
    assert!(f.all(kind("milk_pail")).is_empty());
}

// farmers-dislikes / 下蛋和鸡笼 / 找窝下蛋
#[test]
fn hen_finds_a_nest() {
    let mut f = Farm::new();
    f.g.player.pos = at(30.5, 0.5);
    let hen = f.kept(Kind::Chicken, FEET);
    f.care(hen).egg = 190;
    f.set(IVec3::new(4, 64, 1), base("hay_block"));
    f.run(250);
    let m = f.mob(hen);
    let (pos, egg) = (m.pos, animals::care(m).egg);
    assert_eq!(name_at(&f, IVec3::new(4, 65, 1)), own("laid_chicken_egg"), "鸡在 {pos}，还差 {egg} 刻，{:?}", f.w.over);
}

// farmers-dislikes / 下蛋和鸡笼 / 摆蛋、在干草块上孵
#[test]
fn eggs_hatch_on_hay() {
    let mut f = Farm::new();
    let hay = IVec3::new(2, 64, 0);
    f.set(hay, base("hay_block"));
    let mut held = stack("egg", 5);
    for n in 1..=4 {
        held = f.use_on(hay, held, true);
        f.tick();
        assert_eq!(reg().get(f.block(hay + IVec3::Y), "eggs"), Some(&*n.to_string()));
    }
    assert_eq!(held, stack("egg", 1));
    // 摆不下就照平常的鸡蛋，扔出去了（原件 `EggItemMixin` 这时直接 return）
    f.use_on(hay, held, true);
    f.run(20);
    assert_eq!(reg().get(f.block(hay + IVec3::Y), "eggs"), Some("4"), "同一格最多四个");
    assert_eq!(f.has("egg"), 0);
    f.hold(None, false);
    for _ in 0..3 {
        assert_eq!(name_at(&f, hay + IVec3::Y), own("laid_chicken_egg"));
        f.g.lv.time += 23990;
        f.run(20);
    }
    let chicks = f.all(Kind::Chicken);
    assert_eq!(chicks.len(), 4);
    assert!(chicks.iter().all(|m| m.baby() && animals::trusted(m)));
}

// farmers-dislikes / 下蛋和鸡笼 / 鸡笼自动下蛋
// farmers-dislikes / 下蛋和鸡笼 / 拆笼子放出鸡
#[test]
fn caged_hen_lays() {
    let mut f = Farm::new();
    let hen = f.kept(Kind::Chicken, at(1.5, 0.5));
    let held = f.click(hen, stack(&own("chicken_cage"), 1), false);
    f.run(2);
    assert!(!f.alive(hen), "装进去了");
    let full = f.g.inv.items.iter().flatten().cloned().find(|s| s.name() == own("chicken_cage")).expect("拿到装着鸡的笼子");
    assert!(held.is_none_or(|s| s.tag != 0) && full.tag != 0);
    f.g.inv = Default::default();
    let (floor, p) = (IVec3::new(2, 64, 0), IVec3::new(2, 65, 0));
    f.command("/setblock 2 64 0 hopper");
    f.use_on(floor, Some(full), true);
    f.tick();
    assert!(reg().is(f.block(p), "occupied", "true"), "{}", name_at(&f, p));
    f.hold(None, false);
    f.g.lv.entities.get_mut(&p).expect("笼子有方块实体").items[0] = stack("wheat_seeds", 64);
    f.run(40000);
    let seeds = f.items(p)[0].clone().map_or(0, |s| s.count);
    assert!(seeds < 64, "没吃");
    assert!(!f.items(floor).is_empty(), "前提：漏斗有方块实体");
    let below: Vec<_> = f.items(floor).into_iter().flatten().map(|s| s.name()).collect();
    assert!(below.contains(&"egg"), "漏斗里：{below:?}");
    f.command("/setblock 2 65 0 air");
    f.run(2);
    let out: Vec<u32> = f.all(Kind::Chicken).iter().map(|m| m.id).collect();
    assert_eq!(out.len(), 1);
    assert!(animals::trusted(f.mob(out[0])) && f.care(out[0]).food > 0);
}

// farmers-dislikes / 下蛋和鸡笼 / 扔蛋不出小鸡
#[test]
fn thrown_eggs_do_not_hatch() {
    let mut f = Farm::new();
    for _ in 0..400 {
        assert!(f.g.mobs.throw_egg("egg", FEET + DVec3::new(3.0, 1.0, 0.0), DVec3::X));
    }
    f.run(60);
    assert!(f.g.mobs.shots.is_empty(), "前提：都落地了");
    assert!(f.all(Kind::Chicken).is_empty());
}

fn dog(f: &mut Farm, owner: [i32; 4], pos: DVec3) -> u32 {
    let id = f.spawn(Kind::Wolf, pos);
    let m = f.mob(id);
    m.set(flag::TAME | flag::KEEP, true);
    (m.owner, m.full) = (Some(owner), 9000);
    m.health = m.max_hp();
    id
}

fn blow(f: &mut Farm) {
    f.hold(stack(&own("shepherd_staff"), 1), false);
    f.g.act(Action::UseItem, &mut f.w);
    f.tick();
    f.hold(None, false);
    f.tick();
}

// farmers-dislikes / 夜里来偷的 / 牧羊犬
#[test]
fn herding() {
    let mut f = Farm::new();
    f.g.set_me(Me::new("甲", 1));
    for i in 0..6 {
        f.kept(Kind::Sheep, at(6.5 + (i % 3) as f64 * 8.0, (i / 3) as f64 * 14.0 - 6.5));
    }
    let spread = |f: &Farm| {
        let p: Vec<DVec3> = f.all(Kind::Sheep).iter().map(|m| m.pos).collect();
        let c = p.iter().sum::<DVec3>() / p.len() as f64;
        p.iter().map(|p| p.distance(c)).fold(0.0, f64::max)
    };
    let before = spread(&f);
    // 刚打开的世界里头一刻以前吹的不算
    f.tick();
    let me = f.g.cmd.me.uuid;
    let id = dog(&mut f, me, at(1.5, 1.5));
    blow(&mut f);
    assert!(f.care(id).herding, "狗去牧羊了");
    let mut best = before;
    for _ in 0..1300 {
        f.tick();
        best = best.min(spread(&f));
    }
    assert!(best < before * 0.6, "{before} → {best}");
    f.run(400);
    assert!(!f.care(id).herding, "干完回来了");
    // 再点一次停下
    blow(&mut f);
    assert!(f.care(id).herding);
    f.run(20);
    blow(&mut f);
    assert!(!f.care(id).herding);
}

// farmers-dislikes / 夜里来偷的（需求正文：附近自己的狗）
#[test]
fn staff_calls_own_dogs_only() {
    let mut f = Farm::new();
    f.g.set_me(Me::new("甲", 1));
    let yi = Me::new("乙", 2);
    let his = yi.uuid;
    let mut s = Someone::new(yi, GameMode::Survival);
    s.player = sim::player::Player::new(at(2.5, 0.5), GameMode::Survival);
    s.spawned = true;
    assert_ne!(f.g.join(s), PLAYER);
    // 刚打开的世界里头一刻以前吹的不算
    f.tick();
    let me = f.g.cmd.me.uuid;
    let dogs = [dog(&mut f, me, at(0.5, 1.5)), dog(&mut f, his, at(0.5, -0.5))];
    for x in [6.5, 8.5] {
        f.spawn(Kind::Sheep, at(x, 0.5));
    }
    blow(&mut f);
    assert_eq!(dogs.map(|d| f.care(d).herding), [true, false], "甲只叫得动自己的狗");
}

// farmers-dislikes / 夜里来偷的 / 狼来了
#[test]
fn wolves_come_at_night() {
    let mut f = Farm::new();
    (f.w.grass, f.w.hot) = (true, true);
    assert!(sim::mob::kind::builtin_locals(sim::mob::types::Band::of(&game::access::EditWorld::climate(&f.w, 0, 0), 64)).iter().all(|l| l.0 != Kind::Wolf), "前提：这里不会自然生成狼");
    let flock: Vec<u32> = (0..6).map(|i| f.kept(Kind::Sheep, at(6.5 + i as f64, 3.5))).collect();
    let mut came = false;
    for _ in 0..40 {
        f.g.time.set(6000.0);
        f.tick();
        for (i, id) in flock.iter().enumerate() {
            let m = f.mob(*id);
            (m.pos, m.health) = (at(6.5 + i as f64, 3.5), m.max_hp());
        }
        f.g.time.set(15000.0);
        f.run(81);
        came |= f.all(Kind::Wolf).iter().any(|m| !m.has(flag::TAME));
        f.g.mobs.list.retain(|m| m.kind != Kind::Wolf);
        if came {
            break;
        }
    }
    assert!(came, "40 个晚上都没来过狼");
}

/// 关不关 `mob_griefing`；玩家站远一点，不吓着它们。
fn pests(griefing: bool) -> Farm {
    let mut f = Farm::new();
    f.g.player.pos = at(30.5, 0.5);
    assert!(f.g.lv.game_rules.on(sim::gamerules::Rule::MOB_GRIEFING), "前提：默认是 true");
    if !griefing {
        assert!(f.g.lv.game_rules.set(sim::gamerules::Rule::MOB_GRIEFING, 0));
    }
    f
}

// farmers-dislikes / 夜里来偷的 / 狐狸踩蛋
// farmers-dislikes / 老鼠、麻雀和稻草人 / 狐狸不踩蛋
#[test]
fn fox_and_eggs() {
    for griefing in [true, false] {
        let mut f = pests(griefing);
        f.g.time.set(15000.0);
        let egg = IVec3::new(4, 65, 1);
        f.set(egg - IVec3::Y, base("hay_block"));
        let laid = state(&own("laid_chicken_egg"), &[("eggs", "4")]);
        f.set(egg, laid);
        let fox = f.spawn(Kind::Fox, at(1.5, 6.5));
        f.mob(fox).full = 9000;
        f.run(300);
        assert!(f.alive(fox));
        assert_eq!(f.block(egg) != laid, griefing, "mob_griefing = {griefing}");
    }
}

const PLOT: [IVec3; 3] = [IVec3::new(0, 64, 0), IVec3::new(1, 64, 0), IVec3::new(2, 64, 0)];

fn plot(f: &mut Farm, crop: &str) -> world::BlockId {
    let ripe = state(crop, &[("age", "7")]);
    for p in PLOT {
        f.set(p - IVec3::Y, state("farmland", &[("moisture", "7")]));
        f.set(p, ripe);
    }
    ripe
}

fn left(f: &Farm, ripe: world::BlockId) -> usize {
    PLOT.iter().filter(|p| f.block(**p) == ripe).count()
}

// farmers-dislikes / 老鼠、麻雀和稻草人 / 麻雀怕稻草人
#[test]
fn sparrow_and_scarecrow() {
    let mut f = pests(true);
    let ripe = plot(&mut f, "wheat");
    let bird = f.spawn(kind("sparrow"), at(8.5, 3.5));
    f.run(1500);
    assert!(left(&f, ripe) < 3, "没啄，在 {}", f.mob(bird).pos);
    let from = f.mob(bird).pos;
    let crow = f.spawn(kind("scarecrow"), at(from.x, from.z + 2.0));
    f.run(600);
    let far = f.mob(bird).pos.distance(from);
    assert!(far > 50.0, "只躲了 {far}");
    // 稻草人不会动，打两下拆掉
    let p = f.mob(crow).pos;
    f.g.player.pos = p + DVec3::X;
    f.hit(crow);
    f.run(2);
    assert!(f.alive(crow) && f.mob(crow).pos.distance(p) < 0.01);
    f.hit(crow);
    f.run(1);
    assert!(!f.alive(crow));
}

// farmers-dislikes / 老鼠、麻雀和稻草人 / 老鼠翻箱子，猫抓老鼠
#[test]
fn rat_robs_and_cat_hunts() {
    let mut f = pests(true);
    let p = IVec3::new(0, 64, 0);
    f.chest(p, "bread", 5);
    let rat = f.spawn(kind("rat"), at(5.5, 3.5));
    f.run(900);
    assert!(f.items(p)[0].clone().is_none_or(|s| s.name() != "bread"), "没翻：{:?}", f.mob(rat).pos);
    let lids: Vec<bool> = f.shows.iter().filter_map(|s| if let Show::Lid { open, .. } = s { Some(*open) } else { None }).collect();
    assert_eq!(lids, [true, false], "箱子开合过一次");
    let near = f.mob(rat).pos + DVec3::X * 4.0;
    let cat = f.spawn(Kind::Cat, near);
    f.mob(cat).set(flag::TAME | flag::KEEP, true);
    f.mob(cat).full = 0;
    // 人离老鼠十格多，吓不着它；离猫又够近，它不会传送过来（离主人 16 格）
    f.g.player.pos = near + DVec3::Z * 9.0;
    f.run(900);
    assert!(!f.alive(rat) && f.alive(cat));
}

// farmers-dislikes / 老鼠、麻雀和稻草人 / 老鼠不翻箱子
#[test]
fn rat_leaves_the_chest() {
    for griefing in [true, false] {
        let mut f = pests(griefing);
        let p = IVec3::new(0, 64, 0);
        f.chest(p, "bread", 5);
        let rat = f.spawn(kind("rat"), at(5.5, 3.5));
        f.run(900);
        assert!(f.alive(rat));
        assert_eq!(f.items(p)[0] != stack("bread", 5), griefing, "mob_griefing = {griefing}");
    }
}

// farmers-dislikes / 老鼠、麻雀和稻草人 / 不吃庄稼
#[test]
fn crops_left_alone() {
    for (who, crop, ticks) in [("sparrow", "wheat", 1500), ("rat", "carrots", 900)] {
        for griefing in [true, false] {
            let mut f = pests(griefing);
            let ripe = plot(&mut f, crop);
            let x = if who == "rat" { 5.5 } else { 8.5 };
            let id = f.spawn(kind(who), at(x, 3.5));
            f.run(ticks);
            assert!(f.alive(id));
            assert_eq!(left(&f, ripe) < 3, griefing, "{who}，mob_griefing = {griefing}");
        }
    }
}

// farmers-dislikes / 老鼠、麻雀和稻草人 / 麻雀白天才冒出来
#[test]
fn sparrows_spawn_by_day() {
    let group = |time: f64| {
        let mut f = Farm::new();
        f.w.grass = true;
        f.g.time.set(time);
        f.tick();
        f.g.mobs.list.clear();
        let env = f.g.mob_env();
        for x in 0..8 {
            f.g.mobs.spawn_group(&game::access::Sight(&f.w), kind("sparrow"), 40 + x * 4, 8, &env);
        }
        f.all(kind("sparrow")).len()
    };
    hooks();
    let l = sim::mob::types::spawns().expect("修改器加了生成项").list(sim::mob::types::Band::Temperate);
    assert!(l.contains(&(kind("sparrow"), 12)), "{l:?}");
    assert!(group(6000.0) > 0);
    assert_eq!(group(15000.0), 0);
}
