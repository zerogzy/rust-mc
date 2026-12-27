//! 连接的阶段、阶段切换不乱序、通道分配、内存通道不编码、发送出错。

use crate::common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use net::{Bytes, Channel, CloseReason, Limits, Message};
use protocol::codec::{StreamCodec, byte_buf_codecs::VAR_INT, of, unit};
use protocol::packets::{ConfigurationAcknowledged, Hello};
use protocol::*;

// ---------- 测试包 ----------

/// 登记在 `C` 号通道的包（7 是不可靠）。`n` 是这条通道上的第几个。
struct Msg<const C: usize> {
    n: u32,
    data: Vec<u8>,
}

const MSG_IDS: [&str; 8] =
    ["test:m0", "test:m1", "test:m2", "test:m3", "test:m4", "test:m5", "test:m6", "test:unreliable"];

const CHANNELS: [PacketChannel; 8] = [
    PacketChannel::Control,
    PacketChannel::Chunk,
    PacketChannel::Entity,
    PacketChannel::PlayerAction,
    PacketChannel::Chat,
    PacketChannel::World,
    PacketChannel::Payload,
    PacketChannel::Unreliable,
];

/// 内容由通道、序号和长度决定，收的一方能核对。
fn content(c: usize, n: u32, len: usize) -> Vec<u8> {
    (0..len).map(|i| (i as u32).wrapping_mul(7).wrapping_add(n * 31 + c as u32) as u8).collect()
}

fn add_msg<const C: usize>(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    let codec = of(
        |o, m: &Msg<C>| {
            o.write_var_int(m.n as i32);
            o.write_byte_array(&m.data)
        },
        |i| Ok(Msg::<C> { n: i.read_var_int()? as u32, data: i.read_byte_array()?.to_vec() }),
    );
    b.add_packet_sized(MSG_IDS[C], codec, PacketSpec::on(CHANNELS[C]), |m| m.data.len() + 8)
}

/// 八条通道各一种包。
fn add_msgs(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    let b = add_msg::<3>(add_msg::<2>(add_msg::<1>(add_msg::<0>(b))));
    add_msg::<7>(add_msg::<6>(add_msg::<5>(add_msg::<4>(b))))
}

fn send_on(h: &ConnectionHandle, c: usize, n: u32, len: usize) -> Result<(), SendError> {
    let data = content(c, n, len);
    match c {
        0 => h.send(Msg::<0> { n, data }),
        1 => h.send(Msg::<1> { n, data }),
        2 => h.send(Msg::<2> { n, data }),
        3 => h.send(Msg::<3> { n, data }),
        4 => h.send(Msg::<4> { n, data }),
        5 => h.send(Msg::<5> { n, data }),
        6 => h.send(Msg::<6> { n, data }),
        7 => h.send(Msg::<7> { n, data }),
        _ => unreachable!(),
    }
}

/// 是测试包的话，返回通道和序号；内容不对就失败。
fn read_msg(r: &Received) -> Option<(usize, u32)> {
    fn one<const C: usize>(r: &Received) -> Option<(usize, u32)> {
        let m = r.get::<Msg<C>>()?;
        assert_eq!(r.packet_type.id, MSG_IDS[C]);
        assert!(m.data == content(C, m.n, m.data.len()), "{} 第 {} 个的内容变了", MSG_IDS[C], m.n);
        Some((C, m.n))
    }
    one::<0>(r)
        .or_else(|| one::<1>(r))
        .or_else(|| one::<2>(r))
        .or_else(|| one::<3>(r))
        .or_else(|| one::<4>(r))
        .or_else(|| one::<5>(r))
        .or_else(|| one::<6>(r))
        .or_else(|| one::<7>(r))
}

/// 每条通道都从 0 开始一个不少、顺序不变，返回各收到几个。
fn check_order(msgs: impl IntoIterator<Item = (usize, u32)>) -> [u32; 8] {
    let mut next = [0; 8];
    for (c, n) in msgs {
        assert_eq!(n, next[c], "{} 的顺序不对", MSG_IDS[c]);
        next[c] += 1;
    }
    next
}

/// 编码必定失败的包。
struct Broken;

/// 登记 `Broken`，`encoded` 数编码函数调了几次。
fn add_broken(b: ProtocolInfoBuilder, spec: PacketSpec, encoded: &Arc<AtomicUsize>) -> ProtocolInfoBuilder {
    let encoded = encoded.clone();
    let codec = of(
        move |_, _: &Broken| {
            encoded.fetch_add(1, Ordering::SeqCst);
            Err(CodecError::new("故意的"))
        },
        |_| Ok(Broken),
    );
    b.add_packet("test:broken", codec, spec)
}

#[derive(Clone)]
struct Fence;

// ---------- 只有一对连接，两端一开始就在游戏阶段 ----------

struct Pair {
    client: Connection,
    server: Connection,
    to_client: Vec<Received>,
    to_server: Vec<Received>,
    _listener: net::Listener,
}

fn play_info(flow: PacketFlow, add: impl FnOnce(ProtocolInfoBuilder) -> ProtocolInfoBuilder) -> Arc<ProtocolInfo> {
    add(ProtocolInfoBuilder::new(ConnectionProtocol::Play, flow)).build().unwrap().bind(None)
}

impl Pair {
    /// 两个方向的包表都由 `add` 填。
    fn new(
        kind: Kind,
        limits: Limits,
        options: ConnectionOptions,
        add: impl Fn(ProtocolInfoBuilder) -> ProtocolInfoBuilder,
    ) -> Pair {
        let (client, server, listener) = net_pair(kind, limits);
        let mut client = Connection::new(client, options.clone());
        let mut server = Connection::new(server, options);
        let clientbound = play_info(PacketFlow::Clientbound, &add);
        let serverbound = play_info(PacketFlow::Serverbound, &add);
        client.setup_inbound_protocol(clientbound.clone());
        server.setup_inbound_protocol(serverbound.clone());
        client.handle().setup_outbound_protocol(serverbound);
        server.handle().setup_outbound_protocol(clientbound);
        Pair { client, server, to_client: Vec::new(), to_server: Vec::new(), _listener: listener }
    }

    fn step(&mut self) {
        self.client.flush();
        self.server.flush();
        while let Some(r) = self.client.receive() {
            self.to_client.push(r);
        }
        while let Some(r) = self.server.receive() {
            self.to_server.push(r);
        }
    }

    /// 推进到 `done`，中途断开就失败。
    fn run_until(&mut self, what: &str, done: impl Fn(&Pair) -> bool) {
        wait_until(what, || {
            self.step();
            self.assert_open();
            done(self)
        });
    }

    fn assert_open(&self) {
        assert_eq!((self.client.closed(), self.server.closed()), (None, None), "不该断开");
    }
}

// ---------- 全流程 ----------

fn game_protocols() -> Protocols {
    Protocols::new(Arc::default(), add_msgs, add_msgs).unwrap()
}

fn server_options(kind: Kind) -> ServerOptions {
    ServerOptions { connection: options(kind), ..Default::default() }
}

/// 服务端和一个已经进了游戏的客户端，以及服务端这边的句柄。
fn joined(kind: Kind, protocols: &Protocols) -> (Server, Client, ConnectionHandle) {
    let mut server = Server::new(protocols.clone(), server_options(kind), ServerData::default());
    let mut client = Client::connect(&server, kind, protocols.clone(), ClientOptions::new("Steve"));
    join(&mut server, &mut client);
    let handle = server.inner.players().next().unwrap().clone();
    (server, client, handle)
}

fn server_msgs(events: &[ServerEvent]) -> Vec<(usize, u32)> {
    let f = |e: &ServerEvent| match e {
        ServerEvent::Packet { packet, .. } => read_msg(packet),
        _ => None,
    };
    events.iter().filter_map(f).collect()
}

fn client_msgs(events: &[ClientEvent]) -> Vec<(usize, u32)> {
    let f = |e: &ClientEvent| match e {
        ClientEvent::Packet(packet) => read_msg(packet),
        _ => None,
    };
    events.iter().filter_map(f).collect()
}

struct Greeting(i32);

impl CustomPacketPayload for Greeting {
    const ID: &'static str = "testmod:greeting";
}

/// 记下收到的同步配置。
#[derive(Default)]
struct Configs(Vec<(String, Bytes)>);

impl ClientHooks for Configs {
    fn receive_synced_config(&mut self, file_name: &str, contents: &Bytes) {
        self.0.push((file_name.to_string(), contents.clone()));
    }
}

fn connect_to_play(kind: Kind) {
    let payloads = NetworkRegistry::setup_client(
        |event| {
            event
                .registrar("testmod", "1")
                .play_bidirectional(VAR_INT.map(Greeting, |g: &Greeting| g.0), |_, _| {});
        },
        |event| {
            event.register::<Greeting>(|_, _| {});
        },
    )
    .unwrap();
    let protocols = Protocols::new(payloads, add_msgs, add_msgs).unwrap();

    let (block, biome) = (id("minecraft:block"), id("minecraft:worldgen/biome"));
    let blocks = || RegistrySnapshot::in_order(["air", "stone", "dirt"].map(|n| id(&format!("minecraft:{n}"))));
    let entry = |name: &str, data: &'static [u8]| RegistryEntry {
        id: id(name),
        data: Bytes::from_static(data),
        known_pack: None,
    };
    let registries = RegistryAccess::builder()
        .built_in(block, blocks())
        .dynamic(biome, vec![entry("minecraft:plains", b"p"), entry("minecraft:desert", b"dd")])
        .tag(block, id("minecraft:mineable/shovel"), vec![2])
        .tag(biome, id("minecraft:is_overworld"), vec![0, 1])
        .build()
        .unwrap();
    let registries = Arc::new(registries);
    let features = vec![id("minecraft:vanilla"), id("minecraft:trade_rebalance")];
    let config = ConfigFile { file_name: "testmod-server.toml".into(), contents: Bytes::from_static(b"a = 1") };
    let data = ServerData {
        brand: "test".into(),
        enabled_features: features.clone(),
        registries: registries.clone(),
        configs: vec![config.clone()],
        ..Default::default()
    };

    let mut server = Server::new(protocols.clone(), server_options(kind), data);
    let mut options = ClientOptions::new("Steve");
    // 客户端本机只有内置注册表，数据驱动的和标签都要从服务端来。
    options.registries = Arc::new(RegistryAccess::builder().built_in(block, blocks()).build().unwrap());
    let mut client = Client::connect(&server, kind, protocols, options);
    let mut configs = Configs::default();
    wait_until("进入游戏", || {
        server.step();
        client.step_with(&mut configs);
        assert_eq!(client.disconnected(), None, "{kind:?}");
        client.joined() && server.joined() == 1
    });

    // 两端都在游戏阶段。
    let handle = server.inner.players().next().unwrap().clone();
    assert_eq!(client.inner.protocol(), Some(ConnectionProtocol::Play));
    assert_eq!(client.inner.handle().outbound_protocol(), Some(ConnectionProtocol::Play));
    assert_eq!(handle.outbound_protocol(), Some(ConnectionProtocol::Play));

    // 拿到的东西和服务端给的一样。
    let got = client.registries().unwrap();
    assert_eq!(got.iter().count(), registries.iter().count());
    for want in registries.iter() {
        let got = got.registry(want.key()).unwrap_or_else(|| panic!("{kind:?} 少了注册表 {}", want.key()));
        assert_eq!(got.len(), want.len());
        for i in 0..want.len() as u32 {
            let name = want.by_id(i).unwrap();
            assert_eq!(got.by_id(i), Some(name));
            assert_eq!(got.id_of(name), Some(i));
            assert_eq!(got.data(name), want.data(name));
        }
        assert_eq!(got.tags(), want.tags());
    }
    let enabled = client.events.iter().find_map(|e| match e {
        ClientEvent::Joined { enabled_features, .. } => Some(enabled_features.clone()),
        _ => None,
    });
    assert_eq!(enabled, Some(features));
    // 「标签、功能开关和同步配置」写明内存通道不发同步配置：单人时两边本来就是同一份。
    let want = if NETWORK.contains(&kind) { vec![(config.file_name, config.contents)] } else { vec![] };
    assert_eq!(configs.0, want, "{kind:?}");
    assert!(handle.has_channel::<Greeting>() && client.inner.handle().has_channel::<Greeting>());

    // 双向的游戏包都能到。
    for c in 0..7 {
        for n in 0..3 {
            send_on(&handle, c, n, 100).unwrap();
            send_on(client.inner.handle(), c, n, 100).unwrap();
        }
    }
    wait_until("双向的可靠包", || {
        server.step();
        client.step_with(&mut configs);
        server_msgs(&server.events).len() >= 21 && client_msgs(&client.events).len() >= 21
    });
    assert_eq!(check_order(server_msgs(&server.events)), [3, 3, 3, 3, 3, 3, 3, 0]);
    assert_eq!(check_order(client_msgs(&client.events)), [3, 3, 3, 3, 3, 3, 3, 0]);
    // 不可靠的允许丢，一直发到两边都收到为止。
    let mut n = 0;
    wait_until("双向的不可靠包", || {
        send_on(&handle, 7, n, 20).unwrap();
        send_on(client.inner.handle(), 7, n, 20).unwrap();
        n += 1;
        server.step();
        client.step_with(&mut configs);
        server_msgs(&server.events).iter().any(|m| m.0 == 7) && client_msgs(&client.events).iter().any(|m| m.0 == 7)
    });
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「从连上到进游戏」
#[test]
fn connect_to_play_memory() {
    connect_to_play(Kind::Memory);
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「从连上到进游戏」
#[test]
fn connect_to_play_memory_encoded() {
    connect_to_play(Kind::MemoryEncoded);
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「从连上到进游戏」
#[test]
fn connect_to_play_quic() {
    connect_to_play(Kind::Quic);
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「从连上到进游戏」
#[test]
fn connect_to_play_ws() {
    connect_to_play(Kind::Ws);
}

// ---------- 手写字节的坏客户端 ----------

/// 能收字节的三种传输。
const BYTES: [Kind; 3] = [Kind::MemoryEncoded, Kind::Quic, Kind::Ws];

/// `VarInt(包号+1) + 内容`，design.md D4。测试里的包号都小于 127，占一个字节。
fn body<T: Send + Sync + 'static>(protocols: &Protocols, protocol: ConnectionProtocol, packet: &T) -> Vec<u8> {
    let mut v = protocols.get(protocol, PacketFlow::Serverbound).bind(None).encode(packet).unwrap();
    assert!(v[0] < 127);
    v[0] += 1;
    v
}

/// 0 号通道的消息：前面多一个阶段字节。
fn control(stage: u8, body: Vec<u8>) -> Message {
    Message::from([vec![stage], body].concat())
}

fn hello() -> Hello {
    Hello { name: "Steve".into(), id: Uuid::offline_player("Steve") }
}

/// 推进服务端，直到传输连接被对方关掉。
fn wait_dropped(server: &mut Server, raw: &dyn net::Connection) {
    let mut reason = None;
    wait_until("服务端断开", || {
        server.step();
        loop {
            match raw.try_recv() {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(e) => {
                    reason = Some(e);
                    break;
                }
            }
        }
        reason.is_some()
    });
    // 要是服务端主动断的，不能是空闲超时。
    assert!(matches!(reason, Some(CloseReason::Remote(_))), "{reason:?}");
    wait_until("服务端清掉连接", || {
        server.step();
        server.inner.connection_count() == 0
    });
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「阶段对不上的包」
#[test]
fn wrong_phase_packet_disconnects() {
    let protocols = game_protocols();
    let play = || body(&protocols, ConnectionProtocol::Play, &Msg::<0> { n: 0, data: content(0, 0, 4) });
    let chunk = || body(&protocols, ConnectionProtocol::Play, &Msg::<1> { n: 0, data: content(1, 0, 4) });
    let login = || body(&protocols, ConnectionProtocol::Login, &hello());
    for kind in BYTES {
        let cases = [
            ("0 号通道发游戏阶段的包", 0, control(2, play())),
            ("0 号通道发配置阶段的包", 0, control(1, play())),
            ("1 号通道发游戏阶段的包", 1, Message::from(chunk())),
            ("1 号通道发登录阶段的包", 1, control(0, login())),
        ];
        for (what, channel, message) in cases {
            println!("{kind:?}：{what}");
            let mut server = Server::new(protocols.clone(), server_options(kind), ServerData::default());
            let raw = connect_net(server.inner.listener(), kind, Limits::default());
            raw.try_send(Channel::Reliable(channel), message).unwrap();
            wait_dropped(&mut server, &*raw);
            assert!(server.events.is_empty(), "{kind:?} {what}：{:?}", server.events);
        }
    }
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「阶段对不上的包」（内存通道递的是对象，不是字节）
#[test]
fn wrong_phase_packet_disconnects_memory() {
    let protocols = game_protocols();
    for channel in [0, 1] {
        let mut server = Server::new(protocols.clone(), server_options(Kind::Memory), ServerData::default());
        let raw = connect_net(server.inner.listener(), Kind::Memory, Limits::default());
        let mut client = Connection::new(raw, options(Kind::Memory));
        let info = protocols.get(ConnectionProtocol::Play, PacketFlow::Serverbound).bind(None);
        client.handle().setup_outbound_protocol(info);
        send_on(client.handle(), channel, 0, 4).unwrap();
        // 收得到服务端的断开包，才看得到传输关闭。
        client.setup_inbound_protocol(protocols.get(ConnectionProtocol::Login, PacketFlow::Clientbound).bind(None));
        wait_until("服务端断开", || {
            server.step();
            client.flush();
            while client.receive().is_some() {}
            client.closed().is_some()
        });
        assert_eq!(server.inner.connection_count(), 0);
        assert!(server.events.is_empty(), "{channel} 号通道：{:?}", server.events);
    }
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「重复的登录包」
#[test]
fn repeated_hello_disconnects() {
    let protocols = game_protocols();
    let hello = || control(0, body(&protocols, ConnectionProtocol::Login, &hello()));
    for kind in BYTES {
        for wait_reply in [false, true] {
            println!("{kind:?}，等服务端回了再发第二次：{wait_reply}");
            let mut server = Server::new(protocols.clone(), server_options(kind), ServerData::default());
            let raw = connect_net(server.inner.listener(), kind, Limits::default());
            raw.try_send(Channel::Reliable(0), hello()).unwrap();
            if wait_reply {
                // 第一次是合规的：服务端回了登录阶段的包，没有断开。
                let mut reply = None;
                wait_until("服务端回应 hello", || {
                    server.step();
                    reply = raw.try_recv().expect("第一次 hello 就断开了");
                    reply.is_some()
                });
                let (channel, message) = reply.unwrap();
                assert_eq!((channel, message.into_bytes()[0]), (Channel::Reliable(0), 0));
                assert_eq!(server.inner.connection_count(), 1);
            }
            raw.try_send(Channel::Reliable(0), hello()).unwrap();
            wait_dropped(&mut server, &*raw);
            assert!(server.events.is_empty(), "{:?}", server.events);
        }
    }
}

/// 能力 net-protocol / 需求「连接的阶段」 / 场景「没请求就确认」
#[test]
fn unrequested_acknowledge_disconnects() {
    let protocols = game_protocols();
    for kind in ALL {
        let (mut server, mut client, _) = joined(kind, &protocols);
        client.inner.send(ConfigurationAcknowledged).unwrap();
        wait_disconnected(&mut server, &mut client);
        wait_until("服务端清掉连接", || {
            server.step();
            server.inner.connection_count() == 0
        });
        let left = server.left();
        assert!(matches!(left[..], [LeaveReason::Disconnected(_)]), "{kind:?}：{left:?}");
        assert_eq!(server.joined(), 1);
    }
}

// ---------- 阶段切换不乱序 ----------

/// 三段消息中间隔着两个栅栏包。1 号通道的数据是别的通道的 8 倍，所以别的通道的后一段会先到。
fn fence_order(kind: Kind) {
    const PER_PART: u32 = 60;
    let limits = Limits { send_queue: 32 << 10, recv_queue: 32 << 10, compress_over: None, ..Default::default() };
    let mut p = Pair::new(kind, limits, options(kind), |b| {
        add_msgs(b).add_packet("test:fence", unit(Fence), PacketSpec::on(PacketChannel::Control).fence())
    });
    let sender = p.server.handle().clone();
    for part in 0..3 {
        for n in part * PER_PART..(part + 1) * PER_PART {
            for c in 1..7 {
                send_on(&sender, c, n, if c == 1 { 8 << 10 } else { 1 << 10 }).unwrap();
            }
        }
        if part < 2 {
            sender.send(Fence).unwrap();
        }
    }
    let total = 3 * 6 * PER_PART as usize + 2;
    p.run_until("全部消息", |p| p.to_client.len() >= total);
    assert_eq!(p.to_client.len(), total);

    let mut fences = 0;
    let mut msgs = Vec::new();
    for r in &p.to_client {
        if r.is::<Fence>() {
            fences += 1;
            assert_eq!(msgs.len(), fences * 6 * PER_PART as usize, "{kind:?}：第 {fences} 个栅栏之前的没有交完");
        } else {
            let (c, n) = read_msg(r).unwrap();
            assert_eq!((n / PER_PART) as usize, fences, "{kind:?}：{c} 号通道第 {n} 个越过了栅栏");
            msgs.push((c, n));
        }
    }
    let each = 3 * PER_PART;
    assert_eq!(check_order(msgs), [0, each, each, each, each, each, each, 0]);
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「栅栏前后」
#[test]
fn fence_order_quic() {
    fence_order(Kind::Quic);
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「栅栏前后」
#[test]
fn fence_order_ws() {
    fence_order(Kind::Ws);
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「栅栏前后」（规格只点了两种网络，内存通道也不能乱）
#[test]
fn fence_order_memory() {
    fence_order(Kind::Memory);
    fence_order(Kind::MemoryEncoded);
}

fn packets_in_flight(kind: Kind) {
    const BATCH: u32 = 100;
    let (mut server, mut client, handle) = joined(kind, &game_protocols());
    let mut sent = [0; 8];
    for n in 0..BATCH {
        for c in 0..7 {
            send_on(&handle, c, n, if c == 1 { 4096 } else { 64 }).unwrap();
            send_on(client.inner.handle(), c, n, if c == 1 { 4096 } else { 64 }).unwrap();
            sent[c] += 1;
        }
    }
    server.inner.switch_to_config(&handle).unwrap();
    // 客户端还不知道要切换，接着发；发送返回成功的都算“已经发出”。
    let reconfiguring = |c: &Client| c.events.iter().any(|e| matches!(e, ClientEvent::Reconfiguring));
    wait_until("重新进入游戏", || {
        if !reconfiguring(&client) {
            for c in 0..7 {
                if send_on(client.inner.handle(), c, sent[c], 64).is_ok() {
                    sent[c] += 1;
                }
            }
        }
        client.step();
        server.step();
        assert_eq!(client.disconnected(), None, "{kind:?}");
        let again = client.events.iter().filter(|e| matches!(e, ClientEvent::Joined { .. })).count() == 2;
        again && server.joined() == 2
    });
    assert_eq!(server.left(), [LeaveReason::Reconfiguring], "{kind:?}");

    // 两边已经发出的都交给了调用方，而且是在切换完成之前。
    let end = client.events.iter().position(|e| matches!(e, ClientEvent::Reconfiguring)).unwrap();
    let n = BATCH;
    assert_eq!(check_order(client_msgs(&client.events[..end])), [n, n, n, n, n, n, n, 0], "{kind:?}");
    let end = server.events.iter().rposition(|e| matches!(e, ServerEvent::PlayerJoined { .. })).unwrap();
    assert_eq!(check_order(server_msgs(&server.events[..end])), sent, "{kind:?}");
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「切换时在路上的包」
#[test]
fn packets_in_flight_memory() {
    packets_in_flight(Kind::Memory);
    packets_in_flight(Kind::MemoryEncoded);
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「切换时在路上的包」
#[test]
fn packets_in_flight_quic() {
    packets_in_flight(Kind::Quic);
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「切换时在路上的包」
#[test]
fn packets_in_flight_ws() {
    packets_in_flight(Kind::Ws);
}

/// 客户端的传输连接，从配置结束那个包起扣住 0 号通道，别的通道照常：模拟游戏阶段的包先到。
#[derive(Clone)]
struct HoldFinish(Arc<HoldState>);

struct HoldState {
    inner: Box<dyn net::Connection>,
    /// 配置结束那个包开头的两个字节：阶段、包号加一。
    finish: [u8; 2],
    holding: AtomicBool,
    held: Mutex<Vec<Message>>,
}

impl HoldFinish {
    fn release(&self) {
        let mut held = self.0.held.lock().unwrap();
        self.0.holding.store(false, Ordering::SeqCst);
        for m in held.drain(..) {
            self.0.inner.try_send(Channel::Reliable(0), m).unwrap();
        }
    }
}

impl net::Connection for HoldFinish {
    fn try_send(&self, channel: Channel, message: Message) -> Result<(), net::SendError> {
        if channel != Channel::Reliable(0) {
            return self.0.inner.try_send(channel, message);
        }
        let mut held = self.0.held.lock().unwrap();
        let bytes = message.into_bytes();
        if bytes.starts_with(&self.0.finish) {
            self.0.holding.store(true, Ordering::SeqCst);
        }
        if self.0.holding.load(Ordering::SeqCst) {
            held.push(bytes.into());
            return Ok(());
        }
        self.0.inner.try_send(channel, bytes.into())
    }
    fn try_recv(&self) -> Result<Option<(Channel, Message)>, CloseReason> {
        self.0.inner.try_recv()
    }
    fn try_recv_on(&self, channel: Channel) -> Result<Option<Message>, CloseReason> {
        self.0.inner.try_recv_on(channel)
    }
    fn recv_timeout(&self, timeout: Duration) -> Result<Option<(Channel, Message)>, CloseReason> {
        self.0.inner.recv_timeout(timeout)
    }
    fn stats(&self) -> net::Stats {
        self.0.inner.stats()
    }
    fn info(&self) -> &net::ConnInfo {
        self.0.inner.info()
    }
    fn close(&self, reason: &str) {
        self.0.inner.close(reason)
    }
    fn closed(&self) -> Option<CloseReason> {
        self.0.inner.closed()
    }
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「游戏包比配置结束先到」
#[test]
fn play_packets_arrive_before_finish() {
    let protocols = game_protocols();
    let info = protocols.get(ConnectionProtocol::Configuration, PacketFlow::Serverbound).bind(None);
    let finish = info.list_packets().find(|p| p.1.id == "minecraft:finish_configuration").unwrap().0 as u8;
    for kind in BYTES {
        let mut server = Server::new(protocols.clone(), server_options(kind), ServerData::default());
        let hold = HoldFinish(Arc::new(HoldState {
            inner: connect_net(server.inner.listener(), kind, Limits::default()),
            finish: [1, finish + 1],
            holding: AtomicBool::new(false),
            held: Mutex::default(),
        }));
        let mut options = ClientOptions::new("Steve");
        options.connection = common::options(kind);
        let inner = ClientConnection::new(Box::new(hold.clone()), protocols.clone(), options);
        let mut client = Client { inner, events: Vec::new() };
        wait_until("客户端发完配置结束", || {
            server.step();
            client.step();
            client.joined()
        });
        assert!(hold.0.holding.load(Ordering::SeqCst), "{kind:?}：没有扣住配置结束");

        // 马上在其他通道发，配置结束还扣着。
        let before = net::Connection::stats(&hold).messages_sent;
        for n in 0..20 {
            for c in 1..7 {
                send_on(client.inner.handle(), c, n, 100).unwrap();
            }
        }
        // 等它们都离开客户端，再让服务端多跑几轮：这些包先到了，但什么都不能交出来。
        let mut rounds = 0;
        wait_until("游戏包先到服务端", || {
            client.step();
            server.step();
            if kind == Kind::MemoryEncoded || net::Connection::stats(&hold).messages_sent >= before + 120 {
                rounds += 1;
            }
            rounds > 20
        });
        assert!(server.events.is_empty(), "{kind:?}：{:?}", server.events);
        assert_eq!(server.inner.connection_count(), 1, "{kind:?}：不该断开");

        hold.release();
        wait_until("全部游戏包", || {
            client.step();
            server.step();
            assert_eq!(client.disconnected(), None, "{kind:?}");
            server_msgs(&server.events).len() >= 120
        });
        assert!(matches!(server.events[0], ServerEvent::PlayerJoined { .. }), "{kind:?}：{:?}", server.events[0]);
        assert_eq!(server.joined(), 1);
        assert_eq!(check_order(server_msgs(&server.events)), [0, 20, 20, 20, 20, 20, 20, 0]);
    }
}

/// 能力 net-protocol / 需求「阶段切换不乱序」 / 场景「游戏包比配置结束先到」（不干预传输，进了游戏马上发）
#[test]
fn play_packets_right_after_finish() {
    let protocols = game_protocols();
    for kind in ALL {
        let mut server = Server::new(protocols.clone(), server_options(kind), ServerData::default());
        let mut client = Client::connect(&server, kind, protocols.clone(), ClientOptions::new("Steve"));
        wait_until("客户端发完配置结束", || {
            server.step();
            client.step();
            client.joined()
        });
        for n in 0..20 {
            for c in 0..7 {
                send_on(client.inner.handle(), c, n, 100).unwrap();
            }
        }
        wait_until("全部游戏包", || {
            client.step();
            server.step();
            assert_eq!(client.disconnected(), None, "{kind:?}");
            server_msgs(&server.events).len() >= 140
        });
        assert!(matches!(server.events[0], ServerEvent::PlayerJoined { .. }), "{kind:?}：{:?}", server.events[0]);
        assert_eq!(check_order(server_msgs(&server.events)), [20, 20, 20, 20, 20, 20, 20, 0]);
    }
}

// ---------- 通道分配 ----------

/// 能力 net-protocol / 需求「通道分配」 / 场景「区块不堵保活和聊天」
#[test]
fn chunks_do_not_block_chat_and_ping() {
    const CHUNKS: usize = 64;
    // 接收队列只放得下三块：测试线程不取，后面的区块就到不了，机器再慢也不会一下子全到
    let limits = Limits { send_rate: Some(4 << 20), recv_queue: 256 << 10, compress_over: None, ..Default::default() };
    let mut p = Pair::new(Kind::Quic, limits, options(Kind::Quic), add_msgs);
    let server = p.server.handle().clone();
    for n in 0..CHUNKS as u32 {
        send_on(&server, 1, n, 64 << 10).unwrap();
    }
    send_on(&server, 4, 0, 50).unwrap();
    // 0 号通道一问一答当作 ping。
    send_on(&server, 0, 0, 8).unwrap();

    let chunks = |p: &Pair| p.to_client.iter().filter(|r| r.is::<Msg<1>>()).count();
    let (mut at_chat, mut at_pong, mut answered) = (None, None, false);
    wait_until("区块、聊天和 ping 的回应", || {
        p.step();
        p.assert_open();
        if !answered && p.to_client.iter().any(|r| r.is::<Msg<0>>()) {
            send_on(p.client.handle(), 0, 0, 8).unwrap();
            answered = true;
        }
        if at_chat.is_none() {
            at_chat = p.to_client.iter().any(|r| r.is::<Msg<4>>()).then(|| chunks(&p));
        }
        if at_pong.is_none() {
            at_pong = p.to_server.iter().any(|r| r.is::<Msg<0>>()).then(|| chunks(&p));
        }
        at_chat.is_some() && at_pong.is_some() && chunks(&p) == CHUNKS
    });
    let (at_chat, at_pong) = (at_chat.unwrap(), at_pong.unwrap());
    assert!(at_chat < CHUNKS, "区块全到了聊天才到");
    assert!(at_pong < CHUNKS, "区块全到了 ping 的回应才到");
    assert_eq!(check_order(p.to_client.iter().filter_map(read_msg)), [1, CHUNKS as u32, 0, 0, 1, 0, 0, 0]);
}

/// 能力 net-protocol / 需求「通道分配」 / 场景「移动包太大」
#[test]
fn large_unreliable_packet_uses_entity_channel() {
    for kind in ALL {
        let mut p = Pair::new(kind, Limits::default(), options(kind), add_msgs);
        send_on(p.server.handle(), 7, 0, 3000).unwrap();
        p.run_until("太大的移动包", |p| !p.to_client.is_empty());
        assert_eq!(p.to_client.len(), 1);
        assert_eq!(read_msg(&p.to_client[0]), Some((7, 0)));
        assert_eq!(p.to_client[0].get::<Msg<7>>().unwrap().data.len(), 3000);
    }
    // 看线上到底走的哪条通道：收的一端用原始连接。
    for kind in BYTES {
        let (raw, server, _listener) = net_pair(kind, Limits::default());
        let mut server = Connection::new(server, options(kind));
        let info = play_info(PacketFlow::Clientbound, add_msgs);
        let id = info.list_packets().find(|p| p.1.id == MSG_IDS[7]).unwrap().0 as u8;
        server.handle().setup_outbound_protocol(info);

        send_on(server.handle(), 7, 0, 3000).unwrap();
        let mut got = None;
        wait_until("太大的移动包", || {
            server.flush();
            got = raw.try_recv().unwrap();
            got.is_some()
        });
        let (channel, message) = got.unwrap();
        assert_eq!(channel, Channel::Reliable(PacketChannel::Entity as u8), "{kind:?}");
        let bytes = message.into_bytes();
        // VarInt(包号+1)、序号 0、长度 3000（两个字节）、内容。
        assert_eq!(bytes[..4], [id + 1, 0, 0xb8, 0x17], "{kind:?}");
        assert!(bytes[4..] == content(7, 0, 3000));

        // 不超过上限的照旧走不可靠通道。它允许丢，所以重复发到收到为止。
        let mut got = None;
        wait_until("小的移动包", || {
            send_on(server.handle(), 7, 1, 900).unwrap();
            server.flush();
            got = raw.try_recv().unwrap();
            got.is_some()
        });
        assert_eq!(got.unwrap().0, Channel::Unreliable, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「通道分配」 / 场景「发得比收得快」
#[test]
fn slow_receiver_disconnects() {
    const SIZE: usize = 16 << 10;
    const QUEUE: usize = 64 << 10;
    const MAX_QUEUED: usize = 1 << 20;
    for kind in ALL {
        let limits = Limits { send_queue: QUEUE, recv_queue: QUEUE, compress_over: None, ..Default::default() };
        let options = ConnectionOptions { max_queued: MAX_QUEUED, ..options(kind) };
        // 对端一直不读：只推进发送的一端。
        let mut p = Pair::new(kind, limits, options, add_msgs);
        let sender = p.server.handle().clone();
        let start = Instant::now();
        let (mut most, mut sent) = (0, 0);
        while p.server.closed().is_none() {
            // 内核和 QUIC 的缓冲也会吃掉一些，64 MB 还没断就是没有上限。
            assert!(sent < 4096, "{kind:?}：发了 {sent} 个还没断开，排队 {} 字节", sender.queued_bytes());
            if send_on(&sender, 1, sent, SIZE).is_ok() {
                sent += 1;
            }
            most = most.max(sender.queued_bytes());
            p.server.flush();
        }
        assert!(start.elapsed() < Duration::from_secs(5), "{kind:?}：发送阻塞了，用了 {:?}", start.elapsed());
        // 排队的字节数查得到，断开前到过上限附近，又没有超出上限加传输层队列加一个包。
        assert!(most > MAX_QUEUED / 2, "{kind:?}：排队最多只报了 {most} 字节");
        assert!(most <= MAX_QUEUED + QUEUE + 2 * SIZE, "{kind:?}：排队到了 {most} 字节");

        // 断开以后再发都返回错误，不再占内存。
        let after = sender.queued_bytes();
        for n in 0..100 {
            assert_eq!(send_on(&sender, 1, n, SIZE), Err(SendError::Closed), "{kind:?}");
            p.server.flush();
        }
        assert!(sender.queued_bytes() <= after, "{kind:?}：断开后还在增长");
    }
}

// ---------- 内存通道不编码、发送出错 ----------

/// 能力 net-protocol / 需求「内存通道不编码」 / 场景「递的是同一个对象」
#[test]
fn memory_passes_same_object() {
    let encoded = Arc::new(AtomicUsize::new(0));
    // 可靠和不可靠通道各一遍：不可靠的本来要当场编码看大小。
    for channel in [PacketChannel::Chunk, PacketChannel::Unreliable] {
        let add = |b| add_broken(b, PacketSpec::on(channel), &encoded);
        let mut p = Pair::new(Kind::Memory, Limits::default(), options(Kind::Memory), add);
        let packet: AnyPacket = Arc::new(Broken);
        p.server.handle().send_any(packet.clone()).unwrap();
        p.run_until("同一个对象", |p| !p.to_client.is_empty());
        assert!(Arc::ptr_eq(&packet, &p.to_client[0].packet), "{channel:?}：不是同一个对象");
        assert_eq!(p.to_client[0].packet_type.id, "test:broken");
    }
    assert_eq!(encoded.load(Ordering::SeqCst), 0, "内存通道不该调用编码");
}

/// 发一个编码失败的包，返回发送方断开的原因。对端也要断开，而且什么也没收到。
fn broken_reason(kind: Kind) -> Component {
    let encoded = Arc::new(AtomicUsize::new(0));
    let add = |b| add_broken(b, PacketSpec::on(PacketChannel::Chunk), &encoded);
    let mut p = Pair::new(kind, Limits::default(), options(kind), add);
    p.server.handle().send(Broken).unwrap();
    wait_until("两端断开", || {
        p.step();
        p.server.closed().is_some() && p.client.closed().is_some()
    });
    assert!(p.to_client.is_empty());
    assert!(encoded.load(Ordering::SeqCst) > 0);
    p.server.closed().unwrap().clone()
}

/// 能力 net-protocol / 需求「内存通道不编码」 / 场景「强制编码能查出问题」
#[test]
fn forced_encoding_finds_broken_packet() {
    let memory = broken_reason(Kind::MemoryEncoded);
    assert!(memory.to_string().contains("test:broken"), "原因里没有包名：{memory}");
    for kind in NETWORK {
        assert_eq!(broken_reason(kind), memory, "{kind:?} 的原因和强制编码的不一样");
    }
}

/// 能力 net-protocol / 需求「发送出错」 / 场景「包太大」
#[test]
fn too_large_packet_disconnects() {
    const MAX: usize = 64 << 10;
    for kind in BYTES {
        let limits = Limits { max_message: MAX, ..Default::default() };
        let options = ConnectionOptions { max_message: MAX, ..options(kind) };
        let mut p = Pair::new(kind, limits, options, add_msgs);
        // 没超过的送得到。
        send_on(p.server.handle(), 1, 0, 60_000).unwrap();
        p.run_until("没超过上限的包", |p| p.to_client.len() == 1);

        send_on(p.server.handle(), 1, 1, 100_000).unwrap();
        wait_until("发送方断开", || {
            p.step();
            p.server.closed().is_some()
        });
        let reason = p.server.closed().unwrap().to_string();
        assert!(reason.contains(MSG_IDS[1]), "{kind:?}：原因里没有包名：{reason}");
        let rest = reason.replace(MSG_IDS[1], "");
        let numbers: Vec<usize> = rest.split(|c: char| !c.is_ascii_digit()).filter_map(|s| s.parse().ok()).collect();
        assert!(numbers.contains(&MAX), "{kind:?}：原因里没有上限：{reason}");
        // 内容 100000 字节，加上包号、序号和长度几个字节。
        assert!(numbers.iter().any(|n| (100_000..100_016).contains(n)), "{kind:?}：原因里没有大小：{reason}");
        assert_eq!(p.to_client.len(), 1, "{kind:?}：太大的包不该送到");
    }
}

fn skippable_packet(channels: &[PacketChannel]) {
    // 不编码的内存通道上编码不会失败，不在内。
    for kind in BYTES {
        for &channel in channels {
            println!("{kind:?} {channel:?}");
            let encoded = Arc::new(AtomicUsize::new(0));
            let add = |b| add_broken(add_msgs(b), PacketSpec::on(channel).skippable(), &encoded);
            let mut p = Pair::new(kind, Limits::default(), options(kind), add);
            for n in 0..3 {
                p.server.handle().send(Broken).unwrap();
                send_on(p.server.handle(), 0, n, 10).unwrap();
                send_on(p.server.handle(), 1, n, 10).unwrap();
            }
            p.run_until("普通包", |p| p.to_client.len() >= 6);
            assert_eq!(check_order(p.to_client.iter().map(|r| read_msg(r).unwrap())), [3, 3, 0, 0, 0, 0, 0, 0]);
            // 坏包确实试着编码过；之后连接还能用。
            p.run_until("坏包都编码过", |_| encoded.load(Ordering::SeqCst) >= 3);
            send_on(p.client.handle(), 0, 0, 10).unwrap();
            p.run_until("反方向的包", |p| p.to_server.len() == 1);
        }
    }
}

/// 能力 net-protocol / 需求「发送出错」 / 场景「可跳过的包」
#[test]
fn skippable_packet_is_dropped_alone() {
    skippable_packet(&[PacketChannel::Control, PacketChannel::Chunk]);
}

/// 能力 net-protocol / 需求「发送出错」 / 场景「可跳过的包」（登记在不可靠通道的，当场编码，走另一条路）
#[test]
fn skippable_unreliable_packet_is_dropped_alone() {
    skippable_packet(&[PacketChannel::Unreliable]);
}
