//! client 层的模组事件场景测试（openspec 变更 mod-event-bus，specs/mod-events/spec.md）。
//!
//! 只写和 client 有关的场景：命令真的进了物品栏、显示出提示，以及在 client 触发的左键、右键、使用物品、玩家每刻，
//! 还有通过 `Interact` 驱动的挖、放、刷怪蛋。其余场景在 `crates/sim/tests/scenario_mod_events.rs` 测过。
//!
//! 不驱动 `Controller`：每刻直接调 `Interact::tick`（结尾会执行 `lv.events` 里的玩家命令），
//! 玩家每刻事件直接调 `hooks::player_tick`。
//!
//! cargo 的测试多线程并行跑：处理器要记东西就写进 `thread_local!`，每个测试开头清空。

use crate::hooks;
use crate::interact::{EditWorld, Event as Ui, Interact};
use crate::inventory::{Inventory, Stack};
use crate::testkit::{Flat, nobody};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::{BreakBlock, Cmd, Env, Hooks, LeftClickBlock, MobSpawn, ModDef, PlaceBlock, PlayerTick, Prio, Registrar, UseItem, UseItemOn, build};
use sim::level::{Event, Level};
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 记录 ----------------

thread_local! {
    /// 各事件被调用的次数（事件名 → 次数）。
    static COUNT: RefCell<BTreeMap<&'static str, u32>> = const { RefCell::new(BTreeMap::new()) };
    /// 放置事件看到的位置。
    static PLACED_AT: RefCell<Vec<IVec3>> = const { RefCell::new(Vec::new()) };
    /// 右键方块事件看到的面。
    static FACES: RefCell<Vec<IVec3>> = const { RefCell::new(Vec::new()) };
    /// 玩家每刻事件里的游戏刻。
    static TICKS: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn bump(name: &'static str) {
    COUNT.with(|c| *c.borrow_mut().entry(name).or_insert(0) += 1);
}

fn count(name: &'static str) -> u32 {
    COUNT.with(|c| c.borrow().get(name).copied().unwrap_or(0))
}

fn clear_all() {
    COUNT.with(|c| c.borrow_mut().clear());
    PLACED_AT.with(|l| l.borrow_mut().clear());
    FACES.with(|l| l.borrow_mut().clear());
    TICKS.with(|l| l.borrow_mut().clear());
}

// ---------------- 测试环境 ----------------

fn id(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

fn hooks_of(mods: &[&ModDef]) -> Arc<Hooks> {
    Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查"))
}

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level、Mobs 和交互状态。Level 和 Mobs 都装上同一套事件总线。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    mobs: Mobs,
    it: Interact,
}

impl Rig {
    /// 生存模式玩家站在 `feet`，在地上，朝 +Z（y_rot = 0）。
    fn new(mods: &[&ModDef], feet: DVec3) -> Self {
        let h = hooks_of(mods);
        let mut lv = Level::new(1);
        lv.set_hooks(h.clone());
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(h);
        let mut p = Player::new(feet, GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
        Self { p, inv: Inventory::default(), w: Flat::default(), lv, mobs, it: Interact::default() }
    }

    /// 站在 (0.5,64,0.5) 的石头上。
    fn on_stone(mods: &[&ModDef]) -> Self {
        Self::new(mods, DVec3::new(0.5, 64.0, 0.5))
    }

    /// 走一刻交互。
    fn tick(&mut self) {
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
    }

    /// 俯仰对准 `target`（偏航不变，测试里都朝 +Z 或正下方）。
    fn aim(&mut self, target: DVec3) {
        let d = target - (self.p.pos + DVec3::Y * self.p.eye_height_target() as f64);
        self.p.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }

    /// 按下一次右键，走一刻。
    fn right_click(&mut self) {
        self.it.press_use();
        self.tick();
        self.it.ready_use();
    }

    /// 物品栏 36 格里某种物品的总数。
    fn held_total(&self, name: &str) -> u32 {
        self.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
    }

    /// 放一个箱子并建好方块实体。
    fn chest_at(&mut self, pos: IVec3) {
        self.w.apply(&[(pos.to_array(), id("chest"))]);
        self.lv.restore(pos, sim::level::Kind::Chest, sim::level::BlockEntity::default());
    }

    fn opened(&self) -> bool {
        self.it.events.iter().any(|e| matches!(e, Ui::Open(_)))
    }
}

/// 方块掉出来的东西：名字 → 总个数。
fn pops(events: &[Event]) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for e in events {
        if let Event::Pop { stack, .. } = e {
            *m.entry(stack.name()).or_insert(0) += stack.count as u32;
        }
    }
    m
}

/// 扔出来的东西：名字 → 总个数。
fn throws(events: &[Event]) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for e in events {
        if let Event::Throw { stack, .. } = e {
            *m.entry(stack.name()).or_insert(0) += stack.count as u32;
        }
    }
    m
}

/// 物品栏 36 格的样子：(名字, 个数)。
fn snapshot(inv: &Inventory) -> Vec<Option<(&'static str, u8)>> {
    inv.items.iter().map(|s| s.map(|s| (s.name(), s.count))).collect()
}

// ---------------- 取消 ----------------

fn give_then_cancel(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, ctx| {
        bump("break");
        ctx.cmd(Cmd::Give(Stack::named("diamond", 1).unwrap()));
        ev.cancel = true;
    });
}
const GIVE_CANCEL: ModDef = ModDef { id: "givecancel", deps: &[], init: give_then_cancel };

// mod-events / 取消 / 取消后命令照样执行
#[test]
fn cancelled_commands_still_run() {
    clear_all();
    let mut g = Rig::on_stone(&[&GIVE_CANCEL]);
    g.inv.items[0] = Some(stack("iron_pickaxe", 1));
    g.p.x_rot = 90.0; // 正下方 (0,63,0) 的石头
    g.it.press_attack();
    g.it.attack_down = true;
    // 挖到破坏方块事件触发为止（铁镐挖石头约 8 刻），触发那一刻就松手，免得再挖一次
    let mut n = 0;
    while count("break") == 0 && n < 200 {
        g.tick();
        n += 1;
    }
    g.it.attack_down = false;
    assert_eq!(count("break"), 1, "200 刻内应挖完并触发一次破坏方块事件（挖了 {n} 刻）");
    assert_eq!(g.w.block(0, 63, 0), STONE, "方块应还在");
    assert_eq!(g.held_total("diamond"), 1, "物品栏里应多了 1 个钻石");
}

// ---------------- 处理器通过命令改动世界 ----------------

fn give_three(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::Give(Stack::named("diamond", 3).unwrap())));
}
const GIVE_THREE: ModDef = ModDef { id: "givethree", deps: &[], init: give_three };

// mod-events / 处理器通过命令改动世界 / 给玩家物品，放不下的掉在脚下
#[test]
fn give_overflow_drops_at_feet() {
    clear_all();
    let mut g = Rig::on_stone(&[&GIVE_THREE]);
    for s in g.inv.items.iter_mut() {
        *s = Some(stack("stone", 64));
    }
    let before = snapshot(&g.inv);
    g.lv.events.clear();
    hooks::player_tick(1, &mut g.p, &mut g.inv, &mut g.w, &mut g.lv, &mut g.it.note);
    assert_eq!(snapshot(&g.inv), before, "物品栏不应有变化");
    assert!(g.inv.offhand.is_none(), "副手也不应多出东西");
    let feet = g.p.pos.floor().as_ivec3();
    let at_feet: u32 = g.lv.events.iter().filter_map(|e| if let Event::Pop { pos, stack } = e { (*pos == feet && stack.name() == "diamond").then_some(stack.count as u32) } else { None }).sum();
    assert_eq!(at_feet, 3, "玩家脚下 {feet} 应掉出 3 个钻石：{:?}", pops(&g.lv.events));
    assert_eq!(pops(&g.lv.events), BTreeMap::from([("diamond", 3)]), "别处不应掉东西");
}

fn hurt_all(r: &mut Registrar) {
    r.on::<LeftClickBlock>(Prio::Normal, |_, ctx| {
        bump("left");
        ctx.cmd(Cmd::Damage(4.0));
        ctx.cmd(Cmd::Fire(3));
        ctx.cmd(Cmd::Potion(Effect::Speed, 100, 1));
        ctx.cmd(Cmd::Message("不许砍".to_string()));
    });
}
const HURT: ModDef = ModDef { id: "hurt", deps: &[], init: hurt_all };

// mod-events / 处理器通过命令改动世界 / 扣血、着火、药水效果、提示
#[test]
fn damage_fire_potion_message() {
    // 规格没说是哪个事件交出的命令；这里用左键方块事件（在 client 触发，这一刻结尾执行）。
    clear_all();
    let mut g = Rig::on_stone(&[&HURT]);
    g.p.x_rot = 90.0;
    assert_eq!(g.p.vitals.health, 20.0, "开始时应满血");
    g.it.press_attack();
    g.tick();
    g.it.attack_down = false;
    assert_eq!(count("left"), 1, "左键方块事件应触发一次");
    assert_eq!(g.p.vitals.health, 16.0, "血量");
    assert!(g.p.vitals.fire >= 60, "着火剩余刻数 {} 应不少于 60", g.p.vitals.fire);
    let speed: Vec<_> = g.p.vitals.effects.iter().filter(|e| e.0 == Effect::Speed).map(|e| (e.1, e.2)).collect();
    assert_eq!(speed, vec![(100, 1)], "速度效果：剩余 100 刻，等级 1（从 0 数）");
    assert_eq!(g.it.note.as_deref(), Some("不许砍"), "快捷栏上方的提示");
}

// ---------------- 没有处理器时行为不变 ----------------

// mod-events / 没有处理器时行为不变 / 不装模组挖石头
#[test]
fn no_mods_dig_stone() {
    clear_all();
    let mut g = Rig::on_stone(&[]);
    g.inv.items[0] = Some(stack("wooden_pickaxe", 1));
    g.p.x_rot = 90.0;
    g.lv.events.clear();
    g.it.press_attack();
    g.it.attack_down = true;
    let mut n = 0;
    while g.w.block(0, 63, 0) != AIR && n < 200 {
        g.tick();
        n += 1;
    }
    g.it.attack_down = false;
    assert_eq!(g.w.block(0, 63, 0), AIR, "200 刻内应挖掉石头（挖了 {n} 刻）");
    assert_eq!(pops(&g.lv.events), BTreeMap::from([("cobblestone", 1)]), "应掉出 1 个圆石");
    assert!(throws(&g.lv.events).is_empty(), "不应扔出别的：{:?}", throws(&g.lv.events));
    let pick = g.inv.items[0].expect("木镐应还在");
    assert_eq!((pick.name(), pick.damage), ("wooden_pickaxe", 1), "木镐耐久减 1");
}

// ---------------- 破坏方块事件 ----------------

fn cancel_breaks(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, _| {
        bump("break");
        ev.cancel = true;
    });
}
const NO_BREAK: ModDef = ModDef { id: "nobreak", deps: &[], init: cancel_breaks };

// mod-events / 破坏方块事件 / 取消挖掘
#[test]
fn cancel_dig() {
    clear_all();
    let mut g = Rig::on_stone(&[&NO_BREAK]);
    g.inv.items[0] = Some(stack("iron_pickaxe", 1));
    g.p.x_rot = 90.0;
    g.lv.events.clear();
    let tired = g.p.vitals.exhaustion;
    g.it.press_attack();
    g.it.attack_down = true;
    let mut n = 0;
    while count("break") == 0 && n < 200 {
        g.tick();
        n += 1;
    }
    g.it.attack_down = false;
    g.tick();
    assert!(count("break") >= 1, "200 刻内应挖完（破坏方块事件触发）");
    assert_eq!(g.w.block(0, 63, 0), STONE, "石头应还在");
    assert!(pops(&g.lv.events).is_empty() && throws(&g.lv.events).is_empty(), "不应有掉落：{:?}", pops(&g.lv.events));
    let pick = g.inv.items[0].expect("铁镐应还在");
    assert_eq!((pick.name(), pick.damage), ("iron_pickaxe", 0), "铁镐耐久不变");
    // 规格：玩家不因此消耗饥饿
    assert_eq!(g.p.vitals.exhaustion, tired, "取消挖掘不应加疲劳");
}

// ---------------- 放置事件 ----------------

fn cancel_places(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, _| {
        bump("place");
        PLACED_AT.with(|l| l.borrow_mut().push(ev.pos));
        ev.cancel = true;
    });
}
const NO_PLACE: ModDef = ModDef { id: "noplace", deps: &[], init: cancel_places };

// mod-events / 放置事件 / 取消放置
#[test]
fn cancel_place() {
    clear_all();
    // 站在 (0,63,-1) 上，朝 +Z 对准 (0,63,0) 顶面的中心；放下的 (0,64,0) 不和玩家的碰撞箱重叠
    let mut g = Rig::new(&[&NO_PLACE], DVec3::new(0.5, 64.0, -0.5));
    g.aim(DVec3::new(0.5, 64.0, 0.5));
    g.inv.items[0] = Some(stack("dirt", 64));
    g.right_click();
    assert_eq!(PLACED_AT.with(|l| l.borrow().clone()), vec![IVec3::new(0, 64, 0)], "放置事件应在 (0,64,0) 触发一次");
    assert_eq!(g.w.block(0, 64, 0), AIR, "(0,64,0) 应还是空气");
    let s = g.inv.items[0].expect("手里应还有泥土");
    assert_eq!((s.name(), s.count), ("dirt", 64), "手里应还是 64 个泥土");
}

// mod-events / 放置事件 / 不挡方块自己的反应
#[test]
fn place_cancel_keeps_block_reaction() {
    clear_all();
    let mut g = Rig::on_stone(&[&NO_PLACE]);
    g.chest_at(IVec3::new(0, 64, 1));
    g.p.x_rot = 48.0; // 朝 +Z 看向 (0,64,1) 的箱子
    g.inv.items[0] = Some(stack("dirt", 64));
    g.right_click();
    assert!(g.opened(), "箱子的界面应打开：{} 个界面事件", g.it.events.len());
}

// ---------------- 左键方块事件 ----------------

fn record_left(r: &mut Registrar) {
    r.on::<LeftClickBlock>(Prio::Normal, |_, _| bump("left"));
}
const LEFT_REC: ModDef = ModDef { id: "leftrec", deps: &[], init: record_left };

// mod-events / 左键方块事件 / 按住只触发一次
#[test]
fn left_click_hold_fires_once() {
    clear_all();
    let mut g = Rig::on_stone(&[&LEFT_REC]);
    g.p.x_rot = 90.0; // 空手挖石头要 150 刻，10 刻里挖不完，目标不变
    g.it.press_attack();
    g.it.attack_down = true;
    for _ in 0..10 {
        g.tick();
    }
    g.it.attack_down = false;
    assert_eq!(g.w.block(0, 63, 0), STONE, "前提：10 刻里石头没被挖掉");
    assert_eq!(count("left"), 1, "左键方块事件应只触发 1 次");
}

fn cancel_left(r: &mut Registrar) {
    r.on::<LeftClickBlock>(Prio::Normal, |ev, _| {
        bump("left");
        ev.cancel = true;
    });
}
const NO_LEFT: ModDef = ModDef { id: "noleft", deps: &[], init: cancel_left };

// mod-events / 左键方块事件 / 取消后不开始挖
#[test]
fn left_click_cancel_no_dig() {
    clear_all();
    let mut g = Rig::on_stone(&[&NO_LEFT]);
    // 拿铁镐：不取消的话 10 刻里就能挖掉，"石头还在"才有意义
    g.inv.items[0] = Some(stack("iron_pickaxe", 1));
    g.p.x_rot = 90.0;
    g.it.press_attack();
    g.it.attack_down = true;
    for _ in 0..10 {
        g.tick();
    }
    let (digging, progress) = g.it.digging();
    g.it.attack_down = false;
    assert!(count("left") >= 1, "左键方块事件应触发过");
    assert_eq!(progress, 0.0, "挖掘进度应是 0");
    assert!(!digging, "不应开始挖");
    assert_eq!(g.w.block(0, 63, 0), STONE, "石头应还在");
}

// ---------------- 右键方块事件 ----------------

fn cancel_use_on(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, _| {
        bump("use_on");
        ev.cancel = true;
    });
}
const NO_USE_ON: ModDef = ModDef { id: "nouseon", deps: &[], init: cancel_use_on };

// mod-events / 右键方块事件 / 取消后箱子不开
#[test]
fn use_on_cancel_chest_stays_closed() {
    clear_all();
    let mut g = Rig::on_stone(&[&NO_USE_ON]);
    g.chest_at(IVec3::new(0, 64, 1));
    g.p.x_rot = 48.0;
    g.right_click();
    assert_eq!(count("use_on"), 1, "右键方块事件应触发一次");
    assert!(!g.opened(), "箱子的界面不应打开");
}

/// 潜行空手右键 (0,64,1) 的箱子，返回有没有抱起来。
fn sneak_lift_chest(mods: &[&ModDef]) -> bool {
    let mut g = Rig::on_stone(mods);
    g.chest_at(IVec3::new(0, 64, 1));
    g.p.x_rot = 48.0;
    g.inv.items = [None; 36];
    g.inv.offhand = None;
    g.it.press_use();
    g.it.tick(&mut g.p, true, &mut g.inv, &mut g.w, &mut g.lv, &mut nobody(&mut g.mobs));
    g.inv.carry.is_some()
}

// design.md D7：Carry On 和原模组一样先于右键方块事件处理，搬成了就不触发事件，取消事件挡不住搬运
#[test]
fn carry_on_lift_before_use_on() {
    clear_all();
    assert!(sneak_lift_chest(&[]), "前提：没有处理器时潜行空手右键能抱起箱子");
    assert!(sneak_lift_chest(&[&NO_USE_ON]), "右键方块事件的处理器取消时，仍应抱起箱子");
    assert_eq!(count("use_on"), 0, "抱起成功时不应触发右键方块事件");
}

fn record_use_on(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, _| {
        bump("use_on");
        FACES.with(|l| l.borrow_mut().push(ev.face));
    });
}
const USE_ON_REC: ModDef = ModDef { id: "useonrec", deps: &[], init: record_use_on };

// mod-events / 右键方块事件 / 一次右键只触发一次
#[test]
fn use_on_fires_once_per_click() {
    clear_all();
    let mut g = Rig::on_stone(&[&USE_ON_REC]);
    // 眼睛高度平视 +Z，点到 (0,65,1) 石头朝 -Z 的侧面
    g.w.apply(&[([0, 65, 1], STONE)]);
    g.aim(DVec3::new(0.5, 64.0 + g.p.eye_height_target() as f64, 1.0));
    g.inv.items[0] = None;
    g.inv.offhand = Some(stack("torch", 1));
    g.right_click();
    assert_eq!(FACES.with(|l| l.borrow().clone()), vec![IVec3::new(0, 0, -1)], "前提：点到的是石头的侧面");
    assert_eq!(count("use_on"), 1, "右键方块事件应只触发 1 次");
}

// mod-events / 右键方块事件：潜行空手右键搬不动的方块，Carry On 抱不起，照样触发一次
#[test]
fn use_on_fires_when_lift_fails() {
    clear_all();
    let mut g = Rig::on_stone(&[&USE_ON_REC]);
    g.w.apply(&[([0, 65, 1], STONE)]);
    g.aim(DVec3::new(0.5, 64.0 + g.p.eye_height_target() as f64, 1.0));
    g.inv.items = [None; 36];
    g.inv.offhand = None;
    g.it.press_use();
    g.it.tick(&mut g.p, true, &mut g.inv, &mut g.w, &mut g.lv, &mut nobody(&mut g.mobs));
    assert!(g.inv.carry.is_none(), "前提：石头抱不起来");
    assert_eq!(FACES.with(|l| l.borrow().clone()), vec![IVec3::new(0, 0, -1)], "前提：点到的是石头的侧面");
    assert_eq!(count("use_on"), 1, "右键方块事件应触发 1 次");
}

// ---------------- 使用物品事件 ----------------

fn cancel_use(r: &mut Registrar) {
    r.on::<UseItem>(Prio::Normal, |ev, _| {
        bump("use");
        ev.cancel = true;
    });
}
const NO_USE: ModDef = ModDef { id: "nouse", deps: &[], init: cancel_use };

// mod-events / 使用物品事件 / 取消后不开始吃
#[test]
fn use_item_cancel_no_eat() {
    clear_all();
    let mut g = Rig::on_stone(&[&NO_USE]);
    g.p.vitals.food = 10;
    g.p.x_rot = -90.0; // 对着天空
    g.inv.items[0] = Some(stack("apple", 3));
    g.right_click();
    assert!(count("use") >= 1, "使用物品事件应触发");
    assert!(g.it.eating.is_none() && !g.p.vitals.using, "玩家不应开始吃");
    let s = g.inv.items[0].expect("苹果应还在");
    assert_eq!((s.name(), s.count), ("apple", 3), "手里的苹果数量不变");
}

// mod-events / 使用物品事件 / 不取消照常吃
#[test]
fn use_item_no_handlers_eats() {
    clear_all();
    let mut g = Rig::on_stone(&[]);
    g.p.vitals.food = 10;
    g.p.x_rot = -90.0;
    g.inv.items[0] = Some(stack("apple", 3));
    g.it.press_use();
    g.it.use_down = true;
    // 按住右键：开始吃最多等过一次右键间隔（4 刻）
    let mut n = 0;
    while !g.p.vitals.using && n < 5 {
        g.tick();
        n += 1;
    }
    assert!(g.p.vitals.using && g.it.eating.is_some(), "玩家应开始吃苹果（等了 {n} 刻）");
}

// ---------------- 生物生成事件 ----------------

fn cancel_spawn(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::Normal, |ev, _| {
        bump("spawn");
        ev.cancel = true;
    });
}
const NO_SPAWN: ModDef = ModDef { id: "nospawn", deps: &[], init: cancel_spawn };

// mod-events / 生物生成事件 / 取消刷怪蛋
#[test]
fn cancel_spawn_egg() {
    clear_all();
    let mut g = Rig::on_stone(&[&NO_SPAWN]);
    g.w.apply(&[([0, 63, 1], id("grass_block"))]);
    g.aim(DVec3::new(0.5, 64.0, 1.5)); // (0,63,1) 草方块顶面的中心
    g.inv.items[0] = Some(stack("cow_spawn_egg", 1));
    let before = g.mobs.list.len();
    g.right_click();
    assert_eq!(count("spawn"), 1, "生物生成事件应触发一次");
    assert_eq!(g.mobs.list.len(), before, "世界里不应多出牛");
    let s = g.inv.items[0].expect("刷怪蛋应还在");
    assert_eq!((s.name(), s.count), ("cow_spawn_egg", 1), "手里应还是 1 个牛刷怪蛋");
}

// ---------------- 玩家每刻事件 ----------------

fn record_ticks(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |ev, _| TICKS.with(|l| l.borrow_mut().push(ev.tick)));
}
const TICK_REC: ModDef = ModDef { id: "tickrec", deps: &[], init: record_ticks };

/// 走 `k` 刻玩家每刻事件，游戏刻从 `start` 起。
fn run_ticks(g: &mut Rig, start: u64, k: u64) {
    for n in start..start + k {
        hooks::player_tick(n, &mut g.p, &mut g.inv, &mut g.w, &mut g.lv, &mut g.it.note);
    }
}

// mod-events / 玩家每刻事件 / 每刻一次
#[test]
fn player_tick_every_tick() {
    clear_all();
    let mut g = Rig::on_stone(&[&TICK_REC]);
    run_ticks(&mut g, 1000, 40);
    let got = TICKS.with(|l| l.borrow().clone());
    assert_eq!(got.len(), 40, "应触发 40 次：{got:?}");
    assert!(got.windows(2).all(|w| w[1] == w[0] + 1), "游戏刻应一次比一次大 1：{got:?}");
}

// mod-events / 玩家每刻事件 / 死了和睡觉时不触发（死了）
#[test]
fn player_tick_not_when_dead() {
    clear_all();
    let mut g = Rig::on_stone(&[&TICK_REC]);
    // 只把血量设成 0 时 alive() 仍为真；走真实的受伤致死
    g.p.hurt(sim::vitals::Cause::Magic, f32::MAX);
    assert!(!g.p.alive(), "前提：玩家已死");
    run_ticks(&mut g, 1000, 20);
    assert!(TICKS.with(|l| l.borrow().is_empty()), "死了以后 20 刻里不应触发");
}

// mod-events / 玩家每刻事件 / 死了和睡觉时不触发（睡觉）
#[test]
fn player_tick_not_when_asleep() {
    clear_all();
    let mut g = Rig::on_stone(&[&TICK_REC]);
    g.p.vitals.asleep = true;
    run_ticks(&mut g, 1000, 20);
    assert!(TICKS.with(|l| l.borrow().is_empty()), "睡着时 20 刻里不应触发");
}

// ---------------- 改玩家的附件（openspec 变更 mod-registry，任务 8.2） ----------------

thread_local! {
    /// 本测试这一份事件总线里 `rmc_test_a:counter` 的键（附件类型登记在每份 `Hooks` 里，要等建好才有）。
    static COUNTER_KEY: std::cell::Cell<Option<sim::hooks::AttachKey<u32>>> = const { std::cell::Cell::new(None) };
}

fn counter_to_5(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| {
        let k = COUNTER_KEY.with(|c| c.get()).expect("测试要先记下 counter 的键");
        ctx.cmd(Cmd::set_data(sim::hooks::Holder::Player, k, 5));
    });
}
const COUNTER_TO_5: ModDef = ModDef { id: "rmc_test_counter_to_5", deps: &[], init: counter_to_5 };

// mod-events / 处理器通过命令改动世界 / 改玩家的附件（走 client 每刻的真实路径 `hooks::player_tick`，交出的命令当场执行；
// sim 层的同一场景在 `crates/sim/tests/scenario_mod_events.rs`）
#[test]
fn 改玩家的附件() {
    crate::testkit::with_test_mods(concat!(module_path!(), "::改玩家的附件"), || {
        let mut g = Rig::on_stone(&[&modtest::TEST_A, &COUNTER_TO_5]);
        let k = modtest::counter(&g.lv.hooks);
        COUNTER_KEY.with(|c| c.set(Some(k)));
        assert!(!g.p.attachments.has_data(k), "前提：玩家上还没有 rmc_test_a:counter");
        run_ticks(&mut g, 1000, 1);
        assert_eq!(g.p.attachments.get(k).copied(), Some(5), "这一刻结束时玩家的 rmc_test_a:counter 应是 5");
    });
}
