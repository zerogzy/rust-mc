//! 场景测试：世界选项页的多人游戏一节，服务器列表里局域网的世界（openspec 变更 open-to-lan，`specs/open-to-lan/spec.md`、
//! `specs/multiplayer-screens/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格场景之外的写「（补充）……」。
//!
//! 鼠标点的是界面上真的位置，字是一个键一个键打的；开放的是真的 `server::Lan`。只用回环地址，端口由系统分配，
//! 广播也只发到测试自己绑的回环端口。没有语言文件，译文就是键名（要看参数的几条自己塞译文）。

use super::scenario_multiplayer_screens::{LONG, TempDir, Ui, pairs, silent, wait};
use super::*;
use crate::camera::Controller;
use crate::multiplayer::Link;
use crate::testkit::Flat;
use ::game::world_options::Values;
use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::GameProfile;
use server::lan_ping::{Detector, Ping};
use server::{EmbeddedHooks, LanOptions};
use sim::player::GameMode;
use std::cell::RefCell;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

const LAN: Do = Do::WorldOpt(WorldOpt::Lan);
const GUESTS: Do = Do::WorldOpt(WorldOpt::GuestCommands);
const FORCE: Do = Do::WorldOpt(WorldOpt::ForceMode);
const ALLOW: Do = Do::WorldOpt(WorldOpt::AllowCommands);
const PORT: Do = Do::Field(Field::Port);

/// 端口框里平常的字、写错时的字（`EditBox`，`WorldOptionsScreen.setPortError`）。
const NORMAL: u32 = 0xFFE0_E0E0;
const WRONG: u32 = 0xFFDF_5050;

fn home() -> UdpSocket {
    UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
}

/// 现在空着的一个端口。
fn free() -> u16 {
    home().local_addr().unwrap().port()
}

/// 照端口连得上（握手完就算）。
#[track_caller]
fn assert_open(port: u16) {
    static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());
    let address = Address { scheme: Scheme::Quic, host: "127.0.0.1".into(), port, path: "".into() };
    let mut config = ClientConfig::new(protocol::HANDSHAKE_VERSION);
    config.quic_timeout = LONG;
    let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
    let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
    assert!(result.is_ok(), "端口 {port} 连不上：{}", result.err().unwrap());
}

/// 端口放掉了：能重新绑上。
#[track_caller]
fn assert_released(port: u16) {
    wait(&format!("端口 {port} 放掉"), || UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).is_ok());
}

/// 能开放、但还没开放的生存世界。
fn world(name: &str, announce: SocketAddr) -> Controller {
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let mut options = LanOptions::new(GameProfile::offline("Host"), name.into());
    (options.ip, options.announce) = (Ipv4Addr::LOCALHOST.into(), announce);
    c.set_lan(options, None);
    let words = [
        ("menu.multiplayerOptions.publish.started.lan", "opened on %s"),
        ("menu.multiplayerOptions.publish.stopped", "closed"),
        ("commands.publish.failed", "failed"),
    ];
    c.game.cmd.words = Arc::new(words.map(|(k, v)| (k.to_string(), v.to_string())).into());
    c
}

// ---------------------------------------------------------------- 世界选项页的辅助

/// 世界里的暂停菜单。
struct Room {
    ui: Ui,
    c: Controller,
    w: Flat,
    /// 广播发到这里，不看。
    _ears: UdpSocket,
    _dir: TempDir,
}

impl Room {
    fn new(allow_commands: bool) -> Room {
        let (dir, ears) = (TempDir::new(), home());
        let mut ui = Ui::new(&dir);
        // 缩小界面，整页不用滚就看得见
        ui.g.max_scale = 1;
        ui.g.resize(1280, 720);
        ui.m = Menu::pause();
        let mut c = world("World", ears.local_addr().unwrap());
        c.game.allow_commands = allow_commands;
        Room { ui, c, w: Flat::default(), _ears: ears, _dir: dir }
    }

    /// 已经打开了世界选项页。
    fn opened(allow_commands: bool) -> Room {
        let mut r = Room::new(allow_commands);
        r.enter();
        r
    }

    /// 已经开放着，又打开了世界选项页。
    fn published() -> (Room, u16) {
        let mut r = Room::new(true);
        let port = r.c.game.publish(0).expect("应能开放");
        r.enter();
        (r, port)
    }

    #[track_caller]
    fn enter(&mut self) {
        self.click(Do::Open(Page::World));
        assert_eq!(self.ui.page(), Page::World);
    }

    /// 输入前后做的事和 main.rs 一样：先给菜单现在的值，再把应用交给世界。
    fn input(&mut self, f: impl FnOnce(&mut Ui)) {
        self.ui.m.world = Some(self.c.game.world_options());
        f(&mut self.ui);
        for c in std::mem::take(&mut self.ui.m.cmds) {
            if let Cmd::World(edits) = c {
                edits.apply(&mut self.c.game, &mut self.w);
            }
        }
    }

    #[track_caller]
    fn click(&mut self, id: Do) {
        self.input(|ui| ui.click(id));
    }

    /// 点进端口框，全选，换成这些字。
    #[track_caller]
    fn port(&mut self, text: &str) {
        self.click(PORT);
        self.input(|ui| ui.fill(text));
        assert_eq!(self.ui.m.port.text(), text, "前提：打进去了");
    }

    /// 控件现在的样子。
    #[track_caller]
    fn look(&mut self, id: Do) -> Look {
        self.input(Ui::frame);
        let w = self.ui.m.widgets.iter().find(|w| w.id == id).unwrap_or_else(|| panic!("没有 {id:?}"));
        Look { active: w.active, tip: w.tip.clone().unwrap_or_default(), label: w.label.clone() }
    }

    fn can_apply(&mut self) -> bool {
        self.look(Do::WorldApply).active
    }

    /// 点灰的「应用更改」。
    fn poke_apply(&mut self) {
        self.input(|ui| {
            ui.frame();
            let w = ui.m.widgets.iter().find(|w| w.id == Do::WorldApply).unwrap();
            let [x, y, w, h] = ui.m.rect(w);
            ui.press(x + w / 2.0, y + h / 2.0);
        });
    }

    #[track_caller]
    fn apply(&mut self) {
        self.click(Do::WorldApply);
        assert_eq!(self.ui.page(), Page::Pause, "应用完回到暂停菜单");
    }

    fn want(&self) -> Values {
        self.ui.m.edits.expect("世界选项页开着").want
    }

    fn lan_port(&self) -> Option<u16> {
        self.c.game.lan.port()
    }

    /// 聊天栏多出来的几行，取走。
    fn chat(&mut self) -> Vec<String> {
        let words = self.c.game.cmd.words.clone();
        let tr = |key: &str, args: &[String]| crate::commands::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), args);
        self.c.game.cmd.chat.drain(..).map(|t| t.render(&tr)).collect()
    }

    /// 来客的命令权限：开没开、能不能点、提示。提示去掉共同的前缀和 `.tooltip`。
    #[track_caller]
    fn guests(&mut self) -> (bool, bool, String) {
        let l = self.look(GUESTS);
        (self.want().guest_commands, l.active, short(&l.tip, "options.worldOptions.guest.command_access"))
    }

    /// 强制来客用默认模式：同上。
    #[track_caller]
    fn force(&mut self) -> (bool, bool, String) {
        let l = self.look(FORCE);
        (self.want().force_mode, l.active, short(&l.tip, "options.worldOptions.guest.force_game_mode"))
    }
}

struct Look {
    active: bool,
    tip: String,
    label: String,
}

#[track_caller]
fn short(tip: &str, prefix: &str) -> String {
    let rest = tip.strip_prefix(prefix).and_then(|t| t.strip_suffix("tooltip")).unwrap_or_else(|| panic!("提示不对：{tip}"));
    rest.trim_matches('.').to_owned()
}

fn is(on: bool, active: bool, tip: &str) -> (bool, bool, String) {
    (on, active, tip.to_owned())
}

// ---------------------------------------------------------------- 世界选项页的多人游戏一节

// open-to-lan / 世界选项页的多人游戏一节 / 打开开关
#[test]
fn 打开开关() {
    let mut r = Room::opened(true);
    let l = r.look(PORT);
    assert_eq!((l.active, l.tip.as_str(), l.label.as_str()), (false, "lanServer.port", "lanServer.port"), "关着时端口框是灰的");
    assert!(!r.can_apply());

    r.click(LAN);
    let l = r.look(PORT);
    assert!(l.active);
    assert_eq!(r.ui.m.port.text(), "", "端口空着");
    let hint: u16 = l.label.parse().expect("空着时显示要用的端口");
    assert!(hint >= 1024);
    assert_eq!((r.lan_port(), r.chat()), (None, vec![]), "点应用以前不生效");

    r.apply();
    assert_eq!(r.lan_port(), Some(hint));
    assert_eq!(r.chat(), [format!("opened on {hint}")]);
    assert_open(hint);
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）取消：什么都不变
#[test]
fn 取消不生效() {
    let mut r = Room::opened(true);
    r.click(LAN);
    r.click(Do::Back);
    assert_eq!(r.ui.page(), Page::Pause);
    assert_eq!((r.lan_port(), r.chat()), (None, vec![]));
}

// open-to-lan / 世界选项页的多人游戏一节 / 端口不能用
#[test]
fn 端口不能用() {
    // 开放时听所有地址，所以占着的也是所有地址的；只绑，不收不发
    let holder = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    let taken = holder.local_addr().unwrap().port().to_string();
    let mut r = Room::opened(true);
    r.click(LAN);
    for (text, why) in [
        ("80", "lanServer.port.invalid"),
        ("1023", "lanServer.port.invalid"),
        ("65536", "lanServer.port.invalid"),
        ("99999999999", "lanServer.port.invalid"),
        ("abc", "lanServer.port.invalid"),
        ("30000x", "lanServer.port.invalid"),
        (taken.as_str(), "lanServer.port.unavailable"),
    ] {
        r.port(text);
        assert_eq!((r.ui.m.port.color, r.look(PORT).tip.as_str()), (WRONG, why), "{text}");
        assert!(!r.can_apply(), "{text}：应用更改要点不动");
        r.poke_apply();
        assert_eq!((r.ui.page(), r.lan_port()), (Page::World, None), "{text}：点了没反应");
    }
    // 改对了就恢复
    let port = free();
    r.port(&port.to_string());
    assert_eq!((r.ui.m.port.color, r.look(PORT).tip.as_str()), (NORMAL, "lanServer.port"));
    r.apply();
    assert_eq!(r.lan_port(), Some(port));
}

// open-to-lan / 世界选项页的多人游戏一节（需求正文：端口在 1024 到 65535 之间）
#[test]
fn 端口的两头() {
    let mut r = Room::opened(true);
    r.click(LAN);
    // 这两个可能正好被本机的程序占着，那是另一种原因
    for text in ["1024", "65535"] {
        r.port(text);
        assert_ne!(r.look(PORT).tip, "lanServer.port.invalid", "{text} 在范围里");
    }
    // 只有空格当成空着
    r.port("  ");
    assert_eq!((r.ui.m.port.color, r.can_apply()), (NORMAL, true));
}

// open-to-lan / 世界选项页的多人游戏一节 / 端口不能用（说明里带着范围，照 `INVALID_PORT`、`PORT_UNAVAILABLE` 的参数）
#[test]
fn 端口的说明带着范围() {
    let holder = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    let mut r = Room::opened(true);
    let lang = Arc::make_mut(&mut r.ui.g.lang);
    lang.insert("lanServer.port.invalid".into(), "invalid %s to %s".into());
    lang.insert("lanServer.port.unavailable".into(), "unavailable %s to %s".into());
    r.click(LAN);
    r.port("80");
    assert_eq!(r.look(PORT).tip, "invalid 1024 to 65535");
    r.port(&holder.local_addr().unwrap().port().to_string());
    assert_eq!(r.look(PORT).tip, "unavailable 1024 to 65535");
}

// open-to-lan / 世界选项页的多人游戏一节 / 换端口
#[test]
fn 换端口() {
    let (mut r, old) = Room::published();
    assert_eq!(r.ui.m.port.text(), old.to_string(), "框里是现在的端口");
    assert_open(old);
    // 自己占着的不算被占用，也不算改了
    r.port(&old.to_string());
    assert_eq!((r.ui.m.port.color, r.can_apply()), (NORMAL, false));

    let new = free();
    r.port(&new.to_string());
    assert_eq!(r.lan_port(), Some(old), "点应用以前不生效");
    r.apply();
    assert_eq!(r.lan_port(), Some(new));
    assert_eq!(r.chat(), ["closed".to_owned(), format!("opened on {new}")]);
    assert_open(new);
    assert_released(old);
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）关掉开关：世界关闭，聊天栏说一声
#[test]
fn 关掉开关() {
    let (mut r, port) = Room::published();
    r.click(LAN);
    r.apply();
    assert_eq!((r.lan_port(), r.chat()), (None, vec!["closed".to_owned()]));
    assert_released(port);
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）填的时候空着，应用时才被别人占了：聊天栏说无法开放
#[test]
fn 应用时开不了() {
    let mut r = Room::opened(true);
    r.click(LAN);
    let port = free();
    r.port(&port.to_string());
    let _holder = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    r.apply();
    assert_eq!((r.lan_port(), r.chat()), (None, vec!["failed".to_owned()]));
}

// open-to-lan / 世界选项页的多人游戏一节 / 跟着变灰
#[test]
fn 来客两项跟着变() {
    let mut r = Room::opened(true);
    assert_eq!(r.guests(), is(false, false, "disabled.scope"), "局域网关着");
    assert_eq!(r.force(), is(true, false, "off.scope"), "局域网关着");

    r.click(LAN);
    assert_eq!(r.guests(), is(false, true, ""), "打开以后");
    assert_eq!(r.force(), is(true, true, "on"), "打开以后");

    r.click(FORCE);
    assert_eq!(r.force(), is(false, true, "off"), "自己关掉强制");
    r.click(GUESTS);
    assert_eq!(r.guests(), is(true, true, ""), "来客有命令权限");
    assert_eq!(r.force(), is(false, false, "off.commands"), "来客有命令权限");
    r.click(GUESTS);
    assert_eq!(r.force(), is(true, true, "on"), "回到世界现在的值，不是刚才点的");

    r.click(GUESTS);
    r.click(ALLOW);
    assert_eq!(r.guests(), is(false, false, "disabled.commands"), "不允许命令");
    assert_eq!(r.force(), is(true, true, "on"), "不允许命令");
    r.click(ALLOW);
    assert_eq!(r.guests(), is(false, true, ""), "回到世界现在的值，不是刚才点的");

    r.click(GUESTS);
    r.click(LAN);
    assert_eq!(r.guests(), is(false, false, "disabled.scope"), "又关了局域网");
    assert_eq!(r.force(), is(true, false, "off.scope"), "又关了局域网");
}

// open-to-lan / 世界选项页的多人游戏一节 / 跟着变灰（两种原因都有时写局域网关着，照 `updateGuestCommandAccessButton` 的次序）
#[test]
fn 不允许命令的世界() {
    let mut r = Room::opened(false);
    assert_eq!(r.guests(), is(false, false, "disabled.scope"));
    r.click(LAN);
    assert_eq!(r.guests(), is(false, false, "disabled.commands"));
    assert_eq!(r.force(), is(true, true, "on"));
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）世界现在的值不是默认的：开关来回以后回到世界的值
#[test]
fn 来客两项回到世界的值() {
    let mut r = Room::new(true);
    r.c.game.publish(0).unwrap();
    r.c.game.set_guest_commands(true);
    r.enter();
    assert_eq!(r.guests(), is(true, true, ""));
    assert_eq!(r.force(), is(false, false, "off.commands"));
    for id in [LAN, ALLOW] {
        r.click(id);
        assert!(!r.guests().0, "{id:?} 关了");
        r.click(id);
        assert_eq!(r.guests(), is(true, true, ""), "{id:?} 又开了");
        assert_eq!(r.force(), is(false, false, "off.commands"), "{id:?} 又开了");
    }

    let mut r = Room::new(true);
    r.c.game.publish(0).unwrap();
    r.c.game.set_force_mode(false);
    r.enter();
    assert_eq!(r.force(), is(false, true, "off"));
    r.click(LAN);
    assert_eq!(r.force(), is(true, false, "off.scope"));
    r.click(LAN);
    assert_eq!(r.force(), is(false, true, "off"));
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）来客两项也是点「应用更改」才生效
#[test]
fn 来客两项点应用才生效() {
    let mut r = Room::opened(true);
    let now = |r: &Room| (r.c.game.lan.guest_commands, r.c.game.lan.force_mode);
    r.click(LAN);
    r.click(GUESTS);
    assert_eq!(now(&r), (false, true));
    r.apply();
    assert_eq!(now(&r), (true, false));
    assert!(r.lan_port().is_some());
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）刚打开时没有改动，「应用更改」是灰的（`WorldOptionsScreen.init` 最后设成灰的）
#[test]
fn 刚打开时不能应用() {
    let cases: [(&str, fn(&mut Controller)); 5] = [
        ("没开放", |_| {}),
        ("开放着", |c| _ = c.game.publish(0)),
        ("开放着，来客有命令权限（`publish true`）", |c| {
            c.game.set_guest_commands(true);
            c.game.publish(0);
        }),
        ("`publish true` 以后又关了", |c| {
            c.game.set_guest_commands(true);
            c.game.publish(0);
            c.game.unpublish();
        }),
        ("没开放，不强制模式", |c| c.game.set_force_mode(false)),
    ];
    let mut bad = Vec::new();
    for (what, prepare) in cases {
        let mut r = Room::new(true);
        prepare(&mut r.c);
        r.enter();
        if r.can_apply() {
            bad.push(what);
        }
    }
    assert_eq!(bad, Vec::<&str>::new(), "这几种一打开就能点");
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）端口框在开关来回切换时的内容（`updatePortControlsState`）
#[test]
fn 端口框跟着开关() {
    // 原来没开放：打的字不留
    let mut r = Room::opened(true);
    r.click(LAN);
    r.port("80");
    r.click(LAN);
    let l = r.look(PORT);
    assert_eq!((r.ui.m.port.text().as_str(), l.active, l.tip.as_str(), l.label.as_str()), ("", false, "lanServer.port", "lanServer.port"), "关了");
    assert_eq!(r.ui.m.port.color, NORMAL, "写错的不留着");
    r.click(LAN);
    assert_eq!((r.ui.m.port.text().as_str(), r.look(PORT).active, r.can_apply()), ("", true, true), "又开了");

    // 原来开放着：回到原来的端口
    let (mut r, port) = Room::published();
    r.port(&free().to_string());
    r.click(LAN);
    assert_eq!((r.ui.m.port.text().as_str(), r.look(PORT).active), ("", false), "关了");
    r.click(LAN);
    assert_eq!((r.ui.m.port.text(), r.look(PORT).active), (port.to_string(), true), "又开了");
    assert!(!r.can_apply(), "和原来一样，没有改动");
}

// ---------------------------------------------------------------- 局域网里的世界

/// 列表页听广播的地方，每次开始听记一个地址。
type Heard = Rc<RefCell<Vec<SocketAddr>>>;

/// 打开了列表页的界面，广播从回环地址听。
fn list(dir: &TempDir) -> (Ui, Heard) {
    let mut ui = Ui::new(dir);
    ui.g.max_scale = 1;
    ui.g.resize(1280, 720);
    let heard = Heard::default();
    let log = heard.clone();
    ui.g.multiplayer.as_mut().unwrap().listen_lan = Some(Box::new(move || {
        let d = Detector::listen(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?)?;
        log.borrow_mut().push(d.addr());
        Ok(d)
    }));
    ui.click(Do::Open(Page::Servers));
    assert_eq!(ui.page(), Page::Servers);
    assert_eq!(heard.borrow().len(), 1, "打开列表页就开始听");
    (ui, heard)
}

/// 现在听着的地址。
fn ear(heard: &Heard) -> SocketAddr {
    *heard.borrow().last().unwrap()
}

/// 说一声「这里有个世界」。
fn announce(from: &UdpSocket, to: SocketAddr, motd: &str, port: u16) {
    let ping = Ping { motd: motd.into(), port, version: protocol::GAME_VERSION.into() };
    from.send_to(ping.encode().as_bytes(), to).unwrap();
}

/// 列着的局域网世界：（说明，端口）。
fn found(ui: &Ui) -> Vec<(&str, u16)> {
    ui.mp().lan.iter().map(|s| (s.motd.as_str(), s.address.port())).collect()
}

/// 等列出 `n` 个局域网世界。
#[track_caller]
fn wait_found(ui: &mut Ui, n: usize) {
    wait("局域网的世界列出来", || {
        ui.frame();
        ui.mp().lan.len() == n
    });
}

/// 界面上局域网的行，按次序的说明。
fn rows(ui: &mut Ui) -> Vec<String> {
    ui.frame();
    ui.m.widgets.iter().filter(|w| matches!(w.id, Do::Lan(_))).map(|w| w.label.clone()).collect()
}

// multiplayer-screens / 局域网里的世界 / 列出来
// multiplayer-screens / 局域网里的世界（需求正文：列在自己存的后面，不存盘）
#[test]
fn 列出来() {
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip)]);
    let (mut ui, heard) = list(&dir);
    assert_eq!(rows(&mut ui), Vec::<String>::new());
    let from = home();
    for (motd, port) in [("A - 一", 30001), ("A - 一", 30001), ("B - 二", 30002)] {
        announce(&from, ear(&heard), motd, port);
    }
    wait_found(&mut ui, 2);
    assert_eq!(found(&ui), [("A - 一", 30001), ("B - 二", 30002)], "两次广播只一行");
    assert!(ui.mp().lan.iter().all(|s| s.address.ip() == Ipv4Addr::LOCALHOST), "地址是广播的来源");
    assert_eq!(rows(&mut ui), ["A - 一", "B - 二"]);

    let top = |ui: &Ui, id: Do| ui.m.widgets.iter().find(|w| w.id == id).unwrap().r[1];
    assert!(top(&ui, Do::Server(0)) < top(&ui, Do::Lan(0)) && top(&ui, Do::Lan(0)) < top(&ui, Do::Lan(1)), "列在自己存的后面");
    assert_eq!((ui.names(), dir.saved()), (vec!["甲"], pairs(&[("甲", &ip)])), "不存盘");
}

// multiplayer-screens / 局域网里的世界 / 加入
#[test]
fn 加入() {
    let dir = TempDir::new();
    let (mut ui, heard) = list(&dir);
    let at = ear(&heard);
    let mut host = world("World", at);
    let port = host.game.publish(0).expect("应能开放");
    wait_found(&mut ui, 1);
    assert_eq!(found(&ui), [("Host - World", port)]);

    // 证书每次开放都换，同一个端口第二次也要连得上
    for round in 1..=2 {
        ui.click(Do::Lan(0));
        ui.click(Do::JoinServer);
        assert_eq!(ui.page(), Page::Connecting);
        wait(&format!("第 {round} 次加入"), || {
            host.local.server.receive(&mut host.game, &mut EmbeddedHooks);
            let page = ui.page();
            assert_ne!(page, Page::Disconnected, "第 {round} 次：{}", ui.text());
            page == Page::Joined && host.local.server.players.len() == 2
        });
        assert!(matches!(ui.mp().link, Link::Joined(_)));
        assert_released(at.port());
        ui.click(Do::LeaveServer);
        assert_eq!(ui.page(), Page::Servers);
        wait("服务端知道走了", || {
            host.local.server.receive(&mut host.game, &mut EmbeddedHooks);
            host.local.server.players.len() == 1
        });
        assert!(host.game.unpublish());
        assert_eq!(host.game.publish(port), Some(port), "前提：同一个端口再开放");
        assert_eq!(found(&ui), [("Host - World", port)], "回来以后还列着");
    }
}

// multiplayer-screens / 局域网里的世界 / 加入（按回车）
#[test]
fn 按回车加入() {
    let dir = TempDir::new();
    let (mut ui, heard) = list(&dir);
    let quiet = home();
    announce(&quiet, ear(&heard), "A - 一", quiet.local_addr().unwrap().port());
    wait_found(&mut ui, 1);
    ui.click(Do::Lan(0));
    ui.key(KeyCode::Enter);
    assert_eq!(ui.page(), Page::Connecting);
}

// multiplayer-screens / 局域网里的世界 / 不能改
#[test]
fn 不能改() {
    let (_socket, ip) = silent();
    let own = [("甲", ip.as_str()), ("乙", ip.as_str())];
    let dir = TempDir::with(&own);
    let (mut ui, heard) = list(&dir);
    let from = home();
    announce(&from, ear(&heard), "A - 一", 30001);
    announce(&from, ear(&heard), "B - 二", 30002);
    wait_found(&mut ui, 2);
    for (i, code) in [(0, KeyCode::ArrowUp), (0, KeyCode::ArrowDown), (1, KeyCode::ArrowUp), (1, KeyCode::ArrowDown)] {
        ui.click(Do::Lan(i));
        assert_eq!(ui.active(Do::JoinServer), Some(true));
        for id in [Do::Open(Page::EditServer), Do::Open(Page::DeleteServer)] {
            assert_eq!(ui.active(id), Some(false), "{id:?} 要是灰的");
        }
        ui.key_with(code, None, true, false);
        assert_eq!(found(&ui), [("A - 一", 30001), ("B - 二", 30002)], "第 {i} 行按 Shift+{code:?}");
        assert_eq!((ui.names(), dir.saved()), (vec!["甲", "乙"], pairs(&own)), "第 {i} 行按 Shift+{code:?}");
    }
}

// multiplayer-screens / 局域网里的世界 / （补充）局域网的行和自己存的行不会同时选中；刷新以后都没选中
#[test]
fn 最多选中一行() {
    let (_socket, ip) = silent();
    let dir = TempDir::with(&[("甲", &ip), ("乙", &ip)]);
    let (mut ui, heard) = list(&dir);
    let from = home();
    announce(&from, ear(&heard), "A - 一", 30001);
    wait_found(&mut ui, 1);
    let chosen = |ui: &Ui| (ui.m.server, ui.m.lan);

    ui.click(Do::Server(1));
    assert_eq!(chosen(&ui), (Some(1), None));
    ui.click(Do::Lan(0));
    assert_eq!(chosen(&ui), (None, Some(0)));
    ui.click(Do::Server(0));
    assert_eq!(chosen(&ui), (Some(0), None));
    assert_eq!(ui.active(Do::Open(Page::EditServer)), Some(true), "自己存的能编辑");
    // 用方向键走到局域网那一行，再走回来
    ui.key(KeyCode::ArrowDown);
    assert_eq!(chosen(&ui), (Some(1), None));
    ui.key(KeyCode::ArrowDown);
    assert_eq!(chosen(&ui), (None, Some(0)), "中间「正在扫描」那一行跳过");
    ui.key(KeyCode::ArrowUp);
    assert_eq!(chosen(&ui), (Some(1), None));

    ui.click(Do::Lan(0));
    ui.click(Do::RefreshServers);
    assert_eq!(chosen(&ui), (None, None));
    assert_eq!(ui.active(Do::JoinServer), Some(false));
}

// multiplayer-screens / 局域网里的世界 / 关掉列表页
#[test]
fn 关掉列表页() {
    let dir = TempDir::new();
    let (mut ui, heard) = list(&dir);
    let from = home();
    let old = ear(&heard);
    announce(&from, old, "A - 一", 30001);
    wait_found(&mut ui, 1);

    ui.click(Do::Back);
    assert_eq!(ui.page(), Page::Title);
    assert_released(old.port());
    assert_eq!(heard.borrow().len(), 1, "关着的时候不听");

    ui.click(Do::Open(Page::Servers));
    assert_eq!(ui.page(), Page::Servers);
    assert_eq!(heard.borrow().len(), 2, "重新开始听");
    assert_eq!(rows(&mut ui), Vec::<String>::new(), "原来的几行没有了");
    announce(&from, ear(&heard), "A - 一", 30001);
    wait_found(&mut ui, 1);
    assert_eq!(rows(&mut ui), ["A - 一"], "重新收到才出现");
}

// multiplayer-screens / 局域网里的世界 / 有人乱发
#[test]
fn 有人乱发() {
    let dir = TempDir::new();
    let (mut ui, heard) = list(&dir);
    let from = home();
    // 边发边收，免得堆在路上丢掉
    for port in 30001..=30200 {
        announce(&from, ear(&heard), &format!("W{port}"), port);
        let want = (port as usize - 30000).min(64);
        wait_found(&mut ui, want);
    }
    // 最后发的也该到了
    let end = Instant::now() + Duration::from_millis(300);
    while Instant::now() < end {
        ui.frame();
        assert!(ui.mp().lan.len() <= 64, "列了 {} 个", ui.mp().lan.len());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rows(&mut ui).len(), 64);
    assert_eq!(found(&ui)[0], ("W30001", 30001), "先到的留着");
}
