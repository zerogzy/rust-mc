//! 场景测试：compat-bridge-payloads（openspec 变更 bridge-payloads，specs/compat-bridge-payloads/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_payloads`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 测试模组的处理器收到什么、登记错时抛了什么、编解码的结果都写进日志，各行的写法见它的 `PayloadsMod.java`、`Codecs.java`。
//! 包由模组自己在左键、右键的监听里发。服务端的处理器由 `modtest::Game::tick` 送达；发往客户端的 `modtest` 不管，
//! 这里照单人客户端的做法从 `Hooks` 取走再交给处理器（[`at_client`]）。
//!
//! 消息表第一次读过以后就不能再登记，所以都在 [`shared`]（里面加载了配置）以后才读。

mod common;

use common::table::{AT, Table};
use common::*;
use glam::IVec3;
use jvmbridge::{Role, set_role};
use modtest::Game;
use sim::hooks::{Actor, PayloadFlow, PayloadTarget, PayloadType, PayloadValue, deliver_payload};
use sim::level::View;
use sim::place::UP;
use std::time::{Duration, Instant};
use world::blocks::reg;
use world::log::Capture;
use world::{AIR, BlockId, STONE};

const PAYLOADS: &str = "rmc_test_payloads";

// ---------------- 辅助 ----------------
//
// 测试世界 y < 64 是石头，玩家站在 (0.5, 64, 0.5)。

/// 点的方块，不碰到玩家。
const P: IVec3 = IVec3::new(5, 64, 5);

fn state(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有方块 {name}"))
}

/// 开一局，[`P`] 放着 `name`；别的测试没送完的包不带过来。
fn game_with(s: &Started, name: &str) -> Game {
    s.hooks.clear_payloads();
    let g = game(s);
    g.world.set(P, state(name));
    g
}

/// 走一刻，再像 client 那样执行这一刻里交出的命令。
fn step(g: &mut Game) {
    g.tick(1);
    let cmds = g.take_cmds();
    g.apply(cmds);
}

/// 服务端发的交给客户端的处理器。单人只有一个玩家，回的、发给点的人的都是他。
fn at_client(g: &Game) {
    for (kind, to, value) in g.hooks.take_payloads_to_client() {
        assert_eq!(to, PayloadTarget::Sender, "应发给正在处理的玩家");
        g.hooks.handle_client_payload(kind, &value);
    }
}

/// 照联机的做法：写成字节，对面再解出来。
fn over_the_wire(t: &PayloadType, value: &PayloadValue) -> PayloadValue {
    let bytes = (t.encode)(&**value).unwrap_or_else(|e| panic!("{} 写不出来：{e}", t.name));
    (t.decode)(&bytes).unwrap_or_else(|e| panic!("{} 解不开：{e}", t.name))
}

fn kind<'a>(g: &'a Game, name: &str) -> &'a PayloadType {
    g.hooks.payload_types().iter().find(|t| t.name.to_string() == name).unwrap_or_else(|| panic!("消息表里没有 {name}"))
}

/// 启动时说的话里以 `prefix` 开头的，去掉前缀。
fn at_start(s: &Started, prefix: &str) -> Vec<String> {
    said(&s.log).iter().filter_map(|l| l.strip_prefix(prefix)).map(str::to_string).collect()
}

/// 左键绿宝石块以后服务端、客户端的处理器应该说的。
const AT_SERVER: [&str; 4] = ["ping 300 你好，世界 5 65 5 SERVERBOUND", "placed Block{minecraft:stone}", "replying", "both server 8 SERVERBOUND"];
const AT_CLIENT: [&str; 2] = ["pong 301 CLIENTBOUND", "both client 9 CLIENTBOUND"];

// ---------------- 登记网络包 ----------------

// compat-bridge-payloads / 登记网络包 / 登记的都在表里
#[test]
fn registered_payloads_are_in_the_table() {
    let (s, _g) = shared(PAYLOADS);
    let row = |name: &str| {
        let all: Vec<_> = s.hooks.payload_types().iter().filter(|t| t.name.to_string() == name).collect();
        assert_eq!(all.len(), 1, "{name} 在表里应正好有一个");
        (all[0].flow, all[0].version.as_str(), all[0].optional)
    };
    assert_eq!(row("rmc_test_payloads:ping"), (PayloadFlow::ToServer, "1", false));
    assert_eq!(row("rmc_test_payloads:pong"), (PayloadFlow::ToClient, "2", true));
    assert_eq!(row("other_space:both"), (PayloadFlow::Both, "1", false));
    // 需求的说明：登记完以后触发 RegisterClientPayloadHandlersEvent
    assert_eq!(at_start(s, "stage "), ["common", "client"]);
}

// compat-bridge-payloads / 登记网络包 / 登记错的
#[test]
fn wrong_registrations_throw_and_leave_the_rest() {
    let (s, _g) = shared(PAYLOADS);
    // 异常的种类照 NeoForge 26.3 `NetworkRegistry.register`
    let want = ["minecraft UnsupportedOperationException", "blank UnsupportedOperationException", "again UnsupportedOperationException", "no-handler IllegalArgumentException"];
    assert_eq!(at_start(s, "bad "), want);
    // 前面登记的还在，后面登记的（boom、wire、main、echo）照常，登记错的一个也没有
    let names: Vec<String> = s.hooks.payload_types().iter().map(|t| t.name.to_string()).collect();
    let want = ["rmc_test_payloads:ping", "rmc_test_payloads:pong", "other_space:both", "rmc_test_payloads:boom", "rmc_test_payloads:wire", "rmc_test_payloads:main", "rmc_test_payloads:echo"];
    assert_eq!(names, want);
}

// ---------------- 收发 ----------------

// compat-bridge-payloads / 收发 / 发到服务端再回来（单人）
#[test]
fn ping_reaches_the_server_and_pong_comes_back() {
    let (s, _g) = shared(PAYLOADS);
    let mut g = game_with(s, "emerald_block");
    let up = P + IVec3::Y;
    assert_eq!(g.world.block(up), AIR, "前提：上面一格是空的");
    let log = Capture::start();
    assert!(!g.left_click(P).cancelled);
    assert_eq!(said(&log.lines()), [""; 0], "发出时不当场处理");
    step(&mut g);
    // 内容和发的一样；两种按发出的先后；enqueueWork 当场执行
    assert_eq!(said(&log.lines()), AT_SERVER);
    at_client(&g);
    step(&mut g);
    at_client(&g);
    assert_eq!(said(&log.lines()), [&AT_SERVER[..], &AT_CLIENT[..]].concat(), "回来的各一次");
    assert_eq!(g.world.block(up), STONE, "处理器放的石头");
}

// compat-bridge-payloads / 收发 / 发到服务端再回来（联机：两头都写成字节再解）
#[test]
fn ping_and_pong_survive_the_wire() {
    let (s, _g) = shared(PAYLOADS);
    let mut g = game_with(s, "emerald_block");
    let log = Capture::start();
    assert!(!g.left_click(P).cancelled);
    let sent = g.hooks.take_payloads_to_server();
    assert_eq!(sent.len(), 2, "ping 和 both");
    let mut cmds = Vec::new();
    for (kind, value) in sent {
        let value = over_the_wire(&s.hooks.payload_types()[kind], &value);
        let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
        cmds.extend(deliver_payload(&mut g.lv, &g.world, &who, kind, &value));
    }
    g.apply(cmds);
    assert_eq!(said(&log.lines()), AT_SERVER);
    assert_eq!(g.world.block(P + IVec3::Y), STONE);
    for (kind, _, value) in g.hooks.take_payloads_to_client() {
        g.hooks.handle_client_payload(kind, &over_the_wire(&s.hooks.payload_types()[kind], &value));
    }
    assert_eq!(said(&log.lines()), [&AT_SERVER[..], &AT_CLIENT[..]].concat());
}

// compat-bridge-payloads / 收发 / 处理事件时发给玩家
#[test]
fn an_event_handler_sends_to_the_player() {
    let (s, _g) = shared(PAYLOADS);
    let mut g = game_with(s, "gold_block");
    let log = Capture::start();
    assert!(!g.right_click(P, UP, P.as_dvec3() + glam::DVec3::new(0.5, 1.0, 0.5)).cancelled);
    at_client(&g);
    step(&mut g);
    at_client(&g);
    assert_eq!(said(&log.lines()), ["pong 7 CLIENTBOUND"], "收到一次");
}

// compat-bridge-payloads / 收发 / 处理器抛异常
//
// 要看日志的级别，`Capture` 不分，所以在子进程里跑、看它的 stderr。
#[test]
fn a_throwing_handler_is_logged_and_the_next_one_runs() {
    let stderr = in_child("a_throwing_handler_is_logged_and_the_next_one_runs", |dir| {
        copy_test_jar(&subdir(dir, "mods"), PAYLOADS);
        let s = start(dir);
        let mut g = game_with(&s, "iron_block");
        let log = Capture::start();
        assert!(!g.left_click(P).cancelled);
        // 不往外抛，游戏照常走
        step(&mut g);
        step(&mut g);
        assert_eq!(said(&log.lines()), ["boom 2"], "第二条照常处理");
        assert_eq!(count_lines(&log.lines(), &["rmc_test_payloads:boom"]), 1, "只有一条说到它：{:#?}", log.lines());
    });
    let Some(lines) = stderr else { return };
    let errors: Vec<&String> = lines.iter().filter(|l| l.starts_with("错误：") && l.contains("rmc_test_payloads:boom")).collect();
    assert_eq!(errors.len(), 1, "应有一条错误写着这种包的名字，子进程的 stderr：{lines:#?}");
}

// ---------------- 包的内容 ----------------

// ---------------- 网络线程 ----------------

/// 一刻多长。
const TICK: Duration = Duration::from_millis(50);

/// 等日志里说了 `what`，每等一小会做一次 `f`；10 秒还没有就失败。
fn wait_for(log: &Capture, what: &str, mut f: impl FnMut()) {
    let end = Instant::now() + Duration::from_secs(10);
    while !said(&log.lines()).iter().any(|l| l == what) {
        assert!(Instant::now() < end, "10 秒没有等到「{what}」：{:#?}", log.lines());
        f();
    }
}

// compat-bridge-payloads / 在哪条线程上处理 / 登记在网络线程上
#[test]
fn network_handlers_do_not_hold_the_world() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("stone");
    let mut ticks = 0;
    wait_for(&log, "wire end", || {
        let began = Instant::now();
        t.ticks(1);
        ticks += 1;
        std::thread::sleep(TICK.saturating_sub(began.elapsed()));
    });
    let got = said(&log.lines());
    let got: Vec<&str> = got.iter().map(|l| l.as_str()).collect();
    let wire = |n: u32| format!("wire {n} false SERVER Netty Local IO #0");
    assert_eq!(got, [&*wire(1), &*wire(2), &*wire(3), "wire end"]);
    assert!(ticks >= 8, "处理器睡着的 600 毫秒里世界只走了 {ticks} 刻");
}

// compat-bridge-payloads / 收发 / 网络线程上交任务
#[test]
fn work_from_the_network_runs_on_the_server_thread() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let above = AT + IVec3::Y;
    let log = Capture::start();
    t.ask("dirt");
    t.ticks(1);
    // 网络线程把三件事都交过来以后再办，办完再走一刻
    let queued = "wire 11 false SERVER Netty Local IO #0";
    wait_for(&log, queued, || std::thread::sleep(Duration::from_millis(1)));
    assert_eq!(t.block(above), AIR, "前提：任务还没办");
    wait_for(&log, "done", || _ = t.run(TICK));
    wait_for(&log, "main true", || _ = t.run(TICK));
    t.ticks(1);
    assert_eq!(t.block(above), STONE);
    let got = said(&log.lines());
    let place = |what: &str| got.iter().position(|l| l == what).unwrap_or_else(|| panic!("没说「{what}」：{got:#?}"));
    assert!(place("task true") < place("done") && place("done") < place("main true"), "任务、thenRun、转给主线程的包按交的先后：{got:#?}");
    assert_eq!(got.iter().filter(|l| *l == "done").count(), 1);
    // 任务抛的异常写进日志，带包的名字
    let end = Instant::now() + Duration::from_secs(10);
    while count_lines(&log.lines(), &["rmc_test_payloads:wire", "IllegalStateException", "late"]) == 0 {
        assert!(Instant::now() < end, "抛异常的任务没有写日志：{:#?}", log.lines());
        t.run(TICK);
    }
}

// compat-bridge-payloads / 收发 / 网络线程上交任务（发往客户端的）
#[test]
fn work_from_the_network_runs_on_the_client_thread() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("dirt");
    t.ticks(1);
    // 服务端的处理器在网络线程上回的两条
    let end = Instant::now() + Duration::from_secs(10);
    let mut replies = Vec::new();
    while replies.len() < 2 {
        assert!(Instant::now() < end, "10 秒没有等到回的两条：{:#?}", log.lines());
        std::thread::sleep(Duration::from_millis(1));
        replies.extend(s.hooks.take_payloads_to_client());
    }
    std::thread::scope(|scope| {
        scope.spawn(|| {
            set_role(Role::Client { beside: true });
            for (kind, _, value) in &replies {
                s.hooks.handle_client_payload(*kind, value);
            }
            wait_for(&log, "client task true", jvmbridge::run_client_tasks);
            wait_for(&log, "echo false Netty Local IO #0", || std::thread::sleep(Duration::from_millis(1)));
        });
    });
    assert!(said(&log.lines()).contains(&"wire client false CLIENT Netty Local IO #0".to_string()), "{:#?}", log.lines());
}

/// 等一毫秒。
fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

/// 网络线程上说的 "wire n …"。
fn wire(n: u32) -> String {
    format!("wire {n} false SERVER Netty Local IO #0")
}

// compat-bridge-payloads / 收发（正文照 NeoForge：世界关了，上一次的处理器交不进下一次的世界，排在后面的包不处理）
#[test]
fn work_from_a_closed_world_stays_out_of_the_next() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("sand");
    t.ticks(1);
    wait_for(&log, &wire(30), nap);
    drop(t);
    wait_for(&log, "gone", nap);
    let mut t = Table::new(s);
    wait_for(&log, "late RejectedExecutionException", nap);
    assert!(s.hooks.take_payloads_to_client().is_empty(), "上一次世界的回话不该发给下一次的人");
    t.run(TICK);
    // 排在 30 后面的 31 轮到过了：这一次的世界里发的都处理完了
    t.ask("dirt");
    t.ticks(1);
    wait_for(&log, &wire(11), nap);
    let got = said(&log.lines());
    assert!(!got.contains(&wire(31)), "上一次世界的包不该再处理：{got:#?}");
    assert!(!got.iter().any(|l| l == "不该执行"), "{got:#?}");
}

// 同上，客户端那边：断开以后才回的话不能进下一次的世界
#[test]
fn a_late_client_reply_stays_out_of_the_next_world() {
    let (s, _g) = shared(PAYLOADS);
    let t = Table::new(s);
    let log = Capture::start();
    let (kind, echo) = s.hooks.payload_types().iter().enumerate().find(|(_, t)| t.name.to_string() == "rmc_test_payloads:echo").expect("消息表里应有 echo");
    s.hooks.handle_client_payload(kind, &(echo.decode)(&[32]).expect("一个字节的变长整数"));
    // 处理器开始跑了再关：还排着的，关了就不处理了
    wait_for(&log, "echo false Netty Local IO #0", nap);
    drop(t);
    wait_for(&log, "left", nap);
    let mut t = Table::new(s);
    wait_for(&log, "replied", nap);
    // 排在它后面的都处理完了
    t.ask("dirt");
    t.ticks(1);
    wait_for(&log, &wire(11), nap);
    let got = said(&log.lines());
    assert!(!got.contains(&wire(7)), "上一次世界的回话不该进这一次：{got:#?}");
}

// compat-bridge-payloads / 收发（正文照 `Connection.channelRead0`：人走了，还排着的包不处理）
#[test]
fn packets_of_someone_who_left_are_dropped() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("stone");
    t.ticks(1);
    wait_for(&log, &wire(1), nap);
    s.hooks.riders().expect("桥登记过").left(sim::mob::PLAYER);
    // 走了的人 Java 那边下一次回调时才收掉
    t.ask("dirt");
    t.ticks(1);
    wait_for(&log, &wire(11), nap);
    let got = said(&log.lines());
    assert!(!got.contains(&wire(2)) && !got.contains(&wire(3)), "{got:#?}");
}

// compat-bridge-payloads / 收发（正文照 `ServerPayloadContext`：`player()` 现问；转交没登记过的包写日志，不抛异常）
#[test]
fn the_context_follows_the_player() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("gravel");
    t.ticks(1);
    wait_for(&log, "still here", nap);
    assert_eq!(count_lines(&log.lines(), &["rmc_test_payloads:nobody"]), 1, "{:#?}", log.lines());
    t.g.respawn();
    t.g.spawned = true;
    t.g.respawning = false;
    // 重生事件下一刻才触发，新的对象再下一次进模组的代码时换上；这个模组不听每刻的事件，点一下
    t.ticks(1);
    t.ask("cobblestone");
    wait_for(&log, "again true", nap);
}

// 网络线程上的处理器、它交的任务，都算在自己的模组头上（tasks.md 5.5）
#[test]
fn work_from_the_network_belongs_to_its_mod() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("oak_planks");
    t.ticks(1);
    wait_for(&log, "listening", || _ = t.run(TICK));
    for (what, priority) in [("处理器", "（LOWEST）"), ("任务", "（HIGHEST）")] {
        assert_eq!(count_lines(&log.lines(), &["模组 rmc_test_payloads 在启动以后才监听", priority]), 1, "{what}：{:#?}", log.lines());
    }
}

// compat-bridge-payloads / 登记网络包（正文照 NeoForge：登记的阶段过了再登记，抛异常）
#[test]
fn registering_after_the_phase_throws() {
    let (s, _g) = shared(PAYLOADS);
    let mut t = Table::new(s);
    let want = "too late UnsupportedOperationException true";
    assert_eq!(t.ask("glass"), [want, want]);
}

// compat-bridge-payloads / 包的内容 / 字节和原版一样
#[test]
fn bytes_are_the_same_as_vanilla() {
    let (s, _g) = shared(PAYLOADS);
    assert_eq!(at_start(s, "bytes "), ["VAR_INT AC 02", "STRING_UTF8 02 C3 A9", "BlockPos 00 00 00 40 00 00 30 02"]);
}

// compat-bridge-payloads / 包的内容 / 都读得回来
#[test]
fn everything_reads_back() {
    let (s, _g) = shared(PAYLOADS);
    assert_eq!(at_start(s, "differs "), [""; 0], "读出来的都应和写的相同");
    // 真的比过了哪些、各几个值
    #[rustfmt::skip]
    let want = [
        // 数、字
        ("BOOL", 2), ("BYTE", 3), ("ROTATION_BYTE", 3), ("SHORT", 3), ("UNSIGNED_SHORT", 3), ("INT", 3), ("VAR_INT", 6), ("OPTIONAL_VAR_INT", 3),
        ("LONG", 3), ("VAR_LONG", 5), ("FLOAT", 4), ("DOUBLE", 4), ("BYTE_ARRAY", 2), ("byteArray", 1), ("LONG_ARRAY", 2), ("BIT_SET", 2),
        ("fixedBitSet", 2), ("STRING_UTF8", 3), ("stringUtf8", 1), ("PLAYER_NAME", 1), ("CONTAINER_ID", 1), ("RGB_COLOR", 3), ("INSTANT", 2),
        // 一组的
        ("list", 2), ("list-max", 1), ("fixedSizeList", 1), ("collection", 2), ("map", 2), ("optional", 2), ("either", 2), ("lengthPrefixed", 2),
        // 游戏里的东西
        ("BlockPos", 3), ("ChunkPos", 2), ("Vec3", 1), ("Identifier", 2), ("ResourceKey", 1), ("Direction", 6), ("InteractionHand", 2),
        ("DyeColor", 16), ("UUID", 2), ("registry", 2), ("ItemStack", 2), ("ItemStack-optional", 2),
        // FriendlyByteBuf 自己的方法
        ("writeUtf", 1), ("writeEnum", 6), ("writeEnumSet", 2), ("writeVarIntArray", 2), ("writeOptional", 2), ("writeNullable", 2),
        ("writeUUID", 1), ("writeIdentifier", 1),
    ];
    assert_eq!(at_start(s, "back "), want.map(|(name, n)| format!("{name} {n} ok")));
    assert_eq!(at_start(s, "sword "), ["5"], "前提：比过的剑是磨损过的");
}

// compat-bridge-payloads / 包的内容 / 解不开
#[test]
fn broken_bytes_are_errors_and_never_handled() {
    let (s, _g) = shared(PAYLOADS);
    let mut g = game_with(s, "emerald_block");
    let log = Capture::start();
    assert!(!g.left_click(P).cancelled);
    let ping = kind(&g, "rmc_test_payloads:ping");
    let (i, value) = g.hooks.take_payloads_to_server().into_iter().next().expect("发了 ping");
    assert_eq!(g.hooks.payload_types()[i].name, ping.name, "前提：先发的是 ping");
    let whole = (ping.encode)(&*value).expect("写得出来");
    assert!((ping.decode)(&whole).is_ok(), "前提：完整的解得开");

    assert!((ping.decode)(&whole[..whole.len() / 2]).is_err(), "少了一半的应是错误");
    let mut longer = whole.clone();
    longer.push(0);
    assert!((ping.decode)(&longer).is_err(), "后面多一个字节的应是错误");
    step(&mut g);
    at_client(&g);
    assert_eq!(said(&log.lines()), [""; 0], "处理器没有被调");
}
