//! 场景测试：声音、粒子和别的一次性表现走包，服务端这一半（openspec 变更 net-effects，`specs/net-effects/spec.md`）：
//! 发哪种包、发给多远的人、读不出来的怎样。客户端拿到什么、怎么放在 `crates/client/src/scenario_net_effects.rs`。

use game::access::{EditWorld, edit};
use game::guns::shoot::Flying;
use game::show::{DESTROY_BLOCK, POTION_SPLASH};
use game::{Action, Game, NoHost, Particle, Show, Source, Ticked};
use glam::{DVec3, IVec3};
use net::Bytes;
use protocol::game::block::ClientboundBlockEvent;
use protocol::game::chat::ServerboundChatCommand;
use protocol::game::level::{ClientboundExplode, ClientboundLevelEvent, ClientboundLevelParticles, ClientboundSound};
use protocol::game::misc::ClientboundStopSound;
use protocol::game::show::ClientboundShow;
use protocol::game::types::{SoundHolder, SoundSource};
use protocol::{ClientConnection, ClientEvent, GameProfile, Received};
use server::effects::{Effect, read};
use server::{EmbeddedHooks, Server};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::item::Stack;
use sim::level::Event;
use sim::particle::ParticleCmd;
use sim::player::GameMode;
use sim::player::parkour::Fx;
use sim::uses::Menu;
use std::any::Any;
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;
use world::blocks::{DIR_NAMES, reg};
use world::{AIR, BlockId, Identifier, STONE};

/// 玩家的脚。远近从这里量。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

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

/// 单人世界，玩家站在平地上不动。
struct Single {
    g: Game,
    w: Flat,
    s: Server,
    c: ClientConnection,
}

impl Single {
    fn new() -> Single {
        let mut g = Game::new(FEET, GameMode::Creative);
        g.allow_commands = true;
        let (s, c) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
        let mut a = Single { g, w: Flat::default(), s, c };
        a.received();
        a
    }

    fn set(&mut self, pos: IVec3, name: &str) -> BlockId {
        let id = reg().default_of(name).unwrap_or_else(|| panic!("应有方块 {name}"));
        self.w.apply(&[(pos.to_array(), id)]);
        id
    }

    /// 走一刻，返回客户端收到的。
    fn tick(&mut self) -> Vec<Received> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        let mut t = self.g.tick(&mut self.w, &mut NoHost::default());
        assert!(t.ran, "前提：世界走了");
        assert!(self.g.player.pos.distance(FEET) < 0.01, "前提：玩家没动，在 {}", self.g.player.pos);
        self.s.chat(&mut self.g);
        self.effects(&mut t);
        self.s.send(&mut self.g);
        self.received()
    }

    fn effects(&mut self, t: &mut Ticked) {
        let w = &self.w;
        self.s.effects(&mut self.g, Some(t), &|p| w.block(p.x, p.y, p.z));
    }

    /// 权威一侧这一刻交出这些表现，返回客户端收到的。
    fn show(&mut self, shows: Vec<Show>) -> Vec<Received> {
        assert_eq!(self.g.player.pos, FEET, "前提：玩家在原地");
        self.effects(&mut Ticked { shows, ran: true, ..Default::default() });
        self.received()
    }

    /// 下一刻里执行一条命令（不带 `/`），返回收到的。
    fn command(&mut self, command: &str) -> Vec<Received> {
        self.c.send(ServerboundChatCommand { command: command.into() }).unwrap_or_else(|e| panic!("命令发不出去：{e:?}"));
        self.tick()
    }

    /// 服务端直接发这个包，返回客户端收到的那一个。
    fn deliver<T: Any + Send + Sync>(&mut self, packet: T) -> Received {
        self.s.players[0].connection.send(packet).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        let mut list = self.received();
        assert_eq!(list.len(), 1, "前提：正好收到发的那一个：{list:?}");
        list.remove(0)
    }

    fn received(&mut self) -> Vec<Received> {
        self.c.tick(&mut ());
        let mut out = Vec::new();
        self.c.process(&mut out, |out: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => out.push(p),
            ClientEvent::Bundle(all) => out.extend(all),
            ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
            _ => {}
        });
        out
    }
}

fn all<T: Any>(list: &[Received]) -> Vec<&T> {
    list.iter().filter_map(|p| p.get()).collect()
}

fn name(p: &ClientboundSound) -> &'static str {
    match &p.sound {
        SoundHolder::Direct { location, .. } => location.as_str(),
        other => panic!("声音要写名字：{other:?}"),
    }
}

/// 收到的声音里名字带 `part` 的。
fn sounds<'a>(list: &'a [Received], part: &str) -> Vec<&'a ClientboundSound> {
    all::<ClientboundSound>(list).into_iter().filter(|p| name(p).contains(part)).collect()
}

fn east(distance: f64) -> DVec3 {
    FEET + DVec3::X * distance
}

fn noise(source: Source, distance: f64, volume: f32) -> Show {
    Show::Sound { sound: "block.anvil.land".into(), source, pos: east(distance), volume, pitch: 1.0, spread: 0.0 }
}

fn broken(distance: i32) -> Show {
    Show::LevelEvent { event: DESTROY_BLOCK, pos: IVec3::new(distance, 64, 0).as_dvec3() + 0.5, data: STONE }
}

// ---------------- 世界的表现走下行包 ----------------

// net-effects / 世界的表现走下行包 / 挖掉一个方块（发的是什么包；客户端拿到什么在 client 测）
#[test]
fn 挖掉一个方块() {
    let mut a = Single::new();
    let pos = IVec3::new(-3, 64, 5);
    let id = a.set(pos, "oak_planks");
    edit(&mut a.w, &mut a.g.lv, |e| e.destroy(pos, id, None, true));
    assert_eq!(a.w.block(pos.x, pos.y, pos.z), AIR, "前提：方块碎了");

    let list = a.tick();
    let got: Vec<_> = all::<ClientboundLevelEvent>(&list).iter().map(|p| (p.ty, p.pos, p.data)).collect();
    assert_eq!(got, [(2001, pos.to_array(), id as i32)]);
    assert!(all::<ClientboundLevelEvent>(&a.tick()).is_empty(), "下一刻不再发一遍");
}

static TRAILS: LazyLock<Vec<String>> = LazyLock::new(|| vec!["grenade_trail".to_string()]);

/// 原版没有对应包的，每种一件，都在玩家身边。
fn own() -> Vec<Show> {
    let (a, b, at) = (east(2.0), DVec3::new(0.5, 0.25, -1.0), IVec3::new(2, 64, 1));
    let shot = game::guns::data::data().defs.iter().find(|d| d.shot.is_some()).expect("前提：有会飞的");
    vec![
        Show::Survey { pos: at },
        Show::Crash { wood: vec![(a, STONE)], leaves: vec![(a, STONE)] },
        Show::Trail { pos: a, vel: b },
        Show::Firework { pos: a, vel: b, tag: 0 },
        Show::Flip { pos: at, i: 1 },
        Show::Tap { pos: at },
        Show::Flushed { pos: a, stack: Stack::named("diamond", 2).expect("应有钻石") },
        Show::Bounce { pos: a, high: true },
        Show::Parkour(Fx::EndRod { pos: a, v: b }),
        Show::GunHit { off: false, muzzle: a, at: east(9.0), effects: vec!["tracer"] },
        Show::Burst { name: "blood", pos: a, size: 3.0 },
        Show::Smoke { trails: &TRAILS, from: (a, b), to: (east(3.0), b) },
        Show::Rumble { pos: a, power: 3.0 },
        Show::Launch(Flying { id: 1, item: &shot.name, pos: [a, a], vel: b, burning: false }),
    ]
}

// net-effects / 世界的表现走下行包 / 每一种表现都到（需求正文：原版有对应包的用原版的包，没有的用 rust_mc:show）
#[test]
fn 原版有的包用原版的() {
    let mut a = Single::new();
    let (near, at) = (east(2.0), IVec3::new(2, 64, 1));
    let diamond = reg().item("minecraft:diamond").expect("应有钻石");
    let cmd = ParticleCmd { particle: Identifier::parse("minecraft:flame").unwrap(), color: None, scale: 1.0, thing: None, pos: near, count: 3, dist: DVec3::ZERO, speed: 0.0 };
    let vanilla: [(Show, fn(&Received) -> bool); 9] = [
        (noise(Source::Blocks, 2.0, 1.0), Received::is::<ClientboundSound>),
        (Show::StopSound { source: None, sound: None }, Received::is::<ClientboundStopSound>),
        (broken(2), Received::is::<ClientboundLevelEvent>),
        (Show::LevelEvent { event: POTION_SPLASH, pos: near, data: diamond }, Received::is::<ClientboundLevelEvent>),
        (Show::LevelParticles { particle: Particle::Named("happy"), pos: near, dist: DVec3::ZERO, count: 1 }, Received::is::<ClientboundLevelParticles>),
        (Show::Particles(cmd), Received::is::<ClientboundLevelParticles>),
        (Show::Explode { center: near, radius: 1.0, volume: 4.0 }, Received::is::<ClientboundExplode>),
        (Show::Lid { pos: at, open: true }, Received::is::<ClientboundBlockEvent>),
        (Show::Ring { pos: at, dir: 0 }, Received::is::<ClientboundBlockEvent>),
    ];
    for (show, right) in vanilla {
        let what = format!("{show:?}");
        let list = a.show(vec![show]);
        assert!(list.len() == 1 && right(&list[0]), "{what} 收到的是 {list:?}");
    }

    let mut kinds = BTreeSet::new();
    for show in own() {
        let what = format!("{show:?}");
        let list = a.show(vec![show]);
        // 后面可能还跟着一份「现在飞着哪些」
        assert!(!list.is_empty() && list.iter().all(Received::is::<ClientboundShow>), "{what} 收到的是 {list:?}");
        assert!(kinds.insert(all::<ClientboundShow>(&list)[0].kind), "{what} 的种类和别的重了");
    }
    assert_eq!(kinds.len(), 14);
}

// ---------------- 只发给够近的玩家 ----------------

fn distances(list: &[Received]) -> Vec<f64> {
    all::<ClientboundSound>(list).iter().map(|p| p.pos[0] - FEET.x).collect()
}

// net-effects / 只发给够近的玩家 / 声音远近
#[test]
fn 声音远近() {
    let mut a = Single::new();
    let list = a.show(vec![noise(Source::Blocks, 15.0, 1.0), noise(Source::Blocks, 17.0, 1.0), noise(Source::Blocks, 30.0, 2.0)]);
    assert_eq!(distances(&list), [15.0, 30.0]);

    // 音量不到 1 的也传 16 格
    assert_eq!(distances(&a.show(vec![noise(Source::Players, 15.0, 0.25), noise(Source::Players, 17.0, 0.25)])), [15.0]);
    assert_eq!(distances(&a.show(vec![noise(Source::Blocks, 33.0, 2.0)])), [0.0; 0], "音量 2 传 32 格");
}

// net-effects / 只发给够近的玩家 / 声音远近（正好在边上的：照 `PlayerList.broadcast`，距离要小于范围，等于的不发）
#[test]
fn 正好在边上的不发() {
    let mut a = Single::new();
    assert_eq!(distances(&a.show(vec![noise(Source::Blocks, 16.0, 1.0), noise(Source::Blocks, 32.0, 2.0)])), [0.0; 0]);
    assert_eq!(distances(&a.show(vec![noise(Source::Blocks, 15.75, 1.0), noise(Source::Blocks, 31.75, 2.0)])), [15.75, 31.75]);
    let blast = |d| Show::Explode { center: east(d), radius: 3.0, volume: 4.0 };
    assert!(all::<ClientboundExplode>(&a.show(vec![blast(64.0)])).is_empty());
    assert_eq!(all::<ClientboundExplode>(&a.show(vec![blast(63.75)])).len(), 1);
}

// net-effects / 只发给够近的玩家 / 世界事件远近
#[test]
fn 世界事件远近() {
    let mut a = Single::new();
    let list = a.show(vec![broken(63), broken(65)]);
    assert_eq!(all::<ClientboundLevelEvent>(&list).iter().map(|p| p.pos).collect::<Vec<_>>(), [[63, 64, 0]]);
}

// net-effects / 只发给够近的玩家 / 世界事件远近（需求正文：爆炸、方块事件也是 64 格）
#[test]
fn 爆炸和方块事件远近() {
    let mut a = Single::new();
    let blast = |d| Show::Explode { center: east(d), radius: 3.0, volume: 4.0 };
    let list = a.show(vec![blast(63.0), blast(65.0)]);
    assert_eq!(all::<ClientboundExplode>(&list).iter().map(|p| p.center[0] - FEET.x).collect::<Vec<_>>(), [63.0]);

    let cell = |x| IVec3::new(x, 64, 0);
    let list = a.show(vec![Show::Lid { pos: cell(63), open: true }, Show::Lid { pos: cell(65), open: true }, Show::Ring { pos: cell(-62), dir: 0 }, Show::Ring { pos: cell(-65), dir: 0 }]);
    assert_eq!(all::<ClientboundBlockEvent>(&list).iter().map(|p| p.pos[0]).collect::<Vec<_>>(), [63, -62]);
}

// net-effects / 只发给够近的玩家 / 命令放的声音
#[test]
fn 命令放的声音不看远近() {
    let mut a = Single::new();
    assert_eq!(distances(&a.show(vec![noise(Source::Blocks, 100.0, 1.0)])), [0.0; 0], "前提：平常的声音 100 格收不到");
    let list = a.show(vec![noise(Source::Of(5), 100.0, 1.0)]);
    assert_eq!(distances(&list), [100.0]);
    assert_eq!(all::<ClientboundSound>(&list)[0].source, SoundSource::Hostile, "第 5 类是 hostile");

    // 真的执行一次命令。太远的命令自己就不放，所以音量写大
    let list = a.command("playsound minecraft:entity.pig.ambient voice @s ~100 ~ ~ 7 0.5");
    let got: Vec<_> = sounds(&list, "").iter().map(|p| (name(p), p.source, p.pos, p.volume, p.pitch)).collect();
    assert_eq!(got, [("minecraft:entity.pig.ambient", SoundSource::Voice, east(100.0).to_array(), 7.0, 0.5)]);
}

// ---------------- 爆炸 ----------------

fn explode(a: &mut Single, loud: f32) -> Vec<Received> {
    a.g.lv.events.push(Event::Explode { pos: east(10.0), power: 3.0, seen: vec![0.0], loud, by: 0 });
    a.tick()
}

// net-effects / 爆炸 / 普通爆炸
#[test]
fn 普通爆炸() {
    let list = explode(&mut Single::new(), 4.0);
    let got: Vec<_> = all::<ClientboundExplode>(&list).iter().map(|p| (p.center, p.radius, p.play_sound)).collect();
    assert_eq!(got, [(east(10.0).to_array(), 3.0, true)]);
    assert!(sounds(&list, "explode").is_empty(), "爆炸声由这个包带着，不另外发");
}

// net-effects / 爆炸 / 枪的爆炸
#[test]
fn 枪的爆炸() {
    let list = explode(&mut Single::new(), 4.01);
    let got: Vec<_> = sounds(&list, "").iter().map(|p| (name(p), p.pos, p.volume)).collect();
    assert_eq!(got, [("minecraft:entity.generic.explode", east(10.0).to_array(), 4.01)]);
    assert!(all::<ClientboundExplode>(&list).is_empty(), "不发爆炸的包");
    assert!(all::<ClientboundLevelParticles>(&list).is_empty(), "不出烟");
}

// ---------------- 停声音 ----------------

// net-effects / 停声音 / 只写类别
#[test]
fn 停声音() {
    let mut a = Single::new();
    let pig = Identifier::parse("minecraft:entity.pig.ambient").unwrap();
    for (command, source, name) in [
        ("stopsound @s music", Some(SoundSource::Music), None),
        // 需求正文：写了的都带着，没写的空着
        ("stopsound @s", None, None),
        ("stopsound @s * minecraft:entity.pig.ambient", None, Some(pig)),
        ("stopsound @s hostile minecraft:entity.pig.ambient", Some(SoundSource::Hostile), Some(pig)),
    ] {
        let list = a.command(command);
        assert_eq!(all::<ClientboundStopSound>(&list), [&ClientboundStopSound { source, name }], "{command}");
    }
}

// ---------------- 箱盖和钟 ----------------

// net-effects / 箱盖和钟 / 开箱子和敲钟
#[test]
fn 开箱子和敲钟() {
    let mut a = Single::new();
    let (box_at, bell_at) = (IVec3::new(0, 64, 2), IVec3::new(-2, 64, 0));
    let (chest, _) = (a.set(box_at, "chest"), a.set(bell_at, "bell"));
    a.g.open_menu(Menu::Chest(box_at, None), chest, &mut a.w);
    let hit = BlockHit { pos: bell_at, normal: IVec3::X, point: bell_at.as_dvec3() + DVec3::new(0.75, 0.5, 0.5), inside: false };
    a.g.act(Action::UseItemOn { hit }, &mut a.w);

    let list = a.tick();
    let got: Vec<_> = all::<ClientboundBlockEvent>(&list).iter().map(|p| (p.pos, reg().block(p.block).name, p.b0, p.b1 as usize)).collect();
    let from_east = DIR_NAMES.iter().position(|d| *d == "east").unwrap();
    assert_eq!(got, [(box_at.to_array(), "chest", 1, 1), (bell_at.to_array(), "bell", 1, from_east)]);

    a.g.act(Action::ContainerClose { container_id: a.g.menu_id }, &mut a.w);
    let list = a.tick();
    let got: Vec<_> = all::<ClientboundBlockEvent>(&list).iter().map(|p| (p.pos, p.b0, p.b1)).collect();
    assert_eq!(got, [(box_at.to_array(), 1, 0)], "关上时 b1 是 0");
}

// ---------------- 坏的包不影响游戏 ----------------

// net-effects / 坏的包不影响游戏 / 内容不对（读的那一步；客户端照样放后面的在 client 测）
#[test]
fn 读不出来的是错误() {
    let mut a = Single::new();
    let p = a.deliver(ClientboundShow { kind: 9999, data: Bytes::new() });
    assert!(matches!(read(&p), Some(Err(_))), "不认识的种类");

    for show in own() {
        let what = format!("{show:?}");
        let full = all::<ClientboundShow>(&a.show(vec![show]))[0].clone();
        let whole = a.deliver(full.clone());
        assert!(matches!(read(&whole), Some(Ok(Effect::Show(_)))), "前提：{what} 整个的读得出来");
        assert!(full.data.len() >= 2, "前提：{what} 有内容");
        let half = a.deliver(ClientboundShow { kind: full.kind, data: full.data.slice(..full.data.len() / 2) });
        assert!(matches!(read(&half), Some(Err(_))), "{what} 只有一半");
    }

    // 没有这个编号的方块：不能拿去查表
    let list = a.show(vec![Show::Parkour(Fx::Destroy(IVec3::new(1, 64, 1), BlockId::MAX))]);
    assert_eq!(list.len(), 1, "前提：发出来了");
    assert!(matches!(read(&list[0]), Some(Err(_))), "编号超出方块表");

    let list = a.show(vec![noise(Source::Blocks, 2.0, 1.0)]);
    let Some(Ok(Effect::Show(Show::Sound { sound, pos, .. }))) = read(&list[0]) else { panic!("正常的声音照样读得出来") };
    assert_eq!((sound.as_str(), pos), ("block.anvil.land", east(2.0)));
}
