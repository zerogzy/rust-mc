//! 能力 trusted-proxies 的场景测试（openspec 变更 server-transfer）：放在代理后面的服务器认得客户端真正的 IP。
//!
//! 客户端是真的，不会自己写请求头；中间隔一个回环上的 [`Proxy`]，像真的代理那样往升级请求里加一行。
//! 只用回环地址，端口由系统分配。

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use net::Scheme;
use server::DedicatedServer;

use crate::server_transfer::{Client, LONG, TempDir, admitted, refused};

const BANNED: &str = "203.0.113.7";
const OTHER: &str = "203.0.113.8";
const BANNED_KEY: &str = "multiplayer.disconnect.banned_ip.reason";

// ---------------------------------------------------------------- 代理

/// 开着的套接字；要停了是 `None`。
type Sockets = Arc<Mutex<Option<Vec<TcpStream>>>>;

/// 只转发一条连接：升级请求里加一行，别的原样来回。丢掉时断开、等线程结束。
struct Proxy {
    addr: SocketAddr,
    sockets: Sockets,
    thread: Option<JoinHandle<()>>,
}

impl Proxy {
    /// `header` 是整行，不带换行。
    fn start(target: SocketAddr, header: String) -> Proxy {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        // 没有人连的时候也停得下来
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let sockets: Sockets = Arc::new(Mutex::new(Some(Vec::new())));
        let shared = sockets.clone();
        let thread = std::thread::spawn(move || {
            let client = loop {
                match listener.accept() {
                    Ok((client, _)) => break client,
                    Err(_) if shared.lock().unwrap().is_none() => return,
                    Err(_) => std::thread::sleep(Duration::from_millis(1)),
                }
            };
            if let Err(e) = forward(client, target, &header, &shared) {
                // 服务器或客户端先断开也走到这里；真有问题时客户端那边会报连不上
                eprintln!("代理：{e}");
            }
        });
        Proxy { addr, sockets, thread: Some(thread) }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        let open = self.sockets.lock().unwrap_or_else(|e| e.into_inner()).take();
        for s in open.into_iter().flatten() {
            let _ = s.shutdown(Shutdown::Both);
        }
        let _ = self.thread.take().unwrap().join();
    }
}

/// 记下来，停的时候好断开；已经要停了就不往下走。
fn keep(sockets: &Sockets, s: &TcpStream) -> io::Result<()> {
    let copy = s.try_clone()?;
    match sockets.lock().unwrap().as_mut() {
        Some(all) => all.push(copy),
        None => return Err(io::Error::other("要停了")),
    }
    Ok(())
}

fn forward(mut client: TcpStream, target: SocketAddr, header: &str, sockets: &Sockets) -> io::Result<()> {
    keep(sockets, &client)?;
    // Windows 上接来的套接字跟着监听的那个，也是非阻塞的
    client.set_nonblocking(false)?;
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(LONG))?;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        client.read_exact(&mut byte)?;
        head.push(byte[0]);
        if head.len() > 16 * 1024 {
            return Err(io::Error::other("请求头一直没有完"));
        }
    }
    client.set_read_timeout(None)?;
    // 插在最后那个空行前面
    head.truncate(head.len() - 2);
    head.extend_from_slice(format!("{header}\r\n\r\n").as_bytes());

    let mut server = TcpStream::connect(target)?;
    keep(sockets, &server)?;
    server.set_nodelay(true)?;
    server.write_all(&head)?;
    let (from_client, to_server) = (client.try_clone()?, server.try_clone()?);
    let up = std::thread::spawn(move || pump(from_client, to_server));
    pump(server, client);
    let _ = up.join();
    Ok(())
}

/// 一个方向，转到读完为止。只关写的那一半：另一个方向可能还有没送完的。
fn pump(mut from: TcpStream, mut to: TcpStream) {
    let _ = io::copy(&mut from, &mut to);
    let _ = to.shutdown(Shutdown::Write);
}

// ---------------------------------------------------------------- 准备

/// 起一个封了 [`BANNED`] 的服务器。
#[track_caller]
fn start(dir: &TempDir) -> DedicatedServer {
    let mut server = dir.start();
    let out = server.execute_console(&format!("ban-ip {BANNED}"));
    assert!(server.player_list_mut().ip_bans.contains(&BANNED.to_owned()), "前提：封上了：{out:?}");
    server
}

/// 经代理连来，请求头里有这一行。返回的代理要留到客户端用完。
fn through(server: &DedicatedServer, header: &str, name: &str) -> (Proxy, Client) {
    let proxy = Proxy::start(server.ws_addr().expect("没有听 WebSocket"), header.to_owned());
    let client = Client::connect(Scheme::Ws, proxy.addr, name, b"");
    (proxy, client)
}

/// 经代理连来，应当进不去，返回原因的语言键。
#[track_caller]
fn turned_away(server: &mut DedicatedServer, header: &str, name: &str) -> String {
    let (_proxy, client) = through(server, header, name);
    refused(server, client, name)
}

/// 经代理连来，应当进得去；服务器看到的 IP 应当是 `ip`：日志里写的，和 `ban-ip <玩家>` 封到的。
#[track_caller]
fn let_in_as(server: &mut DedicatedServer, header: &str, name: &str, ip: &str) {
    server.log_lines();
    let (_proxy, client) = through(server, header, name);
    let _client = admitted(server, client, name);
    let log = server.log_lines();
    assert!(log.iter().any(|l| l.contains(&format!("{name}[{ip}]"))), "日志里 {name} 的 IP 应当是 {ip}：{log:#?}");

    let bans = |s: &mut DedicatedServer| s.player_list_mut().ip_bans.contains(&ip.to_owned());
    assert!(!bans(server), "前提：{ip} 还没封");
    let out = server.execute_console(&format!("ban-ip {name}"));
    assert!(bans(server), "按玩家封的应当是 {ip}：{out:?}");
}

// ---------------------------------------------------------------- 信任的代理

/// 能力 trusted-proxies / 需求「信任的代理」 / 场景「封禁的是客户端」
#[test]
fn bans_hit_the_client_behind_the_proxy() {
    let dir = TempDir::with("rmc-trusted-proxies=127.0.0.1");
    let mut server = start(&dir);
    assert_eq!(turned_away(&mut server, &format!("X-Forwarded-For: {BANNED}"), "Alice"), BANNED_KEY);
    let_in_as(&mut server, &format!("X-Forwarded-For: {OTHER}"), "Bob", OTHER);
}

/// 能力 trusted-proxies / 需求「信任的代理」 / 场景「没有信任谁」
///
/// 另外查信任的是别处的：直接连来的不在里面，也不看请求头。
#[test]
fn header_from_an_untrusted_address_is_ignored() {
    for extra in ["", "rmc-trusted-proxies=10.0.0.0/8"] {
        let dir = TempDir::with(extra);
        let mut server = start(&dir);
        let_in_as(&mut server, &format!("X-Forwarded-For: {BANNED}"), "Alice", "127.0.0.1");
    }
}

/// 能力 trusted-proxies / 需求「信任的代理」 / 场景「写错」
///
/// 规格里的例子从回环连来看不出信没信，所以再查一次对的那段正好是 127.0.0.1 的。
#[test]
fn one_bad_range_turns_the_whole_list_off() {
    for value in ["10.0.0.0/8,abc", "127.0.0.1,abc"] {
        let dir = TempDir::with(&format!("rmc-trusted-proxies={value}"));
        let mut server = dir.start();
        let log = server.log_lines();
        let about: Vec<&String> = log.iter().filter(|l| l.contains("rmc-trusted-proxies")).collect();
        assert!(matches!(about[..], [line] if line.contains("WARN")), "{value}：要有一条警告：{log:#?}");
        assert!(server.properties().rmc_trusted_proxies.is_empty(), "{value}：一个都不信任");
        let_in_as(&mut server, &format!("X-Forwarded-For: {BANNED}"), "Alice", "127.0.0.1");
    }
}

/// 能力 trusted-proxies / 需求「信任的代理」：请求头的名字是 `rmc-real-ip-header` 写的那个，别的不看；信任的可以写几段
#[test]
fn real_ip_header_can_be_changed() {
    let dir = TempDir::with("rmc-trusted-proxies=10.0.0.0/8, 127.0.0.0/8\nrmc-real-ip-header=CF-Connecting-IP");
    let mut server = start(&dir);
    assert_eq!(turned_away(&mut server, &format!("CF-Connecting-IP: {BANNED}"), "Alice"), BANNED_KEY);
    let_in_as(&mut server, &format!("CF-Connecting-IP: {OTHER}"), "Bob", OTHER);
    // 默认的那个这时不算数
    let_in_as(&mut server, &format!("X-Forwarded-For: {BANNED}"), "Carol", "127.0.0.1");
}
