//! 场景测试：别人动手和走路的声音、碎屑、裂纹，服务端这一半（openspec 变更 net-block-effects，`specs/net-effects/spec.md`）。
//! 客户端怎么放、裂纹怎么记在 `crates/client/src/scenario_net_block_effects.rs`。
//!
//! 几个人都从内存连接进来，刻由测试推进；挖和放是客户端发的包。

use game::access::EditWorld;
use game::{Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::level::{ClientboundLevelEvent, ClientboundSound};
use protocol::game::misc::ClientboundBlockDestruction;
use protocol::game::player::{PlayerActionAction, ServerboundPlayerAction, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand, SoundHolder};
use protocol::{ClientConnection, ClientEvent, ClientOptions, HANDSHAKE_VERSION, Protocols, Received, ServerOptions, Uuid};
use server::sync::entity::{Class, wire};
use server::{EmbeddedHooks, Server};
use sim::Blocks;
use sim::commands::Me;
use sim::item::Stack;
use sim::player::{GameMode, Player};
use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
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
}

/// 动手的那个人的脚。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 动手的那一格，够得着，也不挡着人。
const AT: IVec3 = IVec3::new(1, 64, 1);

struct Person {
    id: u32,
    connection: ClientConnection,
}

/// 0 号动手，别的看着。都是生存。
struct Rig {
    g: Game,
    w: Flat,
    s: Server,
    people: Vec<Person>,
}

impl Rig {
    /// `others` = 别的人站在离 0 号多远的地方（往 +X）。
    fn new(others: &[f64]) -> Rig {
        let g = Game::new(FEET, GameMode::Survival);
        let s = Server::new(Listener::memory(ServerConfig::new(HANDSHAKE_VERSION)), ServerOptions::default()).expect("服务端应建得起来");
        let mut r = Rig { g, w: Flat::default(), s, people: Vec::new() };
        for (i, far) in std::iter::once(&0.0).chain(others).enumerate() {
            let name = format!("P{i}");
            let id = if i == 0 { r.g.id } else { r.join(&name, FEET + DVec3::X * *far) };
            let connection = r.connect(&name, id);
            r.people.push(Person { id, connection });
        }
        // 进来那几下发的不算
        r.tick(|_| {});
        r
    }

    fn join(&mut self, name: &str, pos: DVec3) -> u32 {
        let mut p = Someone::new(Me::new(name, Uuid::offline_player(name).0), GameMode::Survival);
        p.player = Player::new(pos, GameMode::Survival);
        p.spawned = true;
        self.g.join(p)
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

    fn set(&mut self, pos: IVec3, name: &str) -> BlockId {
        let id = reg().default_of(name).unwrap_or_else(|| panic!("应有方块 {name}"));
        self.w.apply(&[(pos.to_array(), id)]);
        id
    }

    /// 走一刻，返回每个人收到的。`moved` 在走完、发出去之前跑，挪人用。
    fn tick(&mut self, moved: impl FnOnce(&mut Game)) -> Vec<Vec<Received>> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        let mut round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        assert!(round.ran, "前提：世界走了");
        moved(&mut self.g);
        self.s.effects_of(&mut self.g, &mut round, &self.w);
        self.people.iter_mut().map(|p| drain(&mut p.connection)).collect()
    }

    /// 走几刻，收到的接在一起。
    fn ticks(&mut self, n: usize) -> Vec<Vec<Received>> {
        let mut out: Vec<Vec<Received>> = self.people.iter().map(|_| Vec::new()).collect();
        for _ in 0..n {
            for (all, new) in out.iter_mut().zip(self.tick(|_| {})) {
                all.extend(new);
            }
        }
        out
    }

    fn dig(&mut self, who: usize, action: PlayerActionAction, pos: IVec3) {
        let packet = ServerboundPlayerAction { action, pos: pos.to_array(), direction: Direction::West, sequence: 1 };
        self.people[who].connection.send(packet).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    }

    /// 0 号把一块石头放在 [`AT`]。
    fn place(&mut self) -> Vec<Vec<Received>> {
        self.g.inv.items[0] = Stack::named("stone", 1);
        let block = AT - IVec3::Y;
        let location = (block.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)).to_array();
        let hit_result = BlockHitResult { block_pos: block.to_array(), direction: Direction::Up, location, inside: false, world_border_hit: false };
        self.people[0].connection.send(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence: 1 }).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
        let got = self.ticks(2);
        assert_eq!(self.w.block(AT.x, AT.y, AT.z), STONE, "前提：放上了");
        got
    }
}

fn drain(c: &mut ClientConnection) -> Vec<Received> {
    c.tick(&mut ());
    let mut out = Vec::new();
    c.process(&mut out, |out: &mut Vec<Received>, e| match e {
        ClientEvent::Packet(p) => out.push(p),
        ClientEvent::Bundle(all) => out.extend(all),
        ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
        _ => {}
    });
    out
}

fn all<T: Any>(list: &[Received]) -> Vec<&T> {
    list.iter().filter_map(|p| p.get()).collect()
}

/// 名字里带 `part` 的声音：名字和位置。
fn sounds(list: &[Received], part: &str) -> Vec<(String, [f64; 3])> {
    let name = |p: &ClientboundSound| match &p.sound {
        SoundHolder::Direct { location, .. } => location.as_str().to_string(),
        other => panic!("声音要写名字：{other:?}"),
    };
    all::<ClientboundSound>(list).into_iter().map(|p| (name(p), p.pos)).filter(|s| s.0.contains(part)).collect()
}

/// 裂纹：谁、哪一格、第几阶段。
fn cracks(list: &[Received]) -> Vec<(i32, [i32; 3], u8)> {
    all::<ClientboundBlockDestruction>(list).into_iter().map(|p| (p.id, p.pos, p.progress)).collect()
}

// ---------------- 别人动手的声音 ----------------

// net-effects / 别人动手的声音 / 旁边的人放方块；离得远
#[test]
fn 放方块只有旁边的人收到() {
    let mut r = Rig::new(&[5.0, 40.0]);
    let got = r.place();
    let [mine, near, far] = &got[..] else { panic!("三个人") };
    assert_eq!(sounds(near, "place"), [("minecraft:block.stone.place".to_string(), (AT.as_dvec3() + 0.5).to_array())]);
    assert_eq!(sounds(mine, "place"), [], "放的人自己放过了");
    assert_eq!(sounds(far, "place"), [], "40 格外听不到");
}

// net-effects / 别人动手的声音 / 旁边的人走路
#[test]
fn 走路只有旁边的人听到() {
    for crouching in [false, true] {
        let mut r = Rig::new(&[5.0]);
        for x in -1..8 {
            r.set(IVec3::new(x, 63, 0), "grass_block");
        }
        r.tick(|_| {});
        let (mut mine, mut near) = (Vec::new(), Vec::new());
        for i in 1..=20 {
            let got = r.tick(|g| {
                g.player.pos = FEET + DVec3::X * 0.25 * i as f64;
                (g.player.on_ground, g.player.crouching) = (true, crouching);
            });
            mine.extend(sounds(&got[0], "step"));
            near.extend(sounds(&got[1], "step"));
        }
        assert_eq!(mine, [], "走的人自己放过了");
        if crouching {
            assert_eq!(near, [], "潜行没有脚步声");
        } else {
            // 5 格 × 0.6，每满 1 响一次
            assert!((2..=3).contains(&near.len()), "响了 {} 次", near.len());
            assert!(near.iter().all(|s| s.0 == "minecraft:block.grass.step"), "{near:?}");
        }
    }
}

// ---------------- 挖掘中的碎屑和敲击声 ----------------

// net-effects / 挖掘中的碎屑和敲击声 / 挖一块石头
#[test]
fn 挖石头两个人都收到碎屑() {
    let mut r = Rig::new(&[2.0]);
    r.set(AT, "stone");
    r.dig(0, PlayerActionAction::StartDestroyBlock, AT);
    for (who, list) in r.ticks(8).iter().enumerate() {
        let got: Vec<_> = all::<ClientboundLevelEvent>(list).iter().map(|p| (p.ty, p.pos, p.data)).collect();
        // 西面是 4（Direction.values）
        let want: Vec<_> = (1..=8).map(|n| (if n % 4 == 0 { 2020 } else { 2019 }, AT.to_array(), 4)).collect();
        assert_eq!(got, want, "{who} 号");
    }
}

// ---------------- 别人挖的裂纹 ----------------

// net-effects / 别人挖的裂纹 / 看别人挖
#[test]
fn 裂纹一级级变大停手就没有() {
    let mut r = Rig::new(&[2.0, 40.0]);
    r.set(AT, "dirt");
    r.dig(0, PlayerActionAction::StartDestroyBlock, AT);
    let got = r.ticks(8);
    let id = wire(Class::Player, r.people[0].id);
    let near = cracks(&got[1]);
    assert!(near.iter().all(|c| (c.0, c.1) == (id, AT.to_array())), "{near:?}");
    let stages: Vec<u8> = near.iter().map(|c| c.2).collect();
    assert!(stages.windows(2).all(|w| w[0] < w[1]), "变了才发，越来越大：{stages:?}");
    // 徒手挖泥土 15 刻，8 刻过了一半
    assert!((5..=6).contains(stages.last().expect("有裂纹")), "{stages:?}");

    r.dig(0, PlayerActionAction::AbortDestroyBlock, AT);
    let after = r.ticks(3);
    assert_eq!(cracks(&after[1]), [(id, AT.to_array(), 255)], "停手清掉，只发一次");
    for list in [&got[0], &after[0], &got[2], &after[2]] {
        assert_eq!(cracks(list), [], "自己的、40 格外的不发");
    }
}

// net-effects / 别人挖的裂纹：换一格、挖掉时清掉旧的
#[test]
fn 换一格清掉旧的() {
    let mut r = Rig::new(&[2.0]);
    let other = AT + IVec3::Y;
    r.set(AT, "dirt");
    r.set(other, "dirt");
    let id = wire(Class::Player, r.people[0].id);
    r.dig(0, PlayerActionAction::StartDestroyBlock, AT);
    r.ticks(4);
    r.dig(0, PlayerActionAction::StartDestroyBlock, other);
    let near = cracks(&r.ticks(1)[1]);
    assert_eq!(near[0], (id, AT.to_array(), 255), "先清旧的：{near:?}");
    assert!(near[1..].iter().all(|c| c.1 == other.to_array() && c.2 < 10) && near.len() == 2, "再说新的：{near:?}");

    r.ticks(14);
    r.dig(0, PlayerActionAction::StopDestroyBlock, other);
    let near = cracks(&r.ticks(2)[1]);
    assert_eq!(r.w.block(other.x, other.y, other.z), AIR, "前提：挖掉了");
    assert_eq!(near.last(), Some(&(id, other.to_array(), 255)), "挖掉了就清掉");
}

// net-effects / 别人挖的裂纹 / 两个人各挖一格（发的这一半）
#[test]
fn 两个人各挖一格() {
    let mut r = Rig::new(&[2.0, 4.0]);
    let other = IVec3::new(3, 64, 1);
    r.set(AT, "dirt");
    r.set(other, "dirt");
    r.dig(0, PlayerActionAction::StartDestroyBlock, AT);
    r.dig(1, PlayerActionAction::StartDestroyBlock, other);
    let got = cracks(&r.ticks(4)[2]);
    for (who, pos) in [(0, AT), (1, other)] {
        let id = wire(Class::Player, r.people[who].id);
        assert!(got.iter().any(|c| (c.0, c.1) == (id, pos.to_array())), "{who} 号的裂纹：{got:?}");
    }
}
