//! 能力 dedicated-server 里「带着账号服务器」的场景测试（openspec 变更 embedded-accounts）：在临时目录起真的服务器，
//! 账号服务器在它的进程里，用真的 `account` 客户端库登录，用真的 QUIC 客户端连。只用回环地址，端口由系统分配。
//!
//! 签名私钥默认 4096 位，调试编译里要生成很久，所以每条测试都在 `accounts/` 里预先放好共用的小私钥（[`key`]），
//! 哪条都不许现生成。

use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use account::{Api, Joiner, Secret};
use account_server::Config;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::{ClientboundSystemChat, ServerboundChatCommand};
use protocol::{
    ClientConnection, ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols, SessionJoiner,
    Uuid,
};
use server::lists::ServerOpListEntry;
use server::{DedicatedServer, StartError, Tuning, WorldSetup};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);

const EMBEDDED: &str = "rmc-account-server=embedded";
const ALICE_EMAIL: &str = "alice@example.com";
const KEY_FILE: &str = "signing-key.pem";

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

// ---------------------------------------------------------------- 临时目录

/// 服务器的启动目录，丢掉时删掉。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

/// 各条测试共用的签名私钥（PEM），第一次用时让账号服务器自己生成一把 1024 位的，这是 `rsa` 肯生成的最小值。
fn key() -> &'static str {
    static KEY: LazyLock<String> = LazyLock::new(|| {
        let dir = TempDir::empty();
        let config = Config { rsa_bits: 1024, bind: ([127, 0, 0, 1], 0).into(), ..Config::new(&dir.0) };
        drop(account_server::start(config).unwrap_or_else(|e| panic!("生成不了私钥：{e}")));
        dir.read(KEY_FILE)
    });
    &KEY
}

impl TempDir {
    fn empty() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-embedded-accounts-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    /// 写好 `server.properties`：只听回环上的 QUIC、端口由系统分配、关着白名单、超平坦（没有官方 jar 只开得了它）；
    /// 视距取最小的，少加载些用不着的；`extra` 里写了的键以它为准。
    fn with(extra: &str) -> TempDir {
        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in ["server-ip=127.0.0.1", "server-port=0", "rmc-websocket-port=-1", "white-list=false", "level-type=minecraft:flat", "view-distance=2"] {
            if !extra.lines().any(|l| key(l) == key(line)) {
                text.push_str(line);
                text.push('\n');
            }
        }
        let dir = TempDir::empty();
        dir.write("server.properties", &text);
        dir
    }

    /// 带着账号服务器的，`accounts/` 里放好了小私钥，端口由系统分配。
    fn embedded(extra: &str) -> TempDir {
        let dir = TempDir::with(&format!("{EMBEDDED}\n{extra}"));
        std::fs::create_dir(dir.path("accounts")).unwrap();
        dir.write(&format!("accounts/{KEY_FILE}"), key());
        dir.bind_accounts("127.0.0.1:0".parse().unwrap());
        dir
    }

    /// 账号服务器听回环上的哪里。
    fn bind_accounts(&self, at: SocketAddr) {
        self.write("accounts/config.json", &format!(r#"{{"bind": "{at}"}}"#));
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

    fn try_start(&self) -> Result<DedicatedServer, StartError> {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Default::default() }, WorldSetup::plain())
    }

    #[track_caller]
    fn start(&self) -> DedicatedServer {
        self.try_start().unwrap_or_else(|e| panic!("服务器起不来：{e}"))
    }

    /// 起不来，返回原因。
    #[track_caller]
    fn refuses_to_start(&self) -> String {
        self.try_start().err().expect("不该起得来").to_string()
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

// ---------------------------------------------------------------- 日志和命令

/// 启动时的日志里写的接口根地址。
#[track_caller]
fn api_root(log: &[String]) -> String {
    let found = log.iter().find_map(|l| {
        let from = l.find("http://")?;
        let end = l.find("/api/yggdrasil/")? + "/api/yggdrasil/".len();
        l.get(from..end)
    });
    found.unwrap_or_else(|| panic!("日志里没有接口根地址：{log:#?}")).to_owned()
}

/// 占着一个端口，等会儿放开给账号服务器用。用只有本进程用的回环地址：`127.0.0.1` 上刚放开的端口，
/// 会被同时跑的别的程序要走。
fn hold_port() -> TcpListener {
    let [_, a, b, c] = std::process::id().to_be_bytes();
    TcpListener::bind((std::net::Ipv4Addr::new(127, a | 0x80, b, c.clamp(1, 254)), 0)).unwrap()
}

/// 接口根地址里的 `地址:端口`。
fn address(root: &str) -> SocketAddr {
    let host = root.trim_start_matches("http://").split('/').next().unwrap();
    host.parse().unwrap_or_else(|e| panic!("{root} 里没有地址和端口：{e}"))
}

/// 一行日志去掉时间和级别。
fn text(line: &str) -> &str {
    line.split_once("]: ").unwrap_or_else(|| panic!("日志的格式变了：{line}")).1
}

/// 接着推进服务器，直到排在前面的管理命令都做完，返回这期间的日志。
///
/// 命令按先后做，所以再排一条回答独一无二的，等它的回答。
#[track_caller]
fn finish_commands(server: &mut DedicatedServer) -> Vec<String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let fence = format!("rmc-fence-{}.", NEXT.fetch_add(1, Ordering::Relaxed));
    assert_eq!(server.execute_console(&format!("account option {fence}")), Vec::<String>::new());
    let end = Instant::now() + LONG;
    let mut log = Vec::new();
    loop {
        server.tick();
        log.extend(server.log_lines().iter().map(|l| text(l).to_owned()));
        if let Some(i) = log.iter().position(|l| l.contains(&fence)) {
            log.truncate(i);
            return log;
        }
        assert!(Instant::now() < end, "等不到命令的回答：{log:#?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 控制台执行一条要排队的管理命令，返回它的回答，一行一个。
#[track_caller]
fn ask(server: &mut DedicatedServer, command: &str) -> Vec<String> {
    server.log_lines();
    assert_eq!(server.execute_console(command), Vec::<String>::new(), "{command}：回答在后面的刻里才有");
    finish_commands(server)
}

/// 回答里现生成的密码。
#[track_caller]
fn password(answer: &[String]) -> Secret {
    let found = answer.iter().find_map(|l| l.strip_prefix("密码："));
    Secret::new(found.unwrap_or_else(|| panic!("回答里没有密码：{answer:?}")))
}

/// 建好 Alice 的账号，返回密码。
#[track_caller]
fn register_alice(server: &mut DedicatedServer) -> Secret {
    password(&ask(server, &format!("account register {ALICE_EMAIL} Alice")))
}

/// 给出了全部命令的用法。
#[track_caller]
fn assert_usage(out: &[String]) {
    for command in ["install", "register", "password", "ban", "list", "option"] {
        assert!(out.iter().any(|l| l.trim_start().starts_with(command)), "用法里没有 {command}：{out:#?}");
    }
}

// ---------------------------------------------------------------- 客户端

/// 用邮箱和密码登录好的，进服务器时怎么去登记。
fn sign_in(root: &str, password: &Secret) -> Joiner {
    let api = Api::at_root(root).unwrap();
    let session = api.authenticate(ALICE_EMAIL, password, None).unwrap_or_else(|e| panic!("登录不了：{e}"));
    let selected = session.selected.expect("只有一个角色，应当选好了");
    assert_eq!(selected.name, "Alice");
    Joiner { api, access_token: session.access_token, profile: selected.id }
}

/// 改过的客户端：没有登记，却跟服务器说登记好了。
struct Liar;

impl SessionJoiner for Liar {
    fn join(&self, _: &str) -> Result<(), Component> {
        Ok(())
    }
}

struct Client {
    inner: ClientConnection,
    playing: bool,
    /// 收到的系统消息，按次序。
    messages: Vec<Component>,
    /// 断开的原因。
    reason: Option<Component>,
}

impl Client {
    fn connect(server: &DedicatedServer, name: &str, joiner: Option<Arc<dyn SessionJoiner>>) -> Client {
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: "".into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
        let connection = result.unwrap_or_else(|e| panic!("连不上：{e}"));
        let mut options = ClientOptions::new(name);
        options.joiner = joiner;
        // 客户端自己的读超时放长，免得和服务端给的原因分不清
        options.timeouts.read = Duration::from_secs(600);
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Client { inner, playing: false, messages: Vec::new(), reason: None }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, playing, messages, reason } = self;
        inner.process(&mut (), |_, e| match e {
            ClientEvent::Joined { .. } => *playing = true,
            ClientEvent::Packet(p) => messages.extend(p.get::<ClientboundSystemChat>().map(|m| m.content.clone())),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
            _ => {}
        });
    }

    /// 推进服务器和自己，直到条件成立。
    #[track_caller]
    fn wait(&mut self, server: &mut DedicatedServer, what: &str, done: impl Fn(&Client, &DedicatedServer) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            server.tick();
            self.step();
            if done(self, server) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}（断开原因：{:?}）", self.reason);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// 登录一次，应当能进，返回客户端。
#[track_caller]
fn admitted(server: &mut DedicatedServer, name: &str, joiner: Option<Arc<dyn SessionJoiner>>) -> Client {
    let mut client = Client::connect(server, name, joiner);
    client.wait(server, "进游戏", |c, s| {
        assert_eq!(c.reason, None, "没进游戏就断开了");
        c.playing && s.online().len() == 1
    });
    client
}

// ---------------------------------------------------------------- 场景

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「第一次启动」
///
/// 目录不是真的空：不预先放私钥的话要现生成 4096 位的，调试编译里太久；不写端口的话听固定的 8180，会和别的撞。
#[test]
fn first_start_creates_the_account_server() {
    let dir = TempDir::embedded("");
    assert!(!dir.path("accounts/data.redb").exists(), "前提：还没有数据");
    let mut server = dir.start();
    assert!(dir.path("accounts/data.redb").is_file(), "数据放在 accounts/ 里");
    let log = server.log_lines();
    let root = api_root(&log);

    let site = root.strip_suffix("api/yggdrasil/").unwrap();
    assert!(log.iter().any(|l| l.contains("网页在") && l.contains(site)), "日志里要有网址：{log:#?}");
    let code = log.iter().find_map(|l| l.split_once("安装码 ")).unwrap_or_else(|| panic!("日志里没有安装码：{log:#?}")).1;
    let code: String = code.chars().take_while(char::is_ascii_alphanumeric).collect();
    assert_eq!(code.len(), 16, "安装码不完整：{code}");

    let (_, meta) = Api::discover(&root).unwrap_or_else(|e| panic!("接口根地址连不上：{e}"));
    assert!(meta.public_key.is_some(), "真的是账号服务器：{meta:?}");
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「从建账号到进游戏」
#[test]
fn from_register_to_joining() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    let root = api_root(&server.log_lines());
    password(&ask(&mut server, "account install owner@example.com 站长"));
    // 默认照名字算，和离线模式一样，看不出是哪来的；换成随机的
    ask(&mut server, "account option ygg_uuid_algorithm v4");
    let password = register_alice(&mut server);

    let alice = sign_in(&root, &password);
    let id = alice.profile;
    let known = alice.api.profile(id).unwrap().expect("账号服务器上有这个角色");
    assert_eq!(known.name, "Alice");
    assert_ne!(id, Uuid::offline_player("Alice"), "前提：不是照名字算的 UUID，才看得出是哪来的");

    let client = admitted(&mut server, "Alice", Some(Arc::new(alice)));
    let online = server.online();
    assert_eq!((online[0].id, online[0].name.as_str()), (id, "Alice"));
    assert_eq!(client.inner.profile().expect("登录完成了").id, id);
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「没登录的人」
#[test]
fn players_without_an_account_are_refused() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    let root = api_root(&server.log_lines());
    let password = register_alice(&mut server);
    // 普通客户端没登录，自己就停下；改过的客户端硬说登记好了，只能由服务器拦下
    let liar: Arc<dyn SessionJoiner> = Arc::new(Liar);
    for (joiner, want) in [(None, None), (Some(liar), Some("multiplayer.disconnect.unverified_username"))] {
        let mut client = Client::connect(&server, "Alice", joiner);
        client.wait(&mut server, "被拒绝", |c, s| {
            assert!(s.online().is_empty() && !c.playing, "没登录也进来了");
            c.reason.is_some()
        });
        if want.is_some() {
            assert_eq!(client.reason.as_ref().unwrap().key(), want);
        }
    }
    // 本人能进，说明上面不是谁都进不来
    admitted(&mut server, "Alice", Some(Arc::new(sign_in(&root, &password))));
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「命令写错」
#[test]
fn wrong_commands_explain_themselves() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    assert_usage(&server.execute_console("account"));
    let out = ask(&mut server, "account nothing");
    assert_eq!(out[0], "用法：", "{out:?}");
    assert_usage(&out[1..]);
    // 少写了参数，只给这一条的用法
    assert_eq!(ask(&mut server, &format!("account register {ALICE_EMAIL}")), ["用法：register <邮箱> <角色名>"]);
    assert_eq!(ask(&mut server, "account ban nobody"), ["用户不存在"]);

    // 只认完整的 `account`
    let out = server.execute_console("accounts list");
    assert!(!out.is_empty(), "别的命令照旧报错");
    assert!(finish_commands(&mut server).iter().all(|l| !l.contains("没有找到用户")), "`accounts` 不是 `account`");
    // 服务器和账号服务器都照常
    assert!(server.running());
    register_alice(&mut server);
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「参数里有空格」
#[test]
fn quoted_arguments_may_contain_spaces() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    ask(&mut server, r#"account option site_name "我的 服务器""#);
    assert_eq!(ask(&mut server, "account option site_name"), ["我的 服务器"]);

    let out = server.execute_console(r#"account option site_name "没有配对"#);
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].contains("引号"), "要说明原因：{out:?}");
    assert_eq!(ask(&mut server, "account option site_name"), ["我的 服务器"], "引号没配对的不执行");
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「没有带账号服务器」
/// 能力 dedicated-server / 需求「带着账号服务器」（需求正文：要 `online-mode=true`；离线模式不起）
#[test]
fn without_an_embedded_account_server() {
    // 刚放掉的端口，没有人听；没有人登录，不要紧
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    for extra in ["rmc-account-server=", &format!("rmc-account-server=http://{nobody}/"), &format!("online-mode=false\n{EMBEDDED}")] {
        let dir = TempDir::with(extra);
        let mut server = dir.start();
        for command in ["account list", "account"] {
            let out = server.execute_console(command);
            assert_eq!(out.len(), 1, "{extra}：{command}：{out:?}");
            assert!(out[0].contains("没有带账号服务器") && out[0].contains(EMBEDDED), "{extra}：{command}：{out:?}");
        }
        assert!(!dir.path("accounts").exists(), "{extra}：不该起账号服务器");
        if extra.starts_with("online-mode=false") {
            admitted(&mut server, "Alice", None);
            assert_eq!(server.online(), [GameProfile::offline("Alice")]);
        }
    }
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「起不来」
#[test]
fn broken_account_server_stops_the_start() {
    let dir = TempDir::embedded("");
    let holder = hold_port();
    let at = holder.local_addr().unwrap();
    let port = at.port();
    dir.bind_accounts(at);
    let why = dir.refuses_to_start();
    assert!(why.contains("账号服务器") && why.contains(&port.to_string()), "{why}");

    for bad in ["{\"bind\": ", r#"{"bind": "nowhere"}"#, r#"{"no_such_setting": 1}"#] {
        dir.write("accounts/config.json", bad);
        let why = dir.refuses_to_start();
        assert!(why.contains("账号服务器") && why.contains("config.json"), "{bad}：{why}");
    }

    // 修好了就能起，没有留下占着的东西
    drop(holder);
    dir.bind_accounts(at);
    let mut server = dir.start();
    assert_eq!(address(&api_root(&server.log_lines())).port(), port);
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「关服再开」
#[test]
fn accounts_survive_a_restart() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    let old = address(&api_root(&server.log_lines()));
    ask(&mut server, "account install owner@example.com 站长");
    let password = register_alice(&mut server);
    assert!(TcpStream::connect_timeout(&old, LONG).is_ok(), "前提：开着时连得上");

    server.halt();
    assert!(TcpStream::connect_timeout(&old, Duration::from_millis(500)).is_err(), "关服以后账号服务器还在听");
    assert_eq!(server.execute_console("account list").len(), 1, "关了以后没有账号服务器可管，也不出错");

    // 旧的还没丢，目录已经放开了
    let mut again = dir.start();
    let log = again.log_lines();
    assert!(log.iter().all(|l| !l.contains("安装码")), "装过了，不再给安装码：{log:#?}");
    let list = ask(&mut again, "account list");
    assert!(list.iter().any(|l| l.contains(ALICE_EMAIL)), "原来的账号没了：{list:?}");
    admitted(&mut again, "Alice", Some(Arc::new(sign_in(&api_root(&log), &password))));
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「关服再开」（design.md D3：关服时等正在做的那条做完）
#[test]
fn stopping_waits_for_the_running_command() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    assert_eq!(server.execute_console(&format!("account register {ALICE_EMAIL} Alice")), Vec::<String>::new());
    server.execute_console("stop");
    let end = Instant::now() + LONG;
    while server.running() {
        assert!(Instant::now() < end, "停不下来");
        server.tick();
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut again = dir.start();
    let list = ask(&mut again, "account list");
    assert!(list.iter().any(|l| l.contains(ALICE_EMAIL)), "关服前发的命令没做完：{list:?}");
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「关服再开」（design.md D3：关服时后面排着的不做了）
///
/// 不量时间：每条要算一次密码哈希，排 100 条只是一眨眼，全做完在快机器上也要一秒以上。
/// 要是关服时把排着的都做完，重开后就全在；要是没做完就不等了，数据还占着，重开不了。
#[test]
fn stopping_drops_the_queued_commands() {
    // `account list` 最多列 200 个，不能超过它
    const COUNT: usize = 100;
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    server.log_lines();
    for i in 0..COUNT {
        let out = server.execute_console(&format!("account register p{i}@example.com Player{i}"));
        assert_eq!(out, Vec::<String>::new());
    }
    server.tick();
    let early = server.log_lines().iter().filter(|l| l.contains("密码：")).count();
    assert!(early < COUNT, "前提：关服时还有排着的");
    server.halt();

    let mut again = dir.start();
    let list = ask(&mut again, "account list");
    let made: Vec<bool> = (0..COUNT).map(|i| list.iter().any(|l| l.contains(&format!("p{i}@example.com")))).collect();
    let done = made.iter().filter(|m| **m).count();
    assert!(made[0], "第一条没做完：{list:?}");
    assert!(done >= early, "关服前回答过的有 {early} 条，重开后只剩 {done} 条");
    assert!(done < COUNT, "排着的也都做了");
    assert!(made[..done].iter().all(|m| *m), "做了的应当是最先发的那几条：{list:?}");
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / （补充）游戏端口绑不上、启动失败时，账号服务器一起关掉
#[test]
fn failed_start_closes_the_account_server() {
    let game = UdpSocket::bind("127.0.0.1:0").unwrap();
    let game_port = game.local_addr().unwrap().port();
    let dir = TempDir::embedded(&format!("server-port={game_port}"));
    let accounts = hold_port().local_addr().unwrap();
    dir.bind_accounts(accounts);

    let why = dir.refuses_to_start();
    assert!(!why.contains("账号服务器起不来"), "起不来的是游戏端口：{why}");
    assert!(dir.path("accounts/data.redb").is_file(), "前提：账号服务器起来过");
    assert!(TcpStream::connect_timeout(&accounts, Duration::from_millis(500)).is_err(), "账号服务器还在听");

    // 让出游戏端口，同一个目录、同样的两个端口马上能用
    drop(game);
    let mut server = dir.start();
    assert_eq!(address(&api_root(&server.log_lines())), accounts);
}

/// 能力 dedicated-server / 需求「带着账号服务器」 / 场景「玩家发命令」
#[test]
fn operators_cannot_manage_accounts_from_chat() {
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    let root = api_root(&server.log_lines());
    let password = register_alice(&mut server);
    let joiner = sign_in(&root, &password);
    let user = GameProfile { id: joiner.profile, name: "Alice".into(), properties: Vec::new() };
    assert!(server.player_list_mut().ops.add(ServerOpListEntry { user, level: 4, bypasses_player_limit: false }));
    let mut alice = admitted(&mut server, "Alice", Some(Arc::new(joiner)));
    server.log_lines();

    let unknown = |c: &Client| c.messages.iter().filter(|m| m.key() == Some("command.unknown.command")).count();
    for (i, command) in ["account list", "account register mallory@example.com Mallory", "account"].into_iter().enumerate() {
        alice.inner.send(ServerboundChatCommand { command: command.into() }).unwrap_or_else(|e| panic!("命令发不出去：{e}"));
        alice.wait(&mut server, "说不认得这条命令", |c, _| unknown(c) == i + 1);
    }
    let log = finish_commands(&mut server);
    assert!(log.iter().all(|l| !l.contains(ALICE_EMAIL) && !l.contains("密码")), "玩家发的命令执行了：{log:#?}");
    let list = ask(&mut server, "account list");
    assert_eq!(list.len(), 1, "只有 Alice：{list:?}");
    assert!(list[0].contains(ALICE_EMAIL), "{list:?}");
}

/// 能力 dedicated-server / 需求「带着账号服务器」（需求正文：管理命令不卡住游戏）
///
/// 不量时间：一口气排上很多条要算密码哈希的，马上推进一刻，这时应当还有没做完的。
/// 要是控制台或者 `tick` 等命令做完，回答这时就全了。
#[test]
fn slow_commands_do_not_block_the_game() {
    const COUNT: usize = 30;
    let dir = TempDir::embedded("");
    let mut server = dir.start();
    server.log_lines();
    for i in 0..COUNT {
        let out = server.execute_console(&format!("account register p{i}@example.com Player{i}"));
        assert_eq!(out, Vec::<String>::new());
    }
    let list = server.execute_console("list");
    assert!(!list.is_empty(), "别的命令当场就有回答");
    server.tick();
    let passwords = |log: &[String]| log.iter().filter(|l| l.contains("密码：")).count();
    let early = server.log_lines();
    assert!(passwords(&early) < COUNT, "等命令都做完才往下走");

    let late = finish_commands(&mut server);
    assert_eq!(passwords(&early) + passwords(&late), COUNT, "每条都有回答：{late:#?}");
    // 按先后做：列出来编号和名字的次序一样
    let users = ask(&mut server, "account list");
    let place = |i: usize| users.iter().find(|l| l.contains(&format!("p{i}@example.com"))).and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
    let places: Vec<u64> = (0..COUNT).map(|i| place(i).unwrap_or_else(|| panic!("没有第 {i} 个：{users:#?}"))).collect();
    assert!(places.is_sorted(), "没有按先后做：{places:?}");
}
