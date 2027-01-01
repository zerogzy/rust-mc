//! 场景测试：经验球在 sim 这一层的部分（openspec 变更 experience-orbs，specs/experience-orbs/spec.md
//! 「给经验」「经验球怎么动」）。「存和读」在 `crates/server/tests/scenario/experience_orbs.rs`。
//!
//! 平地：y < 64 是石头，其余空气；直接用 `Level::tick` 走刻，玩家由测试自己排进 `Level::bodies`。

use glam::{DVec3, IVec3};
use modtest::{Flat, block};
use sim::Aabb;
use sim::level::{Body, Level, View};
use sim::mob::PLAYER;
use sim::orb::Orb;
use sim::place::Edits;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

/// 重力 0.03。
const GRAVITY: f64 = 0.03;
/// 空气阻力：第一刻末速度 −0.0294 = −0.03 × 0.98。
const DRAG: f64 = 0.98;
/// 玩家的眼高。
const EYE: f64 = 1.62;

fn new() -> (Flat, Level) {
    modtest::install_test_mods();
    (Flat::default(), Level::new(1))
}

fn tick(w: &Flat, lv: &mut Level, n: u32) {
    for _ in 0..n {
        for (p, id) in lv.tick(w, IVec3::new(0, 64, 0), 0) {
            w.set(IVec3::from(p), id);
        }
    }
}

fn close(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-6, "{what}：应为 {want}，实际 {got}");
}

/// 放一个静止的球。
fn put(lv: &mut Level, pos: DVec3, value: i32) -> &mut Orb {
    lv.orbs.push(Orb::new(pos, DVec3::ZERO, value));
    lv.orbs.last_mut().unwrap()
}

/// 一个站在 `pos` 的玩家。
fn player(pos: DVec3) -> Body {
    Body { id: sim::mob::player_id(0), bbox: Aabb::at_feet(pos, 0.6, 1.8), eye: EYE, living: true, shift: false, on_ground: false, kind: None }
}

/// 把 x、z 在 `-r..=r`、y 在 `ys` 的一块填成 `id`。
fn fill(w: &Flat, r: i32, ys: std::ops::RangeInclusive<i32>, id: BlockId) {
    for y in ys {
        for x in -r..=r {
            for z in -r..=r {
                w.set(IVec3::new(x, y, z), id);
            }
        }
    }
}

fn at_cell(w: &Flat, p: DVec3) -> BlockId {
    View::block(w, p.floor().as_ivec3())
}

/// 各个球的点数，从小到大。
fn values(lv: &Level) -> Vec<i32> {
    let mut v: Vec<i32> = lv.orbs.iter().map(|o| o.value).collect();
    v.sort();
    v
}

// ---------------- 给经验 ----------------

/// experience-orbs / 给经验 / 拆开
#[test]
fn award_splits_into_sizes() {
    let (w, mut lv) = new();
    assert!(lv.orbs.is_empty(), "前提：开始时没有球");
    lv.award(&w, DVec3::new(0.5, 70.0, 0.5), 100);
    assert_eq!(values(&lv), [3, 7, 17, 73]);
    assert!(lv.orbs.iter().all(|o| o.count == 1), "每种一个：{:?}", lv.orbs);
}

/// experience-orbs / 给经验 / 并进已有的
#[test]
fn award_repeatedly_merges() {
    let (w, mut lv) = new();
    assert!(lv.orbs.is_empty(), "前提：开始时没有球");
    for _ in 0..400 {
        lv.award(&w, DVec3::new(0.5, 70.0, 0.5), 1);
    }
    assert!(lv.orbs.len() <= 40, "球有 {} 个，超过 40", lv.orbs.len());
    assert!(lv.orbs.iter().all(|o| o.value == 1), "每个都是 1 点");
    assert_eq!(lv.orbs.iter().map(|o| o.count).sum::<i32>(), 400);
}

/// 40 种余数各一个 1 点的球：不论抽到几都有能并进去的。
fn forty(lv: &mut Level, pos: DVec3) {
    for key in 1..=40 {
        let o = put(lv, pos, 1);
        o.key = key;
        o.age = 500;
    }
}

/// experience-orbs / 给经验 / 并进已有的（个数加 1、年龄清零）
#[test]
fn award_merge_adds_count_and_resets_age() {
    let (w, mut lv) = new();
    let pos = DVec3::new(0.5, 70.0, 0.5);
    forty(&mut lv, pos);
    lv.award(&w, pos, 1);
    assert_eq!(lv.orbs.len(), 40, "并进已有的，不新生成");
    let merged: Vec<&Orb> = lv.orbs.iter().filter(|o| o.count == 2).collect();
    assert_eq!(merged.len(), 1, "正好一个球个数加 1");
    assert_eq!(merged[0].age, 0);
    assert!(lv.orbs.iter().filter(|o| o.count == 1).all(|o| o.age == 500), "别的球不动");
}

/// experience-orbs / 给经验 / 并进已有的（周围 1×1×1 格以外的、大小不同的不并）
#[test]
fn award_does_not_merge_far_or_other_size() {
    let (w, mut lv) = new();
    let pos = DVec3::new(0.5, 70.0, 0.5);
    forty(&mut lv, pos + DVec3::new(5.0, 0.0, 0.0));
    lv.award(&w, pos, 1);
    assert_eq!(lv.orbs.len(), 41, "5 格外的球不算周围");
    assert!(lv.orbs.iter().all(|o| o.count == 1));

    let (w, mut lv) = new();
    forty(&mut lv, pos);
    lv.award(&w, pos, 3);
    assert_eq!(lv.orbs.len(), 41, "大小不同的不并");
    assert!(lv.orbs.iter().all(|o| o.count == 1));
}

/// experience-orbs / 给经验 / 没有就不生成
#[test]
fn award_zero_spawns_nothing() {
    let (w, mut lv) = new();
    lv.award(&w, DVec3::new(0.5, 70.0, 0.5), 0);
    assert!(lv.orbs.is_empty());
}

// ---------------- 经验球怎么动 ----------------

/// experience-orbs / 经验球怎么动 / 落下和弹起
#[test]
fn falls_and_bounces() {
    let (w, mut lv) = new();
    assert_eq!(View::block(&w, IVec3::new(0, 63, 0)), STONE, "前提：下面是石头地面");
    assert_eq!(View::block(&w, IVec3::new(0, 64, 0)), AIR, "前提：地面以上是空气");
    put(&mut lv, DVec3::new(0.5, 67.0, 0.5), 1);
    tick(&w, &mut lv, 1);
    close(lv.orbs[0].delta.y, -0.0294, "第一刻末的竖直速度");

    let mut bounced = false;
    for _ in 0..100 {
        let before = lv.orbs[0].delta.y;
        tick(&w, &mut lv, 1);
        let now = lv.orbs[0].delta.y;
        if now > 0.0 {
            // 落地前的速度是撞地那一下移动用的：上一刻末的速度再加这一刻的重力（26.3 `fallSpeed`）
            close(now, -0.4 * (before - GRAVITY), "落地那一刻末的竖直速度");
            close(lv.orbs[0].pos.y, 64.0, "落地时的高度");
            bounced = true;
            break;
        }
    }
    assert!(bounced, "100 刻内应落地弹起：{:?}", lv.orbs[0]);
}

/// 球在玩家半个眼高处，玩家水平在 `dist` 格外（None：旁观的玩家不在名单里）；走一刻以后的球。
fn one_tick_near(dist: f64, listed: bool) -> (DVec3, Orb) {
    let (w, mut lv) = new();
    let feet = DVec3::new(0.5 + dist, 100.0, 0.5);
    let start = DVec3::new(0.5, 100.0 + EYE / 2.0, 0.5);
    if listed {
        lv.bodies.push(player(feet));
    }
    put(&mut lv, start, 1);
    tick(&w, &mut lv, 1);
    assert_eq!(lv.orbs.len(), 1);
    (start, lv.orbs[0].clone())
}

/// experience-orbs / 经验球怎么动 / 飞向玩家（4 格外）
#[test]
fn flies_toward_near_player() {
    let (_, o) = one_tick_near(4.0, true);
    close(o.delta.x, 0.025 * DRAG, "往玩家那边的速度");
    close(o.delta.z, 0.0, "z 方向");
}

/// experience-orbs / 经验球怎么动 / 飞向玩家（9 格外）
#[test]
fn ignores_player_out_of_range() {
    let (start, o) = one_tick_near(9.0, true);
    close(o.delta.x, 0.0, "x 速度");
    close(o.delta.z, 0.0, "z 速度");
    close(o.pos.x, start.x, "x");
    close(o.pos.z, start.z, "z");
}

/// experience-orbs / 经验球怎么动 / 飞向玩家（旁观的玩家不在 `bodies` 里）
#[test]
fn ignores_spectator() {
    let (start, o) = one_tick_near(4.0, false);
    close(o.delta.x, 0.0, "x 速度");
    close(o.delta.z, 0.0, "z 速度");
    close(o.pos.x, start.x, "x");
    close(o.pos.z, start.z, "z");
}

/// experience-orbs / 经验球怎么动 / 水里和岩浆里（水）
#[test]
fn floats_up_in_water() {
    let (w, mut lv) = new();
    let water = block("water");
    fill(&w, 2, 64..=90, water);
    let start = DVec3::new(0.5, 66.0, 0.5);
    put(&mut lv, start, 1);
    for t in 1..=200 {
        let p = lv.orbs[0].pos;
        assert!(at_cell(&w, p) == water && at_cell(&w, p + DVec3::new(0.0, 0.5, 0.0)) == water, "前提：第 {t} 刻球整个在水里：{p}");
        tick(&w, &mut lv, 1);
        assert_eq!(lv.orbs.len(), 1);
        let vy = lv.orbs[0].delta.y;
        assert!(vy <= 0.06, "第 {t} 刻竖直速度 {vy} 超过 0.06");
    }
    let o = &lv.orbs[0];
    assert!(o.delta.y > 0.0 && o.pos.y > start.y, "应在上浮：{o:?}");
}

/// experience-orbs / 经验球怎么动 / 水里和岩浆里（岩浆）
#[test]
fn hops_and_burns_in_lava() {
    let (w, mut lv) = new();
    let lava = block("lava");
    fill(&w, 6, 61..=64, lava);
    let start = DVec3::new(0.5, 63.0, 0.5);
    assert_eq!(at_cell(&w, start), lava, "前提：球在岩浆里");
    put(&mut lv, start, 1);
    tick(&w, &mut lv, 1);
    assert_eq!(lv.orbs.len(), 1, "进岩浆的这一刻还没烧完");
    close(lv.orbs[0].delta.y, 0.2 * DRAG, "进岩浆那一刻的竖直速度");
    // 远不到 6000 刻，没了就是烧掉的
    tick(&w, &mut lv, 100);
    assert!(lv.orbs.is_empty(), "应被烧掉：{:?}", lv.orbs);
}

/// experience-orbs / 经验球怎么动 / 合并
#[test]
fn nearby_orbs_merge_by_key_remainder() {
    let (w, mut lv) = new();
    // (x, 编号, 个数, 年龄)：前一对编号差 40，后一对差 39
    for (x, key, count, age) in [(0.5, 1, 2, 100), (0.6, 41, 5, 30), (10.5, 100, 2, 100), (10.6, 139, 5, 30)] {
        let o = put(&mut lv, DVec3::new(x, 64.0, 0.5), 3);
        (o.key, o.count, o.age) = (key, count, age);
    }
    assert!(lv.orbs[0].bbox().intersects(&lv.orbs[1].bbox()) && lv.orbs[2].bbox().intersects(&lv.orbs[3].bbox()), "前提：两对各自挨着");
    tick(&w, &mut lv, 20);
    let (first, second): (Vec<&Orb>, Vec<&Orb>) = lv.orbs.iter().partition(|o| o.pos.x < 5.0);
    assert_eq!(first.len(), 1, "差 40 的并成一个：{first:?}");
    assert_eq!((first[0].value, first[0].count), (3, 7));
    assert_eq!(first[0].age, 30 + 20, "年龄按小的算，再过 20 刻");
    let mut counts: Vec<i32> = second.iter().map(|o| o.count).collect();
    counts.sort();
    assert_eq!(counts, [2, 5], "差 39 的还是两个：{second:?}");
}

/// experience-orbs / 经验球怎么动 / 消失
#[test]
fn despawns_after_6000_ticks() {
    let (w, mut lv) = new();
    put(&mut lv, DVec3::new(0.5, 64.0, 0.5), 1);
    assert_eq!(lv.orbs[0].age, 0, "前提：新球");
    tick(&w, &mut lv, 5999);
    assert_eq!(lv.orbs.len(), 1, "第 5999 刻还在");
    tick(&w, &mut lv, 1);
    assert!(lv.orbs.is_empty(), "第 6000 刻没了");
}

/// 同一个平地，但哪一列都没加载。
struct Unloaded(Flat);

impl View for Unloaded {
    fn block(&self, p: IVec3) -> BlockId {
        View::block(&self.0, p)
    }
    fn loaded(&self, _cx: i32, _cz: i32) -> bool {
        false
    }
}

/// experience-orbs / 经验球怎么动 / （需求正文：所在区块没加载时停着不动）
#[test]
fn stays_still_in_unloaded_chunk() {
    let (w, mut lv) = new();
    let w = Unloaded(w);
    let start = DVec3::new(0.5, 67.0, 0.5);
    put(&mut lv, start, 1);
    for _ in 0..20 {
        lv.tick(&w, IVec3::new(0, 64, 0), 0);
    }
    assert_eq!(lv.orbs.len(), 1);
    assert_eq!((lv.orbs[0].pos, lv.orbs[0].delta), (start, DVec3::ZERO));
}

/// experience-orbs / 经验球怎么动 / 合并（不能吸走隔壁未加载列的球）
#[test]
fn merge_stops_at_unloaded_column() {
    struct Edge(Flat);
    impl View for Edge {
        fn block(&self, p: IVec3) -> BlockId {
            View::block(&self.0, p)
        }
        fn loaded(&self, cx: i32, _: i32) -> bool {
            cx == 0
        }
    }
    let (w, mut lv) = new();
    put(&mut lv, DVec3::new(15.9, 64.0, 0.5), 3).key = 1;
    put(&mut lv, DVec3::new(16.1, 64.0, 0.5), 3).key = 41;
    let frozen = lv.orbs[1].clone();
    let edge = Edge(w);
    lv.tick(&edge, IVec3::new(0, 64, 0), 0);
    assert_eq!(lv.orbs.len(), 2);
    assert_eq!(lv.orbs[1], frozen);
    tick(&edge.0, &mut lv, 1);
    assert_eq!(lv.orbs.len(), 1);
    assert_eq!(lv.orbs[0].count, 2);
}

/// experience-orbs / 经验球怎么动 / 落下和弹起（球自己能触发木压力板）
#[test]
fn orb_triggers_wooden_plate() {
    for (plate, powered) in [("oak_pressure_plate", true), ("stone_pressure_plate", false)] {
        let (w, mut lv) = new();
        let at = IVec3::new(0, 64, 0);
        w.set(at, block(plate));
        put(&mut lv, at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), 1);
        tick(&w, &mut lv, 1);
        assert_eq!(world::blocks::reg().is(View::block(&w, at), "powered", "true"), powered, "{plate}");
    }
}
