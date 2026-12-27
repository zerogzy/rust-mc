//! 能力 commands-admin 的场景测试（openspec 变更 commands-admin）：在临时目录起真的服务器，用真的 QUIC
//! 客户端连，从控制台和玩家两边执行管理命令。只用回环地址，端口由系统分配。
//!
//! 单人那边的场景（「单人没有」「权限等级」、kick 的「单人游戏」）在 `sim` 的同名文件里。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use account::fake::{FakeProfile, FakeServer};
use account::{Api, Joiner, Secret};
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::{ClientboundSystemChat, ServerboundChat, ServerboundChatCommand};
use protocol::game::commands::ClientboundTransfer;
use protocol::game::entity::ClientboundEntityEvent;
use protocol::game::login::ClientboundLogin;
use protocol::{
    ClientConnection, ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols, Received, Uuid,
};
use serde_json::Value;
use server::lists::{BanDetails, IpBanListEntry, UserBanListEntry, UserWhiteListEntry};
use server::{DedicatedServer, Tuning, WorldSetup};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);

const UNKNOWN_COMMAND: &str = "command.unknown.command";

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

// ---------------------------------------------------------------- 临时目录

/// 服务器的启动目录，丢掉时删掉。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    /// 写好 `server.properties`：只听回环、端口由系统分配、关着白名单、超平坦（没有官方 jar 只开得了它）；
    /// 视距取最小的，少加载些用不着的；`extra` 里写了的键以它为准。
    fn with(extra: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-admin-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let dir = TempDir(path);

        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in ["server-ip=127.0.0.1", "server-port=0", "rmc-websocket-port=-1", "white-list=false", "level-type=minecraft:flat", "view-distance=2"] {
            if !extra.lines().any(|l| key(l) == key(line)) {
                text.push_str(line);
                text.push('\n');
            }
        }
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

    /// 名单文件里应当正好有一条，返回它。
    fn only(&self, name: &str) -> Value {
        let entries = self.list(name);
        assert_eq!(entries.len(), 1, "{name}：{entries:?}");
        entries.into_iter().next().unwrap()
    }

    fn assert_property(&self, line: &str) {
        let text = self.read("server.properties");
        assert!(text.lines().any(|l| l == line), "没有 {line}：\n{text}");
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
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

// ---------------------------------------------------------------- 客户端

/// 栅栏消息的开头，见 [`fence`]。
const FENCE: &str = "rmc-fence-";

/// 一个客户端，和它收到的东西。
struct Client {
    inner: ClientConnection,
    name: String,
    /// 到了游戏阶段。
    playing: bool,
    /// 按次序收到的游戏包，成包的拆开。
    packets: Vec<Received>,
    /// 断开的原因。
    reason: Option<Component>,
}

impl Client {
    fn connect(server: &DedicatedServer, mut options: ClientOptions, name: &str) -> Client {
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address =
            Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: String::new() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
        let connection = result.unwrap_or_else(|e| panic!("连不上：{e}"));
        // 客户端自己的读超时放长，免得和服务端给的原因分不清
        options.timeouts.read = Duration::from_secs(600);
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Client { inner, name: name.into(), playing: false, packets: Vec::new(), reason: None }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, playing, packets, reason, .. } = self;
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

    /// 从第 `from` 个包起的系统消息，按次序；进出的广播和栅栏不算。
    fn messages(&self, from: usize) -> Vec<Component> {
        let all = self.packets[from..].iter().filter_map(|p| p.get::<ClientboundSystemChat>());
        let ours = all.map(|m| &m.content).filter(|c| {
            !c.key().is_some_and(|k| k.starts_with("multiplayer.player.")) && !c.to_string().contains(FENCE)
        });
        ours.cloned().collect()
    }

    fn heard_fence(&self, fence: &str) -> bool {
        let all = self.packets.iter().filter_map(|p| p.get::<ClientboundSystemChat>());
        // 聊天的那种外面套着 `chat.type.text`
        all.map(|m| &m.content).any(|c| *c == Component::literal(fence) || c.args().contains(&Component::literal(fence)))
    }

    /// 说自己的 `entity_event` 的事件号，按次序，含进来时的那一次。
    fn own_events(&self) -> Vec<u8> {
        let Some(id) = self.login().map(|l| l.player_id) else { return Vec::new() };
        let all = self.packets.iter().filter_map(|p| p.get::<ClientboundEntityEvent>());
        all.filter(|e| e.entity_id == id).map(|e| e.event_id).collect()
    }

    fn transfers(&self) -> Vec<(&str, i32)> {
        self.packets.iter().filter_map(|p| p.get::<ClientboundTransfer>()).map(|t| (t.host.as_str(), t.port)).collect()
    }

    fn command(&self, command: &str) {
        let packet = ServerboundChatCommand { command: command.into() };
        self.inner.send(packet).unwrap_or_else(|e| panic!("命令发不出去：{e}"));
    }
}

// ---------------------------------------------------------------- 推进

/// 轮流推进服务器和客户端，直到条件成立。
fn wait(
    server: &mut DedicatedServer,
    clients: &mut [Client],
    what: &str,
    mut done: impl FnMut(&DedicatedServer, &[Client]) -> bool,
) {
    let end = Instant::now() + LONG;
    loop {
        if server.running() {
            server.tick();
        }
        clients.iter_mut().for_each(Client::step);
        if done(server, clients) {
            return;
        }
        if Instant::now() >= end {
            let reasons: Vec<_> = clients.iter().map(|c| (&c.name, &c.reason)).collect();
            panic!("等不到：{what}\n各客户端的断开原因：{reasons:?}\n服务器日志：{:#?}", server.log_lines());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 等这些客户端都进了游戏。
fn join(server: &mut DedicatedServer, clients: &mut [Client]) {
    wait(server, clients, "都进了游戏", |_, clients| {
        for c in clients {
            assert_eq!(c.reason, None, "{} 没进游戏就断开了", c.name);
        }
        clients.iter().all(Client::joined)
    });
}

/// 这些人用离线模式进游戏。
fn enter<const N: usize>(server: &mut DedicatedServer, names: [&str; N]) -> [Client; N] {
    let mut clients = names.map(|name| Client::connect(server, ClientOptions::new(name), name));
    join(server, &mut clients);
    clients
}

/// 连上来登录一次，应当被拒绝，返回原因。
fn refused(server: &mut DedicatedServer, name: &str) -> Component {
    let mut client = [Client::connect(server, ClientOptions::new(name), name)];
    wait(server, &mut client, &format!("{name} 登录被拒绝"), |_, c| c[0].reason.is_some());
    let [client] = client;
    assert!(!client.joined(), "{name} 进了游戏");
    client.reason.unwrap()
}

/// 等第 `who` 个客户端被断开、服务器也知道他走了，返回原因。
fn kicked(server: &mut DedicatedServer, clients: &mut [Client], who: usize) -> Component {
    let what = format!("{} 被断开", clients[who].name);
    wait(server, clients, &what, |s, c| {
        c[who].reason.is_some() && !online(s).contains(&c[who].name)
    });
    clients[who].reason.clone().unwrap()
}

/// 自己走掉，等服务器知道。
fn leave(server: &mut DedicatedServer, mut client: Client) {
    client.inner.disconnect(Component::literal("走了"));
    wait(server, &mut [], "服务器知道他走了", |s, _| !online(s).contains(&client.name));
}

/// 每次不同的一句话。同一条线路上的消息不乱序：收到它，排在它前面的就都收到了。
fn fence() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("{FENCE}{}.", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// 等第 `who` 个客户端说的一句话回到他自己那里：他早先发的都处理过了，回音也都到了。
fn round_trip(server: &mut DedicatedServer, clients: &mut [Client], who: usize) {
    let fence = fence();
    let packet = ServerboundChat { message: fence.clone(), time_stamp: 0 };
    clients[who].inner.send(packet).unwrap_or_else(|e| panic!("聊天发不出去：{e}"));
    wait(server, clients, "说的话回来", |_, c| c[who].heard_fence(&fence));
}

/// 服务器再给所有人发一句，等都收到：到现在为止没有人被断开，该收到的消息都收到了。
fn all_still_here(server: &mut DedicatedServer, clients: &mut [Client]) {
    let fence = fence();
    server.broadcast(Component::literal(fence.as_str()));
    wait(server, clients, "都还收得到消息", |_, c| c.iter().all(|c| c.heard_fence(&fence)));
    let mut names: Vec<_> = clients.iter().map(|c| c.name.clone()).collect();
    names.sort();
    assert_eq!(online(server), names);
    for c in clients {
        assert_eq!(c.reason, None, "{} 断开了", c.name);
    }
}

/// 第 `who` 个客户端发一条命令，返回他收到的全部反馈。
fn run(server: &mut DedicatedServer, clients: &mut [Client], who: usize, command: &str) -> Vec<Component> {
    // 早先的消息可能还在路上
    round_trip(server, clients, who);
    let from = clients[who].packets.len();
    clients[who].command(command);
    round_trip(server, clients, who);
    clients[who].messages(from)
}

/// 依次发几条命令，每条应当正好收到一条反馈，键依次是这些。
fn assert_replies(server: &mut DedicatedServer, clients: &mut [Client], who: usize, steps: &[(&str, &str)]) {
    for (command, want) in steps {
        assert_eq!(keys(&run(server, clients, who, command)), [*want], "{command}");
    }
}

/// 解析出错：一条说错在哪，一条指出位置。
fn assert_parse_error(out: &[Component], want: &str) {
    assert_eq!(out.len(), 2, "要有两条：{out:?}");
    assert_eq!(out[0].key(), Some(want), "{out:?}");
}

/// 控制台执行，应当正好输出一行。
fn console_line(server: &mut DedicatedServer, command: &str) -> String {
    let out = server.execute_console(command);
    let [line] = out.as_slice() else { panic!("{command} 要正好输出一行：{out:?}") };
    line.clone()
}

/// 在线的人的名字，按名字排。
fn online(server: &DedicatedServer) -> Vec<String> {
    let mut names: Vec<String> = server.online().into_iter().map(|p| p.name).collect();
    names.sort();
    names
}

/// 各条消息的语言键，没有的写原文。
fn keys(messages: &[Component]) -> Vec<String> {
    messages.iter().map(|c| c.key().map_or_else(|| c.to_string(), str::to_owned)).collect()
}

fn args(message: &Component) -> Vec<String> {
    message.args().iter().map(Component::to_string).collect()
}

fn key(reason: &Component) -> &str {
    reason.key().unwrap_or_else(|| panic!("没有语言键：{reason}"))
}

// ---------------------------------------------------------------- 名单的辅助

fn op(server: &mut DedicatedServer, name: &str, level: u8) {
    server.player_list_mut().op(&GameProfile::offline(name), level);
}

/// 开一个服务器，4 级管理员 Bob 在线。
fn with_admin_bob(dir: &TempDir) -> (DedicatedServer, [Client; 1]) {
    let mut server = dir.start();
    op(&mut server, "Bob", 4);
    let bob = enter(&mut server, ["Bob"]);
    (server, bob)
}

fn ban_ip(server: &mut DedicatedServer, ip: &str, reason: &str) {
    let entry = IpBanListEntry { ip: ip.into(), ban: BanDetails::new(Some("Server"), None, Some(reason)) };
    assert!(server.player_list_mut().ip_bans.add(entry));
}

/// 进来过再走的 Alice，名字缓存里有她；离线模式下没进来过的按小写的名字算 UUID。
fn alice_was_here(server: &mut DedicatedServer) {
    let [alice] = enter(server, ["Alice"]);
    leave(server, alice);
}

fn offline_id(name: &str) -> String {
    Uuid::offline_player(name).to_string()
}

// ---------------------------------------------------------------- 在哪里注册

/// 能力 commands-admin / 需求「在哪里注册」 / 场景「不是管理员的玩家」
#[test]
fn ordinary_player_cannot_ban() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    assert!(server.player_list().ops.is_empty());
    assert_parse_error(&run(&mut server, &mut clients, 0, "ban Bob"), UNKNOWN_COMMAND);
    assert!(server.player_list().bans.is_empty());
    assert_eq!(dir.list("banned-players.json"), Vec::<Value>::new());
    all_still_here(&mut server, &mut clients);
}

/// 能力 commands-admin / 需求「在哪里注册」 / 场景「管理员玩家」
#[test]
fn admin_player_can_ban() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    assert_replies(&mut server, &mut clients, 0, &[("ban Bob", "commands.ban.success")]);
    let ban = dir.only("banned-players.json");
    assert_eq!(ban["uuid"], offline_id("Bob"));
    assert_eq!(ban["source"], "Alice");
    assert_eq!(key(&kicked(&mut server, &mut clients, 1)), "multiplayer.disconnect.banned");
}

/// 能力 commands-admin / 需求「在哪里注册」 / 场景「等级不够」
#[test]
fn level_three_cannot_stop() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 3);
    let mut alice = enter(&mut server, ["Alice"]);
    // 3 级的命令能用，说明等级确实是 3
    assert_replies(&mut server, &mut alice, 0, &[("banlist", "commands.banlist.none")]);
    assert_parse_error(&run(&mut server, &mut alice, 0, "stop"), UNKNOWN_COMMAND);
    assert!(server.running());
    all_still_here(&mut server, &mut alice);
}

// ---------------------------------------------------------------- ban

/// 能力 commands-admin / 需求「ban 命令」 / 场景「封禁在线的人」
#[test]
fn banning_an_online_player() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = enter(&mut server, ["Alice"]);
    let out = server.execute_console("ban Alice 刷屏");
    assert!(out.iter().any(|l| l.contains("Alice") && l.contains("刷屏")), "{out:?}");

    let ban = dir.only("banned-players.json");
    assert_eq!(ban["uuid"], offline_id("Alice"));
    assert_eq!(ban["name"], "Alice");
    assert_eq!(ban["source"], "Server");
    assert_eq!(ban["expires"], "forever");
    assert_eq!(ban["reason"], "刷屏");

    assert_eq!(key(&kicked(&mut server, &mut alice, 0)), "multiplayer.disconnect.banned");
    let reason = refused(&mut server, "Alice");
    assert_eq!(key(&reason), "multiplayer.disconnect.banned.reason");
    assert_eq!(args(&reason), ["刷屏"]);
}

/// 能力 commands-admin / 需求「ban 命令」 / 场景「不写原因」
#[test]
fn ban_without_a_reason() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    alice_was_here(&mut server);
    server.execute_console("ban Alice");
    let ban = dir.only("banned-players.json");
    assert_eq!(ban["name"], "Alice");
    assert_eq!(ban.get("reason"), None);

    let out = run(&mut server, &mut bob, 0, "banlist");
    assert_eq!(keys(&out), ["commands.banlist.list", "commands.banlist.entry"]);
    assert_eq!(args(&out[1]), ["Alice", "Server", "multiplayer.disconnect.banned.reason.default"]);
}

/// 能力 commands-admin / 需求「ban 命令」 / 场景「已经封了」
#[test]
fn banning_twice_fails() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    alice_was_here(&mut server);
    server.execute_console("ban Alice 刷屏");
    assert_eq!(dir.only("banned-players.json")["uuid"], offline_id("Alice"));
    let before = dir.read("banned-players.json");
    assert_replies(&mut server, &mut bob, 0, &[("ban Alice", "commands.ban.failed")]);
    assert_eq!(dir.read("banned-players.json"), before);
}

/// 能力 commands-admin / 需求「ban 命令」 / 场景「选择器」
#[test]
fn ban_takes_a_selector() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    server.execute_console("ban @a");
    for who in 0..2 {
        assert_eq!(key(&kicked(&mut server, &mut clients, who)), "multiplayer.disconnect.banned");
    }
    let bans = dir.list("banned-players.json");
    assert_eq!(bans.len(), 2, "{bans:?}");
    for name in ["Alice", "Bob"] {
        assert!(bans.iter().any(|b| b["uuid"] == offline_id(name) && b["name"] == name), "没有 {name}：{bans:?}");
    }
}

/// 能力 commands-admin / 需求「ban 命令」 / 场景「能选到非玩家的选择器」
///
/// 控制台的输出是中文，看不到语言键；键由管理员玩家发同一条命令来看。
#[test]
fn ban_refuses_entity_selectors() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    console_line(&mut server, "ban @e");
    assert_parse_error(&run(&mut server, &mut bob, 0, "ban @e"), "argument.player.entities");
    assert_eq!(dir.list("banned-players.json"), Vec::<Value>::new());
    all_still_here(&mut server, &mut bob);
}

// ---------------------------------------------------------------- ban-ip

/// 能力 commands-admin / 需求「ban-ip 命令」 / 场景「按地址」
#[test]
fn ban_ip_by_address() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    let out = server.execute_console("ban-ip 127.0.0.1 滥用");
    assert!(
        out.iter().any(|l| l.contains('2') && l.contains("Alice") && l.contains("Bob")),
        "要说影响了 2 人和是谁：{out:?}"
    );
    let ban = dir.only("banned-ips.json");
    assert_eq!(ban["ip"], "127.0.0.1");
    assert_eq!(ban["reason"], "滥用");
    for who in 0..2 {
        assert_eq!(key(&kicked(&mut server, &mut clients, who)), "multiplayer.disconnect.ip_banned");
    }
}

/// 能力 commands-admin / 需求「ban-ip 命令」 / 场景「按玩家」
#[test]
fn ban_ip_by_player() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = enter(&mut server, ["Alice"]);
    server.execute_console("ban-ip alice");
    assert_eq!(dir.only("banned-ips.json")["ip"], "127.0.0.1");
    assert_eq!(key(&kicked(&mut server, &mut alice, 0)), "multiplayer.disconnect.ip_banned");
}

/// 能力 commands-admin / 需求「ban-ip 命令」 / 场景「不是地址也没有这个玩家」
#[test]
fn ban_ip_needs_an_address_or_a_player() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    assert_replies(&mut server, &mut bob, 0, &[("ban-ip nobody", "commands.banip.invalid")]);
    assert_eq!(dir.list("banned-ips.json"), Vec::<Value>::new());
}

/// 能力 commands-admin / 需求「ban-ip 命令」 / 场景「已经封了」
#[test]
fn banning_an_ip_twice_fails() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    ban_ip(&mut server, "10.0.0.1", "滥用");
    assert_replies(&mut server, &mut bob, 0, &[("ban-ip 10.0.0.1", "commands.banip.failed")]);
}

// ---------------------------------------------------------------- banlist

/// 能力 commands-admin / 需求「banlist 命令」 / 场景「空的」
#[test]
fn empty_banlist() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    assert_replies(&mut server, &mut bob, 0, &[("banlist", "commands.banlist.none")]);
}

/// 能力 commands-admin / 需求「banlist 命令」 / 场景「列出来」
#[test]
fn banlist_shows_players_then_ips() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    let user = GameProfile::offline("Alice");
    let ban = BanDetails::new(Some("Server"), None, Some("刷屏"));
    assert!(server.player_list_mut().bans.add(UserBanListEntry { user, ban }));
    ban_ip(&mut server, "10.0.0.1", "滥用");

    let player = ["Alice", "Server", "刷屏"];
    let ip = ["10.0.0.1", "Server", "滥用"];
    let cases = [("banlist", vec![player, ip]), ("banlist players", vec![player]), ("banlist ips", vec![ip])];
    for (command, want) in cases {
        let out = run(&mut server, &mut bob, 0, command);
        let [list, entries @ ..] = out.as_slice() else { panic!("{command} 没有反馈") };
        assert_eq!(key(list), "commands.banlist.list", "{command}");
        assert_eq!(args(list), [want.len().to_string()], "{command}");
        assert!(entries.iter().all(|e| e.key() == Some("commands.banlist.entry")), "{command}：{entries:?}");
        assert_eq!(entries.iter().map(args).collect::<Vec<_>>(), want, "{command}");
    }
}

/// 能力 commands-admin / 需求「banlist 命令」 / 场景「多余的参数」
#[test]
fn banlist_rejects_other_arguments() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    assert_parse_error(&run(&mut server, &mut bob, 0, "banlist nothing"), "command.unknown.argument");
}

// ---------------------------------------------------------------- pardon、pardon-ip

/// 能力 commands-admin / 需求「pardon 和 pardon-ip 命令」 / 场景「解封玩家」
#[test]
fn pardoned_player_can_log_in() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    alice_was_here(&mut server);
    server.execute_console("ban Alice");
    assert_eq!(key(&refused(&mut server, "Alice")), "multiplayer.disconnect.banned.reason");
    server.execute_console("pardon Alice");
    assert_eq!(dir.list("banned-players.json"), Vec::<Value>::new());
    enter(&mut server, ["Alice"]);
}

/// 能力 commands-admin / 需求「pardon 和 pardon-ip 命令」 / 场景「没有封」
#[test]
fn pardoning_an_unbanned_player_fails() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    alice_was_here(&mut server);
    assert_replies(&mut server, &mut bob, 0, &[("pardon Alice", "commands.pardon.failed")]);
}

/// 能力 commands-admin / 需求「pardon 和 pardon-ip 命令」 / 场景「解封 IP」
#[test]
fn pardoning_an_ip() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    ban_ip(&mut server, "10.0.0.1", "滥用");
    assert_eq!(dir.only("banned-ips.json")["ip"], "10.0.0.1");
    assert_replies(&mut server, &mut bob, 0, &[("pardon-ip 10.0.0.1", "commands.pardonip.success")]);
    assert_eq!(dir.list("banned-ips.json"), Vec::<Value>::new());
}

/// 能力 commands-admin / 需求「pardon 和 pardon-ip 命令」 / 场景「解封 IP 失败」
#[test]
fn pardoning_an_ip_can_fail() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    let steps =
        [("pardon-ip nobody", "commands.pardonip.invalid"), ("pardon-ip 10.0.0.2", "commands.pardonip.failed")];
    assert_replies(&mut server, &mut bob, 0, &steps);
}

// ---------------------------------------------------------------- op、deop

/// 能力 commands-admin / 需求「op 和 deop 命令」 / 场景「升成管理员」
#[test]
fn op_takes_effect_at_once() {
    let dir = TempDir::with("op-permission-level=3");
    let mut server = dir.start();
    let mut alice = enter(&mut server, ["Alice"]);
    // 进来时告诉她是 0 级
    wait(&mut server, &mut alice, "进来时的等级", |_, c| c[0].own_events() == [24]);
    assert_parse_error(&run(&mut server, &mut alice, 0, "banlist"), UNKNOWN_COMMAND);

    server.execute_console("op Alice");
    let entry = dir.only("ops.json");
    assert_eq!(entry["uuid"], offline_id("Alice"));
    assert_eq!(entry["level"], 3);
    wait(&mut server, &mut alice, "新的等级", |_, c| c[0].own_events() == [24, 27]);
    assert_replies(&mut server, &mut alice, 0, &[("banlist", "commands.banlist.none")]);
}

/// 能力 commands-admin / 需求「op 和 deop 命令」 / 场景「已经是管理员」
#[test]
fn op_twice_fails() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    assert_replies(&mut server, &mut bob, 0, &[("op Bob", "commands.op.failed")]);
}

/// 能力 commands-admin / 需求「op 和 deop 命令」 / 场景「收回」
#[test]
fn deop_takes_effect_at_once() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    let mut alice = enter(&mut server, ["Alice"]);
    wait(&mut server, &mut alice, "进来时的等级", |_, c| c[0].own_events() == [28]);
    assert_replies(&mut server, &mut alice, 0, &[("banlist", "commands.banlist.none")]);

    server.execute_console("deop Alice");
    assert_eq!(dir.list("ops.json"), Vec::<Value>::new());
    wait(&mut server, &mut alice, "新的等级", |_, c| c[0].own_events() == [28, 24]);
    assert_parse_error(&run(&mut server, &mut alice, 0, "banlist"), UNKNOWN_COMMAND);
}

/// 能力 commands-admin / 需求「op 和 deop 命令」 / 场景「本来就不是」
#[test]
fn deop_of_a_non_admin_fails() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    alice_was_here(&mut server);
    assert_replies(&mut server, &mut bob, 0, &[("deop Alice", "commands.deop.failed")]);
}

// ---------------------------------------------------------------- kick

/// 能力 commands-admin / 需求「kick 命令」 / 场景「带原因」
#[test]
fn kick_with_a_reason() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    server.execute_console("kick Alice 休息一下");
    assert_eq!(kicked(&mut server, &mut clients, 0), Component::literal("休息一下"));
    all_still_here(&mut server, &mut clients[1..]);
}

/// 能力 commands-admin / 需求「kick 命令」 / 场景「不写原因」
#[test]
fn kick_without_a_reason() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut alice = enter(&mut server, ["Alice"]);
    server.execute_console("kick alice");
    assert_eq!(key(&kicked(&mut server, &mut alice, 0)), "multiplayer.disconnect.kicked");
}

/// 能力 commands-admin / 需求「kick 命令」 / 场景「不在线」
#[test]
fn kicking_someone_offline_fails() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    let out = run(&mut server, &mut bob, 0, "kick Alice");
    assert_eq!(keys(&out).first().map(String::as_str), Some("argument.entity.notfound.player"), "{out:?}");
}

/// 能力 commands-admin / 需求「kick 命令」 / 场景「要看位置的条件」
#[test]
fn kick_by_distance() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Bob", 4);
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    // 还在找落脚点的，找到时会换地方
    wait(&mut server, &mut clients, "两个人都落了脚", |s, _| {
        let g = s.game();
        g.others.len() == 1 && g.spawned && g.others.iter().all(|o| o.spawned)
    });
    // 旁观的不会掉下去
    server.execute_console("gamemode spectator @a");
    server.execute_console("tp Alice 100 80 0");
    server.execute_console("tp Bob 0 80 0");
    let g = server.game();
    let at: Vec<_> = g.ids().into_iter().map(|id| g.body_of(id).expect("应在场").pos).collect();
    assert_eq!(at[0].distance(at[1]), 100.0, "前提：相隔 100 格");

    let out = run(&mut server, &mut clients, 1, "kick @a[distance=1..]");
    assert_eq!(keys(&out), ["commands.kick.success"]);
    assert_eq!(args(&out[0])[0], "Alice");
    assert_eq!(key(&kicked(&mut server, &mut clients, 0)), "multiplayer.disconnect.kicked");
    all_still_here(&mut server, &mut clients[1..]);
}

// ---------------------------------------------------------------- whitelist

/// 能力 commands-admin / 需求「whitelist 命令」 / 场景「开和关」
#[test]
fn whitelist_on_and_off() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    dir.assert_property("white-list=false");
    assert_replies(&mut server, &mut bob, 0, &[("whitelist on", "commands.whitelist.enabled")]);
    dir.assert_property("white-list=true");
    let steps = [
        ("whitelist on", "commands.whitelist.alreadyOn"),
        ("whitelist off", "commands.whitelist.disabled"),
        ("whitelist off", "commands.whitelist.alreadyOff"),
    ];
    assert_replies(&mut server, &mut bob, 0, &steps);
    dir.assert_property("white-list=false");
}

/// 能力 commands-admin / 需求「whitelist 命令」 / 场景「加人和去掉」
#[test]
fn whitelist_add_and_remove() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    let steps = [
        ("whitelist add Bob", "commands.whitelist.add.success"),
        ("whitelist add Bob", "commands.whitelist.add.failed"),
    ];
    assert_replies(&mut server, &mut bob, 0, &steps);
    assert_eq!(dir.only("whitelist.json")["uuid"], offline_id("Bob"));

    let out = run(&mut server, &mut bob, 0, "whitelist list");
    assert_eq!(keys(&out), ["commands.whitelist.list"]);
    assert_eq!(args(&out[0]), ["1", "Bob"]);

    let steps = [
        ("whitelist remove Bob", "commands.whitelist.remove.success"),
        ("whitelist remove Bob", "commands.whitelist.remove.failed"),
        ("whitelist list", "commands.whitelist.none"),
    ];
    assert_replies(&mut server, &mut bob, 0, &steps);
    assert_eq!(dir.list("whitelist.json"), Vec::<Value>::new());
}

/// 能力 commands-admin / 需求「whitelist 命令」 / 场景「重新读文件」
#[test]
fn whitelist_reload_reads_the_file() {
    let dir = TempDir::with("white-list=true");
    let mut server = dir.start();
    dir.write("whitelist.json", &format!(r#"[{{"uuid": "{}", "name": "Alice"}}]"#, offline_id("Alice")));
    // 还没有重新读
    assert_eq!(key(&refused(&mut server, "Alice")), "multiplayer.disconnect.not_whitelisted");
    server.execute_console("whitelist reload");
    enter(&mut server, ["Alice"]);
}

/// 能力 commands-admin / 需求「whitelist 命令」 / 场景「强制执行」
#[test]
fn enforced_whitelist_kicks() {
    let dir = TempDir::with("enforce-whitelist=true");
    let mut server = dir.start();
    let mut alice = enter(&mut server, ["Alice"]);
    server.execute_console("whitelist on");
    assert_eq!(key(&kicked(&mut server, &mut alice, 0)), "multiplayer.disconnect.not_whitelisted");
}

/// 能力 commands-admin / 需求「whitelist 命令」 / 场景「强制执行」：需求里另外三条命令之后也踢
#[test]
fn enforced_whitelist_kicks_after_other_commands() {
    for command in ["whitelist remove Alice", "whitelist reload", "deop Alice"] {
        let dir = TempDir::with("enforce-whitelist=true\nwhite-list=true");
        let mut server = dir.start();
        if command.starts_with("deop") {
            op(&mut server, "Alice", 4);
        } else {
            let user = GameProfile::offline("Alice");
            assert!(server.player_list_mut().whitelist.add(UserWhiteListEntry { user }));
        }
        let mut alice = enter(&mut server, ["Alice"]);
        if command.ends_with("reload") {
            dir.write("whitelist.json", "[]");
        }
        server.execute_console(command);
        assert_eq!(key(&kicked(&mut server, &mut alice, 0)), "multiplayer.disconnect.not_whitelisted", "{command}");
    }
}

/// 能力 commands-admin / 需求「whitelist 命令」 / 场景「不强制执行」
#[test]
fn unenforced_whitelist_does_not_kick() {
    let dir = TempDir::with("enforce-whitelist=false");
    let mut server = dir.start();
    let mut alice = enter(&mut server, ["Alice"]);
    server.execute_console("whitelist on");
    assert!(server.player_list().using_whitelist, "白名单没有开");
    all_still_here(&mut server, &mut alice);
}

// ---------------------------------------------------------------- 存盘

/// 能力 commands-admin / 需求「存盘的命令」 / 场景「存盘」
#[test]
fn save_all_writes_the_lists() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    for command in ["save-all", "save-all flush"] {
        std::fs::remove_file(dir.path("whitelist.json")).unwrap();
        let out = run(&mut server, &mut bob, 0, command);
        assert_eq!(keys(&out), ["commands.save.saving", "commands.save.success"], "{command}");
        assert_eq!(dir.list("whitelist.json"), Vec::<Value>::new(), "{command}");
    }
}

/// 能力 commands-admin / 需求「存盘的命令」 / 场景「存不了」
#[test]
fn save_all_reports_failure() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    std::fs::remove_file(dir.path("whitelist.json")).unwrap();
    std::fs::create_dir(dir.path("whitelist.json")).unwrap();
    let out = run(&mut server, &mut bob, 0, "save-all");
    assert_eq!(keys(&out), ["commands.save.saving", "commands.save.failed"]);
}

/// 能力 commands-admin / 需求「存盘的命令」 / 场景「关和开自动存盘」
#[test]
fn auto_save_can_be_turned_off_and_on() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    let steps = [
        ("save-on", "commands.save.alreadyOn"),
        ("save-off", "commands.save.disabled"),
        ("save-off", "commands.save.alreadyOff"),
        ("save-on", "commands.save.enabled"),
    ];
    assert_replies(&mut server, &mut bob, 0, &steps);
}

// ---------------------------------------------------------------- stop

/// 能力 commands-admin / 需求「stop 命令」 / 场景「玩家停服」
#[test]
fn admin_player_stops_the_server() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    let mut alice = enter(&mut server, ["Alice"]);
    let from = alice[0].packets.len();
    alice[0].command("stop");
    wait(&mut server, &mut alice, "Alice 被断开", |_, c| c[0].reason.is_some());
    assert_eq!(keys(&alice[0].messages(from)), ["commands.stop.stopping"]);
    assert_eq!(key(alice[0].reason.as_ref().unwrap()), "multiplayer.disconnect.server_shutdown");
    assert!(!server.running());
}

/// 能力 commands-admin / 需求「stop 命令」 / 场景「多写了参数」
#[test]
fn stop_takes_no_arguments() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    console_line(&mut server, "stop now");
    // 停服务器可能推迟到这一刻走完：再走几刻，还能进人才算照常运行
    enter(&mut server, ["Alice"]);
    assert!(server.running());
}

// ---------------------------------------------------------------- setidletimeout

/// 能力 commands-admin / 需求「setidletimeout 命令」 / 场景「设置和取消」
#[test]
fn idle_timeout_can_be_set_and_cleared() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    let out = run(&mut server, &mut bob, 0, "setidletimeout 5");
    assert_eq!(keys(&out), ["commands.setidletimeout.success"]);
    assert_eq!(args(&out[0]), ["5"]);
    dir.assert_property("player-idle-timeout=5");
    let clear = [("setidletimeout 0", "commands.setidletimeout.success.disabled")];
    assert_replies(&mut server, &mut bob, 0, &clear);
    dir.assert_property("player-idle-timeout=0");
}

/// 能力 commands-admin / 需求「setidletimeout 命令」 / 场景「取消后不再踢」
#[test]
fn cleared_idle_timeout_does_not_kick() {
    let dir = TempDir::with("");
    let mut server = dir.start_with(Tuning { idle_timeout: Some(Duration::from_secs(1)), ..Default::default() });
    server.execute_console("setidletimeout 0");
    let mut alice = enter(&mut server, ["Alice"]);
    let end = Instant::now() + Duration::from_secs(3);
    wait(&mut server, &mut alice, "过 3 秒", |_, c| {
        assert_eq!(c[0].reason, None, "Alice 不该被踢");
        Instant::now() >= end
    });
    all_still_here(&mut server, &mut alice);
}

/// 能力 commands-admin / 需求「setidletimeout 命令」 / 场景「负数」
#[test]
fn idle_timeout_cannot_be_negative() {
    let dir = TempDir::with("");
    let (mut server, mut bob) = with_admin_bob(&dir);
    assert_parse_error(&run(&mut server, &mut bob, 0, "setidletimeout -1"), "argument.integer.low");
    dir.assert_property("player-idle-timeout=0");
}

// ---------------------------------------------------------------- transfer

/// 能力 commands-admin / 需求「transfer 命令」 / 场景「转走别人」
#[test]
fn transferring_one_player() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    server.execute_console("transfer example.com 25570 Alice");
    // 再给 Bob 发一个别的：他收到的第一个就是它，说明前面那个没有发给他
    server.execute_console("transfer other.example 1 Bob");
    wait(&mut server, &mut clients, "两人都收到 transfer", |_, c| c.iter().all(|c| !c.transfers().is_empty()));
    all_still_here(&mut server, &mut clients);
    assert_eq!(clients[0].transfers(), [("example.com", 25570)]);
    assert_eq!(clients[1].transfers(), [("other.example", 1)]);
}

/// 能力 commands-admin / 需求「transfer 命令」 / 场景「转走自己」
#[test]
fn transferring_oneself() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    let mut alice = enter(&mut server, ["Alice"]);
    let out = run(&mut server, &mut alice, 0, "transfer example.com");
    assert_eq!(keys(&out), ["commands.transfer.success.single"]);
    assert_eq!(args(&out[0]), ["Alice", "example.com", "25565"]);
    wait(&mut server, &mut alice, "收到 transfer", |_, c| !c[0].transfers().is_empty());
    assert_eq!(alice[0].transfers(), [("example.com", 25565)]);
}

/// 能力 commands-admin / 需求「transfer 命令」 / 场景「转走几个」
#[test]
fn transferring_everyone() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Bob", 4);
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    let out = run(&mut server, &mut clients, 1, "transfer example.com 25565 @a");
    assert_eq!(keys(&out), ["commands.transfer.success.multiple"]);
    assert_eq!(args(&out[0]), ["2", "example.com", "25565"]);
    wait(&mut server, &mut clients, "两人都收到 transfer", |_, c| c.iter().all(|c| !c.transfers().is_empty()));
    for c in &clients {
        assert_eq!(c.transfers(), [("example.com", 25565)], "{}", c.name);
    }
}

/// 能力 commands-admin / 需求「transfer 命令」 / 场景「控制台没写玩家」
#[test]
fn console_must_name_whom_to_transfer() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let line = console_line(&mut server, "transfer example.com");
    assert!(line.contains("玩家"), "要说得由玩家执行：{line}");
}

// ---------------------------------------------------------------- 告诉其他管理员

/// 从 `from` 起正好收到一条 `chat.type.admin`，说 `who` 封了 Carol。
fn assert_told_of_carol(client: &Client, from: usize, who: &str) {
    let out = client.messages(from);
    assert_eq!(keys(&out), ["chat.type.admin"], "{}", client.name);
    let [by, what] = out[0].args() else { panic!("要有两个参数：{:?}", out[0]) };
    assert_eq!(*by, Component::literal(who));
    assert_eq!(key(what), "commands.ban.success");
    // 没进来过的人，离线模式下名字的大小写照原版不保证
    assert!(args(what)[0].eq_ignore_ascii_case("Carol"), "{what:?}");
}

/// 能力 commands-admin / 需求「告诉其他管理员」 / 场景「控制台执行」
#[test]
fn console_commands_are_told_to_admins() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    all_still_here(&mut server, &mut clients);
    let from = [clients[0].packets.len(), clients[1].packets.len()];
    server.execute_console("ban Carol");
    all_still_here(&mut server, &mut clients);
    assert_told_of_carol(&clients[0], from[0], "Server");
    assert_eq!(clients[1].messages(from[1]), Vec::<Component>::new(), "Bob 不是管理员");
}

/// 能力 commands-admin / 需求「告诉其他管理员」 / 场景「玩家执行」
#[test]
fn player_commands_are_told_to_other_admins() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    op(&mut server, "Dave", 4);
    let mut clients = enter(&mut server, ["Alice", "Dave"]);
    all_still_here(&mut server, &mut clients);
    let from = clients[1].packets.len();
    server.log_lines();
    assert_replies(&mut server, &mut clients, 0, &[("ban Carol", "commands.ban.success")]);
    all_still_here(&mut server, &mut clients);
    assert_told_of_carol(&clients[1], from, "Alice");
    let log = server.log_lines();
    assert!(
        log.iter().any(|l| l.contains("Alice") && l.to_lowercase().contains("carol")),
        "日志里要说 Alice 封了 Carol：{log:#?}"
    );
}

/// 能力 commands-admin / 需求「告诉其他管理员」 / 场景「关掉控制台通知」
#[test]
fn console_notices_can_be_turned_off() {
    let dir = TempDir::with("broadcast-console-to-ops=false");
    let mut server = dir.start();
    op(&mut server, "Alice", 4);
    let mut alice = enter(&mut server, ["Alice"]);
    all_still_here(&mut server, &mut alice);
    let from = alice[0].packets.len();
    server.execute_console("ban Carol");
    assert_eq!(dir.list("banned-players.json").len(), 1, "命令要成功");
    all_still_here(&mut server, &mut alice);
    assert_eq!(alice[0].messages(from), Vec::<Component>::new());
}

// ---------------------------------------------------------------- 按名字找玩家

/// 能力 commands-admin / 需求「按名字找玩家」 / 场景「进来过的人」
#[test]
fn known_names_come_from_the_cache() {
    let dir = TempDir::with("");
    let mut first = dir.start();
    alice_was_here(&mut first);
    drop(first);

    let mut server = dir.start();
    server.execute_console("ban ALICE");
    let ban = dir.only("banned-players.json");
    assert_eq!(ban["uuid"], offline_id("Alice"));
    assert_eq!(ban["name"], "Alice");
    assert_eq!(key(&refused(&mut server, "Alice")), "multiplayer.disconnect.banned.reason");
}

const ALICE: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const EMAIL: &str = "alice@example.com";
const PASSWORD: &str = "fake-password-for-tests";

/// 有一个角色 Alice 的账号服务器。
fn accounts() -> FakeServer {
    let accounts = FakeServer::start();
    accounts.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALICE, "Alice")]);
    accounts
}

/// 能力 commands-admin / 需求「按名字找玩家」 / 场景「账号服务器上的人」
#[test]
fn unknown_names_are_asked_from_the_account_server() {
    let accounts = accounts();
    let dir = TempDir::with(&format!("rmc-account-server={}\nwhite-list=true", accounts.root()));
    let mut server = dir.start();
    server.execute_console("whitelist add Alice");
    let entry = dir.only("whitelist.json");
    assert_eq!(entry["uuid"], ALICE.to_string());
    assert_eq!(entry["name"], "Alice");

    let api = Api::at_root(&accounts.root()).unwrap();
    let session = api.authenticate(EMAIL, &Secret::new(PASSWORD), None).unwrap_or_else(|e| panic!("登录不了：{e}"));
    let mut options = ClientOptions::new("Alice");
    options.joiner = Some(Arc::new(Joiner { api, access_token: session.access_token, profile: ALICE }));
    let mut alice = [Client::connect(&server, options, "Alice")];
    join(&mut server, &mut alice);
    assert_eq!(server.online()[0].id, ALICE);
}

/// 能力 commands-admin / 需求「按名字找玩家」 / 场景「账号服务器上没有」
#[test]
fn names_missing_from_the_account_server_are_errors() {
    let accounts = accounts();
    let dir = TempDir::with(&format!("rmc-account-server={}", accounts.root()));
    let mut server = dir.start();
    let line = console_line(&mut server, "ban Nobody");
    assert!(line.contains("玩家"), "要说没有这个玩家：{line}");
    assert_eq!(dir.list("banned-players.json"), Vec::<Value>::new());
}

// ---------------------------------------------------------------- 控制台

/// 能力 commands-admin / 需求「控制台执行命令」 / 场景「开头的斜杠」
#[test]
fn leading_slash_is_optional() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let _alice = enter(&mut server, ["Alice"]);
    let out = server.execute_console("/list");
    assert_eq!(server.execute_console("list"), out);
    let text = out.join("\n");
    assert!(text.contains('1') && text.contains("Alice"), "{text}");
}

/// 能力 commands-admin / 需求「控制台执行命令」 / 场景「用到世界的命令」
#[test]
fn world_commands_act_on_the_world() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    assert_ne!(server.game().time.now(), 1000.0, "前提：原来不是 1000");
    let line = console_line(&mut server, "time set 1000");
    // 当场看，走一刻时间就往前走了
    assert_eq!(server.game().time.now(), 1000.0);
    assert!(line.contains("1000"), "要说改成了多少：{line}");
}

/// 能力 commands-admin / 需求「控制台执行命令」 / 场景「说给所有人的话」
#[test]
fn console_say_reaches_everyone_and_the_log() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    all_still_here(&mut server, &mut clients);
    let from = [clients[0].packets.len(), clients[1].packets.len()];
    server.log_lines();
    server.execute_console("say 你好");
    all_still_here(&mut server, &mut clients);
    for (c, from) in clients.iter().zip(from) {
        let out = c.messages(from);
        assert_eq!(out.len(), 1, "{} 要正好收到一行：{out:?}", c.name);
        assert!(out[0].to_string().contains("你好"), "{}：{out:?}", c.name);
    }
    let log = server.log_lines();
    assert!(log.iter().any(|l| l.contains("你好")), "日志里也要有：{log:#?}");
}

/// 能力 commands-admin / 需求「控制台执行命令」 / 场景「写错了」
#[test]
fn console_errors_point_at_the_mistake() {
    let dir = TempDir::with("");
    let mut server = dir.start();
    let line = console_line(&mut server, "ban");
    assert!(line.contains("ban"), "要指出错在哪里：{line}");
    assert!(server.running());
}
