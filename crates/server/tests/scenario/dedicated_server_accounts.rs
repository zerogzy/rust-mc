//! 能力 dedicated-server 里「账号验证」的场景测试（openspec 变更 account-login）：在临时目录起真的服务器和
//! 真的走 HTTP 的假账号服务器，用真的 QUIC、WebSocket 客户端连。只用回环地址，端口由系统分配。

use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use account::fake::{FakeProfile, FakeServer};
use account::{Api, Joiner, Secret};
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::ClientboundPlayerInfoUpdate;
use protocol::game::login::ClientboundLogin;
use protocol::{
    ClientConnection, ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols, Received,
    SessionJoiner, Uuid,
};
use server::lists::{BanDetails, ServerOpListEntry, UserBanListEntry, UserWhiteListEntry};
use server::properties::DedicatedServerProperties;
use server::{DedicatedServer, Tuning, WorldSetup};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);
/// 启动时账号服务器连不上的警告最多等多久：连接的时限是 5 秒，多留一点。
const WARNING: Duration = Duration::from_secs(8);

const ALICE: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const BOB: Uuid = Uuid(0x9999_aaaa_bbbb_4ccc_8ddd_eeee_ffff_0001);
const ALICE_EMAIL: &str = "alice@example.com";
const BOB_EMAIL: &str = "bob@example.com";
const PASSWORD: &str = "fake-password-for-tests";

const UNVERIFIED: &str = "multiplayer.disconnect.unverified_username";
const SERVERS_DOWN: &str = "multiplayer.disconnect.authservers_down";

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

// ---------------------------------------------------------------- 临时目录

/// 服务器的启动目录，丢掉时删掉。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    /// 空目录。
    fn empty() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-accounts-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    /// 只听回环、端口由系统分配、超平坦（没有官方 jar 只开得了它），视距取最小的，少加载些用不着的；另加 `extra` 里的各行。
    fn with(extra: &str) -> TempDir {
        let dir = TempDir::empty();
        let text = format!("server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nlevel-type=minecraft:flat\nview-distance=2\n{extra}\n");
        std::fs::write(dir.path("server.properties"), text).unwrap();
        dir
    }

    /// 配了账号服务器的，`online-mode` 用默认值。
    fn with_accounts(root: &str, extra: &str) -> TempDir {
        TempDir::with(&format!("rmc-account-server={root}\n{extra}"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn start(&self) -> DedicatedServer {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Default::default() }, WorldSetup::plain())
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

// ---------------------------------------------------------------- 账号

/// 有 Alice 和 Bob 两个账号、各一个角色的账号服务器。
fn accounts() -> FakeServer {
    let server = FakeServer::start();
    let alice = FakeProfile { skin: Some(b"not really a png".to_vec()), ..FakeProfile::new(ALICE, "Alice") };
    server.add_user(ALICE_EMAIL, PASSWORD, vec![alice]);
    server.add_user(BOB_EMAIL, PASSWORD, vec![FakeProfile::new(BOB, "Bob")]);
    server
}

/// 进服务器时报的名字，和怎么去登记。
#[derive(Clone)]
struct Login {
    name: String,
    joiner: Option<Arc<dyn SessionJoiner>>,
}

impl Login {
    /// 用邮箱和密码登录，名字是账号服务器给的。
    fn account(accounts: &FakeServer, email: &str) -> Login {
        let api = Api::at_root(&accounts.root()).unwrap();
        let session = api.authenticate(email, &Secret::new(PASSWORD), None).unwrap_or_else(|e| panic!("登录不了：{e}"));
        let selected = session.selected.expect("只有一个角色，应当选好了");
        let joiner = Joiner { api, access_token: session.access_token, profile: selected.id };
        Login { name: selected.name, joiner: Some(Arc::new(joiner)) }
    }

    /// 没登录账号的普通客户端。
    fn without_account(name: &str) -> Login {
        Login { name: name.into(), joiner: None }
    }

    /// 改过的客户端：没有登记，却跟服务器说登记好了。
    fn lying(name: &str) -> Login {
        Login { name: name.into(), joiner: Some(Arc::new(Liar)) }
    }
}

struct Liar;

impl SessionJoiner for Liar {
    fn join(&self, _: &str) -> Result<(), Component> {
        Ok(())
    }
}

// ---------------------------------------------------------------- 客户端

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Quic,
    Ws,
}

const LINES: [Line; 2] = [Line::Quic, Line::Ws];

fn dial(server: &DedicatedServer, line: Line) -> Box<dyn net::Connection> {
    let (scheme, path, addr): (_, _, Option<SocketAddr>) = match line {
        Line::Quic => (Scheme::Quic, "", server.quic_addr()),
        Line::Ws => (Scheme::Ws, "/", server.ws_addr()),
    };
    let addr = addr.unwrap_or_else(|| panic!("没有听 {line:?}"));
    let address = Address { scheme, host: addr.ip().to_string(), port: addr.port(), path: path.into() };
    let mut config = ClientConfig::new(HANDSHAKE_VERSION);
    config.quic_timeout = LONG;
    config.ws_timeout = LONG;
    let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
    // 比客户端自己的时限多留一点，让它先报出原因
    let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
    result.unwrap_or_else(|e| panic!("{line:?} 连不上：{e}"))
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
    fn connect(server: &DedicatedServer, line: Line, login: &Login) -> Client {
        let mut options = ClientOptions::new(&login.name);
        options.joiner = login.joiner.clone();
        // 客户端自己的读超时放长，免得和服务端给的原因分不清
        options.timeouts.read = Duration::from_secs(600);
        let protocols = Protocols::game(Arc::default()).unwrap();
        let inner = ClientConnection::new(dial(server, line), protocols, options);
        Client { inner, playing: false, packets: Vec::new(), reason: None }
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

    /// 收到的玩家列表项里 `id` 的档案，最后一次的。
    fn listed(&self, id: Uuid) -> Option<GameProfile> {
        let updates = self.packets.iter().filter_map(|p| p.get::<ClientboundPlayerInfoUpdate>());
        updates.flat_map(|u| u.new_entries()).filter(|e| e.profile_id == id).filter_map(|e| e.profile.clone()).last()
    }
}

fn key(reason: &Component) -> &str {
    reason.key().unwrap_or_else(|| panic!("断开原因没有语言键：{reason}"))
}

// ---------------------------------------------------------------- 推进

/// 轮流推进服务器和客户端，直到条件成立。
fn wait(
    server: &mut DedicatedServer,
    clients: &mut [&mut Client],
    what: &str,
    mut done: impl FnMut(&DedicatedServer, &[&mut Client]) -> bool,
) {
    let end = Instant::now() + LONG;
    loop {
        server.tick();
        clients.iter_mut().for_each(|c| c.step());
        if done(server, clients) {
            return;
        }
        if Instant::now() >= end {
            let reasons: Vec<_> = clients.iter().map(|c| &c.reason).collect();
            panic!("等不到：{what}\n各客户端的断开原因：{reasons:?}\n服务器日志：{:#?}", server.log_lines());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 登录一次，应当能进，返回客户端。
fn admitted(server: &mut DedicatedServer, line: Line, login: &Login) -> Client {
    let mut client = Client::connect(server, line, login);
    wait(server, &mut [&mut client], &format!("{} 从 {line:?} 进游戏", login.name), |_, c| {
        assert_eq!(c[0].reason, None, "{line:?}：没进游戏就断开了");
        c[0].joined()
    });
    client
}

/// 从两种线路同时登录，应当都被拒绝，返回各自的原因。
fn refused(server: &mut DedicatedServer, login: &Login) -> [Component; 2] {
    let before = server.online();
    let [mut quic, mut ws] = LINES.map(|line| Client::connect(server, line, login));
    wait(server, &mut [&mut quic, &mut ws], &format!("{} 被拒绝", login.name), |server, c| {
        assert_eq!(server.online(), before, "{} 进来了", login.name);
        c.iter().all(|c| c.reason.is_some())
    });
    assert!(!quic.playing && !ws.playing, "{} 进了游戏", login.name);
    [quic, ws].map(|c| c.reason.unwrap())
}

fn assert_refused(server: &mut DedicatedServer, login: &Login, want: &str) {
    for (reason, line) in refused(server, login).iter().zip(LINES) {
        assert_eq!(key(reason), want, "{line:?}：{reason}");
    }
}

/// 走掉，等服务器知道。`others` 一起推进。
fn leave(server: &mut DedicatedServer, mut client: Client, others: &mut [&mut Client]) {
    let id = client.inner.profile().expect("登录过").id;
    client.inner.disconnect(Component::literal("走了"));
    wait(server, others, "服务器知道他走了", |s, _| s.online().iter().all(|p| p.id != id));
}

// ---------------------------------------------------------------- 日志

/// 说到账号的警告。
fn account_warnings(log: &[String]) -> Vec<&String> {
    log.iter().filter(|l| l.contains("WARN") && l.contains("账号")).collect()
}

/// 还没有人登录时，等到说账号的警告，返回到那时为止的全部日志。
fn log_until_account_warning(server: &mut DedicatedServer) -> Vec<String> {
    let end = Instant::now() + WARNING;
    let mut log = server.log_lines();
    while account_warnings(&log).is_empty() {
        assert!(Instant::now() < end, "启动时没有警告账号服务器连不上：{log:#?}");
        server.tick();
        std::thread::sleep(Duration::from_millis(1));
        log.extend(server.log_lines());
    }
    log
}

// ---------------------------------------------------------------- 场景

/// 能力 dedicated-server / 需求「账号验证」 / 场景「配置项」
///
/// 空目录里的默认端口会和开着的服务器撞：空目录只读配置，起服务器时另外写好地址和端口。
#[test]
fn account_properties_have_defaults() {
    const WANT: [&str; 3] = ["online-mode=true", "prevent-proxy-connections=false", "rmc-account-server="];
    let check = |dir: &TempDir| {
        let text = std::fs::read_to_string(dir.path("server.properties")).unwrap();
        for want in WANT {
            assert!(text.lines().any(|l| l == want), "没有 {want}：\n{text}");
        }
    };
    let empty = TempDir::empty();
    DedicatedServerProperties::load(&empty.path("server.properties")).unwrap();
    check(&empty);

    let dir = TempDir::with("white-list=false");
    let mut server = dir.start();
    check(&dir);
    let log = server.log_lines();
    let told = log.iter().filter(|l| l.contains("账号服务器") && l.contains("离线模式")).count();
    assert_eq!(told, 1, "要有一行说没有配账号服务器、按离线模式跑：{log:#?}");

    // 真的是离线模式：没登录账号也能进
    let alice = admitted(&mut server, Line::Quic, &Login::without_account("Alice"));
    assert_eq!(server.online(), [GameProfile::offline("Alice")]);
    assert!(!alice.login().unwrap().online_mode);
}

/// 能力 dedicated-server / 需求「账号验证」 / 场景「用账号登录」
#[test]
fn account_player_gets_in_with_the_servers_profile() {
    let accounts = accounts();
    let dir = TempDir::with_accounts(&accounts.root(), "white-list=false");
    let mut server = dir.start();
    let alice_login = Login::account(&accounts, ALICE_EMAIL);
    // 账号服务器上的档案，带签名；签名和内容每次都一样
    let want = Api::at_root(&accounts.root()).unwrap().profile(ALICE).unwrap().expect("有这个角色");
    let textures = want.properties.iter().find(|p| p.name == "textures").expect("档案要带材质");
    assert!(textures.signature.is_some(), "材质要带签名");

    let mut bob = admitted(&mut server, Line::Quic, &Login::account(&accounts, BOB_EMAIL));
    for line in LINES {
        bob.packets.clear();
        let mut alice = Client::connect(&server, line, &alice_login);
        wait(&mut server, &mut [&mut alice, &mut bob], "Alice 进游戏，Bob 知道她来了", |_, c| {
            assert_eq!((&c[0].reason, &c[1].reason), (&None, &None), "{line:?}：断开了");
            c[0].joined() && c[1].listed(ALICE).is_some()
        });
        let own = alice.inner.profile().expect("登录完成了");
        assert_eq!((own.id, own.name.as_str()), (ALICE, "Alice"), "{line:?}");
        assert!(server.online().iter().any(|p| p.id == ALICE && p.name == "Alice"), "{line:?}：{:?}", server.online());
        assert!(alice.login().unwrap().online_mode, "{line:?}：online_mode 要是真");

        let seen = bob.listed(ALICE).unwrap();
        assert_eq!(seen.name, "Alice", "{line:?}");
        let property = seen.properties.iter().find(|p| p.name == "textures");
        assert_eq!(property, Some(textures), "{line:?}：Bob 收到的材质不对");
        leave(&mut server, alice, &mut [&mut bob]);
    }
}

/// 能力 dedicated-server / 需求「账号验证」 / 场景「冒名」
#[test]
fn impostors_do_not_get_in() {
    let accounts = accounts();
    let dir = TempDir::with_accounts(&accounts.root(), "white-list=false");
    let mut server = dir.start();
    // 账号的 UUID 和名字算出来的 UUID 都是管理员：不管按哪个认，冒名的都不能靠它进来
    for id in [ALICE, Uuid::offline_player("Alice")] {
        let user = GameProfile { id, name: "Alice".into(), properties: Vec::new() };
        assert!(server.player_list_mut().ops.add(ServerOpListEntry { user, level: 4, bypasses_player_limit: true }));
    }

    // 普通客户端没有登录
    refused(&mut server, &Login::without_account("Alice"));
    // 改过的客户端，硬说登记好了：只能由服务器拦下
    assert_refused(&mut server, &Login::lying("Alice"), UNVERIFIED);
    // 登录的是自己的账号，报的是管理员的名字
    let bob = Login::account(&accounts, BOB_EMAIL);
    assert_refused(&mut server, &Login { name: "Alice".into(), ..bob }, UNVERIFIED);

    // 本人能进，说明上面不是谁都进不来
    let _alice = admitted(&mut server, Line::Quic, &Login::account(&accounts, ALICE_EMAIL));
}

/// 能力 dedicated-server / 需求「账号验证」 / 场景「名单按账号认人」
#[test]
fn lists_go_by_account() {
    let accounts = accounts();
    let dir = TempDir::with_accounts(&accounts.root(), "white-list=true");
    let mut server = dir.start();
    let user = GameProfile { id: ALICE, name: "Alice".into(), properties: Vec::new() };
    let whitelist = &mut server.player_list_mut().whitelist;
    assert!(whitelist.add(UserWhiteListEntry { user: user.clone() }));
    // 名字对、UUID 不是账号的，不算
    assert!(whitelist.add(UserWhiteListEntry { user: GameProfile::offline("Bob") }));

    let alice = admitted(&mut server, Line::Quic, &Login::account(&accounts, ALICE_EMAIL));
    leave(&mut server, alice, &mut []);
    let bob = Login::account(&accounts, BOB_EMAIL);
    assert_refused(&mut server, &bob, "multiplayer.disconnect.not_whitelisted");

    let ban = BanDetails::new(Some("Server"), None, Some("刷屏"));
    assert!(server.player_list_mut().bans.add(UserBanListEntry { user, ban }));
    accounts.rename(ALICE, "Alicia");
    let alicia = Login::account(&accounts, ALICE_EMAIL);
    assert_eq!(alicia.name, "Alicia", "改名以后重新登录，拿到的是新名字");
    assert_refused(&mut server, &alicia, "multiplayer.disconnect.banned.reason");
}

/// 能力 dedicated-server / 需求「账号验证」 / 场景「账号服务器关了」：服务器启动前就关着
///
/// 真的客户端这时自己就登记不了；要看服务器给的原因，用说登记好了的客户端。
#[test]
fn account_server_down_before_start() {
    // 刚放掉的端口，没有人听
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dir = TempDir::with_accounts(&format!("http://127.0.0.1:{port}/"), "white-list=false");
    let mut server = dir.start();
    assert!(server.running());
    let log = log_until_account_warning(&mut server);
    assert_eq!(account_warnings(&log).len(), 1, "只警告一行：{log:#?}");

    assert_refused(&mut server, &Login::lying("Alice"), SERVERS_DOWN);
    assert!(server.running());
}

/// 能力 dedicated-server / 需求「账号验证」 / 场景「账号服务器关了」：服务器启动后才关
#[test]
fn account_server_down_after_start() {
    let accounts = accounts();
    let dir = TempDir::with_accounts(&accounts.root(), "white-list=false");
    let mut server = dir.start();
    // 关之前是好的
    let alice = admitted(&mut server, Line::Quic, &Login::account(&accounts, ALICE_EMAIL));
    leave(&mut server, alice, &mut []);
    let log = server.log_lines();
    assert_eq!(account_warnings(&log), Vec::<&String>::new(), "账号服务器开着时没有什么要警告的");

    drop(accounts);
    assert_refused(&mut server, &Login::lying("Alice"), SERVERS_DOWN);
    assert!(server.running());
    let log = server.log_lines();
    assert!(!account_warnings(&log).is_empty(), "日志里要警告：{log:#?}");
}

/// 能力 dedicated-server / 需求「账号验证」 / 场景「防代理」
#[test]
fn proxy_connections_are_refused() {
    let accounts = accounts();
    let dir = TempDir::with_accounts(&accounts.root(), "white-list=false\nprevent-proxy-connections=true");
    let mut server = dir.start();
    let login = Login::account(&accounts, ALICE_EMAIL);

    accounts.set_join_ip(Some("192.0.2.7"));
    assert_refused(&mut server, &login, UNVERIFIED);

    // 照实记：两边看到的都是 127.0.0.1
    accounts.set_join_ip(None);
    for line in LINES {
        let alice = admitted(&mut server, line, &login);
        leave(&mut server, alice, &mut []);
    }
}
