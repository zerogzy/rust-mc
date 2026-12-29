//! 场景测试：compat-bridge-threads（openspec 变更 bridge-threading，specs/compat-bridge-threads/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_threads`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 世界是真的 `game::Game`，走刻是没有宿主的 `Game::tick_all`（和专用服务器一样）。测试模组在右键原版方块的监听里做事，
//! 说的话的写法见它的 `ThreadsMod.java`。

mod common;

use common::{Started, said, shared};
use game::access::{EditWorld, Sight};
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use jvmbridge::{Role, set_role};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::hooks::{LevelLoad, LevelUnload};
use sim::player::GameMode;
use std::collections::HashMap;
use world::log::Capture;
use world::{AIR, BlockId, STONE};

const MOD: &str = "rmc_test_threads";
const AT: IVec3 = IVec3::new(2, 64, 2);

// ---------------- 世界 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 一局游戏，只有甲。建的时候触发世界打开，丢掉时触发世界关闭。
struct Table {
    g: Game,
    w: Flat,
}

impl Table {
    fn new(s: &Started) -> Self {
        s.hooks.clear_payloads();
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.lv.set_hooks(s.hooks.clone());
        g.mobs.set_hooks(s.hooks.clone());
        g.player.on_ground = true;
        g.spawned = true;
        g.inv = Default::default();
        g.set_me(Me::new("甲", 1));
        let w = Flat::default();
        g.lv.fire_world::<LevelLoad>(&Sight(&w), |level| LevelLoad { level });
        Self { g, w }
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        }
    }

    /// 在 [`AT`] 放 `block`，空手右键它一次，返回模组说的话。
    fn ask(&mut self, block: &str) -> Vec<String> {
        let id = world::id_of(block).unwrap_or_else(|| panic!("应有 {block}"));
        self.w.apply(&[(AT.to_array(), id)]);
        let log = Capture::start();
        let hit = BlockHit { pos: AT, normal: IVec3::Y, point: AT.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        said(&log.lines())
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.g.lv.fire_world::<LevelUnload>(&Sight(&self.w), |level| LevelUnload { level });
        }
    }
}

/// 在一条说明了是客户端的线程上，把发往客户端的 `ask` 交给模组的处理器，返回它说的话。
fn ask_client(s: &'static Started) -> Vec<String> {
    std::thread::spawn(move || {
        set_role(Role::Client { beside: true });
        let (kind, t) = s.hooks.payload_types().iter().enumerate().find(|(_, t)| t.name.to_string() == "rmc_test_threads:ask").expect("模组登记过 ask");
        let value = (t.decode)(&[1]).expect("一个字节的变长整数");
        let log = Capture::start();
        s.hooks.handle_client_payload(kind, &value);
        said(&log.lines())
    })
    .join()
    .expect("客户端线程不该出错")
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

// compat-bridge-threads / 在哪条线程上 / 服务端线程不换（走刻的那一半；真的两种主循环在 scenario_compat_bridge_threads_server.rs）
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
