//! content-registry 能力在 sim 层的场景测试（openspec 变更 mod-registry，
//! 规格 `openspec/specs/content-registry/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖本组（tasks.md 4.2）的注册部分：模组的内容挂在自己的命名空间下、重复注册报错、
//! 模组按列表顺序排、注册表冻结、别名、按名字查方块状态。
//! "装模组不改原版和老模块的编号"放第 10 组（要 `mcwwindows`）。
//!
//! 约定：
//! - 检查注册的测试模组在本文件里自己定义，
//!   id 用规格里的 `rmc_test_a`、`rmc_test_b`；每个场景一套自己的 init。
//! - "启动失败" = `build_all` 返回 Err。
//! - 查默认组件先装 modtest 的测试模组；检查注册只看 `Built.registry`，「冻结后再建一次」用局部的 `RegCell`。
//! - cargo 的测试多线程并行跑；init 里要记东西时用 `thread_local!`（init 在测试自己的线程里调用）。

use sim::behavior::Plain;
use sim::commands::snbt;
use sim::components::default_of as default_component;
use sim::hooks::{BlockKey, Built, Env, ModDef, Registrar, build_all};
use std::cell::RefCell;
use world::blocks::{BlockProps, ItemProps, RegCell, Registry, RepairItems};

/// 建注册表，期望成功。
fn built(mods: &[&ModDef]) -> Built {
    match build_all(mods, &Env::default()) {
        Ok(b) => b,
        Err(e) => panic!("期望启动成功，结果报错：{e}"),
    }
}

/// 建注册表，期望失败，返回报错信息。
fn build_err(mods: &[&ModDef]) -> String {
    match build_all(mods, &Env::default()) {
        Ok(_) => panic!("期望启动失败，结果通过了"),
        Err(e) => e,
    }
}

/// 按名字查方块的默认状态，查不到时 panic。
fn default_of(reg: &Registry, name: &str) -> world::BlockId {
    reg.default_of(name).unwrap_or_else(|| panic!("应能按 {name:?} 查到方块"))
}

/// 按名字查到的方块是 `want`（看方块名；模组方块的名字是完整 id），而且得到的是它的默认状态。
fn assert_resolves_to(reg: &Registry, name: &str, want: &str) {
    let got = default_of(reg, name);
    assert_eq!(reg.block(got).name, want, "按 {name:?} 查到的方块");
    assert_eq!(got, default_of(reg, want), "按 {name:?} 查到的应是 {want} 的默认状态");
    let f = reg.find(name).unwrap_or_else(|| panic!("find({name:?}) 应查到方块"));
    assert_eq!(f.name, want, "find({name:?}) 查到的方块");
}

// ---------------- 登记物品时写防火、附魔值和修理材料 ----------------

fn check_defaults(name: &str, fire: Option<&str>, enchant: Option<&str>, repair: Option<&str>) {
    let id = world::reg().item(name).unwrap_or_else(|| panic!("没有物品 {name}"));
    for (key, want) in [("minecraft:damage_resistant", fire), ("minecraft:enchantable", enchant), ("minecraft:repairable", repair)] {
        assert_eq!(default_component(id, key), want.map(|s| snbt::parse(s).unwrap()), "{name} 的 {key}");
    }
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 写了的成为默认组件
#[test]
fn 写了的成为默认组件() {
    modtest::install_test_mods();
    check_defaults("rmc_test_a:alloy_helmet", Some(r##"{types:"#minecraft:is_fire"}"##), Some("{value:15}"), Some(r#"{items:"rmc_test_a:alloy_ingot"}"#));
    check_defaults("rmc_test_a:plank_blade", None, Some("{value:5}"), Some(r##"{items:"#minecraft:planks"}"##));
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 没写的没有
#[test]
fn 没写的没有() {
    modtest::install_test_mods();
    check_defaults("rmc_test_a:plain_blade", None, None, None);
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 原版物品照官方的
#[test]
fn 原版物品照官方的() {
    modtest::install_test_mods();
    check_defaults("iron_sword", None, Some("{value:14}"), Some(r##"{items:"#minecraft:iron_tool_materials"}"##));
    check_defaults("stick", None, None, None);
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 附魔值不是正数
#[test]
fn 附魔值不是正数() {
    fn bad<const N: i32>(r: &mut Registrar) {
        r.item("bad", ItemProps::of().enchantable(N));
    }
    fn check<const N: i32>() {
        let e = build_err(&[&ModDef { id: "rmc_test_a", deps: &[], init: bad::<N> }]);
        assert!(e.contains("rmc_test_a:bad") && e.contains(&N.to_string()), "附魔值 {N} 的报错：{e}");
    }
    check::<0>();
    check::<-1>();
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 修理的物品没有注册
#[test]
fn 修理的物品没有注册() {
    fn init(r: &mut Registrar) {
        r.item("blade", ItemProps::of().repairable("rmc_test_a:missing"));
    }
    let e = build_err(&[&ModDef { id: "rmc_test_a", deps: &[], init }]);
    assert!(e.contains("rmc_test_a:blade") && e.contains("rmc_test_a:missing"), "{e}");
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 修理的物品由后面的模组注册
#[test]
fn 修理的物品由后面的模组注册() {
    fn init_a(r: &mut Registrar) {
        r.item("blade", ItemProps::of().repairable("rmc_test_b:ingot"));
    }
    fn init_b(r: &mut Registrar) {
        r.item("ingot", ItemProps::of());
    }
    let a = ModDef { id: "rmc_test_a", deps: &[], init: init_a };
    let b = ModDef { id: "rmc_test_b", deps: &["rmc_test_a"], init: init_b };
    let reg = built(&[&a, &b]).registry;
    let blade = reg.item_of(reg.item("rmc_test_a:blade").unwrap()).unwrap();
    let ingot = reg.item_of(reg.item("rmc_test_b:ingot").unwrap()).unwrap();
    assert_eq!(blade.repairable, Some(RepairItems::Item(ingot.ident)));
}

// content-registry / 登记物品时写防火、附魔值和修理材料 / 修理的标签不存在
#[test]
fn 修理的标签不存在() {
    fn init(r: &mut Registrar) {
        r.item("blade", ItemProps::of().repairable("#rmc_test_a:nothing"));
    }
    let reg = built(&[&ModDef { id: "rmc_test_a", deps: &[], init }]).registry;
    let blade = reg.item_of(reg.item("rmc_test_a:blade").unwrap()).unwrap();
    let Some(RepairItems::Tag(tag)) = blade.repairable else { panic!("修理材料应是标签") };
    assert_eq!(tag.as_str(), "rmc_test_a:nothing");
}

// ---------------- 模组的内容挂在自己的命名空间下 ----------------

thread_local! {
    /// 「注册方块和方块物品」里 init 拿到的方块键。
    static WIDGET_KEY: RefCell<Option<BlockKey>> = const { RefCell::new(None) };
}

fn init_widget_and_item(r: &mut Registrar) {
    let b = r.block("widget", BlockProps::of(), Plain);
    r.block_item(b, ItemProps::of());
    WIDGET_KEY.with(|k| *k.borrow_mut() = Some(b));
}

// content-registry / 模组的内容挂在自己的命名空间下 / 注册方块和方块物品
#[test]
fn 注册方块和方块物品() {
    WIDGET_KEY.with(|k| *k.borrow_mut() = None);
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_widget_and_item };
    let b = built(&[&m]);
    let reg = &b.registry;
    let key = WIDGET_KEY.with(|k| *k.borrow()).expect("init 应被调用，记下方块键");
    assert_eq!(key.id.as_str(), "rmc_test_a:widget", "方块键的完整 id 应挂在模组的命名空间下");

    // 能按 rmc_test_a:widget 查到这个方块
    let blk = reg.find("rmc_test_a:widget").expect("应能按 rmc_test_a:widget 查到方块");
    assert_eq!(blk.name, "rmc_test_a:widget", "模组方块的名字是完整 id");
    let state = default_of(reg, "rmc_test_a:widget");
    assert_eq!(state, key.default, "查到的默认状态应和注册时返回的一样");
    assert_eq!(blk.base, key.default, "方块的默认状态应和注册时返回的一样");

    // 能按 rmc_test_a:widget 查到这个物品，物品放下去是这个方块
    let item_id = reg.item("rmc_test_a:widget").expect("应能按 rmc_test_a:widget 查到物品");
    let item = reg.item_of(item_id).expect("物品编号应能查到物品");
    assert_eq!(item.name, "rmc_test_a:widget", "模组物品的名字是完整 id");
    assert_eq!(item.block, Some(key.block), "方块物品放下去应是 rmc_test_a:widget 这个方块");
    assert_eq!(item_id, state, "方块物品的编号应是方块的默认状态");

    // minecraft:widget 查不到（没写命名空间的 widget 也就是 minecraft:widget）
    for name in ["minecraft:widget", "widget"] {
        assert!(reg.find(name).is_none(), "按 {name:?} 不应查到方块");
        assert!(reg.default_of(name).is_none(), "按 {name:?} 不应查到方块状态");
        assert!(reg.item(name).is_none(), "按 {name:?} 不应查到物品");
    }
}

fn init_bad_path(r: &mut Registrar) {
    r.block("Widget", BlockProps::of(), Plain);
}

// content-registry / 模组的内容挂在自己的命名空间下 / 路径不合法
#[test]
fn 路径不合法() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_bad_path };
    let err = build_err(&[&m]);
    assert!(
        err.contains("rmc_test_a") && err.contains("Widget"),
        "报错信息里应同时含有 rmc_test_a 和 Widget，实际是：{err}"
    );
}

// content-registry / 模组的内容挂在自己的命名空间下 / 指明原版的命名空间
#[test]
fn 指明原版的命名空间() {
    fn init(r: &mut Registrar) {
        r.in_namespace("minecraft", |r| r.item("widget", ItemProps::of()));
        r.item("gadget", ItemProps::of());
    }
    let b = built(&[&ModDef { id: "rmc_test_a", deps: &[], init }]);
    let r = &b.registry;
    let w = r.item("minecraft:widget").expect("应能按 minecraft:widget 查到物品");
    assert_eq!((r.item("widget"), r.item_of(w).unwrap().name), (Some(w), "widget"), "和原版自带的物品一样是短名");
    assert_eq!(r.item_ident(w).unwrap().as_str(), "minecraft:widget");
    assert!(r.item("rmc_test_a:gadget").is_some(), "出来以后又是模组自己的命名空间");
    assert!(r.item("rmc_test_a:widget").is_none());
}

// content-registry / 模组的内容挂在自己的命名空间下 / 和原版的物品重名
#[test]
fn 和原版的物品重名() {
    fn init(r: &mut Registrar) {
        r.in_namespace("minecraft", |r| r.item("diamond", ItemProps::of()));
    }
    let e = build_err(&[&ModDef { id: "rmc_test_a", deps: &[], init }]);
    assert!(e.contains("rmc_test_a") && e.contains("minecraft:diamond"), "{e}");
}

// ---------------- 重复注册报错 ----------------

fn init_widget_twice(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
    r.block("widget", BlockProps::of(), Plain);
}

// content-registry / 重复注册报错 / 同一个模组注册两次
#[test]
fn 同一个模组注册两次() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_widget_twice };
    let err = build_err(&[&m]);
    assert!(err.contains("rmc_test_a:widget"), "报错信息里应含有 rmc_test_a:widget，实际是：{err}");
}

// ---------------- 注册顺序和编号 ----------------

fn init_a_widget(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
}
fn init_b_gadget(r: &mut Registrar) {
    r.block("gadget", BlockProps::of(), Plain);
}

/// 只注册方块 `rmc_test_a:widget` 的模组。
const MOD_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_a_widget };
/// 只注册方块 `rmc_test_b:gadget` 的模组。
const MOD_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: init_b_gadget };

// content-registry / 注册顺序和编号 / 模组按列表顺序排
#[test]
fn 模组按列表顺序排() {
    let b = built(&[&MOD_A, &MOD_B]);
    let reg = &b.registry;
    let a = default_of(reg, "rmc_test_a:widget");
    let bb = default_of(reg, "rmc_test_b:gadget");
    let stone = default_of(reg, "minecraft:stone");
    assert!(a < bb, "rmc_test_a 的方块编号（{a}）应比 rmc_test_b 的（{bb}）小");
    assert!(a > stone, "rmc_test_a 的方块编号（{a}）应比 minecraft:stone 的（{stone}）大");
    assert!(bb > stone, "rmc_test_b 的方块编号（{bb}）应比 minecraft:stone 的（{stone}）大");
}

// ---------------- 注册表冻结 ----------------

// content-registry / 注册表冻结 / 冻结后再建一次
//
// 用局部的 RegCell 代替全局注册表（design.md D3：全局的那个就是一个 RegCell），不碰全局。
#[test]
fn 冻结后再建一次() {
    let cell = RegCell::new();
    let first = built(&[&MOD_A]).registry;
    if let Err(e) = cell.install(first) {
        panic!("第一次装注册表应成功，结果报错：{e}");
    }

    let second = built(&[&MOD_B]).registry;
    let err = match cell.install(second) {
        Ok(_) => panic!("冻结后再装一次注册表应报错，结果成功了"),
        Err(e) => e,
    };
    assert!(err.contains("冻结"), "报错信息里应含有“冻结”，实际是：{err}");

    // 已经在用的注册表不变：仍能查到 rmc_test_a 的方块，查不到 rmc_test_b 的
    let reg = cell.get().expect("装过的注册表应还在");
    assert!(reg.find("rmc_test_a:widget").is_some(), "冻结后仍应查到 rmc_test_a:widget");
    assert!(reg.default_of("rmc_test_a:widget").is_some(), "冻结后仍应查到 rmc_test_a:widget 的状态");
    assert!(reg.find("rmc_test_b:gadget").is_none(), "不应查到第二次建表里 rmc_test_b 注册的方块");
    assert!(reg.default_of("rmc_test_b:gadget").is_none(), "不应查到第二次建表里 rmc_test_b 注册的方块状态");
}

// ---------------- 别名 ----------------

fn init_alias_lookup(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
    r.alias("rmc_test_a:old_widget", "rmc_test_a:widget");
}

// content-registry / 别名 / 按别名查
#[test]
fn 按别名查() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_alias_lookup };
    let b = built(&[&m]);
    assert_resolves_to(&b.registry, "rmc_test_a:old_widget", "rmc_test_a:widget");
}

fn init_alias_chain(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
    r.alias("rmc_test_a:x", "rmc_test_a:y");
    r.alias("rmc_test_a:y", "rmc_test_a:widget");
}

// content-registry / 别名 / 连着指
#[test]
fn 连着指() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_alias_chain };
    let b = built(&[&m]);
    assert_resolves_to(&b.registry, "rmc_test_a:x", "rmc_test_a:widget");
}

fn init_alias_registered_first(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
    r.block("other", BlockProps::of(), Plain);
    r.alias("rmc_test_a:widget", "rmc_test_a:other");
}

// content-registry / 别名 / 注册过的 id 优先
#[test]
fn 注册过的id优先() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_alias_registered_first };
    let b = built(&[&m]);
    let reg = &b.registry;
    let w = default_of(reg, "rmc_test_a:widget");
    let o = default_of(reg, "rmc_test_a:other");
    assert_eq!(reg.block(w).name, "rmc_test_a:widget", "按 rmc_test_a:widget 应查到它自己，不看别名");
    assert_ne!(w, o, "rmc_test_a:widget 和 rmc_test_a:other 是两个方块，查到的状态应不同");
    let f = reg.find("rmc_test_a:widget").expect("find 应查到 rmc_test_a:widget");
    assert_eq!(f.name, "rmc_test_a:widget", "find 按 rmc_test_a:widget 应查到它自己，不看别名");
}

fn init_alias_two_targets(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
    r.block("y", BlockProps::of(), Plain);
    r.alias("rmc_test_a:x", "rmc_test_a:y");
    r.alias("rmc_test_a:x", "rmc_test_a:widget");
}

// content-registry / 别名 / 一个别名两个目标
//
// 两个目标都注册成方块，确保报错是因为"一个别名两个目标"，不是因为目标不存在。
#[test]
fn 一个别名两个目标() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_alias_two_targets };
    let err = build_err(&[&m]);
    assert!(err.contains("rmc_test_a:x"), "报错信息里应含有 rmc_test_a:x，实际是：{err}");
}

fn init_alias_cycle(r: &mut Registrar) {
    r.alias("rmc_test_a:x", "rmc_test_a:y");
    r.alias("rmc_test_a:y", "rmc_test_a:x");
}

// content-registry / 别名 / 成环
#[test]
fn 成环() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_alias_cycle };
    let err = build_err(&[&m]);
    assert!(
        err.contains("rmc_test_a:x") || err.contains("rmc_test_a:y"),
        "报错信息里应含有 rmc_test_a:x 或 rmc_test_a:y，实际是：{err}"
    );
}

fn init_alias_same_twice(r: &mut Registrar) {
    r.block("widget", BlockProps::of(), Plain);
    r.alias("rmc_test_a:old_widget", "rmc_test_a:widget");
    r.alias("rmc_test_a:old_widget", "rmc_test_a:widget");
}

// content-registry / 别名 / 重复登记同一个目标
#[test]
fn 重复登记同一个目标() {
    let m = ModDef { id: "rmc_test_a", deps: &[], init: init_alias_same_twice };
    let b = built(&[&m]);
    assert_resolves_to(&b.registry, "rmc_test_a:old_widget", "rmc_test_a:widget");
}

// ---------------- 按名字查方块状态 ----------------

// content-registry / 按名字查方块状态 / 带属性
#[test]
fn 带属性() {
    let b = built(&[]);
    let reg = &b.registry;
    let id = reg.parse("oak_log[axis=x]").expect("应能查到 oak_log[axis=x]");
    let oak = default_of(reg, "minecraft:oak_log");
    assert!(reg.same_block(id, oak), "oak_log[axis=x] 应是 minecraft:oak_log 的状态");
    assert_eq!(reg.block(id).name, "oak_log", "原版方块的名字是路径");
    assert_eq!(reg.get(id, "axis"), Some("x"), "查到的状态 axis 应为 x");
}

// content-registry / 按名字查方块状态 / 查不到
#[test]
fn 查不到() {
    let b = built(&[]);
    assert_eq!(b.registry.parse("minecraft:not_a_block"), None, "minecraft:not_a_block 应查不到");
}
