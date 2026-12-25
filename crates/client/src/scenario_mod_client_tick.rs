//! 场景测试：能力 `mod-client-events` 的需求「客户端每刻的两个事件」（openspec 变更 mod-client-events，design.md D2）。
//!
//! - 标题画面、暂停：世界不走刻，一个客户端刻走 `uiwire::idle_tick`（`App::ui_ticks` 每满 0.05 秒调它一次）。
//! - 世界里：走真的 `Controller::frame`，不要窗口和显卡；没有声音设备时 `Sounds` 自己变成不出声。

use crate::camera::Controller;
use crate::inventory::Inventory;
use crate::testkit::{Flat, in_child};
use crate::uiwire::idle_tick;
use glam::DVec3;
use modapi::client::ClientRegistrar;
use modapi::client::event::{ClientBus, ClientEvents, ClientTickPost, ClientTickPre, TickInfo};
use modapi::{Hooks, ModDef, PlayerTick, Prio, Registrar};
use sim::player::{GameMode, Player};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// 用一个测试模组建事件总线。
fn hooks_of(m: &'static ModDef) -> Arc<Hooks> {
    Arc::new(modapi::build(&[m], &modapi::Env::default()).expect("测试模组应通过启动检查"))
}

/// 一次事件里看到的：（之前还是之后，在不在世界里，是不是暂停，玩家的饥饿值——没有玩家数据是 `None`）。
type Seen = (&'static str, bool, bool, Option<i32>);

fn seen(which: &'static str, ev: &TickInfo<'_>) -> Seen {
    (which, ev.in_world, ev.paused, ev.player.map(|p| p.food_level()))
}

// ---------------- 标题画面 ----------------

static TITLE_SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
static TITLE_OLD: AtomicU32 = AtomicU32::new(0);

fn init_title(r: &mut Registrar) {
    r.on_client::<ClientTickPre>(Prio::Normal, |ev: &mut TickInfo<'_>| TITLE_SEEN.lock().unwrap().push(seen("之前", ev)));
    r.on_client::<ClientTickPost>(Prio::Normal, |ev: &mut TickInfo<'_>| TITLE_SEEN.lock().unwrap().push(seen("之后", ev)));
    r.on_client_tick(|_ev| {
        TITLE_OLD.fetch_add(1, Ordering::SeqCst);
    });
}
static TITLE_MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_title };

/// mod-client-events / 客户端每刻的两个事件 / 标题画面
#[test]
fn title_screen_ticks() {
    let hooks = hooks_of(&TITLE_MOD);
    let mut ui = crate::screens::Ui::default();
    for _ in 0..5 {
        idle_tick(ClientBus::of(&hooks), None, &mut ui);
    }
    let want: Vec<Seen> = [("之前", false, false, None), ("之后", false, false, None)].repeat(5);
    assert_eq!(*TITLE_SEEN.lock().unwrap(), want, "（哪个事件, 在世界里, 暂停, 饥饿值），之前、之后各 5 次");
    assert_eq!(TITLE_OLD.load(Ordering::SeqCst), 0, "on_client_tick 在标题画面不发");
}

// ---------------- 暂停 ----------------

static PAUSE_SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
static PAUSE_OLD: AtomicU32 = AtomicU32::new(0);

fn init_pause(r: &mut Registrar) {
    r.on_client::<ClientTickPre>(Prio::Normal, |ev: &mut TickInfo<'_>| PAUSE_SEEN.lock().unwrap().push(seen("之前", ev)));
    r.on_client::<ClientTickPost>(Prio::Normal, |ev: &mut TickInfo<'_>| PAUSE_SEEN.lock().unwrap().push(seen("之后", ev)));
    r.on_client_tick(|_ev| {
        PAUSE_OLD.fetch_add(1, Ordering::SeqCst);
    });
}
static PAUSE_MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_pause };

/// mod-client-events / 客户端每刻的两个事件 / 暂停
#[test]
fn paused_ticks() {
    let hooks = hooks_of(&PAUSE_MOD);
    let mut ui = crate::screens::Ui::default();
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    p.vitals.food = 17;
    let inv = Inventory::default();
    for _ in 0..3 {
        idle_tick(ClientBus::of(&hooks), Some((&p, &inv)), &mut ui);
    }
    // 暂停时还在世界里，照需求正文能读到玩家数据
    let want: Vec<Seen> = [("之前", true, true, Some(17)), ("之后", true, true, Some(17))].repeat(3);
    assert_eq!(*PAUSE_SEEN.lock().unwrap(), want, "（哪个事件, 在世界里, 暂停, 饥饿值），之前、之后各 3 次");
    assert_eq!(PAUSE_OLD.load(Ordering::SeqCst), 0, "on_client_tick 在暂停时不发");
}

// ---------------- 世界里的先后 ----------------

static WORLD_ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// 注册的先后故意和触发的先后相反。
fn init_world(r: &mut Registrar) {
    r.on_client::<ClientTickPost>(Prio::Normal, |_: &mut TickInfo<'_>| WORLD_ORDER.lock().unwrap().push("之后"));
    r.on_client_tick(|_ev| WORLD_ORDER.lock().unwrap().push("on_client_tick"));
    r.on::<PlayerTick>(Prio::Normal, |_ev, _ctx| WORLD_ORDER.lock().unwrap().push("玩家每刻"));
    r.on_client::<ClientTickPre>(Prio::Normal, |_: &mut TickInfo<'_>| WORLD_ORDER.lock().unwrap().push("之前"));
}
static WORLD_MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_world };

/// mod-client-events / 客户端每刻的两个事件 / 世界里的先后
///
/// 在子进程里跑：`Controller::frame` 会改全局的指南针、时钟画面，不影响并行的别的测试。
#[test]
fn world_tick_order() {
    in_child(concat!(module_path!(), "::world_tick_order"), || {
        let hooks = hooks_of(&WORLD_MOD);
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks);
        // 出生点已经定好，不去找陆地
        c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
        // 没有资源索引，也不开声卡
        let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        // 0.05 秒正好一刻；6000 = 中午
        c.game.time.set(6000.0);
        c.game.time.paused = true;
        c.frame(0.05, &mut Flat::default(), &mut fx);
        assert_eq!(c.game.ticks, 1, "前提：世界正好走了一刻");
        assert_eq!(*WORLD_ORDER.lock().unwrap(), ["之前", "玩家每刻", "on_client_tick", "之后"]);
    });
}
