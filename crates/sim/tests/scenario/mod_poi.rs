//! mod-poi 能力在 sim 层的场景测试（openspec 变更 vanilla-extra-villagers，规格 `specs/mod-poi/spec.md`）。
//!
//! 「随世界存档」里要经过存档的四个场景在 `crates/client/src/scenario_mod_poi.rs`。
//!
//! 约定：
//! - 用 `modtest::Game`（y < 64 是石头，其余空气）和测试模组 `rmc_test_a` 的兴趣点方块（`modtest::testpoi`）；
//! - 放方块走 `Edits::set`（和游戏里一样）；直接写 `game.world` 不经过它，当作世界生成的；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::testpoi::{BURROW, DESK};
use modtest::{Game, RulesDir, TEST_A, block};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::level::View;
use sim::mob::poi::{Occupancy, PackedPoi, PoiKey, PoiType};
use sim::place::Edits;
use world::{BlockId, STONE};

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 装着 `rmc_test_a` 建一局，玩家挪到旁边，不占场景用到的格子。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(5.5, 64.0, 5.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

/// 像游戏里那样把 `p` 换成 `b`（经过 `Edits`），确认真的换上了。
fn put(g: &mut Game, p: IVec3, b: BlockId) {
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.set(p, b);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    assert_eq!(g.world.block(p), b, "前提：{p} 应已换成要放的方块");
}

/// 名字是 `name` 的兴趣点类型。
fn key(g: &Game, name: &str) -> PoiKey {
    g.mobs.poi.types().expect("前提：装了登记兴趣点的模组").named(name).unwrap_or_else(|| panic!("前提：应有兴趣点类型 {name}"))
}

/// 占 `p` 这一格的位（中心就是它、半径 0，不会占到别的）。占到了是 true。
fn claim(g: &mut Game, p: IVec3) -> bool {
    let got = g.mobs.poi.take(|_| true, |_, _| true, p, 0);
    assert!(got.is_none() || got == Some(p), "占到的应是 {p}，实际是 {got:?}");
    got.is_some()
}

/// 放下 `name`，走 1 刻，确认查得到、没有被占。
fn placed(g: &mut Game, p: IVec3, name: &str) {
    put(g, p, block(name));
    g.mob_ticks(1);
    assert_eq!(g.mobs.poi.type_at(p), Some(key(g, name)), "前提：{p} 应查得到 {name}");
}

// ---------------- 登记兴趣点类型 ----------------

/// 原版的方块，有属性 `facing`：这几个模组自己不注册方块。
const BENCH: &str = "minecraft:stonecutter";

fn one_type(r: &mut Registrar) {
    r.poi_type("poi_a", PoiType::new(1, 1).block(BENCH));
}

fn two_types(r: &mut Registrar) {
    r.poi_type("poi_a", PoiType::new(1, 1).block(BENCH));
    r.poi_type("poi_b", PoiType::new(1, 1).block_state(BENCH, &[("facing", "east")]));
}

fn same_name(r: &mut Registrar) {
    r.poi_type("poi_a", PoiType::new(1, 1).block(BENCH));
    r.poi_type("poi_a", PoiType::new(1, 1).block("minecraft:barrel"));
}

fn no_block(r: &mut Registrar) {
    r.poi_type("poi_a", PoiType::new(1, 1).block("rmc_test_none:nothing"));
}

fn too_many(r: &mut Registrar) {
    r.poi_type("poi_a", PoiType::new(u32::MAX, 1).block(BENCH));
}

const ONE_TYPE: ModDef = ModDef { id: "rmc_test_poi_one", deps: &[], init: one_type };
const TWO_TYPES: ModDef = ModDef { id: "rmc_test_poi_two", deps: &[], init: two_types };
const SAME_NAME: ModDef = ModDef { id: "rmc_test_poi_same", deps: &[], init: same_name };
const NO_BLOCK: ModDef = ModDef { id: "rmc_test_poi_none", deps: &[], init: no_block };
const TOO_MANY: ModDef = ModDef { id: "rmc_test_poi_many", deps: &[], init: too_many };

/// 只装 `m` 启动，应当失败，返回报错信息。
fn refused(m: &ModDef) -> String {
    modtest::install_test_mods();
    let rules = RulesDir::new();
    match build(&[m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("模组 {} 应启动失败", m.id),
        Err(e) => e,
    }
}

/// 能力 mod-poi / 需求「登记兴趣点类型」 / 场景「同名登记两次」
#[test]
fn 同名登记两次() {
    let e = refused(&SAME_NAME);
    assert!(e.contains("poi_a"), "报错信息里应含有 poi_a，实际：{e}");
}

/// 能力 mod-poi / 需求「登记兴趣点类型」 / 场景「没有的方块」
#[test]
fn 没有的方块() {
    let e = refused(&NO_BLOCK);
    assert!(e.contains("poi_a") && e.contains("rmc_test_none:nothing"), "报错信息里应含有类型和方块的名字，实际：{e}");
}

/// 能力 mod-poi / 需求「登记兴趣点类型」 / 场景「位数太多」
#[test]
fn 位数太多() {
    let e = refused(&TOO_MANY);
    assert!(e.contains("poi_a"), "报错信息里应含有 poi_a，实际：{e}");
}

/// 能力 mod-poi / 需求「登记兴趣点类型」 / 场景「一个状态两种类型」
#[test]
fn 一个状态两种类型() {
    modtest::install_test_mods();
    let rules = RulesDir::new();
    let env = Env { rules_dir: rules.path().to_path_buf() };
    if let Err(e) = build(&[&ONE_TYPE], &env) {
        panic!("前提：只有 poi_a 一种类型时应启动成功，实际：{e}");
    }
    match build(&[&TWO_TYPES], &env) {
        Ok(_) => panic!("stonecutter[facing=east] 同时属于 poi_a 和 poi_b，应启动失败"),
        Err(e) => assert!(e.contains("poi_a") && e.contains("poi_b"), "报错信息里应含有 poi_a 和 poi_b，实际：{e}"),
    }
}

// ---------------- 记录跟着方块走 ----------------

/// 能力 mod-poi / 需求「记录跟着方块走」 / 场景「放下和挖掉」
#[test]
fn 放下和挖掉() {
    let (mut g, _r) = game();
    let desk = key(&g, DESK);
    assert_eq!(g.mobs.poi.type_at(P0), None, "前提：放下之前查不到");
    put(&mut g, P0, block(DESK));
    g.mob_ticks(1);
    assert_eq!(g.mobs.poi.type_at(P0), Some(desk), "放下工作方块走 1 刻后应查得到它的类型");
    put(&mut g, P0, STONE);
    g.mob_ticks(1);
    assert_eq!(g.mobs.poi.type_at(P0), None, "换成石头走 1 刻后应查不到");
}

/// 能力 mod-poi / 需求「记录跟着方块走」 / 场景「换状态不丢占位」
#[test]
fn 换状态不丢占位() {
    let (mut g, _r) = game();
    let desk = key(&g, DESK);
    let north = world::blocks::reg().with(block(DESK), "facing", "north");
    let east = world::blocks::reg().with(north, "facing", "east");
    assert_ne!(north, east, "前提：两个朝向是两个状态");
    put(&mut g, P0, north);
    g.mob_ticks(1);
    assert!(claim(&mut g, P0), "前提：应占到");
    put(&mut g, P0, east);
    g.mob_ticks(1);
    assert_eq!(g.mobs.poi.type_at(P0), Some(desk), "换个朝向后记录应还在");
    assert_eq!(g.mobs.poi.free_tickets(P0), 0, "换个朝向后应还是被占着");
}

/// 能力 mod-poi / 需求「记录跟着方块走」 / 场景「世界里本来就有的」
#[test]
fn 世界里本来就有的() {
    let (mut g, _r) = game();
    let desk = key(&g, DESK);
    let p = IVec3::new(20, 64, 20);
    // 不经过 Edits：区块生成出来就带着它
    g.world.set(p, block(DESK));
    assert_eq!(g.mobs.poi.type_at(p), None, "前提：区块进入生物的范围之前没有记录");
    g.mob_ticks(100);
    assert_eq!(g.mobs.poi.type_at(p), Some(desk), "区块进入生物的范围后应查得到它的类型");
    assert_eq!(g.mobs.poi.free_tickets(p), 1, "应没有被占");
}

/// 能力 mod-poi / 需求「记录跟着方块走」 / 场景「被活塞推走」
#[test]
fn 被活塞推走() {
    let (mut g, _r) = game();
    let desk = key(&g, DESK);
    let (from, to) = (P0 + IVec3::X, P0 + IVec3::X * 2);
    placed(&mut g, from, DESK);
    assert!(claim(&mut g, from), "前提：应占到");
    put(&mut g, P0, world::blocks::reg().with(block("minecraft:piston"), "facing", "east"));
    put(&mut g, P0 - IVec3::X, block("minecraft:redstone_block"));
    g.tick(10);
    assert_eq!(g.world.block(to), block(DESK), "前提：10 刻以后活塞应已把它推到新的一格");
    g.mob_ticks(1);
    assert_eq!(g.mobs.poi.type_at(from), None, "原来那一格应查不到");
    assert_eq!(g.mobs.poi.type_at(to), Some(desk), "新的一格应查得到");
    assert_eq!(g.mobs.poi.free_tickets(to), 1, "新的一格应没有被占");
}

// ---------------- 占位和放开 ----------------

/// 能力 mod-poi / 需求「占位和放开」 / 场景「只有一个位的」
#[test]
fn 只有一个位的() {
    let (mut g, _r) = game();
    placed(&mut g, P0, DESK);
    assert_eq!(g.mobs.poi.free_tickets(P0), 1, "前提：没被占时剩 1 个位");
    // 两次之间不走刻：同一刻里先后去占
    let first = g.mobs.poi.take(|_| true, |_, _| true, P0, 16);
    let second = g.mobs.poi.take(|_| true, |_, _| true, P0, 16);
    assert_eq!(first, Some(P0), "第一只应占到");
    assert_eq!(second, None, "第二只应占不到");
    assert_eq!(g.mobs.poi.free_tickets(P0), 0, "剩余占位数应是 0");
    assert_eq!(g.mobs.poi.count_in_range(|_| true, P0, 16, Occupancy::HasSpace), 0, "按有空位查应查不到它");
}

/// 能力 mod-poi / 需求「占位和放开」 / 场景「多放开一次」
#[test]
fn 多放开一次() {
    let (mut g, _r) = game();
    placed(&mut g, P0, DESK);
    // 返回什么规格没写，不断言
    let _ = g.mobs.poi.release(P0);
    assert_eq!(g.mobs.poi.free_tickets(P0), 1, "多放开一次后剩余占位数不应超过上限 1");
    assert!(claim(&mut g, P0), "第一次应占到");
    assert!(!claim(&mut g, P0), "第二次应占不到");
}

// ---------------- 按范围查 ----------------

/// 能力 mod-poi / 需求「按范围查」 / 场景「范围的边上」
#[test]
fn 范围的边上() {
    let (mut g, _r) = game();
    let desk = key(&g, DESK);
    let (at48, at49) = (IVec3::new(48, 64, 0), IVec3::new(0, 64, 49));
    // 每个轴上都不到 48，直线距离是 48.08：算的是直线距离，不是方框
    let corner = IVec3::new(34, 64, 34);
    for p in [at49, corner, at48] {
        placed(&mut g, p, DESK);
    }
    // 范围里的另一种类型，按类型查时不算
    let other = IVec3::new(1, 64, 0);
    placed(&mut g, other, BURROW);
    let poi = &g.mobs.poi;
    let got: Vec<IVec3> = poi.in_range(|k| k == desk, P0, 48, Occupancy::Any).map(|r| r.pos).collect();
    assert_eq!(got, [at48], "按半径 48 查应只查到正好 48 格的那个");
    assert_eq!(poi.count_in_range(|k| k == desk, P0, 48, Occupancy::Any), 1, "个数应是 1");
}

/// 能力 mod-poi / 需求「按范围查」 / 场景「由近到远」
#[test]
fn 由近到远() {
    let (mut g, _r) = game();
    let desk = key(&g, DESK);
    let (near, mid, far) = (IVec3::new(0, 64, 3), IVec3::new(-10, 64, 0), IVec3::new(20, 64, 0));
    // 放的次序和远近不一样
    for p in [far, near, mid] {
        placed(&mut g, p, DESK);
    }
    assert!(claim(&mut g, near), "前提：3 格的那个应占得到，占了就满了");
    let poi = &g.mobs.poi;
    assert_eq!(poi.find_all_closest_first(|_| true, |_| true, P0, 48, Occupancy::HasSpace), [(desk, mid), (desk, far)], "有空位的由近到远应是 10 格的、20 格的");
    assert_eq!(poi.find_closest(|_| true, |_| true, P0, 48, Occupancy::HasSpace), Some(mid), "有空位的里最近的应是 10 格的");
    assert_eq!(poi.find_all_closest_first(|_| true, |_| true, P0, 48, Occupancy::IsOccupied), [(desk, near)], "有人占的应只有 3 格的");
    assert_eq!(poi.find_all_closest_first(|_| true, |_| true, P0, 48, Occupancy::Any), [(desk, near), (desk, mid), (desk, far)], "都行时应是 3、10、20 格的");
}

// ---------------- 离村庄多远 ----------------

/// 能力 mod-poi / 需求「离村庄多远」 / 场景「占了才算」
#[test]
fn 占了才算() {
    let (mut g, _r) = game();
    // 不属于 #minecraft:village 的，占了也不算
    let burrow = IVec3::new(2, 64, 0);
    placed(&mut g, burrow, BURROW);
    assert!(claim(&mut g, burrow), "前提：burrow 应占得到");
    placed(&mut g, P0, DESK);
    assert_eq!(g.mobs.poi.sections_to_village(P0), 7, "没人占时这个区段的距离应是 7");
    assert!(!g.mobs.poi.is_village(P0), "没人占时不应算在村庄里");
    assert!(claim(&mut g, P0), "前提：desk 应占得到");
    let poi = &g.mobs.poi;
    assert_eq!(poi.sections_to_village(P0), 0, "占了以后这个区段的距离应是 0");
    assert_eq!(poi.sections_to_village(P0 + IVec3::splat(16)), 1, "斜着隔一个区段的应是 1");
    assert_eq!(poi.sections_to_village(P0 + IVec3::X * 16 * 5), 5, "隔 5 个区段的应是 5");
    assert_eq!(poi.sections_to_village(P0 + IVec3::X * 16 * 6), 7, "隔 6 个区段的应是 7");
    assert!(poi.is_village(P0) && poi.is_village(P0 + IVec3::splat(16)), "距离 0 和 1 的应算在村庄里");
    assert!(!poi.is_village(P0 + IVec3::X * 16 * 2), "距离 2 的不应算在村庄里");
}

/// 能力 mod-poi / 需求「离村庄多远」 / 场景「放开就不算了」
#[test]
fn 放开就不算了() {
    let (mut g, _r) = game();
    placed(&mut g, P0, DESK);
    assert!(claim(&mut g, P0), "前提：desk 应占得到");
    assert_eq!(g.mobs.poi.sections_to_village(P0), 0, "前提：占着时距离是 0");
    let _ = g.mobs.poi.release(P0);
    assert!(!g.mobs.poi.is_village(P0), "放开以后不应算在村庄里");
    assert_eq!(g.mobs.poi.sections_to_village(P0), 6, "放开以后这个区段的距离应是 6");
    assert_eq!(g.mobs.poi.sections_to_village(P0 + IVec3::X * 16 * 6), 7, "从来不在 5 以内的应还是 7");
}

// ---------------- 随世界存档 ----------------

/// 能力 mod-poi / 需求「随世界存档」 / 场景「位置坏了」
#[test]
fn 位置坏了() {
    let (mut g, _r) = game();
    let saved = |pos| PackedPoi { pos, ty: DESK.into(), free_tickets: 0 };
    let broken = IVec3::new(0, i32::MAX, 0);
    g.mobs.poi.unpack([saved(broken), saved(P0)]);
    assert_eq!(g.mobs.poi.type_at(broken), None, "坏的那条不应在");
    assert_eq!(g.mobs.poi.type_at(P0), Some(key(&g, DESK)), "好的那条应还在");
    assert_eq!(g.mobs.poi.free_tickets(P0), 0, "好的那条应还是被占着");
}
