//! 场景测试：专用服务器带着真的世界（openspec 变更 dedicated-world，`specs/dedicated-server/spec.md`，一个场景一个测试）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 在临时目录起真的服务器，用真的 QUIC 客户端连，只用回环地址，端口由系统分配。世界是超平坦的，不读官方 jar。
//! 刻由测试自己调 `tick()` 推进，不等真的时间；睡的一毫秒只是让出处理器给后台生成区块的线程。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use game::Game;
use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::block::{ClientboundBlockUpdate, ClientboundSectionBlocksUpdate};
use protocol::game::chat::{ClientboundSystemChat, ServerboundChatCommand};
use protocol::game::recipes::ClientboundUpdateAdvancements;
use protocol::game::chunk::{
    ClientboundBlockEntities, ClientboundChunkBatchFinished, ClientboundChunkBatchStart, ClientboundForgetLevelChunk, ClientboundLevelChunk, ClientboundLevelNames,
    ClientboundSetChunkCacheCenter, ClientboundSetChunkCacheRadius, ServerboundChunkBatchReceived,
};
use protocol::game::entity::{ClientboundAddEntity, ClientboundRemoveEntities};
use protocol::game::level::ClientboundLevelEvent;
use protocol::game::player::{ClientboundPlayerPosition, Input, ServerboundAcceptTeleportation, ServerboundWalk};
use protocol::game::types::Relative;
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, GameProfile, HANDSHAKE_VERSION, Protocols, Received, Uuid};
use serde_json::{Value, json};
use server::sync::entity::{Class, wire};
use server::world::StoreEdit;
use server::world::save;
use server::world::session::{self, Config, Create, Info, Owner, Place};
use server::{DedicatedServer, StartError, Tuning, WorldSetup};
use sim::Blocks;
use sim::commands::Me;
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::GameMode;
use world::chunks::Center;
use world::wire::{Inbox, Incoming, Names, Update, View, decode};
use world::{AIR, BlockId, Column, LevelHeight, STONE, reg};

mod server_limits;
mod village_loot;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);
/// 逐格比区块时比到哪一层。超平坦的地面是 -61，测试放的方块都在 100 以下；再往上应当全空。
const COMPARED: i32 = 128;

type Col = (i32, i32);

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn nap() {
    std::thread::sleep(Duration::from_millis(1));
}

fn block(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn column(p: DVec3) -> Col {
    ((p.x.floor() as i32) >> 4, (p.z.floor() as i32) >> 4)
}

// ---------------------------------------------------------------- 临时目录

/// 服务器的启动目录，丢掉时删掉（断言失败也算）。要比服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    fn new(extra: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-dedicated-world-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let dir = TempDir(path);
        dir.configure(extra);
        dir
    }

    /// 重写 `server.properties`；`extra` 里写了的键以它为准。
    /// 创造、和平：和场景无关的人不会摔死、被打死。
    fn configure(&self, extra: &str) {
        const BASE: [&str; 9] = [
            "server-ip=127.0.0.1",
            "server-port=0",
            "rmc-websocket-port=0",
            "online-mode=false",
            "white-list=false",
            "level-type=minecraft:flat",
            "gamemode=creative",
            "difficulty=peaceful",
            "view-distance=4",
        ];
        let key = |line: &str| line.split('=').next().unwrap_or_default().to_owned();
        let mut text = format!("{extra}\n");
        for line in BASE.into_iter().filter(|line| !extra.lines().any(|l| key(l) == key(line))) {
            text.push_str(line);
            text.push('\n');
        }
        std::fs::write(self.0.join("server.properties"), text).unwrap();
    }

    fn try_start(&self) -> Result<DedicatedServer, StartError> {
        DedicatedServer::start(&self.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain())
    }

    fn start(&self) -> DedicatedServer {
        self.try_start().unwrap_or_else(|e| panic!("服务器起不来：{e}"))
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

fn read_json(path: &Path) -> Value {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{} 读不了：{e}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{} 不是 JSON：{e}", path.display()))
}

/// 目录下全部文件的内容。
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                todo.push(p);
            } else {
                let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{} 读不了：{e}", p.display()));
                out.insert(p, bytes);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- 客户端

/// 客户端手里的区块，只由包得出。做法同客户端的 `replica/chunk.rs`，包不对就当场失败。
#[derive(Default)]
struct Chunks {
    /// 名字表来了才有。
    names: Option<(LevelHeight, Incoming)>,
    /// 比名字表先到的改动。
    early: Vec<Update>,
    inbox: Inbox,
    cols: HashMap<Col, Column>,
    entities: server::sync::block_entity::Reader,
    /// 告示牌正面第一行的字。
    signs: HashMap<[i32; 3], String>,
    /// 收到过的整列，按先后。
    loads: Vec<Col>,
    /// 用改动的包（不是整列）说的方块，按先后。
    updates: Vec<([i32; 3], BlockId)>,
    center: Option<Col>,
    radius: Option<i32>,
    /// 收完了、还没回话的批数。
    finished: usize,
}

impl Chunks {
    fn packet(&mut self, p: &Received) {
        if let Some(n) = p.get::<ClientboundLevelNames>() {
            assert!(self.names.is_none(), "名字表发了两次");
            let height = LevelHeight::new(n.min_y, n.height).unwrap();
            self.names = Some((height, Incoming::new(&Names::unpack(&n.names).unwrap()).unwrap()));
            std::mem::take(&mut self.early).into_iter().for_each(|u| self.update(u));
        } else if let Some(c) = p.get::<ClientboundLevelChunk>() {
            let at = (c.x, c.z);
            let (height, names) = self.names.as_ref().expect("没有名字表就来了区块");
            let (mut col, _) = decode(c.body.bytes(), at, *height, names).unwrap_or_else(|e| panic!("区块 {at:?} 解不开：{e}"));
            self.inbox.column(at, &mut col);
            self.cols.insert(at, col);
            self.loads.push(at);
        } else if let Some(b) = p.get::<ClientboundBlockEntities>() {
            for (at, entity) in self.entities.read(b.body.bytes()).unwrap() {
                match entity.and_then(|(_, e)| Some(e.sign.as_ref()?.text[0][0].clone())) {
                    Some(text) => self.signs.insert(at, text),
                    None => self.signs.remove(&at),
                };
            }
        } else if let Some(b) = p.get::<ClientboundBlockUpdate>() {
            self.update(Update::Block { pos: b.pos, state: b.block_state });
        } else if let Some(b) = p.get::<ClientboundSectionBlocksUpdate>() {
            self.update(Update::Section { section: b.section_pos, cells: b.positions.iter().copied().zip(b.states.iter().copied()).collect() });
        } else if let Some(b) = p.get::<ClientboundChunkBatchStart>() {
            self.inbox.batch(b.seq).unwrap();
        } else if p.get::<ClientboundChunkBatchFinished>().is_some() {
            self.finished += 1;
        } else if let Some(f) = p.get::<ClientboundForgetLevelChunk>() {
            let at = (f.pos[0], f.pos[1]);
            self.inbox.forget(at);
            self.cols.remove(&at);
        } else if let Some(c) = p.get::<ClientboundSetChunkCacheCenter>() {
            self.center = Some((c.x, c.z));
        } else if let Some(r) = p.get::<ClientboundSetChunkCacheRadius>() {
            self.radius = Some(r.radius);
        }
    }

    fn update(&mut self, u: Update) {
        let Some((_, names)) = &self.names else { return self.early.push(u) };
        let known = |wire: u32| names.block(wire).unwrap();
        let u = match u {
            Update::Block { pos, state } => Update::Block { pos, state: known(state) },
            Update::Section { section, cells } => Update::Section { section, cells: cells.into_iter().map(|(p, id)| (p, known(id))).collect() },
        };
        self.updates.extend(u.blocks());
        let blocks = self.inbox.update(&u).unwrap();
        if let Some(col) = self.cols.get_mut(&u.column()) {
            for ([x, y, z], id) in blocks {
                col.set((x & 15) as usize, y, (z & 15) as usize, id);
            }
        }
    }

    fn block(&self, [x, y, z]: [i32; 3]) -> Option<BlockId> {
        Some(self.cols.get(&(x >> 4, z >> 4))?.get((x & 15) as usize, y, (z & 15) as usize))
    }

    fn held(&self) -> BTreeSet<Col> {
        self.cols.keys().copied().collect()
    }
}

struct Client {
    name: String,
    inner: ClientConnection,
    playing: bool,
    /// 断开的原因。
    reason: Option<Component>,
    /// 聊天栏里的话，按次序。
    said: Vec<Component>,
    /// 要弹的进度提示：标题。
    toasts: Vec<String>,
    /// 世界事件：编号、位置、`data`。
    events: Vec<(i32, [i32; 3], i32)>,
    /// 手里有哪些实体，线上的编号。
    entities: BTreeSet<i32>,
    world: Chunks,
    /// 收到还没照做的传送，按先后；只有 [`Client::stand`] 会照做。
    teleports: Vec<ClientboundPlayerPosition>,
    /// 自己在哪；照做过传送才知道。
    pos: Option<DVec3>,
    /// 朝着哪、照做过的最后一次传送、报到第几个。
    rot: [f32; 2],
    teleport: i32,
    seq: i32,
}

impl Client {
    /// 从 QUIC 连上来，`view` 是自己报的视距。
    fn connect(server: &DedicatedServer, name: &str, view: u8) -> Client {
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: "".into() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let connection = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果").unwrap_or_else(|e| panic!("连不上：{e}"));
        let mut options = ClientOptions::new(name);
        options.timeouts.read = Duration::from_secs(600);
        options.information.view_distance = view;
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), options);
        Client { name: name.into(), inner, playing: false, reason: None, said: Vec::new(), toasts: Vec::new(), events: Vec::new(), entities: BTreeSet::new(), world: Chunks::default(), teleports: Vec::new(), pos: None, rot: [0.0; 2], teleport: 0, seq: 0 }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, playing, reason, .. } = self;
        let mut got: Vec<Received> = Vec::new();
        inner.process(&mut got, |got: &mut Vec<Received>, e| match e {
            ClientEvent::Joined { .. } => *playing = true,
            ClientEvent::Reconfiguring => *playing = false,
            ClientEvent::Packet(p) => got.push(p),
            ClientEvent::Bundle(all) => got.extend(all),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
        });
        for p in &got {
            self.world.packet(p);
            if let Some(m) = p.get::<ClientboundSystemChat>() {
                self.said.push(m.content.clone());
            }
            if let Some(a) = p.get::<ClientboundUpdateAdvancements>() {
                self.toasts.extend(a.added.iter().filter_map(|a| Some(a.display.as_ref()?.title.to_string())));
            }
            if let Some(e) = p.get::<ClientboundLevelEvent>() {
                self.events.push((e.ty, e.pos, e.data));
            }
            if let Some(e) = p.get::<ClientboundAddEntity>() {
                self.entities.insert(e.id);
            }
            if let Some(e) = p.get::<ClientboundRemoveEntities>() {
                e.entity_ids.iter().for_each(|id| _ = self.entities.remove(id));
            }
            if let Some(t) = p.get::<ClientboundPlayerPosition>() {
                self.teleports.push(t.clone());
            }
        }
        // 每批都要回话，不然服务器只发一批就停下等
        for _ in 0..std::mem::take(&mut self.world.finished) {
            let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
        }
    }

    /// 像真的客户端那样：照做收到的传送、回执，再报自己在哪、着没着地。着不着地看自己手里的世界，
    /// 脚下那一列还没收到就先不报。
    ///
    /// 报的和真的客户端一样是 `ServerboundWalk`：移动走不可靠通道，会乱序，靠里面的传送编号和序号认出晚到的。
    fn stand(&mut self) {
        for t in std::mem::take(&mut self.teleports) {
            let [x, y, z] = t.change.position;
            self.pos = Some(DVec3::new(x, y, z));
            self.rot = turned(self.rot, &t);
            self.teleport = t.id;
            let [y_rot, x_rot] = self.rot;
            let _ = self.inner.send(ServerboundAcceptTeleportation { id: t.id, x, y, z, y_rot, x_rot });
        }
        let Some(p) = self.pos else { return };
        // 紧挨着脚底下的那一格
        let below = (p - DVec3::Y * 1.0e-5).floor().as_ivec3().to_array();
        let Some(under) = self.world.block(below) else { return };
        self.seq += 1;
        let _ = self.inner.send(walk(self.teleport, self.seq, p, self.rot, under != AIR));
    }

    /// 发一条命令，不带 `/`。
    fn command(&self, command: &str) {
        self.inner.send(ServerboundChatCommand { command: command.into() }).unwrap_or_else(|e| panic!("命令发不出去：{e:?}"));
    }
}

/// 照做传送以后朝着哪：标了相对的，加在原来的上面。
pub(super) fn turned([y_rot, x_rot]: [f32; 2], t: &ClientboundPlayerPosition) -> [f32; 2] {
    let base = |f: Relative, v: f32| if t.relatives.contains(f) { v } else { 0.0 };
    [base(Relative::Y_ROT, y_rot) + t.change.y_rot, base(Relative::X_ROT, x_rot) + t.change.x_rot]
}

/// 真的客户端每刻报的那个包，没按键。
pub(super) fn walk(teleport: i32, seq: i32, p: DVec3, [y_rot, x_rot]: [f32; 2], on_ground: bool) -> ServerboundWalk {
    ServerboundWalk { teleport, seq, x: p.x, y: p.y, z: p.z, y_rot, x_rot, on_ground, horizontal_collision: false, input: Input::default(), crawl: false }
}

// ---------------------------------------------------------------- 推进

fn step(server: &mut DedicatedServer, clients: &mut [&mut Client]) {
    server.tick();
    for c in clients {
        c.step();
        assert_eq!(c.reason, None, "{} 断开了", c.name);
    }
}

/// 推进固定的几刻，用来确认某件事没有发生。
fn steps(server: &mut DedicatedServer, clients: &mut [&mut Client], n: usize) {
    for _ in 0..n {
        step(server, clients);
        nap();
    }
}

/// 轮流推进服务器和客户端，直到条件成立。
#[track_caller]
fn wait(server: &mut DedicatedServer, clients: &mut [&mut Client], what: &str, mut done: impl FnMut(&DedicatedServer, &[&mut Client]) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        step(server, clients);
        if done(server, clients) {
            return;
        }
        assert!(Instant::now() < end, "等不到：{what}\n服务器日志：{:#?}", server.log_lines());
        nap();
    }
}

fn is_online(server: &DedicatedServer, name: &str) -> bool {
    server.online().iter().any(|p| p.name == name)
}

/// 进来一个人；`others` 一起推进。
#[track_caller]
fn join(server: &mut DedicatedServer, others: &mut [&mut Client], name: &str, view: u8) -> Client {
    let mut c = Client::connect(server, name, view);
    let mut all: Vec<&mut Client> = others.iter_mut().map(|o| &mut **o).collect();
    all.push(&mut c);
    wait(server, &mut all, &format!("{name} 进游戏"), |s, c| c.last().is_some_and(|c| c.playing) && is_online(s, name));
    c
}

/// 走一个人；`others` 一起推进。
#[track_caller]
fn leave(server: &mut DedicatedServer, others: &mut [&mut Client], mut c: Client) {
    c.inner.disconnect(Component::translatable("multiplayer.disconnect.generic"));
    wait(server, others, &format!("{} 离开", c.name), |s, _| !is_online(s, &c.name));
}

/// 等服务端把这一格所在的列加载好。
#[track_caller]
fn loaded(server: &mut DedicatedServer, clients: &mut [&mut Client], [x, y, z]: [i32; 3]) {
    wait(server, clients, &format!("({x}, {y}, {z}) 加载好"), |s, _| s.block(x, y, z).is_some());
}

/// 控制台放一个方块，确认放上了。
#[track_caller]
fn set_block(server: &mut DedicatedServer, [x, y, z]: [i32; 3], name: &str) {
    let out = server.execute_console(&format!("setblock {x} {y} {z} {name}"));
    assert_eq!(server.block(x, y, z), Some(block(name)), "没放上：{out:?}");
}

/// 换到叫 `name` 的人身上看一眼、做点什么；他得在世界里。
#[track_caller]
fn on<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut Game) -> R) -> R {
    let g = server.game_mut();
    let found = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true));
    let id = found.unwrap_or_else(|| panic!("{name} 不在世界里"));
    g.as_player(id, f).unwrap()
}

// ---------------------------------------------------------------- 带着世界

// dedicated-server / 带着世界 / 新建和再打开
#[test]
fn 新建和再打开() {
    let dir = TempDir::new("level-seed=42");
    let mut server = dir.start();
    assert_eq!(server.seed(), 42);
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    // 一格是放上去的，一格是地形里挖掉的
    let (placed, dug) = ([5, 100, 5], [6, -61, 5]);
    loaded(&mut server, &mut [&mut bob], placed);
    assert_ne!(server.block(dug[0], dug[1], dug[2]), Some(AIR), "前提：这里原来是地面");
    set_block(&mut server, placed, "gold_block");
    set_block(&mut server, dug, "air");
    leave(&mut server, &mut [], bob);
    server.halt();
    drop(server);

    // 类型也换掉：普通地形要官方 jar，这里没给，照配置建就起不来
    dir.configure("level-seed=43\nlevel-type=minecraft:normal");
    let mut server = dir.start();
    assert_eq!(server.seed(), 42, "种子以存档为准");
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    loaded(&mut server, &mut [&mut bob], placed);
    assert_eq!(server.block(placed[0], placed[1], placed[2]), Some(block("gold_block")));
    assert_eq!(server.block(dug[0], dug[1], dug[2]), Some(AIR));
}

// block-entity-sync / 网络上的玩家看得到方块实体 / 专用服务器
#[test]
fn 告示牌的字() {
    let dir = TempDir::new("level-seed=42");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let at = [5, 100, 5];
    loaded(&mut server, &mut [&mut bob], at);
    set_block(&mut server, at, "oak_sign");
    let write = |server: &mut DedicatedServer, text: &str| {
        let e = server.game_mut().lv.entities.entry(at.into()).or_default();
        e.sign.get_or_insert_default().text[0][0] = text.into();
    };
    write(&mut server, "欢迎");
    let sees = |c: &Client, text: &str| c.world.signs.get(&at).is_some_and(|t| t == text);
    wait(&mut server, &mut [&mut bob], "Bob 看到告示牌的字", |_, c| sees(c[0], "欢迎"));
    // 后来的人也有；改了两个人都收到
    let mut ann = join(&mut server, &mut [&mut bob], "Ann", 2);
    wait(&mut server, &mut [&mut bob, &mut ann], "Ann 看到告示牌的字", |_, c| sees(c[1], "欢迎"));
    write(&mut server, "改了");
    wait(&mut server, &mut [&mut bob, &mut ann], "两个人都看到新的字", |_, c| c.iter().all(|c| sees(c, "改了")));
}

// dedicated-server / 带着世界 / 种子写的是字
#[test]
fn 种子写的是字() {
    let dir = TempDir::new("level-seed=hello");
    // Java 的 "hello".hashCode()
    assert_eq!(dir.start().seed(), 99_162_322);
}

/// 一只动物存得下来的样子。
#[derive(Clone, Debug, PartialEq)]
struct Animal {
    kind: Kind,
    pos: DVec3,
    health: f32,
    age: i32,
    color: u8,
}

fn animals(g: &Game) -> Vec<Animal> {
    g.mobs.list.iter().filter(|m| m.alive()).map(|m| Animal { kind: m.kind, pos: m.pos, health: m.health, age: m.age, color: m.color }).collect()
}

/// 单人世界里改的方块。
fn edits() -> [([i32; 3], BlockId); 4] {
    [([2, -60, 3], block("gold_block")), ([-5, 70, 9], block("diamond_block")), ([-1, 90, -1], block("iron_block")), ([4, -61, 4], AIR)]
}

/// 照单人的走法建一个世界、存盘、关掉，返回里面的动物。`host` 是房主，手里有 7 个钻石。
fn singleplayer_world(root: &Path, name: &str, host: &GameProfile, time: f64) -> Vec<Animal> {
    let WorldSetup { hooks, pools, .. } = WorldSetup::plain();
    let cfg = Config { dir: Some(root.join(name)), jar: None, extra_packs: &[], hooks, debug: None };
    let new = Create { name: "单人的世界".into(), seed: 7, mode: GameMode::Survival, allow_commands: false, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
    let opened = save::open(root, name).unwrap_or_else(|e| panic!("建不了存档：{e}"));
    let prepared = session::prepare(&cfg, Some(opened), &new, name).unwrap_or_else(|e| panic!("建不了世界：{e}"));
    let mut w = StoreEdit::new(prepared.terrain.clone(), 2, pools);
    let mut g = Game::new(DVec3::new(0.5, 150.0, 0.5), prepared.mode);
    let at = Place::At([8.5, -60.0, 8.5, 0.0, 0.0]);
    let session::Opened { mut save, seed, name, bare, .. } = prepared.restore(&cfg, at, None, &mut w.store, &mut g);
    session::fire_load(&mut g, &mut w);
    g.set_me(Me::new(&host.name, host.id.0));

    let end = Instant::now() + LONG;
    while !edits().iter().all(|([x, _, z], _)| w.column_loaded(*x, *z)) {
        assert!(Instant::now() < end, "单人世界一直没加载好");
        w.update(&[Center { col: (0, 0), speed: (0.0, 0.0) }]);
        nap();
    }
    assert!(w.store.set_blocks(&edits()), "前提：方块改了");
    g.mobs.spawn(Kind::Cow, DVec3::new(3.5, -60.0, 10.5), false, false);
    g.mobs.spawn(Kind::Sheep, DVec3::new(-6.5, -60.0, 2.5), true, false);
    let sheep = g.mobs.list.last_mut().expect("前提：放了羊");
    (sheep.color, sheep.health) = (14, 3.0);
    g.time.set(time);
    g.inv.items[0] = Stack::named("diamond", 7);
    assert!(g.inv.items[0].is_some(), "前提：有钻石这种物品");
    let list = animals(&g);
    assert_eq!(list.len(), 2, "前提：正好两只：{list:?}");
    session::close(&mut save, &mut g, &mut w, Info { name: &name, seed, bare: &bare, owner: Owner::Host });
    list
}

// dedicated-server / 带着世界 / 单人的存档拿来开服
#[test]
fn 单人的存档拿来开服() {
    const TIME: f64 = 13_000.0;
    let dir = TempDir::new("level-name=single\nlevel-seed=43");
    let host = GameProfile::offline("Host");
    let list = singleplayer_world(&dir.0, "single", &host, TIME);
    let world = dir.0.join("single");
    let (world_json, host_file) = (world.join("world.json"), save::players::path(&world, host.id));
    let owner = json!(host.id.to_string());
    assert_eq!(read_json(&world_json)["singleplayer_uuid"], owner, "前提：存档记着房主");
    let before = read_json(&host_file);
    let diamonds = |v: &Value| (v["items"][0]["id"].clone(), v["items"][0]["count"].clone());
    assert_eq!(diamonds(&before), (json!("minecraft:diamond"), json!(7)), "前提：房主的文件里有钻石：{before}");

    // 还没走刻，应当和存下来的一模一样
    let mut server = dir.start();
    assert_eq!(server.seed(), 7);
    assert_eq!(server.game().time.now(), TIME);
    assert_eq!(animals(server.game()), list);

    let mut bob = join(&mut server, &mut [], "Bob", 2);
    for (p @ [x, y, z], id) in edits() {
        loaded(&mut server, &mut [&mut bob], p);
        assert_eq!(server.block(x, y, z), Some(id), "({x}, {y}, {z})");
    }
    leave(&mut server, &mut [], bob);
    server.halt();
    drop(server);

    // 服务器存过以后，还能当单人的存档用
    let after = read_json(&world_json);
    assert!(after["time"].as_f64().is_some_and(|t| t > TIME), "前提：服务器存过盘：{}", after["time"]);
    assert_eq!(after["singleplayer_uuid"], owner, "房主还是他");
    let kept = read_json(&host_file);
    assert_eq!(diamonds(&kept), (json!("minecraft:diamond"), json!(7)));
    assert_eq!(kept, before, "房主没来过，他的文件不该变");
}

/// 在 `at` 放一个箱子，第 5 格放着 `s`，存盘重开，返回重开以后的这一格。
fn chest_reopened(at: [i32; 3], s: Stack) -> Option<Stack> {
    let dir = TempDir::new("level-seed=42");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    loaded(&mut server, &mut [&mut bob], at);
    // 同一个区域里的另一样东西：里面的东西读坏了的话它也没了
    let mark = [at[0] + 1, at[1], at[2]];
    set_block(&mut server, mark, "gold_block");
    set_block(&mut server, at, "chest");
    let e = server.game_mut().lv.entities.entry(at.into()).or_default();
    e.items = vec![None; 27];
    e.items[5] = Some(s);
    leave(&mut server, &mut [], bob);
    server.halt();
    drop(server);

    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    loaded(&mut server, &mut [&mut bob], at);
    assert_eq!(server.block(mark[0], mark[1], mark[2]), Some(block("gold_block")), "这个区域读得出来");
    server.game().lv.entities[&at.into()].items[5].clone()
}

// item-data / 容器里的东西存在物品上 / 存了再读
#[test]
fn 箱子里的潜影盒存了再读() {
    let of = |name, n| Some(Stack::named(name, n).expect("有这件物品"));
    let mut slots = vec![None; 27];
    (slots[0], slots[13], slots[26]) = (of("stone", 64), of("diamond", 3), of("egg", 16));
    let s = chest_reopened([5, 100, 5], of("shulker_box", 1).unwrap().with_contents(slots)).expect("潜影盒还在");
    let list: Vec<_> = s.contents().iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.name(), s.count))).collect();
    assert_eq!((s.name(), list), ("shulker_box", vec![(0, "stone", 64), (13, "diamond", 3), (26, "egg", 16)]));
}

// item-data / 容器里的东西存在物品上 / 套得很深的存了再读
#[test]
fn 套得很深的存了再读() {
    let gem = Stack::named("diamond", 3).unwrap();
    let deep = (0..512).fold(gem, |s, _| Stack::named("shulker_box", 1).unwrap().with_contents(vec![None, Some(s)]));
    let s = chest_reopened([5, 100, 5], deep).expect("最外面的还在");
    let (mut depth, mut at) = (0, &s);
    while let [None, Some(inner)] = at.contents() {
        (depth, at) = (depth + 1, inner);
    }
    assert_eq!((depth, at.name(), at.count), (512, "diamond", 3));
}

// commands-world-rules / 强制加载的区块 / 远处照样走：专用服务器上离人 40 个区块的列加载着，去掉以后卸掉
#[test]
fn 强制加载的列() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    let far = [40 * 16 + 3, 63, 3];
    assert_eq!(server.block(far[0], far[1], far[2]), None, "前提：太远，平常不加载");
    server.game_mut().lv.forceloads.insert((40, 0));
    loaded(&mut server, &mut [&mut alice], far);
    server.game_mut().lv.forceloads.clear();
    wait(&mut server, &mut [&mut alice], "去掉以后卸掉", |s, _| s.block(far[0], far[1], far[2]).is_none());
}

// dedicated-server / 带着世界 / 没有人时停下
#[test]
fn 没有人时停下() {
    let dir = TempDir::new("pause-when-empty-seconds=1");
    let mut server = dir.start();
    let start = server.game().ticks;
    steps(&mut server, &mut [], 10);
    assert_eq!(server.game().ticks, start + 10, "还不到 1 秒，照常走");

    // 到 2 秒：1 秒是 20 刻
    steps(&mut server, &mut [], 30);
    let stopped = server.game().ticks;
    assert!((start + 10..=start + 20).contains(&stopped), "1 秒左右停下，走了 {} 刻", stopped - start);
    let time = server.game().time.now();
    steps(&mut server, &mut [], 40);
    assert_eq!((server.game().ticks, server.game().time.now()), (stopped, time), "停着时不再增加");

    let mut alice = join(&mut server, &mut [], "Alice", 2);
    let before = server.game().ticks;
    steps(&mut server, &mut [&mut alice], 40);
    assert_eq!(server.game().ticks, before + 40, "有人时每刻都走，超过 1 秒也不停");
    assert!(server.game().time.now() > time, "时间接着走");
}

// dedicated-server / 带着世界 / 世界坏了
#[test]
fn 世界坏了() {
    let dir = TempDir::new("");
    drop(dir.start());
    let world = dir.0.join("world");
    let path = world.join("world.json");
    let mut v = read_json(&path);
    v["version"] = json!(999);
    // 以后的版本改了结构，照现在的样子读不了
    assert!(v["shared"].is_object(), "前提：现在是一个对象");
    v["shared"] = json!("以后的写法");
    std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let before = files(&world);

    let Err(StartError(why)) = dir.try_start() else { panic!("更新版本的存档不该打得开") };
    assert!(why.contains("更新版本") && why.contains("999"), "要说明原因：{why}");
    assert_eq!(std::fs::read(&path).unwrap(), before[&path], "world.json 不该动");
    let after = files(&world);
    assert_eq!(after.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>(), "不该多出、少掉文件");
    assert!(after == before, "别的文件也不该动");
}

// ---------------------------------------------------------------- 玩家在世界里

/// 一个人身上会存下来的几样。
#[derive(Clone, Debug, PartialEq)]
struct Person {
    pos: DVec3,
    mode: GameMode,
    /// 物品栏里的全部东西：(第几格, 名字, 几个)。
    items: Vec<(usize, String, u8)>,
    selected: usize,
}

#[track_caller]
fn person(server: &mut DedicatedServer, name: &str) -> Person {
    on(server, name, |g| Person {
        pos: g.player.pos,
        mode: g.player.mode,
        items: g.inv.items.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, save::item_name(s.id), s.count))).collect(),
        selected: g.inv.selected,
    })
}

// dedicated-server / 玩家在世界里 / 离开再进来
#[test]
fn 离开再进来() {
    // 新来的是创造；Alice 换成生存，回来还得是生存
    let dir = TempDir::new("gamemode=creative");
    let mut server = dir.start();
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    let mut bob = join(&mut server, &mut [&mut alice], "Bob", 2);
    assert_eq!(person(&mut server, "Alice").mode, GameMode::Creative, "新来的用 gamemode 的模式");

    server.execute_console("give Alice minecraft:diamond 5");
    // Bob 的东西直接放，不经过命令
    on(&mut server, "Bob", |g| {
        let i = g.inv.selected;
        g.inv.items[i] = Stack::named("dirt", 3);
    });
    // 旁观着过去等那里加载好，搭一块平台站上，再换成生存
    server.execute_console("gamemode spectator Alice");
    server.execute_console("tp Alice 100 80 100");
    let floor = [100, 79, 100];
    loaded(&mut server, &mut [&mut alice, &mut bob], floor);
    server.execute_console("fill 98 79 98 102 79 102 minecraft:stone");
    assert_eq!(server.block(100, 79, 100), Some(STONE), "前提：平台搭好了");
    server.execute_console("gamemode survival Alice");
    // 等加载时可能飘开了一点，再放一次
    server.execute_console("tp Alice 100 80 100");
    steps(&mut server, &mut [&mut alice, &mut bob], 40);
    let left = person(&mut server, "Alice");
    // `tp` 的整数坐标落在格子中间
    assert_eq!((left.pos, left.mode), (DVec3::new(100.5, 80.0, 100.5), GameMode::Survival), "前提：站在平台上");
    assert_eq!(left.items, [(left.selected, "minecraft:diamond".to_string(), 5)], "前提：手里是 5 个钻石");
    let others = person(&mut server, "Bob");
    assert_eq!(others.items, [(others.selected, "minecraft:dirt".to_string(), 3)], "前提：Bob 有泥土");

    leave(&mut server, &mut [&mut bob], alice);
    // 离开时马上存：不等关服
    let file = save::players::path(&dir.0.join("world"), Uuid::offline_player("Alice"));
    wait(&mut server, &mut [&mut bob], "Alice 的存档写好", |_, _| file.exists());
    let now = person(&mut server, "Bob");
    assert_eq!((now.items, now.mode), (others.items.clone(), others.mode), "Alice 走了，Bob 的东西不变");

    // 走远了那里会卸掉，回来时要重新加载
    let mut alice = join(&mut server, &mut [&mut bob], "Alice", 2);
    loaded(&mut server, &mut [&mut alice, &mut bob], floor);
    steps(&mut server, &mut [&mut alice, &mut bob], 40);
    assert_eq!(person(&mut server, "Alice"), left);
    let now = person(&mut server, "Bob");
    assert_eq!((now.items, now.mode), (others.items, others.mode), "Alice 回来了，Bob 的东西不变");
}

/// 命令引擎里跟着 `name` 走的三样：有没有标签 `x`、会不会做木棍、完成了进度 `t:done` 没有。
#[track_caller]
fn carries(server: &mut DedicatedServer, name: &str) -> [bool; 3] {
    on(server, name, |g| {
        let e = &g.cmd.engine;
        let tagged = e.tags(e.myself()).is_some_and(|t| t.contains("x"));
        [tagged, e.knows_recipe("minecraft:stick"), e.advancement_done("t:done").expect("数据包没有读进来")]
    })
}

// commands-core / 标签和进度跟着玩家 / 存盘（和「离开再进来」：走了马上存）
#[test]
fn 标签配方进度存盘() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let world = dir.0.join("world");
    let pack = world.join("datapacks/test");
    let list = pack.join("data/t/advancement");
    std::fs::create_dir_all(&list).unwrap();
    std::fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#).unwrap();
    std::fs::write(list.join("done.json"), r#"{"criteria":{"x":{"trigger":"minecraft:impossible"}}}"#).unwrap();
    server.execute_console("reload");

    let bob = join(&mut server, &mut [], "Bob", 2);
    assert_eq!(carries(&mut server, "Bob"), [false; 3], "前提：新来的什么也没有");
    for line in ["tag Bob add x", "recipe give Bob stick", "advancement grant Bob only t:done"] {
        server.execute_console(line);
    }
    assert_eq!(carries(&mut server, "Bob"), [true; 3], "前提：都给上了");

    // 他走了，进来的 Alice 用他空出来的编号
    let number = |server: &mut DedicatedServer, name: &str| on(server, name, |g| g.id);
    let was = number(&mut server, "Bob");
    leave(&mut server, &mut [], bob);
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    assert_eq!(number(&mut server, "Alice"), was, "前提：编号是 Bob 用过的");
    assert_eq!(carries(&mut server, "Alice"), [false; 3], "Alice 是新来的");
    let bob = join(&mut server, &mut [&mut alice], "Bob", 2);
    assert_eq!((carries(&mut server, "Bob"), carries(&mut server, "Alice")), ([true; 3], [false; 3]), "Bob 回来了");

    // 两个人都在的时候关服，再开。这次 Alice 先进来
    server.halt();
    drop((server, alice, bob));
    let mut server = dir.start();
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    let bob = join(&mut server, &mut [&mut alice], "Bob", 2);
    assert_eq!((carries(&mut server, "Bob"), carries(&mut server, "Alice")), ([true; 3], [false; 3]), "重开以后");
    server.halt();
    drop((server, alice, bob));

    // 没有这一项的旧存档照旧能读
    let file = save::players::path(&world, Uuid::offline_player("Bob"));
    let mut old = read_json(&file);
    assert!(old.as_object_mut().unwrap().remove("commands").is_some(), "前提：存在 commands 里");
    std::fs::write(&file, old.to_string()).unwrap();
    let mut server = dir.start();
    let _bob = join(&mut server, &mut [], "Bob", 2);
    assert_eq!(carries(&mut server, "Bob"), [false; 3], "旧存档里没有");
}

// commands-core / 命令够得着每个在线的玩家 / 没有人在场
#[test]
fn 没有人在场时选不到人() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    // 先写成 5，看得出是命令写的
    let found = |server: &mut DedicatedServer| {
        server.execute_console("scoreboard players set found t 5");
        server.execute_console("execute store success score found t if entity @a");
        server.game().cmd.engine.scoreboard.get("found", "t")
    };
    server.execute_console("scoreboard objectives add t dummy");
    assert_eq!(found(&mut server), Some(0), "没有人，不成立");
    let bob = join(&mut server, &mut [], "Bob", 2);
    assert_eq!(found(&mut server), Some(1), "有人就成立");
    leave(&mut server, &mut [], bob);
    assert_eq!(found(&mut server), Some(0), "人走了，又不成立");
}

/// 生存的超平坦世界。不用和平：那样掉了血会自己回，看不出来。
const SURVIVAL: &str = "gamemode=survival\ndifficulty=easy";

/// 开一个不刷怪的生存世界：超平坦的夜里、史莱姆区块里刷出来的会打人，掉的血就分不清是不是摔的。
fn no_mobs(dir: &TempDir) -> DedicatedServer {
    let mut server = dir.start();
    let out = server.execute_console("gamerule spawn_mobs false");
    assert!(!server.game().lv.game_rules.on(sim::gamerules::Rule::SPAWN_MOBS), "前提：不刷怪了：{out:?}");
    server
}

/// 等刚进来的 `c` 落地：是生存模式，站在地面上，一路没有掉过血。
#[track_caller]
fn lands_unhurt(server: &mut DedicatedServer, c: &mut Client) {
    let name = c.name.clone();
    let look = |server: &mut DedicatedServer| on(server, &name, |g| (g.player.pos, g.player.mode, g.player.on_ground, g.player.vitals.health));
    let end = Instant::now() + LONG;
    loop {
        let (pos, mode, on_ground, health) = look(server);
        assert_eq!((mode, health), (GameMode::Survival, 20.0), "落地之前，人在 {pos}");
        if on_ground {
            break;
        }
        assert!(Instant::now() < end, "{name} 一直没落地，人在 {pos}");
        // 服务端不替他走，落没落地由他报
        c.stand();
        steps(server, &mut [&mut *c], 1);
    }

    // 摔伤在落地那一刻或者下一刻才算，再走几刻
    steps(server, &mut [&mut *c], 40);
    let (pos, mode, on_ground, health) = look(server);
    assert_eq!((mode, on_ground, health), (GameMode::Survival, true, 20.0), "人在 {pos}");
    let [x, y, z] = pos.floor().as_ivec3().to_array();
    // 超平坦的地面是 -61
    assert_eq!(pos.y, -60.0);
    assert!(server.block(x, y - 1, z).is_some_and(|b| b != AIR), "脚下是地面");
    assert_eq!(server.block(x, y, z), Some(AIR), "没埋在地里");
}

// dedicated-server / 玩家在世界里 / 新来的站在地面上
#[test]
fn 新来的站在地面上() {
    let dir = TempDir::new(SURVIVAL);
    let mut server = no_mobs(&dir);
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    lands_unhurt(&mut server, &mut alice);
}

// dedicated-server / 玩家在世界里 / 没落脚就走了
#[test]
fn 没落脚就走了() {
    let dir = TempDir::new(SURVIVAL);
    let mut server = no_mobs(&dir);
    let alice = join(&mut server, &mut [], "Alice", 2);
    // 由服务器断开：下一刻一开头就算离开，先于落脚。客户端自己断开要在路上走几刻，其间可能就落脚了
    assert!(server.kick(Uuid::offline_player("Alice"), Component::literal("走了")), "前提：她在线");
    assert!(!on(&mut server, "Alice", |g| g.spawned), "前提：离开时确实还没落脚");
    server.tick();
    assert!(!is_online(&server, "Alice"), "前提：这一刻就走了");
    drop(alice);

    let mut alice = join(&mut server, &mut [], "Alice", 2);
    lands_unhurt(&mut server, &mut alice);
}

// dedicated-server / 玩家在世界里 / 强制模式
#[test]
fn 强制模式() {
    /// 开服，Alice 进来站好，看她是什么模式，再走掉、关服。
    fn visit(dir: &TempDir) -> GameMode {
        let mut server = dir.start();
        let mut alice = join(&mut server, &mut [], "Alice", 2);
        loaded(&mut server, &mut [&mut alice], [0, 64, 0]);
        steps(&mut server, &mut [&mut alice], 5);
        let mode = person(&mut server, "Alice").mode;
        leave(&mut server, &mut [], alice);
        server.halt();
        mode
    }
    let dir = TempDir::new("gamemode=creative");
    assert_eq!(visit(&dir), GameMode::Creative, "前提：离开时是创造");
    // 先看不强制的：这一趟走的时候她还是创造，下一趟才看得出是强制换的
    dir.configure("gamemode=survival\nforce-gamemode=false");
    assert_eq!(visit(&dir), GameMode::Creative, "不强制时照她上次的");
    dir.configure("gamemode=survival\nforce-gamemode=true");
    assert_eq!(visit(&dir), GameMode::Survival, "强制时换成配置里的");
}

/// 客户端手里的列和服务端的哪里不一样。
fn difference(server: &DedicatedServer, client: &Chunks) -> Option<String> {
    for (&(cx, cz), col) in &client.cols {
        for y in col.height.min_y()..COMPARED {
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
                let (wx, wz) = (cx * 16 + x as i32, cz * 16 + z as i32);
                let (want, got) = (server.block(wx, y, wz), col.get(x, y, z));
                if want != Some(got) {
                    return Some(format!("({wx}, {y}, {wz}) 服务端是 {want:?}，客户端是 {got}"));
                }
            }
        }
        if let Some(s) = ((COMPARED - col.height.min_y()) as usize / 16..col.height.sections()).find(|&s| col.sections[s].is_some()) {
            return Some(format!("区块 ({cx}, {cz}) 第 {s} 段应当是空的"));
        }
    }
    None
}

// dedicated-server / 玩家在世界里 / 收到区块
#[test]
fn 收到区块() {
    let dir = TempDir::new("view-distance=4");
    let mut server = dir.start();
    // Bob 先来，让各列不一样；他报的比服务器的小，用他自己的
    let mut bob = join(&mut server, &mut [], "Bob", 3);
    for (p, name) in [([3, 100, 7], "gold_block"), ([-13, 100, 7], "diamond_block"), ([3, 100, -9], "emerald_block"), ([19, 64, 23], "iron_block"), ([20, -61, 23], "air")] {
        loaded(&mut server, &mut [&mut bob], p);
        set_block(&mut server, p, name);
    }

    let mut alice = Client::connect(&server, "Alice", 10);
    // Alice 到过哪些列：找落脚的地方时可能挪过
    let mut centers: BTreeSet<Col> = BTreeSet::new();
    let end = Instant::now() + LONG;
    loop {
        step(&mut server, &mut [&mut alice, &mut bob]);
        let mut why = "Alice 还没进游戏".to_string();
        if is_online(&server, "Alice") {
            let center = column(on(&mut server, "Alice", |g| g.player.pos));
            centers.insert(center);
            // 原版的范围（`ChunkTrackingView`）：圆角的方形，边上多一圈
            let want: BTreeSet<Col> = View { center, radius: 4 }.columns().collect();
            let held = alice.world.held();
            why = if held != want {
                format!("缺 {:?}，多 {:?}", want.difference(&held).collect::<Vec<_>>(), held.difference(&want).collect::<Vec<_>>())
            } else if alice.world.center != Some(center) {
                format!("中心应是 {center:?}，说的是 {:?}", alice.world.center)
            } else {
                match difference(&server, &alice.world) {
                    Some(d) => d,
                    None => break,
                }
            };
        }
        assert!(Instant::now() < end, "Alice 手里的区块一直不对：{why}");
        nap();
    }
    assert_eq!(alice.world.radius, Some(4), "服务器给的 4 比她要的 10 小");
    let (held, center) = (alice.world.held(), alice.world.center.unwrap());
    let near = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (center.0 + x, center.1 + z)));
    assert!(near(4).all(|c| held.contains(&c)), "4 圈以内的一列也不能少");
    assert!(held.iter().all(|c| (c.0 - center.0).abs().max((c.1 - center.1).abs()) <= 5), "最多多出边上那一圈：{held:?}");

    // 之后也没有圈外的
    steps(&mut server, &mut [&mut alice, &mut bob], 40);
    centers.insert(column(on(&mut server, "Alice", |g| g.player.pos)));
    let outside: Vec<Col> = alice.world.loads.iter().copied().filter(|&c| !centers.iter().any(|&center| View { center, radius: 4 }.contains(c))).collect();
    assert!(outside.is_empty(), "圈外的不发：{outside:?}");

    // 自己报的小时用自己的
    let center = column(on(&mut server, "Bob", |g| g.player.pos));
    let want: BTreeSet<Col> = View { center, radius: 3 }.columns().collect();
    wait(&mut server, &mut [&mut bob, &mut alice], "Bob 收齐 3 圈", |_, c| c[0].world.held() == want);
    assert_eq!(bob.world.radius, Some(3));
}

// dedicated-server / 玩家在世界里 / 管理员的命令
#[test]
fn 管理员的命令() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    // 时间停住，才看得准变没变
    server.execute_console("gamerule advance_time false");
    server.execute_console("time set 1000");
    steps(&mut server, &mut [&mut alice], 5);
    assert_eq!(server.game().time.now(), 1000.0, "前提：时间停在 1000");

    server.execute_console("op Alice");
    alice.command("time set noon");
    wait(&mut server, &mut [&mut alice], "Alice 的命令改了时间", |s, _| s.game().time.now() == 6000.0);

    server.execute_console("deop Alice");
    server.execute_console("time set 1000");
    assert_eq!(server.game().time.now(), 1000.0, "前提：拨回去了");
    steps(&mut server, &mut [&mut alice], 5);
    alice.said.clear();
    alice.command("time set noon");
    let unknown = |c: &Client| c.said.iter().any(|m| m.key() == Some("command.unknown.command"));
    wait(&mut server, &mut [&mut alice], "Alice 收到没有这条命令", |_, c| unknown(c[0]));
    steps(&mut server, &mut [&mut alice], 5);
    assert_eq!(server.game().time.now(), 1000.0, "没有权限，时间不该变");
}

// dedicated-server / 玩家在世界里 / 控制台的命令作用在世界上
#[test]
fn 控制台的命令作用在世界上() {
    const AT: [i32; 3] = [0, 100, 0];
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut carol = join(&mut server, &mut [&mut bob], "Carol", 2);
    // Carol 去看不到那一列的地方，直接挪，不经过命令
    on(&mut server, "Carol", |g| {
        g.player.set_mode(GameMode::Spectator);
        g.teleport(2000.5, Some(100.0), 2000.5);
    });
    wait(&mut server, &mut [&mut bob, &mut carol], "两个人各自收到脚下的列", |_, c| {
        c[0].world.block(AT).is_some() && c[1].world.block([2000, 100, 2000]).is_some() && c[1].world.block(AT).is_none()
    });
    assert_eq!((server.block(0, 100, 0), bob.world.block(AT)), (Some(AIR), Some(AIR)), "前提：原来是空的");

    server.execute_console("setblock 0 100 0 stone");
    assert_eq!(server.block(0, 100, 0), Some(STONE));
    wait(&mut server, &mut [&mut bob, &mut carol], "Bob 收到改动", |_, c| c[0].world.block(AT) == Some(STONE));
    assert!(bob.world.updates.contains(&(AT, STONE)), "是当成改动发的，不是重发整列：{:?}", bob.world.updates);
    steps(&mut server, &mut [&mut bob, &mut carol], 20);
    assert!(!carol.world.updates.iter().any(|u| u.0 == AT), "看不到的人不发：{:?}", carol.world.updates);
}

// net-effects / 只发给够近的玩家 / 专用服务器上的两个人
#[test]
fn 表现只发给近的人() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    // 先进来的坐 0 号位：远的是他，才看得出不是只照 0 号位的位置发
    let mut carol = join(&mut server, &mut [], "Carol", 2);
    let mut bob = join(&mut server, &mut [&mut carol], "Bob", 2);
    for (name, x) in [("Carol", 2000.5), ("Bob", 0.5)] {
        on(&mut server, name, |g| {
            g.player.set_mode(GameMode::Spectator);
            g.teleport(x, Some(100.0), 0.5);
        });
    }
    const AT: [i32; 3] = [3, 100, 0];
    loaded(&mut server, &mut [&mut carol, &mut bob], AT);
    set_block(&mut server, AT, "stone");
    steps(&mut server, &mut [&mut carol, &mut bob], 5);
    let near = on(&mut server, "Bob", |g| g.player.pos);
    assert!(near.distance(DVec3::new(3.5, 100.5, 0.5)) < 20.0, "前提：Bob 在旁边，现在在 {near}");
    (carol.events.clear(), bob.events.clear());

    let out = server.execute_console("setblock 3 100 0 air destroy");
    assert_eq!(server.block(3, 100, 0), Some(AIR), "没挖掉：{out:?}");
    wait(&mut server, &mut [&mut carol, &mut bob], "Bob 收到碎方块", |_, c| !c[1].events.is_empty());
    steps(&mut server, &mut [&mut carol, &mut bob], 20);
    assert_eq!(bob.events, [(2001, AT, STONE as i32)], "正好一次");
    assert_eq!(carol.events, [], "2000 格外的不发");
}

// interest-management / 只发够近的实体 / 各看各的：专用服务器默认就限范围
#[test]
fn 实体只发给近的人() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut carol = join(&mut server, &mut [], "Carol", 2);
    let mut bob = join(&mut server, &mut [&mut carol], "Bob", 2);
    for (name, x) in [("Carol", 2000.5), ("Bob", 0.5)] {
        on(&mut server, name, |g| {
            g.player.set_mode(GameMode::Spectator);
            g.teleport(x, Some(70.0), 0.5);
        });
    }
    loaded(&mut server, &mut [&mut carol, &mut bob], [3, 64, 3]);
    let mobs = &mut server.game_mut().mobs;
    mobs.freeze = true;
    let id = wire(Class::Mob, mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 3.5), false, false));
    wait(&mut server, &mut [&mut carol, &mut bob], "Bob 收到牛", |_, c| c[1].entities.contains(&id));
    steps(&mut server, &mut [&mut carol, &mut bob], 20);
    assert!(bob.entities.contains(&id), "一直在");
    assert!(!carol.entities.contains(&id), "2000 格外的不发");
}

// ---------------------------------------------------------------- 刻速

/// 世界的刻数、玩家的刻数。
fn at(server: &DedicatedServer) -> (u64, u64) {
    (server.game().lv.time, server.game().ticks)
}

// commands-world-rules / 联机时的刻速 / 服务器上刻速高于 20
#[test]
fn 刻速高于二十() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut alice = join(&mut server, &mut [], "Alice", 2);
    server.execute_console("tick rate 100");
    let (world, player) = at(&server);
    steps(&mut server, &mut [&mut alice], 20);
    let now = at(&server);
    assert_eq!(now.1, player + 20, "玩家仍是每秒 20 刻");
    assert!((90..=110).contains(&(now.0 - world)), "世界走了 {} 刻", now.0 - world);
}

// commands-world-rules / 联机时的刻速 / 服务器上冲刺
#[test]
fn 冲刺() {
    const REPORT: &str = "commands.tick.sprint.report";
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut alice = join(&mut server, &mut [&mut bob], "Alice", 2);
    server.execute_console("op Bob");
    server.execute_console("tick freeze");
    steps(&mut server, &mut [&mut alice, &mut bob], 3);
    let world = at(&server).0;
    server.log_lines();
    server.execute_console("tick sprint 200");
    let told = |c: &Client| c.said.iter().filter(|m| m.to_string().contains(REPORT)).count();
    wait(&mut server, &mut [&mut alice, &mut bob], "冲刺完告诉管理员", |_, c| told(c[1]) > 0);
    // 真的只说一次，也没有晚到的
    steps(&mut server, &mut [&mut alice, &mut bob], 10);
    assert_eq!(at(&server).0, world + 201);
    assert!(server.game().lv.tick.is_frozen(), "恢复成冲刺以前的样子");
    assert_eq!(server.log_lines().iter().filter(|l| l.contains(REPORT)).count(), 1);
    assert_eq!((told(&alice), told(&bob)), (0, 1), "只告诉管理员");
}

// ---------------------------------------------------------------- 进度提示

// net-hud / 进度提示发给客户端 / 完成了弹一次（只告诉完成的那个人）
#[test]
fn 进度提示只告诉本人() {
    let dir = TempDir::new("");
    for (path, text) in [
        ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#),
        (
            "data/t/advancement/a.json",
            r#"{"display":{"icon":{"id":"minecraft:diamond"},"title":"头一个","description":"x","background":"minecraft:gui/x"},"criteria":{"x":{"trigger":"minecraft:impossible"}}}"#,
        ),
    ] {
        let f = dir.0.join("world/datapacks/p").join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut alice = join(&mut server, &mut [&mut bob], "Alice", 2);
    let out = server.execute_console("advancement grant Alice only t:a");
    wait(&mut server, &mut [&mut alice, &mut bob], &format!("Alice 收到提示（{out:?}）"), |_, c| !c[0].toasts.is_empty());
    steps(&mut server, &mut [&mut alice, &mut bob], 10);
    assert_eq!((alice.toasts, bob.toasts), (vec!["头一个".to_string()], vec![]));
}

// ---------------------------------------------------------------- 很多人在线

// crowd-tick / 定位栏的信号一刻只算一次 / 收的人多一倍
#[test]
fn locator_signals_are_worked_out_once_per_tick() {
    use sim::attribute::{WAYPOINT_RECEIVE_RANGE, WAYPOINT_TRANSMIT_RANGE};
    use sim::commands::EntityId;

    let dir = TempDir::new("gamemode=creative");
    let mut server = no_mobs(&dir);
    let mut a = join(&mut server, &mut [], "Alice", 2);
    let mut b = join(&mut server, &mut [&mut a], "Bob", 2);
    on(&mut server, "Alice", |g| {
        g.mobs.freeze = true;
        let at = g.player.pos;
        (0..40).for_each(|i| {
            g.mobs.spawn(Kind::Cow, at + DVec3::new(i as f64 * 0.25, 0.0, 6.0), true, false);
        });
        assert_eq!(g.mobs.list.len(), 40);
    });
    // 一刻算了几次
    let count = |server: &mut DedicatedServer, clients: &mut [&mut Client]| {
        let checked = |s: &DedicatedServer| s.game().cmd.engine.beacons_checked();
        let was = checked(server);
        step(server, clients);
        checked(server) - was
    };
    steps(&mut server, &mut [&mut a, &mut b], 3);
    let two = count(&mut server, &mut [&mut a, &mut b]);
    assert!(two >= 40, "前提：40 只牛都看过一遍，看了 {two} 次");
    let mut c = join(&mut server, &mut [&mut a, &mut b], "Carol", 2);
    let mut d = join(&mut server, &mut [&mut a, &mut b, &mut c], "Dave", 2);
    steps(&mut server, &mut [&mut a, &mut b, &mut c, &mut d], 3);
    assert_eq!(count(&mut server, &mut [&mut a, &mut b, &mut c, &mut d]), two, "收的人多了一倍，算的次数也多了");

    // 谁收得到谁的：一只牛发信号；Carol 旁观，Dave 骑着那只牛，Bob 收不远
    let out = server.execute_console("attribute @e[type=cow,limit=1] minecraft:waypoint_transmit_range base set 1000");
    let far = server.execute_console("attribute Bob minecraft:waypoint_receive_range base set 20");
    let sending: Vec<_> = server.game().mobs.list.iter().filter(|m| m.attribute_value(WAYPOINT_TRANSMIT_RANGE) == 1000.0).map(|m| (m.id, m.pos)).collect();
    let [cow] = sending[..] else { panic!("前提：正好一只牛发信号：{out:?}") };
    on(&mut server, "Carol", |g| g.player.mode = GameMode::Spectator);
    on(&mut server, "Dave", |g| g.ride = Some(cow.0));
    on(&mut server, "Bob", |g| {
        // 别人都在出生点附近，落在哪是随机的：放到谁都够不着的地方
        g.player.pos = cow.1 + DVec3::new(5000.0, 0.0, 0.0);
        assert_eq!(g.player.attribute_value(WAYPOINT_RECEIVE_RANGE), 20.0, "前提：{far:?}");
    });
    let ids: HashMap<u32, String> = server.game().people().map(|p| (p.id, p.me.name.clone())).collect();
    let signals = server.game().signals();
    let mut heard = |name: &str| {
        let mut v: Vec<String> = on(&mut server, name, |g| {
            let receive = g.player.attribute_value(WAYPOINT_RECEIVE_RANGE);
            signals
                .iter()
                .filter(|s| g.hears(s, receive))
                .map(|s| match s.who {
                    EntityId::Player(n) => ids[&n].clone(),
                    _ => "cow".into(),
                })
                .collect()
        });
        v.sort();
        v
    };
    assert_eq!(heard("Alice"), ["Bob", "Dave", "cow"], "收不到旁观的人的");
    assert_eq!(heard("Bob"), Vec::<String>::new(), "收不了那么远");
    assert_eq!(heard("Carol"), ["Alice", "Bob", "Dave", "cow"], "旁观的人都看得到");
    assert_eq!(heard("Dave"), ["Alice", "Bob"], "骑着的那只不显示");
}
