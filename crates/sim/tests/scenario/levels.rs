//! 场景测试：几个世界的实体不重号（openspec 变更 level-identity，`specs/levels/spec.md`），生物、投射物、展示框的部分。
//! 掉落物的在 `crates/game/tests/scenario/levels.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。「世界」只建用得着的那一部分（`Mobs` 或 `Level`），不走刻。

use glam::{DVec3, IVec3};
use sim::level::Level;
use sim::mob::{Kind, Mob, Mobs, Tie};
use sim::things::Frame;

const AT: DVec3 = DVec3::new(0.5, 64.0, 0.5);

/// 甲、乙两个世界的生物，`shared` = 共用编号。
fn two_mobs(shared: bool) -> (Mobs, Mobs) {
    // 同一个程序里别的测试要装测试模组，得赶在碰注册表之前
    modtest::install_test_mods();
    let (a, mut b) = (Mobs::new(1), Mobs::new(2));
    if shared {
        b.share_ids(&a);
    }
    (a, b)
}

fn cow(m: &mut Mobs) -> u32 {
    m.spawn(Kind::Cow, AT, false, false)
}

/// 扔一个鸡蛋，返回它的编号。
fn egg(m: &mut Mobs) -> u32 {
    let before = m.shots.len();
    assert!(m.throw_egg("egg", AT, DVec3::X), "前提：鸡蛋扔得出去");
    assert_eq!(m.shots.len(), before + 1, "前提：扔一次多一个投射物");
    m.shots[before].id
}

/// 甲、乙两个世界，各在同一格、同一面放一个展示框，编上号；返回两个展示框的编号。
fn two_frames(shared: bool) -> (u32, u32) {
    modtest::install_test_mods();
    let (mut a, mut b) = (Level::new(1), Level::new(2));
    if shared {
        b.share_ids(&a);
    }
    let frame = Frame { pos: IVec3::new(1, 64, 1), dir: 2, glow: false, item: None, rot: 0 };
    for lv in [&mut a, &mut b] {
        lv.frames.push(frame.clone());
        lv.name_objects();
    }
    (a.frame_key(&frame), b.frame_key(&frame))
}

/// levels / 几个世界的实体不重号 / 两个世界轮流生成
#[test]
fn mobs_spawned_in_turn_count_together() {
    let (mut a, mut b) = two_mobs(true);
    let ids = [cow(&mut a), cow(&mut b), cow(&mut a)];
    assert_eq!(ids, [1, 2, 3], "依次在甲、乙、甲放的三只牛的编号");
    let listed = |m: &Mobs| m.list.iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!((listed(&a), listed(&b)), (vec![1, 3], vec![2]), "两个世界里的牛各带着自己的编号");
}

/// levels / 几个世界的实体不重号 / 读档放回来的也不重
#[test]
fn restored_mobs_do_not_collide_and_stay_leashed() {
    let (mut a, mut b) = two_mobs(true);
    cow(&mut a);
    cow(&mut a);
    assert_eq!(a.list.len(), 2, "前提：甲里已有两只牛");

    // 和 server 的 save.rs 读出来的一样：编号还没给，拴在谁身上写的是名单里第几只（从 0 数）
    let saved = |leash: Option<Tie>| {
        let mut m = Mob::default();
        m.kind = Kind::Pig;
        m.pos = AT;
        m.health = 10.0;
        m.leash = leash;
        m
    };
    b.restore(vec![saved(Some(Tie::Mob(1))), saved(None)]);
    assert_eq!(b.list.len(), 2, "前提：存档里的两只都放进了乙");

    let mut ids: Vec<u32> = a.list.iter().chain(&b.list).map(|m| m.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 4, "四只的编号应互不相同，去掉重复的剩 {ids:?}");
    assert_eq!(b.list[0].leash, Some(Tie::Mob(b.list[1].id)), "第一只拴着的应还是第二只（按它现在的编号）");
    assert_eq!(b.list[1].leash, None, "第二只没有拴着");
}

/// levels / 几个世界的实体不重号 / 掉落物和物件（展示框）
#[test]
fn frames_do_not_collide() {
    let (a, b) = two_frames(true);
    assert!(a != 0 && b != 0, "前提：两个展示框都编了号，实际 {a}、{b}");
    assert_ne!(a, b, "甲、乙的展示框的编号应不同");
}

/// levels / 几个世界的实体不重号 / 需求正文：投射物不重号，编号只增不重用
#[test]
fn shots_do_not_collide_or_reuse_ids() {
    let (mut a, mut b) = two_mobs(true);
    let (first, second) = (egg(&mut a), egg(&mut b));
    assert_ne!(first, second, "甲、乙扔出的蛋的编号应不同");
    a.shots.clear();
    b.shots.clear();
    let third = egg(&mut a);
    assert!(third > first.max(second), "前两个（{first}、{second}）没了，新的编号也应更大，实际 {third}");
}

/// levels / 几个世界的实体不重号 / 需求正文：没有共用的世界各从 1 数起
#[test]
fn worlds_that_do_not_share_count_from_one() {
    let (mut a, mut b) = two_mobs(false);
    assert_eq!([cow(&mut a), cow(&mut b), cow(&mut a)], [1, 1, 2], "没有共用时，甲、乙、甲的牛的编号");
    assert_eq!([egg(&mut a), egg(&mut b), egg(&mut a)], [1, 1, 2], "没有共用时，甲、乙、甲的蛋的编号");
    assert_eq!(two_frames(false), (1, 1), "没有共用时，两边第一个展示框的编号");
}
