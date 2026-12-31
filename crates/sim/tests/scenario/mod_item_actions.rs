//! mod-item-actions 能力在 sim 层的场景测试（openspec 变更 mod-item-actions，
//! 规格 `openspec/specs/mod-item-actions/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖（13 个）：「耐久和损坏」的后两个（没有耐久的物品、不会弄坏的掉法）、「模组物品当燃料」3 个、
//! 「模组方块的旋转和镜像」的前 3 个、「处理器里查放置状态」5 个。其余场景要走 client 的真实右键、
//! 提示框或轻松建造，不在这个文件。
//!
//! 约定：
//! - 用 `modtest::Game`（测试世界 `Flat`：y < 64 是石头，其余空气；玩家站在 (0.5,64,0.5)）；
//! - 处理器里的查询由本文件的 [`PROBE`] 做：测试先用 [`ask`] 写好要查什么、查完取不取消，再右键触发，
//!   用 [`answers`] 取结果。都记在本线程里，并行的测试互不干扰；每次触发都断言处理器恰好被调一次；
//! - 期望值一律来自规格。断言"没有结果"的测试，同时查一个应该有结果的作对照，免得查询一律没结果也能过。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, TEST_A, block, install_test_mods, stack};
use sim::hooks::{ModDef, Prio, Registrar, UseItemOn};
use sim::item_use::ItemUse;
use sim::level::View;
use sim::place::{Edits, UP, W};
use sim::player::{GameMode, Player};
use sim::rules::rules;
use sim::turn::{mirror_state, rotate_state};
use std::cell::{Cell, RefCell};
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 查询用的模组 ----------------

/// 处理器里要查的一样东西。
#[derive(Clone, Copy, Debug)]
enum Ask {
    /// 这个物品点在这次右键点到的地方，会放到哪一格、放成什么状态。
    Placement(BlockId),
    /// 这个方块状态在这一格站不站得住。
    Survives(BlockId, IVec3),
}

/// 查到的结果，和 [`Ask`] 一一对应。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Placement(Option<(IVec3, BlockId)>),
    Survives(bool),
}

thread_local! {
    static ASKS: RefCell<Vec<Ask>> = const { RefCell::new(Vec::new()) };
    static CANCEL: Cell<bool> = const { Cell::new(false) };
    static ANSWERS: RefCell<Vec<Answer>> = const { RefCell::new(Vec::new()) };
    static FIRED: Cell<u32> = const { Cell::new(0) };
}

/// 右键方块事件里照 [`ASKS`] 查一遍，记下结果；[`CANCEL`] 为真时取消这次右键。
fn init_probe(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        FIRED.with(|n| n.set(n.get() + 1));
        let hit = ev.hit();
        for a in ASKS.with(|l| l.borrow().clone()) {
            let got = match a {
                Ask::Placement(item) => Answer::Placement(ctx.placement(item, &hit, ev.actor, false)),
                Ask::Survives(state, pos) => Answer::Survives(ctx.survives(state, pos)),
            };
            ANSWERS.with(|l| l.borrow_mut().push(got));
        }
        if CANCEL.with(|c| c.get()) {
            ev.cancel = true;
        }
    });
}

static PROBE: ModDef = ModDef { id: "rmc_test_probe", deps: &[], init: init_probe };

/// 写好下一次右键要查什么、查完取不取消，清掉以前的结果。
fn ask(asks: &[Ask], cancel: bool) {
    ASKS.with(|l| *l.borrow_mut() = asks.to_vec());
    CANCEL.with(|c| c.set(cancel));
    ANSWERS.with(|l| l.borrow_mut().clear());
    FIRED.with(|n| n.set(0));
}

/// 上次 [`ask`] 以后查到的结果。处理器必须恰好被调过一次，每样都有结果。
fn answers() -> Vec<Answer> {
    assert_eq!(FIRED.with(|n| n.get()), 1, "前提：右键方块事件的处理器应恰好被调一次");
    let got = ANSWERS.with(|l| l.borrow().clone());
    assert_eq!(got.len(), ASKS.with(|l| l.borrow().len()), "前提：要查的每一样都应有结果");
    got
}

// ---------------- 辅助 ----------------

/// 孤立的石头放在这一格：离地一格，四周都是空气。
const LONE: IVec3 = IVec3::new(3, 65, 0);
/// [`LONE`] 西面外边那格，玩家（x 0.2～0.8）挡不着。
const BESIDE: IVec3 = IVec3::new(2, 65, 0);
/// 点在 [`LONE`] 西面的上半截。
const UPPER: DVec3 = DVec3::new(3.0, 65.75, 0.5);

/// 用 `rmc_test_a` 和 [`PROBE`] 建一局。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let g = Game::new(&[&TEST_A, &PROBE], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    (g, rules)
}

/// 建一局，摆好 [`LONE`] 这块石头，玩家朝东看着它。
fn game_with_lone_stone() -> (Game, RulesDir) {
    let (mut g, rules) = game();
    g.world.set(LONE, STONE);
    g.player.y_rot = -90.0;
    assert_eq!(g.world.block(BESIDE), AIR, "前提：要放的那格是空气");
    (g, rules)
}

/// 物品名字 → 背包编号。
fn item(name: &str) -> BlockId {
    install_test_mods();
    reg().item(name).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 按带属性的名字取方块状态，查不到直接失败。
fn state(name: &str) -> BlockId {
    install_test_mods();
    reg().parse(name).unwrap_or_else(|| panic!("注册表里查不到方块状态 {name}"))
}

/// 方块 `name` 的 `facing=north` 状态，确认真有这个属性值。
fn north(name: &str) -> BlockId {
    let s = state(&format!("{name}[facing=north]"));
    assert_eq!(reg().get(s, "facing"), Some("north"), "前提：{name} 有 facing=north");
    s
}

fn full(id: BlockId) -> String {
    reg().full_name(id)
}

/// 断言 `got` 就是 `from` 只把 `facing` 换成 `dir` 的状态。
fn assert_facing(got: BlockId, from: BlockId, dir: &str, what: &str) {
    assert_eq!(reg().get(got, "facing"), Some(dir), "{what}：应是 facing={dir}，实际 {}", full(got));
    assert_eq!(got, reg().with(from, "facing", dir), "{what}：除了 facing 别的都不该变，实际 {}", full(got));
}

fn survivor() -> Player {
    Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival)
}

/// 玩家周围 11×11×7 格的方块。
fn snapshot(g: &Game) -> Vec<(IVec3, BlockId)> {
    let mut out = Vec::new();
    for y in 61..68 {
        for z in -5..=5 {
            for x in -5..=5 {
                let p = IVec3::new(x, y, z);
                out.push((p, g.world.block(p)));
            }
        }
    }
    out
}

// ---------------- 耐久和损坏 ----------------

// mod-item-actions / 耐久和损坏 / 没有耐久的物品
#[test]
fn hurt_and_break_ignores_items_without_durability() {
    let pebbles = stack("rmc_test_a:pebble", 3);
    let player = survivor();
    let mut u = ItemUse::new(&player, Some(pebbles.clone()), false, false);
    assert!(!u.hurt_and_break(5), "没有耐久的物品不会坏，应返回 false");
    assert_eq!(u.stack(), Some(pebbles), "这一叠应不变");
}

// mod-item-actions / 耐久和损坏 / 不会弄坏的掉法
#[test]
fn hurt_without_breaking_stops_one_short() {
    let wand = stack("rmc_test_a:wand", 1);
    assert_eq!(wand.damage, 0, "前提：wand 是新的");
    let player = survivor();
    let mut u = ItemUse::new(&player, Some(wand.clone()), false, false);
    u.hurt_without_breaking(100);
    let left = u.stack().expect("物品应还在");
    assert_eq!((left.id, left.count, left.damage), (wand.id, 1, 2), "耐久 3 的 wand 最多损坏到 2");
}

// ---------------- 模组物品当燃料 ----------------

// mod-item-actions / 模组物品当燃料 / 写了燃烧刻数
#[test]
fn cooking_fuel_enters_rules() {
    let chip = item("rmc_test_a:coal_chip");
    assert_eq!(rules().fuel(chip), 300, "coal_chip 的燃烧时间");
    assert!(rules().fuels().contains(&chip), "coal_chip 应在燃料列表里");
}

// mod-item-actions / 模组物品当燃料 / 熔炉里烧 300 刻
#[test]
fn furnace_burns_coal_chip() {
    let (mut g, _rules) = game();
    let p = IVec3::new(3, 64, 0);
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.set(p, block("minecraft:furnace"));
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    let lit = |g: &Game| reg().get(g.world.block(p), "lit").expect("前提：这一格是熔炉，有 lit 属性") == "true";
    assert!(!lit(&g), "前提：刚放下的熔炉没点着");

    // 格子：0 原料、1 燃料、2 产物
    let be = g.lv.entities.get_mut(&p).expect("前提：熔炉应有方块实体");
    be.items[0] = Some(stack("minecraft:cobblestone", 64));
    be.items[1] = Some(stack("rmc_test_a:coal_chip", 1));

    let mut lit_ticks = 0;
    for _ in 0..400 {
        g.tick(1);
        lit_ticks += lit(&g) as u32;
    }
    assert!(lit_ticks > 0, "炉子应点着过");
    assert!(!lit(&g), "走完 400 刻应已经熄了（亮了 {lit_ticks} 刻）");
    let items = &g.lv.entities[&p].items;
    assert_eq!(items[2], Some(stack("minecraft:stone", 1)), "应产出 1 个石头，格子 {items:?}");
}

// mod-item-actions / 模组物品当燃料 / 没写的不能烧
#[test]
fn items_without_cooking_fuel_do_not_burn() {
    // 先取物品（会装测试模组的注册表），再碰 rules()：规则表照当时的注册表建
    let (pebble, coal) = (item("rmc_test_a:pebble"), item("minecraft:coal"));
    assert_eq!(rules().fuel(pebble), 0, "pebble 没写燃烧刻数");
    assert_eq!(rules().fuel(coal), 1600, "煤的燃烧时间不变");
}

// ---------------- 模组方块的旋转和镜像 ----------------
// mirror_state 的 axis：0 是东西镜像，2 是南北镜像。

// mod-item-actions / 模组方块的旋转和镜像 / 用行为的结果
#[test]
fn turner_uses_its_behaviour() {
    let n = north("rmc_test_a:turner");
    assert_facing(rotate_state(n, 1), n, "east", "顺时针转一下");
    assert_facing(mirror_state(n, 2), n, "south", "南北镜像");
    assert_facing(mirror_state(n, 0), n, "north", "东西镜像");
}

// mod-item-actions / 模组方块的旋转和镜像 / 没定义的不变
#[test]
fn facing_without_rotate_stays() {
    let n = north("rmc_test_a:facing");
    assert_facing(rotate_state(n, 1), n, "north", "顺时针转一下");
    assert_facing(mirror_state(n, 2), n, "north", "南北镜像");
}

// mod-item-actions / 模组方块的旋转和镜像 / 原版方块不变
#[test]
fn vanilla_stairs_still_rotate() {
    let n = north("minecraft:oak_stairs");
    assert_facing(rotate_state(n, 1), n, "east", "顺时针转一下");
}

// ---------------- 处理器里查放置状态 ----------------

// mod-item-actions / 处理器里查放置状态 / 查到的和真放的一样
#[test]
fn placement_query_matches_real_placement() {
    let (mut g, _rules) = game_with_lone_stone();
    let stairs = stack("minecraft:oak_stairs", 2);
    g.held = Some(stairs.clone());
    ask(&[Ask::Placement(stairs.id)], false);
    let fired = g.right_click(LONE, W, UPPER);
    assert!(!fired.cancelled, "前提：事件放行");

    let placed = g.world.block(BESIDE);
    assert!(reg().same_block(placed, stairs.id), "前提：楼梯真的放下去了，实际 {}", full(placed));
    assert_eq!(g.held.map(|s| s.count), Some(1), "前提：放下去用掉 1 个");
    assert_eq!(answers(), vec![Answer::Placement(Some((BESIDE, placed)))], "查到的格子和状态应同真放下去的一样（{}）", full(placed));
    assert_eq!(reg().get(placed, "half"), Some("top"), "点在上半截，half 应是 top");
}

// mod-item-actions / 处理器里查放置状态 / 模组方块问它的行为
#[test]
fn placement_query_asks_mod_behaviour() {
    let (mut g, _rules) = game_with_lone_stone();
    let widget = item("rmc_test_a:widget");
    // widget 是对照：同一个地方，行为没说不能放的模组方块有结果
    ask(&[Ask::Placement(item("rmc_test_a:picky")), Ask::Placement(widget)], true);
    g.right_click(LONE, W, UPPER);
    assert_eq!(
        answers(),
        vec![Answer::Placement(None), Answer::Placement(Some((BESIDE, block("rmc_test_a:widget"))))],
        "picky 应没有结果，对照的 widget 应有"
    );
}

// mod-item-actions / 处理器里查放置状态 / 站不住和不是方块的
#[test]
fn torch_in_air_and_stick() {
    let (mut g, _rules) = game_with_lone_stone();
    let torch = block("minecraft:torch");
    let air = IVec3::new(0, 80, 0);
    for d in [IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y] {
        assert_eq!(g.world.block(air + d), AIR, "前提：这一格、四周和下面都是空气");
    }
    // 对照：石头地面上的火把站得住
    let ground = IVec3::new(3, 64, 3);
    assert_eq!((g.world.block(ground), g.world.block(ground - IVec3::Y)), (AIR, STONE), "前提：对照的那格下面是石头");
    ask(&[Ask::Survives(torch, air), Ask::Survives(torch, ground), Ask::Placement(item("minecraft:stick"))], true);
    g.right_click(LONE, W, UPPER);
    assert_eq!(
        answers(),
        vec![Answer::Survives(false), Answer::Survives(true), Answer::Placement(None)],
        "依次是：悬空的火把站不住、地上的站得住、木棍没有结果"
    );
}

// mod-item-actions / 处理器里查放置状态 / 撞着玩家放不了
#[test]
fn placement_query_blocked_by_player() {
    let (mut g, _rules) = game();
    let stone = item("minecraft:stone");
    let under = IVec3::new(0, 63, 0);
    assert_eq!(g.player.pos, DVec3::new(0.5, 64.0, 0.5), "前提：玩家站在 (0,63,0) 上面");
    assert_eq!((g.world.block(under), g.world.block(under + IVec3::Y)), (STONE, AIR), "前提：脚下是石头，玩家占的那格是空气");
    ask(&[Ask::Placement(stone)], true);
    g.right_click(under, UP, DVec3::new(0.5, 64.0, 0.5));
    assert_eq!(answers(), vec![Answer::Placement(None)], "玩家占着那格，应没有结果");

    // 对照：点三格外的地面就有结果
    ask(&[Ask::Placement(stone)], true);
    g.right_click(IVec3::new(3, 63, 0), UP, DVec3::new(3.5, 64.0, 0.5));
    assert_eq!(answers(), vec![Answer::Placement(Some((IVec3::new(3, 64, 0), STONE)))], "玩家不挡的地方应有结果");
}

// mod-item-actions / 处理器里查放置状态 / 查询不改世界
#[test]
fn placement_query_leaves_world_alone() {
    let (mut g, _rules) = game_with_lone_stone();
    let stairs = stack("minecraft:oak_stairs", 2);
    g.held = Some(stairs.clone());
    let before = snapshot(&g);
    assert_eq!(before.len(), 11 * 11 * 7);
    assert!(before.contains(&(BESIDE, AIR)), "前提：要放的那格在比较的范围里");
    g.lv.events.clear();

    ask(&[Ask::Placement(stairs.id)], true);
    let fired = g.right_click(LONE, W, UPPER);
    assert!(fired.cancelled, "前提：处理器取消了这次右键");
    let got = answers();
    assert!(matches!(got[0], Answer::Placement(Some((BESIDE, _)))), "前提：真的查出了放置状态，实际 {got:?}");

    for ((p, old), (_, new)) in before.into_iter().zip(snapshot(&g)) {
        assert_eq!(new, old, "{p} 这一格不该变：原来 {}，现在 {}", full(old), full(new));
    }
    assert_eq!(g.held, Some(stairs), "手里的楼梯不该少");
    // 声音、掉落物、放下和碎掉的动静都走 lv.events，一条都不该有
    assert!(g.lv.events.is_empty(), "不该有声音和掉落物，实际 {:?}", g.lv.events);
}
