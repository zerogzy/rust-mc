//! 场景测试：mod-loading（openspec 变更 mod-event-bus，specs/mod-loading/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里的测试自己装（测的就是装载）。
//!
//! 覆盖「游戏装载的模组列表」以外的全部场景：id 格式、`minecraft` 留给原版、id 不重复、
//! 依赖排在前面、按列表顺序各初始化一次。
//!
//! cargo 的测试多线程并行跑，所以要在 init 或处理器里记东西时用 `thread_local!`，
//! 每个测试开头清空自己用的记录。build 和 fire 都在测试自己的线程里调用。

use glam::IVec3;
use sim::hooks::{BlockBroken, Ctx, Env, Hooks, ModDef, Prio, Registrar, World, build};
use std::cell::RefCell;

/// 什么也不订阅的初始化。
fn noop(_: &mut Registrar) {}

/// 一个没有依赖、什么也不做的模组。
fn plain(id: &'static str) -> ModDef {
    ModDef { id, deps: &[], init: noop }
}

/// 建事件总线，期望失败，返回报错信息。
fn build_err(mods: &[&ModDef]) -> String {
    match build(mods, &Env::default()) {
        Ok(_) => panic!("期望启动检查失败，结果通过了"),
        Err(e) => e,
    }
}

// ---------------- 模组 id 的格式 ----------------

// mod-loading / 模组 id 的格式 / 合法的 id 通过检查
#[test]
fn legal_id_passes() {
    let m = plain("incontrol");
    let r = build(&[&m], &Env::default());
    assert!(r.is_ok(), "id 为 incontrol 的模组应通过检查：{:?}", r.err());
}

// mod-loading / 模组 id 的格式 / 含原版不允许的字符
#[test]
fn id_with_forbidden_chars_fails() {
    for id in ["InControl", "in control", "a:b", "a/b"] {
        let m = plain(id);
        let err = build_err(&[&m]);
        assert!(err.contains(id), "id {id:?} 的报错信息里应含有这个 id，实际是：{err}");
    }
}

// mod-loading / 模组 id 的格式 / 空 id 和 `..`
#[test]
fn empty_and_dotdot_id_fails() {
    for id in ["", ".."] {
        let m = plain(id);
        let r = build(&[&m], &Env::default());
        assert!(r.is_err(), "id {id:?} 应检查失败");
    }
}

// mod-loading / 模组 id 的格式 / 原版允许的点和横线
#[test]
fn id_with_dot_and_dash_passes() {
    let m = plain("my_mod.v2-x");
    let r = build(&[&m], &Env::default());
    assert!(r.is_ok(), "id 为 my_mod.v2-x 的模组应通过检查：{:?}", r.err());
}

// ---------------- minecraft 留给原版 ----------------

// mod-loading / `minecraft` 留给原版 / 模组用了 minecraft 作 id
#[test]
fn minecraft_id_fails() {
    let m = plain("minecraft");
    let err = build_err(&[&m]);
    assert!(err.contains("minecraft"), "报错信息里应含有 minecraft，实际是：{err}");
}

// ---------------- 模组 id 不重复 ----------------

// mod-loading / 模组 id 不重复 / 两个模组同 id
#[test]
fn duplicate_id_fails() {
    let a = plain("dup");
    let b = plain("dup");
    let err = build_err(&[&a, &b]);
    assert!(err.contains("dup"), "报错信息里应含有 dup，实际是：{err}");
}

// ---------------- 依赖排在前面 ----------------

const BASE: ModDef = ModDef { id: "base", deps: &[], init: noop };
const ADDON: ModDef = ModDef { id: "addon", deps: &["base"], init: noop };

// mod-loading / 依赖排在前面 / 依赖在前
#[test]
fn dep_before_passes() {
    let r = build(&[&BASE, &ADDON], &Env::default());
    assert!(r.is_ok(), "base、addon 的顺序应通过检查：{:?}", r.err());
}

// mod-loading / 依赖排在前面 / 依赖在后
#[test]
fn dep_after_fails() {
    let err = build_err(&[&ADDON, &BASE]);
    assert!(err.contains("addon") && err.contains("base"), "报错信息里应同时含有 addon 和 base，实际是：{err}");
}

// mod-loading / 依赖排在前面 / 依赖不存在
#[test]
fn dep_missing_fails() {
    let err = build_err(&[&ADDON]);
    assert!(err.contains("addon") && err.contains("base"), "报错信息里应同时含有 addon 和 base，实际是：{err}");
}

// ---------------- 按列表顺序各初始化一次 ----------------

thread_local! {
    /// 初始化顺序的记录。
    static INITS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    /// 处理器被调用的记录。
    static CALLS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn init_a(_: &mut Registrar) {
    INITS.with(|r| r.borrow_mut().push("a"));
}
fn init_b(_: &mut Registrar) {
    INITS.with(|r| r.borrow_mut().push("b"));
}
fn init_c(_: &mut Registrar) {
    INITS.with(|r| r.borrow_mut().push("c"));
}

const A: ModDef = ModDef { id: "a", deps: &[], init: init_a };
const B: ModDef = ModDef { id: "b", deps: &[], init: init_b };
const C: ModDef = ModDef { id: "c", deps: &[], init: init_c };

// mod-loading / 按列表顺序各初始化一次 / 初始化顺序
#[test]
fn init_in_list_order_once() {
    INITS.with(|r| r.borrow_mut().clear());
    let r = build(&[&A, &B, &C], &Env::default());
    assert!(r.is_ok(), "a、b、c 应通过检查：{:?}", r.err());
    let got = INITS.with(|r| r.borrow().clone());
    assert_eq!(got, vec!["a", "b", "c"], "应按列表顺序各初始化一次");
}

/// 每个模组订阅两次 BlockBroken，处理器把自己的名字记到 CALLS。
fn init_x(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |_, _| CALLS.with(|c| c.borrow_mut().push("x1")));
    r.on::<BlockBroken>(Prio::Late, |_, _| CALLS.with(|c| c.borrow_mut().push("x2")));
}
fn init_y(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Early, |_, _| CALLS.with(|c| c.borrow_mut().push("y1")));
    r.on::<BlockBroken>(Prio::Normal, |_, _| CALLS.with(|c| c.borrow_mut().push("y2")));
}

const X: ModDef = ModDef { id: "x", deps: &[], init: init_x };
const Y: ModDef = ModDef { id: "y", deps: &[], init: init_y };

/// 触发一次 BlockBroken，返回这一次调用到的处理器（按调用顺序）。
fn fire_once(hooks: &Hooks) -> Vec<&'static str> {
    CALLS.with(|c| c.borrow_mut().clear());
    let view = |_: IVec3| world::AIR;
    let mut ctx = Ctx::new(&view, World::default(), &[], 1, 1);
    let mut ev = BlockBroken { pos: IVec3::ZERO, state: world::AIR, actor: None };
    hooks.fire::<BlockBroken>(&mut ev, &mut ctx);
    CALLS.with(|c| c.borrow().clone())
}

// mod-loading / 按列表顺序各初始化一次 / 初始化后处理器不再变化
#[test]
fn handlers_fixed_after_build() {
    let hooks = build(&[&X, &Y], &Env::default()).expect("x、y 应通过检查");
    let n0 = hooks.count::<BlockBroken>();
    let first = fire_once(&hooks);
    let n1 = hooks.count::<BlockBroken>();
    let second = fire_once(&hooks);
    let n2 = hooks.count::<BlockBroken>();
    // 本测试的模组注册了 4 个处理器，第一次就应全调用到（排除"都没调用所以两次一样"的情况）。
    assert_eq!(first.len(), 4, "第一次触发应调用到模组注册的 4 个处理器：{first:?}");
    assert_eq!(first, second, "两次触发调用到的处理器个数和顺序应一样");
    assert_eq!(n0, n1, "触发前后处理器个数应不变");
    assert_eq!(n1, n2, "触发前后处理器个数应不变");
}

// ---------------- 初始化时注册的内容在冻结后查得到 ----------------
//
// 本文件里只有这一个测试碰全局注册表：`Built::install()` 装上（冻结）后用 `world::reg()` 查。
// 全局注册表一个进程只能装一次，而且装之前被 `world::reg()` 取用过就装不上（design.md D3），
// 所以以后往本文件加的测试不要先碰 `world::reg()`，也不要再 install。

fn init_registers_widget(r: &mut Registrar) {
    r.block("widget", world::blocks::BlockProps::of(), sim::behavior::Plain);
    r.attachment("counter", sim::hooks::AttachmentType::builder(|| 0u32).serialize().build());
}

const REG_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_registers_widget };

// mod-loading / 按列表顺序各初始化一次 / 初始化时注册的内容在冻结后查得到
#[test]
fn registered_content_found_after_freeze() {
    let built = sim::hooks::build_all(&[&REG_A], &Env::default()).unwrap_or_else(|e| panic!("rmc_test_a 应通过检查：{e}"));
    let hooks = built.install().unwrap_or_else(|e| panic!("装全局注册表应成功：{e}"));
    let reg = world::reg();
    let blk = reg.find("rmc_test_a:widget").expect("冻结后应能查到方块 rmc_test_a:widget");
    assert_eq!(blk.name, "rmc_test_a:widget", "查到的方块");
    assert!(reg.default_of("rmc_test_a:widget").is_some(), "冻结后应能查到 rmc_test_a:widget 的默认状态");
    let att = hooks.attachment_type("rmc_test_a:counter").expect("建好以后应能查到附件类型 rmc_test_a:counter");
    assert_eq!(att.id().to_string(), "rmc_test_a:counter", "查到的附件类型");
    assert!(hooks.attachment::<u32>("rmc_test_a:counter").is_some(), "按值的类型 u32 也应能查到 rmc_test_a:counter");
}
