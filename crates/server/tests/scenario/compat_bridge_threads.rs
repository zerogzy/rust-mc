//! 场景测试：模组交给服务端的任务在两刻之间办（openspec 变更 bridge-threading，`specs/compat-bridge-threads/spec.md`）。
//!
//! 这里测的是两种真的主循环：等下一刻时叫得醒、停着也办。排任务的是一个 Rust 写的队列，和兼容桥一样走 `Hooks::tasks`，不启动 JVM；
//! 桥自己的队列（先后、来不及时往后放、停了以后）在 `crates/jvmbridge/tests/scenario_compat_bridge_threads.rs`。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufReader, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use protocol::GameProfile;
use server::console::Console;
use server::integrated::{Opening, Started};
use server::world::session::{Create, Place};
use server::{DedicatedServer, IntegratedServer, Tuning, WorldSetup};
use sim::hooks::{Env, Hooks, LevelUnload, ModDef, Prio, Registrar, TaskCx, Tasks, build};
use sim::player::GameMode;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------- 队列

type Job = Box<dyn FnOnce(&mut TaskCx) + Send>;

#[derive(Default)]
struct Queue {
    jobs: Mutex<VecDeque<Job>>,
    wake: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// 每刻末尾和每件任务各在哪条线程上。
    ticked: Mutex<Vec<ThreadId>>,
    worked: Mutex<Vec<ThreadId>>,
    /// 关世界时先后发生了什么。
    happened: Mutex<Vec<&'static str>>,
    /// 每刻故意走多久，毫秒。
    slow: AtomicU32,
}

struct Handle(Arc<Queue>);

impl Tasks for Handle {
    fn pending(&self) -> bool {
        !self.0.jobs.lock().unwrap().is_empty()
    }
    /// 没有「超过 3 刻」那一条：过了时间就不办，看得出主循环给了多少时间。
    fn run_one(&self, cx: &mut TaskCx, deadline: Instant) -> bool {
        if Instant::now() >= deadline {
            return false;
        }
        let Some(job) = self.0.jobs.lock().unwrap().pop_front() else { return false };
        self.0.worked.lock().unwrap().push(std::thread::current().id());
        job(cx);
        true
    }
    fn waiting(&self) -> usize {
        self.0.jobs.lock().unwrap().len()
    }
    fn stopped(&self) {
        self.0.happened.lock().unwrap().push("stopped");
    }
    fn on_wake(&self, f: Box<dyn Fn() + Send + Sync>) {
        *self.0.wake.lock().unwrap() = Some(f);
    }
}

thread_local! {
    /// `init` 是函数指针，带不了东西：建总线的这条线程先放在这里。
    static NEW: RefCell<Option<Arc<Queue>>> = const { RefCell::new(None) };
}

fn init(r: &mut Registrar) {
    let q = NEW.take().expect("先放好队列");
    let ticks = q.clone();
    r.on_level_tick(move |_| {
        ticks.ticked.lock().unwrap().push(std::thread::current().id());
        std::thread::sleep(Duration::from_millis(ticks.slow.load(Ordering::Relaxed) as u64));
    });
    let closing = q.clone();
    r.on::<LevelUnload>(Prio::Normal, move |_, _| closing.happened.lock().unwrap().push("unload"));
    r.tasks(Handle(q));
}

static MOD: ModDef = ModDef { id: "rmc_test_tasks", deps: &[], init };

fn hooks() -> (Arc<Queue>, Arc<Hooks>) {
    let q = Arc::new(Queue::default());
    NEW.set(Some(q.clone()));
    (q, Arc::new(build(&[&MOD], &Env::default()).unwrap()))
}

impl Queue {
    /// 从这条线程交一件，最多等 `limit`；返回办它的时候世界走到第几刻。
    #[track_caller]
    fn submit(&self, limit: Duration) -> u64 {
        let (tell, told) = channel();
        self.jobs.lock().unwrap().push_back(Box::new(move |cx| _ = tell.send(cx.edits.lv.time)));
        if let Some(wake) = &*self.wake.lock().unwrap() {
            wake();
        }
        told.recv_timeout(limit).unwrap_or_else(|_| panic!("{limit:?} 之内没有办"))
    }

    /// 等世界刚走完一刻，返回走到第几刻。
    #[track_caller]
    fn next_tick(&self) -> u64 {
        let (end, old) = (Instant::now() + LONG, self.submit(LONG));
        loop {
            let now = self.submit(LONG);
            if now != old {
                return now;
            }
            assert!(Instant::now() < end, "世界不走了");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// 一刻走完 100 毫秒以后交一件：200 毫秒之内办了，世界还没走下一刻。刻速要先调成每秒 1 刻。
    #[track_caller]
    fn between_ticks(&self) {
        let before = self.next_tick();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(self.submit(Duration::from_millis(200)), before, "世界还没走下一刻");
    }
}

impl Queue {
    /// 走 100 刻，中间一直交任务：每刻和每件任务都在同一条线程上，不是这条。
    #[track_caller]
    fn one_thread(&self) {
        let end = Instant::now() + LONG;
        while self.ticked.lock().unwrap().len() < 100 {
            assert!(Instant::now() < end, "没有走完 100 刻");
            self.submit(LONG);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (ticked, worked) = (self.ticked.lock().unwrap(), self.worked.lock().unwrap());
        let server = ticked[0];
        assert_ne!(server, std::thread::current().id());
        assert!(ticked.iter().all(|t| *t == server), "走刻换过线程");
        assert!(!worked.is_empty() && worked.iter().all(|t| *t == server), "任务不在走刻的线程上");
    }
}

impl Queue {
    /// 每一刻都走 80 毫秒（该是 50）：交的任务最多等手上这一刻和下一刻走完。
    #[track_caller]
    fn always_late(&self) {
        self.next_tick();
        self.slow.store(80, Ordering::Relaxed);
        // 欠下的够多，下一刻的点总在过去
        let end = Instant::now() + LONG;
        let from = self.ticked.lock().unwrap().len();
        while self.ticked.lock().unwrap().len() < from + 5 {
            assert!(Instant::now() < end, "世界不走了");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..5 {
            let before = self.ticked.lock().unwrap().len();
            self.submit(LONG);
            let after = self.ticked.lock().unwrap().len();
            assert!(after <= before + 2, "过了 {} 刻才办", after - before);
        }
    }

    /// 排一件，办的时候记下 `what`；不等。
    fn note(&self, q: &Arc<Queue>, what: &'static str) {
        let q = q.clone();
        self.jobs.lock().unwrap().push_back(Box::new(move |_| q.happened.lock().unwrap().push(what)));
    }
}

// ---------------------------------------------------------------- 单人

/// 不读写存档的超平坦世界。
fn open(hooks: Arc<Hooks>) -> Started {
    let me = GameProfile::offline("Player");
    IntegratedServer::start(Opening {
        setup: WorldSetup { hooks, ..WorldSetup::plain() },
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
        me,
        client: Arc::default(),
        lan: None,
    })
    .unwrap_or_else(|e| panic!("开不了：{e}"))
}

// compat-bridge-threads / 服务端的任务队列 / 等下一刻时来的
#[test]
fn 单人等下一刻时来的() {
    let (q, hooks) = hooks();
    let s = open(hooks);
    s.server.with(|g, _| g.lv.tick.set_rate(1.0)).expect("服务端的线程还在");
    q.between_ticks();
}

// compat-bridge-threads / 在哪条线程上 / 服务端线程不换（单人）
#[test]
fn 单人服务端线程不换() {
    let (q, hooks) = hooks();
    let _s = open(hooks);
    q.one_thread();
}

// compat-bridge-threads / 服务端的任务队列 / 暂停着
#[test]
fn 暂停着() {
    let (q, hooks) = hooks();
    let s = open(hooks);
    q.next_tick();
    s.server.pause(true);
    // `with` 排在停下的后面，做完它就已经停了
    let stopped = s.server.with(|g, _| g.lv.time).expect("服务端的线程还在");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(q.submit(Duration::from_secs(1)), stopped, "停着，刻数不变");
}

// compat-bridge-threads / 来不及时任务往后放 / 一直忙（单人）
#[test]
fn 单人一直忙() {
    let (q, hooks) = hooks();
    let _s = open(hooks);
    q.always_late();
}

// compat-bridge-threads / 服务器停了以后交任务 / 关之前排着的
#[test]
fn 关之前排着的() {
    let (q, hooks) = hooks();
    let s = open(hooks);
    q.next_tick();
    // 一件办的时候又排一件：不会一直办下去
    fn again(q: &Arc<Queue>) -> Job {
        let q = q.clone();
        Box::new(move |_| {
            let next = again(&q);
            q.jobs.lock().unwrap().push_back(next);
        })
    }
    // 在服务端线程上一次排好，紧接着就停：不然平常的那一次先办掉了
    let own = q.clone();
    s.server.post(move |_, _| {
        std::thread::sleep(Duration::from_millis(200));
        own.note(&own, "one");
        let next = again(&own);
        own.jobs.lock().unwrap().push_back(next);
        own.note(&own, "two");
    });
    s.server.close();
    assert_eq!(*q.happened.lock().unwrap(), ["one", "two", "stopped", "unload"]);
    let worked = q.worked.lock().unwrap();
    let server = q.ticked.lock().unwrap()[0];
    assert!(worked.iter().all(|t| *t == server), "都在服务端线程上办");
}

// compat-bridge-threads / 服务器停了以后交任务 / 出错停下
#[test]
fn 出错停下() {
    let (q, hooks) = hooks();
    let s = open(hooks);
    q.next_tick();
    assert_eq!(s.server.with(|_, _| panic!("rmc-test-boom")), None::<()>, "前提：服务端出错了");
    s.server.close();
    assert_eq!(*q.happened.lock().unwrap(), ["stopped"], "算停了，没有存盘");
}

// ---------------------------------------------------------------- 专用服务器

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-bridge-threads-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建不了临时目录");
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

/// 控制台的输入：收到什么读到什么。
struct Input(Receiver<&'static str>);

impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Ok(text) = self.0.recv() else { return Ok(0) };
        buf[..text.len()].copy_from_slice(text.as_bytes());
        Ok(text.len())
    }
}

/// 丢掉时输入 `stop`：断言失败时服务器也停得下来。
struct StopOnDrop(std::sync::mpsc::Sender<&'static str>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send("stop\n");
    }
}

/// 开一个没有人也接着走的专用服务器，一边跑主循环一边做 `f`，做完输入 `stop`。
fn dedicated(rate: f32, f: impl FnOnce(&Queue)) {
    let dir = TempDir::new();
    // 没有人也接着走
    let text = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nlevel-type=minecraft:flat\nview-distance=2\npause-when-empty-seconds=-1\n";
    std::fs::write(dir.0.join("server.properties"), text).expect("写不了配置");
    let (q, hooks) = hooks();
    let (input, received) = channel();
    std::thread::scope(|s| {
        let stop = StopOnDrop(input);
        let path = &dir.0;
        let server = s.spawn(move || {
            let setup = WorldSetup { hooks, ..WorldSetup::plain() };
            let mut server = DedicatedServer::start(path, Tuning { log: false, ..Tuning::default() }, setup).unwrap_or_else(|e| panic!("服务器起不来：{e}"));
            server.game_mut().lv.tick.set_rate(rate);
            server.run(Some(Console::new(BufReader::new(Input(received)))))
        });
        f(&q);
        drop(stop);
        assert_eq!(server.join().expect("服务器线程出错了"), 0);
    });
}

// compat-bridge-threads / 服务端的任务队列 / 等下一刻时来的（专用服务器）
#[test]
fn 专用服务器等下一刻时来的() {
    dedicated(1.0, Queue::between_ticks);
}

// compat-bridge-threads / 在哪条线程上 / 服务端线程不换（专用服务器）
#[test]
fn 专用服务器服务端线程不换() {
    dedicated(20.0, Queue::one_thread);
}

// compat-bridge-threads / 来不及时任务往后放 / 一直忙（专用服务器）
#[test]
fn 专用服务器一直忙() {
    dedicated(20.0, Queue::always_late);
}
