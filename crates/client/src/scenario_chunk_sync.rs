//! 场景测试：区块和方块改动发给网络上的玩家（openspec 变更 chunk-sync，`specs/chunk-sync/spec.md`，一个场景一个测试，
//! 另有几条没有单独写成场景的要求）。
//!
//! 服务端是真的 [`Server`] 加数据那一半，客户端经回环地址上的 QUIC 或 WebSocket 连进来，副本只由 `replica::deliver` 更新。
//! 地形是测试自己的 [`Varied`]：每一列的方块、气候都不一样，地底埋着还没放的矿，还记下谁来问过气候、放过矿。
//!
//! 名字以 `jar_` 开头的要读本机的官方 26.3 jar（能改群系的生成器只有原版那个），找不到就失败；其余不读本机文件。

use crate::replica::{Replica, deliver};
use ::game::Game;
use glam::DVec3;
use net::{Address, ClientConfig, Identity, Net, NetConfig, QuicBind, Scheme, ServerAuth, ServerConfig, Target, WsBind};
use protocol::game::block::ClientboundBlockUpdate;
use protocol::game::chunk::{ChunkBody, ClientboundChunkBatchStart, ClientboundLevelChunk, ClientboundLevelChunkWithLight, ClientboundLevelNames};
use protocol::game::misc::{ClientboundDebugSample, ClientboundProjectilePower, RemoteDebugSampleType};
use protocol::{ClientConnection, ClientOptions, ConnectionHandle, HANDSHAKE_VERSION, Protocols, ServerOptions};
use server::{EmbeddedHooks, Server};
use sim::player::GameMode;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};
use world::chunks::{Change, ChunkStore, Columns};
use world::climate::Climate;
use world::generator::{ChunkGenerator, DimensionType, LevelStem};
use world::lights::Lights;
use world::mesh::BUCKETS;
use world::mesher::{Event, Mesher};
use world::section::Section;
use world::stream::Streamer;
use world::terrain_gen::{Ground, Terrain, buried, water};
use world::wire::{BlockName, Names, Outgoing, View, encode, settle};
use world::{AIR, BEDROCK, BlockId, Column, GRASS, Identifier, LevelHeight, SAND, STONE, SectionBlocks, reg};

pub(crate) type Col = (i32, i32);

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
pub(crate) const WAIT: Duration = Duration::from_secs(60);
/// 真实服务器的一刻。
const TICK: Duration = Duration::from_millis(50);
/// 这么久没有新网格、新光照，才算在途的都收完了。
pub(crate) const QUIET: Duration = Duration::from_millis(300);
pub(crate) const STILL: (f64, f64) = (0.0, 0.0);

static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());
static IDENTITY: LazyLock<Identity> = LazyLock::new(|| Identity::self_signed(&["localhost"]).unwrap());
pub(crate) static POOLS: LazyLock<Arc<jobs::Pools>> = LazyLock::new(|| Arc::new(jobs::build_pools(&jobs::topology())));

pub(crate) fn nap() {
    std::thread::sleep(Duration::from_millis(2));
}

pub(crate) fn id(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 固定种子的随机数（SplitMix64）。
pub(crate) struct Random(pub(crate) u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    /// 0 到 `n` - 1。
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ---------------- 地形 ----------------

const MIN_Y: i32 = -32;
const ROWS: i32 = 128;

/// 每一列都不一样的地形：最低两段是埋着的石头（挖到附近或者发出去以前才放矿），上面高低不平，低处有水，零星有火把。
struct Varied {
    /// 哪些线程来问过气候、放过矿：编一列两样都要做。
    threads: Arc<Mutex<Vec<ThreadId>>>,
    /// 写锁拿着的时候问气候的都等着：编码就停在半路。
    gate: Arc<RwLock<()>>,
}

fn hash(v: [i32; 4]) -> u64 {
    v.iter().fold(7, |h, &v| Random(h ^ v as u32 as u64).next())
}

pub(crate) fn surface(x: i32, z: i32) -> i32 {
    20 + (hash([x >> 2, z >> 2, 0, 0]) % 9) as i32
}

impl ChunkGenerator for Varied {
    fn column(&self, cx: i32, cz: i32, _open: u128) -> Option<Arc<Column>> {
        // 全世界共用的那两份实心地底（最低一段的底层是基岩），超平坦的头两段就是
        static SOLID: LazyLock<[SectionBlocks; 2]> = LazyLock::new(|| {
            let flat = Terrain::flat().column(0, 0, 0).unwrap();
            [0, 1].map(|i| {
                assert!(buried(&flat.sections[i]), "前提：超平坦的头两段是埋着的");
                flat.sections[i].clone().unwrap()
            })
        });
        let mut c = Column::with_height(LevelHeight::new(MIN_Y, ROWS).unwrap());
        (c.sections[0], c.sections[1]) = (Some(SOLID[0].clone()), Some(SOLID[1].clone()));
        c.tops = Some([20; 9]);
        for i in 0..256 {
            let (lx, lz) = (i & 15, i >> 4);
            let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
            let (top, h) = (surface(x, z), hash([x, z, 1, 0]));
            (0..top).for_each(|y| c.set(lx, y, lz, STONE));
            c.set(lx, top, lz, if h % 3 == 0 { SAND } else { GRASS });
            (top + 1..=22).for_each(|y| c.set(lx, y, lz, water()));
            if h.is_multiple_of(97) {
                c.set(lx, 30, lz, id("torch"));
            }
        }
        Some(Arc::new(c))
    }

    fn grounds(&self, _: i32, _: i32, _: i32, _: usize) -> Option<Vec<Ground>> {
        None
    }

    fn climate(&self, cx: i32, cz: i32) -> Climate {
        drop(self.gate.read().unwrap());
        self.threads.lock().unwrap().push(std::thread::current().id());
        Climate { temp: 0.3 + cx.rem_euclid(50) as f32 * 0.01, rain: (cx + cz) & 1 == 0, lapse: 0.05 / 40.0, from: 60 + cz }
    }

    fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        self.threads.lock().unwrap().push(std::thread::current().id());
        let mut done = 0;
        for s in (0..col.height.sections()).filter(|s| which >> s & 1 != 0) {
            if buried(&col.sections[s]) {
                let gold = id("gold_block");
                // 世界最低一层的底面从外面看得见：和真的生成器一样恒是基岩，不放矿
                let of = |k: usize| match k {
                    0..256 if s == 0 => BEDROCK,
                    _ if hash([cx, cz, s as i32, k as i32]).is_multiple_of(60) => gold,
                    _ => STONE,
                };
                col.sections[s] = Some(Arc::new(Section::from_fn(of)));
                done |= 1 << s;
            }
        }
        done
    }
}

pub(crate) fn varied(threads: Arc<Mutex<Vec<ThreadId>>>, gate: Arc<RwLock<()>>) -> Terrain {
    let name = Identifier::of("rmc_test", "varied").unwrap();
    let dimension = DimensionType::new(name, MIN_Y, ROWS).unwrap();
    Terrain::new(name, LevelStem { dimension, generator: name, settings: Default::default() }, Box::new(Varied { threads, gate }))
}

// ---------------- 两端 ----------------

pub(crate) struct Client {
    name: String,
    pub(crate) connection: ClientConnection,
    pub(crate) replica: Replica,
    /// 副本出过的变化，按先后。
    pub(crate) log: Vec<Change>,
    /// 照 `log` 的 `Load`、`Unload` 推出来手里有哪些列：网格和光照只看得到这个。
    held: BTreeSet<Col>,
}

impl Client {
    /// 收已经到了的包。
    fn pump(&mut self) {
        deliver(&mut self.connection, &mut self.replica);
        for change in std::mem::take(&mut self.replica.chunk.out) {
            match &change {
                Change::Load(c, _) => _ = self.held.insert(*c),
                Change::Unload(c) => assert!(self.held.remove(c), "{}：没有 {c:?} 却说它卸了", self.name),
                Change::Blocks { .. } => {}
            }
            self.log.push(change);
        }
    }

    fn healthy(&self) {
        assert!(self.replica.chunk.fault.is_none(), "{}：{:?}", self.name, self.replica.chunk.fault);
        assert!(self.connection.closed().is_none(), "{} 断开了：{}", self.name, self.connection.closed().unwrap());
    }

    fn has(&self, c: Col) -> bool {
        self.replica.chunk.column(c.0, c.1).is_some()
    }

    fn block(&self, [x, y, z]: [i32; 3]) -> Option<BlockId> {
        Some(self.replica.chunk.column(x >> 4, z >> 4)?.get((x & 15) as usize, y, (z & 15) as usize))
    }

    /// 收到过的整列，按先后。
    fn loads(&self) -> Vec<Col> {
        self.log.iter().filter_map(|c| if let Change::Load(c, _) = c { Some(*c) } else { None }).collect()
    }

    /// 收到过几个栅栏（[`Stage::finish`]）。
    fn fences(&self) -> u32 {
        self.replica.unknown.iter().filter(|(n, _)| ["debug_sample", "level_chunk_with_light", "projectile_power"].iter().any(|f| n.contains(f))).map(|(_, n)| n).sum()
    }
}

pub(crate) struct Stage {
    pub(crate) server: Server,
    pub(crate) game: Game,
    pub(crate) store: ChunkStore,
    /// 数据那一半加载范围的中心。
    pub(crate) center: Col,
    /// 谁在哪一列、看多远；不在里面的不发给他。
    pub(crate) views: BTreeMap<String, View>,
    pub(crate) clients: Vec<Client>,
    gate: Arc<RwLock<()>>,
    threads:Arc<Mutex<Vec<ThreadId>>>,
}

impl Stage {
    /// `loaded` = 数据那一半的视距，要大过所有玩家的视野。
    pub(crate) fn new(loaded: i32) -> Self {
        let threads: Arc<Mutex<Vec<ThreadId>>> = Arc::default();
        let gate: Arc<RwLock<()>> = Arc::default();
        Self { gate: gate.clone(), ..Self::with(Arc::new(varied(threads.clone(), gate)), loaded, threads) }
    }

    pub(crate) fn with(terrain: Arc<Terrain>, loaded: i32, threads: Arc<Mutex<Vec<ThreadId>>>) -> Self {
        let any = "127.0.0.1:0".parse().unwrap();
        let mut c = ServerConfig::new(HANDSHAKE_VERSION);
        c.quic = Some(QuicBind { addr: any, identity: IDENTITY.clone() });
        c.ws = Some(WsBind::new(any));
        Self {
            server: Server::new(NET.listen(c).unwrap(), ServerOptions::default()).unwrap_or_else(|e| panic!("{e}")),
            game: Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative),
            store: ChunkStore::new(terrain, loaded, POOLS.clone()),
            center: (0, 0),
            views: BTreeMap::new(),
            clients: Vec::new(),
            gate: Arc::default(),
            threads,
        }
    }

    /// 把一片列加载好（还没有人进来时用）。
    pub(crate) fn load(&mut self, cols: impl IntoIterator<Item = Col>) {
        let cols: Vec<Col> = cols.into_iter().collect();
        let start = Instant::now();
        while !cols.iter().all(|c| self.store.column(c.0, c.1).is_some()) {
            assert!(start.elapsed() < WAIT, "等不到世界加载好");
            self.tick();
            nap();
        }
    }

    /// 连一个客户端，到服务端认了这个玩家为止。这时还没给他发过区块。
    pub(crate) fn join(&mut self, name: &str, scheme: Scheme) -> usize {
        let l = self.server.listener().listener();
        let (port, path) = match scheme {
            Scheme::Quic => (l.quic_addr().unwrap().port(), ""),
            _ => (l.ws_addr().unwrap().port(), "/"),
        };
        let mut c = ClientConfig::new(HANDSHAKE_VERSION);
        (c.quic_timeout, c.ws_timeout) = (WAIT, WAIT);
        let target = Target { address: Address { scheme, host: "127.0.0.1".into(), port, path: path.into() }, auth: ServerAuth::Insecure };
        let connection = NET.connect(vec![target], c).wait_timeout(WAIT).expect("连接一直没有结果").unwrap_or_else(|e| panic!("连不上：{e}"));
        let connection = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), ClientOptions::new(name));
        assert!(!connection.handle().is_memory_connection(), "前提：走的是真的网络");
        self.clients.push(Client { name: name.into(), connection, replica: Replica::default(), log: Vec::new(), held: BTreeSet::new() });
        let start = Instant::now();
        while !self.server.players.iter().any(|p| p.profile.name == name) {
            assert!(start.elapsed() < WAIT, "{name} 一直没进游戏");
            self.receive();
            self.clients.iter().for_each(Client::healthy);
            nap();
        }
        self.clients.len() - 1
    }

    /// 两端收包，不走刻，也不发区块。
    fn receive(&mut self) {
        self.server.receive(&mut self.game, &mut EmbeddedHooks);
        self.clients.iter_mut().for_each(Client::pump);
    }

    /// 服务端走一刻，照 `Server::send_chunks` 说的次序；然后客户端收已经到了的。
    pub(crate) fn tick(&mut self) {
        self.store.update(self.center, STILL);
        self.server.receive(&mut self.game, &mut EmbeddedHooks);
        self.server.send(&mut self.game);
        let views = &self.views;
        self.server.send_chunks(&mut self.store, |p| views.get(&p.profile.name).copied());
        self.server.send_block_entities(&self.game.lv, &self.store);
        self.clients.iter_mut().for_each(Client::pump);
    }

    /// 走刻到没有列要发，再等到已经发出去的包客户端都收完了。
    pub(crate) fn finish(&mut self) {
        let start = Instant::now();
        loop {
            self.tick();
            self.clients.iter().for_each(Client::healthy);
            let left: usize = self.server.players.iter().map(|p| p.seen.chunk.pending()).sum();
            if left == 0 {
                break;
            }
            assert!(start.elapsed() < WAIT, "一直发不完，还有 {left} 列");
            nap();
        }
        self.fence();
    }

    /// 等到已经发出去的包客户端都收完了。
    pub(crate) fn fence(&mut self) {
        let start = Instant::now();
        // 栅栏：整列、方块改动、实体走三条通道，各发一个副本不认的包。同一条通道按次序到，数到它就是前面的都收完了
        let before: Vec<u32> = self.clients.iter().map(Client::fences).collect();
        for p in &self.server.players {
            p.connection.send(ClientboundDebugSample { sample: Vec::new(), debug_sample_type: RemoteDebugSampleType::TickTime }).unwrap();
            p.connection.send(ClientboundLevelChunkWithLight { x: 0, z: 0, chunk_data: Default::default(), light_data: Default::default() }).unwrap();
            p.connection.send(ClientboundProjectilePower { id: 0, acceleration_power: 0.0 }).unwrap();
        }
        while !self.clients.iter().zip(&before).all(|(c, b)| c.fences() == b + 3) {
            assert!(start.elapsed() < WAIT, "发出去的包一直没收完");
            self.receive();
            self.clients.iter().for_each(Client::healthy);
            nap();
        }
    }

    /// 服务端认为第 `i` 个客户端有没有这一列。
    fn sent(&self, i: usize, c: Col) -> bool {
        let name = &self.clients[i].name;
        self.server.players.iter().find(|p| p.profile.name == *name).expect("玩家不在了").seen.chunk.sender.sent(c)
    }

    /// 副本里恰好是视野里的列，每一格、群系、气候都和服务端相同。
    pub(crate) fn same(&self, i: usize) {
        let c = &self.clients[i];
        c.healthy();
        let view = self.views[&c.name];
        let want: BTreeSet<Col> = view.columns().collect();
        let got: BTreeSet<Col> = c.replica.chunk.columns().collect();
        assert_eq!(got, want, "{} 手里的列", c.name);
        assert_eq!(c.held, want, "{} 的副本说过有的列", c.name);
        let r = view.radius + 3;
        for at in (-r..=r).flat_map(|x| (-r..=r).map(move |z| (view.center.0 + x, view.center.1 + z))) {
            assert_eq!(self.sent(i, at), want.contains(&at), "服务端认为 {} 有没有 {at:?}", c.name);
        }
        let terrain = self.store.terrain();
        for at in want {
            let real = settle(terrain, at, &self.store.column(at.0, at.1).expect("服务端没有这一列"));
            let mine = c.replica.chunk.column(at.0, at.1).unwrap();
            assert_eq!(mine.height, real.height, "{} 的 {at:?}：高度", c.name);
            for (y, k) in real.height.ys().flat_map(|y| (0..256).map(move |k| (y, k))) {
                let (x, z) = (k & 15, k >> 4);
                assert_eq!(mine.get(x, y, z), real.get(x, y, z), "{} 的 {at:?}：({x}, {y}, {z})", c.name);
            }
            assert_eq!(c.replica.chunk.climate(at.0, at.1), Some(terrain.climate(at.0, at.1)), "{} 的 {at:?}：气候", c.name);
            assert!(mine.biomes.as_ref().map(|b| b.cells()) == real.biomes.as_ref().map(|b| b.cells()), "{} 的 {at:?}：群系", c.name);
        }
    }

    fn connection(&self) -> ConnectionHandle {
        self.server.players[0].connection.clone()
    }
}

pub(crate) fn view(center: Col, radius: i32) -> View {
    View { center, radius }
}

/// 加载好的世界，视距 6 的玩家站在 (0, 0)，刚进来，还没给他发过区块。
fn standing(scheme: Scheme) -> Stage {
    let mut s = Stage::new(9);
    s.load(view((0, 0), 6).columns());
    s.views.insert("A".into(), view((0, 0), 6));
    s.join("A", scheme);
    s
}

/// 在视野里随机改一格，返回有没有真的改。`hot` 里的格子常常被改到。
pub(crate) fn scribble(s: &mut Stage, r: &mut Random, cols: &[Col], hot: &[[i32; 3]]) -> bool {
    let kinds = [AIR, STONE, SAND, id("glass"), id("torch"), id("gold_block")];
    let p = if r.below(4) == 0 {
        hot[r.below(hot.len())]
    } else {
        let c = cols[r.below(cols.len())];
        [c.0 * 16 + r.below(16) as i32, MIN_Y + r.below(ROWS as usize) as i32, c.1 * 16 + r.below(16) as i32]
    };
    let to = kinds[r.below(kinds.len())];
    s.store.set_block(p[0], p[1], p[2], to)
}

// ---------------- 网络上的玩家得到同样的世界 ----------------

// chunk-sync / 网络上的玩家得到同样的世界 / 站着不动
#[test]
fn 站着不动() {
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let mut s = standing(scheme);
        s.finish();
        s.same(0);
        // 每一列只发一次
        assert_eq!(s.clients[0].loads().len(), view((0, 0), 6).columns().count(), "{scheme:?}：收到几列");
    }
}

// chunk-sync / 网络上的玩家得到同样的世界 / 走远
#[test]
fn 走远() {
    let mut s = standing(Scheme::Quic);
    s.finish();
    s.clients[0].log.clear();
    // 边走边发：两刻一列，不等发完
    for i in 1..=24 {
        s.center = (i, i / 5);
        s.views.insert("A".into(), view(s.center, 6));
        for _ in 0..2 {
            s.tick();
            nap();
        }
    }
    s.finish();
    s.same(0);
    for c in view((0, 0), 6).columns() {
        assert!(!s.clients[0].has(c), "走远以后还留着 {c:?}");
        assert!(s.clients[0].log.iter().any(|l| matches!(l, Change::Unload(u) if *u == c)), "{c:?} 没说卸了");
    }
}

// chunk-sync / 网络上的玩家得到同样的世界 / 发的时候一直在改
#[test]
fn 发的时候一直在改() {
    let mut s = standing(Scheme::Quic);
    let cols: Vec<Col> = view((0, 0), 6).columns().collect();
    let hot: Vec<[i32; 3]> = (0..12).map(|i| [i * 9 - 50, 25 + i % 3, 40 - i * 7]).collect();
    let mut r = Random(20261226);
    let (mut changed, mut sending) = (0, 0);
    for _ in 0..200 {
        for _ in 0..20 {
            changed += scribble(&mut s, &mut r, &cols, &hot) as usize;
        }
        s.tick();
        sending += (s.server.players[0].seen.chunk.pending() > 0) as usize;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(changed > 2000, "前提：真的改了很多格，只有 {changed}");
    assert!(sending > 1, "前提：有好几刻是边发边改的");
    s.finish();
    s.same(0);
}

// chunk-sync / 网络上的玩家得到同样的世界 / 每刻都变的列也发得出去
#[test]
fn 每刻都变的列也发得出去() {
    let mut s = standing(Scheme::Quic);
    let kinds = [id("glass"), id("torch")];
    // 每刻改一格，三格轮着改，每次都和原来不一样
    let edit = |s: &mut Stage, t: i32| -> ([i32; 3], BlockId) {
        let (p, to) = ([4 + t % 3, 50, 7], kinds[(t / 3 % 2) as usize]);
        assert!(s.store.set_block(p[0], p[1], p[2], to), "前提：第 {t} 刻真的改了");
        (p, to)
    };
    let mut arrived = None;
    for t in 0..40 {
        edit(&mut s, t);
        s.tick();
        let end = Instant::now() + TICK;
        while Instant::now() < end {
            s.clients[0].pump();
            nap();
        }
        s.clients[0].healthy();
        if s.clients[0].has((0, 0)) {
            arrived = Some(t);
            break;
        }
    }
    let arrived = arrived.expect("一直在变的列 40 刻以内没有到客户端");
    for t in arrived + 1..arrived + 101 {
        let (p, to) = edit(&mut s, t);
        s.tick();
        // 不再走刻：这一刻的改动这一刻就要发出来
        let start = Instant::now();
        while s.clients[0].block(p) != Some(to) {
            assert!(start.elapsed() < WAIT, "第 {t} 刻改的 {p:?} 没有跟上");
            s.receive();
            s.clients[0].healthy();
            nap();
        }
        assert!(s.clients[0].has((0, 0)), "第 {t} 刻：这一列不在手里了");
    }
    s.finish();
    s.same(0);
}

// chunk-sync / 网络上的玩家得到同样的世界 / 两个玩家
#[test]
fn 两个玩家() {
    let (a, b) = (view((0, 0), 6), view((9, 3), 6));
    let both: BTreeSet<Col> = a.columns().chain(b.columns()).collect();
    assert!(both.len() < a.columns().count() + b.columns().count(), "前提：视野有重叠");
    assert!(both.len() > a.columns().count(), "前提：视野不是同一片");
    let mut s = Stage::new(14);
    s.center = (4, 1);
    s.load(both.iter().copied());
    s.views.insert("A".into(), a);
    s.views.insert("B".into(), b);
    s.join("A", Scheme::Quic);
    s.join("B", Scheme::Ws);
    s.finish();
    s.same(0);
    s.same(1);
    assert_eq!(s.server.chunks.encoded, both.len() as u64, "重叠的列只编码一次");
}

// chunk-sync / 网络上的玩家得到同样的世界（没有单独的场景：一刻改了很多格，之后进来的人和原来的人都要对）
#[test]
fn 一列一刻改了很多格() {
    let mut s = standing(Scheme::Quic);
    s.finish();
    // 5000 格，多过一列该重编的 512 格，也多过该补空批次的数
    let glass = id("glass");
    let list: Vec<([i32; 3], BlockId)> = (0..5000).map(|i| ([32 + (i & 15), 40 + (i >> 8), i >> 4 & 15], glass)).collect();
    assert!(s.store.set_blocks(&list));
    s.tick();
    s.views.insert("B".into(), view((0, 0), 6));
    s.join("B", Scheme::Ws);
    s.finish();
    s.same(0);
    s.same(1);
}

// chunk-sync / 网络上的玩家得到同样的世界（没有单独的场景：一列编了好几刻，中间改的不能丢）
#[test]
fn 编的时候改了() {
    let mut s = standing(Scheme::Quic);
    let gate = s.gate.clone();
    let shut = gate.write().unwrap();
    for i in 0..5 {
        s.tick();
        assert!(s.store.set_block(3, 50 + i, 3, id("glass")));
    }
    s.tick();
    assert_eq!(s.server.chunks.encoded, 0, "前提：一列都还没编好");
    drop(shut);
    s.finish();
    s.same(0);
}

// chunk-sync / 网络上的玩家得到同样的世界（没有单独的场景：走开以后改的，回来要看得到）
#[test]
fn 走开又回来() {
    let mut s = standing(Scheme::Quic);
    s.finish();
    let p = [5, 50, 5];
    assert!(s.store.set_block(p[0], p[1], p[2], id("glass")));
    s.finish();
    assert_eq!(s.clients[0].block(p), Some(id("glass")), "前提：在的时候收到了改动");
    // 数据还加载着（两处都在加载范围里），只是他看不见
    s.views.insert("A".into(), view((6, 0), 2));
    s.finish();
    assert!(!s.clients[0].has((0, 0)), "前提：撤掉了");
    assert!(s.store.set_block(p[0], p[1], p[2], id("torch")));
    s.tick();
    // 走到这一列也卸了：回来时整列是重新编的，里面已经是新的，客户端不能拿以前收到的改动盖上去
    s.center = (30, 0);
    s.views.insert("A".into(), view((30, 0), 2));
    s.finish();
    assert!(s.store.column(0, 0).is_none(), "前提：数据那一半也卸了");
    s.center = (0, 0);
    s.views.insert("A".into(), view((0, 0), 6));
    s.finish();
    s.same(0);
}

// chunk-sync / 网络上的玩家得到同样的世界（没有单独的场景：改动走另一条通道，可能比名字表先到）
#[test]
fn 改动比名字表先到() {
    let mut s = Stage::new(2);
    s.load([(0, 0)]);
    s.join("A", Scheme::Quic);
    let to = s.connection();
    to.send(ClientboundBlockUpdate { pos: [3, 50, 3], block_state: id("glass") }).unwrap();
    s.fence();
    // 整列是这条改动以前的（批次写着含前 0 条）
    to.send(level_names(&Names::local(None), MIN_Y, ROWS)).unwrap();
    send_column(&to, &s);
    s.fence();
    s.clients[0].healthy();
    assert_eq!(s.clients[0].block([3, 50, 3]), Some(id("glass")));
}

// chunk-sync / 副本能直接画（没有单独的场景：换掉手里的列时，不同的格子要说出来，光照才会重算）
#[test]
fn 换了一份列() {
    let mut s = Stage::new(2);
    s.load([(0, 0)]);
    s.join("A", Scheme::Quic);
    let to = s.connection();
    to.send(level_names(&Names::local(None), MIN_Y, ROWS)).unwrap();
    send_column(&to, &s);
    s.fence();
    s.clients[0].log.clear();
    let p = [3, 50, 3];
    assert!(s.store.set_block(p[0], p[1], p[2], id("torch")));
    send_column(&to, &s);
    s.fence();
    let c = &s.clients[0];
    assert_eq!(c.block(p), Some(id("torch")));
    assert!(matches!(&c.log[..], [Change::Load((0, 0), _), Change::Blocks { blocks, .. }] if blocks[..] == [(p, id("torch"))]), "先换列，再说哪一格不同");
}

// ---------------- 编码不占逻辑线程 ----------------

// chunk-sync / 编码不占逻辑线程 / 不在逻辑线程上编
#[test]
fn 不在逻辑线程上编() {
    let mut s = standing(Scheme::Quic);
    s.threads.lock().unwrap().clear();
    s.finish();
    let threads = s.threads.lock().unwrap().clone();
    let n = view((0, 0), 6).columns().count();
    assert_eq!(s.server.chunks.encoded, n as u64);
    // 编一列要问一次气候、放一次埋着的矿，都会记下线程
    assert!(n > 36 && threads.len() >= n * 2, "前提：编了几十列，每一列都记到了，{n} 列记到 {} 次", threads.len());
    let here = std::thread::current().id();
    assert_eq!(threads.iter().filter(|t| **t == here).count(), 0, "在调用 send_chunks 的线程上编了");
}

// chunk-sync / 编码不占逻辑线程 / 后来的人用现成的
#[test]
fn 后来的人用现成的() {
    let mut s = standing(Scheme::Quic);
    s.finish();
    let encoded = s.server.chunks.encoded;
    assert_eq!(encoded, view((0, 0), 6).columns().count() as u64, "前提：第一个人的每一列编了一次");
    // 中间改几格（远不到 512）：照样用现成的，后来的人也要看得到
    for i in 0..30 {
        assert!(s.store.set_block(i * 3 - 40, 60, i, id("torch")));
        s.tick();
    }
    s.views.insert("B".into(), view((0, 0), 6));
    s.join("B", Scheme::Quic);
    s.finish();
    s.same(0);
    s.same(1);
    assert_eq!(s.server.chunks.encoded, encoded, "第二个人进来不该再编");
}

// ---------------- 名字表先到，对不上就断开 ----------------

/// 进来以后收到 `packets`（不经过 `send_chunks`），返回客户端断开的原因。断开以后副本里不能有列。
pub(crate) fn refused(send: impl FnOnce(&ConnectionHandle, &Stage)) -> String {
    let mut s = Stage::new(2);
    s.load([(0, 0)]);
    s.join("A", Scheme::Quic);
    let to = s.connection();
    send(&to, &s);
    let start = Instant::now();
    // 断开以后服务端也要看到他走了
    while s.clients[0].connection.closed().is_none() || !s.server.players.is_empty() {
        assert!(start.elapsed() < WAIT, "客户端没有断开");
        s.receive();
        nap();
    }
    let c = &s.clients[0];
    assert_eq!(c.replica.chunk.columns().count(), 0, "副本里有列");
    assert!(c.log.is_empty(), "副本出了变化");
    c.connection.closed().unwrap().to_string()
}

/// 一批，里面只有 (0, 0) 这一列，字节是对的。
fn send_column(to: &ConnectionHandle, s: &Stage) {
    let names = Names::local(None);
    let body = encode(s.store.terrain(), (0, 0), &s.store.column(0, 0).unwrap(), &Outgoing::new(&names));
    to.send(ClientboundChunkBatchStart { seq: 0 }).unwrap();
    to.send(ClientboundLevelChunk { x: 0, z: 0, body: ChunkBody::received(body.into()) }).unwrap();
}

fn level_names(names: &Names, min_y: i32, height: i32) -> ClientboundLevelNames {
    ClientboundLevelNames { min_y, height, names: names.pack().into() }
}

// chunk-sync / 名字表先到，对不上就断开 / 缺一种方块
#[test]
fn 缺一种方块() {
    let mut names = Names::local(None);
    let base = names.blocks.iter().map(|b| b.base + b.count).max().unwrap();
    names.blocks.push(BlockName { id: "rmc_test:only_on_server".into(), base, count: 1, props: Vec::new() });
    let why = refused(|to, s| {
        to.send(level_names(&names, MIN_Y, ROWS)).unwrap();
        send_column(to, s);
    });
    assert!(why.contains("rmc_test:only_on_server"), "原因里要有这种方块的名字：{why}");
}

// chunk-sync / 名字表先到，对不上就断开（没有单独的场景：属性对不上、高度不合法）
#[test]
fn 属性对不上或者高度不合法() {
    let mut names = Names::local(None);
    let b = names.blocks.iter_mut().find(|b| !b.props.is_empty()).expect("有带属性的方块");
    b.props[0].2[0].push_str("_x");
    let block = b.id.clone();
    let why = refused(|to, s| {
        to.send(level_names(&names, MIN_Y, ROWS)).unwrap();
        send_column(to, s);
    });
    assert!(why.contains(&block), "原因里要有 {block}：{why}");
    for (min_y, height, bad) in [(-7, ROWS, "-7"), (MIN_Y, 100, "100"), (MIN_Y, i32::MAX, "2147483647")] {
        let why = refused(|to, s| {
            to.send(level_names(&Names::local(None), min_y, height)).unwrap();
            send_column(to, s);
        });
        assert!(why.contains(bad), "从 {min_y} 起 {height} 层，原因里要写明：{why}");
    }
}

// chunk-sync / 名字表先到，对不上就断开 / 没有名字表就来了列
#[test]
fn 没有名字表就来了列() {
    let why = refused(send_column);
    assert!(why.contains("名字表"), "原因里要写明没有名字表：{why}");
}

// chunk-sync / 服务器乱发时不多占内存 / 区块一直发不卸
#[test]
fn 区块一直发不卸() {
    let max = crate::replica::chunk::MAX_COLUMNS;
    let widest = View { center: (0, 0), radius: 32 }.columns().count();
    assert!(max >= widest, "前提：最大视距要 {widest} 列，上限只有 {max}");
    let mut s = Stage::new(2);
    s.load([(0, 0)]);
    s.join("A", Scheme::Quic);
    let to = s.connection();
    let names = Names::local(None);
    let body: Vec<u8> = encode(s.store.terrain(), (0, 0), &s.store.column(0, 0).unwrap(), &Outgoing::new(&names)).into();
    let body = ChunkBody::received(body.into());
    to.send(level_names(&names, MIN_Y, ROWS)).unwrap();
    to.send(ClientboundChunkBatchStart { seq: 0 }).unwrap();
    for i in 0..max as i32 + 50 {
        // 队列有上限，边发边收；已经断开的不用再发
        if to.send(ClientboundLevelChunk { x: i, z: 0, body: body.clone() }).is_err() {
            break;
        }
        if i % 50 == 0 {
            s.receive();
        }
    }
    let start = Instant::now();
    while s.clients[0].connection.closed().is_none() {
        assert!(start.elapsed() < WAIT, "客户端没有断开");
        s.receive();
        nap();
    }
    let c = &s.clients[0];
    let why = c.connection.closed().unwrap().to_string();
    assert!(why.contains(&max.to_string()), "原因里要写明区块太多：{why}");
    assert_eq!(c.replica.chunk.columns().count(), max);
}

// ---------------- 改过的群系重发 ----------------

/// 预设 `minecraft:normal` 的地形，不放地物。
fn vanilla() -> Terrain {
    let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这个测试必须有它");
    let r = world::generator::Registry::builtin();
    let mut p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal").clone();
    p.overworld.settings["features"] = false.into();
    let ctx = world::generator::GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(&jar),
        bare: &[],
        generated: &Default::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

// chunk-sync / 改过的群系重发 / 改一列的群系
#[test]
fn jar_改一列的群系() {
    const DESERT: &str = "minecraft:desert";
    let mut s = Stage::with(Arc::new(vanilla()), 5, Arc::default());
    let v = view((0, 0), 2);
    s.load(v.columns());
    s.views.insert("A".into(), v);
    s.join("A", Scheme::Quic);
    s.finish();
    s.same(0);
    let desert = |s: &Stage, at: Col| {
        let col = s.clients[0].replica.chunk.column(at.0, at.1).expect("这一列不在手里");
        let b = col.biomes.clone().expect("原版的列要带群系");
        b.cells().iter().filter(|b| b.name() == DESERT).count()
    };
    // 改两次：第二次改别的列时，第一次改过的那列也不能重发
    for at in [(0, 0), (2, -1)] {
        assert_eq!(desert(&s, at), 0, "前提：{at:?} 原来没有沙漠");
        let before = s.clients[0].replica.chunk.climate(at.0, at.1).unwrap();
        s.clients[0].log.clear();
        let h = s.store.height();
        let (x, z) = (at.0 * 16, at.1 * 16);
        let n = s.store.terrain().generator().fill_biomes([x, h.min_y(), z], [x + 15, h.max_y(), z + 15], DESERT, &|_| true);
        assert_eq!(n as i32, 16 * h.height() / 4, "前提：整列都变了");
        let now = s.store.terrain().climate(at.0, at.1);
        assert_ne!(now, before, "前提：气候跟着变了");
        let start = Instant::now();
        while s.clients[0].replica.chunk.climate(at.0, at.1) != Some(now) {
            assert!(start.elapsed() < WAIT, "{at:?} 的气候一直没变成新的");
            s.tick();
            s.clients[0].healthy();
            assert!(s.clients[0].has(at), "{at:?} 重发的时候不在手里了");
            nap();
        }
        s.finish();
        assert_eq!(desert(&s, at) as i32, 16 * h.height() / 4, "{at:?} 整列都该是沙漠");
        assert_eq!(s.clients[0].loads(), [at], "收到的整列只多了这一列");
        assert!(!s.clients[0].log.iter().any(|c| matches!(c, Change::Unload(_))), "有列先被撤掉了");
        s.same(0);
    }
}

// ---------------- 副本能直接画 ----------------

/// 渲染端手里的网格：区段 →（面，各桶的数，半透明的面）。
pub(crate) type Meshes =BTreeMap<[i32; 3], (Vec<u64>, [u32; BUCKETS], Vec<(u64, [f32; 3])>)>;

/// 把网格器两条队列里的事件收进渲染端的表。返回有没有收到东西。
pub(crate) fn collect(m: &mut Mesher, into: &mut Meshes) -> bool {
    let events: Vec<Event> = m.events.drain(..).chain(m.urgent.drain(..)).collect();
    let any = !events.is_empty();
    for e in events {
        match e {
            Event::Mesh(m) => _ = into.insert(m.pos, (m.faces, m.counts, m.translucent)),
            Event::Remove(p) => _ = into.remove(&p),
            Event::Unload(c, ys) => ys.iter().for_each(|&y| _ = into.remove(&[c[0], y, c[1]])),
            Event::Ready(_) | Event::Light(..) => {}
        }
    }
    any
}

/// 单人的一套，和经网络得来的一套。
struct Pair {
    single: Streamer,
    s: Stage,
    lights: Lights,
    mesh: Mesher,
    /// 单人的、网络的。
    drawn: [Meshes; 2],
}

/// 画多远（列）。
pub(crate) const DRAW: i32 = 5;

impl Pair {
    /// 两边都转到网格和光照做完。
    fn settle(&mut self) {
        self.s.finish();
        let center = self.s.center;
        let (start, mut last) = (Instant::now(), Instant::now());
        loop {
            self.single.update(center, STILL);
            self.s.tick();
            let c = &mut self.s.clients[0];
            for change in c.log.drain(..) {
                self.lights.apply(&change, &c.replica.chunk);
                self.mesh.apply(change);
            }
            self.lights.update(center, &c.replica.chunk);
            self.lights.out.drain(..).for_each(|lit| self.mesh.light(lit));
            self.mesh.update(center, STILL);
            if collect(&mut self.single.mesh, &mut self.drawn[0]) | collect(&mut self.mesh, &mut self.drawn[1]) {
                last = Instant::now();
            }
            let single = self.single.settled() && self.single.lights.settled(&self.single.store);
            let mine = self.mesh.settled() && self.lights.settled(&self.s.clients[0].replica.chunk);
            if single && mine && last.elapsed() > QUIET {
                return;
            }
            assert!(start.elapsed() < WAIT, "网格和光照一直做不完：单人 {single}，网络 {mine}");
            nap();
        }
    }

    fn same(&self, when: &str) {
        self.s.same(0);
        let [a, b] = &self.drawn;
        assert_eq!(b.keys().collect::<Vec<_>>(), a.keys().collect::<Vec<_>>(), "{when}：有网格的区段");
        for (p, m) in a {
            assert!(b[p] == *m, "{when}：区段 {p:?} 的网格不一样，单人 {} 个面，网络 {} 个面", m.0.len(), b[p].0.len());
        }
        for (cx, cz) in (-DRAW..=DRAW).flat_map(|x| (-DRAW..=DRAW).map(move |z| (x, z))).filter(|c| c.0 * c.0 + c.1 * c.1 <= DRAW * DRAW) {
            let a = self.single.lights.column(cx, cz).expect("单人的这一列没有光照");
            let b = self.lights.column(cx, cz).unwrap_or_else(|| panic!("{when}：网络的 ({cx}, {cz}) 没有光照"));
            for (y, k) in self.single.height().ys().flat_map(|y| (0..256).map(move |k| (y, k))) {
                let (x, z) = (k & 15, k >> 4);
                assert_eq!(b.get(x, y, z), a.get(x, y, z), "{when}：列 ({cx}, {cz}) 的 ({x}, {y}, {z}) 的光照");
            }
        }
    }
}

// chunk-sync / 副本能直接画 / 网格和光照一样
#[test]
fn 网格和光照一样() {
    let mut s = Stage::new(9);
    let v = view((0, 0), 8);
    s.load(v.columns());
    s.views.insert("A".into(), v);
    s.join("A", Scheme::Quic);
    let terrain = Arc::new(varied(Arc::default(), Arc::default()));
    let h = terrain.height();
    let mut p = Pair {
        single: Streamer::new(terrain, DRAW, POOLS.clone()),
        s,
        lights: Lights::new(h, POOLS.clone()),
        mesh: Mesher::new(h, DRAW, POOLS.clone()),
        drawn: Default::default(),
    };
    p.settle();
    assert!(p.drawn[0].len() > 81, "前提：每一列都有网格");
    p.same("刚加载好");

    let before = p.drawn[0].clone();
    let shaft = |x: i32, z: i32| -> Vec<([i32; 3], BlockId)> { (-20..=30).map(|y| ([x, y, z], AIR)).collect() };
    let edits = [
        // 一直挖到埋着矿的地底，一处在区块中间，一处在四个区块的角上
        shaft(5, 6),
        shaft(-1, -1),
        // 区块边上的光源、玻璃，和一片挡光的屋顶
        vec![([15, 40, 0], id("torch")), ([16, 40, 0], id("glass"))],
        (0..49).map(|i| ([30 + i % 7, 45, 28 + i / 7], STONE)).collect(),
    ];
    for list in edits {
        assert!(p.single.set_blocks(&list), "前提：真的改了");
        assert!(p.s.store.set_blocks(&list), "前提：真的改了");
        p.s.tick();
    }
    p.settle();
    assert!(p.drawn[0] != before, "前提：改了以后网格变了");
    assert!(p.single.light_at(15, 40, 0).1 > 10, "前提：放的火把发光");
    p.same("改了几格以后");
}
