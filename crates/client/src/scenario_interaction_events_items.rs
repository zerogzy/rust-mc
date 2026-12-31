//! client 层的捡起、丢出物品事件场景测试（openspec 变更 mod-interaction-events，specs/interaction-events/spec.md
//! 「捡起物品事件」「丢出物品事件」，design.md D1、D2、D7、D14）。
//!
//! 掉落物用 `testkit::Rig` 的 `items`（`game::Drops`）：放在玩家脚边，每刻直接调 `Drops::tick`。
//! 丢弃键走 `hooks::drop_held`；界面拖到外面走真的物品栏界面（`gui::screen::Screen`）点，
//! 权威一侧（`game::menu`）丢出去。
//!
//! cargo 的测试多线程并行跑：处理器要记东西就写进 `thread_local!`，每个测试开头清空。

use crate::gui::Gui;
use crate::gui::screen::{Screen, Tab};
use crate::hooks;
use crate::inventory::Stack;
use crate::testkit::{Flat, Rig};
use glam::DVec3;
use sim::hooks::{Env, Hooks, ItemEntityPickupPost, ItemEntityPickupPre, ItemToss, ModDef, NearbyItems, Prio, Registrar, TriState, build};
use sim::player::GameMode;
use std::cell::RefCell;
use std::sync::Arc;

// ---------------- 记录 ----------------

thread_local! {
    /// "捡起前"被调用的次数。
    static PRE: RefCell<u32> = const { RefCell::new(0) };
    /// "捡起后"看到的（捡之前的那叠，捡完地上剩下的那叠）。
    static POST: RefCell<Vec<(Stack, Stack)>> = const { RefCell::new(Vec::new()) };
    /// 丢出物品事件看到的那叠。
    static TOSSED: RefCell<Vec<Stack>> = const { RefCell::new(Vec::new()) };
}

fn clear_all() {
    PRE.with(|c| *c.borrow_mut() = 0);
    POST.with(|l| l.borrow_mut().clear());
    TOSSED.with(|l| l.borrow_mut().clear());
}

fn pre_count() -> u32 {
    PRE.with(|c| *c.borrow())
}

fn posts() -> Vec<(Stack, Stack)> {
    POST.with(|l| l.borrow().clone())
}

fn tossed() -> Vec<Stack> {
    TOSSED.with(|l| l.borrow().clone())
}

// ---------------- 测试模组 ----------------

fn record_post(r: &mut Registrar) {
    r.on::<ItemEntityPickupPost>(Prio::Normal, |ev, _| POST.with(|l| l.borrow_mut().push((ev.original_stack.clone(), ev.current_stack.clone()))));
}

/// 两个事件都记下来，不改"能不能捡"。
fn watch_pickup(r: &mut Registrar) {
    r.on::<ItemEntityPickupPre>(Prio::Normal, |_, _| PRE.with(|c| *c.borrow_mut() += 1));
    record_post(r);
}
const WATCH_PICKUP: ModDef = ModDef { id: "watchpickup", deps: &[], init: watch_pickup };

/// 一律不允许捡。
fn deny_pickup(r: &mut Registrar) {
    r.on::<ItemEntityPickupPre>(Prio::Normal, |ev, _| {
        PRE.with(|c| *c.borrow_mut() += 1);
        ev.can_pickup = TriState::False;
    });
    record_post(r);
}
const DENY_PICKUP: ModDef = ModDef { id: "denypickup", deps: &[], init: deny_pickup };

/// 一律允许捡（不看捡起延迟）。
fn allow_pickup(r: &mut Registrar) {
    r.on::<ItemEntityPickupPre>(Prio::Normal, |ev, _| {
        PRE.with(|c| *c.borrow_mut() += 1);
        ev.can_pickup = TriState::True;
    });
    record_post(r);
}
const ALLOW_PICKUP: ModDef = ModDef { id: "allowpickup", deps: &[], init: allow_pickup };

/// 捡之前留下 4 个，别的拿走；火把的话还说这一刻不捡。
fn keep_four(r: &mut Registrar) {
    r.on::<ItemEntityPickupPre>(Prio::Normal, |ev, _| {
        ev.stack.count = ev.stack.count.min(4);
        if ev.stack.name() == "torch" {
            ev.can_pickup = TriState::False;
        }
    });
}
const KEEP_FOUR: ModDef = ModDef { id: "keepfour", deps: &[], init: keep_four };

/// 附近的掉落物全吸走，记下看到了哪些。
fn magnet(r: &mut Registrar) {
    r.on::<NearbyItems>(Prio::Normal, |ev, _| {
        for it in &mut ev.items {
            TOSSED.with(|l| l.borrow_mut().push(it.stack.clone()));
            it.stack.count = 0;
        }
    });
}
const MAGNET: ModDef = ModDef { id: "magnet", deps: &[], init: magnet };

/// 丢出物品事件记下来，不取消。
fn watch_toss(r: &mut Registrar) {
    r.on::<ItemToss>(Prio::Normal, |ev, _| TOSSED.with(|l| l.borrow_mut().push(ev.stack.clone())));
}
const WATCH_TOSS: ModDef = ModDef { id: "watchtoss", deps: &[], init: watch_toss };

/// 取消所有丢出物品事件（也记下来）。
fn cancel_toss(r: &mut Registrar) {
    r.on::<ItemToss>(Prio::Normal, |ev, _| {
        TOSSED.with(|l| l.borrow_mut().push(ev.stack.clone()));
        ev.cancel = true;
    });
}
const CANCEL_TOSS: ModDef = ModDef { id: "canceltoss", deps: &[], init: cancel_toss };

// ---------------- 测试环境 ----------------

fn hooks_of(mods: &[&ModDef]) -> Arc<Hooks> {
    Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查"))
}

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 生存模式玩家站在 (0.5, 64, 0.5) 的石头上。
fn rig(mods: &[&ModDef]) -> Rig {
    Rig::new(hooks_of(mods), GameMode::Survival)
}

/// 在玩家脚边放一叠掉落物（不动），返回它在 `items.list` 里的下标。
fn drop_at_feet(g: &mut Rig, s: Stack, pickup_delay: u32) -> usize {
    let feet = g.p.pos;
    g.items.spawn_item(feet, DVec3::ZERO, s, pickup_delay);
    g.items.list.len() - 1
}

/// 掉落物走一刻（玩家活着，不是创造模式）。
fn tick_items(g: &mut Rig) {
    g.items.tick(&g.w, &g.p, true, &mut g.inv, &mut g.lv, false);
}

/// 地上还没被捡走的某种物品一共几个。
fn on_ground(g: &Rig, name: &str) -> u32 {
    g.items.list.iter().filter(|e| e.picked.is_none() && e.stack.count > 0 && e.stack.name() == name).map(|e| e.stack.count as u32).sum()
}

/// 物品栏 36 格里某种物品的总数。
fn held_total(g: &Rig, name: &str) -> u32 {
    g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

/// 新出现的（下标 `from` 起）掉落物。
fn new_drops(g: &Rig, from: usize) -> Vec<Stack> {
    g.items.list[from.min(g.items.list.len())..].iter().map(|e| e.stack.clone()).collect()
}

fn names(list: &[Stack]) -> Vec<(String, u8)> {
    list.iter().map(|s| (s.name().to_string(), s.count)).collect()
}

// ---------------- 捡起物品事件 ----------------

// interaction-events / 捡起物品事件 / 默认时照常捡
#[test]
fn pickup_default_picks_up() {
    clear_all();
    let mut g = rig(&[&WATCH_PICKUP]);
    drop_at_feet(&mut g, stack("cobblestone", 3), 0);
    tick_items(&mut g);
    assert!(pre_count() >= 1, "\"捡起前\"应至少收到 1 次，收到 {} 次", pre_count());
    let post = posts();
    assert_eq!(post.len(), 1, "\"捡起后\"应收到 1 次：{:?}", post.iter().map(|(a, b)| (a.count, b.count)).collect::<Vec<_>>());
    let (before, after) = post[0].clone();
    assert_eq!((before.name(), before.count), ("cobblestone", 3), "捡之前应是 3 个圆石");
    assert_eq!(after.count, 0, "地上应剩 0 个");
    assert_eq!(held_total(&g, "cobblestone"), 3, "物品栏里应有 3 个圆石");
}

// interaction-events / 捡起物品事件 / 不允许时不捡
#[test]
fn pickup_denied_stays_on_ground() {
    clear_all();
    let mut g = rig(&[&DENY_PICKUP]);
    drop_at_feet(&mut g, stack("cobblestone", 3), 0);
    for _ in 0..20 {
        tick_items(&mut g);
    }
    assert!(pre_count() >= 1, "\"捡起前\"应触发过（处理器才有机会不允许），收到 {} 次", pre_count());
    assert_eq!(on_ground(&g, "cobblestone"), 3, "20 刻后 3 个圆石应还在地上");
    assert!(g.inv.items.iter().all(|s| s.is_none()), "物品栏应是空的：{:?}", g.inv.items.iter().flatten().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
    assert_eq!(posts().len(), 0, "\"捡起后\"应收到 0 次");
}

// interaction-events / 捡起物品事件 / 允许时不等延迟
#[test]
fn pickup_allowed_ignores_delay() {
    clear_all();
    let mut g = rig(&[&ALLOW_PICKUP]);
    let k = drop_at_feet(&mut g, stack("cobblestone", 3), 40);
    assert_eq!(g.items.list[k].pickup_delay, 40, "前提：捡起延迟还剩 40 刻");
    tick_items(&mut g);
    assert_eq!(held_total(&g, "cobblestone"), 3, "推进 1 刻后物品栏里应有 3 个圆石");
}

// interaction-events / 捡起物品事件 / 物品栏放不下时只捡一部分
#[test]
fn pickup_partial_when_full() {
    clear_all();
    let mut g = rig(&[&WATCH_PICKUP]);
    for s in g.inv.items.iter_mut().take(35) {
        *s = Some(stack("stone", 64));
    }
    g.inv.items[35] = Some(stack("cobblestone", 62));
    assert!(g.inv.offhand.is_none(), "前提：副手空着");
    drop_at_feet(&mut g, stack("cobblestone", 5), 0);
    tick_items(&mut g);
    let post = posts();
    assert_eq!(post.len(), 1, "\"捡起后\"应收到 1 次：{:?}", post.iter().map(|(a, b)| (a.count, b.count)).collect::<Vec<_>>());
    let (before, after) = post[0].clone();
    assert_eq!((before.name(), before.count), ("cobblestone", 5), "捡之前应是 5 个圆石");
    assert_eq!(after.count, 3, "地上应剩 3 个");
}

// interaction-events / 捡之前拿走一部分 / 拿走一半
#[test]
fn pickup_handler_takes_some() {
    clear_all();
    let mut g = rig(&[&KEEP_FOUR]);
    drop_at_feet(&mut g, stack("stone", 10), 0);
    tick_items(&mut g);
    assert_eq!((held_total(&g, "stone"), on_ground(&g, "stone")), (4, 0));
}

// interaction-events / 捡之前拿走一部分 / 拿走以后不让捡
#[test]
fn pickup_handler_takes_some_and_denies() {
    clear_all();
    let mut g = rig(&[&KEEP_FOUR]);
    drop_at_feet(&mut g, stack("torch", 10), 0);
    tick_items(&mut g);
    assert_eq!((held_total(&g, "torch"), on_ground(&g, "torch")), (0, 4));
}

// interaction-events / 附近的掉落物 / 隔着几格吸走
// interaction-events / 附近的掉落物 / 太远的没有
#[test]
fn nearby_items_are_offered_and_taken() {
    clear_all();
    let mut g = rig(&[&MAGNET]);
    let at = g.p.pos;
    g.items.spawn_item(at + DVec3::X * 5.0, DVec3::ZERO, stack("stone", 10), 0);
    g.items.spawn_item(at + DVec3::X * 20.0, DVec3::ZERO, stack("torch", 10), 0);
    tick_items(&mut g);
    assert_eq!(names(&tossed()), vec![("stone".to_string(), 10)], "只看得到 5 格外的");
    assert_eq!((on_ground(&g, "stone"), on_ground(&g, "torch"), held_total(&g, "stone")), (0, 10, 0));
}

// ---------------- 丢出物品事件 ----------------

// interaction-events / 丢出物品事件 / 按丢弃键触发
#[test]
fn toss_by_drop_key() {
    clear_all();
    let mut g = rig(&[&WATCH_TOSS]);
    let sel = g.inv.selected;
    g.inv.items[sel] = Some(stack("cobblestone", 5));
    let before = g.items.list.len();
    hooks::drop_held(&mut g.items, &mut g.lv, &g.w, &g.p, &mut g.inv, 1);
    let t = tossed();
    assert_eq!(names(&t), vec![("cobblestone".to_string(), 1)], "处理器应收到 1 次，这叠是 1 个圆石");
    assert_eq!(g.inv.items[sel].clone().map(|s| (s.name(), s.count)), Some(("cobblestone", 4)), "主手应剩 4 个圆石");
    assert_eq!(names(&new_drops(&g, before)), vec![("cobblestone".to_string(), 1)], "世界里应多了 1 个圆石的掉落物");
}

// interaction-events / 丢出物品事件 / 取消后物品没了
#[test]
fn toss_cancelled_item_gone() {
    clear_all();
    let mut g = rig(&[&CANCEL_TOSS]);
    let sel = g.inv.selected;
    g.inv.items[sel] = Some(stack("cobblestone", 5));
    let before = g.items.list.len();
    hooks::drop_held(&mut g.items, &mut g.lv, &g.w, &g.p, &mut g.inv, 1);
    assert_eq!(tossed().len(), 1, "取消的处理器应收到 1 次");
    assert_eq!(g.inv.items[sel].clone().map(|s| (s.name(), s.count)), Some(("cobblestone", 4)), "主手应剩 4 个圆石（拿走的不还回来）");
    assert!(new_drops(&g, before).is_empty(), "世界里不应有新的掉落物：{:?}", names(&new_drops(&g, before)));
}

// interaction-events / 丢出物品事件 / 在界面里拖到外面也触发
#[test]
fn toss_from_screen_outside() {
    clear_all();
    let mut g = rig(&[&WATCH_TOSS]);
    g.inv.items[9] = Some(stack("cobblestone", 5));
    // 打开生存模式物品栏（640×360 的界面尺寸，和 gui::screen 自己的测试一样）
    let mut gui = Gui::new(None, None, "zh_cn");
    let mut s = Screen::open(false, Tab::Inventory, (640.0, 360.0), &[[false; 2]; 4]);
    // 找到放着这叠圆石的那一格在屏幕上的位置（格子坐标是私有的，按 `under` 扫一遍）
    let mut at = None;
    'scan: for y in 0..360 {
        for x in 0..640 {
            let (mx, my) = (x as f32 + 0.5, y as f32 + 0.5);
            if s.under(&g.inv, mx, my).is_some_and(|o| o.name() == "cobblestone" && o.count == 5) {
                at = Some((mx + 2.0, my + 2.0));
                break 'scan;
            }
        }
    }
    let (mx, my) = at.expect("物品栏界面里应能找到放着 5 个圆石的那一格");
    // 左键拿起这一叠
    let mut click = |s: &mut Screen, g: &mut Rig, x: f32, y: f32| {
        let mut world = Flat::default();
        let mut game = ::game::Game::new(DVec3::ZERO, GameMode::Survival);
        std::mem::swap(&mut game.inv, &mut g.inv);
        std::mem::swap(&mut game.lv, &mut g.lv);
        let mut port = ::game::menu::Port::new(&mut game, &mut world);
        s.mouse_down(&mut gui, &mut port, x, y, 0, false);
        s.mouse_up(&gui, &mut port, x, y, 0, false);
        std::mem::swap(&mut game.inv, &mut g.inv);
        std::mem::swap(&mut game.lv, &mut g.lv);
        game.drops.list.iter().map(|d| d.stack.clone()).collect::<Vec<Stack>>()
    };
    click(&mut s, &mut g, mx, my);
    assert_eq!(g.inv.carried.clone().map(|c| (c.name(), c.count)), Some(("cobblestone", 5)), "左键后手上应拿着 5 个圆石");
    // 在界面外面（左上角）点左键
    let (left, _) = s.bounds();
    assert!(left > 2.0, "前提：界面左边 {left} 外面还有地方点");
    let thrown = click(&mut s, &mut g, 1.0, 1.0);
    assert_eq!(names(&thrown), vec![("cobblestone".to_string(), 5)], "界面外点左键应丢出整叠 5 个圆石");
    assert!(g.inv.carried.is_none(), "丢出后手上应是空的");
    assert_eq!(names(&tossed()), vec![("cobblestone".to_string(), 5)], "处理器应收到 1 次，这叠是 5 个圆石");
}
