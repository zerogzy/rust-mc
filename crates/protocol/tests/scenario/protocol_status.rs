//! 能力 net-protocol 的场景测试：需求「状态查询」（openspec 变更 dedicated-server；图标是 multiplayer-screens）。

use crate::common;

use std::any::Any;
use std::fmt::Debug;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use net::{Bytes, Limits};
use protocol::packets::{Hello, LoginFinished};
use protocol::status::{
    self, PingRequest, PongResponse, StatusError, StatusPlayers, StatusRequest, StatusResponse, StatusVersion,
};
use protocol::*;

/// 按给定的内容回答状态，记下被问了几次。
struct StatusHooks {
    status: Option<ServerStatus>,
    asked: usize,
}

impl ServerHooks for StatusHooks {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        Arc::default()
    }

    fn status(&mut self) -> Option<ServerStatus> {
        self.asked += 1;
        self.status.clone()
    }
}

/// 服务端，和它报告过几次有人进游戏。
struct StatusServer {
    inner: ServerConnectionListener,
    hooks: StatusHooks,
    joined: usize,
}

impl StatusServer {
    fn new(kind: Kind, status: Option<ServerStatus>) -> StatusServer {
        let options = ServerOptions { connection: options(kind), ..Default::default() };
        StatusServer {
            inner: ServerConnectionListener::new(listen_net(Limits::default()), plain_protocols(), options),
            hooks: StatusHooks { status, asked: 0 },
            joined: 0,
        }
    }

    fn step(&mut self) {
        self.inner.tick(&mut self.hooks);
        let joined = &mut self.joined;
        self.inner.process(&mut (), |_, e| *joined += matches!(e, ServerEvent::PlayerJoined { .. }) as usize);
    }

    /// 在另一个线程上查一次状态，这边推进服务端，直到有结果。
    fn query(&mut self, kind: Kind) -> Result<(ServerStatus, Duration), StatusError> {
        let connection = connect_net(self.inner.listener(), kind, Limits::default());
        let asking = std::thread::spawn(move || status::query(connection, &plain_protocols(), LONG));
        // `query` 自己最多等 LONG，这里多留一点，免得它报超时之前这边先失败
        let end = Instant::now() + LONG * 2;
        while !asking.is_finished() {
            assert!(Instant::now() < end, "{kind:?}：查询一直没有结束");
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        asking.join().expect("查询的线程出错了")
    }

    fn wait_no_connections(&mut self, kind: Kind) {
        wait_until(&format!("{kind:?}：连接关掉"), || {
            self.step();
            self.inner.connection_count() == 0
        });
    }
}

/// 停在登录阶段、自己决定发什么的客户端。
struct RawClient {
    connection: Connection,
    received: Vec<Received>,
}

impl RawClient {
    fn connect(server: &StatusServer, kind: Kind) -> RawClient {
        let connection = connect_net(server.inner.listener(), kind, Limits::default());
        let mut connection = Connection::new(connection, options(kind));
        let protocols = plain_protocols();
        let login = |flow| protocols.get(ConnectionProtocol::Login, flow).bind(None);
        connection.setup_inbound_protocol(login(PacketFlow::Clientbound));
        connection.handle().setup_outbound_protocol(login(PacketFlow::Serverbound));
        RawClient { connection, received: Vec::new() }
    }

    fn step(&mut self) {
        while let Some(r) = self.connection.receive() {
            self.received.push(r);
        }
    }

    fn count<T: Any>(&self) -> usize {
        self.received.iter().filter(|r| r.is::<T>()).count()
    }

    fn wait_closed(&mut self, server: &mut StatusServer, what: &str) {
        wait_until(what, || {
            server.step();
            self.step();
            self.connection.closed().is_some()
        });
    }
}

/// 说明"你好"、上限 20、在线 2、样本两个档案。
fn sample_status() -> ServerStatus {
    ServerStatus {
        description: Component::literal("你好"),
        players: Some(StatusPlayers {
            max: 20,
            online: 2,
            sample: vec![GameProfile::offline("Alice"), GameProfile::offline("Bob")],
        }),
        // 大小版本写成不同的数，编解码弄混了看得出来
        version: StatusVersion { name: GAME_VERSION.into(), major: 7, minor: 9 },
        favicon: None,
        enforces_secure_chat: false,
    }
}

/// 改版本号时三处要一起改：握手比的字符串和状态里的大小版本说的是同一个版本
#[test]
fn handshake_version_matches_the_status_version() {
    assert_eq!(HANDSHAKE_VERSION, StatusVersion::current().to_string());
}

/// 能力 net-protocol / 需求「状态查询」 / 场景「查到状态」
#[test]
fn query_gets_the_status() {
    for kind in ALL {
        let mut server = StatusServer::new(kind, Some(sample_status()));
        let (status, round_trip) = server.query(kind).unwrap_or_else(|e| panic!("{kind:?}：没查到：{e}"));
        assert_eq!(status, sample_status(), "{kind:?}");
        assert!(round_trip < LONG, "{kind:?}：往返时间不对：{round_trip:?}");
        assert_eq!(server.hooks.asked, 1, "{kind:?}：只该问一次调用方");

        server.wait_no_connections(kind);
        assert_eq!(server.joined, 0, "{kind:?}：查状态不算进游戏");
    }
}

/// 能力 net-protocol / 需求「状态查询」 / 场景「不回答」
#[test]
fn no_status_closes_the_connection() {
    for kind in ALL {
        let mut server = StatusServer::new(kind, None);
        let result = server.query(kind);
        assert!(matches!(result, Err(StatusError::Closed(_))), "{kind:?}：应当是连接被关，得到 {result:?}");
        assert_eq!(server.hooks.asked, 1, "{kind:?}：要由调用方决定回不回答");

        server.wait_no_connections(kind);
        assert_eq!(server.joined, 0, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「状态查询」 / 场景「只答一次」
#[test]
fn second_status_request_disconnects() {
    for kind in ALL {
        let mut server = StatusServer::new(kind, Some(sample_status()));
        let mut client = RawClient::connect(&server, kind);
        client.connection.handle().send(StatusRequest).unwrap();
        wait_until(&format!("{kind:?}：第一次的回答"), || {
            server.step();
            client.step();
            assert_eq!(client.connection.closed(), None, "{kind:?}：第一次就断开了");
            client.count::<StatusResponse>() > 0
        });
        let answer = client.received.iter().find_map(|r| r.get::<StatusResponse>()).unwrap();
        assert_eq!(answer, &StatusResponse(sample_status()), "{kind:?}");

        client.connection.handle().send(StatusRequest).unwrap();
        client.wait_closed(&mut server, &format!("{kind:?}：第二次以后断开"));
        assert_eq!(client.count::<StatusResponse>(), 1, "{kind:?}：第二次不该再回答");
        server.wait_no_connections(kind);
        assert_eq!(server.joined, 0, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「状态查询」 / 场景「登录以后不认」
#[test]
fn status_request_after_hello_disconnects() {
    for kind in ALL {
        let mut server = StatusServer::new(kind, Some(sample_status()));
        let mut client = RawClient::connect(&server, kind);
        let hello = Hello { name: "Alice".into(), id: Uuid::offline_player("Alice") };
        client.connection.handle().send(hello).unwrap();
        wait_until(&format!("{kind:?}：hello 被接受"), || {
            server.step();
            client.step();
            assert_eq!(client.connection.closed(), None, "{kind:?}：hello 就断开了");
            client.count::<LoginFinished>() > 0
        });

        client.connection.handle().send(StatusRequest).unwrap();
        client.wait_closed(&mut server, &format!("{kind:?}：断开"));
        assert_eq!(client.count::<StatusResponse>(), 0, "{kind:?}：不该回答");
        assert_eq!(server.hooks.asked, 0, "{kind:?}：不该去问调用方");
        server.wait_no_connections(kind);
        assert_eq!(server.joined, 0, "{kind:?}");
    }
}

/// 编码再解码，内容相等；每一种截短都要报错。
fn round_trip<T: Any + Send + Sync + PartialEq + Debug>(flow: PacketFlow, packet: T) {
    let info = plain_protocols().get(ConnectionProtocol::Login, flow).bind(None);
    let bytes = info.encode(&packet).unwrap_or_else(|e| panic!("{packet:?} 编不了：{e}"));
    let back = info.decode(&bytes).unwrap_or_else(|e| panic!("{packet:?} 解不了：{e}"));
    assert_eq!(back.get::<T>(), Some(&packet));
    for n in 0..bytes.len() {
        assert!(info.decode(&bytes[..n]).is_err(), "{packet:?} 共 {} 字节，截到 {n} 字节还能解", bytes.len());
    }
}

/// 能力 net-protocol / 需求「状态查询」 / 场景「查询的包往返」
#[test]
fn status_packets_round_trip() {
    round_trip(PacketFlow::Serverbound, StatusRequest);
    for time in [0, 1, -1, 1_234_567_890_123, i64::MIN, i64::MAX] {
        round_trip(PacketFlow::Serverbound, PingRequest(time));
        round_trip(PacketFlow::Clientbound, PongResponse(time));
    }
    round_trip(PacketFlow::Clientbound, StatusResponse(sample_status()));
    round_trip(PacketFlow::Clientbound, StatusResponse(ServerStatus { players: None, ..sample_status() }));
}

/// 能力 net-protocol / 需求「状态查询」 / 场景「带图标」
#[test]
fn status_carries_the_icon() {
    let small = Bytes::from_static(b"\x89PNG\r\n\x1a\n\x00\xff");
    // 有玩家信息和没有的都带一次，图标在它后面
    round_trip(PacketFlow::Clientbound, StatusResponse(ServerStatus { favicon: Some(small.clone()), ..sample_status() }));
    round_trip(
        PacketFlow::Clientbound,
        StatusResponse(ServerStatus { players: None, favicon: Some(small), ..sample_status() }),
    );

    // 真的图标有几千字节
    let icon: Bytes = (0..10_000u32).map(|i| (i * i % 251) as u8).collect::<Vec<u8>>().into();
    let want = ServerStatus { favicon: Some(icon), ..sample_status() };
    for kind in ALL {
        let mut server = StatusServer::new(kind, Some(want.clone()));
        let (status, _) = server.query(kind).unwrap_or_else(|e| panic!("{kind:?}：没查到：{e}"));
        assert_eq!(status, want, "{kind:?}");
    }
}
