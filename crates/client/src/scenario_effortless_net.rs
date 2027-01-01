//! 场景测试：连着别的服务器时的轻松建造（openspec 变更 effortless-net，搬成模组以后见 `mods/effortless`，`specs/effortless/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。测试台是 [`crate::scenario_remote_world`] 的，两端各建一份装着这个模组的
//! 事件总线，像两台机器各装一份。

use std::cell::RefCell;
use std::sync::Arc;

use ::effortless::client::app::{Shared, register};
use ::effortless::client::shape::Mode;
use ::effortless::client::Snapshot;
use glam::DVec3;
use modapi::client::actions::ClientAction;
use modapi::client::event::ClientBus;
use net::Scheme;
use server::DedicatedServer;
use sim::hooks::command::Text;
use sim::hooks::{Env, Hooks, ModDef, build};
use sim::player::GameMode;

use crate::options::Act;
use crate::scenario_chunk_sync::id;
use crate::scenario_remote_world::{Remote, TempDir, person, there};

thread_local! {
    /// 建事件总线时登记拿到的，最后建的那一份。
    static MADE: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

const MOD: ModDef = ModDef { id: "effortless", deps: &[], init: |r| MADE.set(Some(register(r))) };

fn hooks() -> (Arc<Hooks>, Shared) {
    let rules = modtest::RulesDir::new();
    let hooks = build(&[&MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("轻松建造应通过启动检查：{e}"));
    (Arc::new(hooks), MADE.take().expect("init 登记过"))
}

fn start(dir: &TempDir) -> DedicatedServer {
    let mut server = dir.start_with(hooks().0);
    crate::scenario_remote_world::no_spawns(&mut server);
    server
}

/// 装着轻松建造的 Alice。
struct Builder {
    r: Remote,
    app: Shared,
}

impl Builder {
    /// 准备好的 Alice：服务器上这个模式，手里拿着 `n` 个石头，两边都看见了。
    fn enter(server: &mut DedicatedServer, home: &TempDir, scheme: Scheme, mode: GameMode, n: u8) -> Builder {
        let (hooks, app) = hooks();
        let mut r = Remote::enter_with(server, home, scheme, hooks);
        r.settle(server);
        server.execute_console(&format!("gamemode {} Alice", if mode == GameMode::Creative { "creative" } else { "survival" }));
        let stone = sim::item::Stack::named("stone", n);
        person(server, |g| (g.inv.items, g.inv.selected) = ({ let mut i = [const { None }; 36]; i[0] = stone.clone(); i }, 0));
        r.wait(server, "模式和石头都到了", |_, r| r.c.game.player.mode == mode && r.c.game.inv.items[0] == stone && r.c.game.inv.selected == 0);
        {
            // 直线，只沿着地面（不然会照视线选成竖着的）
            let mut a = app.lock();
            let i = Mode::Line.index();
            if a.cfg.features.len() <= i {
                a.cfg.features.resize(i + 1, Default::default());
            }
            a.cfg.features[i].line_direction = 1;
            a.eff.set_mode(Mode::Line);
        }
        Builder { r, app }
    }

    /// 看着 `x_rot` 那么低的地方按一下 `act`，走几刻让它点完、发出去。
    fn click(&mut self, server: &mut DedicatedServer, act: Act, x_rot: f32) {
        self.click_at(server, act, [0.0, x_rot]);
    }

    fn click_at(&mut self, server: &mut DedicatedServer, act: Act, turn: [f32; 2]) {
        [self.r.c.game.player.y_rot, self.r.c.game.player.x_rot] = turn;
        self.r.frame(server);
        self.r.c.act(act, true);
        self.r.c.act(act, false);
        (0..3).for_each(|_| self.r.frame(server));
    }

    /// 聊天栏里要出的那几行的语言键。
    fn chat(&mut self) -> Vec<String> {
        fn keys(t: Text, out: &mut Vec<String>) {
            match t {
                Text::Translatable { key, .. } | Text::TranslatableWith { key, .. } => out.push(key.into_owned()),
                Text::Joined(l) => l.into_iter().for_each(|t| keys(t, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for a in ClientBus::of(&self.r.c.game.lv.hooks).take_actions() {
            if let ClientAction::Chat(t) = a {
                keys(t, &mut out);
            }
        }
        out
    }

    /// 撤销或重做一次，等服务器说结果。
    #[track_caller]
    fn history(&mut self, server: &mut DedicatedServer, redo: bool) -> Vec<String> {
        self.app.lock().revert(redo);
        let end = std::time::Instant::now() + crate::scenario_remote_world::LONG;
        loop {
            self.r.frame(server);
            let said = self.chat();
            if !said.is_empty() {
                return said;
            }
            assert!(std::time::Instant::now() < end, "服务器一直没说结果");
            crate::scenario_remote_world::nap();
        }
    }
}

/// 服务器上脚下附近的石头。
fn stones(server: &DedicatedServer, around: DVec3) -> Vec<[i32; 3]> {
    let c = around.floor().as_ivec3();
    let all = (-3..=3).flat_map(|x| (0..3).flat_map(move |y| (-12..=12).map(move |z| [c.x + x, c.y + y, c.z + z])));
    all.filter(|p| server.block(p[0], p[1], p[2]) == Some(id("stone"))).collect()
}

fn 联机放一排(scheme: Scheme) {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = start(&dir);
    let mut alice = Builder::enter(&mut server, &home, scheme, GameMode::Survival, 20);
    let at = there(&mut server);
    assert!(stones(&server, at).is_empty(), "前提：周围没有石头");

    alice.click(&mut server, Act::Use, 45.0);
    assert!(alice.app.lock().eff.building(), "前提：点了第一下");
    assert!(stones(&server, at).is_empty(), "点第一下不放");
    // 往侧面看着拉开，沿 x 放一排
    alice.click_at(&mut server, Act::Use, [60.0, 20.0]);
    alice.r.wait(&mut server, "服务器放好了", |s, _| !stones(s, at).is_empty());
    let row = stones(&server, at);
    assert!(row.len() >= 3 && row.iter().all(|p| p[1..] == row[0][1..]), "应是一排：{row:?}");
    let left = 20 - row.len() as u8;
    assert_eq!(person(&mut server, |g| g.inv.items[0].clone().map(|s| s.count)), Some(Some(left)), "放几个用几个");
    alice.r.wait(&mut server, "客户端看见了，手里也少了", |_, r| {
        row.iter().all(|&p| r.block(p) == Some(id("stone"))) && r.c.game.inv.items[0].clone().map(|s| s.count) == Some(left)
    });
}

// effortless / 联机时走消息 / 联机放一排
#[test]
fn 联机放一排_quic() {
    联机放一排(Scheme::Quic);
}

// effortless / 联机时走消息 / 联机放一排
#[test]
fn 联机放一排_ws() {
    联机放一排(Scheme::Ws);
}

// effortless / 联机时走消息 / 联机撤销和重做
#[test]
fn 联机撤销和重做() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = start(&dir);
    let mut alice = Builder::enter(&mut server, &home, Scheme::Quic, GameMode::Creative, 1);
    let at = there(&mut server);
    alice.click(&mut server, Act::Use, 45.0);
    alice.click(&mut server, Act::Use, 20.0);
    alice.r.wait(&mut server, "放好了", |s, _| !stones(s, at).is_empty());
    let row = stones(&server, at);
    alice.chat();

    let said = alice.history(&mut server, false);
    assert!(said.iter().any(|k| k == "effortless.message.history.server.undo"), "{said:?}");
    assert!(stones(&server, at).is_empty(), "撤掉了");
    let said = alice.history(&mut server, false);
    assert!(said.iter().any(|k| k == "effortless.history.nothing_to_undo"), "{said:?}");
    let said = alice.history(&mut server, true);
    assert!(said.iter().any(|k| k == "effortless.message.history.server.redo"), "{said:?}");
    assert_eq!(stones(&server, at), row, "又放回来了");
}

// effortless / 联机时走消息 / 联机复制和粘贴
#[test]
fn 联机复制和粘贴() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = start(&dir);
    let mut alice = Builder::enter(&mut server, &home, Scheme::Quic, GameMode::Creative, 1);
    let at = there(&mut server);
    let stairs = world::blocks::reg().parse("oak_stairs[facing=west]").expect("应有朝西的楼梯");
    {
        let mut a = alice.app.lock();
        a.eff.set_clip(true);
        a.eff.snapshot = Snapshot::new(String::new(), 0, vec![(glam::IVec3::ZERO, id("stone")), (glam::IVec3::Y, stairs), (glam::IVec3::X * 2, id("gold_block"))]);
    }
    alice.click(&mut server, Act::Use, 45.0);
    alice.r.wait(&mut server, "贴上了", |s, _| stones(s, at).len() == 1);
    let p = stones(&server, at)[0];
    assert_eq!((server.block(p[0], p[1] + 1, p[2]), server.block(p[0] + 2, p[1], p[2])), (Some(stairs), Some(id("gold_block"))));

    // 复制在自己这边做：看着刚贴的那一块点两下，剪贴板里有它；服务器的历史里还是只有粘贴那一次
    alice.r.wait(&mut server, "自己也看见了", |_, r| r.block(p) == Some(id("stone")));
    alice.app.lock().eff.snapshot = Snapshot::default();
    alice.click(&mut server, Act::Attack, 45.0);
    alice.click(&mut server, Act::Attack, 45.0);
    assert!(!alice.app.lock().eff.snapshot.is_empty(), "复制到了");
    alice.app.lock().revert(false);
    alice.r.wait(&mut server, "撤掉的是粘贴", |s, _| stones(s, at).is_empty());
}

// effortless / 联机时走消息 / 转身就放
#[test]
fn 轻松建造转身就放() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = start(&dir);
    let mut alice = Builder::enter(&mut server, &home, Scheme::Quic, GameMode::Creative, 1);
    let stairs = sim::item::Stack::named("oak_stairs", 1);
    person(&mut server, |g| g.inv.items[0] = stairs.clone());
    alice.r.wait(&mut server, "手里换成楼梯", |_, r| r.c.game.inv.items[0] == stairs);
    alice.app.lock().eff.set_mode(Mode::Single);
    let c = &mut alice.r.c;
    (c.game.player.y_rot, c.game.player.x_rot) = (90.0, 45.0);
    c.act(Act::Use, true);
    c.act(Act::Use, false);
    assert_eq!(person(&mut server, |g| g.player.y_rot), Some(0.0), "前提：服务器还不知道转身了");
    let west = world::blocks::reg().parse("oak_stairs[facing=west]");
    let at = there(&mut server).floor().as_ivec3();
    alice.r.wait(&mut server, "放出来的朝西", |s, _| (-4..0).any(|x| s.block(at.x + x, at.y, at.z) == west));
}
