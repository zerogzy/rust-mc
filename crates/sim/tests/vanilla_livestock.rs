//! `vanilla-livestock` 能力的场景测试（openspec 变更 vanilla-livestock，`specs/vanilla-livestock/spec.md`）：
//! 没装农夫琐事2、Better Animals Plus 时，动物、庄稼、桶和蛋照原版 26.3。
//!
//! 单独成一个程序：装哪些老模组（`world::old::choose`）一个进程只能定一次，别的测试都是全装着的。每个测试都先经 [`game`]。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir};
use sim::item::{Slot, Stack};
use sim::level::Event;
use sim::mob::kind::builtin_locals;
use sim::mob::{Act, Kind, Used};
use sim::place::{Edits, UP, Use};
use sim::uses::{Did, Hand};
use world::climate::Band;
use world::{AIR, BlockId};

/// 一局：老模组一个都不装，玩家打得着（生存）。
fn game() -> Game {
    world::old::choose(&[]).expect("这个程序里老模组都不装");
    let rules = RulesDir::new();
    let mut g = Game::new(&[], rules.path()).expect("建得出来");
    g.prey = true;
    g
}

fn state(s: &str) -> BlockId {
    world::blocks::reg().parse(s).unwrap_or_else(|| panic!("没有 {s}"))
}

fn name(g: &Game, p: IVec3) -> String {
    world::blocks::reg().full_name(sim::level::View::block(&g.world, p))
}

fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    l.into_iter().for_each(|(p, id)| g.world.set(p.into(), id));
    r
}

/// 拿着 `held` 点 `p` 的顶面；返回做了没有、手里剩下的。
fn click(g: &mut Game, p: IVec3, held: Slot, shift: bool) -> (bool, Slot) {
    let mut held = held;
    let u = Use { pos: p, face: UP, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: 60.0, shift };
    let did = edit(g, |e| {
        let mut h = hand(&mut held, shift);
        match e.use_block(&u, &mut h) {
            Did::Pass => e.use_item_on(&u, &mut h),
            d => d,
        }
    });
    (!matches!(did, Did::Pass), held)
}

fn hand(held: &mut Slot, shift: bool) -> Hand<'_> {
    Hand { held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() }
}

/// 掉出来的东西的名字（方块掉的和生物掉的）。
fn dropped(g: &Game) -> Vec<&'static str> {
    let of = |e: &Event| match e {
        Event::Pop { stack, .. } | Event::Throw { stack, .. } => Some(stack.name()),
        _ => None,
    };
    g.lv.events.iter().chain(&g.mobs.out.events).filter_map(of).collect()
}

fn hints(g: &Game) -> usize {
    g.lv.events.iter().chain(&g.mobs.out.events).filter(|e| matches!(e, Event::Tip { .. } | Event::Note { .. })).count()
}

fn touch(g: &mut Game, i: usize, held: &'static str) -> Used {
    let env = g.env();
    g.mobs.interact(i, Some(held), &env, &|_| AIR)
}

// vanilla-livestock / 只有原版的动物 / 名单里没有模组的动物
#[test]
fn only_vanilla_animals() {
    let _ = game();
    let r = world::blocks::reg();
    for n in ["venison_raw", "trough", "dung_block", "water_bottle", "fried_egg", "milk_bottle", "deer_spawn_egg"] {
        assert!(r.item(n).is_none() && r.find(n).is_none(), "{n} 不该在注册表里");
    }
    for n in ["deer", "turkey", "rat", "scarecrow"] {
        assert!(Kind::named(n).is_none(), "{n} 不该查得到");
    }
    let vanilla = [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken, Kind::Wolf, Kind::Fox, Kind::Cat, Kind::Bee];
    for b in Band::ALL {
        assert!(builtin_locals(b).iter().all(|l| vanilla.contains(&l.0)), "{b:?}：{:?}", builtin_locals(b));
    }
    assert!(builtin_locals(Band::Temperate).iter().any(|l| l.0 == Kind::Cow));
    assert!(builtin_locals(Band::Dry).is_empty(), "沙漠一带原来的都是模组的");
    // 后来补的原版配方和模组的在一份数据里，不能一起没了
    let book = &sim::rules::rules().book;
    for n in ["compass", "clock", "map", "item_frame", "lead", "saddle", "firework_rocket"] {
        assert!(book.iter().any(|x| x.out.name() == n), "{n} 的配方应还在");
    }
    assert!(!book.iter().any(|x| x.out.name() == "leather"), "用熊皮狼皮做皮革的配方应没了");
}

// vanilla-livestock / 农场动物照原版 / 不躲人
#[test]
fn livestock_does_not_flee() {
    let mut g = game();
    for (i, k) in [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken].into_iter().enumerate() {
        g.mobs.spawn(k, DVec3::new(i as f64 * 2.0 - 3.0, 64.0, 5.0), false, false);
    }
    for t in 0..400 {
        g.mob_ticks(1);
        assert!(g.mobs.list.iter().all(|m| m.doing() != Act::Flee), "第 {t} 刻有动物在躲人");
    }
    assert_eq!((g.mobs.list.len(), hints(&g)), (4, 0));
}

// vanilla-livestock / 农场动物照原版 / 空桶挤奶
#[test]
fn bucket_milks_a_wild_cow() {
    let mut g = game();
    g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 2.5), false, false);
    g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 2.5), true, false);
    for _ in 0..3 {
        assert_eq!(touch(&mut g, 0, "bucket"), Used::Trade("milk_bucket"), "挤多少次都行");
    }
    assert_eq!(touch(&mut g, 1, "bucket"), Used::Pass, "小牛挤不出来");
    assert_eq!((g.mobs.list[0].target, hints(&g)), (0, 0), "牛不发火");
    let f = sim::vitals::food("milk_bucket").expect("能喝");
    assert_eq!((f.nutrition, f.left, f.always), (0, Some("bucket"), true));
}

// vanilla-livestock / 农场动物照原版 / 一胎一只
#[test]
fn one_baby_per_litter() {
    for (kind, food) in [(Kind::Pig, "carrot"), (Kind::Cow, "wheat")] {
        let mut g = game();
        for x in [0.5, 1.7] {
            g.mobs.spawn(kind, DVec3::new(x, 64.0, 4.5), false, false);
        }
        for i in 0..2 {
            assert_eq!(touch(&mut g, i, food), Used::Spend, "喂一次就求偶");
            assert!(g.mobs.list[i].love > 0);
        }
        g.mob_ticks(200);
        let young: Vec<i32> = g.mobs.list.iter().filter(|m| m.baby()).map(|m| m.age).collect();
        assert_eq!(young.len(), 1, "{kind:?} 一胎一只");
        assert!((-24000..-23000).contains(&young[0]), "{kind:?} 长大要 24000 刻，还差 {}", young[0]);
        assert!(g.mobs.list.iter().filter(|m| !m.baby()).all(|m| m.age > 5000), "爹妈要歇 6000 刻");
    }
}

// vanilla-livestock / 蛋照原版 / 鸡下蛋
#[test]
fn hens_drop_egg_items() {
    let mut g = game();
    // 圈起来：走出玩家 64 格就不算时间了
    for x in -6..=6 {
        for z in -1..=11 {
            if x == -6 || x == 6 || z == -1 || z == 11 {
                (64..66).for_each(|y| g.world.set(IVec3::new(x, y, z), state("stone")));
            }
        }
    }
    for i in 0..4 {
        g.mobs.spawn(Kind::Chicken, DVec3::new(i as f64 * 2.0 - 3.0, 64.0, 4.0), false, false);
    }
    g.mob_ticks(5990);
    assert!(!dropped(&g).contains(&"egg"), "6000 刻以内不下");
    g.mob_ticks(6020);
    let n = dropped(&g).iter().filter(|n| **n == "egg").count();
    assert!((4..=8).contains(&n), "每只 6000～12000 刻下一个，四只下了 {n} 个");
    assert!(g.mobs.out.blocks.is_empty(), "不往地上摆蛋");
}

// vanilla-livestock / 蛋照原版 / 扔出去孵小鸡
#[test]
fn thrown_eggs_hatch() {
    let mut g = game();
    for _ in 0..400 {
        assert!(g.mobs.throw_egg("egg", DVec3::new(0.5, 66.0, 0.5), DVec3::new(0.3, -1.0, 0.2)));
    }
    g.mob_ticks(20);
    let n = g.mobs.list.len();
    // 400 个蛋平均 50 只多一点
    assert!((25..=90).contains(&n), "孵出来 {n} 只");
    assert!(g.mobs.list.iter().all(|m| m.kind == Kind::Chicken && m.baby()));
    // 潜行对着地面也不摆到地上
    let (did, held) = click(&mut g, IVec3::new(5, 63, 5), Stack::named("egg", 3), true);
    assert_eq!((did, held.map(|s| s.count)), (false, Some(3)));
}

// vanilla-livestock / 庄稼和堆肥照原版 / 骨粉能催熟
#[test]
fn bone_meal_ripens_and_harvest_is_plain() {
    let mut g = game();
    let p = IVec3::new(3, 64, 3);
    g.world.set(p - IVec3::Y, state("farmland[moisture=7]"));
    g.world.set(p, state("wheat[age=6]"));
    assert!(edit(&mut g, |e| e.bone_meal(p, UP)), "倒数第二段还能催");
    assert_eq!(name(&g, p), "wheat[age=7]");
    edit(&mut g, |e| e.dig_quiet(p, None, false));
    assert_eq!(dropped(&g).iter().filter(|n| **n == "wheat").count(), 1);
    assert_eq!(hints(&g), 0, "没有收获的提示");
}

// vanilla-livestock / 庄稼和堆肥照原版 / 耕地不长杂草
#[test]
fn no_weeds() {
    let mut g = game();
    let p = IVec3::new(3, 63, 3);
    g.world.set(p, state("farmland[moisture=7]"));
    g.world.set(p + IVec3::X, state("water"));
    for _ in 0..5000 {
        edit(&mut g, |e| e.random_tick(p, state("farmland[moisture=7]")));
    }
    assert_eq!(name(&g, p + IVec3::Y), "air");
}

// vanilla-livestock / 庄稼和堆肥照原版 / 堆肥桶出骨粉
#[test]
fn composter_gives_bone_meal() {
    let mut g = game();
    let p = IVec3::new(3, 64, 3);
    g.world.set(p, state("composter[level=8]"));
    assert!(click(&mut g, p, None, false).0);
    assert_eq!((dropped(&g), name(&g, p)), (vec!["bone_meal"], "composter".into()));
    // 漏斗从下面抽
    edit(&mut g, |e| e.set(p - IVec3::Y, state("hopper[facing=down]")));
    g.world.set(p, state("composter[level=8]"));
    g.tick(20);
    let got: Vec<&str> = g.lv.entities[&(p - IVec3::Y)].items.iter().flatten().map(|s| s.name()).collect();
    assert_eq!((got, name(&g, p)), (vec!["bone_meal"], "composter".into()));
}

// vanilla-livestock / 庄稼和堆肥照原版 / 桶不摆到地上
#[test]
fn buckets_and_bottles_stay_in_hand() {
    let mut g = game();
    let (did, held) = click(&mut g, IVec3::new(3, 63, 3), Stack::named("bucket", 1), true);
    assert_eq!((did, held.map(|s| s.name())), (false, Some("bucket")));
    let p = IVec3::new(5, 63, 5);
    g.world.set(p, state("water"));
    let mut held = Stack::named("glass_bottle", 1);
    assert!(!edit(&mut g, |e| e.use_bucket(p, IVec3::Y, &mut hand(&mut held, false))), "原版的药水还没有，瓶子留着");
    assert_eq!(held.map(|s| s.name()), Some("glass_bottle"));
}
