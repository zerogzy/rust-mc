//! block-behavior 能力在 sim 层的场景测试（openspec 变更 mod-registry，任务 7.2，
//! 规格 `openspec/specs/block-behavior/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖：「右键模组方块」5 个、「放置模组方块」4 个、「邻居变化」3 个、「放下和移除」2 个、
//! 「行为方法直接改世界」2 个、「随机刻」2 个、「计划刻」前 2 个、「外形、遮挡和挡光在注册时定下」里的 3 个走路场景。
//! 「计划刻随存档」在 client（`crates/client/src/scenario_block_behavior.rs`），
//! 「不遮挡的方块不剔除邻居的面」在 world（`crates/world/tests/scenario_block_behavior.rs`）。
//!
//! 约定（design.md D13）：
//! - 用 `modtest::Game`（测试世界 `Flat`：y < 64 是石头，其余空气；玩家站在 (0.5, 64, 0.5)），
//!   测试模组 `rmc_test_a` 的方块由 `Game::new` 先装进全局注册表；
//! - 测试方块的每次调用记进本线程的 `modtest::calls()`，每个测试开头 `clear_calls()`；
//! - 测试自己定义的模组（取消右键、记下放置事件、交出命令）的处理器要记东西时写进 `thread_local!`；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::{Call, Game, RulesDir, block, calls, clear_calls, stack, toggle_also_sets, toggle_set_with_limit};
use sim::hooks::{BreakBlock, Cmd, ModDef, PlaceBlock, Prio, Registrar, UseItemOn};
use sim::level::View;
use sim::place::{UP, W};
use sim::player::Keys;
use std::cell::RefCell;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 玩家站的地方（右键、放置、挖的场景）：规格没说玩家站在哪，`Game` 默认站在 (0.5,64,0.5)，正好占着 (0,64,0)、(0,65,0)，
/// 往那里放方块会被玩家自己挡住；挪到 (2.5,64,2.5)，不占场景里用到的任何一格，离它们也在够得着的距离内。
/// 走路的场景照规格站回 (0.5,64,0.5)（见 [`face_east`]）。
const STAND: DVec3 = DVec3::new(2.5, 64.0, 2.5);

/// 用这组模组建一局（测试模组 `rmc_test_a` 由 `Game::new` 装进全局），玩家挪到 [`STAND`]。规则目录随返回值一起活着。
fn game(mods: &[&ModDef]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(mods, rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = STAND;
    g.player.old_pos = STAND;
    (g, rules)
}

/// 方块状态的名字（带属性），方便断言失败时看。
fn full(id: BlockId) -> String {
    reg().full_name(id)
}

/// 按带属性的名字取方块状态，查不到直接失败。
fn state(name: &str) -> BlockId {
    modtest::install_test_mods();
    reg().parse(name).unwrap_or_else(|| panic!("注册表里查不到方块状态 {name}"))
}

/// `name` 方块、布尔属性 `prop` 取 `v` 的状态（不依赖默认值是什么）。
fn with_bool(name: &str, prop: &str, v: bool) -> BlockId {
    reg().with_bool(block(name), prop, v)
}

/// 这一格的布尔属性 `prop` 的值；这一格不是 `name` 方块时直接失败。
fn prop(g: &Game, p: IVec3, name: &str, key: &str) -> bool {
    let id = g.world.block(p);
    assert_eq!(reg().block(id).name, name, "{p} 应是 {name}，实际是 {}", full(id));
    match reg().get(id, key) {
        Some("true") => true,
        Some("false") => false,
        v => panic!("{p} 的属性 {key} 应是 true 或 false，实际是 {v:?}"),
    }
}

/// 一个方块顶面的中心（右键顶面时点到的点）。
fn top(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)
}

/// 主手里的 (物品, 数量)。
fn held(g: &Game) -> Option<(BlockId, u8)> {
    g.held.clone().map(|s| (s.id, s.count))
}

/// 用完把 `toggle_also_sets` 设回 None（断言失败时也设回，免得影响同一线程后面的测试）。
struct ResetToggleAlso;

impl Drop for ResetToggleAlso {
    fn drop(&mut self) {
        toggle_also_sets(None);
    }
}

// ---------------- 右键模组方块 ----------------

/// 在 (0,64,0) 放一个 `on` 为假的 toggle。
fn toggle_off_at_p0(g: &Game) {
    g.world.set(P0, with_bool("rmc_test_a:toggle", "on", false));
    assert!(!prop(g, P0, "rmc_test_a:toggle", "on"), "前提：on 为假");
}

// block-behavior / 右键模组方块 / 空手右键
#[test]
fn 空手右键() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    toggle_off_at_p0(&g);
    g.right_click(P0, UP, top(P0));
    assert!(prop(&g, P0, "rmc_test_a:toggle", "on"), "空手右键后 on 应变成真");
}

// block-behavior / 右键模组方块 / 拿着方块右键，方块的反应优先
#[test]
fn 拿着方块右键方块的反应优先() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    toggle_off_at_p0(&g);
    let dirt = stack("minecraft:dirt", 64);
    g.held = Some(dirt.clone());
    g.right_click(P0, UP, top(P0));
    assert!(prop(&g, P0, "rmc_test_a:toggle", "on"), "on 应变成真");
    let above = g.world.block(P0 + IVec3::Y);
    assert_eq!(above, AIR, "(0,65,0) 应还是空气，实际是 {}", full(above));
    assert_eq!(held(&g), Some((dirt.id, 64)), "手里应还是 64 个泥土");
}

// block-behavior / 右键模组方块 / 潜行时拿着东西跳过方块的反应
#[test]
fn 潜行时拿着东西跳过方块的反应() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    toggle_off_at_p0(&g);
    let dirt = stack("minecraft:dirt", 64);
    g.held = Some(dirt.clone());
    g.sneak(true);
    g.right_click(P0, UP, top(P0));
    assert!(!prop(&g, P0, "rmc_test_a:toggle", "on"), "潜行时 on 应还是假");
    let above = g.world.block(P0 + IVec3::Y);
    assert_eq!(above, block("minecraft:dirt"), "(0,65,0) 应是泥土，实际是 {}", full(above));
    assert_eq!(held(&g), Some((dirt.id, 63)), "手里应剩 63 个泥土");
}

fn cancel_use_item_on(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, _| ev.cancel = true);
}
const CANCEL_USE: ModDef = ModDef { id: "rmc_test_cancel_use", deps: &[], init: cancel_use_item_on };

// block-behavior / 右键模组方块 / 事件取消在前
#[test]
fn 事件取消在前() {
    clear_calls();
    let (mut g, _r) = game(&[&CANCEL_USE]);
    toggle_off_at_p0(&g);
    let f = g.right_click(P0, UP, top(P0));
    assert!(f.cancelled, "处理器取消了右键方块事件，right_click 应报告被取消");
    assert!(!prop(&g, P0, "rmc_test_a:toggle", "on"), "事件被取消，on 应还是假");
}

// block-behavior / 右键模组方块 / use_item_on 自己处理
#[test]
fn use_item_on自己处理() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    let before = block("rmc_test_a:keyhole");
    g.world.set(P0, before);
    let was = prop(&g, P0, "rmc_test_a:keyhole", "locked");
    let diamond = stack("minecraft:diamond", 5);
    g.held = Some(diamond.clone());
    g.right_click(P0, UP, top(P0));
    assert_eq!(prop(&g, P0, "rmc_test_a:keyhole", "locked"), !was, "locked 应取反");
    assert_eq!(held(&g), Some((diamond.id, 5)), "手里应还是 5 个钻石");
}

// ---------------- 放置模组方块 ----------------

/// 玩家手拿 `n` 个 `item`，对着 (0,63,0) 石头的顶面右键。
fn place_on_stone(g: &mut Game, item: &str, n: u8) {
    let ground = IVec3::new(0, 63, 0);
    assert_eq!(g.world.block(ground), STONE, "前提：(0,63,0) 是石头");
    g.held = Some(stack(item, n));
    g.right_click(ground, UP, top(ground));
}

// block-behavior / 放置模组方块 / 按点到的面定状态
#[test]
fn 按点到的面定状态() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    place_on_stone(&mut g, "rmc_test_a:facing", 1);
    let got = g.world.block(P0);
    assert_eq!(got, state("rmc_test_a:facing[facing=up]"), "(0,64,0) 应是 rmc_test_a:facing[facing=up]，实际是 {}", full(got));
}

// block-behavior / 放置模组方块 / 放不了
#[test]
fn 放不了() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    let picky = stack("rmc_test_a:picky", 5);
    place_on_stone(&mut g, "rmc_test_a:picky", 5);
    let got = g.world.block(P0);
    assert_eq!(got, AIR, "(0,64,0) 应还是空气，实际是 {}", full(got));
    assert_eq!(held(&g), Some((picky.id, 5)), "手里应还是 5 个");
}

thread_local! {
    /// 放置事件里看到的方块状态。
    static PLACED: RefCell<Vec<BlockId>> = const { RefCell::new(Vec::new()) };
}

fn record_place(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, _| PLACED.with(|l| l.borrow_mut().push(ev.state)));
}
const RECORD_PLACE: ModDef = ModDef { id: "rmc_test_record_place", deps: &[], init: record_place };

// block-behavior / 放置模组方块 / 放置事件看到的状态
#[test]
fn 放置事件看到的状态() {
    clear_calls();
    PLACED.with(|l| l.borrow_mut().clear());
    let (mut g, _r) = game(&[&RECORD_PLACE]);
    place_on_stone(&mut g, "rmc_test_a:facing", 1);
    let seen = PLACED.with(|l| l.borrow().clone());
    let want = state("rmc_test_a:facing[facing=up]");
    assert_eq!(seen, vec![want], "放置事件应触发一次，看到的是 rmc_test_a:facing[facing=up]；实际：{:?}", seen.iter().map(|&s| full(s)).collect::<Vec<_>>());
}

// block-behavior / 放置模组方块 / 放好以后调 set_placed_by
#[test]
fn 放好以后调set_placed_by() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    place_on_stone(&mut g, "rmc_test_a:facing", 1);
    let got: Vec<(IVec3, BlockId)> = calls()
        .into_iter()
        .filter_map(|c| if let Call::SetPlacedBy { block: "facing", pos, state } = c { Some((pos, state)) } else { None })
        .collect();
    let want = state("rmc_test_a:facing[facing=up]");
    assert_eq!(got, vec![(P0, want)], "set_placed_by 应在 (0,64,0) 被调用 1 次，记下 rmc_test_a:facing[facing=up]；实际：{:?}", got.iter().map(|&(p, s)| (p, full(s))).collect::<Vec<_>>());
}

// ---------------- 邻居变化 ----------------

// block-behavior / 邻居变化 / 按邻居改状态
#[test]
fn 按邻居改状态() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    g.world.set(P0, with_bool("rmc_test_a:watcher", "covered", false));
    let dirt = stack("minecraft:dirt", 1);
    let up = P0 + IVec3::Y;
    assert_eq!(g.place(dirt.id, P0).map(|(p, _)| p), Some(up), "泥土应放在 (0,65,0)");
    assert_eq!(g.world.block(up), block("minecraft:dirt"), "(0,65,0) 应是泥土");
    assert!(prop(&g, P0, "rmc_test_a:watcher", "covered"), "放下泥土后 covered 应是真");
    assert!(g.dig(up), "应能挖掉 (0,65,0) 的泥土");
    assert_eq!(g.world.block(up), AIR, "(0,65,0) 应已挖掉");
    assert!(!prop(&g, P0, "rmc_test_a:watcher", "covered"), "挖掉泥土后 covered 应是假");
}

// block-behavior / 邻居变化 / 返回空气就拆掉
#[test]
fn 返回空气就拆掉() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    let up = P0 + IVec3::Y;
    g.world.set(P0, block("minecraft:dirt"));
    g.world.set(up, block("rmc_test_a:needs_floor"));
    assert!(g.dig(P0), "应能挖掉 (0,64,0) 的泥土");
    assert_eq!(g.world.block(P0), AIR, "(0,64,0) 应已挖掉");
    let got = g.world.block(up);
    assert_eq!(got, AIR, "(0,65,0) 应变成空气，实际是 {}", full(got));
}

// block-behavior / 邻居变化 / neighbor_changed 带位置
#[test]
fn neighbor_changed带位置() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    g.world.set(P0, block("rmc_test_a:watcher"));
    let east = IVec3::new(1, 64, 0);
    let dirt = stack("minecraft:dirt", 1);
    assert_eq!(g.place(dirt.id, IVec3::new(1, 63, 0)).map(|(p, _)| p), Some(east), "泥土应放在 (1,64,0)");
    let from: Vec<IVec3> = calls()
        .into_iter()
        .filter_map(|c| if let Call::NeighborChanged { block: "watcher", pos: P0, from } = c { Some(from) } else { None })
        .collect();
    assert!(from.contains(&east), "(0,64,0) 的 watcher 的 neighbor_changed 记录里应有 (1,64,0)，实际：{from:?}");
}

// ---------------- 放下和移除 ----------------

/// 处理器在挖掉这一格时交出"把 (0,64,0) 换成 watcher"。
const DIG_AT: IVec3 = IVec3::new(3, 64, 0);

fn set_watcher_on_break(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, ctx| {
        if ev.pos == DIG_AT {
            ctx.cmd(Cmd::SetBlock(P0, block("rmc_test_a:watcher")));
        }
    });
}
const CMD_WATCHER: ModDef = ModDef { id: "rmc_test_cmd_watcher", deps: &[], init: set_watcher_on_break };

// block-behavior / 放下和移除 / 命令放的也调 on_place
//
// 规格没说是哪个事件交出的命令；sim 里能当场执行方块命令的是 `Edits` 里触发的事件，这里用玩家挖一格触发的破坏方块事件。
#[test]
fn 命令放的也调on_place() {
    clear_calls();
    let (mut g, _r) = game(&[&CMD_WATCHER]);
    g.world.set(DIG_AT, block("minecraft:dirt"));
    assert_eq!(g.world.block(P0), AIR, "前提：(0,64,0) 原来是空气");
    assert!(g.dig(DIG_AT), "应能挖掉 (3,64,0)");
    assert_eq!(reg().block(g.world.block(P0)).name, "rmc_test_a:watcher", "命令应把 (0,64,0) 换成 watcher");
    let got: Vec<(IVec3, BlockId)> =
        calls().into_iter().filter_map(|c| if let Call::OnPlace { block: "watcher", pos, old } = c { Some((pos, old)) } else { None }).collect();
    assert_eq!(got, vec![(P0, AIR)], "on_place 应在 (0,64,0) 被调用 1 次，原来的状态是空气；实际：{:?}", got.iter().map(|&(p, s)| (p, full(s))).collect::<Vec<_>>());
}

/// toggle 的 affect_neighbors_after_removal 被调了几次。
fn removals() -> usize {
    calls().iter().filter(|c| matches!(c, Call::AffectNeighborsAfterRemoval { block: "toggle", .. })).count()
}

// block-behavior / 放下和移除 / 拆掉调 affect_neighbors_after_removal
#[test]
fn 拆掉调affect_neighbors_after_removal() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    toggle_off_at_p0(&g);
    g.right_click(P0, UP, top(P0));
    assert!(prop(&g, P0, "rmc_test_a:toggle", "on"), "右键一次后 on 应是真");
    g.right_click(P0, UP, top(P0));
    assert!(!prop(&g, P0, "rmc_test_a:toggle", "on"), "右键两次后 on 应是假");
    assert_eq!(removals(), 0, "右键只改了状态，不应调 affect_neighbors_after_removal");
    assert!(g.dig(P0), "应能挖掉 toggle");
    assert_eq!(g.world.block(P0), AIR, "(0,64,0) 应已挖掉");
    assert_eq!(removals(), 1, "affect_neighbors_after_removal 应只记下 1 次");
}

// ---------------- 行为方法直接改世界 ----------------

// block-behavior / 行为方法直接改世界 / 改的方块邻居收到更新
#[test]
fn 改的方块邻居收到更新() {
    clear_calls();
    let _reset = ResetToggleAlso;
    let (mut g, _r) = game(&[]);
    toggle_off_at_p0(&g);
    let up = P0 + IVec3::Y;
    let watcher = IVec3::new(1, 65, 0);
    g.world.set(watcher, block("rmc_test_a:watcher"));
    toggle_also_sets(Some((up, STONE)));
    g.right_click(P0, UP, top(P0));
    let got = g.world.block(up);
    assert_eq!(got, STONE, "(0,65,0) 应是石头，实际是 {}", full(got));
    let dirs: Vec<usize> = calls()
        .into_iter()
        .filter_map(|c| if let Call::UpdateShape { block: "watcher", pos, dir, neighbor: STONE } = c { (pos == watcher).then_some(dir) } else { None })
        .collect();
    assert!(dirs.contains(&W), "(1,65,0) 的 watcher 应收到来自西边（-x）、新状态是石头的 update_shape；实际收到的方向：{dirs:?}");
}

// block-behavior / 行为方法直接改世界 / 播放声音
#[test]
fn 播放声音() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    toggle_off_at_p0(&g);
    g.right_click(P0, UP, top(P0));
    let name = "minecraft:block.wooden_door.open";
    let got: Vec<DVec3> = g.sounds().into_iter().filter(|(n, _)| n == name).map(|(_, p)| p).collect();
    assert_eq!(got.len(), 1, "应有一条 {name}：{:?}", g.sounds());
    assert!((got[0] - DVec3::new(0.5, 64.5, 0.5)).length() < 1e-9, "{name} 的位置应是 (0.5,64.5,0.5)，实际是 {:?}", got[0]);
}

// ---------------- 换态触发间接形状更新 ----------------

/// 右键 (0,64,0) 的 toggle，驱动远处的写入，只留下这次交互的调用记录。
fn set_with_shape_limit(g: &mut Game, pos: IVec3, state: BlockId, flags: u32, limit: u32) {
    let _reset = ResetToggleAlso;
    toggle_off_at_p0(g);
    clear_calls();
    toggle_set_with_limit(Some((pos, state, flags, limit)));
    g.right_click(P0, UP, top(P0));
    assert_eq!(g.world.block(pos), state, "标志 {flags}、深度 {limit} 的写入应生效");
}

// block-behavior / 换态触发间接形状更新 / 同种方块换态
#[test]
fn 同种方块换态() {
    let (mut g, _r) = game(&[]);
    let pos = IVec3::new(8, 64, 0);
    let east = pos + IVec3::X;
    let old = with_bool("rmc_test_a:watcher", "covered", false);
    let new = with_bool("rmc_test_a:watcher", "covered", true);
    g.world.set(pos, old);
    g.world.set(east, old);

    set_with_shape_limit(&mut g, pos, new, 35, 512);

    let shapes: Vec<_> = calls()
        .into_iter()
        .filter(|c| matches!(c, Call::IndirectShape { .. } | Call::UpdateShape { block: "watcher", .. }))
        .collect();
    assert_eq!(
        shapes,
        vec![
            Call::IndirectShape { pos, state: old, current: new, flags: 2, limit: 511 },
            Call::UpdateShape { block: "watcher", pos: east, dir: W, neighbor: new },
            Call::IndirectShape { pos, state: new, current: new, flags: 2, limit: 511 },
        ],
        "应依次发起旧态间接、新态直接、新态间接更新"
    );
}

// block-behavior / 换态触发间接形状更新 / 深度和已知形状
#[test]
fn 深度和已知形状() {
    let watcher = IVec3::new(8, 64, 0);
    let above = watcher + IVec3::Y;
    // 侧面的 watcher 只会看到下方 watcher 的换态，不与新放的石头相邻。
    let side = watcher + IVec3::X;
    let replace = watcher + IVec3::Z * 4;

    for (flags, limit, updates_shapes) in [(2, 1, true), (2, 0, false), (18, 512, false)] {
        let (mut g, _r) = game(&[]);
        let uncovered = with_bool("rmc_test_a:watcher", "covered", false);
        g.world.set(watcher, uncovered);
        g.world.set(side, uncovered);
        g.world.set(replace, uncovered);
        assert_eq!(g.world.block(above), AIR, "前提：观察方块上方是空气");

        set_with_shape_limit(&mut g, above, STONE, flags, limit);

        assert_eq!(
            prop(&g, watcher, "rmc_test_a:watcher", "covered"),
            updates_shapes,
            "标志 {flags}、深度 {limit} 应决定下方 watcher 是否换态"
        );
        let shapes: Vec<_> = calls()
            .into_iter()
            .filter(|c| matches!(c, Call::IndirectShape { .. } | Call::UpdateShape { block: "watcher", .. }))
            .collect();
        let expected = if updates_shapes {
            vec![Call::UpdateShape { block: "watcher", pos: watcher, dir: UP, neighbor: STONE }]
        } else {
            vec![]
        };
        assert_eq!(shapes, expected, "标志 {flags}、深度 {limit} 时，下方 watcher 不应再发起形状更新");

        set_with_shape_limit(&mut g, replace, STONE, flags, limit);

        let indirect: Vec<_> = calls().into_iter().filter(|c| matches!(c, Call::IndirectShape { .. })).collect();
        let expected = if updates_shapes {
            vec![Call::IndirectShape { pos: replace, state: uncovered, current: STONE, flags: 2, limit: 0 }]
        } else {
            vec![]
        };
        assert_eq!(indirect, expected, "标志 {flags}、深度 {limit} 时，只有深度 1 的写入应发起旧态间接更新");
    }
}

// block-behavior / 换态触发间接形状更新 / 阶梯红石线
#[test]
fn 阶梯红石线() {
    let lower = IVec3::new(8, 64, 0);
    let step = lower + IVec3::X;
    let upper = step + IVec3::Y;
    let floor = lower - IVec3::Y;

    for (flags, keeps_up) in [(2, false), (2 | 128, true)] {
        let (mut g, _r) = game(&[]);
        let lower_wire = state("minecraft:redstone_wire[east=up,north=none,power=0,south=none,west=side]");
        let upper_wire = state("minecraft:redstone_wire[east=side,north=none,power=0,south=none,west=side]");
        g.world.set(floor, STONE);
        g.world.set(step, STONE);
        g.world.set(lower, lower_wire);
        g.world.set(upper, upper_wire);
        assert_eq!(g.world.block(lower), lower_wire, "前提：下层线向东向上连接");
        assert_eq!(g.world.block(upper), upper_wire, "前提：上层线向西连接");

        set_with_shape_limit(&mut g, upper, AIR, flags, 512);

        assert_eq!(g.world.block(floor), STONE, "应保留下层线的支撑");
        assert_eq!(g.world.block(step), STONE, "应保留上层线的支撑");
        let got = g.world.block(lower);
        assert_eq!(reg().block(got).name, reg().block(lower_wire).name, "应保留下层线");
        assert_eq!(
            reg().get(got, "east") == Some("up"),
            keeps_up,
            "标志 {flags} 时下层线的 east 是否为 up，实际是 {}",
            full(got)
        );
    }
}

// block-behavior / 换态触发间接形状更新 / 放下即带电的红石线
#[test]
fn 放下即带电的红石线() {
    for dy in [0, 1] {
        let (mut g, _r) = game(&[]);
        let p = IVec3::new(8, 64, 0);
        let q = p + IVec3::new(1, dy, 0);
        g.world.set(p - IVec3::X, block("minecraft:redstone_block"));
        g.world.set(q - IVec3::Y, STONE);
        g.world.set(q, state("minecraft:redstone_wire[east=none,north=side,power=0,south=side,west=none]"));
        assert_eq!(reg().get(g.world.block(q), "west"), Some("none"));
        let wire = if dy == 0 {
            state("minecraft:redstone_wire[east=side,north=none,power=0,south=none,west=side]")
        } else {
            state("minecraft:redstone_wire[east=up,north=none,power=0,south=none,west=side]")
        };
        // 外层不发形状更新，只有放下当场带电的内层写入会发。
        let _reset = ResetToggleAlso;
        toggle_off_at_p0(&g);
        toggle_set_with_limit(Some((p, wire, 18, 0)));
        g.right_click(P0, UP, top(P0));
        assert_eq!(reg().get(g.world.block(p), "power"), Some("15"));
        assert_eq!(reg().get(g.world.block(q), "west"), Some("side"), "高差 {dy}");
        assert_eq!(reg().get(g.world.block(q), "power"), Some("14"));
    }
}

// block-behavior / 换态触发间接形状更新 / 阶梯红石线
#[test]
fn 新放的下层线向上补接() {
    let (mut g, _r) = game(&[]);
    let p = IVec3::new(8, 64, 0);
    let q = p + IVec3::X + IVec3::Y;
    g.world.set(q - IVec3::Y, STONE);
    g.world.set(q, state("minecraft:redstone_wire[east=none,north=side,power=0,south=side,west=none]"));
    assert_eq!(reg().get(g.world.block(q), "west"), Some("none"));
    // 旧态为空气，且两条线都不带电，只有新态间接更新能接上斜上方的线。
    let wire = state("minecraft:redstone_wire[east=up,north=none,power=0,south=none,west=side]");
    set_with_shape_limit(&mut g, p, wire, 2, 1);
    assert_eq!(reg().get(g.world.block(q), "west"), Some("side"));
}

// block-behavior / 换态触发间接形状更新 / 深度和已知形状
#[test]
fn 间接回调反复写入() {
    for raw in [false, true] {
        std::thread::Builder::new().stack_size(8 * 1024 * 1024).spawn(move || {
            let (mut g, _r) = game(&[]);
            let id = with_bool("rmc_test_a:flipper", "raw", raw);
            clear_calls();
            let mut e = sim::place::Edits::new(&g.world, &mut g.lv);
            e.set(P0, id);
            let (count, depth, bytes) = modtest::flip_stats();
            eprintln!("直接用 edits = {raw}，回调 {count} 次，最深 {depth} 层，栈用量 {bytes} 字节");
            assert_eq!(depth, 512);
            assert!((512..=200_000).contains(&count));
            assert!((1..=2 * 1024 * 1024).contains(&bytes));
            // 每次回调都写入，包括到达层数上限和耗尽预算的那一次。
            assert_eq!(e.get(P0), reg().with_bool(id, "on", reg().is(id, "on", "true") ^ (count % 2 == 1)));
        }).unwrap().join().unwrap();
    }
}

// block-behavior / 换态触发间接形状更新 / 深度和已知形状
#[test]
fn 直接形状更新传满五百一十二格() {
    std::thread::Builder::new().stack_size(8 * 1024 * 1024).spawn(|| {
        let (mut g, _r) = game(&[]);
        let off = with_bool("rmc_test_a:follower", "on", false);
        let on = reg().with_bool(off, "on", true);
        let p = IVec3::new(8, 64, 0);
        for x in 0..=513 {
            g.world.set(p + IVec3::X * x, off);
        }
        set_with_shape_limit(&mut g, p, on, 2, 512);
        for x in 1..=512 {
            assert_eq!(g.world.block(p + IVec3::X * x), on, "向东第 {x} 格");
        }
        assert_eq!(g.world.block(p + IVec3::X * 513), off);
    }).unwrap().join().unwrap();
}

// block-behavior / 放下和移除 / 移除回调替换原位时破坏失败
#[test]
fn 移除回调替换原位() {
    fn register(r: &mut Registrar) {
        r.on::<sim::hooks::BlockBroken>(Prio::Normal, |ev, ctx| {
            if ev.pos == P0 {
                ctx.cmd(Cmd::SetBlock(DIG_AT, STONE));
            }
        });
    }
    const BROKEN: ModDef = ModDef { id: "rmc_test_broken", deps: &[], init: register };
    for replace in [false, true] {
        let (mut g, _r) = game(&[&BROKEN]);
        g.world.set(P0, with_bool("rmc_test_a:replace_on_removal", "replace", replace));
        assert_eq!(g.world.block(DIG_AT), AIR);
        clear_calls();
        g.right_click(P0, UP, top(P0));
        assert_eq!(calls(), vec![Call::Destroyed(!replace)]);
        assert_eq!(g.world.block(P0), if replace { STONE } else { AIR });
        assert_eq!(g.world.block(DIG_AT), if replace { AIR } else { STONE });
    }
}

// ---------------- 随机刻 ----------------

/// 玩家所在区块里、不和地面重叠的区段：y 80..96。
const SECTION: IVec3 = IVec3::new(0, 5, 0);

fn random_ticks(name: &'static str) -> Vec<IVec3> {
    calls().into_iter().filter_map(|c| if let Call::RandomTick { block, pos } = c { (block == name).then_some(pos) } else { None }).collect()
}

// block-behavior / 随机刻 / 整个区段都是随机刻方块
#[test]
fn 整个区段都是随机刻方块() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    let ticker = block("rmc_test_a:ticker");
    g.fill_section(SECTION, ticker);
    assert_eq!(g.world.block(IVec3::new(7, 88, 9)), ticker, "前提：区段里填满了 ticker");
    g.tick(10);
    let got = random_ticks("ticker");
    assert_eq!(got.len(), 30, "推进 10 刻，random_tick 应一共被调用 30 次");
    let lo = SECTION * 16;
    assert!(got.iter().all(|p| p.cmpge(lo).all() && p.cmplt(lo + 16).all()), "random_tick 的位置都应在区段里：{got:?}");
}

// block-behavior / 随机刻 / 没标明的不调
#[test]
fn 没标明的不调() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    let watcher = block("rmc_test_a:watcher");
    g.fill_section(SECTION, watcher);
    assert_eq!(g.world.block(IVec3::new(7, 88, 9)), watcher, "前提：区段里填满了 watcher");
    g.tick(10);
    assert_eq!(random_ticks("watcher"), Vec::<IVec3>::new(), "没标明随机刻的 watcher 不应被调 random_tick");
}

// ---------------- 计划刻 ----------------

/// 在第 100 刻对着 (0,63,0) 石头的顶面放下 delay（放在 (0,64,0)）。
fn place_delay_at_100(g: &mut Game) {
    g.lv.time = 100;
    let delay = stack("rmc_test_a:delay", 1);
    assert_eq!(g.place(delay.id, IVec3::new(0, 63, 0)).map(|(p, _)| p), Some(P0), "delay 应放在 (0,64,0)");
    assert_eq!(reg().block(g.world.block(P0)).name, "rmc_test_a:delay", "(0,64,0) 应是 delay");
    let placed = calls().iter().filter(|c| matches!(c, Call::OnPlace { block: "delay", pos: P0, .. })).count();
    assert_eq!(placed, 1, "前提：delay 的 on_place 被调用 1 次（排下计划刻）");
}

fn ticks() -> Vec<u64> {
    calls().into_iter().filter_map(|c| if let Call::Tick { block: "delay", pos: P0, time } = c { Some(time) } else { None }).collect()
}

// block-behavior / 计划刻 / 5 刻以后
#[test]
fn 五刻以后() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    place_delay_at_100(&mut g);
    g.tick(10);
    assert_eq!(ticks(), vec![105], "tick 应只被调用 1 次，记下的是第 105 刻");
}

// block-behavior / 计划刻 / 方块没了不调
#[test]
fn 方块没了不调() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    place_delay_at_100(&mut g);
    g.tick(2);
    assert!(g.dig(P0), "应能挖掉 delay");
    assert_eq!(g.world.block(P0), AIR, "(0,64,0) 应已挖掉");
    g.tick(10);
    assert_eq!(ticks(), Vec::<u64>::new(), "方块没了，tick 一次也不应被调用");
}

// ---------------- 外形、遮挡和挡光在注册时定下 ----------------

/// 玩家站回 (0.5,64,0.5)，朝 +x（原版 yaw 约定：0 朝 +z，-90 朝 +x）。
fn face_east(g: &mut Game) {
    let spawn = DVec3::new(0.5, 64.0, 0.5);
    g.player.pos = spawn;
    g.player.old_pos = spawn;
    g.player.y_rot = -90.0;
}

/// 一刻一刻地走 40 刻，每刻检查玩家的 x 小于 1；返回走完时的 x。
fn walk_never_past_1(g: &mut Game, keys: Keys) -> f64 {
    for t in 0..40 {
        g.walk(keys, 1);
        assert!(g.player.pos.x < 1.0, "第 {t} 刻玩家的 x 应小于 1，实际是 {}", g.player.pos.x);
    }
    g.player.pos.x
}

// block-behavior / 外形、遮挡和挡光在注册时定下 / 碰撞形状为空的状态能穿过
#[test]
fn 碰撞形状为空的状态能穿过() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    let at = IVec3::new(1, 64, 0);
    g.world.set(at, with_bool("rmc_test_a:toggle", "on", true));

    // 准星：从站在 (0.5,64,0.5) 的眼睛对着 (1,64,0) 的中心
    let eye = DVec3::new(0.5, 64.0 + 1.62, 0.5);
    let dir = at.as_dvec3() + DVec3::splat(0.5) - eye;
    let hit = sim::collide::pick_block(&g.world, eye, dir, 5.0);
    assert_eq!(hit.map(|h| h.pos), Some(at), "准星对着 (1,64,0) 时应选中这一格（轮廓是整格）");

    face_east(&mut g);
    g.walk(Keys { forward: true, ..Default::default() }, 40);
    assert!(g.player.pos.x > 2.0, "碰撞形状为空，玩家应走过了 x=2，实际 x = {}", g.player.pos.x);
}

// block-behavior / 外形、遮挡和挡光在注册时定下 / 碰撞形状挡住
#[test]
fn 碰撞形状挡住() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    g.world.set(IVec3::new(1, 64, 0), with_bool("rmc_test_a:toggle", "on", false));
    face_east(&mut g);
    let x = walk_never_past_1(&mut g, Keys { forward: true, ..Default::default() });
    // 排除"根本没走"：玩家应往 +x 走到了贴着方块的地方附近
    assert!(x > 0.6, "玩家应往 +x 走了，实际 x = {x}");
}

// block-behavior / 外形、遮挡和挡光在注册时定下 / 高出一格的碰撞
#[test]
fn 高出一格的碰撞() {
    clear_calls();
    let (mut g, _r) = game(&[]);
    g.world.set(IVec3::new(1, 64, 0), block("rmc_test_a:tall"));
    face_east(&mut g);
    let x = walk_never_past_1(&mut g, Keys { forward: true, jump: true, ..Default::default() });
    assert!(x > 0.6, "玩家应往 +x 走了，实际 x = {x}");
}
