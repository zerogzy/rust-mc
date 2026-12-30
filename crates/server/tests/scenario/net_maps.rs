//! 场景测试：地图的画面和标记走包，服务端这一半（openspec 变更 net-maps，`specs/map-sync/spec.md`）。
//! 客户端收下、画出来在 `crates/client/src/scenario_net_maps.rs`。
//!
//! 两个人都从内存连接进来，刻由测试推进；收到的包照客户端那样拼成一张图，和世界里的比。

use game::access::EditWorld;
use game::{Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::hud::{ClientboundMapItemData, MapDecoration};
use protocol::{ClientConnection, ClientEvent, ClientOptions, HANDSHAKE_VERSION, Protocols, ServerOptions, Uuid};
use server::{EmbeddedHooks, Server};
use sim::Blocks;
use sim::commands::Me;
use sim::item::Stack;
use sim::map::{Map, MapBanner, MarkKind, SIZE};
use sim::player::{GameMode, Player};
use sim::things::Frame;
use std::collections::HashMap;
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId, GRASS, STONE};

/// 最上面一层是草，下面是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let ground = match y {
            ..63 => STONE,
            63 => GRASS,
            _ => AIR,
        };
        self.0.get(&[x, y, z]).copied().unwrap_or(ground)
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// `map_decoration_type` 里的编号。
const PLAYER: u32 = 0;
const FRAME: u32 = 1;
const OFF_MAP: u32 = 6;

struct Person {
    id: u32,
    connection: ClientConnection,
    /// 收到的地图拼起来的样子。
    pixels: Vec<u8>,
    marks: Vec<MapDecoration>,
}

struct Rig {
    g: Game,
    w: Flat,
    s: Server,
    people: Vec<Person>,
    /// 世界里那张图的编号。
    map: u32,
}

impl Rig {
    /// 两个人隔 3 格站着，世界里有一张空的图，谁也没拿。
    fn new() -> Rig {
        let g = Game::new(FEET, GameMode::Survival);
        let s = Server::new(Listener::memory(ServerConfig::new(HANDSHAKE_VERSION)), ServerOptions::default()).expect("服务端应建得起来");
        let mut r = Rig { g, w: Flat::default(), s, people: Vec::new(), map: 0 };
        r.map = r.g.lv.add_map(Map::new(FEET.x, FEET.z, 0));
        for (name, far) in [("P0", 0.0), ("P1", 3.0)] {
            let id = if far == 0.0 {
                r.g.id
            } else {
                let mut p = Someone::new(Me::new(name, Uuid::offline_player(name).0), GameMode::Survival);
                p.player = Player::new(FEET + DVec3::X * far, GameMode::Survival);
                p.spawned = true;
                r.g.join(p)
            };
            let connection = r.connect(name, id);
            r.people.push(Person { id, connection, pixels: vec![0; SIZE * SIZE], marks: Vec::new() });
        }
        r.tick();
        r
    }

    fn connect(&mut self, name: &str, id: u32) -> ClientConnection {
        let connection = self.s.listener().listener().connect_local(ClientConfig::new(HANDSHAKE_VERSION)).expect("内存连接应连得上");
        let mut c = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), ClientOptions::new(name));
        for _ in 0..64 {
            self.s.receive(&mut self.g, &mut EmbeddedHooks);
            drain(&mut c);
            if let Some(p) = self.s.players.iter_mut().find(|p| p.profile.name == name) {
                p.id = Some(id);
                return c;
            }
        }
        panic!("{name} 进不来");
    }

    /// `who` 手里拿着那张图。
    fn give(&mut self, who: usize) {
        let map = Stack::named("filled_map", 1).map(|s| Stack { tag: self.map, ..s });
        assert!(map.is_some(), "前提：物品表里有地图");
        self.on(who, |g| (g.inv.items[0], g.inv.selected) = (map, 0));
    }

    fn on<R>(&mut self, who: usize, f: impl FnOnce(&mut Game) -> R) -> R {
        let id = self.people[who].id;
        self.g.as_player(id, f).expect("在场")
    }

    /// 走一刻，返回每个人收到的地图的包，也拼进各人的那份。
    fn tick(&mut self) -> Vec<Vec<ClientboundMapItemData>> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        assert!(round.ran, "前提：世界走了");
        self.s.send(&mut self.g);
        let map = self.map as i32;
        let locked = self.g.lv.map(self.map).expect("图还在").locked;
        let one = |p: &mut Person| {
            let list = drain(&mut p.connection);
            for m in &list {
                assert_eq!((m.map_id, m.scale, m.locked), (map, 0, locked));
                if let Some(d) = &m.decorations {
                    p.marks.clone_from(d);
                }
                if let Some(c) = &m.color_patch {
                    for (i, color) in c.map_colors.iter().enumerate() {
                        let (x, y) = (i % c.width as usize + c.start_x as usize, i / c.width as usize + c.start_y as usize);
                        p.pixels[y * SIZE + x] = *color;
                    }
                }
            }
            list
        };
        self.people.iter_mut().map(one).collect()
    }

    /// 走几刻，收到的接在一起。
    fn ticks(&mut self, n: usize) -> Vec<Vec<ClientboundMapItemData>> {
        let mut out = vec![Vec::new(); self.people.len()];
        for _ in 0..n {
            for (all, new) in out.iter_mut().zip(self.tick()) {
                all.extend(new);
            }
        }
        out
    }

    /// 从那张图锁出一张新的，和从制图台的结果格拿走一样。返回新的编号。
    #[track_caller]
    fn lock(&mut self) -> u32 {
        let mut s = Stack::named("filled_map", 1).map(|s| Stack { tag: self.map | sim::rules::LOCK, ..s });
        self.g.lv.settle_map(&mut s);
        let new = s.expect("地图还在").tag;
        assert_ne!(new, self.map, "应是新的一张");
        let of = |id| self.g.lv.map(id).expect("应有这张图");
        assert!(of(new).locked && !of(self.map).locked, "新的锁住，原来的没有");
        assert!(of(new).pixels == of(self.map).pixels, "画面一样");
        new
    }

    /// 图上 (x, z) 这一格的颜色（图的中心是 (0, 0)）。
    fn pixel(&self, id: u32, x: usize, z: usize) -> u8 {
        self.g.lv.map(id).expect("应有这张图").pixels[(z + 64) * SIZE + x + 64]
    }

    #[track_caller]
    fn same(&self, who: usize) {
        let there = &self.g.lv.map(self.map).expect("图还在").pixels;
        let wrong = there.iter().zip(&self.people[who].pixels).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{who} 号的图有 {wrong} 个像素和服务端不一样");
    }

    /// 标记的种类、位置，排好序。
    fn marks(&self, who: usize) -> Vec<(u32, i8, i8)> {
        let mut m: Vec<_> = self.people[who].marks.iter().map(|m| (m.ty, m.x, m.y)).collect();
        m.sort();
        m
    }
}

fn drain(c: &mut ClientConnection) -> Vec<ClientboundMapItemData> {
    c.tick(&mut ());
    let mut out = Vec::new();
    c.process(&mut out, |out: &mut Vec<ClientboundMapItemData>, e| {
        let all = match e {
            ClientEvent::Packet(p) => vec![p],
            ClientEvent::Bundle(all) => all,
            ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
            _ => Vec::new(),
        };
        out.extend(all.iter().filter_map(|p| p.get::<ClientboundMapItemData>()).cloned());
    });
    out
}

// map-sync / 地图的画面由包更新 / 拿出一张地图；没有变就不发；只发改过的一块
#[test]
fn 画面跟着服务端() {
    let mut r = Rig::new();
    r.give(0);
    let got = r.ticks(20);
    let first = got[0][0].color_patch.as_ref().expect("头一个包有画面");
    assert_eq!((first.start_x, first.start_y, first.width, first.height), (0, 0, 128, 128), "头一次是整张");
    r.same(0);
    assert!(r.people[0].pixels.iter().filter(|p| **p != 0).count() > 128 * 100, "前提：画满了");
    assert!(got[1].is_empty(), "没带着的人不发");

    assert!(r.ticks(20)[0].is_empty(), "没有变就不发");

    // 图的中心是 (0, 0)：(5, 7) 那一格在 (69, 71)
    r.w.apply(&[([5, 63, 7], reg().default_of("water").expect("应有水"))]);
    let got = r.ticks(20);
    assert!(!got[0].is_empty(), "改了要发");
    for p in &got[0] {
        let c = p.color_patch.as_ref().expect("只有画面变了");
        assert!((c.width as usize) * (c.height as usize) <= 4, "只该盖住变了的：{}×{}", c.width, c.height);
    }
    r.same(0);
    assert_eq!(r.people[0].pixels[71 * SIZE + 69] >> 2, 12, "那一格是水的颜色");
}

// map-sync / 锁住的地图 / 锁住以后不画
// 要是照画，(5, 7) 那一格会变成水：同一格、同样的刻数，没锁的在「原来那张照画」里变了
#[test]
fn 锁住以后不画() {
    let mut r = Rig::new();
    r.give(0);
    r.ticks(20);
    r.map = r.lock();
    let before = r.g.lv.map(r.map).unwrap().pixels.clone();
    assert!(before.iter().any(|p| *p != 0), "前提：画过");
    r.people[0].pixels.fill(0);
    r.give(0);
    r.w.apply(&[([5, 63, 7], reg().default_of("water").expect("应有水"))]);
    let got = r.ticks(20);
    let first = got[0].first().expect("拿到新的一张，应发来");
    assert!(first.color_patch.is_some(), "前提：头一个包有画面");
    assert!(got[0].iter().all(|p| p.locked), "包里的 locked 应是真");
    assert!(r.g.lv.map(r.map).unwrap().pixels == before, "一个像素也不该变");
    r.same(0);
    assert_eq!(r.marks(0), [(PLAYER, 1, 1)]);

    r.on(0, |g| g.player.pos.x = 3.5);
    r.ticks(6);
    assert_eq!(r.marks(0), [(PLAYER, 7, 1)], "标记跟着人走");
    assert!(r.g.lv.map(r.map).unwrap().pixels == before, "走动了也不画");
}

// map-sync / 锁住的地图 / 原来那张照画
#[test]
fn 原来那张照画() {
    let mut r = Rig::new();
    r.give(0);
    r.ticks(20);
    let locked = r.lock();
    let was = r.pixel(locked, 5, 7);
    assert_ne!(was >> 2, 12, "前提：这一格原来不是水");
    r.w.apply(&[([5, 63, 7], reg().default_of("water").expect("应有水"))]);
    r.ticks(20);
    assert_eq!(r.pixel(r.map, 5, 7) >> 2, 12, "拿着的是原来那张，应画成水");
    assert_eq!(r.pixel(locked, 5, 7), was, "锁住的不变");
    r.same(0);
}

// map-sync / 锁住的地图：需求里的"图上的旗帜标记不再检查"和"展示框的标记照常"
#[test]
fn 锁住的旗帜不检查展示框照常() {
    let red = MarkKind::RedBanner as u32;
    let mut r = Rig::new();
    r.give(0);
    r.ticks(20);
    // 世界里没有这面旗：没锁的画到那里就去掉
    r.g.lv.maps[0].banners = vec![MapBanner { pos: IVec3::new(9, 64, 9), color: 14, name: Default::default() }];
    let locked = r.lock();
    r.ticks(20);
    assert_eq!(r.g.lv.map(r.map).unwrap().banners, [], "前提：没锁的那张上去掉了");
    r.map = locked;
    r.people[0].pixels.fill(0);
    r.give(0);
    r.ticks(20);
    assert_eq!(r.g.lv.map(locked).unwrap().banners.len(), 1, "锁住的还留着");

    let item = r.on(0, |g| g.inv.items[0].take());
    let (pos, dir) = (IVec3::new(3, 65, 5), 1);
    r.w.apply(&[((pos - sim::place::vec(dir)).to_array(), STONE)]);
    r.g.lv.frames.push(Frame { pos, dir, glow: false, item, rot: 0 });
    r.ticks(10);
    let marks: Vec<_> = r.marks(1).iter().map(|m| m.0).collect();
    assert_eq!(marks, [FRAME, red], "墙上的那张：展示框和旗帜的标记都在");
}

// map-sync / 地图的画面由包更新 / 墙上的地图
// map-sync / 地图的标记由包更新 / 展示框里只画展示框的标记（服务端这一半：标记里有框）
#[test]
fn 墙上的地图大家都有() {
    let mut r = Rig::new();
    r.give(0);
    r.ticks(20);
    let item = r.on(0, |g| g.inv.items[0].take());
    // 背后要有实心的方块，不然框自己掉下来
    let (pos, dir) = (IVec3::new(3, 65, 5), 1);
    r.w.apply(&[((pos - sim::place::vec(dir)).to_array(), STONE)]);
    r.g.lv.frames.push(Frame { pos, dir, glow: false, item, rot: 0 });
    r.ticks(10);
    assert_eq!(r.g.lv.frames.len(), 1, "前提：框还挂着");
    for who in [0, 1] {
        r.same(who);
    }
    assert_eq!(r.marks(1), [(FRAME, 6, 10)], "头一次看到的人，标记跟着整张图一起来");
    // 拿过它的人照原版（`HoldingPlayer.nextUpdatePacket` 的 `tick++ % 5`）看到第五次才发，展示框 10 刻看一次
    r.ticks(40);
    assert_eq!(r.marks(0), [(FRAME, 6, 10)], "拿过它的人 50 刻以内也换成了展示框的标记");
}

// map-sync / 地图的标记由包更新：后面的画在上面，次序是旗帜、展示框、人
#[test]
fn 标记的次序() {
    let mut r = Rig::new();
    r.give(0);
    r.ticks(5);
    let item = r.on(0, |g| g.inv.items[0].clone());
    let (pos, dir) = (IVec3::new(3, 65, 5), 1);
    r.w.apply(&[((pos - sim::place::vec(dir)).to_array(), STONE)]);
    r.g.lv.frames.push(Frame { pos, dir, glow: false, item, rot: 0 });
    let red = MarkKind::RedBanner as u32;
    let mut all = 0;
    for i in 0..40 {
        // 这里没装旗帜的模组，画到那一列时标记会去掉，所以每刻重新放上
        r.g.lv.maps[0].banners = vec![MapBanner { pos: IVec3::new(9, 64, 9), color: 14, name: Default::default() }];
        // 走动着，标记才会一直重发
        r.on(0, |g| g.player.pos.x = 0.5 + 0.5 * i as f64);
        for p in r.tick().swap_remove(0) {
            let Some(d) = p.decorations else { continue };
            let kinds: Vec<_> = d.iter().map(|m| m.ty).collect();
            if kinds.len() == 3 {
                assert_eq!(kinds, [red, FRAME, PLAYER]);
                all += 1;
            }
        }
    }
    assert!(all > 0, "前提：有三种标记都在的包");
}

// map-sync / 地图的标记由包更新 / 两个人带着同一张图
#[test]
fn 两个人的标记() {
    let mut r = Rig::new();
    r.give(0);
    r.give(1);
    r.ticks(20);
    // 0.5 × 2 + 0.5 截断是 1；3.5 是 7
    for who in [0, 1] {
        assert_eq!(r.marks(who), [(PLAYER, 1, 1), (PLAYER, 7, 1)], "{who} 号");
    }
    let mut sent = 0;
    for i in 1..=20 {
        r.on(1, |g| g.player.pos.x = 3.5 + 0.5 * i as f64);
        sent += r.tick()[0].iter().filter(|p| p.decorations.is_some()).count();
    }
    assert!((3..=5).contains(&sent), "20 刻里带标记的包有 {sent} 个");
    r.ticks(5);
    for who in [0, 1] {
        assert_eq!(r.marks(who), [(PLAYER, 1, 1), (PLAYER, 27, 1)], "{who} 号看到走的人跟着往东");
    }
}

// map-sync / 地图的标记由包更新 / 走出图外
#[test]
fn 走出图外() {
    let mut r = Rig::new();
    r.give(0);
    r.ticks(6);
    assert_eq!(r.marks(0), [(PLAYER, 1, 1)]);
    r.on(0, |g| g.player.pos.x = 164.5);
    r.ticks(6);
    assert_eq!(r.marks(0), [(OFF_MAP, 127, 1)], "图外 100 格在边上");
    r.on(0, |g| g.player.pos.x = 464.5);
    r.ticks(6);
    assert_eq!(r.marks(0), [], "太远了没有");
}
