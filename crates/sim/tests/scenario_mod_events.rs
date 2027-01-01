//! 场景测试：mod-events 在 sim 这一层的部分（openspec 变更 mod-event-bus，specs/mod-events/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_a`（带 `marker`，和 `modtest::TEST_A` 同 id、内容不同）。
//!
//! 照 design.md D13：自己实现 `View`，测试用的模组是本文件里的 `ModDef` 常量，用 `build` 建事件总线再 `set_hooks`。
//! 挖、爆炸走 `Edits` 的真实入口，刷怪蛋、自然生成、杀生物走 `Mobs` 的真实入口。
//!
//! 不在这一层的场景（取消后命令照样执行、给玩家物品、扣血着火药水提示、不装模组挖石头、取消挖掘、放置、左键、右键、
//! 使用物品、取消刷怪蛋、玩家每刻）由 client 层或 InControl 的场景测试负责。
//!
//! cargo 的测试多线程并行跑：处理器要记东西就写进 `thread_local!`，每个测试开头清空。
//! 处理器在测试自己的线程里同步调用，所以每个测试看到的只是自己的记录。
//!
//! 「放置事件」的 6 个新场景（openspec 变更 vanilla-parity，design.md D8）走 `Edits::place_as`（[`place_on_stone`]）。
//! 场景里"手里的数量"在这一层按 `place_as` 的返回值断言（client 只在返回 Some 时扣物品）；走 client 真实右键、
//! 断言物品栏数量的同名场景（取消时命令换上的被盖掉、没取消时留着命令换上的、两格方块只触发一次）在
//! `crates/client/src/scenario_mod_events.rs`。
//! 测试方块 `rmc_test_a:marker` 在本文件里定义：全局注册表要有它，所以本文件的测试碰注册表之前一律先 [`setup`]，
//! 装上 [`TEST_A_MARKER`]（模组 id 就是 `rmc_test_a`：先照 `modtest::TEST_A` 注册，再加上 `marker`）。

use glam::{DVec3, IVec3};
use sim::behavior::{BlockBehaviour, BlockCtx};
use sim::hooks::{Actor, BlockBroken, BlockDrops, BreakBlock, Cmd, Ctx, Env, Hooks, MobDrops, MobSpawn, ModDef, PlaceBlock, Prio, Registrar, Why, World, build};
use sim::item::{Slot, Stack};
use sim::level::{Event, Level, View};
use sim::mob::{Kind, Mobs};
use sim::place::{Edits, UP, Use};
use sim::player::{GameMode, Player};
use std::cell::RefCell;
use std::sync::RwLock;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use world::blocks::{BlockProps, ItemProps, reg};
use world::{AIR, BlockId, STONE};

// ---------------- 全局注册表 ----------------

/// 测试方块 `rmc_test_a:marker`：`on_place` 把上面一格换成金块（规格「放置事件」）。
struct Marker;

impl BlockBehaviour for Marker {
    fn on_place(&self, c: &mut BlockCtx, _state: BlockId, pos: IVec3, _old: BlockId) {
        c.set(pos + IVec3::Y, reg().default_of("gold_block").expect("有金块"));
    }
}

fn init_test_a_marker(r: &mut Registrar) {
    (modtest::TEST_A.init)(r);
    let b = r.block("marker", BlockProps::of(), Marker);
    r.block_item(b, ItemProps::of());
}

/// `modtest::TEST_A` 的全部内容加上 `marker`，模组 id 同样是 `rmc_test_a`。
static TEST_A_MARKER: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_test_a_marker };

/// 装上带 `rmc_test_a:marker` 的全局注册表，一个测试二进制只装一次。本文件的辅助函数在碰注册表之前都先调它。
fn setup() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&TEST_A_MARKER])) {
        panic!("装不上带 rmc_test_a:marker 的注册表：{e}");
    }
}

// ---------------- 测试世界 ----------------

/// 地面是什么。
#[derive(Clone, Copy, PartialEq)]
enum Ground {
    /// 全是空气。
    Air,
    /// y < 64 是石头。
    Stone,
    /// y < 63 是泥土，y = 63 是草方块。
    Grass,
}

/// 测试世界：地面加上改过的格子，其余空气。
struct Map {
    ground: Ground,
    over: RwLock<HashMap<IVec3, BlockId>>,
}

impl Map {
    fn stone() -> Self {
        Self { ground: Ground::Stone, over: RwLock::default() }
    }
    fn air() -> Self {
        Self { ground: Ground::Air, over: RwLock::default() }
    }
    fn grass() -> Self {
        Self { ground: Ground::Grass, over: RwLock::default() }
    }
    fn put(&self, p: IVec3, b: BlockId) {
        self.over.write().unwrap().insert(p, b);
    }
    fn write(&self, l: Vec<([i32; 3], BlockId)>) {
        self.over.write().unwrap().extend(l.into_iter().map(|(p, b)| (IVec3::from(p), b)));
    }
    fn name(&self, p: IVec3) -> &'static str {
        reg().block(self.block(p)).name
    }
}

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        if let Some(&b) = self.over.read().unwrap().get(&p) {
            return b;
        }
        match self.ground {
            Ground::Stone if p.y < 64 => STONE,
            Ground::Grass if p.y < 63 => id("dirt"),
            Ground::Grass if p.y == 63 => id("grass_block"),
            _ => AIR,
        }
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        // 地面上面一格（全空气的世界当作 -64），改过的格子更高就取它上面一格。
        // 测试里只挖地面以上的方块，地面本身被挖掉不往下细算。
        let base = if self.ground == Ground::Air { -64 } else { 64 };
        let over = self.over.read().unwrap();
        let top = over.iter().filter(|(p, b)| p.x == x && p.z == z && **b != AIR).map(|(p, _)| p.y + 1).max();
        top.map_or(base, |t| t.max(base))
    }
}

fn id(name: &str) -> BlockId {
    setup();
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn stack(name: &str, n: u8) -> Stack {
    setup();
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

fn level(seed: u64, hooks: &Arc<Hooks>) -> Level {
    setup();
    let mut lv = Level::new(seed);
    lv.set_hooks(hooks.clone());
    lv
}

fn hooks(mods: &[&ModDef]) -> Arc<Hooks> {
    setup();
    Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查"))
}

/// 玩家挖掉一格（走 `Edits::dig`），改动写回世界。返回 dig 的结果（被取消是 false）。
fn dig(map: &Map, lv: &mut Level, p: IVec3, who: &Actor) -> bool {
    let mut e = Edits::new(map, lv);
    let r = e.dig(p, who);
    e.flush();
    let l = e.finish();
    drop(e);
    map.write(l);
    r
}

/// 爆炸（走 `Edits::explode`），改动写回世界。
fn explode(map: &Map, lv: &mut Level, c: DVec3, power: f32) {
    let mut e = Edits::new(map, lv);
    e.explode(c, power);
    e.flush();
    let l = e.finish();
    drop(e);
    map.write(l);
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

/// 列表 → 名字 → 总个数。
fn tally(list: &[Stack]) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for s in list {
        *m.entry(s.name()).or_insert(0) += s.count as u32;
    }
    m
}

fn survival() -> Player {
    Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival)
}

fn creative() -> Player {
    Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Creative)
}

/// 生物那边的"玩家这一刻的样子"。
fn mob_env(pos: DVec3) -> sim::mob::Env {
    sim::mob::Env {
        who: sim::mob::PLAYER,
        pos,
        eye: pos + DVec3::new(0.0, 1.62, 0.0),
        bbox: sim::Aabb::at_feet(pos, 0.6, 1.8),
        seen: true,
        prey: false,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        look: DVec3::Z,
        aim: None,
        day: 6000.0,
        radius: 4,
        rain: false,
        thunder: false,
        clock: 6000,
        time: 0,
    }
}

fn mobs(seed: u64, hooks: &Arc<Hooks>) -> Mobs {
    let mut m = Mobs::new(seed);
    m.set_hooks(hooks.clone());
    m
}

// ---------------- 记录 ----------------

thread_local! {
    /// 通用的调用记录（处理器名字、看到的值，都写成字符串）。
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// 掉落事件看到的列表。
    static DROPS: RefCell<Vec<Vec<Stack>>> = const { RefCell::new(Vec::new()) };
    /// 掉落事件：(位置, 有没有玩家)。
    static DROP_EVS: RefCell<Vec<(IVec3, bool)>> = const { RefCell::new(Vec::new()) };
    /// 方块被破坏事件：(位置, 原来的方块, 有没有玩家, 处理器调用时那一格的方块)。
    static BROKEN: RefCell<Vec<(IVec3, BlockId, bool, BlockId)>> = const { RefCell::new(Vec::new()) };
    /// 破坏方块事件的次数。
    static BREAKS: RefCell<u32> = const { RefCell::new(0) };
    /// 生物生成事件：(种类, 原因, 当时牛的数量)。
    static SPAWNS: RefCell<Vec<(Kind, Why, usize)>> = const { RefCell::new(Vec::new()) };
    /// 生物掉落事件：(种类, 是不是玩家杀的)。
    static MOB_DROPS: RefCell<Vec<(Kind, bool)>> = const { RefCell::new(Vec::new()) };
}

fn log(s: impl Into<String>) {
    LOG.with(|l| l.borrow_mut().push(s.into()));
}

fn take_log() -> Vec<String> {
    LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn clear_all() {
    LOG.with(|l| l.borrow_mut().clear());
    DROPS.with(|l| l.borrow_mut().clear());
    DROP_EVS.with(|l| l.borrow_mut().clear());
    BROKEN.with(|l| l.borrow_mut().clear());
    BREAKS.with(|l| *l.borrow_mut() = 0);
    SPAWNS.with(|l| l.borrow_mut().clear());
    MOB_DROPS.with(|l| l.borrow_mut().clear());
}

/// 记录掉落事件（列表、位置、有没有玩家）。
fn record_drops(r: &mut Registrar) {
    r.on::<BlockDrops>(Prio::Normal, |ev, _| {
        DROPS.with(|l| l.borrow_mut().push(ev.drops.clone()));
        DROP_EVS.with(|l| l.borrow_mut().push((ev.pos, ev.actor.is_some())));
    });
}

/// 记录方块被破坏事件。
fn record_broken(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |ev, ctx| {
        let now = ctx.block(ev.pos);
        BROKEN.with(|l| l.borrow_mut().push((ev.pos, ev.state, ev.actor.is_some(), now)));
    });
}

/// 记录破坏方块事件的次数。
fn record_breaks(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |_, _| BREAKS.with(|n| *n.borrow_mut() += 1));
}

/// 记录生物生成事件。
fn record_spawns(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::Normal, |ev, ctx| {
        let cows = ctx.count(Some(Kind::Cow));
        SPAWNS.with(|l| l.borrow_mut().push((ev.kind, ev.why, cows)));
    });
}

/// 记录生物掉落事件。
fn record_mob_drops(r: &mut Registrar) {
    r.on::<MobDrops>(Prio::Normal, |ev, _| MOB_DROPS.with(|l| l.borrow_mut().push((ev.kind, ev.by_player))));
}

// ---------------- 处理器的调用顺序 ----------------

/// 直接触发一次方块被破坏事件，返回调用到的处理器（按顺序）。
fn fire_broken(hooks: &Hooks) -> Vec<String> {
    LOG.with(|l| l.borrow_mut().clear());
    let view = |_: IVec3| AIR;
    let mut ctx = Ctx::new(&view, World::default(), &[], 1, 1);
    let mut ev = BlockBroken { pos: IVec3::ZERO, state: AIR, actor: None };
    hooks.fire::<BlockBroken>(&mut ev, &mut ctx);
    take_log()
}

fn prio_a(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Late, |_, _| log("A1"));
    r.on::<BlockBroken>(Prio::First, |_, _| log("A2"));
}
fn prio_b(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |_, _| log("B1"));
}
const PRIO_A: ModDef = ModDef { id: "a", deps: &[], init: prio_a };
const PRIO_B: ModDef = ModDef { id: "b", deps: &[], init: prio_b };

// mod-events / 处理器的调用顺序 / 不同优先级
#[test]
fn order_by_priority() {
    let h = hooks(&[&PRIO_A, &PRIO_B]);
    assert_eq!(fire_broken(&h), vec!["A2", "B1", "A1"]);
}

fn same_a(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |_, _| log("A1"));
    r.on::<BlockBroken>(Prio::Normal, |_, _| log("A2"));
}
fn same_b(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |_, _| log("B1"));
}
const SAME_A: ModDef = ModDef { id: "a", deps: &[], init: same_a };
const SAME_B: ModDef = ModDef { id: "b", deps: &[], init: same_b };

// mod-events / 处理器的调用顺序 / 同一优先级
#[test]
fn order_same_priority() {
    let h = hooks(&[&SAME_A, &SAME_B]);
    assert_eq!(fire_broken(&h), vec!["A1", "A2", "B1"]);
}

// ---------------- 处理器出错 ----------------

thread_local! {
    /// `rmc_test_b` 的记数处理器被调用的次数。
    static B_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn panic_a(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |_, _| panic!("rmc-test 处理器故意 panic"));
}
fn count_b(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |_, _| B_CALLS.with(|n| n.set(n.get() + 1)));
}
const PANIC_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: panic_a };
const COUNT_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: count_b };

// mod-events / 处理器出错 / 出错的模组和事件写进日志
#[test]
fn handler_panic_logged() {
    B_CALLS.with(|n| n.set(0));
    let cap = world::log::Capture::start();
    let h = hooks(&[&PANIC_A, &COUNT_B]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dig(&map, &mut lv, p, &who)));
    assert!(r.is_err(), "panic 应传到触发的地方");
    assert_eq!(B_CALLS.with(|n| n.get()), 0, "rmc_test_b 的处理器不应被调用");
    let lines = cap.lines();
    assert!(
        lines.iter().any(|l| l.contains("rmc_test_a") && l.contains("BreakBlock")),
        "日志里应有一条同时含 rmc_test_a 和 BreakBlock 的：{lines:?}"
    );
}

// ---------------- 取消 ----------------

fn cancel_init(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Early, |ev, _| {
        log("early");
        ev.cancel = true;
    });
    r.on::<BreakBlock>(Prio::Normal, |_, _| log("normal"));
}
const CANCEL: ModDef = ModDef { id: "cancel", deps: &[], init: cancel_init };

// mod-events / 取消 / 取消挡住后面的处理器
#[test]
fn cancel_stops_later_handlers() {
    clear_all();
    let h = hooks(&[&CANCEL]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 63, 0);
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("iron_pickaxe", 1)));
    let dug = dig(&map, &mut lv, p, &who);
    assert!(!dug, "事件被取消，dig 应返回没挖");
    assert_eq!(take_log(), vec!["early"], "\"普通\"档的处理器不应被调用");
}

// ---------------- 修改往后传 ----------------

fn add_diamond_early(r: &mut Registrar) {
    r.on::<BlockDrops>(Prio::Early, |ev, _| ev.drops.push(Stack::named("diamond", 1).unwrap()));
    record_drops(r);
}
const ADD_DIAMOND: ModDef = ModDef { id: "adddiamond", deps: &[], init: add_diamond_early };

// mod-events / 修改对后面的处理器和游戏都有效 / 掉落列表的修改往后传
#[test]
fn drops_change_passes_on() {
    clear_all();
    let h = hooks(&[&ADD_DIAMOND]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who));
    let seen = DROPS.with(|l| l.borrow().clone());
    assert_eq!(seen.len(), 1, "掉落事件应触发一次");
    let want = BTreeMap::from([("diamond", 1), ("dirt", 1)]);
    assert_eq!(tally(&seen[0]), want, "\"普通\"档看到的列表");
    assert_eq!(pops(&lv.events), want, "地上掉出来的");
}

// ---------------- 处理器通过命令改动世界 ----------------

fn gold_above(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |ev, ctx| ctx.cmd(Cmd::SetBlock(ev.pos + IVec3::Y, world::blocks::reg().default_of("gold_block").unwrap())));
}
const GOLD: ModDef = ModDef { id: "gold", deps: &[], init: gold_above };

// mod-events / 处理器通过命令改动世界 / 换方块
#[test]
fn cmd_set_block() {
    let h = hooks(&[&GOLD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, STONE);
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("iron_pickaxe", 1)));
    assert!(dig(&map, &mut lv, p, &who));
    assert_eq!(map.name(p), "air");
    assert_eq!(map.name(IVec3::new(0, 65, 0)), "gold_block");
}

fn throw_apple(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::Drop(IVec3::new(2, 64, 2), Stack::named("apple", 1).unwrap())));
}
const APPLE: ModDef = ModDef { id: "apple", deps: &[], init: throw_apple };

// mod-events / 处理器通过命令改动世界 / 扔出物品
#[test]
fn cmd_drop_item() {
    // 规格没说是哪个事件交出的命令；这里用玩家挖石头触发的方块被破坏事件。
    let h = hooks(&[&APPLE]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, STONE);
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who));
    let got: Vec<(DVec3, DVec3, &str, u8)> =
        lv.events.iter().filter_map(|e| if let Event::Throw { pos, vel, stack } = e { Some((*pos, *vel, stack.name(), stack.count)) } else { None }).collect();
    assert_eq!(got.len(), 1, "应扔出一次：{got:?}");
    let (pos, vel, name, n) = got[0];
    assert_eq!((name, n), ("apple", 1));
    assert!((pos - DVec3::new(2.5, 64.5, 2.5)).length() < 1e-9, "起点 {pos:?}");
    assert!((vel - DVec3::new(0.0, 0.2, 0.0)).length() < 1e-9, "初速度 {vel:?}");
}

thread_local! {
    /// 本测试这一份事件总线里 `rmc_test_a:counter` 的键（附件类型登记在每份 `Hooks` 里，要等建好才有）。
    static COUNTER_KEY: std::cell::Cell<Option<sim::hooks::AttachKey<u32>>> = const { std::cell::Cell::new(None) };
}

fn counter_to_5(r: &mut Registrar) {
    r.on::<sim::hooks::PlayerTick>(Prio::Normal, |_, ctx| {
        let k = COUNTER_KEY.with(|c| c.get()).expect("测试要先记下 counter 的键");
        ctx.cmd(Cmd::set_data(sim::hooks::Holder::Player, k, 5));
    });
}
const COUNTER_TO_5: ModDef = ModDef { id: "rmc_test_counter_to_5", deps: &[], init: counter_to_5 };

// mod-events / 处理器通过命令改动世界 / 改玩家的附件
//
// 玩家每刻事件在 client 触发、玩家命令由 client 执行（`client::hooks::player_tick`）。这一层用 `Level::fire` 触发，
// 查交出的命令是"把做这件事的玩家的 rmc_test_a:counter 设成 5"，再照命令执行到玩家的附件上（`Attachments::set_any`）。
// 走 client 真实每刻路径的同一场景在 `crates/client/src/scenario_mod_events.rs`。
// 本文件不装全局测试模组（别的测试会先碰注册表），`build` 只建事件总线，用到 `rmc_test_a` 只为它的附件类型。
#[test]
fn 改玩家的附件() {
    let h = hooks(&[&modtest::TEST_A, &COUNTER_TO_5]);
    let k = modtest::counter(&h);
    COUNTER_KEY.with(|c| c.set(Some(k)));
    let mut lv = level(1, &h);
    let map = Map::stone();
    let mut pl = survival();
    let cmds = {
        let who = Actor::new(&pl, None);
        let mut ev = sim::hooks::PlayerTick { actor: &who, tick: 1 };
        lv.fire::<sim::hooks::PlayerTick>(&map, &mut ev)
    };
    assert_eq!(cmds.len(), 1, "处理器应交出一条命令：{cmds:?}");
    let Cmd::SetData { holder, key, .. } = &cmds[0] else { panic!("应是 SetData：{cmds:?}") };
    assert_eq!(*holder, sim::hooks::Holder::Player, "持有者应是做这件事的玩家");
    assert_eq!(key.id().to_string(), "rmc_test_a:counter", "附件类型");
    assert!(cmds[0].for_player(), "改玩家附件的 SetData 应交给持有玩家数据的一方");
    for c in cmds {
        if let Cmd::SetData { key, value, .. } = c {
            assert!(pl.attachments.set_any(key, &*value.0), "值的类型应和附件类型对得上");
        }
    }
    assert_eq!(*pl.attachments.get_data(k), 5, "这一刻结束时玩家的 rmc_test_a:counter 应是 5");
}

// ---------------- 命令嵌套有上限 ----------------

fn break_above(r: &mut Registrar) {
    r.on::<BlockBroken>(Prio::Normal, |ev, ctx| ctx.cmd(Cmd::Break(ev.pos + IVec3::Y)));
}
const CHAIN: ModDef = ModDef { id: "chain", deps: &[], init: break_above };

// mod-events / 命令嵌套有上限 / 连锁拆方块停在第 8 层
#[test]
fn chain_break_stops_at_depth_8() {
    let h = hooks(&[&CHAIN]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    for y in 64..=83 {
        map.put(IVec3::new(0, y, 0), STONE);
    }
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("iron_pickaxe", 1)));
    assert!(dig(&map, &mut lv, IVec3::new(0, 64, 0), &who));
    for y in 64..=72 {
        assert_eq!(map.name(IVec3::new(0, y, 0)), "air", "y={y} 应是空气");
    }
    for y in 73..=83 {
        assert_eq!(map.name(IVec3::new(0, y, 0)), "stone", "y={y} 应还是石头");
    }
}

// ---------------- 随机数是确定的 ----------------

fn lucky(r: &mut Registrar) {
    r.on::<BlockDrops>(Prio::Normal, |ev, ctx| {
        if ctx.random() < 0.5 {
            ev.drops.push(Stack::named("diamond", 1).unwrap());
        }
    });
}
const LUCKY: ModDef = ModDef { id: "lucky", deps: &[], init: lucky };

/// 种子 7 的世界里按顺序挖 50 块泥土，返回每一块掉出来的东西。
fn dig_50_dirt() -> Vec<BTreeMap<&'static str, u32>> {
    let h = hooks(&[&LUCKY]);
    let mut lv = level(7, &h);
    let map = Map::stone();
    let pl = survival();
    let who = Actor::new(&pl, None);
    let mut out = Vec::new();
    for x in 0..50 {
        let p = IVec3::new(x, 64, 0);
        map.put(p, id("dirt"));
        lv.events.clear();
        assert!(dig(&map, &mut lv, p, &who));
        out.push(pops(&lv.events));
    }
    out
}

// mod-events / 处理器用的随机数是确定的 / 同种子同操作结果一样
#[test]
fn same_seed_same_result() {
    let a = dig_50_dirt();
    let b = dig_50_dirt();
    assert_eq!(a, b, "两边每一块掉出来的东西应完全一样");
    // 排除"随机数没起作用"：50 次里应该既有加了钻石的、也有没加的
    let with = a.iter().filter(|m| m.contains_key("diamond")).count();
    assert!(with > 0 && with < 50, "50 块里加了钻石的有 {with} 块");
}

// ---------------- 事件上下文里的世界信息 ----------------

fn record_world(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |_, ctx| {
        log(format!("time={} days={} rain={} thunder={} cows={}", ctx.time(), ctx.days(), ctx.raining(), ctx.thundering(), ctx.count(Some(Kind::Cow))));
    });
}
const WORLD_INFO: ModDef = ModDef { id: "worldinfo", deps: &[], init: record_world };

/// 在石头世界里挖掉一块泥土，返回破坏方块事件上下文的记录。
fn dig_dirt_logged(lv: &mut Level, map: &Map) -> String {
    LOG.with(|l| l.borrow_mut().clear());
    let p = IVec3::new(3, 64, 3);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(map, lv, p, &who));
    let log = take_log();
    assert_eq!(log.len(), 1, "破坏方块事件应触发一次：{log:?}");
    log[0].clone()
}

// mod-events / 事件上下文里的世界信息 / 时刻和天数
#[test]
fn ctx_time_and_days() {
    let h = hooks(&[&WORLD_INFO]);
    let mut lv = level(1, &h);
    lv.clock = 126000;
    let s = dig_dirt_logged(&mut lv, &Map::stone());
    assert!(s.contains("time=6000 ") && s.contains("days=5 "), "{s}");
}

// mod-events / 事件上下文里的世界信息 / 天气
#[test]
fn ctx_weather() {
    let h = hooks(&[&WORLD_INFO]);
    let mut lv = level(1, &h);
    // "正在下雨"照原版 Level.isRaining 看雨的强度（> 0.2），打雷看 rain * thunder > 0.9；
    // raining / thundering 只是天气要切换到的目标，一并设成一致的值。
    lv.weather.raining = true;
    lv.weather.thundering = false;
    lv.weather.rain = 1.0;
    lv.weather.thunder = 0.0;
    assert!(lv.weather.is_raining() && !lv.weather.is_thundering(), "场景本身应是在下雨、没有打雷");
    let s = dig_dirt_logged(&mut lv, &Map::stone());
    assert!(s.contains("rain=true ") && s.contains("thunder=false "), "{s}");
}

fn spawn_rec(r: &mut Registrar) {
    record_spawns(r);
}
const SPAWN_REC: ModDef = ModDef { id: "spawnrec", deps: &[], init: spawn_rec };

// mod-events / 事件上下文里的世界信息 / 连放三头牛时的数量
#[test]
fn ctx_census_same_tick() {
    clear_all();
    let h = hooks(&[&SPAWN_REC]);
    let mut lv = level(1, &h);
    let map = Map::grass();
    let mut mb = mobs(1, &h);
    let env = mob_env(DVec3::new(0.5, 64.0, 0.5));
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("cow_spawn_egg", 1)));
    // client 每刻开始时数一遍
    mb.take_census(&mut lv);
    for i in 0..3 {
        let pos = DVec3::new(0.5 + i as f64 * 2.0, 64.0, 0.5);
        assert!(mb.spawn_egg(&map, &env, &who, Kind::Cow, pos, false).is_some(), "第 {i} 头牛应放出来");
    }
    let got: Vec<usize> = SPAWNS.with(|l| l.borrow().iter().map(|s| s.2).collect());
    assert_eq!(got, vec![0, 1, 2]);
}

fn census_init(r: &mut Registrar) {
    record_world(r);
}
const CENSUS: ModDef = ModDef { id: "census", deps: &[], init: census_init };

// mod-events / 事件上下文里的世界信息 / 之前放的牛算在数量里
#[test]
fn ctx_census_previous_cows() {
    let h = hooks(&[&CENSUS]);
    let mut lv = level(1, &h);
    // 石头上不会自然生成动物
    let map = Map::stone();
    let mut mb = mobs(1, &h);
    let env = mob_env(DVec3::new(0.5, 64.0, 0.5));
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("cow_spawn_egg", 1)));
    mb.take_census(&mut lv);
    for i in 0..2 {
        let pos = DVec3::new(0.5 + i as f64 * 2.0, 64.0, 0.5);
        assert!(mb.spawn_egg(&map, &env, &who, Kind::Cow, pos, false).is_some());
    }
    // 过 1 刻：生物走一刻，下一刻开始时 client 数一遍
    mb.tick(&map, &env);
    lv.time += 1;
    mb.take_census(&mut lv);
    let s = dig_dirt_logged(&mut lv, &map);
    assert!(s.ends_with("cows=2"), "{s}");
}

// ---------------- 破坏方块事件 ----------------

fn record_actor(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, _| {
        let a = ev.actor;
        log(format!(
            "pos={:?} block={} held={:?} head={:?} creative={}",
            ev.pos.to_array(),
            reg().block(ev.state).name,
            a.held.clone().map(|s| s.name()),
            a.armor[3].clone().map(|s| s.name()),
            a.creative()
        ));
    });
}
const ACTOR: ModDef = ModDef { id: "actor", deps: &[], init: record_actor };

// mod-events / 破坏方块事件 / 事件里的玩家信息
#[test]
fn break_event_actor_info() {
    LOG.with(|l| l.borrow_mut().clear());
    let h = hooks(&[&ACTOR]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(1, 64, 1);
    map.put(p, id("oak_log"));
    let pl = creative();
    let hat: Slot = Some(stack("carved_pumpkin", 1));
    let who = Actor { player: &pl, held: Some(stack("diamond_axe", 1)), offhand: None, armor: [None, None, None, hat] };
    assert!(dig(&map, &mut lv, p, &who));
    assert_eq!(take_log(), vec![r#"pos=[1, 64, 1] block=oak_log held=Some("diamond_axe") head=Some("carved_pumpkin") creative=true"#.to_string()]);
}

fn breaks_init(r: &mut Registrar) {
    record_breaks(r);
}
const BREAKS_MOD: ModDef = ModDef { id: "breaks", deps: &[], init: breaks_init };

// mod-events / 破坏方块事件 / 爆炸不触发
#[test]
fn explosion_no_break_event() {
    clear_all();
    let h = hooks(&[&BREAKS_MOD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let tnt = IVec3::new(0, 64, 0);
    let dirt = IVec3::new(1, 64, 0);
    let tnt_id = id("tnt");
    map.put(tnt, tnt_id);
    map.put(dirt, id("dirt"));
    // 点燃 TNT
    {
        let mut e = Edits::new(&map, &mut lv);
        e.set(tnt, AIR);
        e.prime(tnt, tnt_id, 80);
        e.flush();
        let l = e.finish();
        drop(e);
        map.write(l);
    }
    let mut n = 0;
    while map.name(dirt) != "air" && n < 400 {
        let l = lv.tick(&map, tnt, 8);
        map.write(l);
        n += 1;
    }
    assert_eq!(map.name(dirt), "air", "TNT 应在 {n} 刻内爆炸并炸掉旁边的泥土");
    assert_eq!(BREAKS.with(|b| *b.borrow()), 0, "破坏方块事件不应触发");
}

/// 地上掉出来的东西（`Pop` 和 `Throw` 加起来）：名字 → 总个数。
fn ground_items(events: &[Event]) -> BTreeMap<&'static str, u32> {
    let mut m = pops(events);
    for (k, v) in throws(events) {
        *m.entry(k).or_insert(0) += v;
    }
    m
}

fn gold_here(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, ctx| ctx.cmd(Cmd::SetBlock(ev.pos, reg().default_of("gold_block").unwrap())));
}
const GOLD_HERE: ModDef = ModDef { id: "goldhere", deps: &[], init: gold_here };

// mod-events / 破坏方块事件 / 同一格换上的方块也被挖掉
#[test]
fn break_event_replaced_block_dug() {
    let h = hooks(&[&GOLD_HERE]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who), "事件没被取消，dig 应返回挖了");
    assert_eq!(map.name(p), "air", "(0,64,0) 应是空气");
    assert_eq!(ground_items(&lv.events), BTreeMap::from([("dirt", 1)]), "掉出来的应是 1 个泥土，没有金块");
}

fn cancel_gold_here(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, ctx| {
        ev.cancel = true;
        ctx.cmd(Cmd::SetBlock(ev.pos, reg().default_of("gold_block").unwrap()));
    });
}
const CANCEL_GOLD_HERE: ModDef = ModDef { id: "cancelgoldhere", deps: &[], init: cancel_gold_here };

// mod-events / 破坏方块事件 / 取消时换上的方块留下
#[test]
fn break_event_cancel_keeps_replaced() {
    let h = hooks(&[&CANCEL_GOLD_HERE]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(!dig(&map, &mut lv, p, &who), "事件被取消，dig 应返回没挖");
    assert_eq!(map.name(p), "gold_block", "(0,64,0) 应是金块");
    assert!(ground_items(&lv.events).is_empty(), "什么也不应掉：{:?}", ground_items(&lv.events));
}

fn break_here(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, ctx| ctx.cmd(Cmd::Break(ev.pos)));
}
const BREAK_HERE: ModDef = ModDef { id: "breakhere", deps: &[], init: break_here };

// mod-events / 破坏方块事件 / 命令把这一格拆了就不再掉第二次
#[test]
fn break_event_cmd_break_no_double_drop() {
    let h = hooks(&[&BREAK_HERE]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who), "事件没被取消，dig 应返回挖了");
    assert_eq!(map.name(p), "air", "(0,64,0) 应是空气");
    assert_eq!(ground_items(&lv.events), BTreeMap::from([("dirt", 1)]), "地上应只有 1 个泥土");
}

// ---------------- 放置事件 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);
const P1: IVec3 = IVec3::new(0, 65, 0);

/// 生存模式玩家手拿 `n` 个 `item`，对着 (0,63,0) 石头的顶面右键放方块（走 `Edits::place_as`），改动写回世界。
/// 玩家站在 (2.5,64,2.5)：不占 (0,64,0)、(0,65,0)。返回 `place_as` 的结果（被取消或放不下是 None，client 就不扣物品）。
fn place_on_stone(map: &Map, lv: &mut Level, item: &str, n: u8) -> Option<(IVec3, BlockId)> {
    let on = IVec3::new(0, 63, 0);
    assert_eq!(map.name(on), "stone", "前提：(0,63,0) 是石头");
    let pl = Player::new(DVec3::new(2.5, 64.0, 2.5), GameMode::Survival);
    let held = stack(item, n);
    let who = Actor::new(&pl, Some(held));
    let u = Use { pos: on, face: UP, point: DVec3::new(0.5, 64.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
    let mut e = Edits::new(map, lv);
    let r = e.place_as(id(item), u, &who);
    e.flush();
    let l = e.finish();
    drop(e);
    map.write(l);
    r
}

thread_local! {
    /// 放置事件：(事件位置, 处理器读到的这些格子的方块)。
    static PLACES: RefCell<Vec<(IVec3, Vec<BlockId>)>> = const { RefCell::new(Vec::new()) };
}

fn take_places() -> Vec<(IVec3, Vec<BlockId>)> {
    PLACES.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn gold() -> BlockId {
    reg().default_of("gold_block").unwrap()
}

fn see_placed(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
        let seen = vec![ctx.block(ev.pos)];
        PLACES.with(|l| l.borrow_mut().push((ev.pos, seen)));
    });
}
const SEE_PLACED: ModDef = ModDef { id: "seeplaced", deps: &[], init: see_placed };

// mod-events / 放置事件 / 处理器看到放下的方块
#[test]
fn place_event_sees_placed_block() {
    take_places();
    let h = hooks(&[&SEE_PLACED]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    place_on_stone(&map, &mut lv, "dirt", 64);
    let got: Vec<(IVec3, Vec<&str>)> = take_places().into_iter().map(|(p, b)| (p, b.iter().map(|&b| reg().block(b).name).collect())).collect();
    assert_eq!(got, vec![(P0, vec!["dirt"])], "放置事件应在 (0,64,0) 触发一次，处理器读到的 (0,64,0) 应是泥土");
}

fn cancel_place_gold(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
        ev.cancel = true;
        ctx.cmd(Cmd::SetBlock(P0, gold()));
    });
}
const CANCEL_PLACE_GOLD: ModDef = ModDef { id: "cancelplacegold", deps: &[], init: cancel_place_gold };

// mod-events / 放置事件 / 取消时命令换上的被盖掉
#[test]
fn place_cancel_overrides_cmd_block() {
    let h = hooks(&[&CANCEL_PLACE_GOLD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let r = place_on_stone(&map, &mut lv, "dirt", 64);
    assert_eq!(r, None, "事件被取消，place_as 应返回 None（手里还是 64 个泥土）");
    assert_eq!(map.name(P0), "air", "(0,64,0) 应是空气");
}

fn place_gold(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::SetBlock(P0, gold())));
}
const PLACE_GOLD: ModDef = ModDef { id: "placegold", deps: &[], init: place_gold };

// mod-events / 放置事件 / 没取消时留着命令换上的
#[test]
fn place_keeps_cmd_block() {
    let h = hooks(&[&PLACE_GOLD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let r = place_on_stone(&map, &mut lv, "dirt", 64);
    assert!(r.is_some(), "事件没被取消，place_as 应返回 Some（手里扣成 63 个泥土）");
    assert_eq!(map.name(P0), "gold_block", "(0,64,0) 应是金块");
}

fn cancel_all_places(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, _| ev.cancel = true);
}
const CANCEL_ALL_PLACES: ModDef = ModDef { id: "cancelallplaces", deps: &[], init: cancel_all_places };

// mod-events / 放置事件 / 取消时方块自己的放下反应没有发生
#[test]
fn place_cancel_no_on_place() {
    let h = hooks(&[&CANCEL_ALL_PLACES]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let r = place_on_stone(&map, &mut lv, "rmc_test_a:marker", 1);
    assert_eq!(r, None, "事件被取消，place_as 应返回 None");
    assert_eq!(map.name(P0), "air", "(0,64,0) 应还是空气");
    assert_eq!(map.name(P1), "air", "(0,65,0) 应还是空气");
}

fn see_above(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
        let seen = vec![ctx.block(P1)];
        PLACES.with(|l| l.borrow_mut().push((ev.pos, seen)));
    });
}
const SEE_ABOVE: ModDef = ModDef { id: "seeabove", deps: &[], init: see_above };

// mod-events / 放置事件 / 放行以后才做放下反应
#[test]
fn place_on_place_after_event() {
    take_places();
    let h = hooks(&[&SEE_ABOVE]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let r = place_on_stone(&map, &mut lv, "rmc_test_a:marker", 1);
    assert!(r.is_some(), "事件没被取消，应放下了");
    let got = take_places();
    assert_eq!(got.len(), 1, "放置事件应触发一次");
    assert_eq!(reg().block(got[0].1[0]).name, "air", "处理器读到的 (0,65,0) 应是空气");
    assert_eq!(map.name(P0), "rmc_test_a:marker", "这一刻结束时 (0,64,0) 应是 rmc_test_a:marker");
    assert_eq!(map.name(P1), "gold_block", "这一刻结束时 (0,65,0) 应是金块");
}

fn see_door_cancel(r: &mut Registrar) {
    r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
        let seen = vec![ctx.block(P0), ctx.block(P1)];
        PLACES.with(|l| l.borrow_mut().push((ev.pos, seen)));
        ev.cancel = true;
    });
}
const SEE_DOOR_CANCEL: ModDef = ModDef { id: "seedoorcancel", deps: &[], init: see_door_cancel };

/// 方块名和 `half` 属性（门的下半、上半）。
fn door_half(b: BlockId) -> (&'static str, Option<&'static str>) {
    (reg().block(b).name, reg().get(b, "half"))
}

// mod-events / 放置事件 / 两格方块只触发一次，取消时两格都还原
#[test]
fn place_two_block_once_both_restored() {
    take_places();
    let h = hooks(&[&SEE_DOOR_CANCEL]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let r = place_on_stone(&map, &mut lv, "oak_door", 1);
    let got = take_places();
    assert_eq!(got.len(), 1, "放置事件应只触发 1 次");
    let seen: Vec<_> = got[0].1.iter().map(|&b| door_half(b)).collect();
    assert_eq!(seen, vec![("oak_door", Some("lower")), ("oak_door", Some("upper"))], "处理器读到的应是橡木门的下半和上半");
    assert_eq!(r, None, "事件被取消，place_as 应返回 None（手里还是 1 个橡木门）");
    assert_eq!(map.name(P0), "air", "之后 (0,64,0) 应是空气");
    assert_eq!(map.name(P1), "air", "之后 (0,65,0) 应是空气");
}

// ---------------- 掉落事件 ----------------

fn drops_init(r: &mut Registrar) {
    record_drops(r);
    record_broken(r);
}
const DROPS_MOD: ModDef = ModDef { id: "drops", deps: &[], init: drops_init };

// mod-events / 掉落事件 / 玩家挖的带玩家
#[test]
fn drops_player_dig_has_player() {
    clear_all();
    let h = hooks(&[&DROPS_MOD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who));
    let seen = DROPS.with(|l| l.borrow().clone());
    let evs = DROP_EVS.with(|l| l.borrow().clone());
    assert_eq!(seen.len(), 1, "掉落事件应触发一次");
    assert_eq!(tally(&seen[0]), BTreeMap::from([("dirt", 1)]));
    assert!(evs[0].1, "玩家不应为空");
}

/// 全是空气的世界里放 3 格泥土，在中间用 TNT 的威力炸。
fn blast_three_dirt() -> (Map, [IVec3; 3]) {
    let h = hooks(&[&DROPS_MOD]);
    let mut lv = level(1, &h);
    let map = Map::air();
    let dirt = [IVec3::new(1, 64, 0), IVec3::new(-1, 64, 0), IVec3::new(0, 64, 1)];
    for p in dirt {
        map.put(p, id("dirt"));
    }
    explode(&map, &mut lv, DVec3::new(0.5, 64.5, 0.5), 4.0);
    for p in dirt {
        assert_eq!(map.name(p), "air", "{p} 的泥土应被炸掉");
    }
    (map, dirt)
}

// mod-events / 掉落事件 / 爆炸的不带玩家
#[test]
fn drops_explosion_no_player() {
    clear_all();
    let (_, dirt) = blast_three_dirt();
    let mut evs = DROP_EVS.with(|l| l.borrow().clone());
    assert_eq!(evs.len(), 3, "每格泥土各触发一次：{evs:?}");
    assert!(evs.iter().all(|e| !e.1), "玩家都应为空：{evs:?}");
    let mut want = dirt.to_vec();
    want.sort_by_key(|p| p.to_array());
    evs.sort_by_key(|e| e.0.to_array());
    assert_eq!(evs.iter().map(|e| e.0).collect::<Vec<_>>(), want);
}

fn clear_drops(r: &mut Registrar) {
    r.on::<BlockDrops>(Prio::Normal, |ev, _| ev.drops.clear());
}
const CLEAR: ModDef = ModDef { id: "clear", deps: &[], init: clear_drops };

// mod-events / 掉落事件 / 清空掉落
#[test]
fn drops_cleared() {
    let h = hooks(&[&CLEAR]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who));
    assert_eq!(map.name(p), "air", "泥土应被挖掉");
    assert!(pops(&lv.events).is_empty() && throws(&lv.events).is_empty(), "地上什么也不应掉：{:?}", pops(&lv.events));
}

// mod-events / 掉落事件 / 列表为空也触发
#[test]
fn drops_empty_list_still_fires() {
    clear_all();
    let h = hooks(&[&DROPS_MOD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("glass"));
    let pl = survival();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who));
    let seen = DROPS.with(|l| l.borrow().clone());
    assert_eq!(seen.len(), 1, "掉落事件应触发一次");
    assert!(seen[0].is_empty(), "掉落列表应为空：{:?}", tally(&seen[0]));
}

// mod-events / 掉落事件 / 创造模式不触发
#[test]
fn drops_creative_not_fired() {
    clear_all();
    let h = hooks(&[&DROPS_MOD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, id("dirt"));
    let pl = creative();
    let who = Actor::new(&pl, None);
    assert!(dig(&map, &mut lv, p, &who));
    assert_eq!(DROPS.with(|l| l.borrow().len()), 0, "掉落事件不应触发");
    assert_eq!(BROKEN.with(|l| l.borrow().len()), 1, "方块被破坏事件应触发一次");
}

// ---------------- 方块被破坏事件 ----------------

// mod-events / 方块被破坏事件 / 挖掉后触发
#[test]
fn broken_after_dig() {
    clear_all();
    let h = hooks(&[&DROPS_MOD]);
    let mut lv = level(1, &h);
    let map = Map::stone();
    let p = IVec3::new(0, 64, 0);
    map.put(p, STONE);
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("iron_pickaxe", 1)));
    assert!(dig(&map, &mut lv, p, &who));
    let got = BROKEN.with(|l| l.borrow().clone());
    assert_eq!(got.len(), 1, "方块被破坏事件应触发一次");
    let (pos, state, _, now) = got[0];
    assert_eq!(pos, p);
    assert_eq!(reg().block(state).name, "stone", "原来的方块");
    assert_eq!(now, AIR, "处理器被调用时那一格应已是空气");
}

// mod-events / 方块被破坏事件 / 爆炸也触发
#[test]
fn broken_by_explosion() {
    clear_all();
    let (_, dirt) = blast_three_dirt();
    let got = BROKEN.with(|l| l.borrow().clone());
    assert_eq!(got.len(), 3, "应触发 3 次：{:?}", got.iter().map(|g| g.0).collect::<Vec<_>>());
    assert!(got.iter().all(|g| !g.2), "玩家都应为空");
    assert!(got.iter().all(|g| dirt.contains(&g.0)));
}

// ---------------- 生物生成事件 ----------------

// mod-events / 生物生成事件 / 刷怪蛋带原因
#[test]
fn spawn_egg_has_reason() {
    clear_all();
    let h = hooks(&[&SPAWN_REC]);
    let map = Map::grass();
    let mut mb = mobs(1, &h);
    let env = mob_env(DVec3::new(0.5, 64.0, 0.5));
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("cow_spawn_egg", 1)));
    assert!(mb.spawn_egg(&map, &env, &who, Kind::Cow, DVec3::new(0.5, 64.0, 0.5), false).is_some());
    let got: Vec<(Kind, Why)> = SPAWNS.with(|l| l.borrow().iter().map(|s| (s.0, s.1)).collect());
    assert_eq!(got, vec![(Kind::Cow, Why::Egg)]);
}

fn tough(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::Normal, |ev, _| {
        ev.health = 4.0;
        ev.keep = true;
    });
}
const TOUGH: ModDef = ModDef { id: "tough", deps: &[], init: tough };

// mod-events / 生物生成事件 / 改血量和不会消失
#[test]
fn spawn_health_and_keep() {
    let h = hooks(&[&TOUGH]);
    let map = Map::grass();
    let mut mb = mobs(1, &h);
    let env = mob_env(DVec3::new(0.5, 64.0, 0.5));
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("cow_spawn_egg", 1)));
    let id = mb.spawn_egg(&map, &env, &who, Kind::Cow, DVec3::new(0.5, 64.0, 0.5), false).expect("牛应放出来");
    let i = mb.find(id).expect("找得到这头牛");
    let m = &mb.list[i];
    assert_eq!(m.health, 4.0, "血量");
    assert!(m.has(sim::mob::flag::KEEP), "应带着不会消失的标记");
}

// mod-events / 生物生成事件 / 自然生成带原因
#[test]
fn natural_spawn_has_reason() {
    clear_all();
    let h = hooks(&[&SPAWN_REC]);
    let map = Map::grass();
    let mut mb = mobs(1, &h);
    let env = mob_env(DVec3::new(0.5, 64.0, 0.5));
    // 自然生成不是第一刻就把附近区块全放完，跑 40 刻（2 秒）
    for _ in 0..40 {
        mb.tick(&map, &env);
    }
    let got = SPAWNS.with(|l| l.borrow().clone());
    let n = mb.list.len();
    assert!(n > 0, "草地上应自然生成了动物");
    assert_eq!(got.len(), n, "每只生成的动物各触发一次");
    assert!(got.iter().all(|s| s.1 == Why::Natural), "原因都应是自然生成：{:?}", got.iter().map(|s| s.1).collect::<Vec<_>>());
}

// ---------------- 生物掉落事件 ----------------

fn clear_mob_drops(r: &mut Registrar) {
    r.on::<MobDrops>(Prio::Normal, |ev, _| ev.drops.clear());
}
const CLEAR_MOB: ModDef = ModDef { id: "clearmob", deps: &[], init: clear_mob_drops };

/// 在石头世界里放一头成年牛，让玩家打死，返回生物这边的事件。
fn kill_cow(h: &Arc<Hooks>) -> Vec<Event> {
    setup();
    let map = Map::stone();
    let mut mb = mobs(1, h);
    let id = mb.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 0.5), false, false);
    let i = mb.find(id).expect("找得到这头牛");
    mb.hurt(&map, i, 999.0, sim::mob::PLAYER, None, 0.0);
    std::mem::take(&mut mb.out.events)
}

// mod-events / 生物掉落事件 / 清空掉落
#[test]
fn mob_drops_cleared() {
    // 对照：没有处理器时成年牛被玩家杀死会掉东西（排除"本来就不掉"）
    let plain = kill_cow(&Hooks::shared_empty());
    assert!(!throws(&plain).is_empty(), "对照：没有处理器时牛应掉东西");
    let got = kill_cow(&hooks(&[&CLEAR_MOB]));
    assert!(throws(&got).is_empty(), "地上什么也不应掉：{:?}", throws(&got));
}

fn mob_drops_rec(r: &mut Registrar) {
    record_mob_drops(r);
}
const MOB_REC: ModDef = ModDef { id: "mobrec", deps: &[], init: mob_drops_rec };

// mod-events / 生物掉落事件 / 玩家杀的
#[test]
fn mob_drops_by_player() {
    clear_all();
    kill_cow(&hooks(&[&MOB_REC]));
    let got = MOB_DROPS.with(|l| l.borrow().clone());
    assert_eq!(got, vec![(Kind::Cow, true)]);
}

