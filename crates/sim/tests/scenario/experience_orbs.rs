//! 场景测试：经验球在 sim 这一层的部分（openspec 变更 experience-orbs，specs/experience-orbs/spec.md
//! 「给经验」「经验球怎么动」「挖方块给经验」，以及「模组改经验」里改方块掉落的部分）。「存和读」在 `crates/server/tests/scenario/experience_orbs.rs`。
//!
//! 平地：y < 64 是石头，其余空气；直接用 `Level::tick` 走刻，玩家由测试自己排进 `Level::bodies`。

use glam::{DVec3, IVec3};
use modtest::{Flat, block};
use sim::Aabb;
use sim::components;
use sim::enchantment::Enchantments;
use sim::gamerules::Rule;
use sim::hooks::{Actor, BlockDrops, Env, ModDef, Prio, Registrar, build};
use sim::item::{Slot, Stack};
use sim::level::{Body, Level, View};
use sim::mob::PLAYER;
use sim::orb::Orb;
use sim::place::Edits;
use sim::player::{GameMode, Player};
use std::sync::Arc;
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
    Body { id: sim::mob::player_id(0), bbox: Aabb::at_feet(pos, 0.6, 1.8), eye: EYE, living: true, shift: false, on_ground: false, kind: None, free: 0 }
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

/// experience-orbs / 给经验 / 大量发放仍按点数和编号余数合并
#[test]
fn large_award_preserves_points() {
    let (w, mut lv) = new();
    let at = DVec3::new(0.5, 66.0, 0.5);
    lv.award(&w, at, i32::MAX);
    assert_eq!(lv.orbs.iter().map(|o| i64::from(o.value) * i64::from(o.count)).sum::<i64>(), i64::from(i32::MAX));
    assert!(lv.orbs.iter().filter(|o| o.value == 2477).count() <= 40);

    let w = Unloaded(w);
    let mut lv = Level::new(1);
    lv.add_orb(Orb::new(at, DVec3::ZERO, 2477));
    Edits::new(&w, &mut lv).award(at, i32::MAX);
    assert_eq!(lv.orbs[0].count, 1);
    assert_eq!(lv.orbs[1..].iter().map(|o| i64::from(o.value) * i64::from(o.count)).sum::<i64>(), i64::from(i32::MAX));
    assert!(lv.orbs[1..].iter().filter(|o| o.value == 2477).count() <= 40);
}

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

/// experience-orbs / 经验球怎么动 / 一刻穿过整格蛛网，下一步也会被黏住。
#[test]
fn crosses_web_in_one_tick() {
    let (w, mut lv) = new();
    w.set(IVec3::new(1, 66, 0), block("cobweb"));
    put(&mut lv, DVec3::new(0.5, 66.5, 0.5), 1).delta.x = 2.0;
    tick(&w, &mut lv, 1);
    close(lv.orbs[0].pos.x, 2.5, "第一刻穿出蛛网");
    tick(&w, &mut lv, 1);
    close(lv.orbs[0].pos.x, 2.5 + 2.0 * f64::from(0.98f32) * 0.25, "第二刻水平速度只剩四分之一");
}

/// experience-orbs / 经验球怎么动 / 活塞推球时不能把球挤进另一边的石墙。
#[test]
fn piston_stops_at_wall() {
    for wall in [false, true] {
        let (w, mut lv) = new();
        if wall {
            w.set(IVec3::new(2, 64, 0), STONE);
        }
        lv.moving.insert(IVec3::new(1, 64, 0), sim::level::Moving {
            id: STONE, dir: 0, extending: true, source: false, progress: 0.0, old: 0.0, born: 1, ticked: 0,
        });
        put(&mut lv, DVec3::new(1.25, 64.0, 0.5), 1);
        tick(&w, &mut lv, 1);
        close(lv.orbs[0].pos.x, if wall { 1.75 } else { 1.76 }, "向东推半格再留 0.01 格空隙，碰墙则到墙边");
    }
}

/// experience-orbs / 经验球怎么动 / 球心在空处、边缘还踩着浮冰时用浮冰摩擦。
#[test]
fn supported_by_ice_at_ledge() {
    let (w, mut lv) = new();
    w.set(IVec3::new(0, 63, 0), block("packed_ice"));
    w.set(IVec3::new(1, 63, 0), AIR);
    put(&mut lv, DVec3::new(1.1, 64.0, 0.5), 1).delta.z = 0.1;
    tick(&w, &mut lv, 1);
    assert!(lv.orbs[0].on_ground);
    assert_eq!(lv.orbs[0].delta.z, 0.1 * f64::from(0.98f32 * 0.98f32));
}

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
        if t == 1 {
            assert_eq!(vy, f64::from(5.0e-4f32) * f64::from(0.98f32));
        }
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
    assert_eq!(lv.orbs[0].delta.y, f64::from(0.2f32) * f64::from(0.98f32));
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

// ---------------- 挖方块给经验 ----------------

/// 挖的那一格，在平地上面。
const ORE: IVec3 = IVec3::new(0, 64, 0);

fn item(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 在 `ORE` 放一个 `name`，玩家拿着 `held` 挖掉。返回这一下生成的球：(点数总和, 各球的位置)；球随后清掉。
fn mine(w: &Flat, lv: &mut Level, name: &str, mode: GameMode, held: Slot) -> (i32, Vec<DVec3>) {
    let id = block(name);
    w.set(ORE, id);
    assert_eq!(View::block(w, ORE), id, "前提：放上了 {name}");
    assert!(lv.orbs.is_empty(), "前提：挖之前没有球");
    let pl = Player::new(DVec3::new(0.5, 65.0, 0.5), mode);
    let who = Actor::new(&pl, held);
    let mut e = Edits::new(w, lv);
    assert!(e.dig(ORE, &who), "前提：{name} 挖掉了");
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, id) in changed {
        w.set(IVec3::from(p), id);
    }
    assert_eq!(View::block(w, ORE), AIR, "前提：{name} 没了");
    let got = (points(lv), lv.orbs.iter().map(|o| o.pos).collect());
    lv.orbs.clear();
    got
}

/// 各球点数乘个数的总和。
fn points(lv: &Level) -> i32 {
    lv.orbs.iter().map(|o| o.value * o.count).sum()
}

/// 用铁镐挖 `n` 个 `name`：每个给的点数。
fn mine_many(w: &Flat, lv: &mut Level, name: &str, n: usize) -> Vec<i32> {
    (0..n).map(|_| mine(w, lv, name, GameMode::Survival, Some(item("iron_pickaxe"))).0).collect()
}

/// 每个都在 `lo..=hi` 里，两头都出现过。
fn assert_range(got: &[i32], lo: i32, hi: i32, what: &str) {
    assert!(got.iter().all(|n| (lo..=hi).contains(n)), "{what}：应在 {lo}..={hi}：{got:?}");
    assert!(got.contains(&lo) && got.contains(&hi), "{what}：{lo} 和 {hi} 都应出现过：{got:?}");
}

// experience-orbs / 挖方块给经验 / 挖矿
#[test]
fn 挖矿给的点数() {
    let (w, mut lv) = new();
    for (name, lo, hi) in [("coal_ore", 0, 2), ("diamond_ore", 3, 7), ("redstone_ore", 1, 5), ("deepslate_diamond_ore", 3, 7)] {
        let got = mine_many(&w, &mut lv, name, 200);
        assert_range(&got, lo, hi, name);
    }
    for _ in 0..200 {
        let (n, at) = mine(&w, &mut lv, "iron_ore", GameMode::Survival, Some(item("iron_pickaxe")));
        assert_eq!((n, at.len()), (0, 0), "铁矿一个球都没有");
    }
}

// experience-orbs / 挖方块给经验 / 挖矿（需求正文：掉在方块中心）
#[test]
fn 球在方块中心() {
    let (w, mut lv) = new();
    for name in ["coal_ore", "diamond_ore"] {
        let mut seen = 0;
        for _ in 0..50 {
            let (_, at) = mine(&w, &mut lv, name, GameMode::Survival, Some(item("iron_pickaxe")));
            for pos in at {
                seen += 1;
                assert!((pos - (ORE.as_dvec3() + 0.5)).length() < 1e-9, "{name} 的球应在方块中心：{pos}");
            }
        }
        assert!(seen > 0, "前提：{name} 掉过球");
    }
}

/// 用临时数据包装载精准采集及其 `block_experience` 效果。
fn silk_touch(name: &str, lv: &Level) -> Arc<Enchantments> {
    struct TempDir(std::path::PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let dir = TempDir(std::env::temp_dir().join(format!("rmc-test-orb-{name}-{}", std::process::id())));
    let datapacks = dir.0.join("datapacks");
    let pack = datapacks.join("a");
    let ench = pack.join("data/minecraft/enchantment");
    std::fs::create_dir_all(&ench).expect("建不了临时数据包目录");
    std::fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#)
        .expect("写不了数据包元数据");
    std::fs::write(
        ench.join("silk_touch.json"),
        r#"{"description":"Silk Touch","supported_items":"minecraft:iron_pickaxe","weight":1,"max_level":1,"anvil_cost":8,"slots":["mainhand"],
            "min_cost":{"base":15,"per_level_above_first":0},"max_cost":{"base":65,"per_level_above_first":0},
            "effects":{"minecraft:block_experience":[{"effect":{"type":"minecraft:set","value":0.0}}]}}"#,
    )
    .expect("写不了精准采集附魔");
    let commands = sim::commands::Commands::new(Some(datapacks), &lv.hooks);
    Arc::clone(commands.enchantments())
}

// experience-orbs / 挖方块给经验 / 精准采集
#[test]
fn 精准采集() {
    let (w, mut lv) = new();
    lv.enchantments = silk_touch("silk-touch", &lv);
    let pick = item("iron_pickaxe").with_comps(components::load(
        r#"{"minecraft:enchantments":{"minecraft:silk_touch":1}}"#,
    ));
    assert_eq!(sim::enchantment::read(&pick, "minecraft:enchantments"), [("minecraft:silk_touch".to_string(), 1)], "前提：镐上有精准采集");
    assert_eq!(
        sim::enchantment_helper::block_experience(&pick, &lv.enchantments, &mut || 0.5, 7),
        0,
        "前提：精准采集的方块经验效果已生效",
    );
    for _ in 0..50 {
        let (n, at) = mine(&w, &mut lv, "diamond_ore", GameMode::Survival, Some(pick.clone()));
        assert_eq!((n, at.len()), (0, 0), "精准采集挖钻石矿没有球");
    }
    let (n, _) = mine(&w, &mut lv, "spawner", GameMode::Survival, Some(pick));
    assert!((15..=43).contains(&n), "刷怪笼照样给 15 到 43 点：{n}");
}

// experience-orbs / 挖方块给经验 / 不给的（空手、创造模式、`block_drops` 关着）
#[test]
fn 不给的() {
    let (w, mut lv) = new();
    let pick = || Some(item("iron_pickaxe"));
    assert!(mine(&w, &mut lv, "diamond_ore", GameMode::Survival, pick()).0 > 0, "对照：生存铁镐挖有经验");
    for _ in 0..20 {
        assert_eq!(mine(&w, &mut lv, "diamond_ore", GameMode::Survival, None).1.len(), 0, "空手");
        assert_eq!(mine(&w, &mut lv, "diamond_ore", GameMode::Creative, pick()).1.len(), 0, "创造模式");
    }
    assert!(lv.game_rules.set(Rule::BLOCK_DROPS, 0));
    for _ in 0..20 {
        assert_eq!(mine(&w, &mut lv, "diamond_ore", GameMode::Survival, pick()).1.len(), 0, "block_drops 关着");
    }
}

/// 在 (0, 66, 0) 的六面各放一块红石矿，在中间以 `by` 的名义炸。返回 (炸掉几块, 经验点数)。
fn blast(by: u32) -> (i32, i32) {
    let (w, mut lv) = new();
    let mid = IVec3::new(0, 66, 0);
    let ore = block("redstone_ore");
    let cells = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].map(|d| mid + d);
    for p in cells {
        w.set(p, ore);
        assert_eq!(View::block(&w, p), ore, "前提：放上了红石矿");
    }
    assert!(lv.orbs.is_empty(), "前提：炸之前没有球");
    let mut e = Edits::new(&w, &mut lv);
    e.explode_by(mid.as_dvec3() + 0.5, 4.0, 4.0, by);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, id) in changed {
        w.set(IVec3::from(p), id);
    }
    let gone = cells.iter().filter(|&&p| View::block(&w, p) == AIR).count() as i32;
    assert!(gone > 0, "前提：炸掉了红石矿");
    (gone, points(&lv))
}

// experience-orbs / 挖方块给经验 / 玩家的 TNT
#[test]
fn 玩家引起的爆炸给经验() {
    assert_ne!(PLAYER, 0, "前提：0 表示没有主人");
    let (gone, n) = blast(PLAYER);
    assert!((gone..=5 * gone).contains(&n), "炸掉 {gone} 块红石矿，每块 1 到 5 点：{n}");
}

// experience-orbs / 挖方块给经验 / 不给的（没有主人的爆炸）
#[test]
fn 没有主人的爆炸不给() {
    let (_, n) = blast(0);
    assert_eq!(n, 0);
}

#[test]
fn 生物引起的爆炸不给矿石经验() {
    assert!(!sim::mob::is_player(1));
    assert_eq!(blast(1).1, 0);
}

#[test]
fn 繁殖直接生成的球有初速度且会脱困() {
    let (w, mut lv) = new();
    let at = DVec3::new(0.5, 63.9, 0.5);
    lv.spawn_orb(&w, at, 5);
    let [o] = lv.orbs.as_slice() else { panic!("五点不拆") };
    assert_eq!(o.value, 5);
    assert!(o.delta.length_squared() > 0.0);
    assert!(o.pos.y >= 64.0);
}

// ---------------- 模组改经验 ----------------

fn change_block_xp(r: &mut Registrar) {
    r.on::<BlockDrops>(Prio::Normal, |ev, _| {
        if ev.state == STONE {
            ev.xp = 5;
        } else {
            ev.xp *= 10;
        }
    });
}

// experience-orbs / 模组改经验 / 改掉落（挖石头给 5 点；需求正文：在 `BlockDrops` 里看和改方块掉的经验）
#[test]
fn 模组改方块掉的经验() {
    let (w, mut lv) = new();
    let pick = || Some(item("iron_pickaxe"));
    assert_eq!(mine(&w, &mut lv, "stone", GameMode::Survival, pick()).0, 0, "对照：没有模组时石头不给");

    let m = ModDef { id: "rmc_test_block_xp", deps: &[], init: change_block_xp };
    lv.set_hooks(Arc::new(build(&[&m], &Env::default()).unwrap_or_else(|e| panic!("应通过启动检查：{e}"))));
    assert_eq!(mine(&w, &mut lv, "stone", GameMode::Survival, pick()).0, 5);
    // 处理器看到的是已经算好的点数：钻石矿的 3 到 7 乘 10
    for n in mine_many(&w, &mut lv, "diamond_ore", 20) {
        assert!((30..=70).contains(&n) && n % 10 == 0, "钻石矿乘 10 以后：{n}");
    }
}
