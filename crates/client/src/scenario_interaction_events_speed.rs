//! 挖掘速度事件的场景测试（openspec 变更 mod-interaction-events，specs/interaction-events/spec.md「挖掘速度事件」，
//! design.md D1、D5、D14）。
//!
//! 用 `testkit::Rig`：玩家站在 (0.5,64,0.5) 的石头上，`x_rot = 90` 看正下方 (0,63,0)。每刻只走交互（`Interact::tick`）。
//! cargo 的测试多线程并行跑：处理器把记录写进 `thread_local!`，每个测试开头清空。

use crate::interact::EditWorld;
use crate::testkit::Rig;
use glam::IVec3;
use sim::Blocks;
use sim::hooks::{BreakBlock, BreakSpeed, Env, Hooks, ModDef, Prio, Registrar, build};
use sim::player::GameMode;
use std::cell::RefCell;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

// ---------------- 记录 ----------------

thread_local! {
    /// 挖掘速度事件收到的 (state, pos, original_speed, new_speed)，按触发先后。
    static SPEEDS: RefCell<Vec<(BlockId, IVec3, f32, f32)>> = const { RefCell::new(Vec::new()) };
    /// 破坏方块事件的次数。
    static BREAKS: RefCell<u32> = const { RefCell::new(0) };
}

fn clear_all() {
    SPEEDS.with(|l| l.borrow_mut().clear());
    BREAKS.with(|c| *c.borrow_mut() = 0);
}

fn speeds() -> Vec<(BlockId, IVec3, f32, f32)> {
    SPEEDS.with(|l| l.borrow().clone())
}

fn breaks() -> u32 {
    BREAKS.with(|c| *c.borrow())
}

// ---------------- 测试环境 ----------------

fn id(name: &str) -> BlockId {
    world::blocks::reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn hooks_of(mods: &[&ModDef]) -> Arc<Hooks> {
    Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查"))
}

/// 脚下 (0,63,0) 的那一格。
const BELOW: IVec3 = IVec3::new(0, 63, 0);

/// 生存模式玩家空手，看着脚下 (0,63,0)。
fn survival_looking_down(mods: &[&ModDef]) -> Rig {
    let mut g = Rig::new(hooks_of(mods), GameMode::Survival);
    g.inv.items = [const { None }; 36];
    g.inv.offhand = None;
    g.p.x_rot = 90.0;
    g
}

/// 一次挖掘用的刻数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DigTicks {
    /// 从按下左键那一刻起（含）到方块变成空气那一刻（含）的总刻数。
    total: u32,
    /// 其中进度在涨的刻数：这一刻结束时挖掘进度比上一刻大，或者方块在这一刻被挖掉。
    progress: u32,
    /// 其中进度没涨、方块也没挖掉的刻数（例如按下的那一刻只开始挖、不涨进度）。
    idle: u32,
}

/// 在 (0,63,0) 放一块泥土，生存模式空手从按下左键起一直按住，挖到它变成空气为止（最多 200 刻）。
fn dig_dirt(mods: &[&ModDef]) -> DigTicks {
    let mut g = survival_looking_down(mods);
    g.w.apply(&[(BELOW.to_array(), id("dirt"))]);
    g.it.press_attack();
    g.it.attack_down = true;
    let (mut total, mut progress, mut idle) = (0, 0, 0);
    let mut last = 0.0f32;
    while total < 200 {
        g.tick();
        total += 1;
        if g.w.block(BELOW.x, BELOW.y, BELOW.z) == AIR {
            progress += 1;
            break;
        }
        let (_, p) = g.it.hands.digging();
        if p > last {
            progress += 1;
        } else {
            idle += 1;
        }
        last = p;
    }
    g.it.attack_down = false;
    assert_eq!(g.w.block(BELOW.x, BELOW.y, BELOW.z), AIR, "200 刻内应挖掉泥土（挖了 {total} 刻）");
    DigTicks { total, progress, idle }
}

// ---------------- 测试模组 ----------------

fn record_speed(r: &mut Registrar) {
    r.on::<BreakSpeed>(Prio::Normal, |ev, _| {
        SPEEDS.with(|l| l.borrow_mut().push((ev.state, ev.pos, ev.original_speed, ev.new_speed)));
    });
}
const SPEED_REC: ModDef = ModDef { id: "rmc_test_speed_rec", deps: &[], init: record_speed };

fn double_speed(r: &mut Registrar) {
    r.on::<BreakSpeed>(Prio::Normal, |ev, _| {
        ev.new_speed = ev.original_speed * 2.0;
    });
}
const SPEED_X2: ModDef = ModDef { id: "rmc_test_speed_x2", deps: &[], init: double_speed };

fn cancel_speed_count_breaks(r: &mut Registrar) {
    r.on::<BreakSpeed>(Prio::Normal, |ev, _| {
        SPEEDS.with(|l| l.borrow_mut().push((ev.state, ev.pos, ev.original_speed, ev.new_speed)));
        ev.cancel = true;
    });
    r.on::<BreakBlock>(Prio::Normal, |_, _| BREAKS.with(|c| *c.borrow_mut() += 1));
}
const NO_SPEED: ModDef = ModDef { id: "rmc_test_no_speed", deps: &[], init: cancel_speed_count_breaks };

// ---------------- 场景 ----------------

// interaction-events / 挖掘速度事件 / 带着原来的速度
#[test]
fn break_speed_carries_original_speed() {
    clear_all();
    let mut g = survival_looking_down(&[&SPEED_REC]);
    assert!(g.p.on_ground && g.p.vitals.effects.is_empty(), "前提：玩家站在地上、没有效果");
    assert_eq!(g.w.block(BELOW.x, BELOW.y, BELOW.z), STONE, "前提：脚下是石头");
    // 空手挖石头要 150 刻，5 刻里挖不完，目标不变
    g.it.press_attack();
    g.it.attack_down = true;
    for _ in 0..5 {
        g.tick();
    }
    g.it.attack_down = false;
    assert_eq!(g.w.block(BELOW.x, BELOW.y, BELOW.z), STONE, "前提：5 刻里石头没被挖掉");
    let got = speeds();
    assert!(!got.is_empty(), "开始挖石头时应触发挖掘速度事件");
    for (state, pos, orig, new) in &got {
        assert_eq!(*state, STONE, "处理器收到的方块应是石头：{got:?}");
        assert_eq!(*pos, BELOW, "处理器收到的位置应是 (0,63,0)：{got:?}");
        assert_eq!(*orig, 1.0, "原来的速度应是 1.0：{got:?}");
        assert_eq!(*new, 1.0, "新的速度一开始应等于原来的，是 1.0：{got:?}");
    }
}

// interaction-events / 挖掘速度事件 / 速度翻倍
//
// 两次用同一种量法：从按下左键那一刻起逐刻数，到泥土变成空气为止。N 定义为"进度在涨的刻数"
// （这一刻结束时挖掘进度比上一刻大，或泥土在这一刻被挖掉）：如果按下的那一刻只开始挖、不涨进度，
// 两次的总刻数会差一个和速度无关的固定偏移，所以把这类刻数单独数出来（`idle`），断言两次一样，
// 再对进度在涨的刻数精确断言 ceil(N / 2)。
#[test]
fn break_speed_doubled_halves_ticks() {
    clear_all();
    let base = dig_dirt(&[]);
    let n = base.progress;
    assert!(n >= 2, "前提：没有处理器时空手挖泥土进度应涨至少 2 刻：{base:?}");
    let fast = dig_dirt(&[&SPEED_X2]);
    assert_eq!(fast.idle, base.idle, "进度不涨的刻数应和速度无关：没有处理器 {base:?}，速度翻倍 {fast:?}");
    assert_eq!(fast.progress, n.div_ceil(2), "速度翻倍后挖掉泥土用的刻数应是 N = {n} 的一半往上取整：没有处理器 {base:?}，速度翻倍 {fast:?}");
}

// interaction-events / 挖掘速度事件 / 取消后挖不动
#[test]
fn break_speed_cancel_cannot_dig() {
    clear_all();
    let mut g = survival_looking_down(&[&NO_SPEED]);
    let dirt = id("dirt");
    g.w.apply(&[(BELOW.to_array(), dirt)]);
    g.it.press_attack();
    g.it.attack_down = true;
    for _ in 0..100 {
        g.tick();
    }
    g.it.attack_down = false;
    assert!(!speeds().is_empty(), "前提：挖掘速度事件应触发过");
    assert_eq!(g.w.block(BELOW.x, BELOW.y, BELOW.z), dirt, "泥土应还在");
    assert_eq!(breaks(), 0, "破坏方块事件的计数应是 0");
}

// interaction-events / 挖掘速度事件 / 创造模式不触发
#[test]
fn break_speed_not_fired_in_creative() {
    clear_all();
    let mut g = Rig::new(hooks_of(&[&SPEED_REC]), GameMode::Creative);
    g.inv.items = [const { None }; 36];
    g.inv.offhand = None;
    g.p.x_rot = 90.0;
    assert_eq!(g.w.block(BELOW.x, BELOW.y, BELOW.z), STONE, "前提：脚下是石头");
    g.left_click();
    assert_eq!(g.w.block(BELOW.x, BELOW.y, BELOW.z), AIR, "前提：创造模式左键应敲掉石头");
    assert_eq!(speeds().len(), 0, "处理器应收到 0 次：{:?}", speeds());
}
