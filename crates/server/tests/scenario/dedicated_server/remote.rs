//! 远程控制台、查询协议、看门狗（openspec 变更 server-remote-console）。客户端照协议自己拼字节。

use std::net::{TcpStream, UdpSocket};

use super::*;

const RCON: &str = "enable-rcon=true\nrcon.port=0\nrcon.password=secret";
const QUERY: &str = "enable-query=true\nquery.port=0\nmotd=测试服\nmax-players=7";

fn start(dir: &TempDir) -> DedicatedServer {
    dir.start_with(Tuning { any_port: true, ..Default::default() })
}

fn warned(server: &mut DedicatedServer, words: &[&str]) -> bool {
    server.log_lines().iter().any(|l| l.contains("WARN") && words.iter().all(|w| l.contains(w)))
}

// ---------------------------------------------------------------- 远程控制台

fn packet(id: i32, kind: i32, body: &str) -> Vec<u8> {
    let mut b = (body.len() as i32 + 10).to_le_bytes().to_vec();
    b.extend(id.to_le_bytes());
    b.extend(kind.to_le_bytes());
    b.extend(body.as_bytes());
    b.extend([0, 0]);
    b
}

struct RconClient {
    stream: TcpStream,
    got: Vec<u8>,
    closed: bool,
}

impl RconClient {
    fn new(server: &DedicatedServer) -> RconClient {
        let stream = TcpStream::connect(server.rcon_addr().expect("远程控制台没有开")).unwrap();
        stream.set_nonblocking(true).unwrap();
        RconClient { stream, got: Vec::new(), closed: false }
    }

    fn login(server: &mut DedicatedServer) -> RconClient {
        let mut c = RconClient::new(server);
        assert_eq!(c.ask(server, 7, 3, "secret"), (7, 2, String::new()));
        c
    }

    fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    fn step(&mut self, server: &mut DedicatedServer) {
        server.tick();
        let mut buf = [0; 65536];
        match self.stream.read(&mut buf) {
            Ok(0) => self.closed = true,
            Ok(n) => self.got.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(millis(1)),
            Err(_) => self.closed = true,
        }
    }

    /// 等下一个回答：编号、种类、字。
    fn next(&mut self, server: &mut DedicatedServer) -> (i32, i32, String) {
        let end = Instant::now() + LONG;
        loop {
            if let Some(len) = self.got.first_chunk::<4>().map(|n| i32::from_le_bytes(*n) as usize)
                && self.got.len() >= 4 + len
            {
                let p: Vec<u8> = self.got.drain(..4 + len).collect();
                assert_eq!(p[2 + len..], [0, 0], "结尾要两个 0");
                let int = |at: usize| i32::from_le_bytes(p[at..at + 4].try_into().unwrap());
                return (int(4), int(8), String::from_utf8(p[12..2 + len].to_vec()).unwrap());
            }
            assert!(!self.closed, "被断开了");
            assert!(Instant::now() < end, "等不到回答");
            self.step(server);
        }
    }

    fn ask(&mut self, server: &mut DedicatedServer, id: i32, kind: i32, body: &str) -> (i32, i32, String) {
        self.write(&packet(id, kind, body));
        self.next(server)
    }

    fn wait_closed(&mut self, server: &mut DedicatedServer) {
        let end = Instant::now() + LONG;
        while !self.closed {
            assert!(Instant::now() < end, "一直没有被断开");
            self.step(server);
        }
    }
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「报对密码以后执行命令」
#[test]
fn rcon_runs_commands() {
    let dir = TempDir::with(RCON);
    let mut server = start(&dir);
    let mut c = RconClient::login(&mut server);
    let expected = server.execute_console("list").concat();
    assert!(!expected.is_empty());
    assert_eq!(c.ask(&mut server, 9, 2, "list"), (9, 0, expected.clone()));
    assert_eq!(c.ask(&mut server, 10, 2, "/list"), (10, 0, expected));
    let (_, _, unknown) = c.ask(&mut server, 11, 2, "foo");
    assert!(unknown.contains("foo"), "{unknown}");
    assert_eq!(c.ask(&mut server, 12, 99, ""), (12, 0, "Unknown request 63".into()));

    c.ask(&mut server, 13, 2, "ban-ip 10.1.2.3");
    assert_eq!(dir.list("banned-ips.json")[0]["source"], "Rcon");
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「密码不对」
#[test]
fn rcon_needs_the_password() {
    let dir = TempDir::with(RCON);
    let mut server = start(&dir);
    let mut c = RconClient::new(&server);
    let refused = (-1, 2, String::new());
    assert_eq!(c.ask(&mut server, 1, 2, "ban-ip 10.1.2.3"), refused, "没报密码");
    for wrong in ["", "Secret", "secret2"] {
        assert_eq!(c.ask(&mut server, 2, 3, wrong), refused, "{wrong}");
    }
    assert_eq!(c.ask(&mut server, 3, 3, "secret").0, 3);
    // 再报错一次就又不算了
    assert_eq!(c.ask(&mut server, 4, 3, "wrong"), refused);
    assert_eq!(c.ask(&mut server, 5, 2, "ban-ip 10.1.2.3"), refused);
    assert!(dir.list("banned-ips.json").is_empty(), "没有权限的命令执行了");
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「包拆开了或连着到」
#[test]
fn rcon_reads_split_and_joined_packets() {
    let dir = TempDir::with(RCON);
    let mut server = start(&dir);
    let mut c = RconClient::new(&server);
    let bytes: Vec<u8> = [packet(1, 3, "secret"), packet(2, 2, "list"), packet(3, 2, "list")].concat();
    c.write(&bytes[..6]);
    for _ in 0..5 {
        c.step(&mut server);
    }
    c.write(&bytes[6..]);
    let ids: Vec<i32> = (0..3).map(|_| c.next(&mut server).0).collect();
    assert_eq!(ids, [1, 2, 3]);
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「回答很长」
#[test]
fn long_rcon_answers_are_split() {
    let dir = TempDir::with(RCON);
    let mut server = start(&dir);
    let mut c = RconClient::login(&mut server);
    let whole = server.execute_console("help").concat();
    assert!(whole.chars().count() > 4096, "前提：要长到一条装不下");
    c.write(&packet(5, 2, "help"));
    let mut got = String::new();
    while got.len() < whole.len() {
        let (id, kind, part) = c.next(&mut server);
        assert!((id, kind) == (5, 0) && part.chars().count() <= 4096, "{id} {kind} {}", part.len());
        got += &part;
    }
    assert_eq!(got, whole);
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「乱发」
#[test]
fn bad_rcon_length_is_dropped() {
    let dir = TempDir::with(RCON);
    let mut server = start(&dir);
    for len in [-1, 0, 7, 1457, i32::MAX] {
        let mut c = RconClient::new(&server);
        c.write(&len.to_le_bytes());
        c.wait_closed(&mut server);
    }
    RconClient::login(&mut server);
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「告诉管理员」
#[test]
fn rcon_informs_admins_unless_turned_off() {
    for on in [true, false] {
        let dir = TempDir::with(&format!("{RCON}\nbroadcast-rcon-to-ops={on}"));
        let mut server = start(&dir);
        add_op(&mut server, "Alice", false);
        let mut alice = admitted(&mut server, Line::Quic, "Alice");
        server.log_lines();
        let mut c = RconClient::login(&mut server);
        c.ask(&mut server, 1, 2, "ban-ip 10.1.2.3");
        // 走同一条线，它到了前面的也都到了
        let last = Component::literal("说完了");
        server.broadcast(last.clone());
        let heard_last = |c: &Client| c.packets.iter().filter_map(|p| p.get::<ClientboundSystemChat>()).any(|m| m.content == last);
        wait(&mut server, &mut [&mut alice], "收到最后一句", |_, c| heard_last(c[0]));
        let told = alice.messages("chat.type.admin").iter().any(|args| args[0] == Component::literal("Rcon"));
        assert_eq!(told, on, "告诉管理员");
        assert_eq!(server.log_lines().iter().any(|l| l.contains("Rcon") && l.contains("10.1.2.3")), on, "记日志");
    }
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「开不了」
#[test]
fn rcon_stays_off_without_password_or_port() {
    let dir = TempDir::with("");
    assert_eq!(start(&dir).rcon_addr(), None, "默认是关的");

    let dir = TempDir::with("enable-rcon=true\nrcon.port=0");
    let mut server = start(&dir);
    assert_eq!(server.rcon_addr(), None);
    assert!(warned(&mut server, &["rcon.password"]));

    for port in ["0", "65536", "-1"] {
        let dir = TempDir::with(&format!("enable-rcon=true\nrcon.password=secret\nrcon.port={port}"));
        let mut server = dir.start();
        assert_eq!(server.rcon_addr(), None, "{port}");
        assert!(warned(&mut server, &["rcon.port", port]));
    }

    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let dir = TempDir::with(&format!("enable-rcon=true\nrcon.password=secret\nrcon.port={port}"));
    let mut server = dir.start();
    assert_eq!(server.rcon_addr(), None, "端口被占着");
    assert!(warned(&mut server, &["远程控制台", &port.to_string()]));
    admitted(&mut server, Line::Quic, "Alice");
}

/// 能力 dedicated-server / 需求「远程控制台」 / 场景「远程停服务器」
#[test]
fn rcon_can_stop_the_server() {
    let dir = TempDir::with(RCON);
    let mut server = start(&dir);
    let mut c = RconClient::login(&mut server);
    c.write(&packet(2, 2, "stop"));
    assert_eq!(c.next(&mut server).0, 2, "先收到回答");
    c.wait_closed(&mut server);
    assert!(!server.running());
}

// ---------------------------------------------------------------- 查询协议

struct QueryClient(UdpSocket);

impl QueryClient {
    fn new(server: &DedicatedServer) -> QueryClient {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.connect(server.query_addr().expect("查询协议没有开")).unwrap();
        socket.set_nonblocking(true).unwrap();
        QueryClient(socket)
    }

    /// 发一个包，推进几刻，返回回答。
    fn ask(&self, server: &mut DedicatedServer, kind: u8, rest: &[u8], ticks: Option<u32>) -> Option<Vec<u8>> {
        self.0.send(&[&[0xFE, 0xFD, kind, 1, 2, 3, 4], rest].concat()).unwrap();
        let end = Instant::now() + LONG;
        let mut buf = [0; 65536];
        let mut n = 0;
        while ticks.is_none_or(|t| n < t) {
            server.tick();
            if let Ok(len) = self.0.recv(&mut buf) {
                assert_eq!(buf[..5], [kind, 1, 2, 3, 4], "种类和对方的编号要原样还回来");
                return Some(buf[5..len].to_vec());
            }
            assert!(Instant::now() < end, "等不到回答");
            std::thread::sleep(millis(1));
            n += 1;
        }
        None
    }

    fn token(&self, server: &mut DedicatedServer) -> [u8; 4] {
        let answer = self.ask(server, 9, &[], None).unwrap();
        let text = std::str::from_utf8(answer.strip_suffix(&[0]).expect("以 0 结尾")).unwrap();
        text.parse::<i32>().unwrap().to_be_bytes()
    }
}

/// 用 0 隔开的字。
fn texts(bytes: &[u8]) -> Vec<String> {
    bytes.split(|b| *b == 0).map(|t| String::from_utf8_lossy(t).into_owned()).collect()
}

/// 能力 dedicated-server / 需求「查询协议」 / 场景「问简单的」「问全部」
#[test]
fn query_tells_the_status() {
    let dir = TempDir::with(QUERY);
    let mut server = start(&dir);
    let _alice = admitted(&mut server, Line::Quic, "Alice");
    let port = addr(&server, Line::Quic).port();
    let c = QueryClient::new(&server);
    let token = c.token(&mut server);

    let basic = c.ask(&mut server, 0, &token, None).unwrap();
    let mut want = "测试服\0SMP\0world\x001\x007\0".as_bytes().to_vec();
    want.extend(port.to_le_bytes());
    want.extend(b"127.0.0.1\0");
    assert_eq!(basic, want);

    let full = c.ask(&mut server, 0, &[&token[..], &[0; 4]].concat(), None).unwrap();
    let rest = full.strip_prefix(b"splitnum\0\x80\0").expect("开头");
    let mut want: Vec<String> = [
        "hostname", "测试服", "gametype", "SMP", "game_id", "MINECRAFT", "version", protocol::GAME_VERSION, "plugins", "", "map", "world",
        "numplayers", "1", "maxplayers", "7", "hostport", &port.to_string(), "hostip", "127.0.0.1",
    ]
    .map(String::from)
    .to_vec();
    want.extend(["", "\u{1}player_", "", "Alice", "", ""].map(String::from));
    assert_eq!(texts(rest), want);
}

/// 能力 dedicated-server / 需求「查询协议」 / 场景「没有令牌」
#[test]
fn query_needs_a_token() {
    let dir = TempDir::with(QUERY);
    let mut server = start(&dir);
    let c = QueryClient::new(&server);
    let token = c.token(&mut server);
    let wrong = (i32::from_be_bytes(token) ^ 1).to_be_bytes();
    assert_eq!(c.ask(&mut server, 0, &wrong, Some(50)), None, "令牌不对");
    assert_eq!(c.ask(&mut server, 0, &[], Some(50)), None, "没有令牌");
    let other = QueryClient::new(&server);
    assert_eq!(other.ask(&mut server, 0, &token, Some(50)), None, "别人的令牌");
    c.0.send(&[1, 2]).unwrap();
    assert!(c.ask(&mut server, 0, &token, None).is_some(), "乱发的包不影响后面的");
}

/// 能力 dedicated-server / 需求「查询协议」 / 场景「端口和 QUIC 撞了」
#[test]
fn query_port_taken_by_quic() {
    // 先借一个空着的端口：配置里要写死
    let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dir = TempDir::with(&format!("server-port={port}\nenable-query=true\nquery.port={port}"));
    let mut server = dir.start();
    assert_eq!(server.query_addr(), None);
    assert!(warned(&mut server, &["query.port", "QUIC"]));
    admitted(&mut server, Line::Quic, "Alice");
}

// ---------------------------------------------------------------- 看门狗

/// 能力 dedicated-server / 需求「看门狗」 / 场景「一刻卡住」
#[test]
fn watchdog_ends_a_stuck_program() {
    let dir = TempDir::with("max-tick-time=1");
    let mut process = ServerProcess::start(&dir.0, Stdio::piped());
    let mut stdin = process.child.stdin.take().unwrap();
    // 一条就远不止 1 毫秒；已经结束了就写不进去
    for block in ["stone", "dirt", "stone", "dirt"] {
        let _ = stdin.write_all(format!("forceload add 0 0 31 31\nfill 0 0 0 31 31 31 {block}\n").as_bytes());
    }
    assert_eq!(process.wait_exit(), Some(1));
    drop(stdin);
    let reports: Vec<PathBuf> = std::fs::read_dir(dir.path("crash-reports")).expect("没有报告").map(|e| e.unwrap().path()).collect();
    let [report] = reports.as_slice() else { panic!("要正好一份：{reports:?}") };
    let name = report.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("crash-") && name.ends_with("-server.txt"), "{name}");
    let text = std::fs::read_to_string(report).unwrap();
    assert!(text.contains("看门狗") && text.contains("卡在："), "{text}");
}

/// 能力 dedicated-server / 需求「看门狗」 / 场景「关掉」
#[test]
fn watchdog_can_be_turned_off() {
    let dir = TempDir::with("max-tick-time=-1");
    let mut process = ServerProcess::start(&dir.0, Stdio::piped());
    let mut stdin = process.child.stdin.take().unwrap();
    stdin.write_all(b"forceload add 0 0 31 31\nfill 0 0 0 31 31 31 stone\nstop\n").unwrap();
    assert_eq!(process.wait_exit(), Some(0));
    assert!(!dir.path("crash-reports").exists());
}
