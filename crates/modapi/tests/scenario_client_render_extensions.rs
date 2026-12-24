//! 场景测试：client-render-extensions 里不需要客户端的部分（openspec 变更 mod-client-render，design.md D1、D4、D9）。
//!
//! 玩家模型的层：注册、先后、id 重复。测试模组定义在本文件里，用 `modapi::build` 建，每个测试自己建一份 `Hooks`。
//! 层在第三人称 / 第一人称 / 旁观时调不调、画图接口、渲染状态这些要客户端真实渲染代码的场景在
//! `crates/client/src/scenario_client_render_extensions.rs`。
//!
//! modapi 没有 `modtest` 这个 dev-dependency，假的画图接口和假玩家写在本文件里。

use modapi::client::render::{HumanoidPose, HumanoidRenderState, ItemDisplayContext, LayerCtx, Mat4, Mob, RenderContent, WorldGraphics};
use modapi::client::LocalPlayer;
use modapi::{build, BlockId, Effect, Env, Hooks, ModDef, Registrar, Stack};
use std::sync::{Arc, LazyLock, Mutex};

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

/// 空的世界画图接口：这里的场景只看层被调的先后，不看画了什么。
struct NullWorld;

impl WorldGraphics for NullWorld {
    fn block(&mut self, _state: BlockId, _pose: Mat4, _light: [f32; 2]) {}
    fn item(&mut self, _stack: &Stack, _display: ItemDisplayContext, _pose: Mat4, _light: [f32; 2]) {}
    fn entity(&mut self, _mob: &Mob, _pose: Mat4) {}
}

/// 最小的假玩家：只为了能造一份 `HumanoidRenderState`。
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

// ---------------- 注册的层查得到 ----------------

fn init_registered(r: &mut Registrar) {
    use modapi::client::render::RenderRegistrar;
    r.register_player_layer("rmc_test_a:mark", |_g, _ctx| {});
}

static REGISTERED_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_registered };

/// client-render-extensions / 玩家模型的层 / 注册的层查得到
///
/// 规格没有单列这个场景：需求里"模组 SHALL 能给玩家模型注册层（一个 id 加一个处理器）"的纯逻辑那一半。
#[test]
fn registered_layer_is_found() {
    let hooks = build_ok(&[&REGISTERED_A]);
    let c = RenderContent::of(&hooks);
    assert!(c.has_layers(), "注册过层以后 has_layers 应当是 true");
    let ids = c.layer_ids();
    assert!(ids.contains(&"rmc_test_a:mark"), "层里应当有 rmc_test_a:mark，实际是 {ids:?}");
}

// ---------------- 层的先后 ----------------

/// 层的先后场景的调用记录（只给这个场景用，测试并行跑时不和别的测试共用）。
/// `ModDef.init` 是函数指针，捕获不了测试里的局部变量，所以放在静态里，处理器各自 clone 一份 `Arc`。
static LAYER_ORDER: LazyLock<Arc<Mutex<Vec<&'static str>>>> = LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));

fn init_order_a(r: &mut Registrar) {
    use modapi::client::render::RenderRegistrar;
    let log = Arc::clone(&LAYER_ORDER);
    r.register_player_layer("rmc_test_a:a1", move |_g, _ctx| log.lock().unwrap().push("A1"));
    let log = Arc::clone(&LAYER_ORDER);
    r.register_player_layer("rmc_test_a:a2", move |_g, _ctx| log.lock().unwrap().push("A2"));
}

fn init_order_b(r: &mut Registrar) {
    use modapi::client::render::RenderRegistrar;
    let log = Arc::clone(&LAYER_ORDER);
    r.register_player_layer("rmc_test_b:b1", move |_g, _ctx| log.lock().unwrap().push("B1"));
}

static ORDER_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_order_a };
static ORDER_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: init_order_b };

/// client-render-extensions / 玩家模型的层 / 层的先后
///
/// "第三人称画一帧"用 `RenderContent::fire_layers` 调一次代替（画玩家模型时真的调层在客户端的场景测试里测）。
#[test]
fn layer_order() {
    let hooks = build_ok(&[&ORDER_A, &ORDER_B]);
    let c = RenderContent::of(&hooks);
    assert_eq!(c.layer_ids(), vec!["rmc_test_a:a1", "rmc_test_a:a2", "rmc_test_b:b1"]);

    LAYER_ORDER.lock().unwrap().clear();
    let player = FakePlayer;
    let state = HumanoidRenderState {
        is_crouching: false,
        is_fall_flying: false,
        is_visually_swimming: false,
        swim_amount: 0.0,
        player: &player,
    };
    let model = HumanoidPose::default();
    let ctx = LayerCtx { pose: Mat4::IDENTITY, light: [1.0, 0.0], partial_tick: 0.0, state: &state, model: &model };
    let mut g = NullWorld;
    c.fire_layers(&mut g, &ctx);
    assert_eq!(*LAYER_ORDER.lock().unwrap(), vec!["A1", "A2", "B1"]);
}

// ---------------- 层的 id 重复 ----------------

fn init_dup_layer(r: &mut Registrar) {
    use modapi::client::render::RenderRegistrar;
    r.register_player_layer("rmc_test_a:mark", |_g, _ctx| {});
    r.register_player_layer("rmc_test_a:mark", |_g, _ctx| {});
}

static DUP_LAYER: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_dup_layer };

/// client-render-extensions / 玩家模型的层 / 层的 id 重复
#[test]
fn layer_duplicate_id() {
    let e = build_err(&[&DUP_LAYER]);
    assert!(e.contains("rmc_test_a:mark"), "报错应当含 rmc_test_a:mark，实际是：{e}");
}
