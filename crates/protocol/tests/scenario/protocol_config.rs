//! 配置阶段的场景测试：编号对照、数据驱动的注册表、标签、功能开关、同步配置、配置任务。
//! 照 openspec 变更 net-protocol 的规格写，只走公开接口，只用回环地址。

use crate::common;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use net::{Bytes, Channel, Limits, Message};
use protocol::codec::byte_buf_codecs::{VAR_INT, registry};
use protocol::codec::{StreamCodec, of};
use protocol::packets::*;
use protocol::*;
use world::id::Identifier;

// ---------------------------------------------------------------- 准备

const BLOCK: &str = "minecraft:block";

fn ids(names: &[&str]) -> Vec<Identifier> {
    names.iter().map(|n| id(n)).collect()
}

fn in_order(names: &[&str]) -> RegistrySnapshot {
    RegistrySnapshot::in_order(ids(names))
}

fn built_in(key: &str, names: &[&str]) -> Arc<RegistryAccess> {
    Arc::new(RegistryAccess::builder().built_in(id(key), in_order(names)).build().unwrap())
}

fn pack(name: &str) -> KnownPack {
    KnownPack { namespace: "rmc_test".into(), id: name.into(), version: "1".into() }
}

/// 服务端条目的内容，和 [`local_bytes`] 一定不同。
fn server_bytes(entry: Identifier) -> Bytes {
    format!("服务端的内容 {entry}").into_bytes().into()
}

/// 客户端从本机取到的内容。
fn local_bytes(registry: Identifier, entry: Identifier) -> Bytes {
    format!("本机的内容 {registry} {entry}").into_bytes().into()
}

fn entry(name: &str, known_pack: Option<KnownPack>) -> RegistryEntry {
    let id = id(name);
    RegistryEntry { id, data: server_bytes(id), known_pack }
}

fn contents(r: &RegistryAccess, key: Identifier) -> Vec<(Identifier, Bytes)> {
    let r = r.registry(key).unwrap_or_else(|| panic!("没有注册表 {key}"));
    r.entries().iter().map(|e| (e.id, e.data.clone())).collect()
}

fn server_options(kind: Kind) -> ServerOptions {
    ServerOptions { connection: options(kind), ..Default::default() }
}

fn server(kind: Kind, protocols: &Protocols, data: ServerData) -> Server {
    Server::new(protocols.clone(), server_options(kind), data)
}

fn client(server: &Server, kind: Kind, protocols: &Protocols, set: impl FnOnce(&mut ClientOptions)) -> Client {
    let mut o = ClientOptions::new("rmc_test");
    set(&mut o);
    Client::connect(server, kind, protocols.clone(), o)
}

/// 断开原因里的全部文字：翻译键、原文，加上各层参数。
fn text(c: &Component) -> String {
    match c {
        Component::Literal(s) => s.clone(),
        Component::Translatable { key, args } => {
            let args: Vec<String> = args.iter().map(text).collect();
            format!("{key} {}", args.join(" "))
        }
        Component::Compound(parts) => parts.iter().map(text).collect::<Vec<_>>().join(" "),
        Component::Styled { text: t, .. } | Component::OrElse { text: t, .. } => text(t),
    }
}

/// 客户端的本机数据，并记下被问了什么、收到了什么。
#[derive(Default)]
struct Local {
    asked: Vec<(Identifier, Identifier)>,
    configs: Vec<(String, Bytes)>,
    /// 本机没有内容。
    missing: bool,
    /// 有值时本机的内容和它相同，否则是 [`local_bytes`]。
    same_as: Option<Arc<RegistryAccess>>,
}

impl ClientHooks for Local {
    fn known_entry(&mut self, registry: Identifier, entry: Identifier) -> Option<Bytes> {
        self.asked.push((registry, entry));
        if self.missing {
            return None;
        }
        match &self.same_as {
            Some(r) => r.registry(registry)?.data(entry).cloned(),
            None => Some(local_bytes(registry, entry)),
        }
    }

    fn receive_synced_config(&mut self, file_name: &str, contents: &Bytes) {
        self.configs.push((file_name.into(), contents.clone()));
    }
}

/// 和 common 的 `join` 一样，客户端带上自己的回调。
fn join_with(server: &mut Server, client: &mut Client, local: &mut Local) {
    wait_until("进入游戏", || {
        server.step();
        client.step_with(local);
        if let Some(reason) = client.disconnected() {
            panic!("没进游戏就断开了：{reason}");
        }
        client.joined() && server.joined() > 0
    });
}

/// 没进过游戏就断开了，返回原因的全部文字。
fn rejected(what: &str, server: &mut Server, client: &mut Client) -> Component {
    let reason = wait_disconnected(server, client);
    assert!(!client.joined(), "{what}：客户端不该进游戏");
    wait_until("服务端清掉连接", || {
        server.step();
        server.inner.connection_count() == 0
    });
    assert_eq!(server.joined(), 0, "{what}：服务端不该报告玩家进入");
    reason
}

/// 手写字节的客户端：照 design.md D4 的线上格式收发，把收到的配置包按次序全记下来。只用在网络连接上。
struct Raw {
    net: Box<dyn net::Connection>,
    protocols: Protocols,
    network: ModdedNetworkReply,
    packs: Vec<KnownPack>,
    /// 回答协商的询问。
    answer_query: bool,
    /// 为真时任务的回答先扣着，等 [`Raw::release`]。
    hold: bool,
    pending: Vec<Vec<u8>>,
    log: Vec<Received>,
    closed: bool,
}

impl Raw {
    fn connect(server: &Server, kind: Kind, protocols: &Protocols) -> Raw {
        assert!(NETWORK.contains(&kind));
        let raw = Raw {
            net: connect_net(server.inner.listener(), kind, Limits::default()),
            protocols: protocols.clone(),
            network: ModdedNetworkReply::default(),
            packs: Vec::new(),
            answer_query: true,
            hold: false,
            pending: Vec::new(),
            log: Vec::new(),
            closed: false,
        };
        let hello = Hello { name: "rmc_test".into(), id: Uuid::offline_player("rmc_test") };
        raw.send(ConnectionProtocol::Login, &hello);
        raw
    }

    /// `阶段 + VarInt(包号+1) + 内容`。
    fn frame<T: Send + Sync + 'static>(&self, stage: ConnectionProtocol, packet: &T) -> Vec<u8> {
        let info = self.protocols.get(stage, PacketFlow::Serverbound).bind(None);
        let body = info.encode(packet).unwrap();
        let mut r = ByteReader::new(&body);
        let number = r.read_var_int().unwrap();
        frame(stage, number, r.read_bytes(r.remaining()).unwrap())
    }

    /// 手写一条配置阶段的模组消息：`名字 + 内容`。
    fn payload_frame(&self, name: &str, content: &[u8]) -> Vec<u8> {
        let stage = ConnectionProtocol::Configuration;
        let info = self.protocols.get(stage, PacketFlow::Serverbound).bind(None);
        let (number, ..) = info.list_packets().find(|(_, t, _)| t.id == "minecraft:custom_payload").unwrap();
        let mut out = FriendlyByteBuf::new();
        out.write_utf(name).unwrap();
        out.write_bytes(content);
        frame(stage, number as i32, out.as_slice())
    }

    fn send_bytes(&self, bytes: Vec<u8>) {
        // 对端可能已经断开，发不出去由调用方从 `closed` 看出来。
        let _ = self.net.try_send(Channel::Reliable(0), Message::from(bytes));
    }

    fn send<T: Send + Sync + 'static>(&self, stage: ConnectionProtocol, packet: &T) {
        self.send_bytes(self.frame(stage, packet));
    }

    /// 任务的回答。
    fn answer(&mut self, bytes: Vec<u8>) {
        if self.hold { self.pending.push(bytes) } else { self.send_bytes(bytes) }
    }

    fn release(&mut self) {
        assert!(!self.pending.is_empty(), "没有扣着的回答");
        for bytes in std::mem::take(&mut self.pending) {
            self.send_bytes(bytes);
        }
    }

    fn step(&mut self) {
        loop {
            let (channel, message) = match self.net.try_recv() {
                Ok(Some(m)) => m,
                Ok(None) => return,
                Err(_) => {
                    self.closed = true;
                    return;
                }
            };
            if channel == Channel::Reliable(0) {
                self.receive(&message.into_bytes());
            }
        }
    }

    fn receive(&mut self, bytes: &[u8]) {
        use ConnectionProtocol::{Configuration, Login, Play};
        let mut r = ByteReader::new(bytes);
        let stage = [Login, Configuration, Play][r.read_byte().unwrap() as usize];
        let number = r.read_var_int().unwrap();
        if number == 0 {
            return; // 框架自己的空消息和栅栏标记
        }
        let mut body = FriendlyByteBuf::new();
        body.write_var_int(number - 1);
        body.write_bytes(r.read_bytes(r.remaining()).unwrap());
        let info = self.protocols.get(stage, PacketFlow::Clientbound).bind(None);
        let packet = info.decode(body.as_slice()).unwrap();

        if packet.is::<LoginFinished>() {
            self.send(Login, &LoginAcknowledged);
            self.send(Configuration, &Brand("rmc_test".into()));
            self.send(Configuration, &ClientInformation::default());
        } else if packet.is::<ModdedNetworkQuery>() && self.answer_query {
            self.send(Configuration, &self.network);
        } else if let Some(k) = packet.get::<KeepAlive>() {
            self.send(stage, k);
        } else if packet.is::<FrozenRegistrySyncCompleted>() {
            self.answer(self.frame(Configuration, &FrozenRegistrySyncCompleted));
        } else if packet.is::<SelectKnownPacks>() {
            self.answer(self.frame(Configuration, &SelectKnownPacks(self.packs.clone())));
        } else if packet.is::<FeatureFlagData>() {
            self.answer(self.frame(Configuration, &FeatureFlagAcknowledge));
        } else if packet.packet_type.id == "minecraft:custom_payload" {
            self.answer(self.payload_frame(Answer::ID, &[1]));
        } else if packet.is::<FinishConfiguration>() {
            self.send(Configuration, &FinishConfiguration);
        }
        self.log.push(packet);
    }

    fn all<T: 'static>(&self) -> Vec<&T> {
        self.log.iter().filter_map(|p| p.get::<T>()).collect()
    }

    fn has<T: 'static>(&self) -> bool {
        !self.all::<T>().is_empty()
    }

    /// 推进两端，直到条件成立。中途断开就失败。
    fn wait(&mut self, server: &mut Server, what: &str, mut done: impl FnMut(&Raw, &Server) -> bool) {
        wait_until(what, || {
            server.step();
            self.step();
            if done(self, server) {
                return true;
            }
            let reason: Vec<String> = self.all::<Disconnect>().iter().map(|d| text(&d.reason)).collect();
            assert!(!self.closed, "等“{what}”时断开了：{reason:?}");
            false
        });
    }

    /// 再过两次保活，其间除了保活什么也没收到。保活和别的配置包在同一条有序的通道上，
    /// 所以这说明服务端确实停着没往下走，而连接是活的。
    fn assert_waiting(&mut self, server: &mut Server, what: &str) {
        let from = self.log.len();
        let kept = self.all::<KeepAlive>().len();
        self.wait(server, "保活", |r, _| r.all::<KeepAlive>().len() >= kept + 2);
        let others: Vec<String> =
            self.log[from..].iter().filter(|p| !p.is::<KeepAlive>()).map(|p| p.packet_type.id.to_string()).collect();
        assert!(others.is_empty(), "{what}：服务端应该停着等，却发来了 {others:?}");
        assert_eq!(server.joined(), 0, "{what}：不该进游戏");
        assert_eq!(server.inner.connection_count(), 1, "{what}：连接不该断");
    }
}

fn frame(stage: ConnectionProtocol, number: i32, content: &[u8]) -> Vec<u8> {
    let mut out = FriendlyByteBuf::new();
    out.write_byte(match stage {
        ConnectionProtocol::Login => 0,
        ConnectionProtocol::Configuration => 1,
        ConnectionProtocol::Play => 2,
    });
    out.write_var_int(number + 1);
    out.write_bytes(content);
    out.into_vec()
}

/// 保活很勤的服务端，给 [`Raw::assert_waiting`] 用。
fn lively_server(kind: Kind, protocols: &Protocols, data: ServerData) -> Server {
    let mut o = server_options(kind);
    o.timeouts.keep_alive = Duration::from_millis(100);
    Server::new(protocols.clone(), o, data)
}

// ---------------------------------------------------------------- 内置注册表的编号对照

/// 游戏阶段的一个包，内容是方块注册表里的一个名字，线上写成编号。
struct BlockRef(Identifier);

fn block_ref_protocols() -> Protocols {
    let add = |b: ProtocolInfoBuilder| {
        let codec = registry(id(BLOCK)).map(BlockRef, |r: &BlockRef| r.0);
        b.add_packet("rmc_test:block_ref", codec, PacketSpec::on(PacketChannel::World))
    };
    Protocols::new(Arc::default(), add, add).unwrap()
}

/// 能力 net-protocol / 需求「内置注册表的编号对照」 / 场景「编号不同」
#[test]
fn different_ids_use_the_servers() {
    let server_names = ["rmc_test:c", "rmc_test:a", "rmc_test:d", "rmc_test:b"];
    let client_names = ["rmc_test:extra1", "rmc_test:a", "rmc_test:b", "rmc_test:extra2", "rmc_test:c", "rmc_test:d"];
    let protocols = block_ref_protocols();
    for kind in NETWORK {
        let data = ServerData { registries: built_in(BLOCK, &server_names), ..Default::default() };
        let mut s = server(kind, &protocols, data);
        let mut c = client(&s, kind, &protocols, |o| o.registries = built_in(BLOCK, &client_names));
        join(&mut s, &mut c);

        let access = c.registries().unwrap().clone();
        let blocks = access.registry(id(BLOCK)).unwrap();
        for (n, name) in server_names.iter().enumerate() {
            assert_eq!(blocks.by_id(n as u32), Some(id(name)), "{kind:?} 编号 {n}");
            assert_eq!(blocks.id_of(id(name)), Some(n as u32), "{kind:?} {name}");
        }
        for extra in ["rmc_test:extra1", "rmc_test:extra2"] {
            assert_eq!(blocks.id_of(id(extra)), None, "{kind:?} 多出来的 {extra} 不该有编号");
        }
        for n in 4..10 {
            assert_eq!(blocks.by_id(n), None, "{kind:?} 服务端没有编号 {n}");
        }

        // 游戏阶段的包按编号写，两个方向都解出同样的名字。
        let player = s.inner.players().next().unwrap().clone();
        for name in server_names {
            player.send(BlockRef(id(name))).unwrap();
            c.inner.send(BlockRef(id(name))).unwrap();
        }
        let expected = ids(&server_names);
        let (mut at_client, mut at_server) = (Vec::new(), Vec::new());
        wait_until("两边都收到", || {
            s.step();
            c.step();
            assert!(c.disconnected().is_none(), "{kind:?} 断开了：{:?}", c.disconnected());
            let get = |p: &Received| p.get::<BlockRef>().map(|r| r.0);
            at_client.clear();
            at_client.extend(c.events.iter().filter_map(|e| match e {
                ClientEvent::Packet(p) => get(p),
                _ => None,
            }));
            at_server.clear();
            at_server.extend(s.events.iter().filter_map(|e| match e {
                ServerEvent::Packet { packet, .. } => get(packet),
                _ => None,
            }));
            at_client.len() >= 4 && at_server.len() >= 4
        });
        assert_eq!(at_client, expected, "{kind:?} 客户端解出的名字");
        assert_eq!(at_server, expected, "{kind:?} 服务端解出的名字");
    }
}

/// 能力 net-protocol / 需求「内置注册表的编号对照」 / 场景「编号不同」
///
/// 编号不连续，另带一个旧名字的别名（design.md D6）。
#[test]
fn sparse_ids_and_aliases() {
    let snapshot = RegistrySnapshot {
        ids: vec![(0, id("rmc_test:b")), (5, id("rmc_test:c")), (300, id("rmc_test:a"))],
        aliases: vec![(id("rmc_test:old_a"), id("rmc_test:a"))],
    };
    let registries = Arc::new(RegistryAccess::builder().built_in(id(BLOCK), snapshot).build().unwrap());
    let protocols = plain_protocols();
    for kind in NETWORK {
        let data = ServerData { registries: registries.clone(), ..Default::default() };
        let mut s = server(kind, &protocols, data);
        let names = ["rmc_test:a", "rmc_test:b", "rmc_test:c"];
        let mut c = client(&s, kind, &protocols, |o| o.registries = built_in(BLOCK, &names));
        join(&mut s, &mut c);
        let access = c.registries().unwrap();
        let blocks = access.registry(id(BLOCK)).unwrap();
        for (n, name) in [(0, "rmc_test:b"), (5, "rmc_test:c"), (300, "rmc_test:a")] {
            assert_eq!(blocks.by_id(n), Some(id(name)), "{kind:?}");
            assert_eq!(blocks.id_of(id(name)), Some(n), "{kind:?}");
        }
        assert_eq!(blocks.by_id(1), None, "{kind:?} 空着的编号");
        assert_eq!(blocks.id_of(id("rmc_test:old_a")), Some(300), "{kind:?} 旧名字");
    }
}

/// 能力 net-protocol / 需求「内置注册表的编号对照」 / 场景「编号不同」
///
/// 和真实差不多的规模：1121 个方块编号打乱、客户端多 5 个，加 32 个数据驱动的注册表。
#[test]
fn realistic_size() {
    const BLOCKS: usize = 1121;
    let natural: Vec<Identifier> = (0..BLOCKS).map(|i| id(&format!("rmc_test:block_{i}"))).collect();
    // 500 和 1121 互质，所以这是一个排列。
    let shuffled: Vec<Identifier> = (0..BLOCKS).map(|i| natural[(i * 500 + 7) % BLOCKS]).collect();
    assert_eq!(shuffled.iter().collect::<HashSet<_>>().len(), BLOCKS);
    let mut local_names = natural.clone();
    for i in 0..5 {
        local_names.insert(i * 200, id(&format!("rmc_test:extra_block_{i}")));
    }

    let mut b = RegistryAccess::builder().built_in(id(BLOCK), RegistrySnapshot::in_order(shuffled.clone()));
    for (name, _) in SYNCHRONIZED_REGISTRIES {
        let entries = (0..20).map(|i| {
            let id = id(&format!("rmc_test:{name}/{i}"));
            let mut data = server_bytes(id).to_vec();
            data.resize(300, i as u8);
            RegistryEntry { id, data: data.into(), known_pack: Some(pack("core")) }
        });
        b = b.dynamic(id(name), entries.collect());
    }
    let registries = Arc::new(b.build().unwrap());
    let local_registries = RegistryAccess::builder().built_in(id(BLOCK), RegistrySnapshot::in_order(local_names));
    let local_registries = Arc::new(local_registries.build().unwrap());

    let protocols = plain_protocols();
    for kind in NETWORK {
        for same_packs in [false, true] {
            let data =
                ServerData { registries: registries.clone(), known_packs: vec![pack("core")], ..Default::default() };
            let mut s = server(kind, &protocols, data);
            let mut c = client(&s, kind, &protocols, |o| {
                o.registries = local_registries.clone();
                if same_packs {
                    o.known_packs = vec![pack("core")];
                }
            });
            let mut local = Local { same_as: Some(registries.clone()), ..Default::default() };
            join_with(&mut s, &mut c, &mut local);

            let access = c.registries().unwrap();
            let blocks = access.registry(id(BLOCK)).unwrap();
            for (n, name) in shuffled.iter().enumerate() {
                assert_eq!(blocks.by_id(n as u32), Some(*name), "{kind:?}");
                assert_eq!(blocks.id_of(*name), Some(n as u32), "{kind:?}");
            }
            for i in 0..5 {
                assert_eq!(blocks.id_of(id(&format!("rmc_test:extra_block_{i}"))), None, "{kind:?}");
            }
            for (name, _) in SYNCHRONIZED_REGISTRIES {
                assert_eq!(contents(access, id(name)), contents(&registries, id(name)), "{kind:?} {name}");
            }
            assert_eq!(local.asked.len(), if same_packs { 32 * 20 } else { 0 }, "{kind:?} 从本机取了几条");
        }
    }
}

/// 能力 net-protocol / 需求「内置注册表的编号对照」 / 场景「客户端缺条目」
#[test]
fn client_misses_entries() {
    let protocols = plain_protocols();
    for kind in NETWORK {
        let names = ["rmc_test:a", "rmc_test:missing_one", "rmc_test:b", "rmc_test:missing_two"];
        let data = ServerData { registries: built_in(BLOCK, &names), ..Default::default() };
        let mut s = server(kind, &protocols, data);
        let local = built_in(BLOCK, &["rmc_test:a", "rmc_test:b"]);
        let mut c = client(&s, kind, &protocols, |o| o.registries = local);
        let reason = rejected("缺条目", &mut s, &mut c);
        assert_eq!(reason.key(), Some("neoforge.network.registries.sync.server-with-unknown-keys"), "{kind:?}");
        let text = text(&reason);
        for name in ["rmc_test:missing_one", "rmc_test:missing_two"] {
            assert!(text.contains(&format!("ResourceKey[{BLOCK} / {name}]")), "{kind:?} 原因里没有 {name}：{text}");
        }
        for name in ["rmc_test:a", "rmc_test:b"] {
            assert!(!text.contains(name), "{kind:?} {name} 两边都有，不该列出来：{text}");
        }
    }
}

/// 能力 net-protocol / 需求「内置注册表的编号对照」 / 场景「客户端没有的注册表」
#[test]
fn client_misses_a_registry() {
    let protocols = plain_protocols();
    for kind in NETWORK {
        for empty in [true, false] {
            let extra: &[&str] = if empty { &[] } else { &["rmc_test:gadget"] };
            let b = RegistryAccess::builder()
                .built_in(id(BLOCK), in_order(&["rmc_test:a"]))
                .built_in(id("rmc_test:machine_type"), in_order(extra));
            let data = ServerData { registries: Arc::new(b.build().unwrap()), ..Default::default() };
            let mut s = server(kind, &protocols, data);
            let mut c = client(&s, kind, &protocols, |o| o.registries = built_in(BLOCK, &["rmc_test:a"]));
            if empty {
                join(&mut s, &mut c);
                let blocks = c.registries().unwrap().registry(id(BLOCK)).unwrap();
                assert_eq!(blocks.id_of(id("rmc_test:a")), Some(0), "{kind:?}");
            } else {
                let text = text(&rejected("多一个注册表", &mut s, &mut c));
                assert!(text.contains("rmc_test:machine_type"), "{kind:?} 原因里没有注册表的名字：{text}");
            }
        }
    }
}

// ---------------------------------------------------------------- 数据驱动的注册表

const BIOME: &str = "minecraft:worldgen/biome";
const MACHINE: &str = "rmc_test:machine_recipe";

/// 一个原版的、一个模组的注册表：条目来自 `core`、`extra` 两个包，各有一条不来自任何包。
fn dynamic_registries() -> Arc<RegistryAccess> {
    let b = RegistryAccess::builder()
        .dynamic(
            id(BIOME),
            vec![
                entry("rmc_test:plains", Some(pack("core"))),
                entry("rmc_test:generated", None),
                entry("rmc_test:desert", Some(pack("extra"))),
            ],
        )
        .dynamic(id(MACHINE), vec![entry("rmc_test:press", None), entry("rmc_test:crush", Some(pack("core")))]);
    Arc::new(b.build().unwrap())
}

fn dynamic_data() -> ServerData {
    ServerData {
        registries: dynamic_registries(),
        known_packs: vec![pack("core"), pack("extra")],
        ..Default::default()
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「已知数据包相同」
///
/// 两边的内容故意不同，这样能看出内容是从哪边来的。
#[test]
fn same_packs_take_contents_locally() {
    let protocols = plain_protocols();
    for kind in ALL {
        let mut s = server(kind, &protocols, dynamic_data());
        let packs = vec![pack("core"), pack("extra")];
        let mut c = client(&s, kind, &protocols, |o| o.known_packs = packs);
        let mut local = Local::default();
        join_with(&mut s, &mut c, &mut local);

        let access = c.registries().unwrap();
        let (biome, machine) = (id(BIOME), id(MACHINE));
        let from_local = |r, name| (id(name), local_bytes(r, id(name)));
        let from_server = |name| (id(name), server_bytes(id(name)));
        assert_eq!(
            contents(access, biome),
            [from_local(biome, "rmc_test:plains"), from_server("rmc_test:generated"), from_local(biome, "rmc_test:desert")],
            "{kind:?}"
        );
        assert_eq!(
            contents(access, machine),
            [from_server("rmc_test:press"), from_local(machine, "rmc_test:crush")],
            "{kind:?}"
        );
        let r = access.registry(biome).unwrap();
        assert!(r.is_dynamic());
        assert_eq!((r.id_of(id("rmc_test:desert")), r.by_id(1)), (Some(2), Some(id("rmc_test:generated"))), "{kind:?}");

        let asked: HashSet<_> = local.asked.iter().copied().collect();
        let expected = [(biome, "rmc_test:plains"), (biome, "rmc_test:desert"), (machine, "rmc_test:crush")];
        assert_eq!(asked, expected.map(|(r, name)| (r, id(name))).into(), "{kind:?} 只问来自数据包的条目");
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「已知数据包相同」
///
/// 本机的内容和服务端一样时，最后的结果也一样。
#[test]
fn same_packs_same_result() {
    let protocols = plain_protocols();
    for kind in ALL {
        let mut s = server(kind, &protocols, dynamic_data());
        let packs = vec![pack("core"), pack("extra")];
        let mut c = client(&s, kind, &protocols, |o| o.known_packs = packs);
        let mut local = Local { same_as: Some(dynamic_registries()), ..Default::default() };
        join_with(&mut s, &mut c, &mut local);
        for key in [BIOME, MACHINE] {
            assert_eq!(contents(c.registries().unwrap(), id(key)), contents(&dynamic_registries(), id(key)), "{kind:?}");
        }
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「已知数据包相同」
///
/// 本机其实取不到时断开（design.md D6）。
#[test]
fn same_packs_but_nothing_local() {
    let protocols = plain_protocols();
    for kind in ALL {
        let mut s = server(kind, &protocols, dynamic_data());
        let packs = vec![pack("core"), pack("extra")];
        let mut c = client(&s, kind, &protocols, |o| o.known_packs = packs);
        let mut local = Local { missing: true, ..Default::default() };
        wait_until("客户端断开", || {
            s.step();
            c.step_with(&mut local);
            c.disconnected().is_some()
        });
        assert!(!c.joined(), "{kind:?}");
        assert!(!local.asked.is_empty(), "{kind:?} 没有问过本机，断开是别的原因");
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「已知数据包相同」、「已知数据包不同」
///
/// 直接看线上的包：相同时来自数据包的条目只有名字，不同时全部带内容；次序照 `SYNCHRONIZED_REGISTRIES`，模组的在后。
#[test]
fn what_is_on_the_wire() {
    let protocols = plain_protocols();
    let known = pack("core");
    let mut b = RegistryAccess::builder()
        .dynamic(id("rmc_test:aaa"), vec![entry("rmc_test:known", Some(known.clone())), entry("rmc_test:own", None)]);
    // 倒着加，免得次序碰巧对上。
    for (name, _) in SYNCHRONIZED_REGISTRIES.iter().rev() {
        b = b.dynamic(id(name), vec![entry("rmc_test:known", Some(known.clone())), entry("rmc_test:own", None)]);
    }
    let registries = Arc::new(b.build().unwrap());
    let order: Vec<Identifier> =
        SYNCHRONIZED_REGISTRIES.iter().map(|(n, _)| id(n)).chain([id("rmc_test:aaa")]).collect();

    for kind in NETWORK {
        for same in [true, false] {
            let data =
                ServerData { registries: registries.clone(), known_packs: vec![known.clone()], ..Default::default() };
            let mut s = server(kind, &protocols, data);
            let mut raw = Raw::connect(&s, kind, &protocols);
            if same {
                raw.packs = vec![known.clone()];
            }
            raw.wait(&mut s, "进入游戏", |_, s| s.joined() == 1);

            let asked: Vec<_> = raw.all::<SelectKnownPacks>().iter().map(|p| p.0.clone()).collect();
            assert_eq!(asked, [vec![known.clone()]], "{kind:?} 服务端问的数据包");
            let sent = raw.all::<RegistryData>();
            assert_eq!(sent.iter().map(|d| d.registry).collect::<Vec<_>>(), order, "{kind:?} 注册表的次序");
            let (a, b) = (id("rmc_test:known"), id("rmc_test:own"));
            let expected = [(a, (!same).then(|| server_bytes(a))), (b, Some(server_bytes(b)))];
            for d in sent {
                assert_eq!(d.entries, expected, "{kind:?} 数据包相同={same} {}", d.registry);
            }
        }
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「已知数据包不同」
#[test]
fn different_packs_send_everything() {
    let protocols = plain_protocols();
    let old = KnownPack { version: "0".into(), ..pack("extra") };
    for kind in ALL {
        // 少一个；一个也没有；名字一样但版本不同。
        for packs in [vec![pack("core")], vec![], vec![pack("core"), old.clone()]] {
            let mut s = server(kind, &protocols, dynamic_data());
            let mut c = client(&s, kind, &protocols, |o| o.known_packs = packs.clone());
            let mut local = Local::default();
            join_with(&mut s, &mut c, &mut local);
            for key in [BIOME, MACHINE] {
                let got = contents(c.registries().unwrap(), id(key));
                assert_eq!(got, contents(&dynamic_registries(), id(key)), "{kind:?} {packs:?}");
            }
            assert_eq!(local.asked, [], "{kind:?} {packs:?} 不该从本机取");
        }
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「不能为空的注册表」
#[test]
fn registry_that_must_not_be_empty() {
    // 原版 26.3 `RegistryDataLoader.SYNCHRONIZED_REGISTRIES` 里带 `RegistryValidator.nonEmpty()` 的那些，照它的次序。
    let non_empty = [
        "wolf_variant",
        "wolf_sound_variant",
        "pig_variant",
        "pig_sound_variant",
        "frog_variant",
        "cat_variant",
        "cat_sound_variant",
        "cow_sound_variant",
        "cow_variant",
        "chicken_sound_variant",
        "chicken_variant",
        "zombie_nautilus_variant",
        "painting_variant",
    ];
    // 第二项是“能不能为空”。
    let marked: Vec<_> = SYNCHRONIZED_REGISTRIES.iter().filter(|(_, empty)| !empty).map(|(n, _)| id(n)).collect();
    assert_eq!(marked, ids(&non_empty), "标着不能为空的注册表");
    let protocols = plain_protocols();
    for kind in ALL {
        let data = |key: &str| {
            let b = RegistryAccess::builder().dynamic(id(key), vec![]);
            ServerData { registries: Arc::new(b.build().unwrap()), ..Default::default() }
        };
        let mut s = server(kind, &protocols, data("minecraft:wolf_variant"));
        let mut c = client(&s, kind, &protocols, |_| ());
        let text = text(&rejected("wolf_variant 是空的", &mut s, &mut c));
        assert!(text.contains("wolf_variant"), "{kind:?} 原因里没有注册表的名字：{text}");

        // 可以为空的照常进。
        let mut s = server(kind, &protocols, data(BIOME));
        let mut c = client(&s, kind, &protocols, |_| ());
        join(&mut s, &mut c);
        assert!(c.registries().unwrap().registry(id(BIOME)).is_some_and(|r| r.is_empty()), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「数据驱动的注册表」 / 场景「没问就答」
#[test]
fn known_packs_without_being_asked() {
    let protocols = plain_protocols();
    let answer = SelectKnownPacks(vec![pack("core"), pack("extra")]);
    for kind in NETWORK {
        // `early`：还在协商，没问过。否则：问过也答过了，再答一次。
        for early in [true, false] {
            let mut s = server(kind, &protocols, dynamic_data());
            s.hooks.spawn_ready = false;
            let mut raw = Raw::connect(&s, kind, &protocols);
            raw.packs = answer.0.clone();
            raw.answer_query = !early;
            if early {
                raw.wait(&mut s, "协商的询问", |r, _| r.has::<ModdedNetworkQuery>());
                assert!(!raw.has::<SelectKnownPacks>());
            } else {
                raw.wait(&mut s, "注册表发完", |r, _| r.has::<UpdateTags>());
                assert_eq!(raw.all::<SelectKnownPacks>().len(), 1);
            }
            assert!(!raw.closed && !raw.has::<Disconnect>(), "{kind:?} 违规之前不该断开");
            assert_eq!(s.inner.connection_count(), 1);

            raw.send(ConnectionProtocol::Configuration, &answer);
            wait_until("服务端断开", || {
                s.step();
                raw.step();
                raw.closed && s.inner.connection_count() == 0
            });
            assert_eq!(s.joined(), 0, "{kind:?}");
        }
    }
}

// ---------------------------------------------------------------- 标签、功能开关和同步配置

/// 能力 net-protocol / 需求「标签、功能开关和同步配置」 / 场景「标签」
#[test]
fn tags() {
    let names = ["rmc_test:c", "rmc_test:a", "rmc_test:b"];
    let (block, biome) = (id(BLOCK), id(BIOME));
    let b = RegistryAccess::builder()
        .built_in(block, in_order(&names))
        .dynamic(biome, vec![entry("rmc_test:plains", None), entry("rmc_test:desert", None)])
        .tag(block, id("rmc_test:mineable"), vec![2, 0])
        .tag(block, id("rmc_test:nothing"), vec![])
        .tag(biome, id("rmc_test:hot"), vec![1]);
    let registries = Arc::new(b.build().unwrap());
    let protocols = plain_protocols();
    for kind in ALL {
        let data = ServerData { registries: registries.clone(), ..Default::default() };
        let mut s = server(kind, &protocols, data);
        // 内存通道不对编号，两端是同一份；网络上客户端的编号不同，标签要按服务端的编号解。
        let local = if NETWORK.contains(&kind) {
            built_in(BLOCK, &["rmc_test:a", "rmc_test:b", "rmc_test:c"])
        } else {
            built_in(BLOCK, &names)
        };
        let mut c = client(&s, kind, &protocols, |o| o.registries = local);
        join(&mut s, &mut c);

        let access = c.registries().unwrap();
        for key in [block, biome] {
            let (got, want) = (access.registry(key).unwrap(), registries.registry(key).unwrap());
            assert_eq!(got.tags(), want.tags(), "{kind:?} {key}");
        }
        let members = |key, tag: &str| -> Vec<Identifier> {
            let r = access.registry(key).unwrap();
            r.tag(id(tag)).unwrap().iter().map(|n| r.by_id(*n).unwrap()).collect()
        };
        assert_eq!(members(block, "rmc_test:mineable"), ids(&["rmc_test:b", "rmc_test:c"]), "{kind:?}");
        assert_eq!(members(biome, "rmc_test:hot"), ids(&["rmc_test:desert"]), "{kind:?}");
        assert_eq!(access.registry(block).unwrap().tag(id("rmc_test:absent")), None, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「标签、功能开关和同步配置」 / 场景「标签里的编号不存在」
#[test]
fn tag_with_a_bad_id() {
    let protocols = plain_protocols();
    for kind in ALL {
        for key in [BLOCK, BIOME] {
            let b = RegistryAccess::builder()
                .built_in(id(BLOCK), in_order(&["rmc_test:a", "rmc_test:b"]))
                .dynamic(id(BIOME), vec![entry("rmc_test:plains", None), entry("rmc_test:desert", None)])
                .tag(id(key), id("rmc_test:good_tag"), vec![0, 1])
                .tag(id(key), id("rmc_test:broken_tag"), vec![0, 2]); // 只有 0 和 1
            let data = ServerData { registries: Arc::new(b.build().unwrap()), ..Default::default() };
            let mut s = server(kind, &protocols, data);
            let local = built_in(BLOCK, &["rmc_test:a", "rmc_test:b"]);
            let mut c = client(&s, kind, &protocols, |o| o.registries = local);
            let text = text(&rejected("标签的编号不存在", &mut s, &mut c));
            assert!(text.contains("rmc_test:broken_tag"), "{kind:?} {key} 原因里没有标签的名字：{text}");
        }
    }
}

/// 能力 net-protocol / 需求「标签、功能开关和同步配置」 / 场景「功能开关不同」
///
/// NeoForge 的 `CheckFeatureFlags` 在内存通道上跳过，规格没有写明，这里只测网络。
#[test]
fn different_feature_flags() {
    let (a, b) = ("rmc_test:flag_a", "rmc_test:flag_b");
    let protocols = plain_protocols();
    let cases: [(&[&str], &[&str], bool); 4] =
        [(&[a], &[], false), (&[], &[a], false), (&[a], &[b], false), (&[a, b], &[b, a], true)];
    for kind in NETWORK {
        for (at_server, at_client, ok) in cases {
            let data = ServerData { modded_features: ids(at_server), ..Default::default() };
            let mut s = server(kind, &protocols, data);
            let mut c = client(&s, kind, &protocols, |o| o.modded_features = ids(at_client));
            if ok {
                join(&mut s, &mut c);
            } else {
                let reason = rejected("功能开关不同", &mut s, &mut c);
                let key = Some("neoforge.network.feature_flags.entry_mismatch");
                assert_eq!(reason.key(), key, "{kind:?} 服务端 {at_server:?}，客户端 {at_client:?}");
            }
        }
    }
}

/// 能力 net-protocol / 需求「标签、功能开关和同步配置」：开启的功能同步给客户端（没有单独的场景）
#[test]
fn enabled_features() {
    let protocols = plain_protocols();
    for kind in ALL {
        let features = ids(&["minecraft:vanilla", "rmc_test:experiment"]);
        let data = ServerData { enabled_features: features.clone(), ..Default::default() };
        let mut s = server(kind, &protocols, data);
        let mut c = client(&s, kind, &protocols, |_| ());
        join(&mut s, &mut c);
        let got = c.events.iter().find_map(|e| match e {
            ClientEvent::Joined { enabled_features, .. } => Some(enabled_features.clone()),
            _ => None,
        });
        assert_eq!(got, Some(features), "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「标签、功能开关和同步配置」 / 场景「同步配置」
#[test]
fn synced_configs() {
    let files = [("rmc_test-server.toml", &b"speed = 3\n"[..]), ("rmc_test/other.toml", &[0, 255, 7][..])];
    let files = files.map(|(name, data)| (name.to_string(), Bytes::from_static(data)));
    let protocols = plain_protocols();
    for kind in ALL {
        let configs = files.iter().map(|(n, c)| ConfigFile { file_name: n.clone(), contents: c.clone() }).collect();
        let mut s = server(kind, &protocols, ServerData { configs, ..Default::default() });
        // 停在等出生点，这样收到配置时一定还没进游戏。
        s.hooks.spawn_ready = false;
        let mut c = client(&s, kind, &protocols, |_| ());
        let mut local = Local::default();
        if NETWORK.contains(&kind) {
            wait_until("收到两个配置", || {
                s.step();
                c.step_with(&mut local);
                assert!(c.disconnected().is_none(), "{kind:?} 断开了：{:?}", c.disconnected());
                local.configs.len() >= 2
            });
            assert!(!c.joined(), "{kind:?} 配置要在进入游戏之前收到");
        }
        s.hooks.spawn_ready = true;
        join_with(&mut s, &mut c, &mut local);
        let expected = if NETWORK.contains(&kind) { &files[..] } else { &[] };
        assert_eq!(local.configs, expected, "{kind:?}");
    }
}

// ---------------------------------------------------------------- 配置任务

/// 服务端问。
struct Ask(i32);
/// 客户端答。
struct Answer(i32);

impl CustomPacketPayload for Ask {
    const ID: &'static str = "rmc_test:ask";
}

impl CustomPacketPayload for Answer {
    const ID: &'static str = "rmc_test:answer";
}

type Log = Arc<Mutex<Vec<String>>>;

fn note(log: &Log, line: String) {
    log.lock().unwrap().push(line);
}

fn task_id(n: i32) -> Identifier {
    id(&format!("rmc_test:task_{n}"))
}

/// 发一条 [`Ask`]，等处理器完成它。
struct AskTask(i32, Log);

impl ConfigurationTask for AskTask {
    fn task_type(&self) -> Identifier {
        task_id(self.0)
    }

    fn start(&mut self, connection: &ConnectionHandle) -> Result<(), String> {
        note(&self.1, format!("开始 {}", self.0));
        connection.send_payload(Ask(self.0)).map_err(|e| e.to_string())
    }
}

/// 模组：`tasks` 往事件里加任务，`finish` 由收到的回答得出要完成哪个任务，`on_ask` 是客户端的处理器。
fn module_protocols(
    log: &Log,
    tasks: impl Fn(&mut RegisterConfigurationTasksEvent) + Send + Sync + 'static,
    finish: impl Fn(i32) -> Identifier + Send + Sync + 'static,
    on_ask: impl Fn(&Ask, &mut PayloadContext) + Send + Sync + 'static,
) -> Protocols {
    let log = log.clone();
    let registry = NetworkRegistry::setup_client(
        |event| {
            let r = event.registrar("rmc_test", "1");
            r.configuration_to_client(VAR_INT.map(Ask, |a: &Ask| a.0));
            let answer = of(|o, a: &Answer| VAR_INT.encode(o, &a.0), |i| VAR_INT.decode(i).map(Answer));
            r.configuration_to_server(answer, move |a: &Answer, ctx: &mut PayloadContext| {
                note(&log, format!("回答 {}", a.0));
                ctx.finish_current_task(finish(a.0)).unwrap();
            });
            event.on_register_configuration_tasks(tasks);
        },
        |event| {
            event.register::<Ask>(on_ask);
        },
    );
    Protocols::new(registry.unwrap(), |b| b, |b| b).unwrap()
}

fn reply_at_once(ask: &Ask, ctx: &mut PayloadContext) {
    ctx.reply(Answer(ask.0)).unwrap();
}

/// 能力 net-protocol / 需求「配置任务」 / 场景「模组的任务」
///
/// 两个任务：第一个的回答扣着，这期间不进游戏、第二个也不开始。
#[test]
fn module_task_blocks_until_answered() {
    for kind in ALL {
        let log = Log::default();
        let held: Arc<Mutex<Option<ConnectionHandle>>> = Arc::default();
        let (task_log, hold) = (log.clone(), held.clone());
        let protocols = module_protocols(
            &log,
            move |event| {
                event.register(AskTask(1, task_log.clone()));
                event.register(AskTask(2, task_log.clone()));
            },
            task_id,
            move |ask, ctx| {
                assert_eq!((ctx.flow(), ctx.protocol()), (PacketFlow::Clientbound, ConnectionProtocol::Configuration));
                if ask.0 == 1 {
                    *hold.lock().unwrap() = Some(ctx.connection().clone());
                } else {
                    ctx.reply(Answer(ask.0)).unwrap();
                }
            },
        );
        let mut s = server(kind, &protocols, ServerData::default());
        let mut c = client(&s, kind, &protocols, |_| ());
        wait_until("客户端收到第一个任务的消息", || {
            s.step();
            c.step();
            assert!(c.disconnected().is_none(), "{kind:?} 断开了：{:?}", c.disconnected());
            held.lock().unwrap().is_some()
        });
        for _ in 0..50 {
            s.step();
            c.step();
        }
        assert!(!c.joined() && s.joined() == 0, "{kind:?} 回答之前不该进游戏");
        assert!(c.disconnected().is_none(), "{kind:?}");
        assert_eq!(*log.lock().unwrap(), ["开始 1"], "{kind:?} 第一个没完成，第二个不该开始");

        held.lock().unwrap().take().unwrap().send_payload(Answer(1)).unwrap();
        join(&mut s, &mut c);
        assert_eq!(*log.lock().unwrap(), ["开始 1", "回答 1", "开始 2", "回答 2"], "{kind:?}");
    }
}

/// 收到的包属于配置阶段的哪一步；和任务无关的没有。
fn step_of(p: &Received) -> Option<&'static str> {
    Some(match p {
        p if p.is::<FrozenRegistrySyncStart>() || p.is::<FrozenRegistry>() => "编号对照",
        p if p.is::<FrozenRegistrySyncCompleted>() => "编号对照完",
        p if p.is::<SelectKnownPacks>() => "核对数据包",
        p if p.is::<RegistryData>() => "注册表",
        p if p.is::<UpdateTags>() => "标签",
        p if p.is::<ConfigFilePacket>() => "同步配置",
        p if p.is::<FeatureFlagData>() => "功能开关",
        p if p.packet_type.id == "minecraft:custom_payload" => "模组任务",
        p if p.is::<FinishConfiguration>() => "配置结束",
        _ => return None,
    })
}

/// 能力 net-protocol / 需求「配置任务」 / 场景「模组的任务」
///
/// 从线上看任务的先后。每一步的回答都先扣着，确认服务端没有往下走，再放出去。
#[test]
fn tasks_run_one_at_a_time_in_order() {
    let log = Log::default();
    let task_log = log.clone();
    let protocols = module_protocols(
        &log,
        move |event| event.register(AskTask(1, task_log.clone())),
        task_id,
        reply_at_once,
    );
    let b = RegistryAccess::builder()
        .built_in(id(BLOCK), in_order(&["rmc_test:a"]))
        .dynamic(id(BIOME), vec![entry("rmc_test:plains", None)])
        .tag(id(BLOCK), id("rmc_test:all"), vec![0]);
    let data = ServerData {
        registries: Arc::new(b.build().unwrap()),
        modded_features: ids(&["rmc_test:flag_a"]),
        configs: vec![ConfigFile { file_name: "rmc_test.toml".into(), contents: Bytes::from_static(b"a = 1") }],
        ..Default::default()
    };
    let mut s = lively_server(Kind::Quic, &protocols, data);
    let mut raw = Raw::connect(&s, Kind::Quic, &protocols);
    raw.hold = true;
    let channel = |id: &str, flow| ChannelReport {
        id: id.into(),
        mod_id: "rmc_test".into(),
        version: "1".into(),
        flow: Some(flow),
        optional: false,
    };
    raw.network.configuration =
        vec![channel(Ask::ID, PacketFlow::Clientbound), channel(Answer::ID, PacketFlow::Serverbound)];

    let steps = |raw: &Raw| {
        let mut steps: Vec<_> = raw.log.iter().filter_map(step_of).collect();
        steps.dedup();
        steps
    };
    let order =
        ["编号对照", "编号对照完", "核对数据包", "注册表", "标签", "同步配置", "功能开关", "模组任务", "配置结束"];
    for stop in ["编号对照完", "核对数据包", "功能开关", "模组任务"] {
        raw.wait(&mut s, stop, |r, _| !r.pending.is_empty());
        raw.assert_waiting(&mut s, stop);
        let upto = order.iter().position(|o| *o == stop).unwrap() + 1;
        assert_eq!(steps(&raw), order[..upto], "停在“{stop}”时");
        raw.release();
    }
    raw.wait(&mut s, "进入游戏", |_, s| s.joined() == 1);
    assert_eq!(steps(&raw), order);
    assert_eq!(*log.lock().unwrap(), ["开始 1", "回答 1"]);
}

/// 能力 net-protocol / 需求「配置任务」 / 场景「完成了别的任务」
#[test]
fn finishing_another_task() {
    for kind in ALL {
        let log = Log::default();
        let task_log = log.clone();
        let protocols = module_protocols(
            &log,
            move |event| event.register(AskTask(1, task_log.clone())),
            |_| id("rmc_test:another"),
            reply_at_once,
        );
        let mut s = server(kind, &protocols, ServerData::default());
        let mut c = client(&s, kind, &protocols, |_| ());
        let text = text(&rejected("完成了别的任务", &mut s, &mut c));
        assert_eq!(*log.lock().unwrap(), ["开始 1", "回答 1"], "{kind:?}");
        for name in ["rmc_test:task_1", "rmc_test:another"] {
            assert!(text.contains(name), "{kind:?} 原因里没有 {name}：{text}");
        }
    }
}

/// 第几次 `tick` 有结果：成功还是出错。`at` 是 0 时启动就出错。
struct CountTask {
    at: u32,
    ok: bool,
    ticks: Arc<Mutex<u32>>,
}

impl ConfigurationTask for CountTask {
    fn task_type(&self) -> Identifier {
        id("rmc_test:count")
    }

    fn start(&mut self, _: &ConnectionHandle) -> Result<(), String> {
        if self.at == 0 { Err("rmc_test 启动出错".into()) } else { Ok(()) }
    }

    fn tick(&mut self, _: &ConnectionHandle) -> Result<bool, String> {
        let mut n = self.ticks.lock().unwrap();
        *n += 1;
        match *n >= self.at {
            true if self.ok => Ok(true),
            true => Err("rmc_test 推进出错".into()),
            false => Ok(false),
        }
    }
}

fn count_protocols(at: u32, ok: bool) -> (Protocols, Arc<Mutex<u32>>) {
    let ticks: Arc<Mutex<u32>> = Arc::default();
    let shared = ticks.clone();
    let tasks = move |event: &mut RegisterConfigurationTasksEvent| {
        event.register(CountTask { at, ok, ticks: shared.clone() });
    };
    (module_protocols(&Log::default(), tasks, task_id, reply_at_once), ticks)
}

/// 能力 net-protocol / 需求「配置任务」 / 场景「任务出错」
///
/// 启动时出错，和 `tick` 里出错（design.md D6）。
#[test]
fn failing_task() {
    for kind in ALL {
        for at in [0, 3] {
            let (protocols, ticks) = count_protocols(at, false);
            let mut s = server(kind, &protocols, ServerData::default());
            let mut c = client(&s, kind, &protocols, |_| ());
            let reason = rejected("任务出错", &mut s, &mut c);
            assert_eq!(reason.key(), Some("multiplayer.disconnect.configuration_error"), "{kind:?} at={at}");
            assert_eq!(*ticks.lock().unwrap(), at, "{kind:?} 出错以后不该再推进");
        }
    }
}

/// 能力 net-protocol / 需求「配置任务」：`tick` 返回真也算做完（没有单独的场景）
#[test]
fn task_finished_by_tick() {
    for kind in ALL {
        let (protocols, ticks) = count_protocols(5, true);
        let mut s = server(kind, &protocols, ServerData::default());
        let mut c = client(&s, kind, &protocols, |_| ());
        join(&mut s, &mut c);
        assert_eq!(*ticks.lock().unwrap(), 5, "{kind:?} 做完以后不该再推进");
    }
}

/// 能力 net-protocol / 需求「配置任务」 / 场景「等出生点」
#[test]
fn waits_for_the_spawn_point() {
    let protocols = plain_protocols();
    for kind in ALL {
        let mut s = lively_server(kind, &protocols, ServerData::default());
        s.hooks.spawn_ready = false;
        let mut c = client(&s, kind, &protocols, |_| ());
        wait_until("客户端到配置阶段", || {
            s.step();
            c.step();
            c.inner.protocol() == Some(ConnectionProtocol::Configuration)
        });
        for _ in 0..100 {
            s.step();
            c.step();
        }
        assert!(!c.joined() && s.joined() == 0, "{kind:?} 出生点没好，不该进游戏");
        assert!(c.disconnected().is_none(), "{kind:?} 断开了：{:?}", c.disconnected());
        assert_eq!(c.inner.protocol(), Some(ConnectionProtocol::Configuration), "{kind:?}");
        s.hooks.spawn_ready = true;
        join(&mut s, &mut c);
    }
}

/// 能力 net-protocol / 需求「配置任务」 / 场景「等出生点」
///
/// 等的时候保活照常：手写的客户端能一直收到保活、回应后不断。
#[test]
fn keep_alive_while_waiting_for_the_spawn_point() {
    let protocols = plain_protocols();
    for kind in NETWORK {
        let mut s = lively_server(kind, &protocols, ServerData::default());
        s.hooks.spawn_ready = false;
        let mut raw = Raw::connect(&s, kind, &protocols);
        // 没有别的任务要做：核对完数据包、发完标签就到等出生点了。
        raw.wait(&mut s, "核对数据包", |r, _| r.has::<SelectKnownPacks>());
        let kept = raw.all::<KeepAlive>().len();
        raw.wait(&mut s, "几次保活", |r, _| r.all::<KeepAlive>().len() >= kept + 2);
        raw.assert_waiting(&mut s, "等出生点");
        assert!(!raw.has::<FinishConfiguration>(), "{kind:?} 出生点没好，不该结束配置");

        s.hooks.spawn_ready = true;
        raw.wait(&mut s, "进入游戏", |_, s| s.joined() == 1);
        assert_eq!(raw.all::<FinishConfiguration>().len(), 1, "{kind:?}");
    }
}
