//! 场景测试：client-extensions 里不需要客户端的部分（openspec 变更 mod-client-ui，design.md D1、D3、D4、D12）。
//!
//! 注册、层的顺序、报错、处理器先后。测试模组定义在本文件里，用 `modapi::build` 建，每个测试自己建一份 `Hooks`。
//! 按键设置页、HUD 层的调用这些要客户端真实状态的场景在 `crates/client/src/scenario_client_extensions.rs`。

use modapi::client::{ClientContent, ClientTick, KeyMapping, LocalPlayer, FOOD_LEVEL, PLAYER_HEALTH};
use modapi::{build, Effect, Env, Hooks, ModDef, Registrar, Stack};
use std::sync::Mutex;

/// 建事件总线；失败时直接让测试失败并带上报错。
fn build_ok(mods: &[&ModDef]) -> Hooks {
    match build(mods, &Env::default()) {
        Ok(h) => h,
        Err(e) => panic!("建事件总线应当成功，却报错：{e}"),
    }
}

/// 建事件总线，应当失败；返回报错。
fn build_err(mods: &[&ModDef]) -> String {
    match build(mods, &Env::default()) {
        Ok(_) => panic!("建事件总线应当失败，却成功了"),
        Err(e) => e,
    }
}

/// 最小的假玩家：处理器先后的场景只需要有一个 `LocalPlayer` 交给 `ClientTick`。
struct FakePlayer;

impl LocalPlayer for FakePlayer {
    fn food_level(&self) -> i32 {
        20
    }
    fn saturation(&self) -> f32 {
        5.0
    }
    fn exhaustion(&self) -> f32 {
        0.0
    }
    fn health(&self) -> f32 {
        20.0
    }
    fn max_health(&self) -> f32 {
        20.0
    }
    fn absorption(&self) -> f32 {
        0.0
    }
    fn main_hand(&self) -> Option<Stack> {
        None
    }
    fn off_hand(&self) -> Option<Stack> {
        None
    }
    fn can_hurt(&self) -> bool {
        true
    }
    fn has_effect(&self, _e: Effect) -> bool {
        false
    }
    fn can_eat(&self, _always: bool) -> bool {
        false
    }
    fn peaceful(&self) -> bool {
        false
    }
    fn natural_regeneration(&self) -> bool {
        true
    }
}

// ---------------- 模组在初始化时注册客户端内容 ----------------

fn init_registered(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_key_mapping(KeyMapping::new("key.rmc_test_a.ping", 14, "rmc_test_a:main"));
    r.register_layer_above(FOOD_LEVEL, "rmc_test_a:mark", |_g, _ctx| {});
}

static REGISTERED_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_registered };

/// client-extensions / 模组在初始化时注册客户端内容 / 注册的内容查得到
#[test]
fn registered_content_is_found() {
    let hooks = build_ok(&[&REGISTERED_A]);
    let c = ClientContent::of(&hooks);
    let names: Vec<&str> = c.keys().iter().map(|k| k.name()).collect();
    assert!(names.contains(&"key.rmc_test_a.ping"), "按键里应当有 key.rmc_test_a.ping，实际是 {names:?}");
    let ids = c.layer_ids();
    assert!(ids.contains(&"rmc_test_a:mark"), "层里应当有 rmc_test_a:mark，实际是 {ids:?}");
}

/// 处理器先后场景的调用记录（只给这个场景用，测试并行跑时不和别的测试共用）。
static TICK_ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn init_order_a(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_client_tick(|_ev| TICK_ORDER.lock().unwrap().push("A1"));
    r.on_client_tick(|_ev| TICK_ORDER.lock().unwrap().push("A2"));
}

fn init_order_b(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_client_tick(|_ev| TICK_ORDER.lock().unwrap().push("B1"));
}

static ORDER_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_order_a };
static ORDER_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: init_order_b };

/// client-extensions / 模组在初始化时注册客户端内容 / 处理器的先后
///
/// "世界推进 1 刻"用 `ClientContent::fire_client_tick` 触发一次代替（世界走刻时的触发在客户端的场景测试里测）。
#[test]
fn handler_order() {
    let hooks = build_ok(&[&ORDER_A, &ORDER_B]);
    let c = ClientContent::of(&hooks);
    TICK_ORDER.lock().unwrap().clear();
    let player = FakePlayer;
    c.fire_client_tick(&ClientTick { player: &player });
    assert_eq!(*TICK_ORDER.lock().unwrap(), vec!["A1", "A2", "B1"]);
}

fn init_subscribe_only(r: &mut Registrar) {
    // 只订阅一个 sim 事件，不注册任何客户端内容（代替 incontrol）。
    r.on::<modapi::PlayerTick>(modapi::Prio::Normal, |_ev, _ctx| {});
}

static SUBSCRIBE_ONLY: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_subscribe_only };

/// client-extensions / 模组在初始化时注册客户端内容 / 没有模组注册时只有原版的
///
/// 只测 HUD 层顺序这一半；按键设置页条目数那一半在客户端的场景测试里测。
/// 模组列表用一个只订阅事件、不注册客户端内容的测试模组代替 `incontrol`，另外也测模组列表为空。
#[test]
fn only_vanilla_without_mods() {
    let hooks = build_ok(&[&SUBSCRIBE_ONLY]);
    assert_eq!(ClientContent::of(&hooks).layer_ids(), vec![PLAYER_HEALTH, FOOD_LEVEL]);
    assert_eq!(ClientContent::of(&hooks).layer_ids(), vec!["minecraft:player_health", "minecraft:food_level"]);

    let empty = build_ok(&[]);
    assert_eq!(ClientContent::of(&empty).layer_ids(), vec!["minecraft:player_health", "minecraft:food_level"]);
}

// ---------------- 模组注册 HUD 层 ----------------

fn init_insert(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_below(FOOD_LEVEL, "m:a", |_g, _ctx| {});
    r.register_layer_above(FOOD_LEVEL, "m:b", |_g, _ctx| {});
    r.register_layer_above(FOOD_LEVEL, "m:c", |_g, _ctx| {});
    r.register_layer_below(FOOD_LEVEL, "m:d", |_g, _ctx| {});
}

static INSERT: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_insert };

/// client-extensions / 模组注册 HUD 层 / 插入位置
#[test]
fn layer_insert_position() {
    let hooks = build_ok(&[&INSERT]);
    assert_eq!(
        ClientContent::of(&hooks).layer_ids(),
        vec!["minecraft:player_health", "m:a", "m:d", "minecraft:food_level", "m:c", "m:b"]
    );
}

fn init_ref_own(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(FOOD_LEVEL, "m:a", |_g, _ctx| {});
    r.register_layer_below("m:a", "m:e", |_g, _ctx| {});
}

static REF_OWN: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_ref_own };

/// client-extensions / 模组注册 HUD 层 / 参照模组自己的层
#[test]
fn layer_relative_to_own_layer() {
    let hooks = build_ok(&[&REF_OWN]);
    assert_eq!(
        ClientContent::of(&hooks).layer_ids(),
        vec!["minecraft:player_health", "minecraft:food_level", "m:e", "m:a"]
    );
}

fn init_bad_ref(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above("minecraft:hotbar", "m:a", |_g, _ctx| {});
}

static BAD_REF: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_bad_ref };

/// client-extensions / 模组注册 HUD 层 / 不能当参照的原版层
#[test]
fn layer_bad_vanilla_reference() {
    let e = build_err(&[&BAD_REF]);
    assert!(e.contains("minecraft:hotbar"), "报错应当含 minecraft:hotbar，实际是：{e}");
}

fn init_dup_layer(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(FOOD_LEVEL, "m:a", |_g, _ctx| {});
    r.register_layer_below(PLAYER_HEALTH, "m:a", |_g, _ctx| {});
}

static DUP_LAYER: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_dup_layer };

/// client-extensions / 模组注册 HUD 层 / 层的 id 重复
#[test]
fn layer_duplicate_id() {
    let e = build_err(&[&DUP_LAYER]);
    assert!(e.contains("m:a"), "报错应当含 m:a，实际是：{e}");
}

// ---------------- 模组注册按键 ----------------

fn init_same_key(r: &mut Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_key_mapping(KeyMapping::new("key.same", 14, "rmc_test:main"));
}

static SAME_KEY_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_same_key };
static SAME_KEY_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: init_same_key };

/// client-extensions / 模组注册按键 / 重名
#[test]
fn key_duplicate_name() {
    let e = build_err(&[&SAME_KEY_A, &SAME_KEY_B]);
    assert!(e.contains("key.same"), "报错应当含 key.same，实际是：{e}");
}

// mod-sound-streams / 模组放自己的声音 / 接着放、停
#[test]
fn streams_keep_their_order() {
    use modapi::client::actions::{ClientAction, ClientActions, StreamAt, StreamCmd};
    let actions = ClientActions::default();
    let at = StreamAt { pos: None, volume: 1.0, attenuation: 16.0 };
    for s in [[0.1], [0.2]] {
        actions.stream(StreamCmd::Samples { category: "record", key: 7, rate: 48_000, samples: s.to_vec(), at });
    }
    actions.stream(StreamCmd::Stop { key: 7 });
    let got = actions.take();
    assert!(
        matches!(&got[..], [
            ClientAction::Stream(StreamCmd::Samples { key: 7, samples: a, .. }),
            ClientAction::Stream(StreamCmd::Samples { key: 7, samples: b, .. }),
            ClientAction::Stream(StreamCmd::Stop { key: 7 })
        ] if a[..] == [0.1] && b[..] == [0.2])
    );
}
