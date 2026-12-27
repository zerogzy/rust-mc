//! client 层的交互事件场景测试（openspec 变更 mod-interaction-events，specs/interaction-events/spec.md）。
//!
//! 这里写三个需求：「没有处理器时行为不变」「右键实体事件」「攻击实体事件」。都用 `testkit::Rig`：
//! 生物放在玩家正前方并瞄准，每刻只走交互（`Interact::tick`）。
//!
//! cargo 的测试多线程并行跑：处理器要记东西就写进 `thread_local!`，每个测试开头清空。

use crate::inventory::Stack;
use crate::testkit::Rig;
use modtest::RulesDir;
use sim::hooks::{AttackEntity, EntityInteract, Env, Hooks, ModDef, Prio, Registrar, UseItem, build};
use sim::mob::Kind;
use sim::player::GameMode;
use std::cell::RefCell;
use std::sync::Arc;

// ---------------- 记录 ----------------

/// 处理器收到事件时看到的东西。
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    kind: Kind,
    baby: bool,
    health: f32,
    /// 玩家主手物品的名字（空手是 None）。
    held: Option<&'static str>,
}

thread_local! {
    /// 右键实体事件。
    static INTERACTS: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
    /// 攻击实体事件。
    static ATTACKS: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
    /// 使用物品事件的次数。
    static USES: RefCell<u32> = const { RefCell::new(0) };
}

fn clear_all() {
    INTERACTS.with(|l| l.borrow_mut().clear());
    ATTACKS.with(|l| l.borrow_mut().clear());
    USES.with(|n| *n.borrow_mut() = 0);
}

fn interacts() -> Vec<Seen> {
    INTERACTS.with(|l| l.borrow().clone())
}

fn attacks() -> Vec<Seen> {
    ATTACKS.with(|l| l.borrow().clone())
}

fn uses() -> u32 {
    USES.with(|n| *n.borrow())
}

fn seen(target: &sim::mob::Mob, held: Option<&'static str>) -> Seen {
    Seen { kind: target.kind, baby: target.baby(), health: target.health, held }
}

// ---------------- 测试模组 ----------------

/// 记下右键实体事件和攻击实体事件，不取消。
const RECORD: ModDef = ModDef { id: "rmc_test_ie_record", deps: &[], init: init_record };
fn init_record(r: &mut Registrar) {
    r.on::<EntityInteract>(Prio::Normal, |ev, _| {
        let s = seen(ev.target, ev.actor.held.map(|s| s.name()));
        INTERACTS.with(|l| l.borrow_mut().push(s));
    });
    r.on::<AttackEntity>(Prio::Normal, |ev, _| {
        let s = seen(ev.target, ev.actor.held.map(|s| s.name()));
        ATTACKS.with(|l| l.borrow_mut().push(s));
    });
}

/// 记下并取消所有右键实体事件。
const CANCEL_INTERACT: ModDef = ModDef { id: "rmc_test_ie_cancel_interact", deps: &[], init: init_cancel_interact };
fn init_cancel_interact(r: &mut Registrar) {
    r.on::<EntityInteract>(Prio::Normal, |ev, _| {
        let s = seen(ev.target, ev.actor.held.map(|s| s.name()));
        INTERACTS.with(|l| l.borrow_mut().push(s));
        ev.cancel = true;
    });
}

/// 给使用物品事件计数。
const COUNT_USE: ModDef = ModDef { id: "rmc_test_ie_count_use", deps: &[], init: init_count_use };
fn init_count_use(r: &mut Registrar) {
    r.on::<UseItem>(Prio::Normal, |_, _| USES.with(|n| *n.borrow_mut() += 1));
}

/// 记下并取消所有攻击实体事件。
const CANCEL_ATTACK: ModDef = ModDef { id: "rmc_test_ie_cancel_attack", deps: &[], init: init_cancel_attack };
fn init_cancel_attack(r: &mut Registrar) {
    r.on::<AttackEntity>(Prio::Normal, |ev, _| {
        let s = seen(ev.target, ev.actor.held.map(|s| s.name()));
        ATTACKS.with(|l| l.borrow_mut().push(s));
        ev.cancel = true;
    });
}

// ---------------- 测试环境 ----------------

fn hooks_of(mods: &[&ModDef]) -> Arc<Hooks> {
    Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查"))
}

/// 游戏模组列表里的 Carry On：写死的搬运要模组列表里有它才搬得起来（mod-client-render D7）。
fn carryon() -> &'static ModDef {
    modlist::ALL.iter().copied().find(|m| m.id == "carryon").expect("游戏的模组列表里应有 carryon")
}

/// 模组列表只有 incontrol 的事件总线（规则目录是空的临时目录，用完删掉）。
fn incontrol_only() -> Arc<Hooks> {
    let mods = modlist::selected(Some(&["incontrol"])).unwrap_or_else(|e| panic!("模组列表里应有 incontrol：{e}"));
    assert_eq!(mods.len(), 1, "应只选中 incontrol");
    let rules = RulesDir::new();
    let h = build(&[mods[0]], &Env { rules_dir: rules.path().to_path_buf() }).expect("incontrol 应通过启动检查");
    drop(rules);
    Arc::new(h)
}

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 主手放上 `s`（空的就是空手），副手清空。
fn hold(r: &mut Rig, s: Option<Stack>) {
    r.inv.items[r.inv.selected] = s;
    r.inv.offhand = None;
}

fn main_hand(r: &Rig) -> Option<Stack> {
    r.inv.items[r.inv.selected]
}

/// 养熟这只羊（农场模块信任过、喂饱了）：野羊第一次喂小麦是变信任，养熟的才进求偶（规格「不订阅时喂食照常」的前提）。
fn tame(r: &mut Rig, id: u32) {
    let i = r.mobs.find(id).expect("羊应在");
    r.mobs.list[i].trust();
    assert!(r.mobs.list[i].kept(), "前提：羊应是养熟了的");
}

/// 攻击冷却蓄满（新建 `Rig` 时就是满的，这里守一下前提）。
fn assert_full_strength(r: &Rig) {
    assert!(r.it.hands.attack_strength() >= 20, "前提：攻击冷却应是蓄满的，实际 {}", r.it.hands.attack_strength());
}

// ---------------- 没有处理器时行为不变 ----------------

// interaction-events / 没有处理器时行为不变 / 不订阅时打生物照常
#[test]
fn 不订阅时打生物照常() {
    let mut r = Rig::new(incontrol_only(), GameMode::Survival);
    hold(&mut r, None);
    let sheep = r.mob_ahead(Kind::Sheep, false);
    assert_eq!(r.mob(sheep).unwrap().health, 8.0, "前提：满血的成年羊是 8 点血");
    assert_full_strength(&r);
    r.left_click();
    assert_eq!(r.mob(sheep).expect("羊应还活着").health, 7.0, "空手打一下羊应剩 7 点血");
}

// interaction-events / 没有处理器时行为不变 / 不订阅时喂食照常
#[test]
fn 不订阅时喂食照常() {
    let mut r = Rig::new(incontrol_only(), GameMode::Survival);
    hold(&mut r, Some(stack("wheat", 2)));
    let sheep = r.mob_ahead(Kind::Sheep, false);
    tame(&mut r, sheep);
    assert_eq!(r.mob(sheep).unwrap().love, 0, "前提：羊开始不在求偶状态");
    r.right_click();
    let left = main_hand(&r).expect("手里应还有小麦");
    assert_eq!((left.name(), left.count), ("wheat", 1), "手里应剩 1 个小麦");
    assert!(r.mob(sheep).unwrap().love > 0, "羊应进入求偶状态");
}

// interaction-events / 没有处理器时行为不变 / 搬起生物的那一下不触发
#[test]
fn 搬起生物的那一下不触发() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&RECORD, carryon()]), GameMode::Survival);
    hold(&mut r, None);
    r.mob_ahead(Kind::Chicken, false);
    r.shift = true;
    r.right_click();
    r.shift = false;
    assert!(r.carried().is_some(), "前提：潜行空手右键鸡，Carry On 应把它搬了起来");
    assert_eq!(interacts().len(), 0, "搬起生物的那一下不应触发右键实体事件");
}

// interaction-events / 没有处理器时行为不变 / 搬着东西时右键不触发
#[test]
fn 搬着东西时右键不触发() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&RECORD, carryon()]), GameMode::Survival);
    r.carry_chest();
    r.mob_ahead(Kind::Sheep, false);
    r.right_click();
    assert_eq!(interacts().len(), 0, "搬着东西时右键不应触发右键实体事件");
}

// ---------------- 右键实体事件 ----------------

// interaction-events / 右键实体事件 / 触发一次并带着生物
#[test]
fn 右键实体_触发一次并带着生物() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&RECORD]), GameMode::Survival);
    hold(&mut r, Some(stack("wheat", 2)));
    r.mob_ahead(Kind::Sheep, false);
    r.right_click();
    let got = interacts();
    assert_eq!(got.len(), 1, "处理器应收到 1 次，实际 {got:?}");
    assert_eq!(got[0].kind, Kind::Sheep, "生物应是羊");
    assert!(!got[0].baby, "羊应不是幼年");
    assert_eq!(got[0].held, Some("wheat"), "玩家主手应是小麦");
}

// interaction-events / 右键实体事件 / 取消后生物不反应
#[test]
fn 右键实体_取消后生物不反应() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&CANCEL_INTERACT]), GameMode::Survival);
    hold(&mut r, Some(stack("wheat", 2)));
    let sheep = r.mob_ahead(Kind::Sheep, false);
    tame(&mut r, sheep);
    r.right_click();
    assert_eq!(interacts().len(), 1, "取消的处理器应收到 1 次（事件要先触发，取消才有意义）");
    let left = main_hand(&r).expect("手里应还有小麦");
    assert_eq!((left.name(), left.count), ("wheat", 2), "取消后手里应还是 2 个小麦");
    assert_eq!(r.mob(sheep).unwrap().love, 0, "取消后羊不应进入求偶状态");
}

// interaction-events / 右键实体事件 / 取消后物品还能对空用
#[test]
fn 右键实体_取消后物品还能对空用() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&CANCEL_INTERACT, &COUNT_USE]), GameMode::Survival);
    r.p.vitals.food = 10;
    hold(&mut r, Some(stack("apple", 1)));
    r.mob_ahead(Kind::Sheep, false);
    r.right_click();
    assert_eq!(interacts().len(), 1, "取消的处理器应收到 1 次");
    assert_eq!(uses(), 1, "取消右键实体事件后，苹果应照常对空使用，使用物品事件计数应是 1");
}

// interaction-events / 右键实体事件 / 空手也触发
#[test]
fn 右键实体_空手也触发() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&RECORD]), GameMode::Survival);
    hold(&mut r, None);
    r.shift = false;
    r.mob_ahead(Kind::Sheep, false);
    r.right_click();
    let got = interacts();
    assert_eq!(got.len(), 1, "处理器应收到 1 次，实际 {got:?}");
    assert_eq!(got[0].held, None, "玩家主手应是空的");
}

// ---------------- 攻击实体事件 ----------------

// interaction-events / 攻击实体事件 / 触发一次并带着生物
#[test]
fn 攻击实体_触发一次并带着生物() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&RECORD]), GameMode::Survival);
    hold(&mut r, None);
    let sheep = r.mob_ahead(Kind::Sheep, false);
    assert_full_strength(&r);
    r.left_click();
    let got = attacks();
    assert_eq!(got.len(), 1, "处理器应收到 1 次，实际 {got:?}");
    assert_eq!(got[0].kind, Kind::Sheep, "生物应是羊");
    assert_eq!(got[0].health, 8.0, "收到时羊的血量应是 8（伤害结算之前）");
    assert_eq!(r.mob(sheep).expect("羊应还活着").health, 7.0, "之后羊应剩 7 点血");
}

// interaction-events / 攻击实体事件 / 取消后不掉血
#[test]
fn 攻击实体_取消后不掉血() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&CANCEL_ATTACK]), GameMode::Survival);
    let sword = stack("iron_sword", 1);
    assert_eq!(sword.damage, 0, "前提：铁剑没用过");
    hold(&mut r, Some(sword));
    let sheep = r.mob_ahead(Kind::Sheep, false);
    let (pos0, vel0) = {
        let m = r.mob(sheep).unwrap();
        assert_eq!(m.health, 8.0, "前提：满血的成年羊是 8 点血");
        (m.pos, m.vel)
    };
    assert_full_strength(&r);
    r.left_click();
    assert_eq!(attacks().len(), 1, "取消的处理器应收到 1 次");
    let m = r.mob(sheep).expect("羊应还活着");
    assert_eq!(m.health, 8.0, "取消后羊应还是 8 点血");
    assert_eq!(m.pos, pos0, "取消后羊的位置不应变");
    assert_eq!(m.vel, vel0, "取消后羊的速度不应变（没有击退）");
    let held = main_hand(&r).expect("铁剑应还在手里");
    assert_eq!(held.name(), "iron_sword");
    assert_eq!(held.damage, 0, "取消后铁剑用掉的耐久应还是 0");
}

// interaction-events / 攻击实体事件 / 取消后冷却照样重置
#[test]
fn 攻击实体_取消后冷却照样重置() {
    clear_all();
    let mut r = Rig::new(hooks_of(&[&CANCEL_ATTACK]), GameMode::Survival);
    hold(&mut r, None);
    r.mob_ahead(Kind::Sheep, false);
    assert_full_strength(&r);
    r.left_click();
    assert_eq!(attacks().len(), 1, "处理器应在第一下收到 1 次");
    // 处理器读不到冷却：在第二下之前断言冷却不是满的（第二下收到时冷却就是这时的值）
    assert!(r.it.hands.attack_strength() < 20, "取消后攻击冷却应照样重置，实际蓄了 {} 刻", r.it.hands.attack_strength());
    r.left_click();
    assert_eq!(attacks().len(), 2, "处理器应在第二下又收到 1 次");
}
