//! 场景测试：mod-payloads 在 sim 这一层的部分（openspec 变更 mod-interaction-events，specs/mod-payloads/spec.md）。
//!
//! 照 design.md D12、D14：用 `modtest::Game`，测试模组是本文件里的 `ModDef` 常量。消息在模组 `init` 里用
//! `PayloadRegistrar::play_to_server` 注册，拿到的句柄放进 `thread_local!` 带出来给测试发。送达走 `Game::tick`：
//! 它每刻在受伤、死亡、重生的分发之后调 `sim::hooks::deliver_payloads` 并执行交出的命令，再触发玩家每刻事件
//! （mod-interaction-events 第 9 组接上），测试不自己调 `deliver_payloads`。
//!
//! 不在这一层的场景（「不带进下一个世界」：要退出、再进世界）在 client 的 `scenario_mod_payloads` 模块里。
//!
//! cargo 的测试多线程并行跑：处理器的记录和句柄都放进 `thread_local!`，每个测试开头清空。
//! 模组的 `init` 和处理器都在测试自己的线程里同步调用，所以每个测试看到的只是自己的。

use modapi::payload::{RegisterPayloads, byte_buf_codecs::VAR_INT};
use modtest::{Game, RulesDir, stack};
use sim::hooks::{Actor, Cmd, Ctx, ModDef, Payload, PlayerTick, Prio, Registrar};
use sim::item::Stack;
use sim::level::Event;
use std::cell::RefCell;

// ---------------- 测试模组 ----------------

/// 处理器按调用顺序记下来的一条。
#[derive(Clone, Debug, PartialEq)]
enum Rec {
    /// 收到消息 `ping`：内容。
    Ping(i32),
    /// 玩家每刻事件。
    Tick,
    /// 收到消息 `give`：当时上下文里玩家主手的物品名。
    Held(Option<&'static str>),
}

thread_local! {
    static LOG: RefCell<Vec<Rec>> = const { RefCell::new(Vec::new()) };
    /// `init` 里注册 `ping` 拿到的句柄。
    static PING: RefCell<Option<Payload<i32>>> = const { RefCell::new(None) };
    /// `init` 里注册 `give` 拿到的句柄。
    static GIVE: RefCell<Option<Payload<i32>>> = const { RefCell::new(None) };
}

fn log(r: Rec) {
    LOG.with(|l| l.borrow_mut().push(r));
}

fn take_log() -> Vec<Rec> {
    LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

/// 清空本线程的记录和句柄（每个测试开头调）。
fn reset() {
    take_log();
    PING.with(|p| *p.borrow_mut() = None);
    GIVE.with(|p| *p.borrow_mut() = None);
}

fn ping() -> Payload<i32> {
    PING.with(|p| p.borrow().clone()).expect("init 里应已注册 ping 并带出句柄")
}

fn give() -> Payload<i32> {
    GIVE.with(|p| p.borrow().clone()).expect("init 里应已注册 give 并带出句柄")
}

/// 注册消息 `ping`（内容是整数），记下收到的内容；同时订阅玩家每刻事件。两边按调用顺序记进 [`LOG`]。
fn init_ping(r: &mut Registrar) {
    let p = r.payloads("1").play_to_server("ping", VAR_INT,|value: i32, _actor: &Actor, _ctx: &mut Ctx| log(Rec::Ping(value)));
    PING.with(|s| *s.borrow_mut() = Some(p));
    r.on::<PlayerTick>(Prio::Normal, |_, _| log(Rec::Tick));
}

static PING_MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_ping };

/// 两次注册路径是 `ping` 的消息。
fn init_dup(r: &mut Registrar) {
    let _a = r.payloads("1").play_to_server("ping", VAR_INT, |_: i32, _: &Actor, _: &mut Ctx| {});
    let _b = r.payloads("1").play_to_server("ping", VAR_INT,|_: i32, _: &Actor, _: &mut Ctx| {});
}

static DUP_MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_dup };

/// 注册消息 `give`：记下上下文里玩家主手的物品，交出"给玩家 1 个圆石"的命令。
fn init_give(r: &mut Registrar) {
    let p = r.payloads("1").play_to_server("give", VAR_INT,|_: i32, actor: &Actor, ctx: &mut Ctx| {
        log(Rec::Held(actor.held.map(|s| s.name())));
        ctx.cmd(Cmd::InventoryAdd { item: Stack::named("cobblestone", 1).expect("有圆石"), count: 1, or_else: Vec::new() });
    });
    GIVE.with(|s| *s.borrow_mut() = Some(p));
}

static GIVE_MOD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_give };

// ---------------- 注册客户端到服务端的消息 ----------------

// mod-payloads / 注册客户端到服务端的消息 / 注册后拿到句柄
#[test]
fn register_returns_handle_with_name() {
    reset();
    let rules = RulesDir::new();
    let g = Game::new(&[&PING_MOD], rules.path());
    assert!(g.is_ok(), "注册一种消息后应启动成功：{:?}", g.err());
    assert_eq!(ping().name().to_string(), "rmc_test_a:ping", "消息的名字应是 <模组 id>:<路径>");
}

// mod-payloads / 注册客户端到服务端的消息 / 重名
#[test]
fn duplicate_name_fails_startup() {
    reset();
    let rules = RulesDir::new();
    let e = match Game::new(&[&DUP_MOD], rules.path()) {
        Ok(_) => panic!("同一个名字注册两次应启动失败"),
        Err(e) => e,
    };
    assert!(e.contains("rmc_test_a:ping"), "报错里应含有重名的消息名 rmc_test_a:ping，实际是：{e}");
}

// ---------------- 发送和送达 ----------------

// mod-payloads / 发送和送达 / 下一刻送达，在玩家每刻事件之前
#[test]
fn delivered_next_tick_before_player_tick() {
    reset();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&PING_MOD], rules.path()).expect("建得起来");
    g.tick(1);
    assert_eq!(take_log(), vec![Rec::Tick], "没发消息的一刻只应有玩家每刻事件");
    ping().send_to_server(7);
    assert_eq!(take_log(), vec![], "发出时不应当场交给处理器");
    g.tick(1);
    assert_eq!(take_log(), vec![Rec::Ping(7), Rec::Tick], "下一刻应先收到消息（内容 7），再是玩家每刻事件");
    g.tick(1);
    assert_eq!(take_log(), vec![Rec::Tick], "再推进 1 刻，消息不应再收到");
}

// mod-payloads / 发送和送达 / 按发出的先后
#[test]
fn delivered_in_send_order() {
    reset();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&PING_MOD], rules.path()).expect("建得起来");
    g.tick(1);
    take_log();
    let p = ping();
    p.send_to_server(1);
    p.send_to_server(2);
    p.send_to_server(3);
    g.tick(1);
    let got: Vec<i32> = take_log().into_iter().filter_map(|r| if let Rec::Ping(v) = r { Some(v) } else { None }).collect();
    assert_eq!(got, vec![1, 2, 3], "处理器应依次收到 1、2、3，各一次");
}

// mod-payloads / 发送和送达 / 处理器读得到玩家并能交命令
#[test]
fn handler_sees_player_and_issues_cmd() {
    reset();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&GIVE_MOD], rules.path()).expect("建得起来");
    g.held = Some(stack("apple", 1));
    g.tick(1);
    take_log();
    g.take_cmds();
    give().send_to_server(0);
    g.tick(1);
    assert_eq!(take_log(), vec![Rec::Held(Some("apple"))], "处理器应收到 1 次，记下的玩家主手物品应是苹果");
    // modtest::Game 没有物品栏：交给玩家的命令照 client 的路子以 Event::Cmd 留在 lv.events 里，由持有物品栏的一方执行
    let cmds = g.take_cmds();
    let gives: Vec<(&str, i32)> = cmds.iter().filter_map(|c| if let Cmd::InventoryAdd { item, count, .. } = c { Some((item.name(), *count)) } else { None }).collect();
    assert_eq!(gives, vec![("cobblestone", 1)], "应正好交给玩家 1 个圆石，实际命令：{cmds:?}");
    assert!(!g.lv.events.iter().any(|e| matches!(e, Event::Cmd(_))), "命令取走后 lv.events 里不应再有命令");
}
