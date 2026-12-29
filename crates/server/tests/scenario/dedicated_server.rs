//! 能力 dedicated-server 的场景测试（openspec 变更 dedicated-server）：在临时目录起真的服务器，
//! 用真的 QUIC、WebSocket 客户端连。只用回环地址，端口由系统分配。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use net::netsim::{Conditions, TcpRelay, UdpRelay};
use net::{Address, ClientConfig, Fingerprint, Net, NetConfig, Pending, PinStore, Scheme, ServerAuth, Target};
use protocol::game::chat::{
    ClientboundPlayerInfoRemove, ClientboundPlayerInfoUpdate, ClientboundSystemChat, ServerboundChat,
    ServerboundChatCommand,
};
use protocol::game::login::ClientboundLogin;
use protocol::status::{self, StatusError};
use protocol::{
    ClientConnection, ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols, Received,
    ServerStatus, Timeouts, Uuid,
};
use serde_json::Value;
use server::console::Console;
use server::lists::{BanDetails, Date, IpBanListEntry, ServerOpListEntry, UserBanListEntry, UserWhiteListEntry};
use server::properties::DedicatedServerProperties;
use server::{DedicatedServer, Tuning, WorldSetup};

mod enchantments;
mod remote;
mod resource_pack;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);

const LISTS: [&str; 4] = ["ops.json", "whitelist.json", "banned-players.json", "banned-ips.json"];

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

// ---------------------------------------------------------------- 临时目录

/// 服务器的启动目录，丢掉时删掉。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    /// 空目录。
    fn empty() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-dedicated-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    /// 写好 `server.properties`：只听回环、端口由系统分配、关着白名单、超平坦（没有官方 jar 只开得了它）；
    /// 视距取最小的，少加载些用不着的；`extra` 里写了的键以它为准。
    fn with(extra: &str) -> TempDir {
        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in ["server-ip=127.0.0.1", "server-port=0", "rmc-websocket-port=0", "white-list=false", "level-type=minecraft:flat", "view-distance=2"] {
            if !extra.lines().any(|l| key(l) == key(line)) {
                text.push_str(line);
                text.push('\n');
            }
        }
        let dir = TempDir::empty();
        dir.write("server.properties", &text);
        dir
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_else(|e| panic!("{name} 读不了：{e}"))
    }

    /// 一个名单文件里的全部条目。
    fn list(&self, name: &str) -> Vec<Value> {
        let text = self.read(name);
        match serde_json::from_str(&text) {
            Ok(Value::Array(entries)) => entries,
            other => panic!("{name} 不是 JSON 数组：{other:?}\n{text}"),
        }
    }

    fn start(&self) -> DedicatedServer {
        self.start_with(Tuning::default())
    }

    fn start_with(&self, tuning: Tuning) -> DedicatedServer {
        DedicatedServer::start(&self.0, Tuning { log: false, ..tuning }, WorldSetup::plain())
            .unwrap_or_else(|e| panic!("服务器起不来：{e}"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // 刚结束的进程可能还占着文件一小会儿
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

// ---------------------------------------------------------------- 客户端

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Quic,
    Ws,
}

const LINES: [Line; 2] = [Line::Quic, Line::Ws];

fn protocols() -> Protocols {
    Protocols::game(Arc::default()).unwrap()
}

fn addr(server: &DedicatedServer, line: Line) -> SocketAddr {
    match line {
        Line::Quic => server.quic_addr().expect("没有听 QUIC"),
        Line::Ws => server.ws_addr().expect("没有听 WebSocket"),
    }
}

/// 开始连，马上返回。
fn dial_with(line: Line, addr: SocketAddr, auth: ServerAuth) -> Pending {
    let (scheme, path) = match line {
        Line::Quic => (Scheme::Quic, ""),
        Line::Ws => (Scheme::Ws, "/"),
    };
    let address = Address { scheme, host: addr.ip().to_string(), port: addr.port(), path: path.into() };
    let mut config = ClientConfig::new(HANDSHAKE_VERSION);
    config.quic_timeout = LONG;
    config.ws_timeout = LONG;
    NET.connect(vec![Target { address, auth }], config)
}

fn dial(line: Line, addr: SocketAddr) -> Pending {
    dial_with(line, addr, ServerAuth::Insecure)
}

fn finish(mut pending: Pending) -> Box<dyn net::Connection> {
    // 比客户端自己的时限多留一点，让它先报出原因
    let result = pending.wait_timeout(LONG + secs(5)).expect("连接一直没有结果");
    result.unwrap_or_else(|e| panic!("连不上：{e}"))
}

/// 一个客户端，和它收到的东西。
struct Client {
    inner: ClientConnection,
    /// 到了游戏阶段。
    playing: bool,
    /// 按次序收到的游戏包，成包的拆开。
    packets: Vec<Received>,
    /// 断开的原因。
    reason: Option<Component>,
}

impl Client {
    fn new(connection: Box<dyn net::Connection>, name: &str) -> Client {
        Client::with(connection, name, protocols())
    }

    fn with(connection: Box<dyn net::Connection>, name: &str, protocols: Protocols) -> Client {
        let mut options = ClientOptions::new(name);
        // 客户端自己的读超时也报 `disconnect.timeout`，放长，免得和服务端给的原因分不清
        options.timeouts.read = secs(600);
        // 协议的默认值是假（照 `ClientInformation.createDefault`），那样状态的样本里不显示名字；原版客户端的设置默认是真
        options.information.allows_listing = true;
        let inner = ClientConnection::new(connection, protocols, options);
        Client { inner, playing: false, packets: Vec::new(), reason: None }
    }

    fn connect(server: &DedicatedServer, line: Line, name: &str) -> Client {
        Client::new(finish(dial(line, addr(server, line))), name)
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, playing, packets, reason } = self;
        inner.process(&mut (), |_, e| match e {
            ClientEvent::Joined { .. } => *playing = true,
            ClientEvent::Reconfiguring => *playing = false,
            ClientEvent::Packet(p) => packets.push(p),
            ClientEvent::Bundle(all) => packets.extend(all),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
        });
    }

    fn login(&self) -> Option<&ClientboundLogin> {
        self.packets.iter().find_map(|p| p.get())
    }

    /// 进了游戏，`login` 包也收到了。
    fn joined(&self) -> bool {
        self.playing && self.login().is_some()
    }

    /// 照收到的玩家列表包算出现在列表里有谁，按名字排。
    fn player_list(&self) -> Vec<String> {
        let mut list: Vec<GameProfile> = Vec::new();
        for p in &self.packets {
            if let Some(update) = p.get::<ClientboundPlayerInfoUpdate>() {
                for profile in update.new_entries().iter().filter_map(|e| e.profile.clone()) {
                    list.retain(|old| old.id != profile.id);
                    list.push(profile);
                }
            } else if let Some(remove) = p.get::<ClientboundPlayerInfoRemove>() {
                list.retain(|old| !remove.profile_ids.contains(&old.id));
            }
        }
        let mut names: Vec<String> = list.into_iter().map(|p| p.name).collect();
        names.sort();
        names
    }

    /// 收到过去掉 `name` 的 `player_info_remove`。
    fn saw_removed(&self, name: &str) -> bool {
        let id = Uuid::offline_player(name);
        self.packets.iter().filter_map(|p| p.get::<ClientboundPlayerInfoRemove>()).any(|r| r.profile_ids.contains(&id))
    }

    /// 键是 `key` 的系统消息，按次序，每条是它的参数。
    fn messages(&self, key: &str) -> Vec<Vec<Component>> {
        let all = self.packets.iter().filter_map(|p| p.get::<ClientboundSystemChat>());
        all.filter(|m| m.content.key() == Some(key)).map(|m| m.content.args().to_vec()).collect()
    }

    /// 收到过键是 `key`、参数是这些原文的系统消息。
    fn heard(&self, key: &str, args: &[&str]) -> bool {
        self.messages(key).contains(&literals(args))
    }

    /// 收到了 `name` 离开的两样广播。
    fn saw_leave(&self, name: &str) -> bool {
        self.saw_removed(name) && self.heard("multiplayer.player.left", &[name])
    }

    fn chat(&self, message: &str) {
        let packet = ServerboundChat { message: message.into(), time_stamp: 0 };
        self.inner.send(packet).unwrap_or_else(|e| panic!("聊天发不出去：{e}"));
    }

    /// 不带 `/`。
    fn command(&self, command: &str) {
        let packet = ServerboundChatCommand { command: command.into() };
        self.inner.send(packet).unwrap_or_else(|e| panic!("命令发不出去：{e}"));
    }

    /// 只推进自己（服务器在别的线程或进程里），直到条件成立。
    fn wait(&mut self, what: &str, mut done: impl FnMut(&Client) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.step();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}（断开原因：{:?}）", self.reason);
            std::thread::sleep(millis(1));
        }
    }
}

fn literals(texts: &[&str]) -> Vec<Component> {
    texts.iter().map(|t| Component::literal(*t)).collect()
}

fn key(reason: &Component) -> &str {
    reason.key().unwrap_or_else(|| panic!("断开原因没有语言键：{reason}"))
}

// ---------------------------------------------------------------- 推进

fn step(server: &mut DedicatedServer, clients: &mut [&mut Client]) {
    server.tick();
    clients.iter_mut().for_each(|c| c.step());
}

/// 轮流推进服务器和客户端，直到条件成立。
fn wait(
    server: &mut DedicatedServer,
    clients: &mut [&mut Client],
    what: &str,
    mut done: impl FnMut(&DedicatedServer, &[&mut Client]) -> bool,
) {
    let end = Instant::now() + LONG;
    loop {
        step(server, clients);
        if done(server, clients) {
            return;
        }
        if Instant::now() >= end {
            let reasons: Vec<_> = clients.iter().map(|c| &c.reason).collect();
            panic!("等不到：{what}\n各客户端的断开原因：{reasons:?}\n服务器日志：{:#?}", server.log_lines());
        }
        std::thread::sleep(millis(1));
    }
}

/// 推进固定的一段时间，用来确认某件事没有发生。
fn settle(server: &mut DedicatedServer, clients: &mut [&mut Client], time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        step(server, clients);
        std::thread::sleep(millis(1));
    }
}

/// 等这些客户端都进了游戏。
fn join(server: &mut DedicatedServer, clients: &mut [&mut Client]) {
    wait(server, clients, "都进了游戏", |_, clients| {
        for c in clients {
            assert_eq!(c.reason, None, "没进游戏就断开了");
        }
        clients.iter().all(|c| c.joined())
    });
}

/// 等这个客户端断开，返回原因。`others` 一起推进。
fn wait_disconnected(server: &mut DedicatedServer, client: &mut Client, what: &str) -> Component {
    wait(server, &mut [&mut *client], what, |_, c| c[0].reason.is_some());
    client.reason.clone().unwrap()
}

/// 连上来登录一次，应当被拒绝，返回原因。
fn refused(server: &mut DedicatedServer, line: Line, name: &str) -> Component {
    let mut client = Client::connect(server, line, name);
    let reason = wait_disconnected(server, &mut client, &format!("{name} 从 {line:?} 登录被拒绝"));
    assert!(!client.joined(), "{name} 进了游戏：{reason}");
    assert!(!online(server).contains(&name.to_owned()), "{name} 被拒绝了还算在线");
    reason
}

/// 连上来登录一次，应当能进，返回客户端。
fn admitted(server: &mut DedicatedServer, line: Line, name: &str) -> Client {
    let mut client = Client::connect(server, line, name);
    join(server, &mut [&mut client]);
    client
}

fn online(server: &DedicatedServer) -> Vec<String> {
    server.online().into_iter().map(|p| p.name).collect()
}

/// 在另一个线程上查一次状态，这边推进服务器和已经在线的客户端。
fn query(
    server: &mut DedicatedServer,
    line: Line,
    clients: &mut [&mut Client],
) -> Result<(ServerStatus, Duration), StatusError> {
    let connection = finish(dial(line, addr(server, line)));
    let asking = std::thread::spawn(move || status::query(connection, &protocols(), LONG));
    let end = Instant::now() + LONG * 2;
    while !asking.is_finished() {
        assert!(Instant::now() < end, "状态查询一直没有结束");
        step(server, clients);
        std::thread::sleep(millis(1));
    }
    asking.join().expect("查询的线程出错了")
}

// ---------------------------------------------------------------- 名单的辅助

fn ban(expires: Option<Date>) -> BanDetails {
    BanDetails::new(Some("Server"), expires, Some("刷屏"))
}

fn ban_player(server: &mut DedicatedServer, name: &str, expires: Option<Date>) {
    let entry = UserBanListEntry { user: GameProfile::offline(name), ban: ban(expires) };
    assert!(server.player_list_mut().bans.add(entry));
}

fn ban_localhost(server: &mut DedicatedServer) {
    let entry = IpBanListEntry { ip: "127.0.0.1".into(), ban: ban(None) };
    assert!(server.player_list_mut().ip_bans.add(entry));
}

fn add_op(server: &mut DedicatedServer, name: &str, bypasses_player_limit: bool) {
    let entry = ServerOpListEntry { user: GameProfile::offline(name), level: 4, bypasses_player_limit };
    assert!(server.player_list_mut().ops.add(entry));
}

/// 现在往后一天，整秒。
fn tomorrow() -> Date {
    Date(Date::now().0 + 24 * 3600)
}

// ---------------------------------------------------------------- 配置文件

/// 生成的 `server.properties` 的样子：第一行、键的次序。返回键值的各行。
fn check_layout(text: &str) -> Vec<&str> {
    assert_eq!(text.lines().next(), Some("#Minecraft server properties"), "第一行不对");
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    let keys: Vec<&str> = lines.iter().map(|l| l.split('=').next().unwrap()).collect();
    assert!(keys.is_sorted(), "键没有按字典序：{keys:?}");
    lines
}

/// 能力 dedicated-server / 需求「配置文件」 / 场景「首次启动生成」
///
/// 端口的默认值会和开着的服务器撞，这里写成 0，由下一条测试单独查。默认的普通地形要官方 jar，写成超平坦。
#[test]
fn first_start_fills_in_properties() {
    let dir = TempDir::empty();
    dir.write("server.properties", "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nlevel-type=minecraft:flat\n");
    let server = dir.start();
    let text = dir.read("server.properties");
    let lines = check_layout(&text);
    for want in [
        "server-ip=127.0.0.1",
        "server-port=0",
        "rmc-websocket-port=0",
        "motd=A Minecraft Server",
        "max-players=20",
        "rmc-websocket-path=/",
        "rmc-quic=true",
        "online-mode=true",
        "enable-status=true",
        "hide-online-players=false",
        "player-idle-timeout=0",
        "white-list=true",
    ] {
        assert!(lines.contains(&want), "没有 {want}：\n{text}");
    }
    assert!(server.properties().white_list);
    assert!(server.player_list().using_whitelist, "白名单默认是开的");
}

/// 能力 dedicated-server / 需求「配置文件」 / 场景「首次启动生成」：空目录里全部用默认值，含端口（只读配置，不监听）
#[test]
fn defaults_in_an_empty_directory() {
    let dir = TempDir::empty();
    let (p, warnings) = DedicatedServerProperties::load(&dir.path("server.properties")).unwrap();
    assert_eq!(warnings, Vec::<String>::new(), "全用默认值时没有什么要说的");
    assert_eq!((p.motd.as_str(), p.max_players), ("A Minecraft Server", 20));
    assert_eq!((p.server_port, p.rmc_websocket_port), (25565, Some(25566)));
    assert!(p.white_list, "白名单默认是开的");
    assert_eq!(p.entity_broadcast_range_percentage, 100);

    let text = dir.read("server.properties");
    let lines = check_layout(&text);
    for want in [
        "motd=A Minecraft Server",
        "max-players=20",
        "server-port=25565",
        "white-list=true",
        "rmc-websocket-port=25566",
    ] {
        assert!(lines.contains(&want), "没有 {want}：\n{text}");
    }
}

/// 能力 dedicated-server / 需求「配置文件」 / 场景「读已有的值」
#[test]
fn reads_existing_properties() {
    let dir = TempDir::with("motd=\\u4f60\\u597d world\nmax-players=3\nwhite-list=true\nentity-broadcast-range-percentage=5000");
    let mut server = dir.start();
    let p = server.properties();
    assert_eq!(p.entity_broadcast_range_percentage, 1000, "收到 10～1000");
    assert_eq!((p.motd.as_str(), p.max_players, p.white_list), ("你好 world", 3, true));
    assert!(server.player_list().using_whitelist, "白名单没有开");

    // 用起来也是这些值
    let (status, _) = query(&mut server, Line::Quic, &mut []).unwrap();
    assert_eq!(status.description, Component::literal("你好 world"));
    assert_eq!(status.players.unwrap().max, 3);
    assert_eq!(key(&refused(&mut server, Line::Quic, "Alice")), "multiplayer.disconnect.not_whitelisted");
}

/// 能力 dedicated-server / 需求「配置文件」 / 场景「坏值用默认」
#[test]
fn bad_values_fall_back_to_defaults() {
    let dir = TempDir::with("max-players=很多\nwhite-list=maybe");
    let mut server = dir.start();
    assert_eq!(server.properties().max_players, 20);
    assert!(!server.properties().white_list);
    assert!(!server.player_list().using_whitelist);
    let log = server.log_lines();
    assert_eq!(log.iter().filter(|l| l.contains("max-players")).count(), 1, "要有一行说 max-players 不对：{log:#?}");
}

/// 能力 dedicated-server / 需求「配置文件」 / 场景「不认识的键保留」
#[test]
fn unknown_keys_are_kept() {
    let dir = TempDir::with("some-mod-key=abc");
    let _server = dir.start();
    let text = dir.read("server.properties");
    let lines = check_layout(&text);
    for want in ["some-mod-key=abc", "motd=A Minecraft Server", "max-players=20"] {
        assert!(lines.contains(&want), "没有 {want}：\n{text}");
    }
}

// ---------------------------------------------------------------- 名单文件

/// 能力 dedicated-server / 需求「名单文件」 / 场景「首次启动生成」
#[test]
fn first_start_creates_empty_lists() {
    let dir = TempDir::with("");
    let _server = dir.start();
    for name in LISTS {
        assert_eq!(dir.list(name), Vec::<Value>::new(), "{name}");
    }
}

const OPS_JSON: &str = r#"[
  {
    "uuid": "8667ba71-b85a-4004-af54-457a9734eed7",
    "name": "Steve",
    "level": 4,
    "bypassesPlayerLimit": true
  }
]"#;

const WHITELIST_JSON: &str = r#"[
  {
    "uuid": "ec561538-f3fd-461d-aff5-086b22154bce",
    "name": "Alex"
  }
]"#;

const BANNED_PLAYERS_JSON: &str = r#"[
  {
    "uuid": "069a79f4-44e9-4726-a5be-fca90e38aaf5",
    "name": "Notch",
    "created": "2026-12-01 10:00:00 +0800",
    "source": "Server",
    "expires": "forever",
    "reason": "刷屏"
  }
]"#;

const BANNED_IPS_JSON: &str = r#"[
  {
    "ip": "192.0.2.7",
    "created": "2026-12-02 03:04:05 +0000",
    "source": "Steve",
    "expires": "2099-01-01 00:00:00 +0000",
    "reason": "Banned by an operator."
  }
]"#;

fn profile(uuid: &str, name: &str) -> GameProfile {
    GameProfile { id: uuid.parse().unwrap(), name: name.into(), properties: Vec::new() }
}

/// 能力 dedicated-server / 需求「名单文件」 / 场景「读原版写出的文件」
#[test]
fn reads_vanilla_lists() {
    let dir = TempDir::with("");
    for (name, text) in LISTS.into_iter().zip([OPS_JSON, WHITELIST_JSON, BANNED_PLAYERS_JSON, BANNED_IPS_JSON]) {
        dir.write(name, text);
    }
    let server = dir.start();
    let lists = server.player_list();

    let [op] = lists.ops.entries() else { panic!("管理员要有一条：{:?}", lists.ops.entries()) };
    assert_eq!(op.user, profile("8667ba71-b85a-4004-af54-457a9734eed7", "Steve"));
    assert_eq!((op.level, op.bypasses_player_limit), (4, true));

    let [white] = lists.whitelist.entries() else { panic!("白名单要有一条：{:?}", lists.whitelist.entries()) };
    assert_eq!(white.user, profile("ec561538-f3fd-461d-aff5-086b22154bce", "Alex"));

    // 时间戳用 GNU date 独立算过
    let [banned] = lists.bans.entries() else { panic!("玩家封禁要有一条：{:?}", lists.bans.entries()) };
    assert_eq!(banned.user, profile("069a79f4-44e9-4726-a5be-fca90e38aaf5", "Notch"));
    assert_eq!(banned.ban.created, Date(1_796_090_400));
    assert_eq!(banned.ban.source, "Server");
    assert_eq!(banned.ban.expires, None, "forever 是永久");
    assert_eq!(banned.ban.reason.as_deref(), Some("刷屏"));

    let [ip] = lists.ip_bans.entries() else { panic!("IP 封禁要有一条：{:?}", lists.ip_bans.entries()) };
    assert_eq!(ip.ip, "192.0.2.7");
    assert_eq!(ip.ban.created, Date(1_796_180_645));
    assert_eq!(ip.ban.source, "Steve");
    assert_eq!(ip.ban.expires, Some(Date(4_070_908_800)));
    assert_eq!(ip.ban.reason.as_deref(), Some("Banned by an operator."));
}

/// 一个条目有哪些字段，按名字排。
fn fields(entry: &Value) -> Vec<&str> {
    let mut names: Vec<&str> = entry.as_object().expect("条目不是对象").keys().map(String::as_str).collect();
    names.sort_unstable();
    names
}

/// 照 `yyyy-MM-dd HH:mm:ss Z` 逐个字符核对。
fn is_vanilla_date(s: &str) -> bool {
    let pattern = "dddd-dd-dd dd:dd:dd zdddd";
    s.len() == pattern.len()
        && s.bytes().zip(pattern.bytes()).all(|(c, p)| match p {
            b'd' => c.is_ascii_digit(),
            b'z' => c == b'+' || c == b'-',
            p => c == p,
        })
}

/// 能力 dedicated-server / 需求「名单文件」 / 场景「改了就存」
#[test]
fn changes_are_saved_at_once() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let (alice, bob, carol) = (GameProfile::offline("Alice"), GameProfile::offline("Bob"), GameProfile::offline("Carol"));
    let until = tomorrow();
    let before = Date::now();
    assert!(server.player_list_mut().whitelist.add(UserWhiteListEntry { user: alice.clone() }));
    ban_player(&mut server, "Bob", None);
    ban_player(&mut server, "Carol", Some(until));
    let after = Date::now();

    // 服务器还开着就读
    assert!(server.running());
    let whitelist = dir.list("whitelist.json");
    assert_eq!(whitelist.len(), 1, "{whitelist:?}");
    assert_eq!(fields(&whitelist[0]), ["name", "uuid"]);
    assert_eq!(whitelist[0]["uuid"], alice.id.to_string());
    assert_eq!(whitelist[0]["name"], "Alice");

    let bans = dir.list("banned-players.json");
    assert_eq!(bans.len(), 2, "{bans:?}");
    for (user, expires) in [(&bob, None), (&carol, Some(until))] {
        let entry = bans.iter().find(|e| e["name"] == user.name.as_str()).unwrap_or_else(|| panic!("没有 {}", user.name));
        assert_eq!(fields(entry), ["created", "expires", "name", "reason", "source", "uuid"]);
        assert_eq!(entry["uuid"], user.id.to_string());
        assert_eq!(entry["source"], "Server");
        assert_eq!(entry["reason"], "刷屏");
        let created = entry["created"].as_str().unwrap();
        assert!(is_vanilla_date(created), "日期格式不对：{created}");
        let created = Date::parse(created).unwrap();
        assert!((before..=after).contains(&created), "开始时间不是现在：{created:?}");
        let written = entry["expires"].as_str().unwrap();
        match expires {
            None => assert_eq!(written, "forever"),
            Some(date) => {
                assert!(is_vanilla_date(written), "日期格式不对：{written}");
                assert_eq!(Date::parse(written), Some(date));
            }
        }
    }
}

/// 能力 dedicated-server / 需求「名单文件」 / 场景「过期的封禁不算」
#[test]
fn expired_ban_does_not_count() {
    let dir = TempDir::with("");
    let alice = Uuid::offline_player("Alice");
    dir.write(
        "banned-players.json",
        &format!(
            r#"[{{"uuid": "{alice}", "name": "Alice", "created": "2020-01-01 00:00:00 +0000",
                "source": "Server", "expires": "2020-01-02 00:00:00 +0000", "reason": "刷屏"}}]"#
        ),
    );
    let mut server = dir.start();
    let _alice = admitted(&mut server, Line::Quic, "Alice");
    assert_eq!(online(&server), ["Alice"]);
}

/// 能力 dedicated-server / 需求「名单文件」 / 场景「坏文件不让服务器起不来」
#[test]
fn broken_list_does_not_stop_the_server() {
    const BROKEN: &str = "这不是 JSON {{{";
    let dir = TempDir::with("");
    dir.write("ops.json", BROKEN);
    let mut server = dir.start();
    assert!(server.running());
    assert!(server.player_list().ops.is_empty(), "管理员名单要是空的");
    let log = server.log_lines();
    assert!(log.iter().any(|l| l.contains("ops.json")), "日志里要说明：{log:#?}");

    // 规格没有定备份叫什么，只要求原来的内容还在
    let kept = std::fs::read_dir(&dir.0).unwrap().any(|f| {
        let path = f.unwrap().path();
        path.file_name().is_some_and(|n| n != "ops.json") && std::fs::read(&path).is_ok_and(|b| b == BROKEN.as_bytes())
    });
    assert!(kept, "没有留下原文件的备份");
    let _alice = admitted(&mut server, Line::Quic, "Alice");
}

// ---------------------------------------------------------------- 登录检查

/// 能力 dedicated-server / 需求「登录检查」 / 场景「被封禁的玩家」
#[test]
fn banned_player_is_refused() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    ban_player(&mut server, "Alice", None);
    for line in LINES {
        let reason = refused(&mut server, line, "Alice");
        assert_eq!(key(&reason), "multiplayer.disconnect.banned.reason", "{line:?}");
        assert_eq!(reason.args(), literals(&["刷屏"]), "{line:?}");
        assert_eq!(reason.parts().len(), 1, "永久封禁没有到期时间：{reason}");
    }
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「限时封禁带到期时间」
#[test]
fn temporary_ban_tells_when_it_expires() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    ban_player(&mut server, "Alice", Some(Date(4_070_908_800)));
    let reason = refused(&mut server, Line::Quic, "Alice");
    assert_eq!(key(&reason), "multiplayer.disconnect.banned.reason");
    let [_, expiration] = reason.parts() else { panic!("要有两段：{reason}") };
    assert_eq!(key(expiration), "multiplayer.disconnect.banned.expiration");
    let [date] = expiration.args() else { panic!("到期时间要有一个参数：{expiration}") };
    // 时区由实现定，换到哪个时区都在这两天里
    let date = date.to_string();
    assert!(date.starts_with("2099-01-01") || date.starts_with("2098-12-31"), "到期时间不对：{date}");
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「不在白名单」
#[test]
fn not_whitelisted_is_refused() {
    let dir = TempDir::with("white-list=true");
    let mut server = dir.start();
    server.player_list_mut().whitelist.add(UserWhiteListEntry { user: GameProfile::offline("Alice") });
    assert_eq!(key(&refused(&mut server, Line::Quic, "Bob")), "multiplayer.disconnect.not_whitelisted");
    // 在名单里的能进
    let _alice = admitted(&mut server, Line::Quic, "Alice");
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「管理员不用在白名单」
#[test]
fn op_does_not_need_the_whitelist() {
    let dir = TempDir::with("white-list=true");
    let mut server = dir.start();
    add_op(&mut server, "Bob", false);
    assert!(server.player_list().whitelist.is_empty());
    let _bob = admitted(&mut server, Line::Quic, "Bob");
    assert_eq!(online(&server), ["Bob"]);
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「IP 被封禁」
#[test]
fn banned_ip_is_refused() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    ban_localhost(&mut server);
    for (line, name) in [(Line::Quic, "Alice"), (Line::Ws, "Bob")] {
        let reason = refused(&mut server, line, name);
        assert_eq!(key(&reason), "multiplayer.disconnect.banned_ip.reason", "{line:?}");
        assert_eq!(reason.args(), literals(&["刷屏"]), "{line:?}");
    }
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「次序」
#[test]
fn player_ban_comes_first() {
    let dir = TempDir::with("white-list=true");
    let mut server = dir.start();
    ban_player(&mut server, "Alice", None);
    ban_localhost(&mut server);
    assert_eq!(key(&refused(&mut server, Line::Quic, "Alice")), "multiplayer.disconnect.banned.reason");
    // 需求里的次序：玩家封禁以后是白名单，再是 IP 封禁
    assert_eq!(key(&refused(&mut server, Line::Quic, "Bob")), "multiplayer.disconnect.not_whitelisted");
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「满员」
#[test]
fn full_server_refuses() {
    let dir = TempDir::with("max-players=1");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    let reason = refused(&mut server, Line::Ws, "Bob");
    assert_eq!(key(&reason), "multiplayer.disconnect.server_full");
    step(&mut server, &mut [&mut alice]);
    assert_eq!((online(&server), &alice.reason), (vec!["Alice".to_owned()], &None));
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「管理员绕过满员」
#[test]
fn op_bypasses_the_player_limit() {
    let dir = TempDir::with("max-players=1");
    let mut server = dir.start();
    add_op(&mut server, "Bob", true);
    add_op(&mut server, "Carol", false);
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    // 管理员没有 `bypassesPlayerLimit` 的照样进不来
    assert_eq!(key(&refused(&mut server, Line::Quic, "Carol")), "multiplayer.disconnect.server_full");
    let mut bob = Client::connect(&server, Line::Quic, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    assert_eq!(online(&server), ["Alice", "Bob"]);
}

/// 能力 dedicated-server / 需求「登录检查」 / 场景「同名后来者踢掉先来的」
#[test]
fn same_name_kicks_the_earlier_one() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    for (first, second) in [(Line::Quic, Line::Ws), (Line::Ws, Line::Quic)] {
        let mut old = admitted(&mut server, first, "Alice");
        let mut new = Client::connect(&server, second, "Alice");
        wait(&mut server, &mut [&mut old, &mut new], "先来的断开、后来的进游戏", |_, c| {
            assert_eq!(c[1].reason, None, "后来的被断开了");
            c[0].reason.is_some() && c[1].joined()
        });
        assert_eq!(key(old.reason.as_ref().unwrap()), "multiplayer.disconnect.duplicate_login");

        settle(&mut server, &mut [&mut new], millis(300));
        assert_eq!(new.reason, None, "后来的要留在游戏里");
        assert_eq!(online(&server), ["Alice"], "在线的只有一个 Alice");

        // 走掉，换个方向再来一遍
        new.inner.disconnect(Component::literal("走了"));
        wait(&mut server, &mut [], "服务器上没有人", |s, _| s.online().is_empty());
    }
}

// ---------------------------------------------------------------- 两种线路

/// 能力 dedicated-server / 需求「两种线路」 / 场景「各连一个」
#[test]
fn quic_and_websocket_share_one_server() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    wait(&mut server, &mut [&mut alice, &mut bob], "两人的玩家列表里都有两个人", |_, c| {
        c.iter().all(|c| c.player_list() == ["Alice", "Bob"])
    });
    assert_ne!(alice.login().unwrap().player_id, bob.login().unwrap().player_id, "实体编号要不同");
    for c in [&alice, &bob] {
        assert!(c.login().unwrap().common_player_spawn_info.is_flat, "`level-type` 是超平坦，`login` 里要说");
    }
}

/// 一条线路前面的中继。
enum Relay {
    Udp(UdpRelay),
    Tcp(TcpRelay),
}

impl Relay {
    fn start(server: &DedicatedServer, line: Line, conditions: Conditions) -> Relay {
        let target = addr(server, line);
        match line {
            Line::Quic => Relay::Udp(UdpRelay::start(target, conditions).unwrap()),
            Line::Ws => Relay::Tcp(TcpRelay::start(target, conditions).unwrap()),
        }
    }

    fn addr(&self) -> SocketAddr {
        match self {
            Relay::Udp(r) => r.addr(),
            Relay::Tcp(r) => r.addr(),
        }
    }

    fn set_blackhole(&self, on: bool) {
        match self {
            Relay::Udp(r) => r.set_blackhole(on),
            Relay::Tcp(r) => r.set_blackhole(on),
        }
    }
}

/// 单程 100 毫秒延迟、5% 丢包。
fn bad_network() -> Conditions {
    Conditions { delay: millis(100), loss: 0.05, ..Default::default() }
}

/// 能力 dedicated-server / 需求「两种线路」 / 场景「坏网络上也能进」
#[test]
fn login_works_on_a_bad_network() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let relays = LINES.map(|line| Relay::start(&server, line, bad_network()));
    let start = Instant::now();
    let [quic, ws] = [dial(Line::Quic, relays[0].addr()), dial(Line::Ws, relays[1].addr())];
    let mut alice = Client::new(finish(quic), "Alice");
    let mut bob = Client::new(finish(ws), "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    let took = start.elapsed();
    assert!(took <= secs(15), "两人都进游戏用了 {took:?}");
}

/// 能力 dedicated-server / 需求「两种线路」 / 场景「关掉一种」
#[test]
fn websocket_can_be_turned_off() {
    let dir = TempDir::with("rmc-websocket-port=-1");
    let mut server = dir.start();
    assert_eq!(server.ws_addr(), None);
    assert!(server.quic_addr().is_some());
    let _alice = admitted(&mut server, Line::Quic, "Alice");
}

/// 不管地址，只认这一个指纹。每次启动端口都不同，按地址记的认不出是同一个服务器。
struct OnlyPin(Fingerprint);

impl PinStore for OnlyPin {
    fn get(&self, _: &str) -> Option<Fingerprint> {
        Some(self.0)
    }

    fn put(&self, _: &str, _: Fingerprint) {}
}

/// 能力 dedicated-server / 需求「两种线路」 / 场景「身份不变」
#[test]
fn identity_survives_a_restart() {
    let dir = TempDir::with("");
    let first = dir.start();
    let fingerprint = first.fingerprint();
    drop(first);
    let pinned = || ServerAuth::Pinned(Arc::new(OnlyPin(fingerprint.parse().unwrap())));

    let mut second = dir.start();
    assert_eq!(second.fingerprint(), fingerprint);
    let connection = finish(dial_with(Line::Quic, addr(&second, Line::Quic), pinned()));
    let mut alice = Client::new(connection, "Alice");
    join(&mut second, &mut [&mut alice]);

    // 别的目录是另一个身份，固定着这个指纹的客户端连不上：说明上面真的核对过
    let elsewhere = TempDir::with("");
    let other = elsewhere.start();
    assert_ne!(other.fingerprint(), fingerprint);
    let result = dial_with(Line::Quic, addr(&other, Line::Quic), pinned()).wait_timeout(LONG + secs(5));
    assert!(result.expect("连接一直没有结果").is_err(), "指纹不对也连上了");
}

// ---------------------------------------------------------------- 加入、离开和聊天

/// 能力 dedicated-server / 需求「加入、离开和聊天」 / 场景「加入的广播」
#[test]
fn joining_is_broadcast() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    assert!(!alice.player_list().contains(&"Bob".to_owned()));
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    wait(&mut server, &mut [&mut alice, &mut bob], "Alice 知道 Bob 来了", |_, c| {
        c[0].player_list() == ["Alice", "Bob"] && c[0].heard("multiplayer.player.joined", &["Bob"])
    });
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」 / 场景「离开的广播」
#[test]
fn leaving_is_broadcast() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    bob.inner.disconnect(Component::literal("走了"));
    wait(&mut server, &mut [&mut alice], "Alice 知道 Bob 走了", |_, c| c[0].saw_leave("Bob"));
    assert_eq!(alice.player_list(), ["Alice"]);
    assert_eq!(online(&server), ["Alice"]);
    assert_eq!(alice.reason, None);
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」 / 场景「聊天」
#[test]
fn chat_reaches_everyone() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    alice.chat("你好");
    wait(&mut server, &mut [&mut alice, &mut bob], "两人都收到聊天", |_, c| {
        c.iter().all(|c| c.heard("chat.type.text", &["Alice", "你好"]))
    });
    settle(&mut server, &mut [&mut alice, &mut bob], millis(300));
    for c in [&alice, &bob] {
        assert_eq!(c.messages("chat.type.text").len(), 1, "一句只发一次");
    }
}

/// 日志里 INFO 的各行，去掉前面的时间和线程。
fn log_texts(log: &[String]) -> Vec<&str> {
    log.iter().filter_map(|l| l.split_once("] [Server thread/INFO]: ")).map(|(_, text)| text).collect()
}

/// 日志里说给所有人的话，带着前缀：系统消息和聊天。
fn said_in_log(log: &[String]) -> Vec<&str> {
    let said = |t: &&str| t.starts_with("System chat:") || t.starts_with("[Not Secure]");
    log_texts(log).into_iter().filter(said).collect()
}

/// 日志是给人看的，说话、进出和断开的原因不能露出语言键。
#[track_caller]
fn assert_no_raw_keys(log: &[String]) {
    let raw: Vec<&String> = log.iter().filter(|l| l.contains("chat.type.") || l.contains("multiplayer.")).collect();
    assert!(raw.is_empty(), "日志里露出了语言键：{raw:#?}");
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」：进出和聊天在日志里各一行，写成字。
/// 前缀照 26.3 `MinecraftServer.sendSystemMessage`、`logChatMessage`（没签名的）
#[test]
fn joins_chat_and_leaves_are_logged_as_text() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    bob.chat("你好");
    wait(&mut server, &mut [&mut alice, &mut bob], "两人都收到聊天", |_, c| {
        c.iter().all(|c| c.heard("chat.type.text", &["Bob", "你好"]))
    });
    alice.inner.disconnect(Component::literal("走了"));
    wait(&mut server, &mut [&mut bob], "Bob 知道 Alice 走了", |_, c| c[0].saw_leave("Alice"));

    let log = server.log_lines();
    let want = ["System chat: Alice加入了游戏", "System chat: Bob加入了游戏", "[Not Secure] <Bob> 你好", "System chat: Alice退出了游戏"];
    assert_eq!(said_in_log(&log), want, "{log:#?}");
    assert_no_raw_keys(&log);
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」：聊天里像占位符、像语言键的字，日志里照打的写
#[test]
fn chat_is_logged_as_typed() {
    const SAID: [&str; 3] = ["%s {} chat.type.text", "%1$s %% %d {0}", "chat.type.text"];
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut bob = admitted(&mut server, Line::Quic, "Bob");
    server.log_lines();
    SAID.iter().for_each(|s| bob.chat(s));
    wait(&mut server, &mut [&mut bob], "Bob 收到自己说的", |_, c| c[0].messages("chat.type.text").len() >= SAID.len());
    let log = server.log_lines();
    assert_eq!(said_in_log(&log), SAID.map(|s| format!("[Not Secure] <Bob> {s}")), "{log:#?}");
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」：控制台的 `say` 是聊天，没签名（26.3 `SayCommand`）
#[test]
fn console_say_is_logged_as_chat() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    server.log_lines();
    server.execute_console("say 你好");
    let log = server.log_lines();
    assert_eq!(said_in_log(&log), ["[Not Secure] [Server] 你好"], "{log:#?}");
    assert_no_raw_keys(&log);
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」/ 场景「函数里说的话进日志」：不是谁直接执行的，手边没有服务器也要记
#[test]
fn say_in_functions_is_logged() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    // 启动以后才放：`load` 启动时也跑一次，那一次没记的会混进下面要看的几行里
    write_pack(
        &dir,
        &[
            ("data/minecraft/tags/function/load.json", r#"{"values":["t:load"]}"#),
            ("data/t/function/load.mcfunction", "say 装好了\nschedule function t:later 2t\n"),
            ("data/t/function/later.mcfunction", "say 过了两刻\n"),
        ],
    );
    server.log_lines();
    server.execute_console("reload");
    wait(&mut server, &mut [&mut alice], "Alice 听到两句", |_, c| c[0].messages("chat.type.announcement").len() >= 2);
    settle(&mut server, &mut [&mut alice], millis(200));
    let log = server.log_lines();
    let said: Vec<_> = said_in_log(&log).into_iter().filter(|l| l.starts_with("[Not Secure]")).collect();
    assert_eq!(said, ["[Not Secure] [Server] 装好了", "[Not Secure] [Server] 过了两刻"], "{log:#?}");
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」/ 场景「函数里的进度和掷点进日志」
/// （26.3 `PlayerAdvancements.award`、`RandomCommand.randomSample`；`tellraw` 只发给收的人，不记）
#[test]
fn advancements_and_rolls_in_functions_are_logged() {
    let dir = TempDir::with("");
    write_pack(
        &dir,
        &[
            (
                "data/t/advancement/a.json",
                r#"{"display":{"icon":{"id":"minecraft:diamond"},"title":"头一个","description":"x","background":"minecraft:gui/x"},"criteria":{"x":{"trigger":"minecraft:impossible"}},"rewards":{"function":"t:reward"}}"#,
            ),
            ("data/t/function/reward.mcfunction", "say 领奖\n"),
            ("data/t/function/all.mcfunction", "tellraw @a \"悄悄话\"\nrandom roll 1..2\nadvancement grant @a only t:a\n"),
        ],
    );
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    server.log_lines();
    server.execute_console("schedule function t:all 2t");
    wait(&mut server, &mut [&mut alice], "Alice 听到领奖和进度", |_, c| {
        !c[0].messages("chat.type.announcement").is_empty() && !c[0].messages("chat.type.advancement.task").is_empty()
    });
    settle(&mut server, &mut [&mut alice], millis(200));
    let log = server.log_lines();
    let said = said_in_log(&log);
    let times = |line: &str| said.iter().filter(|l| **l == line).count();
    let rolls = times("System chat: Server 掷出了 1（1 到 2）") + times("System chat: Server 掷出了 2（1 到 2）");
    let counts = (rolls, times("[Not Secure] [Alice] 领奖"), times("System chat: Alice 取得了进度 [头一个]"));
    assert_eq!(counts, (1, 1, 1), "{log:#?}");
    assert_eq!(said.len(), 3, "tellraw 不记：{log:#?}");
}

/// 在世界里放一个数据包，服务器启动或者 `reload` 时读。
fn write_pack(dir: &TempDir, files: &[(&str, &str)]) {
    let mcmeta = ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#);
    for (path, text) in files.iter().chain([&mcmeta]) {
        let file = dir.path("world/datapacks/rmc-test").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」/ 场景「死亡消息进日志」（26.3 `ServerPlayer.die`）
#[test]
fn deaths_are_logged() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    server.log_lines();
    server.execute_console("kill Alice");
    wait(&mut server, &mut [&mut alice, &mut bob], "两人都看到 Alice 死了", |_, c| c.iter().all(|c| c.heard(KILLED, &["Alice"])));
    let log = server.log_lines();
    assert_eq!(said_in_log(&log), ["System chat: Alice被杀死了"], "几个人看到都只记一行：{log:#?}");

    server.execute_console("gamerule show_death_messages false");
    server.execute_console("kill Bob");
    settle(&mut server, &mut [&mut alice, &mut bob], millis(300));
    let log = server.log_lines();
    assert!(!person_alive(&server, "Bob"), "前提：Bob 死了");
    assert!(said_in_log(&log).is_empty(), "规则关着不说，也不记：{log:#?}");
}

const KILLED: &str = "death.attack.genericKill";

fn person_alive(server: &DedicatedServer, name: &str) -> bool {
    let g = server.game();
    let id = g.ids().into_iter().find(|id| g.name_of(*id) == name).unwrap_or_else(|| panic!("{name} 不在"));
    g.body_of(id).unwrap().alive()
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」/ 场景「停服前的死亡消息也进日志」
#[test]
fn death_right_before_stopping_is_logged() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let _alice = admitted(&mut server, Line::Quic, "Alice");
    server.log_lines();
    server.execute_console("kill Alice");
    server.halt();
    let log = server.log_lines();
    let deaths = said_in_log(&log).into_iter().filter(|l| *l == "System chat: Alice被杀死了").count();
    assert_eq!(deaths, 1, "{log:#?}");
}

/// 能力 player-state / 需求「死亡」/ 场景「队伍里的死亡消息」：不是说给所有人的，不进日志
/// （26.3 `ServerPlayer.die`、`PlayerList.broadcastSystemToTeam`、`broadcastSystemToAllExceptTeam`）
#[test]
fn team_death_messages_reach_only_some_and_are_not_logged() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    let mut carol = Client::connect(&server, Line::Quic, "Carol");
    join(&mut server, &mut [&mut alice, &mut bob, &mut carol]);
    server.execute_console("team add r");
    server.execute_console("team join r Alice");
    server.execute_console("team join r Bob");
    server.log_lines();
    // 队伍的设置、谁死、Alice Bob Carol 各听到没有
    for (sight, dead, heard) in [
        ("hideForOtherTeams", "Alice", [false, true, false]),
        ("hideForOwnTeam", "Bob", [false, false, true]),
        ("never", "Carol", [false, false, false]),
    ] {
        server.execute_console(&format!("team modify r deathMessageVisibility {sight}"));
        if dead == "Carol" {
            server.execute_console("team join r Carol");
        }
        server.execute_console(&format!("kill {dead}"));
        settle(&mut server, &mut [&mut alice, &mut bob, &mut carol], millis(300));
        assert!(!person_alive(&server, dead), "前提：{dead} 死了");
        assert_eq!([&alice, &bob, &carol].map(|c| c.heard(KILLED, &[dead])), heard, "{sight}");
    }
    let log = server.log_lines();
    assert!(said_in_log(&log).is_empty(), "{log:#?}");
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」：玩家的 `/me` 是聊天，没签名（26.3 `EmoteCommands`），人再多也只记一行
#[test]
fn emote_is_logged_as_chat() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    server.log_lines();
    alice.command("me 挥挥手");
    wait(&mut server, &mut [&mut alice, &mut bob], "两人都看到 /me", |_, c| {
        c.iter().all(|c| !c.messages("chat.type.emote").is_empty())
    });
    let log = server.log_lines();
    assert_eq!(said_in_log(&log), ["[Not Secure] * Alice 挥挥手"], "{log:#?}");
    assert_no_raw_keys(&log);
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」：玩家执行管理命令，告诉管理员的那行是系统消息
/// （26.3 `CommandSourceStack.broadcastToAdmins`）
#[test]
fn admin_notice_is_logged_as_a_system_message() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    add_op(&mut server, "Alice", false);
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);
    server.log_lines();
    alice.command("op Bob");
    wait(&mut server, &mut [&mut alice, &mut bob], "Alice 收到反馈", |_, c| !c[0].messages("commands.op.success").is_empty());
    let log = server.log_lines();
    assert_eq!(said_in_log(&log), ["System chat: [Alice: Bob 成了管理员]"], "{log:#?}");
    assert_no_raw_keys(&log);
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」：没写原因的踢出，日志里的原因是字
#[test]
fn default_kick_reason_is_logged_as_text() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    server.log_lines();
    server.execute_console("kick Alice");
    let reason = wait_disconnected(&mut server, &mut alice, "Alice 被踢");
    assert_eq!(key(&reason), "multiplayer.disconnect.kicked", "前提：用的是默认的原因");
    wait(&mut server, &mut [], "服务器知道她走了", |s, _| s.online().is_empty());

    let log = server.log_lines();
    let about: Vec<&str> = log_texts(&log).into_iter().filter(|t| t.contains("Alice")).collect();
    assert_eq!(about, ["Alice 断开：被管理员踢出", "System chat: Alice退出了游戏"], "{log:#?}");
    assert_no_raw_keys(&log);
}

/// 能力 dedicated-server / 需求「登录检查」：封禁没写原因的来登录，日志里说没让他进来，原因是字
#[test]
fn default_ban_reason_is_logged_as_text() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let entry = UserBanListEntry { user: GameProfile::offline("Alice"), ban: BanDetails::new(Some("Server"), None, None) };
    assert!(server.player_list_mut().bans.add(entry));
    server.log_lines();
    let reason = refused(&mut server, Line::Quic, "Alice");
    assert_eq!(key(&reason), "multiplayer.disconnect.banned.reason", "前提：是因为封禁");

    let log = server.log_lines();
    let about: Vec<&str> = log_texts(&log).into_iter().filter(|t| t.contains("Alice")).collect();
    // 外面那句怎么说没有定，只要求默认的原因写成了字
    assert!(matches!(about[..], [line] if line.contains("被管理员封禁")), "要正好一行，说清原因：{log:#?}");
    assert_no_raw_keys(&log);
}

/// 能力 dedicated-server / 需求「加入、离开和聊天」 / 场景「坏网络上的聊天不丢不乱」
#[test]
fn chat_on_a_bad_network_is_complete_and_in_order() {
    // 一口气说 20 句，照原版会当成刷屏踢掉（server-limits）；这里看的是线路
    let dir = TempDir::with("chat-spam-threshold-seconds=0");
    let mut server = dir.start();
    let relays = LINES.map(|line| Relay::start(&server, line, bad_network()));
    let [quic, ws] = [dial(Line::Quic, relays[0].addr()), dial(Line::Ws, relays[1].addr())];
    let mut alice = Client::new(finish(quic), "Alice");
    let mut bob = Client::new(finish(ws), "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);

    let said: Vec<String> = (1..=20).map(|n| format!("第 {n} 句")).collect();
    said.iter().for_each(|s| alice.chat(s));
    wait(&mut server, &mut [&mut alice, &mut bob], "Bob 收到 20 句", |_, c| {
        c[1].messages("chat.type.text").len() >= said.len()
    });
    settle(&mut server, &mut [&mut alice, &mut bob], millis(500));
    let want: Vec<_> = said.iter().map(|s| literals(&["Alice", s.as_str()])).collect();
    assert_eq!(bob.messages("chat.type.text"), want);
}

// ---------------------------------------------------------------- 超时

/// 能力 dedicated-server / 需求「超时」 / 场景「不答保活」
#[test]
fn unanswered_keep_alive_times_out() {
    let dir = TempDir::with("");
    // 读超时放得很长，起作用的只有保活。保活不能太短：机器忙时 Bob 也可能来不及答
    let timeouts = Timeouts { keep_alive: secs(3), read: secs(600), ..Default::default() };
    let mut server = dir.start_with(Tuning { timeouts, ..Default::default() });
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");
    join(&mut server, &mut [&mut alice, &mut bob]);

    // 不再推进 Alice：线路还通着，但没有人处理收到的包
    wait(&mut server, &mut [&mut bob], "Bob 知道 Alice 走了", |_, c| c[0].saw_leave("Alice"));
    assert_eq!(online(&server), ["Bob"]);
    assert_eq!(bob.reason, None, "照常回答的不该被踢");

    alice.wait("Alice 看到断开的原因", |c| c.reason.is_some());
    assert_eq!(key(alice.reason.as_ref().unwrap()), "disconnect.timeout");
}

/// 能力 dedicated-server / 需求「超时」 / 场景「线路断了」
#[test]
fn dead_line_counts_as_leaving() {
    for line in LINES {
        let dir = TempDir::with("");
        // 保活放得很长，起作用的只有读超时
        let timeouts = Timeouts { keep_alive: secs(600), read: secs(5), ..Default::default() };
        let mut server = dir.start_with(Tuning { timeouts, ..Default::default() });
        let relay = Relay::start(&server, line, Conditions::default());
        let mut alice = Client::new(finish(dial(line, relay.addr())), "Alice");
        let mut bob = Client::connect(&server, line, "Bob");
        join(&mut server, &mut [&mut alice, &mut bob]);

        relay.set_blackhole(true);
        // 服务端要一直收到 Bob 的包，不然他也会读超时
        let mut next = Instant::now();
        wait(&mut server, &mut [&mut alice, &mut bob], "Bob 知道 Alice 走了", |_, c| {
            assert_eq!(c[1].reason, None, "{line:?}：Bob 的线路是好的");
            if Instant::now() >= next {
                c[1].chat("还在");
                next = Instant::now() + millis(200);
            }
            c[1].saw_leave("Alice")
        });
        assert_eq!(online(&server), ["Bob"], "{line:?}");
    }
}

/// 能力 dedicated-server / 需求「超时」 / 场景「空闲太久」
#[test]
fn idle_player_is_kicked() {
    let limit = secs(1);
    let dir = TempDir::with("");
    let mut server = dir.start_with(Tuning { idle_timeout: Some(limit), ..Default::default() });
    let mut alice = Client::connect(&server, Line::Quic, "Alice");
    let mut bob = Client::connect(&server, Line::Ws, "Bob");

    let mut next = Instant::now();
    // 每 200 毫秒说一句，从进游戏起
    let mut talk = |bob: &Client| {
        if bob.joined() && bob.reason.is_none() && Instant::now() >= next {
            bob.chat("在");
            next = Instant::now() + millis(200);
        }
    };
    // Alice 进游戏的那一刻之前的时间，所以量出来的空闲时间只会偏长
    let mut last_absent = Instant::now();
    let mut before_tick = Instant::now();
    wait(&mut server, &mut [&mut alice, &mut bob], "Alice 被踢", |s, c| {
        talk(&*c[1]);
        if !c[0].joined() && !online(s).contains(&"Alice".to_owned()) {
            last_absent = before_tick;
        }
        before_tick = Instant::now();
        c[0].reason.is_some()
    });
    let idle = last_absent.elapsed();
    assert!(alice.joined(), "Alice 没进过游戏：{:?}", alice.reason);
    assert_eq!(key(alice.reason.as_ref().unwrap()), "multiplayer.disconnect.idling");
    assert!(idle >= limit, "只空闲了 {idle:?} 就被踢了");

    // Bob 一直在说话，再过两个时限也还在
    let end = Instant::now() + limit * 2;
    wait(&mut server, &mut [&mut bob], "再过两个时限", |_, c| {
        talk(&*c[0]);
        assert_eq!(c[0].reason, None, "Bob 不该被踢");
        Instant::now() >= end
    });
    assert_eq!(online(&server), ["Bob"]);
}

/// 能力 dedicated-server / 需求「超时」 / 场景「不设空闲时限」
#[test]
fn no_idle_limit_never_kicks() {
    let dir = TempDir::with("player-idle-timeout=0");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    settle(&mut server, &mut [&mut alice], secs(3));
    assert_eq!(alice.reason, None);
    assert_eq!(online(&server), ["Alice"]);
}

// ---------------------------------------------------------------- 状态

/// 能力 dedicated-server / 需求「状态」 / 场景「查到说明和人数」
#[test]
fn status_shows_motd_and_players() {
    let dir = TempDir::with("motd=测试服\nmax-players=5");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    for line in LINES {
        let (status, _) = query(&mut server, line, &mut [&mut alice]).unwrap_or_else(|e| panic!("{line:?}：{e}"));
        assert_eq!(status.description, Component::literal("测试服"), "{line:?}");
        let players = status.players.expect("要有玩家信息");
        assert_eq!((players.max, players.online), (5, 1), "{line:?}");
        assert_eq!(players.sample, [GameProfile::offline("Alice")], "{line:?}");
    }
    assert_eq!(online(&server), ["Alice"], "查状态不算进游戏");
}

/// 能力 dedicated-server / 需求「状态」 / 场景「藏起在线玩家」
#[test]
fn status_can_hide_players() {
    let dir = TempDir::with("hide-online-players=true");
    let mut server = dir.start();
    let mut alice = admitted(&mut server, Line::Quic, "Alice");
    let (status, _) = query(&mut server, Line::Quic, &mut [&mut alice]).unwrap();
    let players = status.players.expect("人数照给");
    assert_eq!(players.online, 1);
    assert_eq!(players.sample, Vec::<GameProfile>::new());
}

/// 能力 dedicated-server / 需求「状态」 / 场景「关掉状态」
#[test]
fn status_can_be_turned_off() {
    let dir = TempDir::with("enable-status=false");
    let mut server = dir.start();
    for line in LINES {
        let result = query(&mut server, line, &mut []);
        assert!(result.is_err(), "{line:?}：关掉了还回答：{result:?}");
    }
    let _alice = admitted(&mut server, Line::Quic, "Alice");
}

/// 一张真的 PNG：8 位灰度，不压缩。照 PNG 规范手写，免得为它引入依赖。
fn png(width: u32, height: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(name);
        out.extend(data);
        let crc = out[start..].iter().fold(!0u32, |crc, b| {
            (0..8).fold(crc ^ *b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 })
        });
        out.extend((!crc).to_be_bytes());
    }
    // 每行前面一个字节是过滤方式，0 是不过滤
    let row: Vec<u8> = std::iter::once(0).chain((0..width).map(|x| x as u8)).collect();
    let raw = row.repeat(height as usize);
    let len = u16::try_from(raw.len()).expect("只写一个不压缩的块，放不下");
    let mut zlib: Vec<u8> = vec![0x78, 0x01, 1];
    zlib.extend(len.to_le_bytes());
    zlib.extend((!len).to_le_bytes());
    zlib.extend(&raw);
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| {
        let a = (a + *v as u32) % 65521;
        (a, (a + b) % 65521)
    });
    zlib.extend((b << 16 | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header: Vec<u8> = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 0, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// 日志里说到图标的警告。
fn icon_warnings(server: &mut DedicatedServer) -> Vec<String> {
    let log = server.log_lines();
    log.into_iter().filter(|l| l.contains("WARN") && l.contains("server-icon.png")).collect()
}

/// 能力 dedicated-server / 需求「状态」 / 场景「服务器图标」
#[test]
fn status_carries_the_server_icon() {
    let dir = TempDir::with("");
    let icon = png(64, 64);
    std::fs::write(dir.path("server-icon.png"), &icon).unwrap();
    let mut server = dir.start();
    assert_eq!(icon_warnings(&mut server), Vec::<String>::new());
    for line in LINES {
        let (status, _) = query(&mut server, line, &mut []).unwrap_or_else(|e| panic!("{line:?}：{e}"));
        assert!(status.favicon.is_some_and(|f| f[..] == icon[..]), "{line:?}：图标要和文件一样");
    }
}

/// 能力 dedicated-server / 需求「状态」 / 场景「没有图标」
#[test]
fn no_icon_is_not_a_problem() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    assert_eq!(icon_warnings(&mut server), Vec::<String>::new());
    let (status, _) = query(&mut server, Line::Quic, &mut []).unwrap();
    assert_eq!(status.favicon, None);
}

/// 能力 dedicated-server / 需求「状态」 / 场景「图标不能用」
#[test]
fn unusable_icon_is_left_out_with_a_warning() {
    let good = png(64, 64);
    let cases = [
        ("不是 PNG", b"GIF89a, long enough to hold a whole PNG header".to_vec()),
        ("空的", Vec::new()),
        ("截断在宽高中间", good[..20].to_vec()),
        ("太小", png(32, 32)),
        ("太大", png(128, 128)),
        ("宽不对", png(65, 64)),
        ("高不对", png(64, 63)),
    ];
    for (what, bytes) in cases {
        let dir = TempDir::with("");
        std::fs::write(dir.path("server-icon.png"), bytes).unwrap();
        let mut server = dir.start();
        let warnings = icon_warnings(&mut server);
        assert_eq!(warnings.len(), 1, "{what}：日志里要有一行警告：{warnings:?}");
        let (status, _) = query(&mut server, Line::Quic, &mut []).unwrap_or_else(|e| panic!("{what}：{e}"));
        assert_eq!(status.favicon, None, "{what}");
    }
}

// ---------------------------------------------------------------- 控制台和关闭

/// 控制台的输入：收到什么读到什么，发送的一端丢掉了就是输入关了。
struct ConsoleInput(Receiver<&'static str>);

impl Read for ConsoleInput {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Ok(text) = self.0.recv() else { return Ok(0) };
        // 外面套着 `BufReader`，缓冲比一行长得多
        buf[..text.len()].copy_from_slice(text.as_bytes());
        Ok(text.len())
    }
}

/// 丢掉时输入 `stop`：客户端线程中途出错时，`run` 也能停下，不会一直卡着。
struct StopOnDrop(Sender<&'static str>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send("stop\n");
    }
}

/// 能力 dedicated-server / 需求「控制台和关闭」 / 场景「stop」
#[test]
fn stop_shuts_down_cleanly() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    server.player_list_mut().whitelist.add(UserWhiteListEntry { user: GameProfile::offline("Bob") });
    // 删掉以后又出现，说明关的时候存过名单
    std::fs::remove_file(dir.path("whitelist.json")).unwrap();

    let (input, received) = channel();
    let quic = addr(&server, Line::Quic);
    let playing = std::thread::spawn(move || {
        let stop = StopOnDrop(input);
        let mut alice = Client::new(finish(dial(Line::Quic, quic)), "Alice");
        alice.wait("Alice 进游戏", Client::joined);
        assert_eq!(alice.reason, None);
        drop(stop);
        alice.wait("Alice 被断开", |c| c.reason.is_some());
        alice.reason.unwrap()
    });
    let code = server.run(Some(Console::new(BufReader::new(ConsoleInput(received)))));
    let reason = playing.join().expect("客户端线程出错了");
    assert_eq!(key(&reason), "multiplayer.disconnect.server_shutdown");
    assert_eq!(code, 0);
    assert!(!server.running());
    let whitelist = dir.list("whitelist.json");
    assert_eq!(whitelist.len(), 1, "{whitelist:?}");
    assert_eq!(whitelist[0]["name"], "Bob");
}

/// 能力 dedicated-server / 需求「控制台和关闭」 / 场景「不认识的命令」
#[test]
fn unknown_command_is_reported() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let out = server.execute_console("foo");
    let [line] = out.as_slice() else { panic!("要正好一行：{out:?}") };
    assert!(line.contains("不认识") && line.contains("foo"), "{line}");
    assert!(server.running());
    let _alice = admitted(&mut server, Line::Quic, "Alice");
}

/// 自己起的服务器程序，丢掉时结束它。
struct ServerProcess {
    child: Child,
    lines: Receiver<String>,
}

impl ServerProcess {
    fn start(dir: &Path, stdin: Stdio) -> ServerProcess {
        let mut child = Command::new(env!("CARGO_BIN_EXE_server"))
            .arg(dir)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .spawn()
            .expect("服务器程序起不来");
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        // 一直读到关，管道不会堵住服务器
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        ServerProcess { child, lines }
    }

    /// 从日志里读到 QUIC 的地址。
    fn quic_addr(&self) -> SocketAddr {
        let end = Instant::now() + LONG;
        let mut seen = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(line) = self.lines.recv_timeout(left) else { panic!("日志里没有 QUIC 的地址：{seen:#?}") };
            if let Some((_, rest)) = line.split_once("QUIC 听 ") {
                let text = rest.split('，').next().unwrap();
                return text.trim().parse().unwrap_or_else(|e| panic!("地址读不懂：{line}：{e}"));
            }
            seen.push(line);
        }
    }

    /// 等它自己退出，返回退出码。
    fn wait_exit(&mut self) -> Option<i32> {
        let end = Instant::now() + LONG;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.code();
            }
            assert!(Instant::now() < end, "服务器程序一直没有退出");
            std::thread::sleep(millis(10));
        }
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        // 已经退出的话什么也不做
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 能力 dedicated-server / 需求「控制台和关闭」 / 场景「输入关了不退出」
///
/// 服务器程序装着默认的模组，两边模组一样才进得去（net-id-tables）。模组要在碰方块表之前装，这个进程里别的测试
/// 已经碰过了，所以客户端是再起一次测试程序。
#[test]
fn closed_input_does_not_stop_the_program() {
    const CHILD: &str = "RMC_TEST_CLOSED_INPUT_CLIENT";
    if let Ok(addr) = std::env::var(CHILD) {
        let dir = TempDir::with("");
        let hooks = Arc::new(modload::start(&[], &sim::hooks::Env { rules_dir: dir.path("rules") }).expect("模组装得上"));
        let payloads = server::payloads::client_registry(&hooks, |_, _| {}).expect("模组消息登记得上");
        let mut alice = Client::with(finish(dial(Line::Quic, addr.parse().unwrap())), "Alice", Protocols::game(payloads).unwrap());
        alice.wait("Alice 进游戏", Client::joined);
        let end = Instant::now() + secs(1);
        alice.wait("再过一秒", |_| Instant::now() >= end);
        assert_eq!(alice.reason, None);
        return;
    }
    let dir = TempDir::with("");
    let mut process = ServerProcess::start(&dir.0, Stdio::null());
    let module = module_path!().split_once("::").expect("在模块里").1;
    let out = Command::new(std::env::current_exe().unwrap())
        .args([format!("{module}::closed_input_does_not_stop_the_program").as_str(), "--exact", "--test-threads=1"])
        .env(CHILD, process.quic_addr().to_string())
        .output()
        .expect("起不了客户端的进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && stdout.contains("1 passed"), "客户端那个进程：\n{stdout}\n{stderr}");
    assert!(process.child.try_wait().unwrap().is_none(), "服务器自己退出了");
}

/// 能力 dedicated-server / 需求「控制台和关闭」 / 场景「程序能起能停」
///
/// 目录里先放一份只写了地址、端口和白名单的配置，免得默认端口和开着的服务器撞。
#[test]
fn program_starts_and_stops() {
    let dir = TempDir::with("");
    let mut process = ServerProcess::start(&dir.0, Stdio::piped());
    // 留着不关：让它停的要是 `stop`，不是输入关了
    let mut stdin = process.child.stdin.take().unwrap();
    stdin.write_all(b"stop\n").unwrap();
    stdin.flush().unwrap();
    assert_eq!(process.wait_exit(), Some(0));
    drop(stdin);
    for name in LISTS.into_iter().chain(["server.properties", "rmc-identity.pem"]) {
        assert!(dir.path(name).is_file(), "没有 {name}");
    }
}

/// 能力 dedicated-server / 需求「挑自带的模组」：带着 `more` 起服务器程序，执行 `commands` 再停，返回退出码和说过的话。
fn run_with(more: &[&str], commands: &str) -> (Option<i32>, String) {
    run_in(&TempDir::with(""), more, commands)
}

/// 同 [`run_with`]，目录另给。
fn run_in(dir: &TempDir, more: &[&str], commands: &str) -> (Option<i32>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_server"))
        .arg(&dir.0)
        .args(more)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("服务器程序起不来");
    // 参数不对时它已经退出，写不进去
    let _ = write!(child.stdin.take().unwrap(), "{commands}\nstop\n");
    let out = child.wait_with_output().expect("等进程");
    (out.status.code(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// 问它认不认识驯鹿（`betteranimalsplus`）。不认识这种生物时整条命令读不懂，后面的 say 不会执行。
const ASK: &str = "execute unless entity @e[type=betteranimalsplus:reindeer] run say rmc-known";

/// 读不懂的那句会带着原来的命令，后面标着 `<--[`，不算说过。
fn known(said: &str) -> bool {
    said.lines().any(|l| l.contains("rmc-known") && !l.contains("<--["))
}

/// 能力 dedicated-server / 需求「挑自带的模组」 / 场景「按目录装」
///
/// 目录里没有时不认识，见下一个测试不带 `--mods` 的那次。模组文件是真的，装进真的服务器程序。
#[test]
fn mods_folder_picks_the_mods() {
    let run = |files: &[(&str, &[u8])]| {
        let dir = TempDir::with("");
        std::fs::create_dir(dir.path("mods")).unwrap();
        for (name, bytes) in files {
            std::fs::write(dir.path("mods").join(name), bytes).unwrap();
        }
        run_in(&dir, &[], ASK)
    };
    let real = mod_file("betteranimalsplus");
    // 引擎的编号改掉一位，就是给别的版本编的
    let mut other = real.clone();
    let at = other.windows(8).position(|w| w == b"\nengine=").expect("模组文件里有说明书") + 8;
    other[at] = if other[at] == b'0' { b'1' } else { b'0' };
    let (good, bad, both) = std::thread::scope(|s| {
        let good = s.spawn(|| run(&[("betteranimalsplus.dll", &real)]));
        let bad = s.spawn(|| run(&[("betteranimalsplus.dll", &other)]));
        // 一个模组文件连着另一个
        let both = run(&[("corn_delight.dll", &mod_file("corn_delight")), ("farmersdelight.dll", &mod_file("farmersdelight"))]);
        (good.join().unwrap(), bad.join().unwrap(), both)
    });
    assert!(good.0 == Some(0) && known(&good.1), "放了模组文件还不认识：{good:?}");
    assert!(bad.0 == Some(0) && !known(&bad.1) && bad.1.contains("同一次编译"), "别的版本的应不装、照常启动：{bad:?}");
    assert!(both.0 == Some(0) && both.1.contains("farmersdelight、corn_delight"), "两个都应装上：{both:?}");
}

/// cargo 编在服务器程序旁边的真的模组文件。
fn mod_file(id: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_BIN_EXE_server")).with_file_name(format!("{id}.dll"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("读不了 {}：{e}", path.display()))
}

/// 能力 dedicated-server / 需求「挑自带的模组」 / 场景「装上默认不装的」
#[test]
fn mods_argument_adds_an_optional_mod() {
    let (with, without) = std::thread::scope(|s| {
        let with = s.spawn(|| run_with(&["--mods", "betteranimalsplus"], ASK));
        let without = run_with(&[], ASK);
        (with.join().unwrap(), without)
    });
    assert!(with.0 == Some(0) && known(&with.1), "装了还不认识：{with:?}");
    assert!(without.0 == Some(0) && !known(&without.1) && without.1.contains("<--["), "没装也认识：{without:?}");
}

/// 能力 dedicated-server / 需求「挑自带的模组」 / 场景「写错了」
#[test]
fn bad_mods_argument_stops_the_program() {
    let (code, said) = run_with(&["--mods", "rmc_no_such_mod"], "");
    assert!(code.is_some_and(|c| c != 0) && said.contains("rmc_no_such_mod"), "{code:?} {said}");
    let (code, said) = run_with(&["--mods"], "");
    assert!(code.is_some_and(|c| c != 0) && said.contains("--mods"), "{code:?} {said}");
}
