//! 场景测试：mod-payloads 里要进出世界的（openspec 变更 mod-interaction-events，specs/mod-payloads/spec.md
//! 「发送和送达」，design.md D12）。其余场景（注册、送达的先后、和玩家每刻事件的先后、处理器交命令）不要进出世界，不在这里。
//!
//! 约定（照 `scenario_mod_events.rs` 的 `level_events`、`scenario_incontrol_rules.rs` 的 `reopen`）：
//! - 打开、关闭世界走 `session::open` / `session::close`，和游戏里进世界、回到标题画面、在世界里退出游戏同一条路
//!   （第 9 组在 `session::close` 里调 `Hooks::clear_payloads`）；
//! - 世界建在系统临时目录下的 `rmc-test-*`（`save::testkit::temp_root`），由 [`Rig`] 丢掉时（断言失败也算）
//!   等存档线程写完再删掉；
//! - "世界推进 1 刻"不驱动 `Controller::frame`（要声音、特效和已加载的列，现有测试都不驱动它），而是照
//!   `Controller::frame` 每刻里的先后，直接调送达消息的 `hooks::payload_tick`（第 9 组接进 `Controller` 每刻、
//!   玩家每刻事件之前），再调玩家每刻事件 `hooks::player_tick`，和现有测试走玩家每刻事件的做法一样；
//! - 事件总线用本测试自己的模组列表 `sim::hooks::build` 出来，两个世界共用同一个 `Arc<Hooks>`（游戏里模组只加载一次），
//!   消息句柄从模组的 `init` 里存进本线程的 thread_local，处理器把收到的内容记进本线程的记录，每个测试开头清空。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use modtest::RulesDir;
use sim::hooks::{Env, Hooks, ModDef, Payload, Registrar, build};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ---------------- 记录 ----------------

thread_local! {
    /// 模组 `init` 里注册 `ping` 拿到的句柄。
    static PING: RefCell<Option<Payload<i32>>> = const { RefCell::new(None) };
    /// 处理器按收到的先后记下的内容。
    static GOT: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

fn clear() {
    PING.with(|p| *p.borrow_mut() = None);
    GOT.with(|g| g.borrow_mut().clear());
}

fn got() -> Vec<i32> {
    GOT.with(|g| g.borrow().clone())
}

/// 模组 `init` 存下的 `ping` 句柄。
fn ping() -> Payload<i32> {
    PING.with(|p| p.borrow().clone()).expect("模组 init 里应已注册 ping 并存下句柄")
}

// ---------------- 测试模组 ----------------

/// 注册消息 `ping`（内容是一个整数），处理器把内容记下来。
fn register_ping(r: &mut Registrar) {
    let h = r.play_to_server::<i32>("ping", |v, _, _| GOT.with(|g| g.borrow_mut().push(v)));
    PING.with(|p| *p.borrow_mut() = Some(h));
}
const PING_MOD: ModDef = ModDef { id: "rmc_test_payload", deps: &[], init: register_ping };

// ---------------- 测试世界 ----------------

/// 第一个世界的目录名。
const WORLD_A: &str = "rmc-test-world-a";
/// 另一个世界的目录名。
const WORLD_B: &str = "rmc-test-world-b";

/// 打开世界用的设置：视距取小值，其余照游戏里没有命令行参数时的样子。
fn config<'a>(root: &'a Path, options: &'a Options, pools: &Arc<jobs::Pools>, hooks: &Arc<Hooks>) -> Config<'a> {
    Config { root, view: 2, lod_levels: 1, pools: pools.clone(), options, seed: 7, earth: None, preset: None, bench: false, eye: 0.0, start: None, time: None, hooks: hooks.clone() }
}

/// 一个临时存档根目录、这一局的事件总线（各个世界共用）和打开着的世界（可能没打开）。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    o: Option<Opened>,
    ents: crate::entities::World,
    hooks: Arc<Hooks>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
    _rules: RulesDir,
}

impl Rig {
    /// 用这组模组建事件总线（规则目录用临时的），建临时存档根目录 `rmc-test-<tag>-*`；任务池用最小配置。
    fn new(tag: &str, mods: &[&ModDef]) -> Self {
        let rules = RulesDir::new();
        let hooks = Arc::new(build(mods, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}")));
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        let pools = Arc::new(jobs::build_pools(&topo));
        Self { o: None, ents: crate::entities::World::new(), hooks, pools, options: Options::default(), root: temp_root(tag), _rules: rules }
    }

    /// 新建名叫 `name` 的世界并打开（超平坦、生存模式）。
    fn create(&mut self, name: &str) {
        assert!(self.o.is_none(), "已经有打开的世界");
        let l = save::open(&self.root, name).unwrap_or_else(|e| panic!("建存档失败：{e}"));
        assert!(l.world.is_none(), "前提：新世界 {name} 还没有 world.json");
        let new = NewWorld { name: name.into(), seed: 7, creative: false, earth: None, preset: None };
        self.ents = crate::entities::World::new();
        let cfg = config(&self.root, &self.options, &self.pools, &self.hooks);
        self.o = Some(session::open(&cfg, Some(l), Some(&new), name, &mut self.ents).expect("打开世界"));
    }

    /// 退出世界（`session::close`）：回到标题画面和在世界里退出游戏在 client 里都调它。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, &self.ents, Info { name: &o.name, seed: o.seed, earth: o.earth, time: o.time, bare: &o.bare });
    }

    /// 世界推进 1 刻：照 `Controller::frame` 每刻里的先后，先送达消息（`hooks::payload_tick`），再走玩家每刻事件。
    fn tick(&mut self, n: u64) {
        let o = self.o.as_mut().expect("世界没打开");
        let mut note = None;
        let mut w = crate::WorldEdit(&mut o.streamer, &o.lod);
        crate::hooks::payload_tick(&mut o.camera.game.player, &mut o.camera.game.inv, &mut w, &mut o.camera.game.lv, &mut note);
        crate::hooks::player_tick(n, &mut o.camera.game.player, &mut o.camera.game.inv, &mut w, &mut o.camera.game.lv, &mut note);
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

// ---------------- 发送和送达 ----------------

// mod-payloads / 发送和送达 / 不带进下一个世界
#[test]
fn 不带进下一个世界() {
    clear();
    let mut g = Rig::new("payload-next-world", &[&PING_MOD]);
    g.create(WORLD_A);
    ping().send_to_server(7);
    assert_eq!(got(), Vec::<i32>::new(), "前提：还没走刻，消息不应已送达");
    // 没有走刻就退出世界，再进入另一个世界并推进 1 刻
    g.close();
    g.create(WORLD_B);
    g.tick(1);
    assert_eq!(got(), Vec::<i32>::new(), "退出世界时没送达的消息应丢掉，进入另一个世界推进 1 刻后处理器应收到 0 次");
}

// 对照（规格没有单列场景）：同样发出一条，不退出、同一个世界推进 1 刻，处理器收到 1 次。
// 守住"退出世界才丢"：实现成永远不送达时，上面的场景也能过，这一条会失败。
#[test]
fn 不退出世界照常送达() {
    clear();
    let mut g = Rig::new("payload-same-world", &[&PING_MOD]);
    g.create(WORLD_A);
    ping().send_to_server(7);
    assert_eq!(got(), Vec::<i32>::new(), "前提：还没走刻，消息不应已送达");
    g.tick(1);
    assert_eq!(got(), vec![7], "不退出世界，推进 1 刻后处理器应收到 1 次，内容是 7");
}
