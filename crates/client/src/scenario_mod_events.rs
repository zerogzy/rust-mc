//! client 层的模组事件场景测试（openspec 变更 mod-event-bus，specs/mod-events/spec.md）。
//!
//! 只写和 client 有关的场景：命令真的进了物品栏、显示出提示，以及在 client 触发的左键、右键、使用物品、玩家每刻，
//! 还有通过 `Interact` 驱动的挖、放、刷怪蛋。其余场景在 `crates/sim/tests/scenario_mod_events.rs` 测过。
//!
//! 不驱动 `Controller` 的每刻：每刻直接调 `Interact::tick`（结尾会执行 `lv.events` 里的玩家命令），
//! 玩家每刻事件直接调 `hooks::player_tick`。要重生的场景（死着的玩家照常收到命令）用 `Controller` 的
//! 玩家、物品栏和 `Level`，只借它的 `respawn`。
//!
//! cargo 的测试多线程并行跑：处理器要记东西就写进 `thread_local!`，每个测试开头清空。

use crate::hooks;
use crate::interact::{EditWorld, Event as Ui};
use crate::testkit::Interact;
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

    /// 按着潜行（也按着搬运键）按下一次右键，走一刻。
    fn sneak_right_click(&mut self) {
        crate::testkit::carry_key(&mut self.p, &self.lv.hooks, true);
        self.it.press_use();
        self.it.tick(&mut self.p, true, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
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
        self.it.hands.events.iter().any(|e| matches!(e, Ui::Open(_)))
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
    inv.items.iter().map(|s| s.clone().map(|s| (s.name(), s.count))).collect()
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
    hooks::player_tick(1, &mut g.p, &mut g.inv, &mut g.w, &mut g.lv, &mut g.it.hands.note);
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
    assert_eq!(g.it.hands.note, Some("不许砍".into()), "快捷栏上方的提示");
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
    let pick = g.inv.items[0].clone().expect("木镐应还在");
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
    let pick = g.inv.items[0].clone().expect("铁镐应还在");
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
    let s = g.inv.items[0].clone().expect("手里应还有泥土");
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
    assert!(g.opened(), "箱子的界面应打开：{} 个界面事件", g.it.hands.events.len());
}

// 下面三个场景在 sim 层（`crates/sim/tests/scenario_mod_events.rs`）断言了世界和 `place_as` 的返回值，
// 这里走 client 的真实右键，断言物品栏里的数量（openspec 变更 vanilla-parity，design.md D8）。

/// 站在 (0,63,-1) 上，朝 +Z 对准 (0,63,0) 顶面的中心，手拿 `n` 个 `item` 右键一次。
/// 放下的 (0,64,0)、(0,65,0) 不和玩家的碰撞箱重叠。
fn place_on_stone(mods: &[&ModDef], item: &str, n: u8) -> Rig {
    let mut g = Rig::new(mods, DVec3::new(0.5, 64.0, -0.5));
    assert_eq!(g.w.block(0, 63, 0), STONE, "前提：(0,63,0) 是石头");
    g.aim(DVec3::new(0.5, 64.0, 0.5));
    g.inv.items[0] = Some(stack(item, n));
    g.right_click();
    g
}

fn cancel_place_gold(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
        bump("place");
        ev.cancel = true;
        ctx.cmd(Cmd::SetBlock(IVec3::new(0, 64, 0), id("gold_block")));
    });
}
const CANCEL_PLACE_GOLD: ModDef = ModDef { id: "cancelplacegold", deps: &[], init: cancel_place_gold };

// mod-events / 放置事件 / 取消时命令换上的被盖掉
#[test]
fn place_cancel_overrides_cmd_block() {
    clear_all();
    let g = place_on_stone(&[&CANCEL_PLACE_GOLD], "dirt", 64);
    assert_eq!(count("place"), 1, "放置事件应触发一次");
    assert_eq!(reg().block(g.w.block(0, 64, 0)).name, "air", "(0,64,0) 应是空气");
    assert_eq!(g.held_total("dirt"), 64, "手里应还是 64 个泥土");
}

fn place_gold(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |_, ctx| {
        bump("place");
        ctx.cmd(Cmd::SetBlock(IVec3::new(0, 64, 0), id("gold_block")));
    });
}
const PLACE_GOLD: ModDef = ModDef { id: "placegold", deps: &[], init: place_gold };

// mod-events / 放置事件 / 没取消时留着命令换上的
#[test]
fn place_keeps_cmd_block() {
    clear_all();
    let g = place_on_stone(&[&PLACE_GOLD], "dirt", 64);
    assert_eq!(count("place"), 1, "放置事件应触发一次");
    assert_eq!(reg().block(g.w.block(0, 64, 0)).name, "gold_block", "(0,64,0) 应是金块");
    assert_eq!(g.held_total("dirt"), 63, "手里应是 63 个泥土");
}

thread_local! {
    /// 放置事件里处理器读到的 (0,64,0) 和 (0,65,0)。
    static DOOR_SEEN: RefCell<Vec<[BlockId; 2]>> = const { RefCell::new(Vec::new()) };
}

fn see_door_cancel(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
        let seen = [ctx.block(IVec3::new(0, 64, 0)), ctx.block(IVec3::new(0, 65, 0))];
        DOOR_SEEN.with(|l| l.borrow_mut().push(seen));
        ev.cancel = true;
    });
}
const SEE_DOOR_CANCEL: ModDef = ModDef { id: "seedoorcancel", deps: &[], init: see_door_cancel };

// mod-events / 放置事件 / 两格方块只触发一次，取消时两格都还原
#[test]
fn place_two_block_once_both_restored() {
    DOOR_SEEN.with(|l| l.borrow_mut().clear());
    let g = place_on_stone(&[&SEE_DOOR_CANCEL], "oak_door", 1);
    let seen = DOOR_SEEN.with(|l| l.borrow().clone());
    assert_eq!(seen.len(), 1, "放置事件应只触发 1 次");
    let half = |b: BlockId| (reg().block(b).name, reg().get(b, "half"));
    assert_eq!(seen[0].map(half), [("oak_door", Some("lower")), ("oak_door", Some("upper"))], "处理器读到的应是橡木门的下半和上半");
    assert_eq!(reg().block(g.w.block(0, 64, 0)).name, "air", "之后 (0,64,0) 应是空气");
    assert_eq!(reg().block(g.w.block(0, 65, 0)).name, "air", "之后 (0,65,0) 应是空气");
    assert_eq!(g.held_total("oak_door"), 1, "手里应还是 1 个橡木门");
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
    let (digging, progress) = g.it.hands.digging();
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

/// 游戏模组列表里的 Carry On（mod-client-render：模组列表里有 carryon 才能搬）。
fn carryon() -> &'static ModDef {
    modlist::ALL.iter().copied().find(|m| m.id == "carryon").expect("游戏的模组列表里应有 carryon")
}

/// 装着 Carry On 和 `mods`，潜行空手右键 (0,64,1) 的箱子，返回有没有抱起来。
fn sneak_lift_chest(mods: &[&ModDef]) -> bool {
    let mut g = Rig::on_stone(&[&[carryon()], mods].concat());
    g.chest_at(IVec3::new(0, 64, 1));
    g.p.x_rot = 48.0;
    g.inv.items = [const { None }; 36];
    g.inv.offhand = None;
    g.sneak_right_click();
    crate::testkit::carried(&g.p, &g.lv.hooks).is_some()
}

// carryon-logic design.md D6：Carry On 和原模组一样最先处理右键方块事件，搬成了就取消，别的处理器收不到，也挡不住搬运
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
    let mut g = Rig::on_stone(&[carryon(), &USE_ON_REC]);
    g.w.apply(&[([0, 65, 1], STONE)]);
    g.aim(DVec3::new(0.5, 64.0 + g.p.eye_height_target() as f64, 1.0));
    g.inv.items = [const { None }; 36];
    g.inv.offhand = None;
    g.sneak_right_click();
    assert!(crate::testkit::carried(&g.p, &g.lv.hooks).is_none(), "前提：石头抱不起来");
    assert_eq!(FACES.with(|l| l.borrow().clone()), vec![IVec3::new(0, 0, -1)], "前提：点到的是石头的侧面");
    assert_eq!(count("use_on"), 1, "右键方块事件应触发 1 次");
}

// mod-events / 右键方块事件 / Carry On 搬起时不触发
#[test]
fn use_on_not_fired_when_carry_on_lifts() {
    clear_all();
    let mut g = Rig::on_stone(&[carryon(), &USE_ON_REC]);
    let pos = IVec3::new(0, 64, 1);
    g.chest_at(pos);
    g.p.x_rot = 48.0;
    g.inv.items = [const { None }; 36];
    g.inv.offhand = None;
    g.sneak_right_click();
    assert_eq!(g.w.block(pos.x, pos.y, pos.z), AIR, "箱子原来那一格应是空气");
    match crate::testkit::carried(&g.p, &g.lv.hooks) {
        Some(carryon::Carry::Block(b)) => assert_eq!(b.state, id("chest"), "玩家应抱着箱子"),
        other => panic!("玩家应抱着箱子，实际 {other:?}"),
    }
    assert_eq!(count("use_on"), 0, "搬起成功时右键方块事件一次也不应触发");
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
    assert!(g.it.hands.eating.is_none() && !g.p.vitals.using, "玩家不应开始吃");
    let s = g.inv.items[0].clone().expect("苹果应还在");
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
    assert!(g.p.vitals.using && g.it.hands.eating.is_some(), "玩家应开始吃苹果（等了 {n} 刻）");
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
    let s = g.inv.items[0].clone().expect("刷怪蛋应还在");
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
        hooks::player_tick(n, &mut g.p, &mut g.inv, &mut g.w, &mut g.lv, &mut g.it.hands.note);
    }
}

// mod-events / 玩家每刻事件（含死着、睡着） / 每刻一次
#[test]
fn player_tick_every_tick() {
    clear_all();
    let mut g = Rig::on_stone(&[&TICK_REC]);
    run_ticks(&mut g, 1000, 40);
    let got = TICKS.with(|l| l.borrow().clone());
    assert_eq!(got.len(), 40, "应触发 40 次：{got:?}");
    assert!(got.windows(2).all(|w| w[1] == w[0] + 1), "游戏刻应一次比一次大 1：{got:?}");
}

// mod-events / 玩家每刻事件（含死着、睡着） / 死着和睡着时照常触发（死着）
#[test]
fn player_tick_while_dead() {
    clear_all();
    let mut g = Rig::on_stone(&[&TICK_REC]);
    // 只把血量设成 0 时 alive() 仍为真；走真实的受伤致死
    g.p.hurt(sim::vitals::Cause::Magic, f32::MAX);
    assert!(!g.p.alive(), "前提：玩家已死");
    run_ticks(&mut g, 1000, 20);
    assert!(!g.p.alive(), "前提：这 20 刻里玩家一直死着（没有重生）");
    let got = TICKS.with(|l| l.borrow().clone());
    assert_eq!(got.len(), 20, "死着的 20 刻里应触发 20 次：{got:?}");
}

// mod-events / 玩家每刻事件（含死着、睡着） / 死着和睡着时照常触发（睡着）
#[test]
fn player_tick_while_asleep() {
    clear_all();
    let mut g = Rig::on_stone(&[&TICK_REC]);
    g.p.vitals.asleep = true;
    run_ticks(&mut g, 1000, 20);
    assert!(g.p.vitals.asleep, "前提：这 20 刻里玩家一直睡着");
    let got = TICKS.with(|l| l.borrow().clone());
    assert_eq!(got.len(), 20, "睡着的 20 刻里应触发 20 次：{got:?}");
}

// ---------------- 死着的玩家照常收到命令 ----------------

/// 玩家每刻事件：依次交出"扣 100 点血""给玩家 1 个绿宝石"。
fn kill_then_give(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| {
        ctx.cmd(Cmd::Damage(100.0));
        ctx.cmd(Cmd::Give(Stack::named("emerald", 1).unwrap()));
    });
}
const KILL_GIVE: ModDef = ModDef { id: "killgive", deps: &[], init: kill_then_give };

/// 玩家每刻事件：交出"速度效果（speed）100 刻 1 级"。
fn speed_each_tick(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::Potion(Effect::Speed, 100, 1)));
}
const SPEED: ModDef = ModDef { id: "speedtick", deps: &[], init: speed_each_tick };

/// 生存模式的 `Controller` 站在 (0.5,64,0.5)，装上这组模组的事件总线，物品栏各格清空。
fn controller(mods: &[&ModDef]) -> crate::camera::Controller {
    let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.lv.set_hooks(hooks_of(mods));
    c.game.inv.items = [const { None }; 36];
    c.game.inv.armor = [const { None }; 4];
    c.game.inv.offhand = None;
    c.game.inv.carried = None;
    c.game.inv.craft = [const { None }; 9];
    c
}

/// 对 `Controller` 走一刻玩家每刻事件（client 每刻的真实路径），之后把 `lv.events` 全部挪进 `log`，
/// 免得别处取走或清掉，整个过程里出现过的世界事件都留在 `log` 里。
fn ctl_tick(c: &mut crate::camera::Controller, w: &mut Flat, n: u64, log: &mut Vec<Event>) {
    hooks::player_tick(n, &mut c.game.player, &mut c.game.inv, w, &mut c.game.lv, &mut c.game.hands_on.note);
    log.extend(c.game.lv.events.drain(..));
}

/// `events` 里撒出去（`Scatter`）的东西：名字 → 总个数。
fn scatters(events: &[Event]) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for e in events {
        if let Event::Scatter { stack, .. } = e {
            *m.entry(stack.name()).or_insert(0) += stack.count as u32;
        }
    }
    m
}

/// `events` 里落到地上（`Scatter`、`Pop`、`Throw`）的某种物品总数。
fn on_ground(events: &[Event], name: &str) -> u32 {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Scatter { stack, .. } | Event::Pop { stack, .. } | Event::Throw { stack, .. } => (stack.name() == name).then_some(stack.count as u32),
            _ => None,
        })
        .sum()
}

/// 物品栏各格（主栏、盔甲、副手、鼠标上、合成格）里的东西：名字 → 总个数。
fn inv_contents(inv: &Inventory) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    let slots = inv.items.iter().chain(inv.armor.iter()).chain(std::iter::once(&inv.offhand)).chain(std::iter::once(&inv.carried)).chain(inv.craft.iter());
    for s in slots.flatten() {
        *m.entry(s.name()).or_insert(0) += s.count as u32;
    }
    m
}

/// 「物品栏在死的那一刻掉出去」的前半：物品栏里放 3 个钻石，走一刻（处理器扣 100 点血、给 1 个绿宝石）。
/// 返回 `Controller`、测试世界和这一刻里出现过的世界事件。
fn die_with_diamonds() -> (crate::camera::Controller, Flat, Vec<Event>) {
    let mut c = controller(&[&KILL_GIVE]);
    let mut w = Flat::default();
    c.game.inv.items[0] = Some(stack("diamond", 3));
    assert!(c.game.player.alive(), "前提：开始时玩家活着");
    assert_eq!(inv_contents(&c.game.inv), BTreeMap::from([("diamond", 3)]), "前提：物品栏里只有 3 个钻石");
    let mut log = Vec::new();
    c.game.lv.events.clear();
    ctl_tick(&mut c, &mut w, 1000, &mut log);
    (c, w, log)
}

// mod-events / 死着的玩家照常收到命令 / 物品栏在死的那一刻掉出去
#[test]
fn death_drops_inventory_at_once() {
    clear_all();
    let (c, _w, log) = die_with_diamonds();
    assert!(!c.game.player.alive(), "这一刻结束时玩家应已死");
    assert_eq!(scatters(&log), BTreeMap::from([("diamond", 3)]), "应在玩家周围撒出 3 个钻石，别的不撒");
    assert_eq!(on_ground(&log, "diamond"), 3, "地上的钻石应正好 3 个（不应再以别的方式掉一次）");
    assert_eq!(inv_contents(&c.game.inv), BTreeMap::from([("emerald", 1)]), "物品栏里应只有 1 个绿宝石");
}

// mod-events / 死着的玩家照常收到命令 / 死着时给的物品重生后没有了
#[test]
fn death_given_items_gone_after_respawn() {
    clear_all();
    let (mut c, _w, mut log) = die_with_diamonds();
    assert!(!c.game.player.alive(), "前提：玩家已死");
    assert_eq!(inv_contents(&c.game.inv), BTreeMap::from([("emerald", 1)]), "前提：死着时物品栏里有 1 个绿宝石");
    c.respawn();
    log.extend(c.game.lv.events.drain(..));
    assert!(c.game.player.alive(), "前提：重生后玩家活着");
    assert!(inv_contents(&c.game.inv).is_empty(), "重生后物品栏应是空的：{:?}", inv_contents(&c.game.inv));
    assert_eq!(on_ground(&log, "emerald"), 0, "整个过程里地上不应有绿宝石");
}

// mod-events / 死着的玩家照常收到命令 / 死着时加的效果重生后没有了
#[test]
fn death_effects_gone_after_respawn() {
    clear_all();
    let mut c = controller(&[&SPEED]);
    let mut w = Flat::default();
    c.game.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
    assert!(!c.game.player.alive(), "前提：玩家已死");
    let mut log = Vec::new();
    ctl_tick(&mut c, &mut w, 1000, &mut log);
    assert!(!c.game.player.alive(), "前提：这一刻里玩家一直死着");
    let speed: Vec<_> = c.game.player.vitals.effects.iter().filter(|e| e.0 == Effect::Speed).map(|e| (e.1, e.2)).collect();
    assert_eq!(speed, vec![(100, 1)], "前提：死着时处理器交的速度效果应加在玩家身上");
    c.respawn();
    assert!(c.game.player.alive(), "前提：重生后玩家活着");
    assert!(!c.game.player.vitals.effects.iter().any(|e| e.0 == Effect::Speed), "重生后玩家身上不应有速度效果：{:?}", c.game.player.vitals.effects);
}

// ---------------- 往玩家物品栏里加物品的命令（openspec 变更 vanilla-parity） ----------------

/// 玩家每刻事件：交出 `InventoryAdd`：`n` 个钻石，后续命令是"提示 满了"。
fn add_diamonds(ctx: &mut sim::hooks::Ctx<'_>, n: i32) {
    ctx.cmd(Cmd::InventoryAdd { item: Stack::named("diamond", 1).unwrap(), count: n, or_else: vec![Cmd::Message("满了".to_string())] });
}

fn add_100(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| add_diamonds(ctx, 100));
}
const ADD_100: ModDef = ModDef { id: "add100", deps: &[], init: add_100 };

fn add_0(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| add_diamonds(ctx, 0));
}
const ADD_0: ModDef = ModDef { id: "add0", deps: &[], init: add_0 };

fn add_3(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| add_diamonds(ctx, 3));
}
const ADD_3: ModDef = ModDef { id: "add3", deps: &[], init: add_3 };

/// 走一刻玩家每刻事件（client 每刻的真实路径，交出的命令当场执行）；返回这一刻里出现过的世界事件。
fn run_add(g: &mut Rig) -> Vec<Event> {
    g.lv.events.clear();
    assert!(g.it.hands.note.is_none(), "前提：开始时没有提示");
    hooks::player_tick(1000, &mut g.p, &mut g.inv, &mut g.w, &mut g.lv, &mut g.it.hands.note);
    g.lv.events.drain(..).collect()
}

/// 生存模式玩家站在 (0.5,64,0.5)，物品栏 36 格和副手清空。
fn empty_rig(mods: &[&ModDef]) -> Rig {
    let mut g = Rig::on_stone(mods);
    g.inv.items = [const { None }; 36];
    g.inv.offhand = None;
    g
}

// mod-events / 往玩家物品栏里加物品的命令 / 超过一组的拆开放
#[test]
fn inventory_add_splits_over_a_stack() {
    clear_all();
    let mut g = empty_rig(&[&ADD_100]);
    let log = run_add(&mut g);
    let s = snapshot(&g.inv);
    assert_eq!(s[0], Some(("diamond", 64)), "第 1 格应是 64 个钻石：{s:?}");
    assert_eq!(s[1], Some(("diamond", 36)), "第 2 格应是 36 个钻石：{s:?}");
    assert!(s[2..].iter().all(|x| x.is_none()), "其余格应是空的：{s:?}");
    assert!(g.inv.offhand.is_none(), "副手应是空的");
    assert_eq!(g.it.hands.note, None, "快捷栏上方不应有提示");
    assert_eq!(on_ground(&log, "diamond"), 0, "地上不应有钻石");
}

// mod-events / 往玩家物品栏里加物品的命令 / 没全放进去时执行后续命令
#[test]
fn inventory_add_partial_runs_or_else() {
    clear_all();
    let mut g = empty_rig(&[&ADD_100]);
    const EMPTY: usize = 20;
    for (i, s) in g.inv.items.iter_mut().enumerate() {
        if i != EMPTY {
            *s = Some(stack("stone", 64));
        }
    }
    let log = run_add(&mut g);
    let s = snapshot(&g.inv);
    assert_eq!(s[EMPTY], Some(("diamond", 64)), "空着的那一格应是 64 个钻石：{s:?}");
    assert!(s.iter().enumerate().filter(|(i, _)| *i != EMPTY).all(|(_, x)| *x == Some(("stone", 64))), "其余格应还是石头：{s:?}");
    assert_eq!(g.it.hands.note, Some("满了".into()), "快捷栏上方的提示");
    assert_eq!(on_ground(&log, "diamond"), 0, "地上不应有钻石");
}

// mod-events / 往玩家物品栏里加物品的命令 / 数量是 0 时不成功
#[test]
fn inventory_add_zero_fails() {
    clear_all();
    let mut g = empty_rig(&[&ADD_0]);
    run_add(&mut g);
    assert!(inv_contents(&g.inv).is_empty(), "物品栏应还是空的：{:?}", inv_contents(&g.inv));
    assert_eq!(g.it.hands.note, Some("满了".into()), "快捷栏上方的提示");
}

// mod-events / 往玩家物品栏里加物品的命令 / 创造模式放不下也算成功
#[test]
fn inventory_add_creative_full_succeeds() {
    clear_all();
    let mut g = empty_rig(&[&ADD_3]);
    g.p = Player::new(g.p.pos, GameMode::Creative);
    for s in g.inv.items.iter_mut() {
        *s = Some(stack("stone", 64));
    }
    let before = snapshot(&g.inv);
    let log = run_add(&mut g);
    assert_eq!(snapshot(&g.inv), before, "物品栏不应有变化");
    assert!(g.inv.offhand.is_none(), "副手也不应多出东西");
    assert_eq!(g.it.hands.note, None, "快捷栏上方不应有提示");
    assert_eq!(on_ground(&log, "diamond"), 0, "地上不应有钻石");
}

// ---------------- 在玩家身上生成掉落物的命令（openspec 变更 vanilla-parity） ----------------

fn spawn_3(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::SpawnAtPlayer { item: Stack::named("diamond", 1).unwrap(), count: 3, dy: 1.05 }));
}
const SPAWN_3: ModDef = ModDef { id: "spawn3", deps: &[], init: spawn_3 };

fn spawn_0(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::SpawnAtPlayer { item: Stack::named("diamond", 1).unwrap(), count: 0, dy: 1.05 }));
}
const SPAWN_0: ModDef = ModDef { id: "spawn0", deps: &[], init: spawn_0 };

// mod-events / 在玩家身上生成掉落物的命令 / 在玩家身上生成掉落物
#[test]
fn spawn_at_player_drops() {
    clear_all();
    let mut g = Rig::on_stone(&[&SPAWN_3]);
    assert_eq!(g.p.pos, DVec3::new(0.5, 64.0, 0.5), "前提：玩家站在 (0.5,64,0.5)");
    let log = run_add(&mut g);
    let thrown: Vec<_> = log.iter().filter_map(|e| if let Event::Throw { pos, vel, stack } = e { Some((*pos, *vel, stack.clone())) } else { None }).collect();
    assert_eq!(throws(&log), BTreeMap::from([("diamond", 3)]), "应掉出 3 个钻石，别的不掉：{thrown:?}");
    assert_eq!(on_ground(&log, "diamond"), 3, "地上的钻石应正好 3 个");
    for (pos, vel, _) in &thrown {
        assert!((*pos - DVec3::new(0.5, 65.05, 0.5)).length() < 1e-6, "起点应在 (0.5,65.05,0.5)：{pos}");
        assert!((vel.y - 0.2).abs() < 1e-6, "竖直初速度应是 0.2：{vel}");
        assert!((-0.1..0.1).contains(&vel.x) && (-0.1..0.1).contains(&vel.z), "水平初速度应在 -0.1 到 0.1 之间：{vel}");
    }
}

// mod-events / 在玩家身上生成掉落物的命令 / 数量是 0 时不生成
#[test]
fn spawn_at_player_zero_nothing() {
    clear_all();
    let mut g = Rig::on_stone(&[&SPAWN_0]);
    let log = run_add(&mut g);
    assert_eq!(on_ground(&log, "diamond"), 0, "不应有钻石掉落物");
    assert!(pops(&log).is_empty() && throws(&log).is_empty() && scatters(&log).is_empty(), "不应有任何掉落物：{log:?}");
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

// ---------------- 世界事件（openspec 变更 mod-registry，任务 9.3） ----------------

/// 世界加载、保存、卸载事件的场景（规格 `openspec/specs/mod-events/spec.md`
/// 「世界加载事件」「世界保存事件」「世界卸载事件」，design.md D7、D8、D13）。
///
/// 约定：
/// - 打开、保存、关闭世界走 `session::open` / `session::save` / `session::close`，和游戏里进世界、保存、回到标题、退出同一条路；
/// - 世界建在系统临时目录下的 `rmc-test-*`（`save::testkit::temp_root`），由 [`Rig`] 丢掉时（断言失败也算）等存档线程写完再删掉；
/// - 事件总线用本测试自己的模组列表 `sim::hooks::build` 出来；要用 `rmc_test_a` 的附件时列表里同时放 `TEST_A`，
///   测试本体用 `with_test_mods` 在子进程里跑，附件键从建好的 `Hooks` 取（`modtest::counter` / `modtest::saves`），存进 thread_local 给处理器用；
/// - 处理器把事件名记进本线程的记录（事件在调 `session` 的线程上同步触发），每个测试开头清空；
/// - 期望值一律来自规格。
mod level_events {
    use crate::gui::menu::NewWorld;
    use crate::options::Options;
    use crate::save::{self, testkit::temp_root};
    use crate::session::{self, Config, Info, Opened};
    use crate::testkit::with_test_mods;
    use modtest::{RulesDir, TEST_A, counter, saves};
    use sim::hooks::{AttachKey, Cmd, Env, Holder, Hooks, LevelLoad, LevelSave, LevelUnload, ModDef, PlayerTick, Prio, Registrar, build};
    use sim::level::Level;
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    // ---------------- 记录 ----------------

    const LOAD: &str = "世界加载";
    const SAVE: &str = "世界保存";
    const UNLOAD: &str = "世界卸载";
    const TICK: &str = "玩家每刻";

    thread_local! {
        /// 处理器按触发顺序记下的事件名。
        static LOG: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
        /// 本测试这一份事件总线里要改的附件（`rmc_test_a:counter` 或 `rmc_test_a:saves`）的键。
        static KEY: Cell<Option<AttachKey<u32>>> = const { Cell::new(None) };
    }

    fn note(name: &'static str) {
        LOG.with(|l| l.borrow_mut().push(name));
    }

    fn log() -> Vec<&'static str> {
        LOG.with(|l| l.borrow().clone())
    }

    fn count(name: &str) -> usize {
        LOG.with(|l| l.borrow().iter().filter(|n| **n == name).count())
    }

    fn clear() {
        LOG.with(|l| l.borrow_mut().clear());
        KEY.with(|k| k.set(None));
    }

    fn key() -> AttachKey<u32> {
        KEY.with(|k| k.get()).expect("测试要先记下附件的键")
    }

    fn set_key(k: AttachKey<u32>) {
        KEY.with(|c| c.set(Some(k)));
    }

    /// 处理器：把世界上的附件（键见 [`KEY`]）读出来，交 `SetData` 设成它加 1。
    fn bump_level(ctx: &mut sim::hooks::Ctx<'_>) {
        let k = key();
        let n = ctx.data(Holder::Level, k);
        ctx.cmd(Cmd::set_data(Holder::Level, k, n + 1));
    }

    // ---------------- 测试模组 ----------------

    /// 世界加载事件：记下事件名，世界的 `rmc_test_a:counter` 加 1。
    fn count_opens(r: &mut Registrar) {
        r.on::<LevelLoad>(Prio::Normal, |_, ctx| {
            note(LOAD);
            bump_level(ctx);
        });
    }
    const COUNT_OPENS: ModDef = ModDef { id: "rmc_test_count_opens", deps: &[], init: count_opens };

    /// 世界加载事件和玩家每刻事件各记下事件名。
    fn record_load_tick(r: &mut Registrar) {
        r.on::<LevelLoad>(Prio::Normal, |_, _| note(LOAD));
        r.on::<PlayerTick>(Prio::Normal, |_, _| note(TICK));
    }
    const LOAD_TICK_REC: ModDef = ModDef { id: "rmc_test_load_tick_rec", deps: &[], init: record_load_tick };

    /// 世界保存事件：记下事件名。
    fn record_save(r: &mut Registrar) {
        r.on::<LevelSave>(Prio::Normal, |_, _| note(SAVE));
    }
    const SAVE_REC: ModDef = ModDef { id: "rmc_test_save_rec", deps: &[], init: record_save };

    /// 世界保存事件：记下事件名，世界的 `rmc_test_a:saves` 加 1。
    fn bump_saves(r: &mut Registrar) {
        r.on::<LevelSave>(Prio::Normal, |_, ctx| {
            note(SAVE);
            bump_level(ctx);
        });
    }
    const BUMP_SAVES: ModDef = ModDef { id: "rmc_test_bump_saves", deps: &[], init: bump_saves };

    /// 世界保存事件和世界卸载事件各记下事件名。
    fn record_save_unload(r: &mut Registrar) {
        r.on::<LevelSave>(Prio::Normal, |_, _| note(SAVE));
        r.on::<LevelUnload>(Prio::Normal, |_, _| note(UNLOAD));
    }
    const SAVE_UNLOAD_REC: ModDef = ModDef { id: "rmc_test_save_unload_rec", deps: &[], init: record_save_unload };

    /// 世界卸载事件：记下事件名，世界的附件（键见 [`KEY`]）加 1。
    fn bump_on_unload(r: &mut Registrar) {
        r.on::<LevelUnload>(Prio::Normal, |_, ctx| {
            note(UNLOAD);
            bump_level(ctx);
        });
    }
    const BUMP_ON_UNLOAD: ModDef = ModDef { id: "rmc_test_bump_on_unload", deps: &[], init: bump_on_unload };

    // ---------------- 测试世界 ----------------

    /// 存档根目录下的世界目录名。
    const NAME: &str = "rmc-test-world";

    /// 打开世界用的设置：视距取小值，其余照游戏里没有命令行参数时的样子（不是跑分、不指定位置和时间）。
    fn config<'a>(root: &'a Path, options: &'a Options, pools: &Arc<jobs::Pools>, hooks: &Arc<Hooks>) -> Config<'a> {
        Config { root, view: 2, lod_levels: 1, pools: pools.clone(), options, seed: 7, preset: "minecraft:flat", settings: None, bench: false, eye: 0.0, start: None, time: None, hooks: hooks.clone() }
    }

    /// 一个临时存档根目录、这一局的事件总线和打开着的世界（可能没打开）。
    /// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
    struct Rig {
        o: Option<Opened>,
        hooks: Arc<Hooks>,
        pools: Arc<jobs::Pools>,
        options: Options,
        root: PathBuf,
        _rules: RulesDir,
    }

    impl Rig {
        /// 用这组模组建事件总线（规则目录用临时的），建临时存档根目录 `rmc-test-<tag>-*`；任务池用最小配置（各 1 个线程）。
        fn new(tag: &str, mods: &[&ModDef]) -> Self {
            let rules = RulesDir::new();
            let hooks = Arc::new(build(mods, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}")));
            let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
            let pools = Arc::new(jobs::build_pools(&topo));
            Self { o: None, hooks, pools, options: Options::default(), root: temp_root(tag), _rules: rules }
        }

        /// 新建一个世界并打开（超平坦、生存模式）。
        fn create(&mut self) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("建存档失败：{e}"));
            assert!(l.world.is_none(), "前提：新世界还没有 world.json");
            let new = NewWorld { name: NAME.into(), seed: 7, creative: false, allow_commands: false, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
            let cfg = config(&self.root, &self.options, &self.pools, &self.hooks);
            self.o = Some(session::open(&cfg, Some(l), Some(&new), NAME).expect("打开世界"));
        }

        /// 读档打开之前保存过的世界。
        fn reopen(&mut self) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
            assert!(l.world.is_some(), "前提：存档里应有 world.json");
            let cfg = config(&self.root, &self.options, &self.pools, &self.hooks);
            self.o = Some(session::open(&cfg, Some(l), None, NAME).expect("打开世界"));
        }

        fn opened(&mut self) -> &mut Opened {
            self.o.as_mut().expect("世界没打开")
        }

        /// 手动保存一次（`session::save`）。
        fn save(&mut self) {
            let o = self.o.as_mut().expect("世界没打开");
            let sv = o.save.as_mut().expect("这个世界应读写存档");
            session::save(sv, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
        }

        /// 关闭世界（`session::close`）：回到标题画面和在世界里退出游戏在 client 里都调它（design.md D8）。
        fn close(&mut self) {
            let mut o = self.o.take().expect("世界没打开");
            session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
        }

        /// 世界开着时读出存档里世界上的附件 `k`（没有时是默认值，照 `getData`）。
        /// `session::save` 只把内容交给后台线程写，所以先等这个存档句柄写完、放开锁，再用 `save::open` 重新读档
        /// （新建 `Level`，先装事件总线再 restore，附件按它认），读完把新句柄换给打开着的世界，之后的保存照常写进同一个目录。
        /// 不走 `session::close`：关闭会多保存一次，多触发一次世界保存事件。
        fn read_back(&mut self, k: AttachKey<u32>) -> u32 {
            let hooks = self.hooks.clone();
            let o = self.o.as_mut().expect("世界没打开");
            let mut old = o.save.take().expect("这个世界应读写存档");
            old.finish();
            drop(old);
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
            let v = {
                let w = l.world.as_ref().expect("存档里应有 world.json");
                let mut lv = Level::new(w.seed as u64);
                lv.set_hooks(hooks);
                w.overworld.level.restore(&mut lv, &l.edits);
                *lv.attachments.get_data(k)
            };
            o.save = Some(l.save);
            v
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            if let Some(mut o) = self.o.take()
                && let Some(mut s) = o.save.take()
            {
                s.finish();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    // ---------------- 世界加载事件 ----------------

    // mod-events / 世界加载事件 / 每次打开触发一次
    #[test]
    fn 每次打开触发一次() {
        with_test_mods(concat!(module_path!(), "::每次打开触发一次"), || {
            clear();
            let mut g = Rig::new("lv-load-each", &[&TEST_A, &COUNT_OPENS]);
            let k = counter(&g.hooks);
            set_key(k);

            // 新建一个世界，保存并关闭
            g.create();
            assert_eq!(count(LOAD), 1, "新建世界打开时世界加载事件应触发 1 次：{:?}", log());
            g.save();
            g.close();
            // 再打开、保存并关闭两次
            g.reopen();
            assert_eq!(count(LOAD), 2, "第二次打开时世界加载事件应只触发 1 次：{:?}", log());
            g.save();
            g.close();
            g.reopen();
            assert_eq!(count(LOAD), 3, "第三次打开时世界加载事件应只触发 1 次：{:?}", log());
            let v = g.opened().camera.game.lv.attachments.get(k).copied();
            assert_eq!(v, Some(3), "第三次打开以后世界的 rmc_test_a:counter 应是 3");
            g.save();
            g.close();
            assert_eq!(count(LOAD), 3, "保存和关闭不应触发世界加载事件：{:?}", log());
        });
    }

    // mod-events / 世界加载事件 / 在第一刻之前（打开以后用 client 每刻的真实路径 `hooks::player_tick` 跑一刻）
    #[test]
    fn 在第一刻之前() {
        clear();
        let mut g = Rig::new("lv-load-first", &[&LOAD_TICK_REC]);
        g.create();
        let o = g.opened();
        let mut note = None;
        crate::hooks::player_tick(1, &mut o.camera.game.player, &mut o.camera.game.inv, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &mut o.camera.game.lv, &mut note);
        let l = log();
        assert!(l.contains(&TICK), "前提：跑了一刻，玩家每刻事件应已触发：{l:?}");
        assert_eq!(l.first(), Some(&LOAD), "记录的第一项应是世界加载事件：{l:?}");
    }

    // ---------------- 世界保存事件 ----------------

    // mod-events / 世界保存事件 / 保存几次触发几次
    #[test]
    fn 保存几次触发几次() {
        clear();
        let mut g = Rig::new("lv-save-count", &[&SAVE_REC]);
        g.create();
        g.save();
        g.save();
        assert_eq!(count(SAVE), 2, "手动保存 2 次，世界保存事件应触发 2 次：{:?}", log());
    }

    // mod-events / 世界保存事件 / 事件里改的进下一次保存
    #[test]
    fn 事件里改的进下一次保存() {
        with_test_mods(concat!(module_path!(), "::事件里改的进下一次保存"), || {
            clear();
            let mut g = Rig::new("lv-save-next", &[&TEST_A, &BUMP_SAVES]);
            let k = saves(&g.hooks);
            set_key(k);
            g.create();
            g.save();
            let first = g.read_back(k);
            g.save();
            let second = g.read_back(k);
            assert_eq!(first, 0, "第一次保存后存档里的 rmc_test_a:saves 应是 0");
            assert_eq!(second, 1, "第二次保存后存档里的 rmc_test_a:saves 应是 1");
        });
    }

    // ---------------- 世界卸载事件 ----------------

    // mod-events / 世界卸载事件 / 回到标题画面（client 里回到标题画面调 `session::close`，design.md D8）
    #[test]
    fn 回到标题画面() {
        clear();
        let mut g = Rig::new("lv-unload-title", &[&SAVE_UNLOAD_REC]);
        g.create();
        g.close();
        assert_eq!(log(), vec![SAVE, UNLOAD], "记录应依次是世界保存事件、世界卸载事件，各一次");
    }

    // mod-events / 世界卸载事件 / 在世界里退出游戏
    // 和「回到标题画面」一样只调 `session::close`，依据是 design.md D8（「`main.rs` 里回到标题和退出游戏两条路都调
    // `session::close`」）。已对照 `main.rs`：在世界里退出游戏走 `App::exiting`，它先关掉开着的界面和页面，
    // 再调 `end_session`，`end_session` 调 `session::close`；之后只存设置和光影预设，不再碰世界的保存和卸载。
    #[test]
    fn 在世界里退出游戏() {
        clear();
        let mut g = Rig::new("lv-unload-quit", &[&SAVE_UNLOAD_REC]);
        g.create();
        g.close();
        assert_eq!(log(), vec![SAVE, UNLOAD], "记录应依次是世界保存事件、世界卸载事件，各一次");
    }

    // mod-events / 世界卸载事件 / 需求正文，规格没有单列场景：「之后世界不再保存，处理器交出的命令 SHALL NOT 执行」
    // 世界加载事件和世界卸载事件的处理器都交 `SetData` 把世界的 `rmc_test_a:counter` 加 1。
    // 打开后是 1（对照：加载事件交的同一种命令照常执行）；关闭以后内存里的世界仍是 1（卸载事件交的没执行），
    // 重新打开读到的存档值也是 1（关闭时最后一次保存写的是卸载之前的值，加载事件再加 1 成 2）。
    // 用世界附件、不用 `SetBlock`：打开世界时还没有加载好的列，`SetBlock` 在没加载的列上本来就不起作用，分辨不出执行了没有。
    // 关闭以后直接看内存里的世界：最后一次保存在卸载事件之前，只看存档也分辨不出。
    #[test]
    fn 卸载事件交出的命令不执行() {
        with_test_mods(concat!(module_path!(), "::卸载事件交出的命令不执行"), || {
            clear();
            let mut g = Rig::new("lv-unload-cmd", &[&TEST_A, &COUNT_OPENS, &BUMP_ON_UNLOAD]);
            let k = counter(&g.hooks);
            set_key(k);
            g.create();
            assert_eq!(g.opened().camera.game.lv.attachments.get(k).copied(), Some(1), "前提：加载事件交的命令应执行，打开后世界的 rmc_test_a:counter 是 1");
            // 和 `Rig::close` 一样调 `session::close`，但留下世界，关闭以后还能看内存里的 Level
            let mut o = g.o.take().expect("世界没打开");
            session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
            assert_eq!(count(UNLOAD), 1, "前提：世界卸载事件应触发 1 次：{:?}", log());
            assert_eq!(o.camera.game.lv.attachments.get(k).copied(), Some(1), "卸载事件交的命令不应执行，关闭后世界的 rmc_test_a:counter 应还是 1");
            drop(o);
            g.reopen();
            assert_eq!(g.opened().camera.game.lv.attachments.get(k).copied(), Some(2), "重新打开：存档里是 1，加载事件再加 1，应是 2");
        });
    }
}
