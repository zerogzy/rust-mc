//! mod-block-hooks 能力在 sim 层的场景测试（openspec 变更 vanilla-extra-iron-golem，specs/mod-block-hooks/spec.md）：
//! 底层的方块被放上时的回调、发射器怎么用一种物品。这个能力别的场景在 `mods/cc_system_devices`。
//!
//! 测试模组只登记回调，不注册东西；回调记进本线程的 [`PLACED`]、[`FIRED`]。期望值一律来自规格。

use glam::IVec3;
use modtest::commandhost::CommandGame;
use modtest::{Call, Game, RulesDir, block, calls, clear_calls, stack};
use sim::behavior::{BlockCtx, UPDATE_CLIENTS};
use sim::hooks::{BlockSource, ModDef, Registrar};
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::place::{E, Edits};
use std::cell::RefCell;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 测试模组 ----------------

thread_local! {
    /// 放上时的回调：(新状态, 位置, 原来的方块, 调的时候这一格是什么)。
    static PLACED: RefCell<Vec<(BlockId, IVec3, BlockId, BlockId)>> = const { RefCell::new(Vec::new()) };
    /// 发射器的回调：(哪个发射器, 物品名, 个数)。
    static FIRED: RefCell<Vec<(BlockSource, &'static str, u8)>> = const { RefCell::new(Vec::new()) };
}

const PUMPKIN: &str = "minecraft:carved_pumpkin";

/// 记下雕刻南瓜被放上；TNT 在前面空着时放成金块，不然没用成；木棍换成一个桶。
static RECORDER: ModDef = ModDef { id: "rmc_test_hooks", deps: &[], init: init_recorder };

fn init_recorder(r: &mut Registrar) {
    r.on_place_block(PUMPKIN, record);
    r.dispense_behavior("minecraft:tnt", gild);
    r.dispense_behavior("minecraft:stick", swap);
}

fn record(c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
    let now = c.get(pos);
    PLACED.with(|l| l.borrow_mut().push((state, pos, old, now)));
}

fn note(from: BlockSource, s: Stack) {
    FIRED.with(|l| l.borrow_mut().push((from, s.name(), s.count)));
}

fn gild(c: &mut BlockCtx, from: BlockSource, s: Stack) -> Result<Slot, ()> {
    note(from, s);
    if c.get(from.target()) != AIR {
        return Err(());
    }
    c.set(from.target(), block("gold_block"));
    Ok(None)
}

fn swap(_c: &mut BlockCtx, from: BlockSource, s: Stack) -> Result<Slot, ()> {
    note(from, s);
    Ok(Some(stack("bucket", 1)))
}

/// 雕刻南瓜一放上就悄悄换成空气（不通知邻居）。
static REMOVER: ModDef = ModDef { id: "rmc_test_remover", deps: &[], init: init_remover };

fn init_remover(r: &mut Registrar) {
    r.on_place_block(PUMPKIN, remove);
}

fn remove(c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
    record(c, state, pos, old);
    c.set_block(pos, AIR, UPDATE_CLIENTS);
}

/// 登记了没有的方块、没有的物品。
static NO_BLOCK: ModDef = ModDef { id: "rmc_test_no_block", deps: &[], init: init_no_block };
static NO_ITEM: ModDef = ModDef { id: "rmc_test_no_item", deps: &[], init: init_no_item };

fn init_no_block(r: &mut Registrar) {
    r.on_place_block("minecraft:no_such_block", record);
}

fn init_no_item(r: &mut Registrar) {
    r.dispense_behavior("minecraft:no_such_item", swap);
}

// ---------------- 辅助 ----------------

/// 装了 `mods` 的一局，记录都清空。规则目录随返回值一起活着。
fn game(mods: &[&ModDef]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let g = Game::new(mods, rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    PLACED.with(|l| l.borrow_mut().clear());
    FIRED.with(|l| l.borrow_mut().clear());
    clear_calls();
    (g, rules)
}

fn placed() -> Vec<(BlockId, IVec3, BlockId, BlockId)> {
    PLACED.with(|l| l.borrow().clone())
}

fn fired() -> Vec<(BlockSource, &'static str, u8)> {
    FIRED.with(|l| l.borrow().clone())
}

/// 雕刻南瓜朝 `facing` 的状态。
fn pumpkin(facing: &str) -> BlockId {
    let id = reg().with(block(PUMPKIN), "facing", facing);
    assert!(reg().is(id, "facing", facing), "前提：有 facing={facing}");
    id
}

/// 经过引擎换一格，写回测试世界。
fn put(g: &mut Game, p: IVec3, id: BlockId) {
    let list = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.set(p, id);
        e.flush();
        e.finish()
    };
    for (p, id) in list {
        g.world.set(p.into(), id);
    }
}

// ---------------- 方块被放上时的回调 ----------------

// mod-block-hooks / 方块被放上时的回调 / 谁放的都算
#[test]
fn 谁放的都算() {
    let mut c = CommandGame::new();
    let (g, _rules) = game(&[&RECORDER]);
    c.host.game = g;
    // 玩家放在空气里
    let (first, mine) = c.host.game.place(stack("carved_pumpkin", 1).id, IVec3::new(3, 63, 0)).expect("前提：玩家放得下");
    assert_eq!((first, reg().block(mine).name), (IVec3::new(3, 64, 0), "carved_pumpkin"), "前提：放下的是雕刻南瓜");
    // 命令换掉一格石头
    let second = IVec3::new(5, 63, 5);
    c.ok("setblock 5 63 5 minecraft:carved_pumpkin[facing=south]");
    // 换个朝向
    c.ok("setblock 5 63 5 minecraft:carved_pumpkin[facing=west]");
    assert_eq!(c.host.game.world.block(second), pumpkin("west"), "前提：转过来了");
    // 写进格子以后才调：调的时候那一格已经是它
    assert_eq!(placed(), [(mine, first, AIR, mine), (pumpkin("south"), second, STONE, pumpkin("south"))]);
}

// mod-block-hooks / 方块被放上时的回调 / 需求正文「客户端的预测里不调」（没有单独的场景）
#[test]
fn 客户端的预测里不调() {
    let (mut g, _rules) = game(&[&RECORDER]);
    g.lv.client_side = true;
    put(&mut g, IVec3::new(3, 64, 0), pumpkin("south"));
    assert_eq!(g.world.block(IVec3::new(3, 64, 0)), pumpkin("south"), "前提：放上了");
    assert!(placed().is_empty(), "{:?}", placed());
}

// mod-block-hooks / 方块被放上时的回调 / 需求正文「没有这种方块时启动失败，报错带名字」（没有单独的场景）
#[test]
fn 没有的名字启动失败() {
    modtest::install_test_mods();
    let rules = RulesDir::new();
    for (m, name) in [(&NO_BLOCK, "minecraft:no_such_block"), (&NO_ITEM, "minecraft:no_such_item")] {
        let Err(e) = Game::new(&[m], rules.path()) else { panic!("{name}：应启动失败") };
        assert!(e.contains(name), "报错里要有 {name}：{e}");
    }
}

// mod-block-hooks / 方块被放上时的回调 / 回调里拆掉了
#[test]
fn 回调里拆掉了() {
    let at = IVec3::new(3, 64, 0);
    // 旁边放一个会记下邻居变化的方块，再把雕刻南瓜放上：这一格最后是什么、旁边收到了什么
    let run = |mods: &[&ModDef]| {
        let (mut g, _rules) = game(mods);
        g.world.set(at + IVec3::X, block("rmc_test_a:watcher"));
        put(&mut g, at, pumpkin("south"));
        let told = calls().into_iter().filter(|c| match c {
            Call::NeighborChanged { from, .. } => *from == at,
            Call::UpdateShape { neighbor, .. } => *neighbor == pumpkin("south"),
            _ => false,
        });
        (g.world.block(at), told.count())
    };
    let (left, told) = run(&[]);
    assert!(left == pumpkin("south") && told > 0, "前提：没人拆时旁边收得到通知（{told} 次）");
    assert_eq!(run(&[&REMOVER]), (AIR, 0), "拆掉了，旁边没收到放上它的通知");
    assert_eq!(placed(), [(pumpkin("south"), at, AIR, pumpkin("south"))], "回调调了一次");
}

// ---------------- 发射器怎么用一种物品 ----------------

const AT: IVec3 = IVec3::new(3, 64, 0);

/// 朝东的 `machine` 放在 [`AT`]，第一格装着 `s`。
fn machine(machine: &str, s: Stack) -> (Game, RulesDir) {
    let (mut g, rules) = game(&[&RECORDER]);
    g.world.set(AT, reg().with(block(machine), "facing", "east"));
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.entity(AT).items[0] = Some(s);
    e.flush();
    drop(e);
    (g, rules)
}

/// 用红石块触发一次（晚 4 刻动），等它做完再撤掉。返回里面剩下的和这一次的声音。
fn trigger(g: &mut Game) -> (Vec<(&'static str, u8)>, Vec<String>) {
    g.lv.events.clear();
    put(g, AT - IVec3::X, block("redstone_block"));
    g.tick(8);
    let sounds = g.sounds().into_iter().map(|s| s.0).filter(|s| s.contains("block.dispenser")).collect();
    put(g, AT - IVec3::X, AIR);
    g.tick(8);
    let left = g.lv.entities[&AT].items.iter().flatten().map(|s| (s.name(), s.count)).collect();
    (left, sounds)
}

// mod-block-hooks / 发射器怎么用一种物品 / 用成和没用成
#[test]
fn 用成和没用成() {
    let (mut g, _rules) = machine("dispenser", stack("tnt", 3));
    let front = AT + IVec3::X;
    let (left, sounds) = trigger(&mut g);
    assert_eq!(left, [("tnt", 2)], "用掉一个");
    assert_eq!(g.world.block(front), block("gold_block"), "照登记的用法用的，不是引擎自己的点着");
    assert_eq!(sounds, ["block.dispenser.dispense"]);
    let (left, sounds) = trigger(&mut g);
    assert_eq!(left, [("tnt", 2)], "没成：个数不变");
    assert_eq!(sounds, ["block.dispenser.fail"]);
    let from = BlockSource { pos: AT, facing: E };
    assert_eq!(fired(), [(from, "tnt", 1), (from, "tnt", 1)], "每次给取出来的一个");
    assert!(g.drops().is_empty(), "没有吐出来");
}

// mod-block-hooks / 发射器怎么用一种物品 / 需求正文「用成了换成返回的东西」「投掷器不受影响」（没有单独的场景）
#[test]
fn 换成返回的东西_投掷器不受影响() {
    let (mut g, _rules) = machine("dispenser", stack("stick", 1));
    assert_eq!(trigger(&mut g).0, [("bucket", 1)], "换成返回的");

    let (mut g, _rules) = machine("dropper", stack("tnt", 3));
    assert_eq!(trigger(&mut g).0, [("tnt", 2)], "扔出去一个");
    assert_eq!((g.world.block(AT + IVec3::X), fired().len()), (AIR, 0), "投掷器不问登记的用法");
}
