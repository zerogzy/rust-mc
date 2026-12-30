//! 场景测试：compat-bridge-events（openspec 变更 compat-bridge-2，specs/compat-bridge-events/spec.md，design.md D1～D6、D11）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_events`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 测试模组 `rmc_test_events` 的每个监听把看到的事用 `say` 写进日志，各行的写法见它的 `EventsMod.java`；
//! 这里做事、收日志、逐行比。只要"装好了"的用 [`shared`]，要看启动过程、配置目录、日志级别的用 [`in_child`]。
//!
//! 挖、放走 `Edits`，右键走 `Game::right_click`，受伤、死亡、重生由 `Game::tick` 分发，都是引擎真正的入口；
//! 点生物、打生物、挖掘速度、捡起、丢出、世界打开保存关闭是 client 触发的，这里照 client 的 `hooks.rs`、`session.rs`
//! 用 `Level::fire`、`Level::fire_world` 触发，再照事件的结果往下做。

mod common;

use common::*;
use game::step::Budget;
use glam::{DVec3, IVec3};
use common::table::Table;
use modtest::Game;
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::hooks::{Actor, AttackEntity, BreakSpeed, EntityInteract, ItemEntityPickupPost, ItemEntityPickupPre, ItemToss, LevelLoad, LevelSave, LevelUnload, TriState};
use sim::item::Stack;
use sim::level::View;
use sim::mob::{Kind, Mob, PLAYER};
use sim::place::{E, UP};
use sim::vitals::{Cause, Effect};
use std::path::Path;
use std::time::Duration;
use world::blocks::reg;
use world::log::Capture;
use world::{AIR, BlockId, STONE};

/// 监听事件和登记配置的测试模组。
const EVENTS: &str = "rmc_test_events";
/// 什么事件也不监听的测试模组。
const ITEMS: &str = "rmc_test_items";
/// `rmc_test_events` 的 LOCAL 配置的文件名。
const LOCAL: &str = "rmc_test_events-local.toml";

// ---------------- 辅助 ----------------
//
// 测试世界 y < 64 是石头，玩家站在 (0.5, 64, 0.5)；方块都放在 [`P`] 附近，不碰到玩家。

/// 放测试方块的格子，下面是石头。
const P: IVec3 = IVec3::new(5, 64, 5);

/// 方块 `name` 的默认状态。注册表要先装好（[`shared`] 或 [`start`] 以后）。
fn state(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有方块 {name}"))
}

/// `n` 个 `name`。
fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里没有物品 {name}"))
}

/// 在 `p` 摆一个 `name`（直接写世界，不触发放置事件），再让玩家挖。返回 `Edits::dig` 的结果，被取消是 false。
fn set_and_dig(g: &mut Game, name: &str, p: IVec3) -> bool {
    g.world.set(p, state(name));
    g.dig(p)
}

/// 说的话里以 `prefix` 开头的，按先后。
fn said_with(log: &Capture, prefix: &str) -> Vec<String> {
    said(&log.lines()).into_iter().filter(|l| l.starts_with(prefix)).collect()
}

/// 说的话去掉每刻的 `tick ...`，按先后。
fn said_no_ticks(log: &Capture) -> Vec<String> {
    said(&log.lines()).into_iter().filter(|l| !l.starts_with("tick ")).collect()
}

/// 右键 `p` 的 `face` 面正中。
fn click(g: &mut Game, p: IVec3, face: usize) {
    let point = p.as_dvec3() + DVec3::splat(0.5) + sim::place::vec(face).as_dvec3() * 0.5;
    let fired = g.right_click(p, face, point);
    assert!(!fired.cancelled, "没有监听取消右键");
}

/// 走一刻，再像 client 那样执行这一刻里交出的命令。
fn step(g: &mut Game) {
    g.tick(1);
    let cmds = g.take_cmds();
    g.apply(cmds);
}

/// 右键生物的事件（client 的 `hooks::entity_interact`）。返回有没有被取消。
fn interact(g: &mut Game, target: &Mob) -> bool {
    let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
    let mut ev = EntityInteract { actor: &who, target, cancel: false };
    g.lv.fire::<EntityInteract>(&g.world, &mut ev);
    ev.cancel
}

/// 左键打编号 `id` 的生物，照 client 的 `start_attack`：先触发攻击事件，没取消才由 `Mobs::hurt` 扣 1 点血。返回有没有被取消。
fn attack(g: &mut Game, id: u32) -> bool {
    let target = g.mobs.get(id).expect("生物应还在").clone();
    let cancelled = {
        let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
        let mut ev = AttackEntity { actor: &who, target: &target, cancel: false };
        g.lv.fire::<AttackEntity>(&g.world, &mut ev);
        ev.cancel
    };
    if !cancelled {
        let i = g.mobs.find(id).expect("生物应还在");
        assert!(g.mobs.hurt(&g.world, i, 1.0, PLAYER, None, 0.0), "没取消的攻击应打得到");
    }
    cancelled
}

/// 捡之前的事件（client 的 `hooks::pickup_pre`），返回能不能捡。
fn pickup_pre(g: &mut Game, stack: Stack) -> TriState {
    let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
    let mut ev = ItemEntityPickupPre { actor: &who, stack, pickup_delay: 0, can_pickup: TriState::Default };
    g.lv.fire::<ItemEntityPickupPre>(&g.world, &mut ev);
    ev.can_pickup
}

/// 捡到以后的事件（client 的 `hooks::pickup_post`）。
fn pickup_post(g: &mut Game, original_stack: Stack, current_stack: Stack) {
    let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
    let mut ev = ItemEntityPickupPost { actor: &who, original_stack, current_stack };
    g.lv.fire::<ItemEntityPickupPost>(&g.world, &mut ev);
}

/// 丢出的事件（client 的 `hooks::toss`），返回有没有被取消。
fn toss(g: &mut Game, stack: Stack) -> bool {
    let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
    let mut ev = ItemToss { actor: &who, stack, cancel: false };
    g.lv.fire::<ItemToss>(&g.world, &mut ev);
    ev.cancel
}

/// 子进程的 stderr 里级别是 `level`（`警告`、`错误`）、含有 `parts` 每一个的日志正好有 `n` 条。在子进程里（None）什么也不查。
fn assert_level(stderr: Option<Vec<String>>, level: &str, parts: &[&str], n: usize) {
    let Some(lines) = stderr else { return };
    let head = format!("{level}：");
    let at: Vec<String> = lines.iter().filter_map(|l| l.strip_prefix(&head)).map(str::to_string).collect();
    assert_eq!(count_lines(&at, parts), n, "应有 {n} 条{level}同时含 {parts:?}，子进程的 stderr：{lines:#?}");
}

/// 在子进程的 `dir` 里只装 `name`，走完启动。
fn start_with(dir: &Path, name: &str) -> Started {
    copy_test_jar(&subdir(dir, "mods"), name);
    let s = start(dir);
    assert!(s.bridged.iter().any(|m| m.id == name), "桥应装上 {name}，日志：{:#?}", s.log);
    s
}

// ---------------- 登记监听的写法 ----------------

// compat-bridge-events / 登记监听的写法 / 三种写法都收到
#[test]
fn every_way_of_listening_is_called() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    assert!(set_and_dig(&mut g, "stone", P));
    // 六个各一次，位置和方块都是这一格的；这里不看先后
    let mut got = said_with(&log, "way ");
    got.sort();
    let want = ["anonymous", "class", "lambda", "object", "reference", "subscriber"].map(|how| format!("way {how} 5 64 5 Block{{minecraft:stone}}"));
    assert_eq!(got, want);
}

// compat-bridge-events / 登记监听的写法 / 按优先级调
#[test]
fn listeners_run_by_priority() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    assert!(set_and_dig(&mut g, "stone", P));
    // 登记的先后是 LOWEST、NORMAL、HIGHEST
    assert_eq!(said_with(&log, "prio "), ["prio HIGHEST", "prio NORMAL", "prio LOWEST"]);
}

// compat-bridge-events / 登记监听的写法 / 登记错了报错
#[test]
fn registering_an_object_without_handlers_throws() {
    let (s, _g) = shared(EVENTS);
    let bad: Vec<String> = said(&s.log).into_iter().filter(|l| l.starts_with("bad-register ")).collect();
    assert_eq!(bad, ["bad-register IllegalArgumentException"]);
    // 其余监听照常：登记错的那一句之前（六种写法）和之后（放置）登记的都收得到
    let mut g = game(s);
    let log = Capture::start();
    assert!(set_and_dig(&mut g, "stone", P));
    assert_eq!(said_with(&log, "way ").len(), 6, "前面登记的六个监听应照常");
    assert!(g.place(state("dirt"), P - IVec3::Y).is_some());
    assert_eq!(said_with(&log, "place "), ["place 5 64 5 Block{minecraft:dirt}"], "后面登记的监听应照常");
}

// ---------------- 事件对到引擎 ----------------

// compat-bridge-events / 事件对到引擎 / 取消破坏
#[test]
fn cancelled_break_keeps_the_block() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    assert!(!set_and_dig(&mut g, "gold_block", P), "挖金块应被取消");
    assert_eq!(g.world.block(P), state("gold_block"), "金块应还在");
    assert_eq!(said_with(&log, "gold-low"), Vec::<String>::new(), "取消以后 LOW 的监听不该被调");
}

// compat-bridge-events / 事件对到引擎 / 取消放置
#[test]
fn cancelled_place_leaves_air() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    assert_eq!(g.place(state("diamond_block"), P - IVec3::Y), None, "放钻石块应被取消");
    assert_eq!(g.world.block(P), AIR, "那一格应还是空气");
    assert_eq!(said_with(&log, "place "), ["place 5 64 5 Block{minecraft:diamond_block}"], "是监听取消的，不是本来就放不下");
    // 同一格放别的放得下
    assert_eq!(g.place(state("dirt"), P - IVec3::Y).map(|r| r.0), Some(P));
    assert_eq!(g.world.block(P), state("dirt"));
}

// compat-bridge-events / 事件对到引擎 / 点击方块和物品
#[test]
fn clicks_carry_position_face_hand_and_item() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    g.held = Some(stack("stick", 1));
    g.world.set(P, state("stone"));
    let log = Capture::start();
    assert!(!g.left_click(P).cancelled);
    click(&mut g, P, E);
    assert!(!g.use_item(false).expect("手里有木棍").cancelled);
    // 三个各一次。引擎的左键事件没有面，design.md D2 定的是 null
    assert_eq!(
        said_no_ticks(&log),
        ["left 5 64 5 null MAIN_HAND minecraft:stick", "right 5 64 5 east MAIN_HAND minecraft:stick", "use MAIN_HAND minecraft:stick"]
    );
}

// compat-bridge-events / 事件对到引擎 / 点生物和打生物
#[test]
fn interacting_with_and_attacking_a_pig() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let id = g.mobs.spawn(Kind::Pig, DVec3::new(0.5, 64.0, 3.5), false, false);
    let pig = g.mobs.get(id).unwrap().clone();
    let log = Capture::start();
    assert!(!interact(&mut g, &pig));
    assert!(!attack(&mut g, id), "空手打没有监听取消");
    assert_eq!(said_no_ticks(&log), ["interact minecraft:pig MAIN_HAND", "attack minecraft:pig", "mob-damage minecraft:pig 1.0 1.0"], "两个监听各一次，打中了再有受伤事件");
    assert_eq!(g.mobs.get(id).unwrap().health, pig.health - 1.0, "没取消的攻击应掉血");

    // 拿木棍时监听取消攻击。换一只没挨过打的，免得是受伤后的无敌时间挡住的
    let id = g.mobs.spawn(Kind::Pig, DVec3::new(3.5, 64.0, 0.5), false, false);
    let full = g.mobs.get(id).unwrap().health;
    g.held = Some(stack("stick", 1));
    let log = Capture::start();
    assert!(attack(&mut g, id), "拿木棍打应被取消");
    assert_eq!(said_no_ticks(&log), ["attack minecraft:pig"]);
    assert_eq!(g.mobs.get(id).unwrap().health, full, "取消了攻击不该掉血");
}

// compat-bridge-events / 事件对到引擎 / 改挖掘速度
#[test]
fn break_speed_is_doubled() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    let new_speed = {
        let who = Actor { player: &g.player, held: g.held, offhand: g.offhand, armor: g.armor };
        let mut ev = BreakSpeed { actor: &who, state: state("stone"), pos: P, original_speed: 1.5, new_speed: 1.5, cancel: false };
        g.lv.fire::<BreakSpeed>(&g.world, &mut ev);
        assert!(!ev.cancel, "没有监听取消");
        assert_eq!(ev.original_speed, 1.5, "原来的速度不变");
        ev.new_speed
    };
    assert_eq!(new_speed, 3.0, "引擎事件的新速度应是 2 倍");
    // LOWEST 的监听看到的：原来的、改过的
    assert_eq!(said_with(&log, "speed "), ["speed 1.5 3.0"]);
}

// compat-bridge-events / 事件对到引擎 / 改方块掉落
#[test]
fn block_drops_gain_a_diamond() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    assert!(set_and_dig(&mut g, "dirt", P));
    let mut drops: Vec<_> = g.drops().iter().map(|s| (s.name(), s.count)).collect();
    drops.sort();
    assert_eq!(drops, [("diamond", 1), ("dirt", 1)]);
}

// compat-bridge-events / 事件对到引擎 / 捡起和丢出
#[test]
fn pickup_and_toss() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    assert_eq!(pickup_pre(&mut g, stack("cobblestone", 3)), TriState::False, "圆石应不能捡");
    assert_eq!(pickup_pre(&mut g, stack("dirt", 5)), TriState::Default, "别的东西照原来的条件");
    // 地上 5 个泥土，捡完剩 2 个
    pickup_post(&mut g, stack("dirt", 5), stack("dirt", 2));
    assert_eq!(said_with(&log, "picked "), ["picked minecraft:dirt 5 2"]);
    assert!(toss(&mut g, stack("stick", 3)), "丢木棍应被取消");
    assert!(!toss(&mut g, stack("dirt", 4)), "丢别的不取消");
    assert_eq!(said_with(&log, "toss "), ["toss minecraft:stick 3", "toss minecraft:dirt 4"]);
}

// compat-bridge-events / 事件对到引擎 / 受伤、死亡、重生
#[test]
fn damage_death_and_clone() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    // 第一刻只记下玩家活着
    g.tick(1);
    let log = Capture::start();
    assert!(g.player.hurt(Cause::Magic, 3.0));
    assert_eq!(g.player.vitals.health, 17.0);
    g.tick(1);
    assert_eq!(said_no_ticks(&log), ["damage 3.0"], "受 3 点伤只有受伤事件");

    // 打死：致死的这一下也是一次受伤，排在死亡前面。清掉无敌时间，伤害才是整 17 点
    let log = Capture::start();
    g.player.vitals.cooldown = 0;
    assert!(g.player.hurt(Cause::Magic, 17.0));
    assert!(!g.player.alive());
    g.tick(3);
    assert_eq!(said_no_ticks(&log), ["damage 17.0", "death player"], "死亡事件一次");

    let log = Capture::start();
    g.respawn();
    g.tick(3);
    assert_eq!(said_no_ticks(&log), ["clone true"], "重生事件一次，isWasDeath 是真");
}

// compat-bridge-events / 事件对到引擎 / 生物受伤
#[test]
fn hurt_pig_fires_damage() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let id = g.mobs.spawn(Kind::Pig, DVec3::new(0.5, 64.0, 3.5), false, false);
    let i = g.mobs.find(id).unwrap();
    let log = Capture::start();
    assert!(g.mobs.hurt(&g.world, i, 3.0, 0, None, 0.0));
    assert_eq!(said_no_ticks(&log), ["mob-damage minecraft:pig 3.0 3.0"], "种类、扣掉的血、原来的伤害");
}

// compat-bridge-events / 事件对到引擎 / 世界打开、保存、关闭
#[test]
fn level_load_save_unload() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    g.lv.fire_world::<LevelLoad>(&g.world, |level| LevelLoad { level });
    g.lv.fire_world::<LevelSave>(&g.world, |level| LevelSave { level });
    g.lv.fire_world::<LevelUnload>(&g.world, |level| LevelUnload { level });
    assert_eq!(said_no_ticks(&log), ["level load", "level save", "level unload"]);
}

// compat-bridge-events / 事件对到引擎 / 事件里读写世界
#[test]
fn listener_writes_and_reads_the_world() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    g.world.set(P, state("emerald_block"));
    let log = Capture::start();
    click(&mut g, P, UP);
    assert_eq!(said_with(&log, "glass "), ["glass Block{minecraft:glass}"], "同一个监听里再读应读到玻璃");
    assert_eq!(g.world.block(P + IVec3::Y), state("glass"), "事件做完以后世界里应是玻璃");
}

// ---------------- 引擎没有的事件 ----------------

// compat-bridge-events / 引擎没有的事件 / 没有对应的事件
#[test]
fn unknown_event_warns_once_and_the_rest_works() {
    let err = in_child("unknown_event_warns_once_and_the_rest_works", |dir| {
        let s = start_with(dir, EVENTS);
        assert_eq!(count_lines(&s.log, &[EVENTS, "ServerChatEvent"]), 1, "应正好有一条警告：{:#?}", s.log);
        // ByClass 里同时监听 BreakBlockEvent 和 ServerChatEvent
        let mut g = game(&s);
        let log = Capture::start();
        assert!(set_and_dig(&mut g, "stone", P));
        assert_eq!(said_with(&log, "way class "), ["way class 5 64 5 Block{minecraft:stone}"], "同一个类里破坏方块的监听应照常");
    });
    assert_level(err, "警告", &[EVENTS, "ServerChatEvent"], 1);
}

// compat-bridge-events / 引擎没有的事件 / 没人监听的不进 JVM
#[test]
fn unlistened_event_stays_out_of_the_jvm() {
    in_child("unlistened_event_stays_out_of_the_jvm", |dir| {
        let s = start_with(dir, ITEMS);
        assert!(jvmbridge::started(), "JVM 应启动了，不然次数不变说明不了什么");
        let mut g = game(&s);
        g.world.set(P, state("stone"));
        let before = jvmbridge::upcalls();
        assert!(g.dig(P));
        assert_eq!(jvmbridge::upcalls(), before, "挖石头不该进 JVM");
        assert_eq!(g.world.block(P), AIR, "石头应挖掉了");
    });
}

// ---------------- 监听出错 ----------------

// compat-bridge-events / 监听出错 / 监听抛异常
#[test]
fn throwing_listener_is_logged_once() {
    let parts = [EVENTS, "BreakBlockEvent", "IllegalStateException"];
    let err = in_child("throwing_listener_is_logged_once", |dir| {
        let s = start_with(dir, EVENTS);
        let mut g = game(&s);
        let log = Capture::start();
        for p in [P, P + IVec3::X] {
            assert!(set_and_dig(&mut g, "iron_block", p));
            assert_eq!(g.world.block(p), AIR, "{p} 的铁块应挖掉了");
        }
        assert_eq!(said_with(&log, "iron-after"), ["iron-after", "iron-after"], "后面的监听应被调两次");
        assert_eq!(count_lines(&log.lines(), &parts), 1, "应只有一条错误：{:#?}", log.lines());
    });
    assert_level(err, "错误", &parts, 1);
}

// ---------------- 启动阶段的事件 ----------------

// compat-bridge-events / 启动阶段的事件 / 顺序和次数
#[test]
fn startup_events_in_order() {
    in_child("startup_events_in_order", |dir| {
        std::fs::write(subdir(dir, "config").join(LOCAL), CHANGED).unwrap();
        let s = start_with(dir, EVENTS);
        let got: Vec<String> = said(&s.log).into_iter().filter(|l| ["life ", "config ", "enqueued"].iter().any(|p| l.starts_with(p))).collect();
        // 登记的先后和这里相反。"config" 和 "enqueued" 是 FMLCommonSetupEvent 的监听读到的配置、enqueueWork 的任务
        assert_eq!(
            got,
            [
                "life RegisterPayloadHandlersEvent",
                "life ModConfigEvent.Loading rmc_test_events-local.toml",
                "life FMLCommonSetupEvent",
                CHANGED_SAID,
                "enqueued",
                "life FMLClientSetupEvent",
                "life FMLLoadCompleteEvent",
            ]
        );
    });
}

// compat-bridge-events / 启动阶段的事件 / 两个模组的任务
#[test]
fn enqueued_work_waits_for_every_mod() {
    in_child("enqueued_work_waits_for_every_mod", |dir| {
        copy_test_jar(&subdir(dir, "mods"), "rmc_test_early");
        let s = start_with(dir, EVENTS);
        let got: Vec<String> = said(&s.log).into_iter().filter(|l| ["first ", "life FMLCommon", "enqueued", "life FMLClient"].iter().any(|p| l.starts_with(p))).collect();
        assert_eq!(
            got,
            [
                "first setup",
                "first queued false false",
                "life FMLCommonSetupEvent",
                "first task",
                "enqueued",
                "first client true 早",
                "life FMLClientSetupEvent",
            ]
        );
        assert_eq!(count_lines(&s.log, &["rmc_test_early", "FMLCommonSetupEvent", "测试用的任务错误"]), 1, "抛的异常应写一条：{:#?}", s.log);
        // 任务算在它自己的模组头上。引擎的订阅在这之前就定了，这时才登记的监听收不到（compat-bridge-2 的欠账），警告里要是它的名字
        assert_eq!(count_lines(&s.log, &["模组 rmc_test_early 在启动以后才监听", "LevelEvent$Load"]), 1, "{:#?}", s.log);
    });
}

// ---------------- 每刻和延后执行 ----------------

// compat-bridge-events / 每刻和延后执行 / 每刻一次
#[test]
fn ticks_fire_once_each() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    let log = Capture::start();
    g.tick(5);
    let ticks = said_with(&log, "tick ");
    assert_eq!(ticks.len(), 5 * 6, "每刻六个事件各一次：{ticks:#?}");
    let mut counts = Vec::new();
    for t in ticks.chunks(6) {
        // 引擎的玩家在世界之前走（bridge-threading design.md D6）
        assert_eq!(t[..5], ["tick server.pre", "tick player.pre", "tick player.post", "tick level.pre", "tick level.post"], "一刻里的先后");
        // "tick server.post <刻数> <是不是服务端线程组>"
        let n = t[5].strip_prefix("tick server.post ").and_then(|r| r.strip_suffix(" true"));
        counts.push(n.and_then(|n| n.parse::<i64>().ok()).unwrap_or_else(|| panic!("最后应是服务端线程组里的 server.post，是 {}", t[5])));
    }
    assert!(counts.windows(2).all(|w| w[1] == w[0] + 1), "getTickCount 应每次加 1：{counts:?}");

    // 需求正文：玩家死着时也触发服务端的
    assert!(g.player.hurt(Cause::Magic, 100.0));
    assert!(!g.player.alive());
    let log = Capture::start();
    g.tick(2);
    assert_eq!(said_with(&log, "tick server.pre").len(), 2, "玩家死着时 server.pre 应照常");
    assert_eq!(said_with(&log, "tick server.post ").len(), 2, "玩家死着时 server.post 应照常");
}

// compat-bridge-events / 每刻和延后执行 / 世界走之前和之后
#[test]
fn world_moves_between_pre_and_post() {
    in_child("world_moves_between_pre_and_post", |dir| {
        copy_test_jar(&subdir(dir, "mods"), "rmc_test_early");
        let s = start_with(dir, EVENTS);
        // 四个事件点在 `Game::tick_all` 里的位置要用真的 Game 看
        let mut t = Table::new(&s);
        t.put(P, "rmc_test_early:flipper");
        assert_eq!(t.block(P + IVec3::Y), AIR, "前提：上面一格先是空的");

        let log = Capture::start();
        t.ticks(1);
        assert_eq!(t.block(P + IVec3::Y), STONE, "前提：这一刻换过了");
        assert_eq!(
            said_with(&log, "around "),
            [
                "around server.pre early Block{minecraft:air}",
                "around server.pre events Block{minecraft:air}",
                "around level.pre early Block{minecraft:air}",
                "around level.pre events Block{minecraft:air}",
                "around level.post early Block{minecraft:stone}",
                "around level.post events Block{minecraft:stone}",
                "around server.post early Block{minecraft:stone}",
                "around server.post events Block{minecraft:stone}",
            ]
        );
    });
}

// compat-bridge-events / 每刻和延后执行 / 没人在场
#[test]
fn ticks_fire_with_nobody_there() {
    in_child("ticks_fire_with_nobody_there", |dir| {
        let s = start_with(dir, EVENTS);
        let home = subdir(dir, "server");
        let text = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nlevel-type=minecraft:flat\nview-distance=2\npause-when-empty-seconds=0\n";
        std::fs::write(home.join("server.properties"), text).unwrap();
        let setup = WorldSetup { hooks: s.hooks.clone(), ..WorldSetup::plain() };
        let mut server = DedicatedServer::start(&home, Tuning { log: false, ..Tuning::default() }, setup).unwrap_or_else(|e| panic!("服务器起不来：{e}"));
        let log = Capture::start();
        for _ in 0..5 {
            server.tick();
        }
        for kind in ["server.pre", "level.pre", "level.post", "server.post"] {
            assert_eq!(said_with(&log, &format!("tick {kind}")).len(), 5, "{kind} 应每刻一次");
        }
        assert_eq!(said_with(&log, "tick player."), Vec::<String>::new(), "没有玩家");
        // "tick server.post <刻数> <是不是服务端线程组>"
        let counts: Vec<i64> = said_with(&log, "tick server.post ").iter().map(|l| l.split(' ').nth(2).unwrap().parse().unwrap()).collect();
        assert!(counts.windows(2).all(|w| w[1] == w[0] + 1), "getTickCount 应每次加 1：{counts:?}");
    });
}

// compat-bridge-events / 每刻和延后执行（正文：世界每走一刻各一次；补跑的刻和冻结着的刻也是，刻数每次打开世界从头数）
#[test]
fn catch_up_ticks_fire_the_world_events() {
    let (s, _g) = shared(EVENTS);
    // 上一次的世界走过几刻，刻数不接着数
    Table::new(s).ticks(3);
    let mut t = Table::new(s);
    t.g.lv.tick.set_rate(100.0);
    let budget = Budget::new(Duration::from_secs(30));
    for (n, frozen) in [(1, false), (2, true)] {
        t.g.lv.tick.set_frozen(frozen);
        let before = t.g.lv.time;
        let log = Capture::start();
        assert!(t.g.extra_tick(&mut t.w, &mut 1.0, &budget).is_some(), "前提：要补跑一刻");
        assert_eq!(t.g.lv.time, before + u64::from(!frozen), "前提：冻结着时世界不走");
        let want = ["tick server.pre".into(), "tick level.pre".into(), "tick level.post".into(), format!("tick server.post {n} true")];
        assert_eq!(said_with(&log, "tick "), want, "frozen={frozen}");
    }
}

// compat-bridge-events / 每刻和延后执行 / 延后执行
#[test]
fn queued_work_runs_after_ten_ticks() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    g.world.set(P, state("redstone_block"));
    let log = Capture::start();
    click(&mut g, P, UP);
    for n in 1..=9 {
        step(&mut g);
        assert!(!g.player.vitals.has(Effect::Speed), "第 {n} 刻不该有速度");
    }
    assert_eq!(said_with(&log, "work"), Vec::<String>::new(), "第 9 刻任务还没跑");
    step(&mut g);
    assert_eq!(said_with(&log, "work"), ["work"], "第 10 刻跑一次任务");
    assert_eq!(g.player.vitals.amp(Effect::Speed), Some(1), "第 11 刻之前应有等级 1 的速度");
}

// compat-bridge-events / 每刻和延后执行 / 重生以后不作用
#[test]
fn queued_work_does_not_touch_the_respawned_player() {
    let (s, _g) = shared(EVENTS);
    let mut g = game(s);
    step(&mut g);
    g.world.set(P, state("redstone_block"));
    let log = Capture::start();
    click(&mut g, P, UP);
    assert!(g.player.hurt(Cause::Magic, 100.0));
    assert!(!g.player.alive());
    step(&mut g);
    g.respawn();
    for n in 1..=20 {
        step(&mut g);
        assert!(!g.player.vitals.has(Effect::Speed), "重生以后第 {n} 刻不该有速度");
    }
    // 任务确实在重生以后跑过，只是没作用到新玩家身上
    assert_eq!(said_no_ticks(&log).iter().filter(|l| *l == "clone true" || *l == "work").collect::<Vec<_>>(), ["clone true", "work"]);
}

// ---------------- 配置 ----------------

/// 默认的 `rmc_test_events-local.toml` 的各行，写法照 mod-config「生成默认的配置文件」。
const DEFAULT: [&str; 18] = [
    "#general settings",
    "[general]",
    "\t#a flag",
    "\tflag = true",
    "\t#a count",
    "\t# Default: 5",
    "\t# Range: 1 ~ 10",
    "\tcount = 5",
    "\t#a ratio",
    "\t# Default: 0.5",
    "\t# Range: 0.0 ~ 1.0",
    "\tratio = 0.5",
    "\t#a name",
    "\tname = \"steve\"",
    "\t#a mode",
    "\t#Allowed Values: SLOW, NORMAL, FAST",
    "\tmode = \"NORMAL\"",
    "\t#some names",
];

/// 默认文件的最后一行。
const DEFAULT_NAMES: &str = "\tnames = [\"a\", \"b\"]";

/// 每一项都合格、都和默认值不同的文件，注释齐全。
const CHANGED: &str = "#general settings
[general]
\t#a flag
\tflag = false
\t#a count
\t# Default: 5
\t# Range: 1 ~ 10
\tcount = 8
\t#a ratio
\t# Default: 0.5
\t# Range: 0.0 ~ 1.0
\tratio = 0.25
\t#a name
\tname = \"alex\"
\t#a mode
\t#Allowed Values: SLOW, NORMAL, FAST
\tmode = \"FAST\"
\t#some names
\tnames = [\"x\", \"y\", \"z\"]
";

/// 装着 [`CHANGED`] 时测试模组读到的。
const CHANGED_SAID: &str = "config flag=false count=8 ratio=0.25 name=alex mode=FAST names=[x, y, z]";

/// 配置目录里 `rmc_test_events-local` 开头的文件名，排好序。
fn local_files(config: &Path) -> Vec<String> {
    let list = std::fs::read_dir(config).expect("应有配置目录");
    let mut v: Vec<String> = list.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("rmc_test_events-local")).collect();
    v.sort();
    v
}

/// 测试模组在 `FMLCommonSetupEvent` 里读到的配置。
fn config_said(s: &Started) -> Vec<String> {
    said(&s.log).into_iter().filter(|l| l.starts_with("config ")).collect()
}

// compat-bridge-events / 配置 / 生成默认文件
#[test]
fn default_config_file() {
    in_child("default_config_file", |dir| {
        let s = start_with(dir, EVENTS);
        let config = dir.join("config");
        assert_eq!(local_files(&config), [LOCAL], "只有配置文件，没有备份");
        let text = std::fs::read_to_string(config.join(LOCAL)).unwrap();
        let mut want = DEFAULT.to_vec();
        want.push(DEFAULT_NAMES);
        assert_eq!(text.lines().collect::<Vec<_>>(), want, "每一项的注释、范围和默认值");
        assert_eq!(config_said(&s), ["config flag=true count=5 ratio=0.5 name=steve mode=NORMAL names=[a, b]"], "Java 里读到默认值");
    });
}

// compat-bridge-events / 配置 / 读到文件里的值
#[test]
fn config_values_come_from_the_file() {
    in_child("config_values_come_from_the_file", |dir| {
        let config = subdir(dir, "config");
        std::fs::write(config.join(LOCAL), CHANGED).unwrap();
        let s = start_with(dir, EVENTS);
        assert_eq!(config_said(&s), [CHANGED_SAID]);
        // 合格的文件不改写、不备份（mod-config「读配置文件」）
        assert_eq!(std::fs::read_to_string(config.join(LOCAL)).unwrap(), CHANGED, "合格的文件不该改写");
        assert_eq!(local_files(&config), [LOCAL], "合格的文件不该有备份");
    });
}

// compat-bridge-events / 配置 / 改正不合格的值
#[test]
fn bad_config_values_are_corrected() {
    in_child("bad_config_values_are_corrected", |dir| {
        let config = subdir(dir, "config");
        // 整数超出 1～10；"badone" 是 Java 的校验函数不认的
        let broken = CHANGED.replace("count = 8", "count = 99").replace("[\"x\", \"y\", \"z\"]", "[\"x\", \"badone\", \"z\"]");
        assert!(broken.contains("count = 99") && broken.contains("badone"), "两处都应改到了");
        std::fs::write(config.join(LOCAL), &broken).unwrap();
        let s = start_with(dir, EVENTS);
        // 别的合格的值保留
        assert_eq!(config_said(&s), ["config flag=false count=10 ratio=0.25 name=alex mode=FAST names=[x, z]"]);
        let fixed = CHANGED.replace("count = 8", "count = 10").replace("[\"x\", \"y\", \"z\"]", "[\"x\", \"z\"]");
        let text = std::fs::read_to_string(config.join(LOCAL)).unwrap();
        assert_eq!(text.lines().collect::<Vec<_>>(), fixed.lines().collect::<Vec<_>>(), "文件应被改正");
        assert_eq!(local_files(&config), ["rmc_test_events-local-1.toml.bak", LOCAL], "应有一份备份");
        assert_eq!(std::fs::read_to_string(config.join("rmc_test_events-local-1.toml.bak")).unwrap(), broken, "备份应是改正之前的内容");
    });
}

// compat-bridge-events / 配置 / 加载以前读
#[test]
fn reading_config_too_early_throws() {
    let err = in_child("reading_config_too_early_throws", |dir| {
        // start_with 里断言了模组照常装上
        let s = start_with(dir, EVENTS);
        let lines = said(&s.log);
        let early: Vec<&String> = lines.iter().filter(|l| l.starts_with("early ")).collect();
        assert_eq!(early, ["early IllegalStateException"]);
        assert_eq!(config_said(&s).len(), 1, "加载以后照常读得到");
        // 需求正文：STARTUP 类型写一条警告，值是默认值
        assert!(lines.iter().any(|l| l == "startup 7"), "STARTUP 的值应是默认值 7：{lines:#?}");
        assert_eq!(count_lines(&s.log, &[EVENTS, "STARTUP"]), 1, "STARTUP 应有一条警告：{:#?}", s.log);
    });
    assert_level(err, "警告", &[EVENTS, "STARTUP"], 1);
}
