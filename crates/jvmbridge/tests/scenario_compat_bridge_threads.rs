//! 场景测试：compat-bridge-threads（openspec 变更 bridge-threading，specs/compat-bridge-threads/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_threads`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 世界是真的 `game::Game`，走刻是没有宿主的 `Game::tick_all`（和专用服务器一样）。测试模组在右键原版方块的监听里做事，
//! 说的话的写法见它的 `ThreadsMod.java`。

mod common;

use common::table::{AT, Table};
use common::{Started, TURN, copy_test_jar, count_lines, in_child, options, said, shared, start_with, subdir};
use game::access::{EditWorld, edit};
use game::step::Budget;
use game::{Action, PlayerAct};
use glam::{DVec3, IVec3};
use jvmbridge::{Role, set_role};
use protocol::GameProfile;
use server::integrated::Opening;
use server::world::session::{Create, Place};
use server::{IntegratedServer, WorldSetup};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::player::GameMode;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use world::log::Capture;
use world::{AIR, STONE};

const MOD: &str = "rmc_test_threads";

/// 离下一刻还早。
const EARLY: Duration = Duration::from_secs(30);

/// 把发往客户端的 `ask` 交给模组的处理器，在客户端线程上调。`n` 是叫它做什么：0 见 `ThreadsMod.who`，别的见 `Locks.client`。
fn send(s: &Started, n: u8) {
    let (kind, t) = s.hooks.payload_types().iter().enumerate().find(|(_, t)| t.name.to_string() == "rmc_test_threads:ask").expect("模组登记过 ask");
    s.hooks.handle_client_payload(kind, &(t.decode)(&[n]).expect("一个字节的变长整数"));
}

/// 开一条说明了是客户端的线程。
fn client<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> std::thread::JoinHandle<R> {
    std::thread::spawn(move || {
        set_role(Role::Client { beside: true });
        f()
    })
}

/// 在客户端线程上叫模组的处理器答一遍，返回它说的话。
fn ask_client(s: &'static Started) -> Vec<String> {
    client(move || {
        let log = Capture::start();
        send(s, 0);
        said(&log.lines())
    })
    .join()
    .expect("客户端线程不该出错")
}

/// 等到日志里有人说了 `what`。
fn wait_said(log: &Capture, what: &str) {
    let end = Instant::now() + EARLY;
    while !said(&log.lines()).iter().any(|l| l == what) {
        assert!(Instant::now() < end, "30 秒还没说 {what}：{:#?}", log.lines());
        std::thread::sleep(Duration::from_millis(1));
    }
}

// ---------------- 在哪条线程上 ----------------

// compat-bridge-threads / 在哪条线程上 / 三种线程各问一遍
#[test]
fn each_thread_knows_what_it_is() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let off = "render=false assert=IllegalStateException";
    assert_eq!(
        t.ask("gold_block"),
        [format!("who server server=true running=true client=false {off} SERVER Server thread"), format!("who own server=false running=false client=false {off} SERVER rmc-test-own")],
    );
    assert_eq!(ask_client(s), ["who client server=false running=false client=true render=true assert=ok CLIENT Render thread"]);
    // 客户端问过以后服务端还是原来那条
    assert!(t.ask("gold_block")[0].starts_with("who server server=true running=true client=false"));
}

// compat-bridge-threads / 在哪条线程上 / 服务端线程不换（走刻的那一半；真的两种主循环在 crates/server/tests/scenario/compat_bridge_threads.rs）
#[test]
fn the_server_thread_stays_the_same() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ask("diamond_block");
    t.ticks(100);
    assert_eq!(t.ask("diamond_block"), ["ticks 100 late 51 threads 1 running=true"]);
}

// compat-bridge-events / 每刻和延后执行（客户端线程不在服务端的线程组里，也不发每刻的事件）
#[test]
fn a_client_never_ticks_the_server() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ask("diamond_block");
    for beside in [true, false] {
        std::thread::spawn(move || {
            set_role(Role::Client { beside });
            Table::new(s).ticks(5);
        })
        .join()
        .expect("客户端线程不该出错");
        t.ticks(3);
        assert_eq!(t.ask("diamond_block"), ["ticks 3 late 0 threads 1 running=true"], "beside={beside}");
    }
}

// 换身份以后重新附着：同一条线程先当服务端再当客户端
#[test]
fn a_thread_can_change_sides() {
    let (s, _g) = shared(MOD);
    std::thread::spawn(move || {
        assert!(Table::new(s).ask("gold_block")[0].starts_with("who server server=true"));
        set_role(Role::Client { beside: false });
        assert!(Table::new(s).ask("gold_block")[0].contains("server=false running=false client=true render=true assert=ok CLIENT Render thread"));
    })
    .join()
    .expect("不该出错");
}

// ---------------- 服务端的任务队列 ----------------

// compat-bridge-threads / 服务端的任务队列 / 当场和排队
#[test]
fn a_task_in_a_task_waits_its_turn() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    assert_eq!(t.ask("iron_block"), ["a", "a2", "after"]);
    assert_eq!(t.run(EARLY), ["b"], "这一刻以后、下一刻之前");
}

// compat-bridge-threads / 服务端的任务队列 / 别的线程交来的
#[test]
fn tasks_from_another_thread_run_in_order() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    assert_eq!(t.ask("emerald_block"), ["handed 0"], "交的时候一个也不执行");
    assert_eq!(t.run(EARLY), ["hundred 100 true"]);
    assert!(t.run(EARLY).is_empty(), "每个只执行一次");
}

// compat-bridge-threads / 服务端的任务队列 / 等下一刻时来的（排进来时叫醒；叫醒以后马上办的那一半用真的主循环测，在
// crates/server/tests/scenario/compat_bridge_threads.rs）
#[test]
fn a_queued_task_wakes_the_server() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let (wake, woken) = std::sync::mpsc::channel();
    s.hooks.tasks().expect("桥登记过").on_wake(Box::new(move || _ = wake.send(std::thread::current().id())));
    t.ask("granite");
    let from = woken.try_recv().expect("交的时候就叫");
    assert_ne!(from, std::thread::current().id(), "在交任务的线程上叫");
    assert!(woken.try_recv().is_err(), "一件叫一次");
    assert_eq!(t.run(EARLY), ["stone false true"]);
}

// compat-bridge-threads / 来不及时任务往后放 / 一直忙（留的那段时间；真的两种主循环在 crates/server/tests/scenario/compat_bridge_threads.rs）
#[test]
fn a_busy_server_still_gets_to_it() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ticks(10);
    assert!(t.ask("redstone_block").is_empty());
    // 下一刻的点早就过了
    let long_ago = Instant::now() - Duration::from_secs(1);
    let log = Capture::start();
    let until = t.g.tasks_until(long_ago);
    t.g.run_mod_tasks(&mut t.w, until);
    assert_eq!(said(&log.lines()), ["late 0"]);
}

// compat-bridge-threads / 来不及时任务往后放（正文：留的时间用完以后，不到 3 刻的留着，超过 3 刻的办）
#[test]
fn without_time_a_task_waits_three_ticks() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ticks(10);
    assert!(t.ask("redstone_block").is_empty());
    for after in 0..4 {
        assert!(t.run(Duration::ZERO).is_empty(), "过了 {after} 刻，没有时间，还能等");
        t.ticks(1);
    }
    assert_eq!(t.run(Duration::ZERO), ["late 4"]);
}

// compat-bridge-threads / 来不及时任务往后放 / 冲刺着
#[test]
fn a_sprinting_server_waits_three_ticks() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ticks(10);
    assert!(t.ask("redstone_block").is_empty());
    t.g.lv.tick.request_sprint(100);
    let log = Capture::start();
    let (mut owed, budget) = (0.0, Budget::new(EARLY));
    let mut extra = 0;
    while said(&log.lines()).is_empty() {
        assert!(t.g.extra_tick(&mut t.w, &mut owed, &budget).is_some(), "补跑了 {extra} 刻，还没有办");
        extra += 1;
    }
    // 第 14 刻走完、第 15 刻之前办；补跑的第 5 刻开头就是那时候
    assert_eq!((said(&log.lines()), extra), (vec!["late 4".to_string()], 5));
}

// compat-bridge-threads / 服务端的任务队列（正文：两刻之间执行；刻速高于 20 时补跑的刻之间也是）
#[test]
fn tasks_run_between_catch_up_ticks() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.g.lv.tick.set_rate(100.0);
    t.ticks(1);
    assert!(t.ask("redstone_block").is_empty());
    let log = Capture::start();
    assert!(t.g.extra_tick(&mut t.w, &mut 4.0, &Budget::new(EARLY)).is_some(), "前提：要补跑");
    assert_eq!(said(&log.lines()), ["late 0"], "补跑的这一刻之前就办了");
}

// compat-bridge-threads / 任务里读写世界（正文：任务抛的异常写进日志；用 submit 交、没有人看结果的也写）
#[test]
fn a_swallowed_failure_is_logged() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("sand");
    assert_eq!(t.run(EARLY), ["scheduled ok"]);
    assert_eq!(count_lines(&log.lines(), &["Error executing task on Server", "rmc-test-swallowed"]), 1, "{:#?}", log.lines());
}

// compat-bridge-threads / 客户端的任务队列（正文照 `Minecraft`：断开时丢掉还没办的）
#[test]
fn leaving_drops_the_clients_tasks() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    assert_eq!(t.ask("oak_planks"), ["handed"]);
    let ran = std::thread::spawn(|| {
        set_role(Role::Client { beside: true });
        let log = Capture::start();
        jvmbridge::drop_client_tasks();
        jvmbridge::run_client_tasks();
        said(&log.lines())
    });
    assert_eq!(ran.join().expect("客户端线程不该出错"), [""; 0]);
    // 以后交的照办
    assert_eq!(t.ask("oak_planks"), ["handed"]);
    let ran = std::thread::spawn(|| {
        set_role(Role::Client { beside: true });
        let log = Capture::start();
        jvmbridge::run_client_tasks();
        said(&log.lines()).len()
    });
    assert_eq!(ran.join().expect("客户端线程不该出错"), 3);
}

// compat-bridge-events / 每刻和延后执行（正文：监听照优先级轮到）
#[test]
fn tick_listeners_run_by_priority() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ticks(1);
    assert_eq!(t.ask("gravel"), ["order HIGHEST NORMAL LOWEST"]);
}

// 没有监听的每刻事件不进 JVM（tasks.md 5.3）：这个模组只听 ServerTickEvent.Post
#[test]
fn unheard_ticks_stay_out_of_java() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ticks(1);
    let before = jvmbridge::upcalls();
    t.ticks(10);
    assert_eq!(jvmbridge::upcalls() - before, 10, "每刻只进去一次");
}

// 事件里问的 `getGameTime` 和世界的一样：读档以后不是从 0 数的（compat-bridge-events / 每刻和延后执行）
#[test]
fn events_see_the_worlds_time() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.g.lv.time = 100_000;
    t.ticks(3);
    assert_eq!(t.g.lv.time, 100_003, "前提：走了 3 刻");
    assert_eq!(t.ask("glass"), ["time 100003"]);
}
// compat-bridge-threads / 服务器停了以后交任务 / 停了以后
#[test]
fn after_the_server_stops() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("diorite");
    assert!(said(&log.lines()).is_empty(), "世界还开着，应在等");
    drop(t);
    let end = Instant::now() + EARLY;
    while said(&log.lines()).is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(said(&log.lines()), ["stopped true RejectedExecutionException"]);
}

// compat-bridge-threads / 任务里读写世界 / 放一块石头
#[test]
fn a_task_writes_the_world() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    assert!(t.ask("granite").is_empty());
    let up = AT + IVec3::Y;
    assert_eq!(t.w.block(up.x, up.y, up.z), AIR, "前提：还没有放");
    assert_eq!(t.run(EARLY), ["stone false true"]);
    t.ticks(1);
    assert_eq!(t.w.block(up.x, up.y, up.z), STONE);
    assert!(t.g.player.vitals.effects.iter().any(|e| e.0 == sim::vitals::Effect::Speed), "记下的玩家加上了速度");
}

// compat-bridge-threads / 任务里读写世界 / 任务抛异常
#[test]
fn a_task_that_throws_does_not_stop_the_next() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("bricks");
    assert_eq!(t.run(EARLY), ["next"]);
    assert_eq!(count_lines(&log.lines(), &["Error executing task on Server", "rmc-test-boom"]), 1, "{:#?}", log.lines());
}

// 队列空着时不进 JVM（tasks.md 2.4）
#[test]
fn an_empty_queue_stays_out_of_java() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.run(EARLY);
    jvmbridge::run_client_tasks();
    let before = jvmbridge::upcalls();
    for _ in 0..100 {
        assert!(!t.g.run_mod_tasks(&mut t.w, Instant::now() + EARLY));
        jvmbridge::run_client_tasks();
    }
    assert_eq!(jvmbridge::upcalls(), before);
    // 办任务是数得到的
    t.ask("granite");
    let before = jvmbridge::upcalls();
    assert_eq!(t.run(EARLY), ["stone false true"]);
    assert!(jvmbridge::upcalls() > before);
}

// ---------------- 别的线程碰世界 ----------------

impl Table {
    /// 像主循环那样走：走一刻，两刻之间办任务，到模组说了一句以 `head` 开头的话为止。返回那句话和走了几刻。
    /// 一刻 50 毫秒，和真的一样。
    fn until(&mut self, log: &Capture, head: &str) -> (String, u32) {
        let end = Instant::now() + Duration::from_secs(60);
        for n in 1.. {
            let next = Instant::now() + Duration::from_millis(50);
            self.ticks(1);
            while Instant::now() < next {
                self.g.run_mod_tasks(&mut self.w, next);
                std::thread::yield_now();
            }
            if let Some(s) = said(&log.lines()).into_iter().find(|s| s.starts_with(head)) {
                return (s, n);
            }
            assert!(Instant::now() < end, "60 秒还没说 {head}：{:#?}", log.lines());
        }
        unreachable!()
    }
}

fn set(t: &mut Table, p: IVec3, block: &str) {
    let id = world::id_of(block).unwrap_or_else(|| panic!("应有 {block}"));
    t.w.apply(&[(p.to_array(), id)]);
}

// compat-bridge-threads / 别的线程读写世界 / 后台线程读方块
#[test]
fn a_background_thread_reads_a_block() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    set(&mut t, AT + IVec3::Y, "gold_block");
    let log = Capture::start();
    t.ask("rmc_test_threads:read");
    let (got, ticks) = t.until(&log, "read");
    assert_eq!(got, "read true");
    assert!(ticks <= 3, "用了 {ticks} 刻");
}

// compat-bridge-threads / 别的线程读写世界 / 后台线程问方块实体
#[test]
fn a_mod_thread_gets_no_block_entity() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    assert_eq!(t.ask("rmc_test_threads:shelf"), ["shelf own=null here=Shelf"]);
}

// compat-bridge-threads / 别的线程读写世界 / 边走刻边读写
#[test]
fn mod_threads_write_while_the_world_ticks() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("rmc_test_threads:churn");
    // 玩家在旁边挖：创造模式一下一格
    t.g.player.mode = GameMode::Creative;
    let dug: Vec<IVec3> = (0..3).map(|i| IVec3::new(i, 63, 1)).collect();
    for &pos in &dug {
        t.g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos, direction: IVec3::Y }, &mut t.w);
        t.g.act(Action::PlayerAction { action: PlayerAct::AbortDestroyBlock, pos, direction: IVec3::Y }, &mut t.w);
        t.ticks(6);
        t.run(Duration::from_millis(1));
    }
    assert_eq!(t.until(&log, "churn").0, "churn 1000 0 0");
    for column in [4, 8, 12, 16] {
        for up in 1..=10 {
            let p = AT + IVec3::new(column, up, 0);
            assert_eq!(t.w.block(p.x, p.y, p.z), AIR, "{p}");
        }
    }
    for p in dug {
        assert_eq!(t.w.block(p.x, p.y, p.z), AIR, "玩家挖的 {p}");
    }
}

// compat-bridge-threads / 别的线程大片地读 / 找矿
#[test]
fn a_mod_thread_scans_for_ore() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    // 每办 40 件走一刻，不看钟：照 50 毫秒一刻走的话，刻数量的是机器忙不忙，一格一等反而过得了（review.md 第 4 组）
    let (got, ticks, asked) = scan(&mut t, Some(40));
    println!("找矿等了 {asked} 次，走了 {ticks} 刻");
    assert_eq!(got, "ore 100");
    assert!(ticks >= 1, "前提：读到一半时走过刻");
    assert!(ticks <= 100, "用了 {ticks} 刻，等了 {asked} 次");
}

// compat-bridge-threads / 别的线程大片地读 / 一刻里不反复等
//
// 这些格子分在 5×5×4 = 100 个区段里；一条线程最多留 64 个，有几个要再拿一次。
#[test]
fn a_scan_within_one_tick_asks_once_per_section() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let (got, ticks, asked) = scan(&mut t, None);
    println!("一刻里找矿等了 {asked} 次");
    assert_eq!((got.as_str(), ticks), ("ore 100", 0));
    assert!((100..=200).contains(&asked), "等了 {asked} 次");
}

/// 散着放 100 块金块，叫模组自己的线程去数。它一次等一件，这里一件一件办，办满 `per_tick` 件走一刻，没有就一刻也不走。
/// 返回它说的话、走了几刻、办了几件。
fn scan(t: &mut Table, per_tick: Option<u64>) -> (String, u32, u64) {
    let from = AT + IVec3::new(16, 0, 16);
    let gold: HashSet<IVec3> = (0..100).map(|i| from + IVec3::new(i * 37 % 64, i * 23 % 64, (i * 11 + i / 64) % 64)).collect();
    assert_eq!(gold.len(), 100, "前提：100 格各不相同");
    for &p in &gold {
        set(t, p, "gold_block");
    }
    let log = Capture::start();
    t.ask("rmc_test_threads:ore");
    let end = Instant::now() + Duration::from_secs(60);
    let (mut ticks, mut asked, mut since) = (0, 0, 0);
    loop {
        // 有排着的时，问几件进一次 Java，办一件进一次
        let before = jvmbridge::upcalls();
        t.g.finish_mod_tasks(&mut t.w);
        let did = (jvmbridge::upcalls() - before).saturating_sub(1);
        asked += did;
        since += did;
        if per_tick.is_some_and(|n| since >= n) {
            t.ticks(1);
            ticks += 1;
            since = 0;
        }
        if did == 0 {
            if let Some(got) = said(&log.lines()).into_iter().find(|l| l.starts_with("ore")) {
                return (got, ticks, asked);
            }
            std::thread::yield_now();
        }
        assert!(Instant::now() < end, "60 秒还没数完：走了 {ticks} 刻，等了 {asked} 次");
    }
}

// compat-bridge-threads / 别的线程大片地读（没有单独的场景，需求里写着"读到的 SHALL 是这一刻或上一刻世界里的样子"）：
// 换了世界，刻数正好一样，同一条线程也不能还拿着上一个世界的区段
#[test]
fn a_new_world_drops_the_old_sections() {
    let (s, _g) = shared(MOD);
    for gold in [true, false] {
        let mut t = Table::new(s);
        if gold {
            set(&mut t, AT + IVec3::Y, "gold_block");
        }
        assert_eq!(keep(&mut t), [format!("keep {gold}")]);
    }
}

/// 每次都用同一条线程读 [`AT`] 上面那格是不是金块。一刻也不走，刻数不变。
fn keep(t: &mut Table) -> Vec<String> {
    let log = Capture::start();
    t.ask("rmc_test_threads:keep");
    let end = Instant::now() + Duration::from_secs(60);
    while said(&log.lines()).is_empty() {
        assert!(Instant::now() < end, "60 秒没有答");
        t.run(EARLY);
        std::thread::yield_now();
    }
    said(&log.lines())
}

// 同上：引擎改的过一刻看得到，模组在服务端线程上改的马上看得到
#[test]
fn a_held_section_goes_stale() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let up = AT + IVec3::Y;
    assert_eq!(keep(&mut t), ["keep false"]);
    set(&mut t, up, "gold_block");
    t.ticks(1);
    assert_eq!(keep(&mut t), ["keep true"], "过了一刻");
    // 花岗岩：任务里在上面放石头
    t.ask("granite");
    assert_eq!(t.run(EARLY), ["stone false true"]);
    assert_eq!(keep(&mut t), ["keep false"], "同一刻里模组改过");
}

// compat-bridge-threads / 别的线程读写世界（没有单独的场景）：等着的时候世界关了，不能一直等下去
#[test]
fn closing_the_world_releases_a_waiting_thread() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("rmc_test_threads:keep");
    let end = Instant::now() + Duration::from_secs(60);
    while !s.hooks.tasks().expect("桥登记过").pending() {
        assert!(Instant::now() < end, "60 秒没有交过来");
        std::thread::yield_now();
    }
    drop(t);
    while said(&log.lines()).is_empty() {
        assert!(Instant::now() < end, "世界关了，那条线程还在等");
        std::thread::yield_now();
    }
    assert_eq!(said(&log.lines()), ["keep 世界已经关了"]);
}

// compat-bridge-threads / 互相等住要说出来 / 回调里等后台线程
#[test]
fn waiting_for_each_other_is_reported() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    assert_eq!(t.ask("rmc_test_threads:stuck"), ["stuck TimeoutException"]);
    assert_eq!(count_lines(&log.lines(), &["等了 5 秒", "Worker-Main-", "rmctest.threads.Worlds"]), 1, "{:#?}", log.lines());
    assert_eq!(t.until(&log, "later").0, "later true", "世界接着走，后台线程也等到了");
}

// ---------------- 后台线程池 ----------------

// compat-bridge-threads / 后台线程池 / 名字和个数
#[test]
fn the_background_pools_look_like_vanilla() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    t.ask("rmc_test_threads:pool");
    assert_eq!(t.until(&log, "pool").0, "pool true []");
}

// compat-bridge-threads / 后台线程池 / 占满了
//
// 真的单人服务端，超平坦（原版地形要本机的官方 jar，CI 上没有）：新的列一样是引擎的后台线程编的。
// 单独一个进程：占住的线程不会放。
#[test]
fn a_full_pool_does_not_stop_the_world() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    in_child("a_full_pool_does_not_stop_the_world", |dir| {
        copy_test_jar(&subdir(dir, "mods"), MOD);
        let s = start_with(dir, &options());
        let open = Opening {
            setup: WorldSetup { hooks: s.hooks.clone(), ..WorldSetup::plain() },
            saves: None,
            dir_name: "World".into(),
            new: Create { name: "World".into(), seed: 42, mode: GameMode::Creative, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None },
            extra_packs: Vec::new(),
            debug: None,
            place: Place::Last,
            time: Some(6000.0),
            view: 2,
            sim_radius: 2,
            far: 0,
            me: GameProfile::offline("Player"),
            client: server::payloads::client_registry(&s.hooks, |_, _| {}).expect("模组消息登记得上"),
            lan: None,
        };
        let started = IntegratedServer::start(open).expect("世界开得了");
        // 脚下那格：玩家落了地、(x, z) 的列编好了才有。没落地就挪他，落地时又会放回出生点
        let floor =|far: Option<f64>| {
            let end = Instant::now() + Duration::from_secs(60);
            loop {
                let found = started.server.with(move |g, w| {
                    let p = far.map_or(g.player.pos, |x| DVec3::new(x, g.player.pos.y, g.player.pos.z));
                    let under = (p - DVec3::Y * 0.5).floor().as_ivec3();
                    (g.spawned && w.column_loaded(under.x, under.z)).then(|| (under, w.block(under.x, under.y, under.z)))
                });
                if let Some(found) = found.expect("服务端还在") {
                    return found;
                }
                assert!(Instant::now() < end, "60 秒没有编好");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let (under, _) = floor(None);
        let log = Capture::start();
        started.server.with(move |g, w| {
            let at = under + IVec3::new(1, 1, 0);
            let id = world::id_of("rmc_test_threads:fill").expect("模组的方块");
            edit(w, &mut g.lv, |e| e.set(at, id));
            let hit = BlockHit { pos: at, normal: IVec3::Y, point: at.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
            g.act(Action::UseItemOn { hit }, w);
        });
        assert_eq!(said(&log.lines()), ["full"], "前提：后台线程池占满了");

        let there = 5000.5;
        let before = started.server.with(move |g, w| {
            let loaded = w.column_loaded(5000, g.player.pos.z.floor() as i32);
            g.player.pos.x = there;
            loaded
        });
        assert_eq!(before, Some(false), "前提：那里还没有生成");
        let (at, block) = floor(Some(there));
        assert_ne!(block, AIR, "玩家脚下 {at} 有方块");
        started.server.close();
    });
}

// ---------------- 客户端的任务队列 ----------------

// compat-bridge-threads / 客户端的任务队列 / 服务端线程交给客户端
#[test]
fn the_server_hands_work_to_the_client() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    assert_eq!(t.ask("oak_planks"), ["handed"], "没有等");
    let ran = std::thread::spawn(|| {
        set_role(Role::Client { beside: true });
        let log = Capture::start();
        jvmbridge::run_client_tasks();
        said(&log.lines())
    });
    assert_eq!(ran.join().expect("客户端线程不该出错"), ["client 1 true", "client 2 true", "client 3 true"]);
}

// ---------------- 两条线程不互相挡 ----------------

/// 一边睡着时另一边做了 20 次，先后应该是这样。
fn slept(who: &str) -> Vec<String> {
    let mut v = vec![format!("{who} asleep")];
    v.extend(std::iter::repeat_n("quick".to_string(), 20));
    v.push(format!("{who} awake"));
    v
}

// compat-bridge-threads / 两条线程不互相挡 / 服务端回调很慢
#[test]
fn a_slow_server_callback_does_not_hold_up_the_client() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    let quick = client(move || {
        wait_said(&Capture::start(), "server asleep");
        for _ in 0..20 {
            send(s, 1);
        }
    });
    // 那边先开始听，再右键
    std::thread::sleep(Duration::from_millis(100));
    t.ask("pumpkin");
    quick.join().expect("客户端线程不该出错");
    assert_eq!(said(&log.lines()), slept("server"));
}

// compat-bridge-threads / 两条线程不互相挡（正文：反过来也一样）
#[test]
fn a_slow_client_callback_does_not_hold_up_the_server() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    let slow = client(move || send(s, 2));
    wait_said(&log, "client asleep");
    let before = jvmbridge::upcalls();
    t.ticks(20);
    assert!(jvmbridge::upcalls() >= before + 20, "前提：每刻进一次 Java");
    let lines = said(&log.lines());
    slow.join().expect("客户端线程不该出错");
    assert_eq!(lines, ["client asleep"], "20 刻走完时那边还没醒");
}

// compat-bridge-threads / 两条线程不互相挡 / 服务端等客户端
#[test]
fn the_server_can_wait_for_the_client() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    let frames = client(move || {
        let log = Capture::start();
        let end = Instant::now() + EARLY;
        while said(&log.lines()).is_empty() && Instant::now() < end {
            jvmbridge::run_client_tasks();
            std::thread::sleep(Duration::from_millis(1));
        }
        send(s, 1);
    });
    std::thread::sleep(Duration::from_millis(100));
    t.ask("melon");
    frames.join().expect("客户端线程不该出错");
    assert_eq!(said(&log.lines()), ["got client true", "quick"], "拿到结果以后客户端照常");
    let later = t.ask("glass");
    assert!(later.len() == 1 && later[0].starts_with("time "), "服务端照常：{later:?}");
}

// compat-bridge-threads / 别的线程读写世界（客户端线程读服务端的世界也交给服务端办，design.md D9）
#[test]
fn the_client_reads_the_servers_world() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    set(&mut t, AT + IVec3::Y, "gold_block");
    t.ask("terracotta");
    let log = Capture::start();
    let read = client(move || send(s, 4));
    assert_eq!(t.until(&log, "above").0, "above true");
    read.join().expect("客户端线程不该出错");
}

// 两条线程一起进出 20 秒（tasks.md 6.2）：各看各的玩家，谁也不等死，没有出错的日志
#[test]
fn both_sides_run_together_for_twenty_seconds() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    t.ask("terracotta");
    let log = Capture::start();
    let end = Instant::now() + Duration::from_secs(20);
    let other = client(move || {
        while Instant::now() < end {
            send(s, 3);
            jvmbridge::run_client_tasks();
        }
    });
    while Instant::now() < end {
        t.ask("hay_block");
        t.ask("oak_planks");
        t.ticks(1);
        t.run(Duration::from_millis(1));
    }
    other.join().expect("客户端线程不该出错");
    let lines = log.lines();
    let odd: Vec<_> = lines.iter().filter(|l| !l.contains("@@ handed") && !l.contains("@@ client ")).take(20).collect();
    assert!(odd.is_empty(), "{odd:#?}");
    assert_eq!(t.ask("terracotta"), ["steady true true"], "前提：两边各做了 100 次以上");
    client(jvmbridge::drop_client_tasks).join().expect("客户端线程不该出错");
}

// compat-bridge-threads / 客户端的任务队列 / 专用服务器上没有
#[test]
fn a_dedicated_server_has_no_minecraft() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    in_child("a_dedicated_server_has_no_minecraft", |dir| {
        copy_test_jar(&subdir(dir, "mods"), MOD);
        let s = start_with(dir, &jvmbridge::Options { dedicated: true, ..options() });
        assert_eq!(Table::new(&s).ask("andesite"), ["minecraft NoClassDefFoundError"]);
    });
}
