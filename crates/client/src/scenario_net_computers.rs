//! 场景测试：联机时的 CC 电脑（openspec 变更 net-computers，`specs/net-computers/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 场景名」写。服务器和客户端用 `scenario_net_screens` 的：一个线程里真的专用服务器，
//! 接着真的 `Controller`，不开窗口。
//!
//! CC 电脑的 Lua 跑在另一个线程里，屏幕上的字用有期限的循环等（[`Guest::shows`]）。ROM 编在程序里，不读本机的 jar。

use std::time::{Duration, Instant};

use ::game::menu::cc::CcInput;
use ::game::menu::{HERE, UiAct};
use glam::IVec3;
use protocol::game::player::ServerboundUseItem;
use protocol::game::types::{Direction, InteractionHand};
use server::DedicatedServer;
use sim::item::Slot;
use sim::uses::Menu;

use crate::scenario_net_screens::{ALICE, AT, Guest, filled, person, place, st, start, two};
use crate::scenario_remote_world::{TempDir, nap};

impl Guest {
    /// 对着空中右键手上的东西，看着正前方。
    fn use_held(&mut self) {
        self.send(ServerboundUseItem { hand: InteractionHand::MainHand, sequence: 1, y_rot: 0.0, x_rot: 0.0 });
    }

    /// 之前发的都办过以后，他这边什么界面也没开过。
    #[track_caller]
    fn nothing_opened(&mut self, server: &mut DedicatedServer) {
        self.fence(server);
        assert!(self.pages.is_empty(), "{} 打开了 {:?}", self.name, self.pages);
        assert_eq!(self.c.replica.inventory.menu.id, 0, "{} 没有开着容器", self.name);
    }
}

// ---------------------------------------------------------------- CC 电脑

/// 屏幕上的每一行，去掉行尾的空格。
fn rows(o: &computer::Out) -> Vec<String> {
    o.term.text.chunks(o.term.w).map(|r| String::from_utf8_lossy(r).trim_end().to_string()).collect()
}

/// 电脑的文件放在测试自己的目录里（`rmc-test-` 开头），跟着目录一起删。要在第一次用电脑之前。
fn own_disk(server: &mut DedicatedServer, dir: &TempDir) {
    let lv = &mut server.game_mut().lv;
    assert!(lv.cc.is_none(), "前提：还没开过电脑");
    lv.cc_dir = Some(dir.0.join("computercraft"));
}

fn place_cc(server: &mut DedicatedServer) {
    let name = "system_computer[facing=north,state=off]";
    place(server, AT, name, filled(name, &[]));
}

/// 开着命令行，等着打字。
fn ready(o: &computer::Out) -> bool {
    o.on && rows(o).iter().any(|r| r.starts_with('>'))
}

fn says(o: &computer::Out, line: &str) -> bool {
    rows(o).iter().any(|r| r == line)
}

/// 服务端那台现在的样子。
#[track_caller]
fn host(server: &DedicatedServer, id: u32) -> computer::Out {
    server.game().lv.cc_out(id).unwrap_or_else(|| panic!("服务端没有 {id} 号电脑"))
}

impl Guest {
    /// 等到打开了电脑的界面，返回是几号。
    #[track_caller]
    fn until_cc(&mut self, server: &mut DedicatedServer, at: IVec3) -> u32 {
        self.wait(server, "打开电脑", |_, g| !g.pages.is_empty());
        match self.pages[..] {
            [Menu::Cc(p, id)] if p == at => id,
            _ => panic!("{} 打开的是 {:?}", self.name, self.pages),
        }
    }

    #[track_caller]
    fn open_cc(&mut self, server: &mut DedicatedServer) -> u32 {
        self.pages.clear();
        self.click(AT, Direction::North);
        self.until_cc(server, AT)
    }

    /// 自己手里的那块屏幕：服务端发来的，不是本机的主机。
    fn screen(&mut self, id: u32) -> Option<computer::Out> {
        self.c.remote_menus();
        assert!(self.c.game.lv.cc.is_none(), "客户端自己不开电脑");
        self.c.game.lv.cc_seen.get(&id).cloned()
    }

    /// 等自己的屏幕变成这样，最多 20 秒。
    #[track_caller]
    fn shows(&mut self, server: &mut DedicatedServer, id: u32, what: &str, ok: impl Fn(&computer::Out) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            server.tick();
            self.receive();
            let got = self.screen(id);
            if got.as_ref().is_some_and(&ok) {
                return;
            }
            let there = || server.game().lv.cc_out(id).map(|o| (o.on, rows(&o)));
            assert!(Instant::now() < end, "{} 的屏幕等不到：{what}\n他的：{:#?}\n服务端的：{:#?}", self.name, got.map(|o| (o.on, rows(&o))), there());
            nap();
        }
    }

    fn cc(&mut self, id: u32, input: CcInput) {
        self.ui(UiAct::Cc { id, input });
    }

    fn types(&mut self, id: u32, text: &str) {
        for c in text.bytes() {
            self.cc(id, CcInput::Char(c));
        }
    }

    /// GLFW 的回车。
    fn enter_key(&mut self, id: u32) {
        self.cc(id, CcInput::Key(257, false));
        self.cc(id, CcInput::KeyUp(257));
    }

    /// 等之前发的都办过了。不用 [`Guest::fence`]：换快捷栏会把口袋电脑换下去。
    #[track_caller]
    fn settle(&mut self, server: &mut DedicatedServer) {
        let name = self.name;
        let hidden = |s: &mut DedicatedServer| person(s, name, |g| g.inv.extra.hidden[0]);
        let was = hidden(server);
        self.forge(UiAct::Hidden(0));
        self.wait(server, "前面的都办过了", |s, _| hidden(s) != was);
    }
}

// net-computers / 打一行命令
#[test]
fn 打一行命令() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    own_disk(&mut server, &dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    place_cc(&mut server);
    let id = alice.open_cc(&mut server);
    alice.shows(&mut server, id, "开好机", ready);
    assert!(!says(&alice.screen(id).unwrap(), "directory"), "前提：还没有这一行");
    alice.types(id, "type rom");
    alice.enter_key(id);
    alice.shows(&mut server, id, "directory", |o| says(o, "directory"));
    assert!(says(&host(&server, id), "directory"), "服务端那台也是");
}

// net-computers / 两个人看着同一台
#[test]
fn 两个人看着同一台() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    own_disk(&mut server, &dir);
    let (mut alice, mut bob) = two(&mut server);
    place_cc(&mut server);
    let id = alice.open_cc(&mut server);
    assert_eq!(bob.open_cc(&mut server), id, "同一台");
    alice.shows(&mut server, id, "开好机", ready);
    bob.shows(&mut server, id, "开好机", ready);
    alice.types(id, "abc");
    alice.shows(&mut server, id, "自己敲的字", |o| says(o, "> abc"));
    bob.shows(&mut server, id, "甲敲的字", |o| says(o, "> abc"));
    // 乙也开着，他敲的也算
    bob.types(id, "de");
    alice.shows(&mut server, id, "乙敲的字", |o| says(o, "> abcde"));
}

// net-computers / 口袋电脑
#[test]
fn 口袋电脑() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    own_disk(&mut server, &dir);
    let mut alice = Guest::enter(&mut server, "Alice", ALICE);
    person(&mut server, "Alice", |g| g.inv.items[0] = st("system_pocket_computer", 1));
    alice.pages.clear();
    alice.use_held();
    let id = alice.until_cc(&mut server, HERE);
    alice.shows(&mut server, id, "开好机", ready);
    assert_eq!(alice.screen(id).unwrap().kind, computer::Kind::Pocket);
    alice.types(id, "type rom");
    alice.enter_key(id);
    alice.shows(&mut server, id, "directory", |o| says(o, "directory") && rows(o).iter().filter(|r| r.starts_with('>')).count() == 2);
    let last = rows(&host(&server, id));
    alice.ui(UiAct::ClosePage);
    alice.settle(&mut server);
    // 关掉以后就不是他开着的了
    alice.forge(UiAct::Cc { id, input: CcInput::Char(b'x') });
    alice.forge(UiAct::Cc { id, input: CcInput::Shutdown });
    alice.settle(&mut server);
    let mut ticks = 0;
    alice.wait(&mut server, "再走 60 刻", |_, _| {
        ticks += 1;
        ticks > 60
    });
    let there = host(&server, id);
    assert_eq!((there.on, rows(&there)), (true, last.clone()), "服务端那台还开着，没有再打上字");
    // 手上的模型照物品里的编号找屏幕
    let of = |s: Slot| s.and_then(|s| sim::tech::cc::item_state(&s).0);
    alice.wait(&mut server, "手上那台的编号到了", |_, g| {
        g.c.remote_menus();
        of(g.c.game.inv.items[0]) == Some(id)
    });
    let seen = alice.screen(id).expect("手上那台的屏幕还在");
    assert_eq!((seen.on, rows(&seen)), (true, last), "手上那台还是最后的样子");
    assert!(says(&seen, "directory"));
}

// net-computers / 不是他开着的
#[test]
fn 不是他开着的() {
    let dir = TempDir::thick("");
    let mut server = start(&dir);
    own_disk(&mut server, &dir);
    let (mut alice, mut bob) = two(&mut server);
    place_cc(&mut server);
    let id = alice.open_cc(&mut server);
    alice.shows(&mut server, id, "开好机", ready);
    bob.nothing_opened(&mut server);
    bob.forge(UiAct::Cc { id, input: CcInput::Shutdown });
    bob.fence(&mut server);
    // 电脑按先后办：甲后敲的都显示了，前面要是有关机也早办了
    alice.types(id, "type rom");
    alice.enter_key(id);
    alice.shows(&mut server, id, "directory", |o| says(o, "directory"));
    assert!(host(&server, id).on, "服务端那台还开着");
    assert!(alice.screen(id).unwrap().on, "甲看到的也开着");
    assert_eq!(bob.screen(id).map(|o| rows(&o)), None, "没打开的人收不到屏幕");
    // 开着的人自己关得掉
    alice.cc(id, CcInput::Shutdown);
    alice.shows(&mut server, id, "关机", |o| !o.on);
}
