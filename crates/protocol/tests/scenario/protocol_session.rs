//! 能力 net-protocol 的场景测试：登录、回到配置阶段、保活和延迟、断开。

use crate::common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use net::{Channel, Limits, Message};
use protocol::codec::StreamCodec;
use protocol::codec::byte_buf_codecs::STRING_UTF8;
use protocol::packets::{Disconnect, Hello, KeepAlive};
use protocol::*;

/// `Notch` 和 `jeb_` 的离线 UUID。前一个是规格给的；两个都用 Python 的 hashlib 独立算过：
/// `OfflinePlayer:` 加名字的 MD5，第 6 字节高 4 位改成 3，第 8 字节高 2 位改成 10。
const NOTCH: Uuid = Uuid(0xb50ad385_829d_3141_a216_7e7d7539ba7f);
const JEB: Uuid = Uuid(0xa762f560_4fce_3236_812a_b80efff0b62b);

/// 测试用的游戏包，两个方向都有，用来确认连接还能收发。
#[derive(Debug, PartialEq)]
struct Note(String);

fn protocols_with(payloads: Arc<NetworkRegistry>) -> Protocols {
    let add = |b: ProtocolInfoBuilder| {
        b.add_packet("test:note", STRING_UTF8.map(Note, |n: &Note| n.0.clone()), PacketSpec::on(PacketChannel::Chat))
    };
    Protocols::new(payloads, add, add).unwrap()
}

fn protocols() -> Protocols {
    protocols_with(Arc::default())
}

/// 服务端开始配置过的连接，按次序。用来在配置阶段拿到连接的句柄。
type Configuring = Arc<Mutex<Vec<ConnectionHandle>>>;

fn protocols_watching_configuration() -> (Protocols, Configuring) {
    let seen = Configuring::default();
    let push = seen.clone();
    let registry = NetworkRegistry::setup(|event| {
        event.on_register_configuration_tasks(move |e| push.lock().unwrap().push(e.connection().clone()));
    });
    (protocols_with(registry.unwrap()), seen)
}

fn server_options(kind: Kind) -> ServerOptions {
    ServerOptions { connection: options(kind), ..Default::default() }
}

fn server(kind: Kind, protocols: &Protocols, max_players: usize) -> Server {
    Server::new(protocols.clone(), ServerOptions { max_players, ..server_options(kind) }, ServerData::default())
}

fn client(server: &Server, kind: Kind, protocols: &Protocols, name: &str) -> Client {
    Client::connect(server, kind, protocols.clone(), ClientOptions::new(name))
}

/// 再推进一阵：用来确认某件事没有多发生一次。次数和时间都要够。
fn settle(server: &mut Server, clients: &mut [&mut Client]) {
    let start = Instant::now();
    let mut steps = 0;
    wait_until("再推进一阵", || {
        server.step();
        clients.iter_mut().for_each(|c| c.step());
        steps += 1;
        steps >= 50 && start.elapsed() >= Duration::from_millis(100)
    });
}

/// 最近进入的玩家的连接。
fn last_joined(server: &Server) -> ConnectionHandle {
    let joined = |e: &ServerEvent| match e {
        ServerEvent::PlayerJoined { connection, .. } => Some(connection.clone()),
        _ => None,
    };
    server.events.iter().rev().find_map(joined).expect("还没有玩家进入")
}

/// 游戏阶段两个方向各发一个包，都要到。
fn exchange(server: &mut Server, client: &mut Client, connection: &ConnectionHandle, text: &str) {
    connection.send(Note(format!("去 {text}"))).unwrap();
    client.inner.send(Note(format!("回 {text}"))).unwrap();
    let is = |p: &Received, want: String| p.get::<Note>().is_some_and(|n| n.0 == want);
    wait_until("双向的游戏包", || {
        server.step();
        client.step();
        assert_eq!(client.disconnected(), None, "收发时断开了");
        let to_client = |e: &ClientEvent| matches!(e, ClientEvent::Packet(p) if is(p, format!("去 {text}")));
        let to_server = |e: &ServerEvent| {
            matches!(e, ServerEvent::Packet { connection: c, packet: p } if c == connection && is(p, format!("回 {text}")))
        };
        client.events.iter().any(to_client) && server.events.iter().any(to_server)
    });
}

/// 推进到客户端停在配置阶段（服务端的 `spawn_ready` 要先设成假）。
fn wait_configuration(server: &mut Server, client: &mut Client) {
    wait_until("到配置阶段", || {
        server.step();
        client.step();
        assert_eq!(client.disconnected(), None, "还没到配置阶段就断开了");
        client.inner.protocol() == Some(ConnectionProtocol::Configuration)
    });
    settle(server, &mut [client]);
    assert_eq!(client.inner.protocol(), Some(ConnectionProtocol::Configuration), "没有停在配置阶段");
    assert_eq!(server.joined(), 0);
}

/// 传输层已经收到服务端发来的消息，但客户端没有处理：服务端走到了下一步，客户端还停在原地。
fn wait_unread_message(server: &mut Server, client: &Client, since: u64) {
    wait_until("服务端的消息到达客户端的传输层", || {
        server.step();
        client.inner.handle().transport().stats().messages_received > since
    });
}

fn wait_no_connections(server: &mut Server) {
    wait_until("服务端清掉连接", || {
        server.step();
        server.inner.connection_count() == 0
    });
}

fn disconnect_count(client: &Client) -> usize {
    client.events.iter().filter(|e| matches!(e, ClientEvent::Disconnected { .. })).count()
}

/// 带参数的原因，参数里还套一层翻译键。
fn reason() -> Component {
    Component::Translatable {
        key: "test.kicked".into(),
        args: vec![Component::literal("石头 a"), Component::translatable_with("test.inner", ["7"])],
    }
}

/// 手写一条登录阶段的消息：`阶段 0 + VarInt(包号+1) + 内容`（design.md D4）。
fn login_message(protocols: &Protocols, sample: Hello, body: impl FnOnce(&mut FriendlyByteBuf)) -> Message {
    let table = protocols.get(ConnectionProtocol::Login, PacketFlow::Serverbound).bind(None);
    let id = ByteReader::new(&table.encode(&sample).unwrap()).read_var_int().unwrap();
    let mut out = FriendlyByteBuf::new();
    out.write_byte(0);
    out.write_var_int(id + 1);
    body(&mut out);
    out.into_vec().into()
}

/// 手写的 `hello`，不检查名字。
fn hello(protocols: &Protocols, name: &str, id: Uuid) -> Message {
    login_message(protocols, Hello { name: "a".into(), id }, |out| {
        out.write_utf(name).unwrap();
        out.write_uuid(id);
    })
}

/// 解开服务端在登录阶段发来的一条消息。
fn read_login(protocols: &Protocols, message: Message) -> Received {
    let bytes = message.into_bytes();
    let mut input = ByteReader::new(&bytes);
    assert_eq!(input.read_byte().unwrap(), 0, "不是登录阶段的消息");
    let id = input.read_var_int().unwrap() - 1;
    let mut packet = FriendlyByteBuf::new();
    packet.write_var_int(id);
    packet.write_bytes(input.read_bytes(input.remaining()).unwrap());
    protocols.get(ConnectionProtocol::Login, PacketFlow::Clientbound).bind(None).decode(packet.as_slice()).unwrap()
}

/// 推进服务端，直到手写字节的那一端发现连接关了；返回期间收到的登录包。
fn read_until_closed(server: &mut Server, protocols: &Protocols, raw: &dyn net::Connection) -> Vec<Received> {
    let mut got = Vec::new();
    wait_until("服务端断开这条连接", || {
        server.step();
        loop {
            match raw.try_recv() {
                Ok(Some((channel, message))) => {
                    assert_eq!(channel, Channel::Reliable(0));
                    got.push(read_login(protocols, message));
                }
                Ok(None) => return false,
                Err(_) => return true,
            }
        }
    });
    got
}

// ---------------------------------------------------------------- 登录

/// 能力 net-protocol / 需求「登录」 / 场景「离线 UUID」
#[test]
fn offline_uuid() {
    for (name, id) in [("Notch", NOTCH), ("jeb_", JEB)] {
        assert_eq!(Uuid::offline_player(name), id, "{name}");
        assert_eq!(GameProfile::offline(name), GameProfile { id, name: name.into(), properties: vec![] });
    }

    // 登录时服务端用的也是它，两端看到的一样。
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        for (name, id) in [("Notch", NOTCH), ("jeb_", JEB)] {
            let want = GameProfile { id, name: name.into(), properties: vec![] };
            let mut client = client(&server, kind, &protocols, name);
            join(&mut server, &mut client);
            assert_eq!(client.inner.profile(), Some(&want), "{kind:?}");
            assert_eq!(last_joined(&server).profile(), Some(&want), "{kind:?}");
            let last = server.events.iter().rev().find_map(|e| match e {
                ServerEvent::PlayerJoined { profile, .. } => Some(profile),
                _ => None,
            });
            assert_eq!(last, Some(&want), "{kind:?}");
        }
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「离线 UUID」：客户端自己报的 UUID 不算数
#[test]
fn offline_uuid_ignores_the_one_sent_by_client() {
    let protocols = protocols();
    for kind in NETWORK {
        let mut server = server(kind, &protocols, 20);
        let raw = connect_net(server.inner.listener(), kind, Limits::default());
        raw.try_send(Channel::Reliable(0), hello(&protocols, "Notch", Uuid(1))).unwrap();
        let mut got = None;
        wait_until("登录完成", || {
            server.step();
            got = raw.try_recv().expect("登录时断开了").map(|(_, m)| read_login(&protocols, m));
            got.is_some()
        });
        let got = got.unwrap();
        let finished = got.get::<protocol::packets::LoginFinished>().expect("第一个包应该是登录完成");
        assert_eq!(finished.profile, GameProfile { id: NOTCH, name: "Notch".into(), properties: vec![] }, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「名字不合法」
#[test]
fn invalid_name_is_rejected() {
    let protocols = protocols();
    let names = ["", "a2345678901234567", "a b", " ab", "a\tb", "a\u{7f}b", "石\u{3000}头", "石\u{200b}头", "§c石头"];
    for kind in NETWORK {
        let mut server = server(kind, &protocols, 20);
        for name in names {
            let raw = connect_net(server.inner.listener(), kind, Limits::default());
            raw.try_send(Channel::Reliable(0), hello(&protocols, name, Uuid(1))).unwrap();
            let got = read_until_closed(&mut server, &protocols, &*raw);
            assert!(got.iter().all(|p| p.is::<Disconnect>()), "{kind:?} {name:?} 登录被接受了");
            wait_no_connections(&mut server);
        }
        assert!(server.events.is_empty(), "{kind:?} 有玩家进入：{:?}", server.events);

        // 正好 16 个字符可以，服务端也没有被前面的带倒。
        let mut ok = client(&server, kind, &protocols, "a234567890123456");
        join(&mut server, &mut ok);
    }

    // 正常的客户端用含空格的名字，内存通道上也一样。
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        let mut client = client(&server, kind, &protocols, "a b");
        wait_disconnected(&mut server, &mut client);
        wait_no_connections(&mut server);
        assert!(server.events.is_empty(), "{kind:?}");
        assert!(!client.joined(), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「中文名字」
#[test]
fn chinese_name_joins() {
    let protocols = protocols();
    for kind in ALL {
        for name in ["小明", "一二三四五六七八九十一二三四五六", "@\"'\\/:*?<>|"] {
            let mut server = server(kind, &protocols, 20);
            let mut client = client(&server, kind, &protocols, name);
            join(&mut server, &mut client);
            assert_eq!(client.inner.profile(), Some(&GameProfile::offline(name)), "{kind:?}");
        }
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「人满」
#[test]
fn server_full() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 1);
        let mut first = client(&server, kind, &protocols, "first");
        join(&mut server, &mut first);
        let connection = last_joined(&server);

        let mut second = client(&server, kind, &protocols, "second");
        wait_until("后来的被拒绝", || {
            server.step();
            first.step();
            second.step();
            second.disconnected().is_some()
        });
        assert_eq!(second.disconnected(), Some(&Component::translatable("multiplayer.disconnect.server_full")), "{kind:?}");
        assert_eq!(second.inner.profile(), None, "{kind:?} 登录时就该拒绝");

        settle(&mut server, &mut [&mut first, &mut second]);
        assert_eq!(server.joined(), 1, "{kind:?}");
        assert_eq!(server.left(), [], "{kind:?}");
        exchange(&mut server, &mut first, &connection, "人满之后");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「同时抢最后一个位置」
#[test]
fn race_for_the_last_slot() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 1);
        server.hooks.spawn_ready = false;
        let mut a = client(&server, kind, &protocols, "aaa");
        let mut b = client(&server, kind, &protocols, "bbb");
        wait_configuration(&mut server, &mut a);
        wait_configuration(&mut server, &mut b);
        assert_eq!(server.inner.connection_count(), 2, "{kind:?} 两人都应该在配置阶段");

        server.hooks.spawn_ready = true;
        wait_until("一人进入、一人被拒绝", || {
            server.step();
            a.step();
            b.step();
            server.joined() >= 1 && (a.disconnected().is_some() || b.disconnected().is_some())
        });
        settle(&mut server, &mut [&mut a, &mut b]);
        assert_eq!(server.joined(), 1, "{kind:?}");
        assert_eq!(server.left(), [], "{kind:?}");
        assert_eq!(server.inner.players().count(), 1, "{kind:?}");

        let connection = last_joined(&server);
        let (mut winner, loser) = if a.disconnected().is_none() { (a, b) } else { (b, a) };
        assert_eq!(connection.profile(), winner.inner.profile(), "{kind:?}");
        assert_eq!(loser.disconnected(), Some(&Component::translatable("multiplayer.disconnect.server_full")), "{kind:?}");
        exchange(&mut server, &mut winner, &connection, "抢到位置的");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「重名」
#[test]
fn duplicate_login_kicks_the_old_one() {
    let protocols = protocols();
    let duplicate = Component::translatable("multiplayer.disconnect.duplicate_login");
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        let mut old = client(&server, kind, &protocols, "same");
        join(&mut server, &mut old);
        let old_connection = last_joined(&server);

        let mut new = client(&server, kind, &protocols, "same");
        wait_until("新的进入、旧的断开", || {
            server.step();
            old.step();
            new.step();
            assert_eq!(new.disconnected(), None, "{kind:?} 新的被断开了");
            new.joined() && server.joined() == 2 && old.disconnected().is_some()
        });
        assert_eq!(old.disconnected(), Some(&duplicate), "{kind:?}");

        settle(&mut server, &mut [&mut old, &mut new]);
        let new_connection = last_joined(&server);
        assert_ne!(old_connection, new_connection, "{kind:?}");
        match &server.events[..] {
            [
                ServerEvent::PlayerJoined { connection: a, .. },
                ServerEvent::PlayerLeft { connection: b, reason },
                ServerEvent::PlayerJoined { connection: c, .. },
            ] => {
                assert_eq!((a, b, c), (&old_connection, &old_connection, &new_connection), "{kind:?}");
                assert_eq!(reason, &LeaveReason::Disconnected(duplicate.clone()), "{kind:?}");
            }
            other => panic!("{kind:?} 事件的次序不对：{other:?}"),
        }
        exchange(&mut server, &mut new, &new_connection, "重名之后");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「重名」：两人都在配置阶段时，进游戏前再查一次（design.md D10）
#[test]
fn duplicate_login_while_both_configuring() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        server.hooks.spawn_ready = false;
        let mut a = client(&server, kind, &protocols, "same");
        let mut b = client(&server, kind, &protocols, "same");
        wait_configuration(&mut server, &mut a);
        wait_configuration(&mut server, &mut b);
        server.hooks.spawn_ready = true;
        wait_until("只剩一个", || {
            server.step();
            a.step();
            b.step();
            server.joined() >= 1 && (a.disconnected().is_some() || b.disconnected().is_some())
        });
        settle(&mut server, &mut [&mut a, &mut b]);
        assert_eq!(server.inner.players().count(), 1, "{kind:?}");
        let kicked: Vec<_> = [&a, &b].into_iter().filter_map(|c| c.disconnected()).collect();
        assert_eq!(kicked, [&Component::translatable("multiplayer.disconnect.duplicate_login")], "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「调用方拒绝」
#[test]
fn caller_denies_login() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        server.hooks.deny = Some(reason());
        let mut client = client(&server, kind, &protocols, "banned");
        assert_eq!(wait_disconnected(&mut server, &mut client), reason(), "{kind:?}");
        settle(&mut server, &mut [&mut client]);
        assert!(server.events.is_empty(), "{kind:?}");
        assert!(!client.joined(), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「登录」 / 场景「登录太慢」
#[test]
fn slow_login() {
    let protocols = protocols();
    let login = Duration::from_millis(300);
    for kind in NETWORK {
        let timeouts = Timeouts { login, ..Default::default() };
        let options = ServerOptions { timeouts, ..server_options(kind) };
        let mut server = Server::new(protocols.clone(), options, ServerData::default());
        let start = Instant::now();
        let raw = connect_net(server.inner.listener(), kind, Limits::default());
        let got = read_until_closed(&mut server, &protocols, &*raw);
        assert!(start.elapsed() >= login, "{kind:?} 没到时限就断开了：{:?}", start.elapsed());
        let [only] = &got[..] else { panic!("{kind:?} 应该只收到断开，收到 {} 个包", got.len()) };
        let reason = &only.get::<Disconnect>().expect("应该是带原因的断开").reason;
        assert_eq!(reason, &Component::translatable("multiplayer.disconnect.slow_login"), "{kind:?}");
        wait_no_connections(&mut server);
        assert!(server.events.is_empty(), "{kind:?}");
    }
}

// ---------------------------------------------------------------- 回到配置阶段

/// 一套注册表：内置的方块（带一个标签）和一个数据驱动的。
fn registries(tag: Vec<u32>, entries: &[(&str, &'static str)]) -> RegistryAccess {
    let entry = |(name, data): &(&str, &'static str)| RegistryEntry {
        id: id(name),
        data: net::Bytes::from_static(data.as_bytes()),
        known_pack: None,
    };
    let (blocks, things) = (id("minecraft:block"), id("test:things"));
    RegistryAccess::builder()
        .built_in(blocks, RegistrySnapshot::in_order([id("minecraft:air"), id("minecraft:stone"), id("minecraft:dirt")]))
        .dynamic(things, entries.iter().map(entry).collect())
        .tag(blocks, id("test:blocks"), tag)
        .tag(things, id("test:some"), vec![0])
        .build()
        .unwrap()
}

/// 客户端拿到的标签和数据驱动注册表和服务端给的一样。
fn assert_content(client: &Client, want: &RegistryAccess, what: &str) {
    let got = client.registries().unwrap();
    for key in [id("minecraft:block"), id("test:things")] {
        let (got, want) = (got.registry(key).unwrap(), want.registry(key).unwrap());
        assert_eq!(got.tags(), want.tags(), "{what} {key:?} 的标签");
        let content = |r: &Registry| r.entries().iter().map(|e| (e.id, e.data.clone())).collect::<Vec<_>>();
        assert_eq!(content(got), content(want), "{what} {key:?} 的内容");
    }
}

/// 能力 net-protocol / 需求「回到配置阶段」 / 场景「重新配置」
#[test]
fn reconfigure() {
    let protocols = protocols();
    let rounds = [
        registries(vec![1], &[("test:a", "旧的 a"), ("test:b", "旧的 b")]),
        registries(vec![1, 2], &[("test:c", "新的 c"), ("test:a", "新的 a"), ("test:b", "旧的 b")]),
        registries(vec![0], &[("test:b", "第三次的 b")]),
    ];
    for kind in ALL {
        let data = |r: &RegistryAccess| ServerData { registries: Arc::new(r.clone()), ..Default::default() };
        let mut server = Server::new(protocols.clone(), server_options(kind), data(&rounds[0]));
        let mut options = ClientOptions::new("player");
        // 客户端本机只有内置的方块，没有标签。
        let blocks = RegistrySnapshot::in_order([id("minecraft:air"), id("minecraft:stone"), id("minecraft:dirt")]);
        let local = RegistryAccess::builder().built_in(id("minecraft:block"), blocks).build().unwrap();
        options.registries = Arc::new(local);
        let mut client = Client::connect(&server, kind, protocols.clone(), options);
        join(&mut server, &mut client);
        assert_content(&client, &rounds[0], &format!("{kind:?} 第一次"));
        let connection = last_joined(&server);
        exchange(&mut server, &mut client, &connection, "第 0 次");

        for (i, round) in rounds.iter().enumerate().skip(1) {
            let what = format!("{kind:?} 第 {i} 次重新配置");
            server.hooks.data = Arc::new(data(round));
            server.events.clear();
            client.events.clear();
            server.inner.switch_to_config(&connection).unwrap();
            join(&mut server, &mut client);

            match &server.events[..] {
                [
                    ServerEvent::PlayerLeft { connection: a, reason: LeaveReason::Reconfiguring },
                    ServerEvent::PlayerJoined { connection: b, .. },
                ] => assert_eq!((a, b), (&connection, &connection), "{what}：应该是同一条连接"),
                other => panic!("{what}：服务端的事件不对：{other:?}"),
            }
            assert!(
                matches!(&client.events[..], [ClientEvent::Reconfiguring, ClientEvent::Joined { .. }]),
                "{what}：客户端的事件不对：{:?}",
                client.events
            );
            assert_content(&client, round, &what);
            exchange(&mut server, &mut client, &connection, &format!("第 {i} 次"));
        }
        assert_eq!(server.inner.connection_count(), 1, "{kind:?}");
    }
}

// ---------------------------------------------------------------- 保活和延迟

fn keep_alive_server(kind: Kind, protocols: &Protocols, timeouts: Timeouts) -> Server {
    Server::new(protocols.clone(), ServerOptions { timeouts, ..server_options(kind) }, ServerData::default())
}

/// 能力 net-protocol / 需求「保活和延迟」 / 场景「正常」
#[test]
fn keep_alive_keeps_connection_and_measures_latency() {
    let protocols = protocols();
    let keep_alive = Duration::from_millis(300);
    for kind in NETWORK {
        let mut server = keep_alive_server(kind, &protocols, Timeouts { keep_alive, ..Default::default() });
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);
        let connection = last_joined(&server);

        // 客户端隔 50 毫秒才处理一次，量出来的延迟就不会是 0。
        let start = Instant::now();
        let mut last_step = start;
        wait_until("过了 5 个周期，而且量出了延迟", || {
            server.step();
            if last_step.elapsed() >= Duration::from_millis(50) {
                client.step();
                last_step = Instant::now();
            }
            assert_eq!(server.left(), [], "{kind:?}");
            assert_eq!(client.disconnected(), None, "{kind:?}");
            start.elapsed() > keep_alive * 5 && connection.latency() > 0
        });
        // 每次回应都赶在下一次到点之前，所以平均值不会超过一个周期。
        assert!(connection.latency() <= 300, "{kind:?} 延迟 {} 毫秒", connection.latency());
        exchange(&mut server, &mut client, &connection, "几个周期之后");
    }
}

/// 能力 net-protocol / 需求「保活和延迟」 / 场景「不回应」
#[test]
fn keep_alive_timeout_when_client_stops_processing() {
    let protocols = protocols();
    let timeout = Component::translatable("disconnect.timeout");
    let keep_alive = Duration::from_millis(400);
    for kind in NETWORK {
        // `read` 留默认的 30 秒，断开只能是保活引起的。
        let mut server = keep_alive_server(kind, &protocols, Timeouts { keep_alive, ..Default::default() });
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);

        // 从这里起只推进服务端；客户端的传输由后台线程管，还通着。
        let start = Instant::now();
        wait_until("服务端断开", || {
            server.step();
            !server.left().is_empty()
        });
        let took = start.elapsed();
        assert_eq!(server.left(), [LeaveReason::Disconnected(timeout.clone())], "{kind:?}");
        // 停下的时刻落在周期里的哪一点不一定，所以是 1～2 个周期；下限留一点推进的误差，上限留出机器忙的余地。
        assert!(took >= keep_alive * 3 / 4, "{kind:?} 断得太早：{took:?}");
        assert!(took < keep_alive * 4, "{kind:?} 断得太晚：{took:?}");

        // 客户端恢复处理后知道原因。
        assert_eq!(wait_disconnected(&mut server, &mut client), timeout, "{kind:?}");
        assert_eq!(server.left().len(), 1, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「保活和延迟」 / 场景「乱回应」：服务端没有在等回应
#[test]
fn unexpected_keep_alive_response() {
    let protocols = protocols();
    for kind in NETWORK {
        // 周期是默认的 15 秒，测试期间服务端不会发保活。
        let mut server = server(kind, &protocols, 20);
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);
        let start = Instant::now();
        client.inner.send(KeepAlive(12345)).unwrap();
        wait_disconnected(&mut server, &mut client);
        assert!(start.elapsed() < Timeouts::default().keep_alive, "{kind:?} 不是因为乱回应断开的");
        wait_no_connections(&mut server);
        assert_eq!(server.left().len(), 1, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「保活和延迟」 / 场景「乱回应」：服务端在等回应，回来的编号不对
#[test]
fn wrong_keep_alive_id() {
    let protocols = protocols();
    let keep_alive = Duration::from_secs(1);
    for kind in NETWORK {
        let mut server = keep_alive_server(kind, &protocols, Timeouts { keep_alive, ..Default::default() });
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);
        settle(&mut server, &mut [&mut client]);

        // 客户端不处理，等服务端的保活到达传输层，再替它回一个错的编号。
        let since = client.inner.handle().transport().stats().messages_received;
        wait_unread_message(&mut server, &client, since);
        assert_eq!(server.left(), [], "{kind:?}");
        let sent = Instant::now();
        client.inner.send(KeepAlive(-1)).unwrap();
        wait_until("服务端断开", || {
            server.step();
            !server.left().is_empty()
        });
        assert!(sent.elapsed() < keep_alive * 3 / 4, "{kind:?} 是等到下一个周期才断的，不是因为编号不对");
        wait_disconnected(&mut server, &mut client);
        assert_eq!(server.left().len(), 1, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「保活和延迟」 / 场景「单人停住」
#[test]
fn memory_connection_never_times_out() {
    let protocols = protocols();
    let short = Duration::from_millis(40);
    let timeouts = Timeouts { keep_alive: short, read: short, ..Default::default() };
    for kind in [Kind::Memory, Kind::MemoryEncoded] {
        let mut server = keep_alive_server(kind, &protocols, timeouts);
        let options = ClientOptions { timeouts, ..ClientOptions::new("player") };
        let mut client = Client::connect(&server, kind, protocols.clone(), options);
        join(&mut server, &mut client);
        let connection = last_joined(&server);
        assert!(connection.is_memory_connection());

        // 两端轮流停住，每次都远超过保活和读超时。
        for (server_runs, client_runs) in [(true, false), (false, true), (false, false)] {
            let start = Instant::now();
            wait_until("停住 10 个周期", || {
                if server_runs {
                    server.step();
                }
                if client_runs {
                    client.step();
                }
                start.elapsed() > short * 10
            });
            settle(&mut server, &mut [&mut client]);
            assert_eq!(server.left(), [], "{kind:?}");
            assert_eq!(client.disconnected(), None, "{kind:?}");
            exchange(&mut server, &mut client, &connection, &format!("恢复后 {server_runs} {client_runs}"));
        }
    }
}

// ---------------------------------------------------------------- 断开

/// 客户端拿到的原因完全相同，而且只报告一次；服务端清掉了连接。
fn assert_disconnected_with_reason(server: &mut Server, client: &mut Client, what: &str) {
    assert_eq!(wait_disconnected(server, client), reason(), "{what}");
    wait_no_connections(server);
    settle(server, &mut [client]);
    assert_eq!(disconnect_count(client), 1, "{what}：客户端应该只报告一次断开");
}

/// 能力 net-protocol / 需求「断开」 / 场景「带原因断开」：登录阶段
#[test]
fn disconnect_with_reason_in_login() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        server.hooks.deny = Some(reason());
        let mut client = client(&server, kind, &protocols, "player");
        assert_disconnected_with_reason(&mut server, &mut client, &format!("{kind:?}"));
        // 没有登录完成，所以确实是在登录阶段断开的。
        assert_eq!(client.inner.profile(), None, "{kind:?}");
        assert!(server.events.is_empty(), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「断开」 / 场景「带原因断开」：配置阶段
#[test]
fn disconnect_with_reason_in_configuration() {
    let (protocols, configuring) = protocols_watching_configuration();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        server.hooks.spawn_ready = false;
        let mut client = client(&server, kind, &protocols, "player");
        wait_configuration(&mut server, &mut client);
        let connection = configuring.lock().unwrap().pop().expect("没有问过配置任务");
        assert_eq!(connection.outbound_protocol(), Some(ConnectionProtocol::Configuration), "{kind:?}");
        connection.disconnect(reason());
        assert_disconnected_with_reason(&mut server, &mut client, &format!("{kind:?}"));
        assert!(server.events.is_empty(), "{kind:?} 没进过游戏，不该有事件：{:?}", server.events);
        assert!(!client.joined(), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「断开」 / 场景「带原因断开」：配置刚完成、进游戏前的那次检查
#[test]
fn disconnect_with_reason_right_before_play() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        server.hooks.spawn_ready = false;
        let mut client = client(&server, kind, &protocols, "player");
        wait_configuration(&mut server, &mut client);
        server.hooks.deny = Some(reason());
        server.hooks.spawn_ready = true;
        assert_disconnected_with_reason(&mut server, &mut client, &format!("{kind:?}"));
        assert!(server.events.is_empty(), "{kind:?} 没进过游戏，不该有事件：{:?}", server.events);
    }
}

/// 能力 net-protocol / 需求「断开」 / 场景「带原因断开」：游戏阶段
#[test]
fn disconnect_with_reason_in_play() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 20);
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);
        last_joined(&server).disconnect(reason());
        assert_disconnected_with_reason(&mut server, &mut client, &format!("{kind:?}"));
        assert_eq!(server.joined(), 1, "{kind:?}");
        assert_eq!(server.left(), [LeaveReason::Disconnected(reason())], "{kind:?}");
    }
}

/// 断线之后：连接清掉、离开恰好报告 `left` 次、名额空了出来（上限是 1）。
fn assert_slot_is_free(server: &mut Server, kind: Kind, protocols: &Protocols, left: usize) {
    wait_no_connections(server);
    settle(server, &mut []);
    assert_eq!(server.joined(), left, "{kind:?}");
    assert_eq!(server.left().len(), left, "{kind:?} 离开的次数不对：{:?}", server.events);
    assert!(!server.left().contains(&LeaveReason::Reconfiguring), "{kind:?}");
    assert_eq!(server.inner.players().count(), 0, "{kind:?}");

    server.hooks.spawn_ready = true;
    let mut next = client(server, kind, protocols, "next");
    join(server, &mut next);
    settle(server, &mut [&mut next]);
    assert_eq!(server.left().len(), left, "{kind:?} 又报告了一次离开");
}

/// 能力 net-protocol / 需求「断开」 / 场景「中途断线」：登录阶段
#[test]
fn connection_lost_in_login() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 1);
        // 只推进服务端：它回了登录完成，客户端还没确认，两边都停在登录阶段。
        let client = client(&server, kind, &protocols, "player");
        wait_unread_message(&mut server, &client, 0);
        assert_eq!(server.inner.connection_count(), 1, "{kind:?}");
        assert_eq!(client.inner.protocol(), Some(ConnectionProtocol::Login), "{kind:?}");
        drop(client);
        assert_slot_is_free(&mut server, kind, &protocols, 0);
    }
}

/// 能力 net-protocol / 需求「断开」 / 场景「中途断线」：配置阶段
#[test]
fn connection_lost_in_configuration() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 1);
        server.hooks.spawn_ready = false;
        let mut client = client(&server, kind, &protocols, "player");
        wait_configuration(&mut server, &mut client);
        assert_eq!(server.inner.connection_count(), 1, "{kind:?}");
        drop(client);
        assert_slot_is_free(&mut server, kind, &protocols, 0);
    }
}

/// 能力 net-protocol / 需求「断开」 / 场景「中途断线」：游戏阶段
#[test]
fn connection_lost_in_play() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 1);
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);
        drop(client);
        assert_slot_is_free(&mut server, kind, &protocols, 1);
    }
}

/// 能力 net-protocol / 需求「断开」 / 场景「中途断线」：两边同时断开，离开也只报告一次
#[test]
fn both_sides_disconnect_at_once() {
    let protocols = protocols();
    for kind in ALL {
        let mut server = server(kind, &protocols, 1);
        let mut client = client(&server, kind, &protocols, "player");
        join(&mut server, &mut client);
        let connection = last_joined(&server);
        drop(client);
        connection.disconnect(reason());
        connection.disconnect(Component::literal("第二次"));
        assert_slot_is_free(&mut server, kind, &protocols, 1);
    }
}

/// 测试用的模组消息。
struct Nudge(String);

impl CustomPacketPayload for Nudge {
    const ID: &'static str = "rmc_test:nudge";
}

/// 事件里的 [`Note`] 写了什么。
fn note(e: ClientEvent) -> String {
    match &e {
        ClientEvent::Packet(p) if p.is::<Note>() => p.get::<Note>().unwrap().0.clone(),
        _ => panic!("不该有这个事件：{e:?}"),
    }
}

/// `ClientConnection::process_until` 停下以后，剩下的事件和模组消息留到下次（openspec 变更 multiplayer-screens，design.md D5：
/// 连接页停在 `Joined`，后面的留给游戏）。
///
/// 只走内存通道：发一个马上收一个，队列里的次序是定的。停在哪里和传输没有关系。
#[test]
fn process_until_leaves_the_rest() {
    let register = |e: &mut RegisterPayloadHandlersEvent| {
        let codec = STRING_UTF8.map(Nudge, |n: &Nudge| n.0.clone());
        e.registrar("rmc_test", "1").play_to_client(codec);
    };
    for kind in [Kind::Memory, Kind::MemoryEncoded] {
        let nudges = Arc::new(Mutex::new(Vec::new()));
        let log = nudges.clone();
        let on_client = NetworkRegistry::setup_client(register, |c| {
            c.register::<Nudge>(move |n, _| log.lock().unwrap().push(n.0.clone()));
        });
        let handled = || nudges.lock().unwrap().clone();
        let mut server = server(kind, &protocols_with(NetworkRegistry::setup(register).unwrap()), 20);
        let mut client = client(&server, kind, &protocols_with(on_client.unwrap()), "player");
        join(&mut server, &mut client);

        let connection = last_joined(&server);
        let mut receive = |send: &dyn Fn()| {
            let before = client.inner.handle().transport().stats().messages_received;
            send();
            assert!(client.inner.handle().transport().stats().messages_received > before, "{kind:?} 前提：发出去马上就到");
            client.inner.tick(&mut ());
        };
        receive(&|| connection.send(Note("一".into())).unwrap());
        receive(&|| connection.send_payload(Nudge("推".into())).unwrap());
        for text in ["二", "三", "四"] {
            receive(&|| connection.send(Note(text.into())).unwrap());
        }

        let take = |stop: bool| {
            let mut seen = Vec::new();
            client.inner.process_until(&mut (), |_, e| {
                seen.push(note(e));
                stop
            });
            seen
        };
        assert_eq!(take(true), ["一"], "{kind:?} 第一个就停");
        assert_eq!(handled(), Vec::<String>::new(), "{kind:?} 停下以后不该再执行模组消息");
        assert_eq!(take(true), ["二"], "{kind:?}");
        assert_eq!(handled(), ["推"], "{kind:?} 模组消息在两个事件中间执行");
        // 不停就一直到空
        assert_eq!(take(false), ["三", "四"], "{kind:?}");
        assert_eq!(take(false), Vec::<String>::new(), "{kind:?} 不该重复");
        assert_eq!(handled(), ["推"], "{kind:?} 模组消息只执行一次");
    }
}
