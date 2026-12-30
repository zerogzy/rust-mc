//! 很多人在线时，服务器给每个人每秒发多少字节、花在哪几种包上。原版地形（要官方 jar），走真的网络连接，按真的节奏，
//! 每 50 毫秒一刻。
//!
//! 用法：`crowd_bench <quic|ws> <seed|noseed> [几个人，默认 100] [每项几秒，默认 30] [场面，逗号隔开，默认全部]`，
//! 场面：`mobs`、`idle`、`walk`、`crowd`，默认这四个；`far`（一个人开着远景，只在不给种子时量，要单独跑：给过他的
//! 粗地面以后还会重发，混进别的场面里）。一个人进来、传送到没去过的地方，这两样的字节每次都量；
//! 给种子时量两个人：服务器开起来以后的第一个（指纹还没算好），和算好以后的。
//!
//! 各种包的"消息字节"是压缩以后、装进帧以前的；帧头是 QUIC 实际收到的 UDP 负载、WebSocket 帧的内容减去它们。
//! 每个网络包再加 IP 和 UDP、TCP 头：QUIC 的报文个数是真的，WebSocket 的 TCP 段数是估的（[`SEGMENT`]）。

// 连 engine.dll：和装进来的模组用同一份引擎（openspec 变更 mod-dll，design.md D1）
use engine as _;

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chunk::*;
use protocol::game::player::{ClientboundPlayerPosition, Input, ServerboundAcceptTeleportation, ServerboundWalk};
use protocol::{ClientConnection, ClientEvent, ClientOptions, ConnectionProtocol, HANDSHAKE_VERSION, PacketFlow, ProtocolInfo, Protocols, Received};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::player::GameMode;
use world::LevelHeight;
use world::lod::LodStreamer;
use world::sketch::Sketched;
use world::wire::{Incoming, Names, SKETCH_ASK, View, encode_ask};

const TICK: Duration = Duration::from_millis(50);
const VIEW: i32 = 10;
/// 散开时两个人隔多远（格）：看得见的地方不重叠，走一阵也不碰上。
const APART: f64 = 1200.0;
/// 一次传送几个人。
const GROUP: usize = 4;
/// 往没去过的地方走的有几个人，别人站着：一百个人一起走，服务器来不及生成。
const WALKERS: usize = 8;
/// 走路一刻多远。
const STEP: f64 = 0.2159;
/// 地图要知道的改动有多远，和客户端的 `far::MAP` 一样。
const MAP: i32 = 32;
/// 一个 TCP 段装多少（MTU 1500，带时间戳选项）。
const SEGMENT: u64 = 1448;
/// 摊包头时，一个网络包算能装多少消息字节。
const FULL: u64 = 1200;
/// 一个包的 IPv4 头加 UDP 头、加 TCP 头（带时间戳选项）。
const UDP_HEAD: u64 = 28;
const TCP_HEAD: u64 = 52;
/// 客户端收到种子以后，读 jar、建地形要多久（gen-handshake 的 design.md）。
const BUILD: Duration = Duration::from_millis(500);
/// 客户端默认的远景级数。
const LEVELS: u32 = 7;

/// 一种包：几个、压缩以前、压缩以后。
type Table = BTreeMap<String, [u64; 3]>;

struct Client {
    name: String,
    inner: ClientConnection,
    info: Arc<ProtocolInfo>,
    /// 最后一次传送：编号、位置。
    at: Option<(i32, [f64; 3])>,
    seq: i32,
    table: Table,
    columns: HashSet<(i32, i32)>,
    /// 给过他的列，撤了的也算。
    ever: HashSet<(i32, i32)>,
    /// 收到种子的时候；说过建好了就没了。
    building: Option<Instant>,
    /// 给过他种子。
    offered: bool,
    /// 名字表；没处理的粗地面，只有开着远景的人才留。
    names: Option<Received>,
    sketches: Option<Vec<Received>>,
    got: Vec<Received>,
    /// 上一次看时收到了几个字节；从那以后按每次收到的估了几个 TCP 段。
    seen: u64,
    segments: u64,
    /// WebSocket 自己的帧头一共多少字节：连接的统计只数帧的内容，这里按每条消息的大小补上。
    framing: u64,
}

/// 一个人到现在一共收到多少。
#[derive(Clone, Copy, Default)]
struct Total {
    bytes: u64,
    packets: u64,
}

impl Client {
    fn connect(net: &Net, address: Address, name: String, info: Arc<ProtocolInfo>, mut wait: impl FnMut()) -> Client {
        let mut pending = net.connect(vec![Target { address, auth: ServerAuth::Insecure }], ClientConfig::new(HANDSHAKE_VERSION));
        let connection = loop {
            if let Some(r) = pending.try_take() {
                break r.expect("连接");
            }
            wait();
        };
        let mut options = ClientOptions::new(&name);
        options.information.view_distance = 12;
        options.timeouts.read = Duration::from_secs(600);
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).expect("包表"), options);
        Client {
            name,
            inner,
            info,
            at: None,
            seq: 0,
            table: Table::new(),
            columns: HashSet::new(),
            ever: HashSet::new(),
            building: None,
            offered: false,
            names: None,
            sketches: None,
            got: Vec::new(),
            seen: 0,
            segments: 0,
            framing: 0,
        }
    }

    /// 收包、数包，照真的客户端回话。
    fn step(&mut self) {
        self.inner.tick(&mut ());
        self.inner.process(&mut self.got, |got: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => got.push(p),
            ClientEvent::Bundle(all) => got.extend(all),
            ClientEvent::Disconnected { reason, .. } => panic!("断开：{reason:?}"),
            ClientEvent::Joined { .. } | ClientEvent::Reconfiguring => {}
        });
        for p in std::mem::take(&mut self.got) {
            let raw = self.info.encode(&*p.packet).unwrap_or_default();
            let mut name = p.packet_type.to_string();
            let column = p.get::<ClientboundLevelChunk>().map(|c| (c.x, c.z)).or_else(|| p.get::<ClientboundLevelChunkDelta>().map(|c| (c.x, c.z)));
            if column.is_some_and(|c| !self.ever.insert(c)) {
                name += AGAIN;
            }
            let e = self.table.entry(name).or_default();
            (e[0], e[1]) = (e[0] + 1, e[1] + raw.len() as u64);
            let packed = net::packed_len(raw) as u64;
            e[2] += packed;
            // 一条消息一帧，帧里另有通道号、长度和 16 字节的校验
            self.framing += if packed + 19 < 126 { 2 } else { 4 };
            self.answer(&p);
            if p.is::<ClientboundLevelNames>() {
                self.names = Some(p);
            } else if p.is::<ClientboundLevelSketch>()
                && let Some(l) = &mut self.sketches
            {
                l.push(p);
            }
        }
        if self.building.take_if(|t| t.elapsed() >= BUILD).is_some() {
            // 列里的改动不去核对
            let _ = self.inner.send(ServerboundLevelGeneratorReady { built: true });
            let _ = self.inner.send(ServerboundLevelFar { distance: MAP });
        }
        let now = self.inner.handle().transport().stats().bytes_received;
        self.segments += (now - self.seen).div_ceil(SEGMENT);
        self.seen = now;
    }

    fn answer(&mut self, p: &Received) {
        if let Some(t) = p.get::<ClientboundPlayerPosition>() {
            let c = &t.change;
            let [x, y, z] = c.position;
            self.at = Some((t.id, c.position));
            let _ = self.inner.send(ServerboundAcceptTeleportation { id: t.id, x, y, z, y_rot: c.y_rot, x_rot: c.x_rot });
        } else if p.is::<ClientboundChunkBatchFinished>() {
            let _ = self.inner.send(ServerboundChunkBatchReceived { desired_chunks_per_tick: 64.0 });
        } else if let Some(c) = p.get::<ClientboundLevelChunk>() {
            self.columns.insert((c.x, c.z));
        } else if let Some(c) = p.get::<ClientboundLevelChunkDelta>() {
            self.columns.insert((c.x, c.z));
        } else if let Some(c) = p.get::<ClientboundForgetLevelChunk>() {
            self.columns.remove(&(c.pos[0], c.pos[1]));
        } else if p.is::<ClientboundLevelGenerator>() {
            (self.offered, self.building) = (true, Some(Instant::now()));
        }
    }

    fn walk(&mut self, to: DVec3, turn: f32, forward: bool) {
        let Some((teleport, _)) = self.at else { return };
        self.seq += 1;
        let _ = self.inner.send(ServerboundWalk {
            teleport,
            seq: self.seq,
            x: to.x,
            y: to.y,
            z: to.z,
            y_rot: turn,
            x_rot: 10.0,
            on_ground: true,
            horizontal_collision: false,
            input: Input { forward, ..Default::default() },
            crawl: false,
        });
    }

    fn total(&self) -> Total {
        let s = self.inner.handle().transport().stats();
        if s.datagrams_received > 0 {
            Total { bytes: s.bytes_received, packets: s.datagrams_received }
        } else {
            Total { bytes: s.bytes_received + self.framing, packets: self.segments }
        }
    }
}

/// 开着远景的客户端，照 `client/src/far.rs`：缺哪块粗的地面向服务器要。手里的完整区块没拿来用，
/// 远景只画它们外面的，差不了多少。
struct Far {
    sketched: Arc<Sketched>,
    lod: LodStreamer,
}

impl Far {
    fn new(c: &mut Client, pools: &Arc<jobs::Pools>) -> Far {
        let names = c.names.as_ref().and_then(|p| p.get::<ClientboundLevelNames>()).expect("进来时给过名字表");
        let height = LevelHeight::new(names.min_y, names.height).expect("高度");
        let list = Incoming::new(&Names::unpack(&names.names).expect("名字表")).expect("名字表");
        c.sketches = Some(Vec::new());
        let sketched = Sketched::new(height, Arc::new(list));
        let terrain = Arc::new(sketched.terrain().expect("粗的地形"));
        Far { sketched, lod: LodStreamer::new(terrain, ((VIEW - 1) * 16) as f32, LEVELS, pools.clone()) }
    }

    /// 一帧。
    fn frame(&mut self, c: &mut Client, x: f64, z: f64) {
        for p in std::mem::take(c.sketches.as_mut().expect("开着")) {
            let body = &p.get::<ClientboundLevelSketch>().expect("只留了这种").body;
            for (piece, _) in self.sketched.put(body.bytes()).expect("粗的地面").iter().filter(|(p, had)| *had && !p.tint) {
                self.lod.sheet_changed(piece);
            }
        }
        self.lod.update((x, z), (0.0, 0.0));
        self.lod.events.clear();
        self.lod.landed(|_| true);
        let list = self.sketched.take_wanted(SKETCH_ASK);
        if !list.is_empty() {
            let _ = c.inner.send(ServerboundLevelSketchWanted { pieces: encode_ask(&list).into() });
        }
    }
}

type People = Vec<Arc<Mutex<Client>>>;

struct Rig {
    server: DedicatedServer,
    people: People,
    scheme: Scheme,
    next: Instant,
    /// 这一项里最慢的一刻、超过 50 毫秒的几刻。
    slowest: Duration,
    late: u32,
}

impl Rig {
    /// 走一刻，睡到该走下一刻的时候。
    fn tick(&mut self) {
        let start = Instant::now();
        self.server.tick();
        let spent = start.elapsed();
        self.slowest = self.slowest.max(spent);
        self.late += (spent > TICK) as u32;
        self.next += TICK;
        let now = Instant::now();
        if now > self.next + TICK * 4 {
            self.next = now;
        }
        std::thread::sleep(self.next.saturating_duration_since(now));
    }

    fn on<R>(&mut self, name: &str, f: impl FnOnce(&mut game::Game) -> R) -> R {
        let g = self.server.game_mut();
        let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).expect("在世界里");
        g.as_player(id, f).expect("在世界里")
    }

    /// 最上面那格的上面。那一列还没加载是 None。
    fn ground(&self, x: f64, z: f64) -> Option<f64> {
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        self.server.block(x, 319, z)?;
        (-64..320).rev().find(|&y| self.server.block(x, y, z) != Some(world::AIR)).map(|y| (y + 1) as f64)
    }

    fn put(&mut self, i: usize, x: f64, y: f64, z: f64) {
        let name = self.people[i].lock().unwrap().name.clone();
        self.on(&name, |g| {
            g.player.set_mode(GameMode::Creative);
            g.player.flying = true;
            g.teleport(x, Some(y), z);
        });
    }

    /// 把数过的清掉，记下现在收了多少。
    fn mark(&self) -> Vec<Total> {
        let clear = |c: &Arc<Mutex<Client>>| {
            let mut c = c.lock().unwrap();
            c.table.clear();
            c.total()
        };
        self.people.iter().map(clear).collect()
    }

    /// 从 [`Self::mark`] 以来第 `who` 个人加起来收了多少。
    fn since(&self, before: &[Total], who: Range<usize>) -> (Table, Total) {
        let (mut table, mut total) = (Table::new(), Total::default());
        for (c, b) in self.people.iter().zip(before).skip(who.start).take(who.len()) {
            let c = c.lock().unwrap();
            merge(&mut table, &c.table);
            let now = c.total();
            total.bytes += now.bytes - b.bytes;
            total.packets += now.packets - b.packets;
        }
        (table, total)
    }

    /// 都传送过去，等各人视野里的列到齐，再站到地面上。`show` = 说一说到齐用了多少字节。
    fn gather(&mut self, places: &[DVec3], show: bool) {
        // 说过建好了的，服务器收到以后再走
        (0..20).for_each(|_| self.tick());
        let start = Instant::now();
        let (mut table, mut total) = (Table::new(), Total::default());
        // 一起传送的话，散开的人一多，服务器生成区块慢得多，十分钟也到不齐
        for first in (0..places.len()).step_by(GROUP) {
            let group = first..(first + GROUP).min(places.len());
            let before = self.mark();
            for i in group.clone() {
                self.put(i, places[i].x, 200.0, places[i].z);
            }
            let begin = Instant::now();
            loop {
                self.tick();
                let full = |i: usize| {
                    let p = places[i];
                    let want = View { center: ((p.x as i32) >> 4, (p.z as i32) >> 4), radius: VIEW };
                    let c = self.people[i].lock().unwrap();
                    want.columns().all(|k| c.columns.contains(&k))
                };
                if group.clone().all(full) {
                    break;
                }
                assert!(begin.elapsed() < Duration::from_secs(120), "第 {first} 个人那一组，两分钟了区块还没到齐");
            }
            eprintln!("  第 {} 到 {} 个人，{:.1} 秒到齐", group.start, group.end - 1, begin.elapsed().as_secs_f64());
            let (t, n) = self.since(&before, group);
            merge(&mut table, &t);
            total = Total { bytes: total.bytes + n.bytes, packets: total.packets + n.packets };
        }
        if show {
            println!("\n## 传送到没去过的地方，到视野填满\n\n一次传送 {GROUP} 个人，一共 {:.1} 秒；下面是平均每人的。\n", start.elapsed().as_secs_f64());
            report(&table, total, self.scheme, places.len() as f64, "每人一共");
        }
        for (i, p) in places.iter().enumerate() {
            let y = self.ground(p.x, p.z).expect("加载了");
            self.put(i, p.x, y, p.z);
        }
        // 出生、传送、刚加载的更新过去
        (0..100).for_each(|_| self.tick());
    }

    /// 量 `seconds` 秒那么多刻，只算第 `who` 个人的。`each` 每刻先跑一次。
    fn measure(&mut self, what: &str, seconds: u32, who: Range<usize>, mut each: impl FnMut(&mut Rig, u32)) {
        (0..40).for_each(|t| {
            each(self, t);
            self.tick();
        });
        (self.slowest, self.late) = (Duration::ZERO, 0);
        let before = self.mark();
        let start = Instant::now();
        // 每刻走完各段用的纳秒加起来；走一刻里面的几层各记各的，"world" 那一段包着 `lv.laps`、`mobs.laps`
        let mut laps: Vec<(&'static str, u64)> = Vec::new();
        for t in 0..seconds * 20 {
            each(self, t + 40);
            self.tick();
            let g = self.server.game();
            for (name, spent) in self.server.laps().iter().chain(g.laps.iter()).chain(g.mobs.laps.iter()).chain(g.lv.laps.iter()).chain(self.server.world_laps().iter()) {
                let i = laps.iter().position(|l| l.0 == name).unwrap_or_else(|| (laps.push((name, 0)), laps.len() - 1).1);
                laps[i].1 += spent;
            }
        }
        let spent = start.elapsed().as_secs_f64();
        let (table, total) = self.since(&before, who.clone());
        let mobs = self.server.game().mobs.list.len();
        println!(
            "\n## {what}\n\n世界里 {} 个人、{mobs} 只生物，算 {} 个人的；{} 刻量了 {spent:.1} 秒，最慢的一刻 {:.0} 毫秒，{} 刻超过 50 毫秒。一秒按 20 刻算：服务器跑不满 20 刻时，实际每秒发得少些。\n",
            self.people.len(),
            who.len(),
            seconds * 20,
            self.slowest.as_secs_f64() * 1e3,
            self.late
        );
        let whole: u64 = self.server.laps().iter().map(|(n, _)| laps.iter().find(|l| l.0 == n).map_or(0, |l| l.1)).sum();
        println!("一刻平均 {:.2} 毫秒，各段毫秒（50 微秒以下的不列）：\n\n| 段 | 平均 |\n|---|---|", whole as f64 / (seconds * 20) as f64 / 1e6);
        for (name, ms) in laps.iter().map(|(n, ns)| (n, *ns as f64 / (seconds * 20) as f64 / 1e6)).filter(|l| l.1 >= 0.05) {
            println!("| {name} | {ms:.2} |");
        }
        println!();
        report(&table, total, self.scheme, (who.len() as u32 * seconds) as f64, "每人每秒");
    }
}

fn merge(into: &mut Table, from: &Table) {
    for (name, [n, raw, packed]) in from {
        let e = into.entry(name.clone()).or_default();
        *e = [e[0] + n, e[1] + raw, e[2] + packed];
    }
}

/// 以前给过他、撤了又发一遍的列，包名后面加这个。
const AGAIN: &str = "（以前给过）";

/// 一种包算在哪一类。
fn category(name: &str) -> &'static str {
    if name.ends_with(AGAIN) {
        return "区块：以前给过的又发一遍";
    }
    match name.split_once(':').map_or(name, |n| n.1) {
        "level_chunk" => "区块：整列",
        "level_chunk_delta" => "区块：只有改动",
        "entity_move" | "player_motion" | "player_push" | "player_body" => "实体：移动",
        "player_effects" => "实体：状态",
        "level_names" | "level_generator" | "chunk_batch_start" | "chunk_batch_finished" | "forget_level_chunk" | "set_chunk_cache_center" | "set_chunk_cache_radius" | "chunks_biomes" => "区块：附带的",
        "level_sketch" | "level_far_edits" => "远景",
        "add_entity" | "remove_entities" => "实体：出现、消失",
        "mob_tick" | "move_entity_pos" | "move_entity_pos_rot" | "move_entity_rot" | "teleport_entity" | "entity_position_sync" | "set_entity_motion" | "rotate_head" => "实体：移动",
        "set_entity_data" | "set_equipment" | "entity_event" | "hurt_animation" | "damage_event" | "set_entity_link" | "set_passengers" | "take_item_entity" | "update_mob_effect" | "remove_mob_effect" | "animate" | "swing_animation"
        | "update_attributes" => "实体：状态",
        "block_update" | "section_blocks_update" | "block_entity_data" | "block_entities" | "block_event" | "block_destruction" => "方块更新",
        "player_info_update" | "player_info_remove" | "tab_list" => "玩家列表",
        "system_chat" | "player_chat" | "disguised_chat" => "聊天和系统消息",
        "sound" | "sound_entity" | "level_particles" | "level_event" | "show" | "explode" => "声音和粒子",
        "waypoint" | "waypoint_moves" => "定位栏",
        _ => "时间、保活和其他",
    }
}

/// `over` = 摊到几份上。
fn report(table: &Table, total: Total, scheme: Scheme, over: f64, unit: &str) {
    let mut kinds: BTreeMap<&str, [u64; 3]> = BTreeMap::new();
    let (mut shares, mut sum) = (BTreeMap::<&str, u64>::new(), 0);
    for (name, [n, raw, packed]) in table {
        let e = kinds.entry(category(name)).or_default();
        *e = [e[0] + n, e[1] + raw, e[2] + packed];
        // 平均一条占几个网络包：小的算一个
        let pieces = n * packed.div_ceil(*n).div_ceil(FULL).max(1);
        *shares.entry(category(name)).or_default() += pieces;
        sum += pieces;
    }
    let body: u64 = table.values().map(|e| e[2]).sum();
    let heads = total.packets * if scheme == Scheme::Quic { UDP_HEAD } else { TCP_HEAD };
    let all = total.bytes + heads;
    let share = |b: u64| b as f64 * 100.0 / all.max(1) as f64;
    // 压缩是一条条重做的，成包的、不可靠的和真的差一点，可能比传输层数到的还多
    let extra = total.bytes as i64 - body as i64;
    let overhead = (extra + heads as i64) as f64;
    println!("| 类别 | {unit}几条消息 | 压缩以前 | 消息字节 | 摊到的帧头包头 | 合计 | 占比 |\n|---|---|---|---|---|---|---|");
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|k| std::cmp::Reverse(k.1[2]));
    for (kind, [n, raw, packed]) in kinds {
        let head = overhead * shares[kind] as f64 / sum.max(1) as f64;
        let whole = packed as f64 + head;
        println!("| {kind} | {:.2} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1}% |", n as f64 / over, raw as f64 / over, packed as f64 / over, head / over, whole / over, whole * 100.0 / all.max(1) as f64);
    }
    let count: u64 = table.values().map(|e| e[0]).sum();
    println!("| **合计** | {:.2} |  | {:.1} | {:.1} | **{:.1}** |  |", count as f64 / over, body as f64 / over, overhead / over, all as f64 / over);
    println!("\n帧头包头是量出来的总数，摊到各类是估的，按平均一条消息占几个网络包摊。其中：");
    println!("- 帧头、加密、确认{}：{:.1} 字节（{:.1}%），平均一条消息 {:.1} 字节", if scheme == Scheme::Quic { "" } else { "（不含 TCP）" }, extra as f64 / over, extra as f64 * 100.0 / all.max(1) as f64, extra as f64 / count.max(1) as f64);
    println!("- IP 和 {} 头：{:.1} 字节（{:.1}%），{unit} {:.2} 个网络包{}，平均一个装 {:.1} 条消息", if scheme == Scheme::Quic { "UDP" } else { "TCP" }, heads as f64 / over, share(heads), total.packets as f64 / over, if scheme == Scheme::Quic { "" } else { "（估的）" }, count as f64 / total.packets.max(1) as f64);
    let mut each: Vec<_> = table.iter().collect();
    each.sort_by_key(|k| std::cmp::Reverse(k.1[2]));
    println!("\n字节最多的几种包：");
    for (name, [n, raw, packed]) in each.into_iter().take(12) {
        println!("- `{name}`：{unit} {:.2} 个、{:.1} 字节，平均一个压缩前 {:.0}、压缩后 {:.0}", *n as f64 / over, *packed as f64 / over, *raw as f64 / *n as f64, *packed as f64 / *n as f64);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = || {
        eprintln!("用法：crowd_bench <quic|ws> <seed|noseed> [几个人] [每项几秒] [far,mobs,idle,walk,crowd]");
        ExitCode::from(2)
    };
    let scheme = match args.first().map(String::as_str) {
        Some("quic") => Scheme::Quic,
        Some("ws") => Scheme::Ws,
        _ => return usage(),
    };
    let seed = match args.get(1).map(String::as_str) {
        Some("seed") => true,
        Some("noseed") => false,
        _ => return usage(),
    };
    let number = |i: usize, default: u32| args.get(i).map_or(Some(default), |a| a.parse().ok().filter(|n| *n > 0));
    let (Some(people), Some(seconds)) = (number(2, 100), number(3, 30)) else { return usage() };
    if seed && people < 2 {
        eprintln!("给种子时要量两个人进来，至少 2 个人");
        return ExitCode::from(2);
    }
    let all = "mobs,idle,walk,crowd";
    let scenes: Vec<&str> = args.get(4).map_or(all, String::as_str).split(',').collect();
    let far = scenes == ["far"] && !seed;
    if args.len() > 5 || !far && scenes.iter().any(|s| !all.split(',').any(|a| a == *s)) {
        return usage();
    }
    let Some(jar) = assets::find_jar(None) else {
        eprintln!("找不到官方 jar，原版地形要从里面读");
        return ExitCode::FAILURE;
    };
    let dir = std::env::temp_dir().join(format!("rmc-test-crowd-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let config = format!(
        "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nwhite-list=false\nonline-mode=false\nlevel-seed=42\nview-distance={VIEW}\nspawn-protection=0\nmax-players=200\nallow-flight=true\ndifficulty=peaceful\nrmc-share-seed={seed}\n"
    );
    std::fs::write(dir.join("server.properties"), config).expect("写配置");
    println!("# {} {}，{people} 个人，视距 {VIEW}", args[0], if seed { "给种子" } else { "不给种子（默认）" });
    bench(&dir, jar, scheme, seed, people as usize, seconds, &scenes);
    std::fs::remove_dir_all(&dir).expect("删临时目录");
    ExitCode::SUCCESS
}

fn bench(dir: &std::path::Path, jar: std::path::PathBuf, scheme: Scheme, seed: bool, people: usize, seconds: u32, scenes: &[&str]) {
    let topo = jobs::topology();
    let pools = Arc::new(jobs::build_pools(&topo));
    let setup = WorldSetup { jar: Some(jar), pools: pools.clone(), ..WorldSetup::plain() };
    let mut server = DedicatedServer::start(dir, Tuning { log: false, ..Default::default() }, setup).expect("起服务器");
    server.execute_console("time set noon");
    let net = Net::new(NetConfig::default()).expect("网络");
    let info = Protocols::game(Arc::default()).expect("包表").get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let mut rig = Rig { server, people: Vec::new(), scheme, next: Instant::now(), slowest: Duration::ZERO, late: 0 };
    let quit = AtomicBool::new(false);
    let shared: Mutex<People> = Mutex::default();
    std::thread::scope(|s| {
        // 几个线程替所有人收包，不占服务器的那一刻
        const HANDS: usize = 4;
        for k in 0..HANDS {
            let (shared, quit) = (&shared, &quit);
            s.spawn(move || {
                while !quit.load(Ordering::Relaxed) {
                    let mine: People = shared.lock().unwrap().iter().skip(k).step_by(HANDS).cloned().collect();
                    mine.iter().for_each(|c| c.lock().unwrap().step());
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
        }
        // 出错退出时也要让那几个线程停，不然一直等
        struct Quit<'a>(&'a AtomicBool);
        impl Drop for Quit<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let _quit = Quit(&quit);

        for i in 0..people {
            let (addr, path) = match scheme {
                Scheme::Quic => (rig.server.quic_addr(), ""),
                _ => (rig.server.ws_addr(), "/"),
            };
            let addr = addr.expect("在听");
            let address = Address { scheme, host: addr.ip().to_string(), port: addr.port(), path: path.into() };
            let mut c = Client::connect(&net, address, format!("P{i}"), info.clone(), || rig.tick());
            let start = Instant::now();
            while c.at.is_none() {
                rig.tick();
                c.step();
                assert!(start.elapsed() < Duration::from_secs(120), "进不去");
            }
            if i == 0 {
                alone(&mut rig, &mut c, start, if seed { "服务器开起来以后的第一个人进来" } else { "一个人进来" });
            } else if i == 1 && seed {
                alone(&mut rig, &mut c, start, "指纹算好以后，一个人进来");
            }
            let c = Arc::new(Mutex::new(c));
            rig.people.push(c.clone());
            shared.lock().unwrap().push(c.clone());
            if i == 0 && seed {
                let start = Instant::now();
                while !c.lock().unwrap().offered {
                    rig.tick();
                    assert!(start.elapsed() < Duration::from_secs(120), "指纹一直没算好");
                }
            }
            if i == 0 && !seed && scenes.contains(&"far") {
                far(&mut rig, &c, &pools, seconds);
            }
        }

        let n = (people as f64).sqrt().ceil() as usize;
        let spots: Vec<DVec3> = (0..people).map(|i| DVec3::new((i % n) as f64 * APART + 8.5, 0.0, (i / n) as f64 * APART + 8.5)).collect();
        if scenes.iter().any(|s| !["far", "crowd"].contains(s)) {
            rig.gather(&spots, true);
        }
        if scenes.contains(&"mobs") {
            // 自然生成的动物攒一攒
            (0..600).for_each(|_| rig.tick());
            rig.measure("散开站着，周围是自然生成的动物", seconds, 0..people, |_, _| {});
        }
        if scenes.contains(&"idle") {
            rig.server.execute_console("gamerule spawn_mobs false");
            rig.server.game_mut().mobs.list.clear();
            rig.measure("散开站着，没有生物", seconds, 0..people, |_, _| {});
            rig.server.execute_console("gamerule spawn_mobs true");
        }
        if scenes.contains(&"walk") {
            let walkers = people.min(WALKERS);
            let mut at = spots[..walkers].to_vec();
            for (i, p) in at.iter_mut().enumerate() {
                p.y = rig.ground(p.x, p.z).unwrap_or(200.0);
                rig.put(i, p.x, p.y, p.z);
            }
            // 走到新列一圈一圈地来，要先走一阵才平稳
            let mut stuck = 0u32;
            let mut go = |rig: &mut Rig, t: u32| {
                for (i, p) in at.iter_mut().enumerate() {
                    let x = p.x + STEP;
                    // 前面的还没加载就等着，真的玩家也走不过去
                    let Some(y) = rig.ground(x, p.z) else {
                        stuck += 1;
                        continue;
                    };
                    (p.x, p.y) = (x, y);
                    rig.people[i].lock().unwrap().walk(*p, -90.0 + (t as f32 * 0.05).sin() * 20.0, true);
                }
            };
            (0..200).for_each(|t| {
                go(&mut rig, t);
                rig.tick();
            });
            rig.measure("散开，各自往没去过的地方直走", seconds, 0..walkers, |r, t| go(r, t + 200));
            let deltas = rig.people.iter().any(|c| c.lock().unwrap().table.keys().any(|k| k.contains("level_chunk_delta")));
            assert_eq!(deltas, seed, "给种子才会只发改动");
            let far: f64 = at.iter().zip(&spots).map(|(a, b)| a.x - b.x).sum::<f64>() / walkers as f64;
            let really = (0..walkers).map(|i| rig.on(&format!("P{i}"), |g| g.player.pos.x)).zip(&spots).map(|(x, b)| x - b.x).sum::<f64>() / walkers as f64;
            println!("\n平均走了 {far:.0} 格（服务器那边 {really:.0} 格），等地形一共 {stuck} 人次。");
        }
        if scenes.contains(&"crowd") {
            // 都在 48 格见方里，彼此看得见；各自绕小圈走
            let center = DVec3::new(8.5, 0.0, 8.5);
            let home: Vec<DVec3> = (0..people).map(|i| center + DVec3::new((i % n) as f64 * 48.0 / n as f64, 0.0, (i / n) as f64 * 48.0 / n as f64)).collect();
            rig.gather(&home, false);
            rig.measure("都在一起，彼此看得见，都在走", seconds, 0..people, |rig, t| {
                for (i, h) in home.iter().enumerate() {
                    let turn = t as f64 * STEP / 4.0 + i as f64;
                    let (x, z) = (h.x + turn.cos() * 4.0, h.z + turn.sin() * 4.0);
                    let Some(y) = rig.ground(x, z) else { continue };
                    rig.people[i].lock().unwrap().walk(DVec3::new(x, y, z), (turn.to_degrees() % 360.0) as f32 - 180.0, true);
                }
            });
        }
    });
}

/// 世界里只有一个人，打开远景：到画满一共多少，再边走边量。
fn far(rig: &mut Rig, c: &Arc<Mutex<Client>>, pools: &Arc<jobs::Pools>, seconds: u32) {
    let (mut view, [mut x, _, z], before) = {
        let mut c = c.lock().unwrap();
        c.table.clear();
        (Far::new(&mut c, pools), c.at.expect("在世界里").1, c.total())
    };
    let (start, mut quiet) = (Instant::now(), 0);
    // 连着一秒没有缺的才算画满
    while quiet < 20 {
        view.frame(&mut c.lock().unwrap(), x, z);
        rig.tick();
        quiet = if view.lod.settled() && view.lod.idle() { quiet + 1 } else { 0 };
        assert!(start.elapsed() < Duration::from_secs(300), "远景一直没画满");
    }
    {
        let c = c.lock().unwrap();
        let now = c.total();
        println!("\n## 一个人打开远景（{LEVELS} 级，画到 {:.0} 格），到画满\n\n用了 {:.1} 秒。\n", world::lod::radius(view.lod.base, LEVELS), start.elapsed().as_secs_f64());
        report(&c.table, Total { bytes: now.bytes - before.bytes, packets: now.packets - before.packets }, rig.scheme, 1.0, "一共");
    }
    let y = rig.ground(x, z).expect("加载了");
    rig.put(0, x, y, z);
    (0..20).for_each(|_| rig.tick());
    rig.measure("一个人开着远景，往没去过的地方直走", seconds, 0..1, |rig, _| {
        let mut c = c.lock().unwrap();
        if let Some(y) = rig.ground(x + STEP, z) {
            x += STEP;
            c.walk(DVec3::new(x, y, z), -90.0, true);
        }
        view.frame(&mut c, x, z);
    });
    c.lock().unwrap().sketches = None;
}

/// 一个人进来，到视野里的列都到齐：一共收了多少。
fn alone(rig: &mut Rig, c: &mut Client, start: Instant, what: &str) {
    loop {
        rig.tick();
        c.step();
        let Some((_, [x, _, z])) = c.at else { continue };
        let want = View { center: ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4), radius: VIEW };
        if want.columns().all(|k| c.columns.contains(&k)) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(300), "区块一直没到齐");
    }
    println!("\n## {what}，到视野填满\n\n进了游戏以后用了 {:.1} 秒，{} 列。登录和配置的包算在\"传输层\"里。\n", start.elapsed().as_secs_f64(), c.columns.len());
    report(&c.table, c.total(), rig.scheme, 1.0, "一共");
}
