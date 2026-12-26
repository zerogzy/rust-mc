//! 场景测试：能力 `mod-client-events` 里不需要客户端的部分（openspec 变更 mod-client-events，design.md D2）：处理器的先后和取消。
//! 界面、鼠标、按键事件的场景在 `crates/client/src/scenario_mod_client_events.rs`。

use modapi::client::event::{ClientBus, ClientEvents, ClientTickPre, KeyPressedPre, ScreenInfo, ScreenKey, TickInfo};
use modapi::client::key::{KeyInput, Mods};
use modapi::{Env, Hooks, ModDef, Prio, Registrar, build};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// 建事件总线；失败时直接让测试失败并带上报错。
fn build_ok(mods: &[&ModDef]) -> Hooks {
    match build(mods, &Env::default()) {
        Ok(h) => h,
        Err(e) => panic!("建事件总线应当成功，却报错：{e}"),
    }
}

static ORDER: Mutex<Vec<&str>> = Mutex::new(Vec::new());

/// 先注册 `Last` 的，顺带查先后不是照注册先后来的。
fn init_order_a(r: &mut Registrar) {
    r.on_client::<ClientTickPre>(Prio::Last, |_| ORDER.lock().unwrap().push("a Last"));
    r.on_client::<ClientTickPre>(Prio::Normal, |_| ORDER.lock().unwrap().push("a Normal"));
}

fn init_order_b(r: &mut Registrar) {
    r.on_client::<ClientTickPre>(Prio::First, |_| ORDER.lock().unwrap().push("b First"));
    r.on_client::<ClientTickPre>(Prio::Normal, |_| ORDER.lock().unwrap().push("b Normal"));
}

static ORDER_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_order_a };
static ORDER_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: init_order_b };

/// mod-client-events / 客户端事件的先后和取消 / 按优先级
#[test]
fn handlers_run_by_priority_then_mod_order() {
    let hooks = build_ok(&[&ORDER_A, &ORDER_B]);
    let cancelled = ClientBus::of(&hooks).fire::<ClientTickPre>(&mut TickInfo { in_world: false, paused: false, player: None });
    assert!(!cancelled, "每刻事件不能取消");
    assert_eq!(*ORDER.lock().unwrap(), ["b First", "a Normal", "b Normal", "a Last"]);
}

static EARLY_CALLS: AtomicU32 = AtomicU32::new(0);
static NORMAL_CALLS: AtomicU32 = AtomicU32::new(0);

fn init_cancel(r: &mut Registrar) {
    r.on_client::<KeyPressedPre>(Prio::Normal, |_| {
        NORMAL_CALLS.fetch_add(1, Ordering::SeqCst);
    });
    r.on_client::<KeyPressedPre>(Prio::Early, |ev| {
        EARLY_CALLS.fetch_add(1, Ordering::SeqCst);
        ev.cancel();
    });
}

static CANCEL: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_cancel };

/// mod-client-events / 客户端事件的先后和取消 / 取消以后不再调
#[test]
fn cancelled_event_stops_later_handlers() {
    let hooks = build_ok(&[&CANCEL]);
    let mut ev = ScreenKey::new(ScreenInfo { id: "minecraft:menu/pause", width: 427, height: 240 }, KeyInput::new(14, Mods::default()));
    let cancelled = ClientBus::of(&hooks).fire::<KeyPressedPre>(&mut ev);
    assert!(cancelled && ev.is_cancelled(), "事件应是取消的");
    assert_eq!(EARLY_CALLS.load(Ordering::SeqCst), 1, "前提：Early 的调了 1 次");
    assert_eq!(NORMAL_CALLS.load(Ordering::SeqCst), 0, "Normal 的调 0 次");
}
