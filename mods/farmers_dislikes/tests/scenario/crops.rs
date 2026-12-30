//! 能力 farmers-dislikes（`specs/farmers-dislikes/spec.md`）的「种地」：骨粉、杂草、熟肥、收成、镰刀。

use crate::stage::*;
use game::{Action, PlayerAct};
use glam::IVec3;
use sim::place::Edits;
use world::blocks::reg;

const CROP: IVec3 = IVec3::new(2, 64, 0);

fn soil() -> world::BlockId {
    state("farmland", &[("moisture", "7")])
}

fn age(f: &Farm, p: IVec3) -> u32 {
    reg().get(f.block(p), "age").and_then(|a| a.parse().ok()).unwrap_or_else(|| panic!("{p} 没有庄稼"))
}

/// 以 `CROP` 为中间的 n×n 格。
fn cells(n: i32) -> impl Iterator<Item = IVec3> {
    let r = n / 2;
    (-r..=r).flat_map(move |x| (-r..=r).map(move |z| CROP + IVec3::new(x, 0, z)))
}

/// 镰刀是 `SwordItem`：打一下掉 1 点，挖一块掉 2 点；别的（牧羊杖是普通的 `Item`）都不掉。
#[test]
fn wear_of_the_sickles() {
    hooks();
    let all = modtest::wearing("farmers_dislikes");
    assert_eq!(all, ["copper_sickle", "diamond_sickle", "golden_sickle", "iron_sickle", "stone_sickle", "wooden_sickle"].map(|n| (n, 1, 2)));
}

// farmers-dislikes / 种地 / 骨粉催不到头
#[test]
fn bone_meal_stops_short() {
    let mut f = Farm::new();
    f.set(CROP - IVec3::Y, soil());
    f.set(CROP, state("wheat", &[("age", "6")]));
    assert_eq!(f.use_on(CROP, stack("bone_meal", 4), false), stack("bone_meal", 4));
    f.tick();
    assert_eq!(age(&f, CROP), 6);
    // 没到头的照样催，最多到 6
    f.set(CROP, state("wheat", &[("age", "3")]));
    assert_eq!(f.use_on(CROP, stack("bone_meal", 4), false), stack("bone_meal", 3));
    f.tick();
    assert!((5..=6).contains(&age(&f, CROP)), "{}", age(&f, CROP));
}

// farmers-dislikes / 种地 / 耕地长杂草
#[test]
fn weeds_grow() {
    let grown = |crop: world::BlockId| {
        let mut f = Farm::new();
        let p = CROP - IVec3::Y;
        (0..5000).any(|_| {
            f.set(p, soil());
            f.set(CROP, crop);
            let sight = game::access::Sight(&f.w);
            let mut e = Edits::new(&sight, &mut f.g.lv);
            e.random_tick(p, soil());
            e.flush();
            let l = e.finish();
            drop(e);
            f.w.over.extend(l);
            [own("short_weeds"), own("fern_weeds")].iter().any(|n| reg().block(f.block(CROP)).name == n)
        })
    };
    assert!(grown(world::AIR), "空的耕地");
    assert!(grown(state("wheat", &[("age", "3")])), "庄稼没长到六成");
    assert!(!grown(state("wheat", &[("age", "6")])), "长高了的庄稼压得住草");
}

// farmers-dislikes / 种地 / 熟肥
#[test]
fn mature_compost() {
    let mut f = Farm::new();
    let bin = IVec3::new(-2, 64, 0);
    f.set(bin, state("composter", &[("level", "8")]));
    f.use_on(bin, None, false);
    f.tick();
    let n = own("mature_compost");
    assert_eq!((f.dropped(&n) + f.has(&n), f.dropped("bone_meal")), (1, 0));

    for p in cells(3) {
        f.set(p - IVec3::Y, soil());
        f.set(p, base("wheat"));
    }
    assert_eq!(f.use_on(CROP, stack(&n, 2), false), stack(&n, 1));
    f.tick();
    for p in cells(3) {
        assert!(age(&f, p) >= 2, "{p} 没长");
    }
}

/// 挖 540 株熟小麦，多出来几份。
fn extra(compost: bool) -> u32 {
    let mut f = Farm::new();
    let mut wheat = 0;
    for _ in 0..60 {
        for p in cells(3) {
            f.set(p - IVec3::Y, soil());
            f.set(p, base("wheat"));
        }
        if compost {
            f.use_on(CROP, stack(&own("mature_compost"), 1), false);
            f.tick();
        }
        f.hold(None, false);
        for p in cells(3) {
            f.set(p, state("wheat", &[("age", "7")]));
            f.g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: p, direction: IVec3::Y }, &mut f.w);
            assert_eq!(f.block(p), world::AIR, "庄稼一下就掉");
            f.tick();
        }
        wheat += f.dropped("wheat") + f.has("wheat");
        f.g.drops.list.clear();
        f.g.inv = Default::default();
    }
    wheat - 540
}

// farmers-dislikes / 种地 / 熟肥（收成多给的机会：平常 6%，施过熟肥 18%）
#[test]
fn richer_harvest() {
    let (plain, rich) = (extra(false), extra(true));
    // 540 次：平常 32.4 ± 5.5，施过肥 97.2 ± 8.9，各放 4 个标准差
    assert!((11..=54).contains(&plain), "平常多了 {plain}");
    assert!((62..=132).contains(&rich), "施过肥多了 {rich}");
}

// farmers-dislikes / 种地 / 镰刀割一片
#[test]
fn sickle_reaps() {
    let mut f = Farm::new();
    let ripe = state("wheat", &[("age", "7")]);
    for p in cells(5) {
        f.set(p - IVec3::Y, soil());
        f.set(p, ripe);
    }
    let left = f.use_on(CROP, stack(&own("iron_sickle"), 1), false).expect("镰刀还在");
    f.tick();
    assert!(cells(3).all(|p| f.block(p) == world::AIR));
    assert_eq!(cells(5).filter(|p| f.block(*p) == ripe).count(), 16);
    assert_eq!(left.damage, 9);
    assert!(f.has("wheat") >= 9 && f.has("wheat_seeds") > 0);
    assert_eq!(f.dropped("wheat"), 0, "直接进背包");
}

// mod-events / 吃完喝完的事件 / 换掉剩下的
#[test]
fn milk_in_three_servings() {
    let mut f = Farm::new();
    f.hold(stack("milk_bucket", 1), false);
    for left in [own("partial_milk_bucket_2"), own("partial_milk_bucket_1"), "bucket".to_owned()] {
        f.g.act(Action::UseItem, &mut f.w);
        f.run(40);
        assert_eq!(f.g.inv.items[f.g.inv.selected], stack(&left, 1));
    }
}
