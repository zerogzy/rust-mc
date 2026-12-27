//! net-transport 的场景测试：地址和选路、握手、证书、WebSocket 过代理。

use crate::common;

use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use net::{
    Address, Bytes, ClientConfig, CloseReason, ConnectError, Connection, FilePins, Fingerprint, HandshakeCheck, Identity, Listener,
    MemoryPins, PinStore, QuicBind, RejectCode, Scheme, ServerAuth, ServerConfig, TRANSPORT_VERSION, Target,
    TransportKind, WsBind,
};
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair};
use tokio_tungstenite::tungstenite::{
    self, HandshakeError, WebSocket,
    client::IntoClientRequest,
    http::{HeaderName, HeaderValue},
};

// ---------- 辅助 ----------

/// 应该连不上的，取出错误。
fn failed(r: Result<Box<dyn Connection>, ConnectError>) -> ConnectError {
    match r {
        Ok(c) => panic!("不该连上：{:?}", c.info()),
        Err(e) => e,
    }
}

fn connected(r: Result<Box<dyn Connection>, ConnectError>) -> Box<dyn Connection> {
    r.unwrap_or_else(|e| panic!("应该连上：{e}（{e:?}）"))
}

fn transport(kind: Kind) -> TransportKind {
    match kind {
        Kind::Memory => TransportKind::Memory,
        Kind::Quic => TransportKind::Quic,
        Kind::Ws => TransportKind::WebSocket,
    }
}

fn with_payload(mut c: ClientConfig, payload: &'static str) -> ClientConfig {
    c.payload = Bytes::from_static(payload.as_bytes());
    c
}

/// 确认之前失败的那次没有留下连接：再连一条好的，服务端应该只接到这一条。
/// `good` 的 `payload` 要和失败的那次不同。
fn only_accepts(l: &Listener, kind: Kind, good: ClientConfig) {
    let payload = good.payload.clone();
    let _client = connected(connect(l, kind, good));
    let server = l.accept_timeout(LONG).expect("好的那条没有接到");
    assert_eq!(server.info().payload, payload, "{kind:?}：没通过握手的连接出现在 try_accept 里");
    assert!(l.try_accept().is_none(), "{kind:?}：多出一条连接");
    wait_until("服务端只剩一条连接", LONG, || l.connection_count() == 1);
}

/// 放行 `mods=a` 并回 `ok`，别的以"缺模组"拒绝。
fn mods_check() -> HandshakeCheck {
    Arc::new(|info| {
        if &info.payload[..] == b"mods=a" { Ok(Bytes::from_static(b"ok")) } else { Err("缺模组".into()) }
    })
}

type Raw = WebSocket<TcpStream>;

/// 不经过传输层，直接用 WebSocket 库连。
fn raw_upgrade(port: u16, path: &str, headers: &[(&str, &str)]) -> Result<Raw, tungstenite::Error> {
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(LONG)).unwrap();
    stream.set_write_timeout(Some(LONG)).unwrap();
    let mut request = format!("ws://127.0.0.1:{port}{path}").into_client_request().unwrap();
    for (k, v) in headers {
        request.headers_mut().insert(HeaderName::from_bytes(k.as_bytes()).unwrap(), HeaderValue::from_str(v).unwrap());
    }
    match tungstenite::client(request, stream) {
        Ok((ws, _)) => Ok(ws),
        Err(HandshakeError::Failure(e)) => Err(e),
        Err(HandshakeError::Interrupted(_)) => panic!("升级一直没有回应"),
    }
}

/// D12 的 `Hello` 帧（第 1 字节是帧类型 0）。
fn hello(transport_version: u16) -> Vec<u8> {
    let mut v = vec![0u8];
    v.extend_from_slice(b"RMCN");
    v.extend_from_slice(&transport_version.to_le_bytes());
    v.push(0);
    v.extend_from_slice(&(1u32 << 20).to_le_bytes());
    v.extend_from_slice(&[9; 32]); // X25519 公钥，这里用不到算出来的密钥
    v.extend_from_slice(&(VERSION.len() as u16).to_le_bytes());
    v.extend_from_slice(VERSION.as_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v
}

/// 发一帧握手，读回服务端的握手帧。返回（种类，种类后面的内容）。
fn raw_handshake(ws: &mut Raw, frame: Vec<u8>) -> (u8, Vec<u8>) {
    ws.send(tungstenite::Message::Binary(frame.into())).unwrap();
    let reply = loop {
        match ws.read().expect("没有收到握手的回应") {
            tungstenite::Message::Binary(b) => break b,
            tungstenite::Message::Ping(_) | tungstenite::Message::Pong(_) => {}
            m => panic!("握手的回应不是二进制帧：{m:?}"),
        }
    };
    assert!(reply.len() >= 8, "握手帧太短：{reply:?}");
    assert_eq!(reply[0], 0, "帧类型不是握手");
    assert_eq!(&reply[1..5], b"RMCN");
    assert_eq!(u16::from_le_bytes([reply[5], reply[6]]), TRANSPORT_VERSION);
    (reply[7], reply[8..].to_vec())
}

/// 自签名证书和它的 SHA-256（直接对 DER 算，不用被测的 `fingerprint`）。
fn self_signed() -> (Identity, Fingerprint) {
    let k = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let digest = ring::digest::digest(&ring::digest::SHA256, k.cert.der());
    let id = Identity::from_pem(&k.cert.pem(), &k.signing_key.serialize_pem()).unwrap();
    (id, Fingerprint(digest.as_ref().try_into().unwrap()))
}

/// 测试根证书（DER）和它签给 `localhost` 的服务器证书。
fn signed_by_test_root() -> (Bytes, Identity) {
    let mut root = CertificateParams::new(Vec::<String>::new()).unwrap();
    root.distinguished_name.push(DnType::CommonName, "rmc-test-root");
    root.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let root = CertifiedIssuer::self_signed(root, KeyPair::generate().unwrap()).unwrap();

    let mut leaf = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    leaf.distinguished_name.push(DnType::CommonName, "rmc-test-server");
    let key = KeyPair::generate().unwrap();
    let cert = leaf.signed_by(&key, &root).unwrap();
    (Bytes::copy_from_slice(root.der()), Identity::from_pem(&cert.pem(), &key.serialize_pem()).unwrap())
}

/// 在 `scheme`（QUIC 或 `wss://`）上用 `identity`、监听 `port` 的配置；另一种协议照常监听，当备用地址。
fn tls_config(scheme: Scheme, identity: &Identity, port: u16) -> ServerConfig {
    let addr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut c = server_config();
    match scheme {
        Scheme::Quic => c.quic = Some(QuicBind { addr, identity: identity.clone() }),
        Scheme::Wss => {
            let mut ws = WsBind::new(addr);
            ws.identity = Some(identity.clone());
            c.ws = Some(ws);
        }
        Scheme::Ws => unreachable!("ws:// 没有证书"),
    }
    with_binds(c)
}

fn tls_port(l: &Listener, scheme: Scheme) -> u16 {
    if scheme == Scheme::Quic { l.quic_addr().unwrap().port() } else { l.ws_addr().unwrap().port() }
}

/// 同一个服务端上另一种协议的地址，一定能连。
fn fallback(l: &Listener, scheme: Scheme) -> Target {
    if scheme == Scheme::Quic {
        target(Scheme::Ws, l.ws_addr().unwrap().port())
    } else {
        target(Scheme::Quic, l.quic_addr().unwrap().port())
    }
}

/// 占着一个没有人监听的 TCP 端口：它是一条已有连接的本地端口，系统不会再分给别人。
fn closed_tcp_port() -> (u16, impl Sized) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let s = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    (s.local_addr().unwrap().port(), (l, s))
}

/// 占着一个没有人收的 UDP 端口：套接字已经连到别处，收不到其他地址来的包。
fn closed_udp_port() -> (u16, impl Sized) {
    let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.connect(peer.local_addr().unwrap()).unwrap();
    (s.local_addr().unwrap().port(), (peer, s))
}

/// 临时目录，丢掉时删。
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("rmc-test-net-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------- 地址和选路 ----------

// net-transport / 地址和选路 / 解析地址
#[test]
fn parse_addresses() {
    for (text, scheme, host, port, path) in [
        ("quic://[::1]:7000", Scheme::Quic, "::1", 7000, ""),
        ("wss://play.example.com/mc", Scheme::Wss, "play.example.com", 443, "/mc"),
        ("ws://127.0.0.1:8080", Scheme::Ws, "127.0.0.1", 8080, "/"),
    ] {
        let a: Address = text.parse().unwrap_or_else(|e| panic!("{text} 应该能解析：{e}"));
        assert_eq!(a, Address { scheme, host: host.into(), port, path: path.into() }, "{text}");
        assert_eq!(a.to_string().parse::<Address>().as_ref(), Ok(&a), "{text} 写成字符串后解析不回来");
    }
    for text in ["http://a", "quic://a", "quic://a:7000/x"] {
        assert!(text.parse::<Address>().is_err(), "{text} 应该报错");
    }
}

// net-transport / 地址和选路 / 两种一起监听
#[test]
fn listens_on_both() {
    let l = listen(server_config());
    let quic = connected(connect(&l, Kind::Quic, client_config()));
    let ws = connected(connect(&l, Kind::Ws, client_config()));
    assert_eq!(quic.info().transport, TransportKind::Quic);
    assert_eq!(ws.info().transport, TransportKind::WebSocket);

    let mut got = Vec::new();
    wait_until("服务端接到两条连接", LONG, || {
        got.extend(l.try_accept());
        got.len() == 2
    });
    let kinds: Vec<_> = got.iter().map(|c| c.info().transport).collect();
    assert!(kinds.contains(&TransportKind::Quic) && kinds.contains(&TransportKind::WebSocket), "{kinds:?}");
}

// net-transport / 地址和选路 / UDP 不通时换 WebSocket
#[test]
fn falls_back_to_websocket() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let l = listen(server_config());
    let mut c = client_config();
    c.quic_timeout = Duration::from_millis(500);

    let start = Instant::now();
    let conn = connected(connect_to(
        vec![
            target(Scheme::Quic, silent.local_addr().unwrap().port()),
            target(Scheme::Ws, l.ws_addr().unwrap().port()),
        ],
        c,
    ));
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "用了 {took:?}");
    assert_eq!(conn.info().transport, TransportKind::WebSocket);

    // 确实先试过 QUIC。
    silent.set_read_timeout(Some(LONG)).unwrap();
    silent.recv_from(&mut [0; 4096]).expect("UDP 端口没有收到包");
}

// net-transport / 地址和选路 / 被拒绝时不换
#[test]
fn rejection_stops() {
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let mut s = server_config();
        s.check = Some(Arc::new(|_| Err("缺模组".into())));
        let first = listen(s);
        let port = if scheme == Scheme::Quic { first.quic_addr() } else { first.ws_addr() }.unwrap().port();
        let assert_rejected = |second: Target| {
            let c = with_payload(client_config(), "被拒的");
            match failed(connect_to(vec![target(scheme, port), second], c)) {
                ConnectError::Rejected { code, reason } => {
                    assert_eq!((code, reason.as_str()), (RejectCode::Check, "缺模组"), "{scheme:?}");
                }
                e => panic!("{scheme:?}：应该是被拒绝，得到 {e:?}"),
            }
        };

        // 第二个服务器能用，但没有接到这个客户端。
        let second = listen(server_config());
        assert_rejected(target(Scheme::Ws, second.ws_addr().unwrap().port()));
        only_accepts(&second, Kind::Ws, with_payload(client_config(), "好的"));

        // 换成裸的 TCP 监听，确认连 TCP 都没有连过去。
        let bare = TcpListener::bind("127.0.0.1:0").unwrap();
        bare.set_nonblocking(true).unwrap();
        assert_rejected(target(Scheme::Ws, bare.local_addr().unwrap().port()));
        let e = bare.accept().expect_err("被拒绝以后还连了第二个地址");
        assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock);
    }
}

// net-transport / 地址和选路 / 全都连不上
#[test]
fn all_failed_lists_each() {
    let (udp, _hold_udp) = closed_udp_port();
    let (tcp, _hold_tcp) = closed_tcp_port();
    let targets = vec![target(Scheme::Quic, udp), target(Scheme::Ws, tcp)];
    let addresses: Vec<_> = targets.iter().map(|t| t.address.clone()).collect();
    let mut c = client_config();
    c.quic_timeout = Duration::from_millis(500);
    c.ws_timeout = Duration::from_millis(500);

    let e = failed(connect_to(targets, c));
    let text = e.to_string();
    let ConnectError::AllFailed(list) = e else { panic!("应该是 AllFailed，得到 {e:?}") };
    assert_eq!(list.iter().map(|(a, _)| a.clone()).collect::<Vec<_>>(), addresses);
    for (a, why) in &list {
        assert!(!why.trim().is_empty(), "{a} 没有写原因");
        assert!(text.contains(&a.to_string()) && text.contains(why.as_str()), "错误文字里少了 {a}：{text}");
    }
}

// ---------- 握手 ----------

// net-transport / 握手 / 版本不对
#[test]
fn game_version_mismatch() {
    for kind in ALL {
        let l = listen(ServerConfig::new("0.2"));
        match failed(connect(&l, kind, with_payload(ClientConfig::new("0.1"), "旧的"))) {
            ConnectError::Rejected { code, reason } => {
                assert_eq!(code, RejectCode::GameVersion, "{kind:?}");
                assert!(reason.contains("0.1") && reason.contains("0.2"), "{kind:?}：原因里要有两个版本：{reason}");
            }
            e => panic!("{kind:?}：应该是被拒绝，得到 {e:?}"),
        }
        only_accepts(&l, kind, with_payload(ClientConfig::new("0.2"), "新的"));
    }
}

// net-transport / 握手 / 传输版本不对
#[test]
fn transport_version_mismatch() {
    let l = listen(server_config());
    let port = l.ws_addr().unwrap().port();

    // 版本号后面的内容以后会变，读不懂也要回 `Protocol`（D6：只有前 6 字节永远不变）。
    let mut unknown_body = hello(999)[..7].to_vec();
    unknown_body.extend_from_slice(&[0xEE; 3]);
    for frame in [hello(999), unknown_body] {
        let mut ws = raw_upgrade(port, "/", &[]).unwrap();
        let (kind, body) = raw_handshake(&mut ws, frame);
        assert_eq!(kind, 2, "应该是 Reject");
        assert_eq!(body[0], 0, "拒绝代码应该是 Protocol");
        let len = u16::from_le_bytes([body[1], body[2]]) as usize;
        assert_eq!(body.len(), 3 + len, "原因的长度对不上");
        assert!(std::str::from_utf8(&body[3..]).is_ok(), "原因不是 UTF-8");
    }
    assert!(l.try_accept().is_none(), "传输版本不对的连接出现在 try_accept 里");

    // 同样的帧只把版本号改对就能过，说明上面被拒绝是因为版本号。
    let mut ws = raw_upgrade(port, "/", &[]).unwrap();
    assert_eq!(raw_handshake(&mut ws, hello(TRANSPORT_VERSION)).0, 1, "应该是 Welcome");
}

// net-transport / 握手 / 上层的检查
#[test]
fn server_check() {
    for kind in ALL {
        let mut s = server_config();
        s.check = Some(mods_check());
        let l = listen(s);

        let client = connected(connect(&l, kind, with_payload(client_config(), "mods=a")));
        let server = l.accept_timeout(LONG).expect("服务端没有接到连接");
        assert_eq!(&client.info().payload[..], b"ok", "{kind:?}");
        assert_eq!(&server.info().payload[..], b"mods=a", "{kind:?}");
        assert_eq!(client.info().transport, transport(kind));
        assert_eq!(server.info().transport, transport(kind));
        drop((client, server));
        wait_until("第一条连接关掉", LONG, || l.connection_count() == 0);

        match failed(connect(&l, kind, with_payload(client_config(), "mods=b"))) {
            ConnectError::Rejected { code, reason } => {
                assert_eq!((code, reason.as_str()), (RejectCode::Check, "缺模组"), "{kind:?}");
            }
            e => panic!("{kind:?}：应该是被拒绝，得到 {e:?}"),
        }
        only_accepts(&l, kind, with_payload(client_config(), "mods=a"));
    }
}

// net-transport / 握手 / 客户端的检查
#[test]
fn client_check() {
    for kind in ALL {
        let mut s = server_config();
        s.check = Some(Arc::new(|_| Ok(Bytes::from_static(b"registry=2"))));
        let l = listen(s);

        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let mut c = client_config();
        c.check = Some(Arc::new(move |info| {
            log.lock().unwrap().push(info.payload.clone());
            Err("注册表对不上".into())
        }));
        match failed(connect(&l, kind, c)) {
            ConnectError::CheckFailed(why) => assert_eq!(why, "注册表对不上", "{kind:?}"),
            e => panic!("{kind:?}：应该是客户端的检查没通过，得到 {e:?}"),
        }
        assert_eq!(*seen.lock().unwrap(), [Bytes::from_static(b"registry=2")], "{kind:?}：检查看到的数据不对");

        if kind == Kind::Memory {
            // 两端的检查当场做完，服务端不会接到。
            assert!(l.try_accept().is_none(), "内存通道：没通过客户端检查的连接出现在 try_accept 里");
        } else {
            // 服务端已经放行，先接到，再以客户端给的原因关闭（D13）。
            let server = l.accept_timeout(LONG).expect("服务端没有接到连接");
            assert_eq!(wait_closed(&*server), CloseReason::Remote("注册表对不上".into()), "{kind:?}");
        }
        wait_until("服务端没有剩下连接", LONG, || l.connection_count() == 0);
    }
}

// ---------- 证书 ----------

/// `localhost` 在 Windows 上先解析出 `::1`，服务端只听 127.0.0.1，要等平分到的 1.5 秒才换；
/// 所以两个客户端同时连，整个用例约 2 秒。
fn public_certificate(scheme: Scheme) {
    let (root, identity) = signed_by_test_root();
    let l = NET.listen(tls_config(scheme, &identity, 0)).unwrap();
    let mut address = address(scheme, tls_port(&l, scheme));
    let mut c = client_config();
    c.quic_timeout = Duration::from_secs(3);
    c.ws_timeout = Duration::from_secs(3);

    // 域名对不上的也不行：证书只签给 localhost。
    let auth = ServerAuth::Public { extra_roots: vec![root] };
    let by_ip = Target { address: address.clone(), auth: auth.clone() };
    let e = failed(connect_to(vec![by_ip], c.clone()));
    assert!(matches!(e, ConnectError::Certificate(_)), "{scheme:?}：域名不对应该是证书错误，得到 {e:?}");

    address.host = "localhost".into();
    let with_root = Target { address: address.clone(), auth };
    let without_root = Target { address, auth: ServerAuth::Public { extra_roots: Vec::new() } };
    let mut good = NET.connect(vec![with_root], c.clone());
    // 后面跟一个能用的地址：证书不对时要停下，不换过去。
    let mut bad = NET.connect(vec![without_root, fallback(&l, scheme)], c);

    let good = connected(good.wait_timeout(LONG).expect("连接一直没有结果"));
    assert_eq!(good.info().transport, transport(if scheme == Scheme::Quic { Kind::Quic } else { Kind::Ws }));
    let e = failed(bad.wait_timeout(LONG).expect("连接一直没有结果"));
    assert!(matches!(e, ConnectError::Certificate(_)), "{scheme:?}：应该是证书错误，得到 {e:?}");
}

// net-transport / 证书 / 正式证书
#[test]
fn public_certificate_quic() {
    public_certificate(Scheme::Quic);
}

// net-transport / 证书 / 正式证书
#[test]
fn public_certificate_wss() {
    public_certificate(Scheme::Wss);
}

fn pinned_certificate(scheme: Scheme) {
    let (old, old_print) = self_signed();
    let (new, new_print) = self_signed();
    assert_ne!(old_print, new_print);

    let l = NET.listen(tls_config(scheme, &old, 0)).unwrap();
    let port = tls_port(&l, scheme);
    let address = address(scheme, port);
    let key = address.host_port();
    let pins = Arc::new(MemoryPins::default());
    let pinned = Target { address, auth: ServerAuth::Pinned(pins.clone()) };

    assert_eq!(pins.get(&key), None);
    for round in 1..=2 {
        let client = connected(connect_to(vec![pinned.clone()], client_config()));
        assert_eq!(pins.get(&key), Some(old_print), "{scheme:?}：第 {round} 次连上后记的指纹不对");
        let server = l.accept_timeout(LONG).expect("服务端没有接到连接");
        drop((client, server));
        wait_until("连接关掉", LONG, || l.connection_count() == 0);
    }

    // 换证书、端口不变。旧的监听在后台收掉，端口放出来之前绑不上，等一下。
    drop(l);
    let mut again = None;
    wait_until("原来的端口能再监听", LONG, || {
        again = NET.listen(tls_config(scheme, &new, port)).ok();
        again.is_some()
    });
    let l = again.unwrap();

    // 后面跟一个能用的地址：指纹不对时要停下，不换过去。
    match failed(connect_to(vec![pinned, fallback(&l, scheme)], client_config())) {
        ConnectError::PinMismatch { expected, got, .. } => {
            assert_eq!((expected, got), (old_print, new_print), "{scheme:?}：旧、新指纹不对");
        }
        e => panic!("{scheme:?}：应该是 PinMismatch，得到 {e:?}"),
    }
    assert_eq!(pins.get(&key), Some(old_print), "{scheme:?}：记下的指纹被改了");
}

// net-transport / 证书 / 认指纹
#[test]
fn pinned_certificate_quic() {
    pinned_certificate(Scheme::Quic);
}

// net-transport / 证书 / 认指纹
#[test]
fn pinned_certificate_wss() {
    pinned_certificate(Scheme::Wss);
}

// net-transport / 证书 / 指纹存进文件
#[test]
fn pins_in_file() {
    let dir = TempDir::new("pins");
    let path = dir.0.join("pins.txt");
    let (identity, print) = self_signed();
    let l = NET.listen(tls_config(Scheme::Quic, &identity, 0)).unwrap();
    let address = address(Scheme::Quic, tls_port(&l, Scheme::Quic));
    let key = address.host_port();
    let connect_with = |pins: FilePins| {
        let auth = ServerAuth::Pinned(Arc::new(pins));
        connected(connect_to(vec![Target { address: address.clone(), auth }], client_config()))
    };

    drop(connect_with(FilePins::open(&path).unwrap()));
    assert_eq!(FilePins::open(&path).unwrap().get(&key), Some(print), "重新读文件得到的指纹不对");

    // 前后夹上坏行，再加一条别的服务器。
    let saved = std::fs::read_to_string(&path).unwrap();
    let other = Fingerprint([0xAB; 32]);
    let text = format!("坏行\nshort.example:1 abcd\n\n{saved}\nbad.example:2 {}\nother.example:3 {other}\n", "z".repeat(64));
    std::fs::write(&path, text).unwrap();
    let pins = FilePins::open(&path).expect("有坏行时也要能打开");
    assert_eq!(pins.get(&key), Some(print), "坏行影响了别的行");
    assert_eq!(pins.get("other.example:3"), Some(other), "坏行影响了后面的行");
    assert_eq!(pins.get("short.example:1"), None);
    assert_eq!(pins.get("bad.example:2"), None);
    drop(connect_with(pins));
}

// net-transport / 证书 / 不验证只许回环
//
// "没有发出任何包"在测试里看不到（要抓包），这里查的是当场失败、不等时限、也不去试后面的地址。
#[test]
fn insecure_only_loopback() {
    let l = listen(server_config());
    for text in ["quic://192.0.2.1:7000", "wss://192.0.2.1:7000/"] {
        let address: Address = text.parse().unwrap();
        let first = Target { address: address.clone(), auth: ServerAuth::Insecure };
        let mut c = with_payload(client_config(), "不该到");
        c.quic_timeout = LONG;
        c.ws_timeout = LONG;

        let start = Instant::now();
        let e = failed(connect_to(vec![first, target(Scheme::Ws, l.ws_addr().unwrap().port())], c));
        let took = start.elapsed();
        assert!(took < Duration::from_secs(1), "{text}：应该当场失败，用了 {took:?}");
        match e {
            ConnectError::InsecureNotLoopback(a) => assert_eq!(a, address),
            e => panic!("{text}：应该是只许回环地址，得到 {e:?}"),
        }
    }
    only_accepts(&l, Kind::Ws, with_payload(client_config(), "好的"));
}

// ---------- WebSocket 过代理 ----------

// net-transport / WebSocket 过代理 / 路径
#[test]
fn websocket_path() {
    let mut ws = WsBind::new("127.0.0.1:0".parse().unwrap());
    ws.path = "/mc".into();
    let mut s = server_config();
    s.ws = Some(ws);
    let l = listen(s);
    let port = l.ws_addr().unwrap().port();
    let at = |path: &str| {
        let mut t = target(Scheme::Ws, port);
        t.address.path = path.into();
        t
    };

    let e = failed(connect_to(vec![at("/other")], client_config()));
    assert!(e.to_string().contains("404"), "原因里要有 404：{e}");
    match raw_upgrade(port, "/other", &[]) {
        Err(tungstenite::Error::Http(r)) => assert_eq!(r.status().as_u16(), 404),
        Err(e) => panic!("应该回 404，得到 {e:?}"),
        Ok(_) => panic!("/other 不该接受升级"),
    }

    connected(connect_to(vec![at("/mc")], client_config()));
}

// net-transport / WebSocket 过代理 / 真实地址
#[test]
fn real_ip() {
    const LIST: &str = "1.1.1.1, 203.0.113.7, 127.0.0.1";
    let localhost: IpAddr = "127.0.0.1".parse().unwrap();
    let client: IpAddr = "203.0.113.7".parse().unwrap();
    for (trusted, header, sent, want) in [
        (None, "X-Forwarded-For", LIST, localhost),
        (Some("127.0.0.0/8"), "X-Forwarded-For", LIST, client),
        // 头的名字是配置的，换了名字就不看 X-Forwarded-For。
        (Some("127.0.0.0/8"), "CF-Connecting-IP", "203.0.113.7", client),
    ] {
        let mut ws = WsBind::new("127.0.0.1:0".parse().unwrap());
        ws.trusted_proxies = trusted.iter().map(|r| r.parse().unwrap()).collect();
        ws.real_ip_header = header.into();
        let mut s = server_config();
        s.ws = Some(ws);
        let l = listen(s);

        let mut headers = vec![(header, sent)];
        if header != "X-Forwarded-For" {
            headers.push(("X-Forwarded-For", "198.51.100.9"));
        }
        let mut raw = raw_upgrade(l.ws_addr().unwrap().port(), "/", &headers).unwrap();
        assert_eq!(raw_handshake(&mut raw, hello(TRANSPORT_VERSION)).0, 1, "应该是 Welcome");
        let server = l.accept_timeout(LONG).expect("服务端没有接到连接");
        assert_eq!(server.info().ip, Some(want), "可信代理 {trusted:?}，头 {header}");
        assert_eq!(server.info().remote.map(|a| a.ip()), Some(localhost), "直接连过来的地址不该变");
    }
}

// server-limits / 每个地址的连接数：隔着受信的代理时按真地址算
#[test]
fn per_address_limit_uses_real_ip() {
    let mut ws = WsBind::new("127.0.0.1:0".parse().unwrap());
    ws.trusted_proxies = vec!["127.0.0.0/8".parse().unwrap()];
    let mut s = server_config();
    s.ws = Some(ws);
    s.max_connections_per_ip = Some(1);
    let l = listen(s);
    let port = l.ws_addr().unwrap().port();
    let mut kept = Vec::new();
    // 都从 127.0.0.1 这个代理来：不同的人各算各的，同一个人的第二条不行（1 = Welcome，2 = Reject）
    for (ip, want) in [("203.0.113.7", 1), ("203.0.113.8", 1), ("203.0.113.7", 2)] {
        let mut raw = raw_upgrade(port, "/", &[("X-Forwarded-For", ip)]).unwrap();
        assert_eq!(raw_handshake(&mut raw, hello(TRANSPORT_VERSION)).0, want, "{ip}");
        kept.push(raw);
    }
}
