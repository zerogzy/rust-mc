//! 协议层的性能数字（design.md D11）。用法见 `USAGE`。

use std::collections::BTreeMap;
use std::hint::black_box;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use net::{
    Address, Bytes, ClientConfig, Identity, Limits, Listener, Net, NetConfig, QuicBind, Scheme,
    ServerAuth, ServerConfig, Target, WsBind,
};
use protocol::codec::byte_buf_codecs::*;
use protocol::codec::{StreamCodec, of};
use protocol::packets::*;
use protocol::*;
use world::id::Identifier;

const USAGE: &str = "用法：protocol_bench <命令> [--选项 值]...
  codec     常见包的编码、解码速度
              --millis 每格测多久（200）
  packets   游戏阶段每种包的例子（game::samples）的大小和编码、解码速度
              --millis 每格测多久（20）
  registry  注册表同步：每种包多少字节，编码、解码、压缩后各多少
              --rounds 次数（20）
  join      从连上到两端都进游戏的时间，内存、QUIC、WebSocket，有没有注册表各一份
              --rounds 次数（30） --tick 服务端每刻毫秒（50） --frame 客户端每帧毫秒（16）";

type Res<T> = Result<T, String>;

struct Args(Vec<(String, u64)>);

impl Args {
    fn parse(known: &[&str], mut it: impl Iterator<Item = String>) -> Res<Args> {
        let mut v = Vec::new();
        while let Some(k) = it.next() {
            let name = k.strip_prefix("--").filter(|n| known.contains(n)).ok_or(format!("不认识的参数 {k}"))?;
            let value = it.next().ok_or(format!("{k} 后面要有值"))?;
            let value = value.parse().ok().filter(|v| *v > 0).ok_or(format!("{k} 的值不对：{value}"))?;
            v.push((name.to_owned(), value));
        }
        Ok(Args(v))
    }

    fn get(&self, name: &str, default: u64) -> u64 {
        self.0.iter().rev().find(|(k, _)| k == name).map_or(default, |(_, v)| *v)
    }
}

fn main() -> ExitCode {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_default();
    let r = match cmd.as_str() {
        "codec" => Args::parse(&["millis"], it).map(|a| codec(&a)),
        "packets" => Args::parse(&["millis"], it).map(|a| packets(&a)),
        "registry" => Args::parse(&["rounds"], it).map(|a| registry(&a)),
        "join" => Args::parse(&["rounds", "tick", "frame"], it).map(|a| join(&a)),
        "" => Err("没有给命令".into()),
        c => Err(format!("不认识的命令 {c}")),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).expect("名字合法")
}

/// 编码后总要交给传输层，所以量的是编成一个新的 `Vec`。
fn measure(limit: Duration, mut f: impl FnMut()) -> f64 {
    let start = Instant::now();
    let mut n = 0u64;
    while start.elapsed() < limit {
        for _ in 0..16 {
            f();
        }
        n += 16;
    }
    start.elapsed().as_nanos() as f64 / n as f64
}

struct BlockUpdate {
    pos: [i32; 3],
    state: i32,
}

struct MoveEntity {
    entity: i32,
    delta: [i16; 3],
    rotation: [u8; 2],
    on_ground: bool,
}

/// 一整箱物品：每格物品编号和个数。
struct ContainerContent(Vec<(i32, i32)>);

struct Chunk {
    pos: [i32; 2],
    data: Vec<u8>,
}

struct ModMessage(String, i32);

impl CustomPacketPayload for ModMessage {
    const ID: &'static str = "rmc_bench:message";
}

fn protocols() -> Protocols {
    let payloads = NetworkRegistry::setup_client(
        |e| {
            let codec = of(
                |o, m: &ModMessage| {
                    STRING_UTF8.encode(o, &m.0)?;
                    VAR_INT.encode(o, &m.1)
                },
                |i| Ok(ModMessage(STRING_UTF8.decode(i)?, VAR_INT.decode(i)?)),
            );
            e.registrar("rmc_bench", "1").play_to_client(codec);
        },
        |c| {
            c.register::<ModMessage>(|_, _| {});
        },
    )
    .expect("登记");
    let block = of(
        |o, b: &BlockUpdate| {
            BLOCK_POS.encode(o, &b.pos)?;
            VAR_INT.encode(o, &b.state)
        },
        |i| Ok(BlockUpdate { pos: BLOCK_POS.decode(i)?, state: VAR_INT.decode(i)? }),
    );
    let movement = of(
        |o, m: &MoveEntity| {
            VAR_INT.encode(o, &m.entity)?;
            m.delta.iter().try_for_each(|d| SHORT.encode(o, d))?;
            m.rotation.iter().try_for_each(|r| BYTE.encode(o, r))?;
            BOOL.encode(o, &m.on_ground)
        },
        |i| {
            Ok(MoveEntity {
                entity: VAR_INT.decode(i)?,
                delta: [SHORT.decode(i)?, SHORT.decode(i)?, SHORT.decode(i)?],
                rotation: [BYTE.decode(i)?, BYTE.decode(i)?],
                on_ground: BOOL.decode(i)?,
            })
        },
    );
    let slot = of(
        |o, s: &(i32, i32)| {
            VAR_INT.encode(o, &s.0)?;
            VAR_INT.encode(o, &s.1)
        },
        |i| Ok((VAR_INT.decode(i)?, VAR_INT.decode(i)?)),
    );
    let container = list(slot).map(ContainerContent, |c| c.0.clone());
    let chunk = of(
        |o, c: &Chunk| {
            CHUNK_POS.encode(o, &c.pos)?;
            o.write_byte_array(&c.data)
        },
        |i| Ok(Chunk { pos: CHUNK_POS.decode(i)?, data: i.read_byte_array()?.to_vec() }),
    );
    let on = PacketSpec::on;
    Protocols::new(
        payloads,
        |b| {
            b.add_packet("rmc_bench:block_update", block, on(PacketChannel::Chunk))
                .add_packet("rmc_bench:move_entity", movement, on(PacketChannel::Unreliable))
                .add_packet("rmc_bench:container", container, on(PacketChannel::PlayerAction))
                .add_packet_sized("rmc_bench:chunk", chunk, on(PacketChannel::Chunk).compress(), |c| c.data.len())
        },
        |b| b,
    )
    .expect("包表")
}

fn codec(a: &Args) {
    let limit = Duration::from_millis(a.get("millis", 200));
    let play = protocols().get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let slots = (0..54).map(|i| (i * 37 % 1500, i % 64 + 1)).collect();
    let packets: Vec<(&str, AnyPacket)> = vec![
        ("保活", Arc::new(KeepAlive(1_234_567))),
        ("方块改动", Arc::new(BlockUpdate { pos: [1234, 70, -5678], state: 9000 })),
        ("实体移动", Arc::new(MoveEntity { entity: 4321, delta: [100, -20, 7], rotation: [3, 200], on_ground: true })),
        ("容器 54 格", Arc::new(ContainerContent(slots))),
        ("区块 50 KB", Arc::new(Chunk { pos: [10, -20], data: vec![7; 50_000] })),
    ];
    println!("| 包 | 字节 | 编码 ns | 解码 ns |\n|---|---|---|---|");
    for (name, p) in packets {
        let bytes = play.encode(&*p).expect("编码");
        let encode = measure(limit, || drop(black_box(play.encode(&*p))));
        let decode = measure(limit, || drop(black_box(play.decode(&bytes))));
        println!("| {name} | {} | {encode:.0} | {decode:.0} |", bytes.len());
    }
}

/// 游戏阶段的包：每种取第一个例子。
fn packets(a: &Args) {
    let limit = Duration::from_millis(a.get("millis", 20));
    let all = Protocols::game(Arc::default()).expect("包表");
    let mut seen = std::collections::HashSet::new();
    println!("| 方向 | 包 | 字节 | 编码 ns | 解码 ns |\n|---|---|---|---|---|");
    for sample in protocol::game::samples() {
        let info = all.get(ConnectionProtocol::Play, sample.flow).bind(None);
        let bytes = info.encode(&*sample.packet).expect("编码");
        // 包号是开头的 VarInt。
        let number = protocol::buf::ByteReader::new(&bytes).read_var_int().expect("包号") as usize;
        if !seen.insert((sample.flow, number)) {
            continue;
        }
        let name = info.list_packets().find(|(n, ..)| *n == number).map(|(_, ty, _)| ty.id).unwrap_or("?");
        let encode = measure(limit, || drop(black_box(info.encode(&*sample.packet))));
        let decode = measure(limit, || drop(black_box(info.decode(&bytes))));
        println!("| {} | {} | {} | {encode:.0} | {decode:.0} |", sample.flow.id(), name.trim_start_matches("minecraft:"), bytes.len());
    }
}

/// 官方 26.3 jar 里各个同步注册表的条目数和每条 json（去掉空白）的平均字节数，次序同 `SYNCHRONIZED_REGISTRIES`。
const DATA: [(usize, usize); 32] = [
    (67, 2544), (7, 190), (18, 102), (11, 117), (9, 420), (7, 709), (3, 204), (3, 493), (3, 141), (11, 154), (2, 936),
    (2, 185), (3, 209), (2, 439), (3, 220), (2, 151), (51, 192), (12, 1098), (4, 1270), (51, 91), (43, 91), (43, 719),
    (22, 152), (8, 149), (1, 44), (1, 175), (3, 253), (2, 2), (4, 1529), (23, 46), (3, 11080), (8, 295),
];
/// 引擎原有的生物种数（`sim` 的 `Kind`，这里不依赖它）。
const ENTITIES: usize = 23;

/// 和引擎现在一样大的注册表：方块、物品和它们的标签是真的，实体名字是编的，数据驱动的按 `DATA` 造。
fn registries() -> RegistryAccess {
    let reg = world::blocks::reg();
    let (block, item) = (id("block"), id("item"));
    let mut b = RegistryAccess::builder()
        .built_in(block, RegistrySnapshot::in_order(reg.blocks.iter().map(|b| b.ident)))
        .built_in(item, RegistrySnapshot::in_order(reg.items.iter().map(|i| i.ident)))
        .built_in(
            id("entity_type"),
            RegistrySnapshot::in_order((0..ENTITIES).map(|i| id(&format!("some_entity_{i}")))),
        );
    let mut tags: BTreeMap<Identifier, Vec<u32>> = BTreeMap::new();
    for (i, b) in reg.blocks.iter().enumerate() {
        for t in reg.tag_names(b.base) {
            tags.entry(id(t)).or_default().push(i as u32);
        }
    }
    for (t, ids) in tags {
        b = b.tag(block, t, ids);
    }
    for ((name, _), (count, size)) in SYNCHRONIZED_REGISTRIES.iter().zip(DATA) {
        let entry = |i: usize| RegistryEntry {
            id: id(&format!("some_{}_{i}", name.replace('/', "_"))),
            data: json_like(i, size),
            known_pack: None,
        };
        b = b.dynamic(id(name), (0..count).map(entry).collect());
    }
    b.build().expect("注册表")
}

/// 长得像 json 的字节，压缩率和真的差不多。
fn json_like(seed: usize, size: usize) -> Bytes {
    let mut s = String::from("{");
    let mut n = seed;
    while s.len() < size {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
        s += &format!("\"field_{}\":\"minecraft:value_{}\",\"weight\":{},", n % 23, n % 211, n % 1000);
    }
    s.truncate(size);
    Bytes::from(s)
}

fn registry(a: &Args) {
    let rounds = a.get("rounds", 20) as u32;
    let data = registries();
    let table = protocols().get(ConnectionProtocol::Configuration, PacketFlow::Clientbound).bind(None);
    let of_kind = |dynamic: bool| data.iter().filter(move |r| r.is_dynamic() == dynamic);
    let built_in: Vec<AnyPacket> = of_kind(false)
        .map(|r| {
            let ids = (0..r.len() as u32).map(|i| (i, r.by_id(i).expect("编号连续"))).collect();
            let snapshot = Arc::new(RegistrySnapshot { ids, aliases: vec![] });
            Arc::new(FrozenRegistry { registry: r.key(), snapshot }) as AnyPacket
        })
        .collect();
    let dynamic = |with_data: bool| -> Vec<AnyPacket> {
        of_kind(true)
            .map(|r| {
                let entries = r.entries().iter().map(|e| (e.id, with_data.then(|| e.data.clone()))).collect();
                Arc::new(RegistryData { registry: r.key(), entries }) as AnyPacket
            })
            .collect()
    };
    let tagged = data.iter().filter(|r| !r.tags().is_empty());
    let tags: Vec<AnyPacket> =
        vec![Arc::new(UpdateTags(tagged.map(|r| (r.key(), Arc::new(r.tags().clone()))).collect()))];
    let count = |key: &str| data.registry(id(key)).map_or(0, |r| r.len());
    println!("方块 {}，物品 {}，实体 {ENTITIES}，方块标签 {}", count("block"), count("item"), data.registry(id("block")).map_or(0, |r| r.tags().len()));
    println!("| 内容 | 包数 | 字节 | 编码 ms | 解码 ms |\n|---|---|---|---|---|");
    for (name, packets) in [
        ("内置注册表编号", built_in),
        ("数据驱动注册表，全发", dynamic(true)),
        ("数据驱动注册表，只发名字", dynamic(false)),
        ("标签", tags),
    ] {
        let encode = || packets.iter().map(|p| table.encode(&**p).expect("编码")).collect::<Vec<_>>();
        let bytes = encode();
        let time = |f: &dyn Fn()| {
            let start = Instant::now();
            (0..rounds).for_each(|_| f());
            start.elapsed().as_secs_f64() * 1000.0 / rounds as f64
        };
        let e = time(&|| drop(black_box(encode())));
        let d = time(&|| bytes.iter().for_each(|b| drop(black_box(table.decode(b).expect("解码")))));
        println!("| {name} | {} | {} | {e:.2} | {d:.2} |", packets.len(), bytes.iter().map(Vec::len).sum::<usize>());
    }
}

struct Hooks(Arc<ServerData>);

impl ServerHooks for Hooks {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        self.0.clone()
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Memory,
    Quic,
    WebSocket,
}

fn join(a: &Args) {
    let rounds = a.get("rounds", 30);
    let (tick, frame) = (Duration::from_millis(a.get("tick", 50)), Duration::from_millis(a.get("frame", 16)));
    let net = Net::new(NetConfig::default()).expect("网络线程");
    let any = "127.0.0.1:0".parse().expect("地址");
    let mut c = ServerConfig::new("bench");
    c.quic = Some(QuicBind { addr: any, identity: Identity::self_signed(&["localhost"]).expect("证书") });
    c.ws = Some(WsBind::new(any));
    let listener = net.listen(c).expect("监听");
    let full = registries();
    let mut server = ServerConnectionListener::new(listener, protocols(), ServerOptions::default());

    println!("每格 {rounds} 次的中位数（毫秒）。“连续”是两端不停地推进，“按刻”是服务端 {tick:?}、客户端 {frame:?} 推进一次。");
    println!("| 传输 | 注册表 | 连续 | 按刻 | 收到的字节 |\n|---|---|---|---|---|");
    for kind in [Kind::Memory, Kind::Quic, Kind::WebSocket] {
        for (name, registries) in [("空", RegistryAccess::default()), ("和引擎一样大", full.clone())] {
            let registries = Arc::new(registries);
            let mut hooks = Hooks(Arc::new(ServerData { registries: registries.clone(), ..Default::default() }));
            let mut bytes = 0;
            let mut median = |tick, frame| {
                let mut v: Vec<f64> = (0..rounds)
                    .map(|_| {
                        let (time, received) = join_once(&net, &mut server, &mut hooks, kind, &registries, tick, frame);
                        bytes = received;
                        time.as_secs_f64() * 1000.0
                    })
                    .collect();
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            let fast = median(Duration::ZERO, Duration::ZERO);
            let real = median(tick, frame);
            println!("| {kind:?} | {name} | {fast:.2} | {real:.0} | {bytes} |");
        }
    }
}

/// 传输连上之后开始计时，到两端都报告进了游戏。
fn join_once(
    net: &Net,
    server: &mut ServerConnectionListener,
    hooks: &mut Hooks,
    kind: Kind,
    registries: &Arc<RegistryAccess>,
    tick: Duration,
    frame: Duration,
) -> (Duration, u64) {
    let connection = connect(net, server.listener(), kind);
    let start = Instant::now();
    let mut options = ClientOptions::new("Bench");
    options.registries = registries.clone();
    let mut client = ClientConnection::new(connection, protocols(), options);
    let (mut next_tick, mut next_frame) = (start, start);
    let (mut on_server, mut on_client) = (false, false);
    while !(on_server && on_client) {
        let now = Instant::now();
        assert!(now - start < Duration::from_secs(20), "一直没有进游戏：{:?}", client.closed());
        if now >= next_tick {
            next_tick += tick;
            server.tick(hooks);
            server.process(&mut on_server, |joined, e| *joined |= matches!(e, ServerEvent::PlayerJoined { .. }));
        }
        if now >= next_frame {
            next_frame += frame;
            client.tick(&mut ());
            client.process(&mut on_client, |joined, e| *joined |= matches!(e, ClientEvent::Joined { .. }));
        }
        if tick.is_zero() {
            std::thread::yield_now();
        } else {
            std::thread::sleep(next_tick.min(next_frame).saturating_duration_since(Instant::now()));
        }
    }
    let time = start.elapsed();
    let received = client.handle().transport().stats().bytes_received;
    client.disconnect(Component::literal("bench"));
    while server.connection_count() > 0 {
        server.tick(hooks);
        std::thread::sleep(Duration::from_millis(1));
    }
    server.process(&mut (), |_, _| {});
    (time, received)
}

fn connect(net: &Net, l: &Listener, kind: Kind) -> Box<dyn net::Connection> {
    let mut c = ClientConfig::new("bench");
    c.limits = Limits::default();
    let (scheme, port, path) = match kind {
        Kind::Memory => return l.connect_local(c).expect("内存通道"),
        Kind::Quic => (Scheme::Quic, l.quic_addr().expect("地址").port(), ""),
        Kind::WebSocket => (Scheme::Ws, l.ws_addr().expect("地址").port(), "/"),
    };
    let address = Address { scheme, host: "127.0.0.1".into(), port, path: path.into() };
    let mut pending = net.connect(vec![Target { address, auth: ServerAuth::Insecure }], c);
    pending.wait_timeout(Duration::from_secs(20)).expect("连接有结果").expect("连得上")
}
