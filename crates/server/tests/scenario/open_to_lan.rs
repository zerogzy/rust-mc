//! 场景测试：单人世界对局域网开放、关闭，局域网广播（openspec 变更 open-to-lan，`specs/open-to-lan/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格场景之外的写「（补充）……」。
//! 用真的内嵌服务端和真的 QUIC 客户端。只用回环地址，端口由系统分配；广播发到测试自己绑的回环端口，不往组播地址发。

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use game::Game;
use game::access::EditWorld;
use game::lan::LanHost;
use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::{ClientboundSystemChat, ServerboundChat, ServerboundChatCommand};
use protocol::game::commands::{ClientboundCommandSuggestions, ServerboundCommandSuggestion};
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, ConnectionProtocol, GAME_VERSION, GameProfile, HANDSHAKE_VERSION, Protocols, Received};
use server::lan_ping::{Announcer, Detector, Ping};
use server::{EmbeddedHooks, Lan, LanOptions, Server};
use sim::Blocks;
use sim::gamerules::Difficulty;
use sim::player::GameMode;
use world::{AIR, BlockId};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);
/// 房主的名字。
const OWNER: &str = "Player";
const HOME: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

// ---------------------------------------------------------------- 来客

fn connect(port: u16, timeout: Duration) -> Result<Box<dyn net::Connection>, String> {
    let address = Address { scheme: Scheme::Quic, host: HOME.to_string(), port, path: "".into() };
    let mut config = ClientConfig::new(HANDSHAKE_VERSION);
    config.quic_timeout = timeout;
    let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
    // 比客户端自己的时限多留一点，让它先报出原因
    pending.wait_timeout(timeout + Duration::from_secs(5)).expect("连接一直没有结果").map_err(|e| e.to_string())
}

struct Guest {
    inner: ClientConnection,
    playing: bool,
    /// 断开的原因。
    reason: Option<Component>,
    /// 进游戏以后收到的包。
    packets: Vec<Received>,
}

impl Guest {
    fn new(port: u16, name: &str) -> Guest {
        let connection = connect(port, LONG).unwrap_or_else(|e| panic!("{name} 连不上端口 {port}：{e}"));
        let mut options = ClientOptions::new(name);
        // 免得客户端自己的读超时和服务端给的原因混在一起
        options.timeouts.read = Duration::from_secs(600);
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Guest { inner, playing: false, reason: None, packets: Vec::new() }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Guest { inner, playing, reason, packets } = self;
        inner.process(packets, |packets: &mut Vec<Received>, e| match e {
            ClientEvent::Joined { .. } => *playing = true,
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
            ClientEvent::Packet(p) => packets.push(p),
            ClientEvent::Bundle(all) => packets.extend(all),
            _ => {}
        });
    }

    fn key(&self) -> Option<&str> {
        self.reason.as_ref().map(|r| r.key().unwrap_or_else(|| panic!("断开原因没有语言键：{r}")))
    }

    /// 服务端不再推进时，只推进自己等断开。
    fn wait_disconnected(&mut self) {
        let end = Instant::now() + LONG;
        while self.reason.is_none() {
            assert!(Instant::now() < end, "来客一直没断开");
            self.step();
            std::thread::sleep(millis(1));
        }
    }
}

// ---------------------------------------------------------------- 房主那一侧

/// 什么都没有的世界，这里的命令不碰方块。
struct Empty;

impl Blocks for Empty {
    fn block(&self, _: i32, _: i32, _: i32) -> BlockId {
        AIR
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Empty {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

struct Rig {
    g: Game,
    s: Server,
    local: ClientConnection,
    /// 本地玩家收到的包。
    heard: Vec<Received>,
    /// 广播发到这里。
    ears: UdpSocket,
}

impl Rig {
    /// 还没开放的单人世界，`game` 和服务端拿着同一个 [`Lan`]。
    fn new(world: &str) -> Rig {
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        (g.time.speed, g.time.paused) = (1.0, false);
        let owner = GameProfile::offline(OWNER);
        let (mut s, local) = Server::embedded(owner.clone()).expect("内嵌的服务端应建得起来");
        let ears = ears();
        let mut options = LanOptions::new(owner, world.into());
        options.ip = HOME;
        options.announce = ears.local_addr().unwrap();
        let lan = Lan::new(options);
        g.lan.host = Some(Box::new(lan.clone()));
        s.lan = Some(lan);
        Rig { g, s, local, heard: Vec::new(), ears }
    }

    fn host(&mut self) -> &mut dyn LanHost {
        &mut **self.g.lan.host.as_mut().unwrap()
    }

    fn publish(&mut self) -> u16 {
        let port = self.host().publish(0).expect("应能开放");
        assert_ne!(port, 0, "要给系统真正分到的端口");
        assert_eq!(self.host().port(), Some(port));
        port
    }

    fn step(&mut self, guests: &mut [&mut Guest]) {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut Empty);
        self.g.lv.time += 1;
        self.g.pass_time();
        self.s.send(&mut self.g);
        self.local.tick(&mut ());
        self.local.process(&mut self.heard, |heard: &mut Vec<Received>, e| match e {
            ClientEvent::Disconnected { reason, .. } => panic!("本地玩家断开了：{reason}"),
            ClientEvent::Packet(p) => heard.push(p),
            ClientEvent::Bundle(all) => heard.extend(all),
            _ => {}
        });
        guests.iter_mut().for_each(|c| c.step());
    }

    /// 轮流推进两边，直到条件成立。
    #[track_caller]
    fn wait(&mut self, guests: &mut [&mut Guest], what: &str, done: impl Fn(&Server, &[&mut Guest]) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.step(guests);
            if done(&self.s, guests) {
                return;
            }
            let reasons: Vec<_> = guests.iter().map(|c| &c.reason).collect();
            assert!(Instant::now() < end, "等不到：{what}；名单 {:?}，各来客的断开原因 {reasons:?}", names(&self.s));
            std::thread::sleep(millis(1));
        }
    }

    /// 一个来客连上并进了游戏，服务端名单里也有他。
    #[track_caller]
    fn join(&mut self, port: u16, name: &str) -> Guest {
        let mut c = Guest::new(port, name);
        let before = self.s.players.len();
        self.wait(&mut [&mut c], &format!("{name} 进游戏"), |s, c| {
            assert_eq!(c[0].reason, None, "没进游戏就断开了");
            c[0].playing && s.players.len() == before + 1
        });
        c
    }

    /// 一个来客连上但是被拒绝，返回原因的键。
    #[track_caller]
    fn refused(&mut self, port: u16, name: &str) -> String {
        let mut c = Guest::new(port, name);
        self.wait(&mut [&mut c], &format!("{name} 被拒绝"), |_, c| {
            assert!(!c[0].playing, "不该进游戏");
            c[0].reason.is_some()
        });
        c.key().unwrap().to_owned()
    }

    /// 本地玩家还在名单里，还收得到世界的包。
    #[track_caller]
    fn local_is_fine(&mut self) {
        assert_eq!(self.s.players[0].profile, GameProfile::offline(OWNER));
        assert!(self.s.players[0].connection.is_memory_connection());
        assert_eq!(self.local.protocol(), Some(ConnectionProtocol::Play));
        let before = self.heard.len();
        // 世界的刻数每 20 刻发一次
        (0..40).for_each(|_| self.step(&mut []));
        assert!(self.heard.len() > before, "本地玩家收不到世界的包了");
    }
}

/// 聊天栏里的话，按次序。
fn said(list: &[Received]) -> Vec<Component> {
    list.iter().filter_map(|p| p.get::<ClientboundSystemChat>()).map(|m| m.content.clone()).collect()
}

/// 收到的补全：(编号, 候选)。
fn suggested(list: &[Received]) -> Vec<(i32, Vec<String>)> {
    let all = list.iter().filter_map(|p| p.get::<ClientboundCommandSuggestions>());
    all.map(|a| (a.id, a.suggestions.iter().map(|s| s.text.clone()).collect())).collect()
}

/// 服务端名单里的名字，按进来的先后。
fn names(s: &Server) -> Vec<&str> {
    s.players.iter().map(|p| p.profile.name.as_str()).collect()
}

#[track_caller]
fn assert_closed(port: u16) {
    assert!(connect(port, millis(500)).is_err(), "端口 {port} 还连得上");
    // 连不上也可能只是慢，再确认端口真的放掉了
    let end = Instant::now() + LONG;
    while let Err(e) = UdpSocket::bind((HOME, port)) {
        assert!(Instant::now() < end, "端口 {port} 没有放掉：{e}");
        std::thread::sleep(millis(10));
    }
}

// ---------------------------------------------------------------- 广播

fn ears() -> UdpSocket {
    UdpSocket::bind((HOME, 0)).unwrap()
}

/// 等一个广播。
#[track_caller]
fn hear(ears: &UdpSocket) -> String {
    ears.set_read_timeout(Some(LONG)).unwrap();
    let mut buf = [0; 2000];
    let (n, _) = ears.recv_from(&mut buf).unwrap_or_else(|e| panic!("听不到广播：{e}"));
    String::from_utf8(buf[..n].to_vec()).expect("广播应是 UTF-8")
}

/// 停了以后，超过一个周期都没有新的。
#[track_caller]
fn assert_silent(ears: &UdpSocket) {
    let mut buf = [0; 2000];
    // 停之前发出来的先取走
    ears.set_read_timeout(Some(millis(100))).unwrap();
    while ears.recv_from(&mut buf).is_ok() {}
    ears.set_read_timeout(Some(millis(2000))).unwrap();
    assert!(ears.recv_from(&mut buf).is_err(), "停了以后还在广播");
}

fn ping(motd: &str, port: u16) -> Ping {
    Ping { motd: motd.into(), port, version: GAME_VERSION.into() }
}

// ---------------------------------------------------------------- 开放和关闭

// open-to-lan / 开放和关闭 / 开放后能连
#[test]
fn 开放后能连() {
    let mut r = Rig::new("World");
    assert_eq!(r.host().port(), None, "前提：一开始没有开放");
    let port = r.publish();
    let _guest = r.join(port, "Guest");
    assert_eq!(names(&r.s), [OWNER, "Guest"]);
    assert!(!r.s.players[1].connection.is_memory_connection(), "来客走网络");
    r.local_is_fine();
}

// open-to-lan / 开放和关闭 / 关闭
#[test]
fn 关闭() {
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut guest = r.join(port, "Guest");
    assert!(r.host().unpublish(), "开放着，关闭应成功");
    assert_eq!(r.host().port(), None);
    r.wait(&mut [&mut guest], "来客断开、从名单里去掉", |s, c| c[0].reason.is_some() && s.players.len() == 1);
    assert_eq!(guest.key(), Some("multiplayer.disconnect.server_shutdown"));
    assert_eq!(names(&r.s), [OWNER]);
    assert_closed(port);
    r.local_is_fine();
    assert!(!r.host().unpublish(), "已经关了，再关是没有开放");
}

// open-to-lan / 开放和关闭 / 退出世界
#[test]
fn 退出世界() {
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut guest = r.join(port, "Guest");
    hear(&r.ears);
    // 客户端离开世界时先关闭，再丢掉世界和服务端（main.rs）
    let Rig { mut g, s, local, ears, .. } = r;
    g.unpublish();
    drop((g, s, local));
    guest.wait_disconnected();
    assert_eq!(guest.key(), Some("multiplayer.disconnect.server_shutdown"));
    assert_closed(port);
    assert_silent(&ears);
}

// open-to-lan / 开放和关闭 / 冒用房主的名字（原版比名字不分大小写）
#[test]
fn 冒用房主的名字() {
    let mut r = Rig::new("World");
    let port = r.publish();
    for name in [OWNER, "pLAYER"] {
        assert_eq!(r.refused(port, name), "multiplayer.disconnect.name_taken", "{name}");
        assert_eq!(names(&r.s), [OWNER], "{name}");
    }
    r.local_is_fine();
}

// open-to-lan / 开放和关闭 / 人满了
// open-to-lan / 开放和关闭 / （补充）来客断开以后名额空出来
#[test]
fn 人满了和名额空出来() {
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut guests: Vec<Guest> = (1..8).map(|i| r.join(port, &format!("Guest{i}"))).collect();
    assert_eq!(r.s.players.len(), 8, "连房主正好 8 人");
    assert_eq!(r.refused(port, "Late"), "multiplayer.disconnect.server_full");
    assert_eq!(r.s.players.len(), 8);
    guests.iter_mut().for_each(Guest::step);
    assert!(guests.iter().all(|g| g.reason.is_none()), "已经进来的不受影响");

    guests[2].inner.disconnect(Component::translatable("multiplayer.disconnect.generic"));
    r.wait(&mut [], "走了的从名单里去掉", |s, _| s.players.len() == 7);
    assert!(!names(&r.s).contains(&"Guest3"));
    let _late = r.join(port, "Late");
    assert_eq!(names(&r.s).last(), Some(&"Late"));
    assert_eq!(r.refused(port, "Later"), "multiplayer.disconnect.server_full", "又满了");
}

// open-to-lan / 开放和关闭 / （补充）两个来客同名：照 `PlayerList.disconnectAllPlayersWithProfile`，旧的被踢，新的进来
#[test]
fn 来客同名时换成新的() {
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut old = r.join(port, "Guest");
    let mut new = Guest::new(port, "Guest");
    r.wait(&mut [&mut old, &mut new], "旧的断开、新的进来", |s, c| c[0].reason.is_some() && c[1].playing && s.players.len() == 2);
    assert_eq!(old.key(), Some("multiplayer.disconnect.duplicate_login"));
    assert_eq!(new.reason, None);
    assert_eq!(names(&r.s), [OWNER, "Guest"]);
}

// open-to-lan / 开放和关闭 / （补充）关闭后马上用同一个端口再开放
#[test]
fn 马上用同一个端口再开放() {
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut first = r.join(port, "First");
    assert!(r.host().unpublish());
    assert_eq!(r.host().publish(port), Ok(port));
    let mut second = Guest::new(port, "Second");
    r.wait(&mut [&mut first, &mut second], "旧来客离开、新来客进来", |s, c| {
        c[0].reason.is_some() && c[1].playing && names(s) == [OWNER, "Second"]
    });
    assert_eq!(first.key(), Some("multiplayer.disconnect.server_shutdown"));
    assert_eq!(second.reason, None);
}

// open-to-lan / 开放和关闭 / （补充）已经开放着再开放：报错，原来的不受影响
#[test]
fn 开放着再开放不影响原来的() {
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut guest = r.join(port, "Guest");
    assert!(r.host().publish(0).is_err());
    assert_eq!(r.host().port(), Some(port));
    let _other = r.join(port, "Other");
    guest.step();
    assert_eq!(guest.reason, None);
    assert_eq!(names(&r.s), [OWNER, "Guest", "Other"]);
}

// open-to-lan / 开放和关闭 / （补充）端口被别的程序占着：开不了，换一个能开
#[test]
fn 端口被占用时开不了() {
    let taken = UdpSocket::bind((HOME, 0)).unwrap();
    let mut r = Rig::new("World");
    assert!(r.host().publish(taken.local_addr().unwrap().port()).is_err());
    assert_eq!(r.host().port(), None);
    let port = r.publish();
    let _guest = r.join(port, "Guest");
}

// open-to-lan / 开放和关闭 / （补充）`Game` 执行的命令都算房主的，来客发的一律不执行，只回他自己一句；
// 打开「来客可用命令」也一样。聊天照常，房主自己的命令照常
#[test]
fn 来客的命令不执行() {
    const COMMAND: &str = "difficulty hard";
    let mut r = Rig::new("World");
    let port = r.publish();
    let mut guest = r.join(port, "Guest");
    assert!(r.g.allow_commands, "前提：房主有权限，按房主执行就会成功");
    assert_eq!(r.g.lv.difficulty, Difficulty::Normal, "前提：原来不是困难");

    let refusal = Component::translatable("command.unknown.command").with_color(0xFF5555);
    for (id, on) in [(1, false), (2, true)] {
        r.g.set_guest_commands(on);
        assert!(r.g.allow_commands, "前提：房主还有权限");
        r.heard.clear();
        guest.packets.clear();
        // 三个包按次序到，收到自己最后说的话时，前两个已经办过了
        guest.inner.send(ServerboundChatCommand { command: COMMAND.into() }).expect("发不出命令");
        guest.inner.send(ServerboundCommandSuggestion { id, command: "/difficulty h".into() }).expect("问不了补全");
        guest.inner.send(ServerboundChat { message: format!("hello {id}"), time_stamp: 0 }).expect("说不了话");
        let hello = Component::translatable_with("chat.type.text", ["Guest".to_string(), format!("hello {id}")]);
        r.wait(&mut [&mut guest], "来客收到自己说的话", |_, c| {
            assert_eq!(c[0].reason, None, "不该断开");
            said(&c[0].packets).contains(&hello)
        });
        assert_eq!(r.g.lv.difficulty, Difficulty::Normal, "来客可用命令 {on}：命令执行了");
        assert_eq!(said(&guest.packets), [refusal.clone(), hello.clone()], "来客可用命令 {on}：只回一句红的");
        assert_eq!(suggested(&guest.packets), [(id, vec![])], "来客可用命令 {on}：补全是空的");
        assert_eq!(said(&r.heard), [hello], "来客可用命令 {on}：房主只听到聊天");
    }

    // 对照：房主发同样的
    r.heard.clear();
    r.local.send(ServerboundCommandSuggestion { id: 3, command: "/difficulty h".into() }).expect("问不了补全");
    r.local.send(ServerboundChatCommand { command: COMMAND.into() }).expect("发不出命令");
    r.step(&mut [&mut guest]);
    assert_eq!(r.g.lv.difficulty, Difficulty::Hard, "房主的命令要执行");
    assert_eq!(suggested(&r.heard), [(3, vec!["hard".to_string()])]);
}

// ---------------------------------------------------------------- 局域网广播

// open-to-lan / 局域网广播 / 认得出来
#[test]
fn 只认自己发的广播() {
    let p = ping("Player - World", 25565);
    let text = p.encode();
    assert_eq!(text, format!("[MOTD]Player - World[/MOTD][AD]25565[/AD][RMC]{GAME_VERSION}[/RMC]"), "前两段和原版一样");
    assert_eq!(Ping::parse(&text), Some(p));

    for (what, text) in [
        ("原版的", "[MOTD]Player - World[/MOTD][AD]25565[/AD]"),
        ("说明缺结尾标记", "[MOTD]Player - World[AD]25565[/AD][RMC]1[/RMC]"),
        ("端口缺结尾标记", "[MOTD]Player - World[/MOTD][AD]25565[RMC]1[/RMC]"),
        ("版本缺结尾标记", "[MOTD]Player - World[/MOTD][AD]25565[/AD][RMC]1"),
        ("说明里带标记", "[MOTD]Player - [/MOTD]World[/MOTD][AD]25565[/AD][RMC]1[/RMC]"),
        ("没有端口", "[MOTD]Player - World[/MOTD][RMC]1[/RMC]"),
        ("端口不是数", "[MOTD]Player - World[/MOTD][AD]abc[/AD][RMC]1[/RMC]"),
        ("端口超出范围", "[MOTD]Player - World[/MOTD][AD]65536[/AD][RMC]1[/RMC]"),
        ("空的", ""),
    ] {
        assert_eq!(Ping::parse(text), None, "{what}");
    }
}

// open-to-lan / 局域网广播 / 自己的说明里带标记
#[test]
fn 世界名里带标记照样认得出端口() {
    for world in ["a[/MOTD]b", "[/MOTD][AD]1[/AD][RMC]x[/RMC]", "[MOTD]", "[AD]1[/AD]"] {
        let got = Ping::parse(&ping(&format!("Player - {world}"), 25565).encode()).unwrap_or_else(|| panic!("{world}：认不出来"));
        assert_eq!((got.port, got.version.as_str()), (25565, GAME_VERSION), "{world}");
        assert!(got.motd.starts_with("Player - "), "{world}：{}", got.motd);
    }
    // 真的开放一次
    let mut r = Rig::new("a[/MOTD][AD]1[/AD]");
    let port = r.publish();
    assert_eq!(Ping::parse(&hear(&r.ears)).map(|p| p.port), Some(port));
}

// open-to-lan / 局域网广播 / （补充）开放期间广播「房主 - 世界」和真正的端口，关闭后停
#[test]
fn 开放期间才广播() {
    let mut r = Rig::new("World");
    r.ears.set_read_timeout(Some(millis(100))).unwrap();
    assert!(r.ears.recv_from(&mut [0; 2000]).is_err(), "没开放不该广播");
    let port = r.publish();
    assert_eq!(Ping::parse(&hear(&r.ears)), Some(ping("Player - World", port)));
    assert!(r.host().unpublish());
    assert_silent(&r.ears);
}

// open-to-lan / 局域网广播 / （补充）约每 1.5 秒一次，丢掉以后不再发
#[test]
fn 隔一会儿广播一次() {
    let ears = ears();
    let announcer = Announcer::start(&ping("Player - World", 25565), ears.local_addr().unwrap()).unwrap();
    let first = hear(&ears);
    let at = Instant::now();
    assert_eq!(hear(&ears), first);
    // 上限靠 `hear` 的时限；机器忙的时候会晚
    assert!(at.elapsed() >= Duration::from_secs(1), "隔了 {:?} 就又发了", at.elapsed());
    drop(announcer);
    assert_silent(&ears);
}

// open-to-lan / 局域网广播 / （补充）收到乱七八糟的字节不出错，后面好的照样收得到
#[test]
fn 收到乱七八糟的不出错() {
    let detector = Detector::listen(ears()).unwrap();
    let from = UdpSocket::bind((HOME, 0)).unwrap();
    let good = ping("Player - World", 25565);
    let junk: [&[u8]; 6] = [b"", b"\xff\xfe\x00\x80", b"[MOTD]", b"[MOTD]\xff[/MOTD][AD]\xff[/AD][RMC]\xff[/RMC]", &[b'['; 1400], &[0; 4000]];
    for bytes in junk {
        from.send_to(bytes, detector.addr()).unwrap();
    }
    from.send_to(good.encode().as_bytes(), detector.addr()).unwrap();
    let end = Instant::now() + LONG;
    let got = loop {
        if let Some(got) = detector.poll() {
            break got;
        }
        assert!(Instant::now() < end, "乱七八糟的后面，好的收不到了");
        std::thread::sleep(millis(1));
    };
    assert_eq!(got, (good, SocketAddr::new(HOME, 25565)), "地址是来源的 IP 加广播里的端口");
    assert_eq!(detector.poll(), None, "乱七八糟的不该算数");
}

// open-to-lan / 局域网广播 / （补充）design.md D4：收到的说明去掉控制字符，最长 256 个字符
#[test]
fn 收到的说明要清理() {
    let parse = |motd: &str| Ping::parse(&format!("[MOTD]{motd}[/MOTD][AD]25565[/AD][RMC]1[/RMC]")).expect("应认得出来").motd;
    assert_eq!(parse("a\nb\u{1b}c\u{0}d"), "abcd");
    assert_eq!(parse(&"a".repeat(256)), "a".repeat(256));
    assert_eq!(parse(&"a".repeat(600)).chars().count(), 256);
    assert_eq!(parse(&"世".repeat(300)).chars().count(), 256);
}
