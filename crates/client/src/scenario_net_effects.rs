//! 场景测试：声音、粒子和别的一次性表现走包，单人的客户端这一侧（openspec 变更 net-effects，`specs/net-effects/spec.md`）。
//! 发哪种包、发给多远的人在 `crates/server/tests/scenario/net_effects.rs`。
//!
//! 约定：
//! - 看客户端拿到了什么：[`Stage::step`]、[`Stage::show`] 走 `Local::ticked`，再从副本取出来，不放；
//! - 看放了什么：[`Stage::frame`] 走整帧的 `Controller::frame`，数粒子和弹道。测试里没有声音设备，响没响只能看拿到的表。

use crate::camera::Controller;
use crate::entities::Kind;
use crate::interact::{EditWorld, edit};
use crate::testkit::Flat;
use ::game::drops::Rng;
use ::game::show::{DESTROY_BLOCK, POTION_SPLASH};
use ::game::{Action, NoHost, Particle, Show, Source, Ticked};
use glam::{DVec3, IVec3};
use protocol::game::level::ClientboundSound;
use protocol::game::show::ClientboundShow;
use protocol::game::types::{SoundHolder, SoundSource};
use sim::collide::{BlockHit, Blocks};
use sim::item::{Burst, Firework, FireworkRef, Stack};
use sim::level::{Event, Level};
use sim::particle::ParticleCmd;
use sim::player::GameMode;
use sim::player::ext::ExtParticle as Fx;
use sim::uses::Menu;
use std::collections::BTreeSet;
use world::blocks::{DIR_NAMES, reg};
use world::{AIR, BlockId, Identifier, STONE};

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new(mode: GameMode) -> Self {
        let mut c = Controller::new(FEET, mode);
        c.game.time.set(6000.0);
        c.game.allow_commands = true;
        let mut s = Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        s.c.news();
        s
    }

    fn set(&mut self, pos: IVec3, name: &str) -> BlockId {
        let id = reg().default_of(name).unwrap_or_else(|| panic!("应有方块 {name}"));
        self.w.apply(&[(pos.to_array(), id)]);
        id
    }

    /// 走一整帧，正好一刻。
    fn frame(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 权威一侧走一刻，返回客户端当刻拿到的，不放。
    fn step(&mut self) -> Vec<Show> {
        let mut t = self.c.game.tick(&mut self.w, &mut NoHost::default());
        assert!(t.ran, "前提：世界走了");
        self.arrive(&mut t)
    }

    /// 权威一侧这一刻交出这些表现，返回客户端当刻拿到的。
    fn show(&mut self, shows: Vec<Show>) -> Vec<Show> {
        self.arrive(&mut Ticked { shows, ran: true, ..Default::default() })
    }

    fn arrive(&mut self, t: &mut Ticked) -> Vec<Show> {
        let Controller { game, local, replica, .. } = &mut self.c;
        local.ticked(game, t, &self.w, replica);
        replica.effects.take()
    }

    /// 服务端直接发一个包给玩家。
    fn send<T: std::any::Any + Send + Sync>(&self, packet: T) {
        self.c.local.server.players[0].connection.send(packet).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
    }

    fn known(&self) {
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }
}

/// 声音类别在 `SOUND_SOURCES` 里第几个。
fn category(s: Source) -> u8 {
    let name = match s {
        Source::Weather => "weather",
        Source::Blocks => "block",
        Source::Neutral => "neutral",
        Source::Players => "player",
        Source::Of(n) => return n,
    };
    Level::SOUND_SOURCES.iter().position(|k| *k == name).expect("有这一类") as u8
}

/// 写成字比内容。声音的类别有两种写法，统一成编号。
fn text(s: &Show) -> String {
    let mut s = s.clone();
    if let Show::Sound { source, .. } = &mut s {
        *source = Source::Of(category(*source));
    }
    format!("{s:?}")
}

// ---------------- 世界的表现走下行包 ----------------

// net-effects / 世界的表现走下行包 / 挖掉一个方块
#[test]
fn 挖掉一个方块当刻拿到() {
    let pos = IVec3::new(-3, 64, 5);
    let dig = |s: &mut Stage| {
        let id = s.set(pos, "oak_planks");
        edit(&mut s.w, &mut s.c.game.lv, |e| e.destroy(pos, id, None, true));
        assert_eq!(s.w.block(pos.x, pos.y, pos.z), AIR, "前提：方块碎了");
        id
    };
    let broke = |list: Vec<Show>| -> Vec<(u32, IVec3, BlockId)> {
        list.iter().filter_map(|e| if let Show::LevelEvent { event, pos, data } = e { Some((*event, pos.floor().as_ivec3(), *data)) } else { None }).collect()
    };
    let mut s = Stage::new(GameMode::Creative);
    let id = dig(&mut s);
    assert_eq!(broke(s.step()), [(2001, pos, id)]);
    assert_eq!(broke(s.step()), [], "下一刻不再来一遍");
    s.known();

    // 整帧：同一刻就冒出碎屑
    let mut s = Stage::new(GameMode::Creative);
    s.frame();
    let bits = |s: &Stage| s.fx.world.particles.iter().filter(|p| p.kind == Kind::Block && p.pos.floor().as_ivec3() == pos).count();
    assert_eq!(bits(&s), 0, "前提：原来没有碎屑");
    dig(&mut s);
    s.frame();
    assert!(bits(&s) > 0, "这一刻走完就该有碎屑");
    s.known();
}

/// 一共几种表现。加了新的一种，下面的 [`kind`] 编译不过，补上以后这里和 [`every`] 也要补。
const KINDS: usize = 14;

fn kind(s: &Show) -> usize {
    match s {
        Show::LevelEvent { .. } => 0,
        Show::Sound { .. } => 1,
        Show::StopSound { .. } => 2,
        Show::LevelParticles { .. } => 3,
        Show::Particles(_) => 4,
        Show::Explode { .. } => 5,
        Show::Lid { .. } => 6,
        Show::Ring { .. } => 7,
        Show::Survey { .. } => 8,
        Show::Crash { .. } => 9,
        Show::Trail { .. } => 10,
        Show::Firework { .. } => 11,
        Show::Flushed { .. } => 12,
        Show::Ext(_) => 13,
    }
}

/// 每一种表现，都在玩家身边。小数都是二进制里写得准的。
fn every(chest: IVec3, bell: IVec3) -> Vec<Show> {
    let (a, b, at) = (DVec3::new(2.25, 65.5, -1.75), DVec3::new(-0.5, 0.125, 0.75), IVec3::new(-2, 65, 3));
    let diamond = reg().item("minecraft:diamond").expect("应有钻石");
    // 包里写的是内容，所以这几样要真的登记过
    let firework = FireworkRef::new(&Firework { flight: 2, bursts: vec![Burst { shape: 1, colors: vec![0xFF], fade: vec![0xFF00], trail: true, twinkle: true }] });
    let (title, comps) = (sim::item::Name::new("老伙计"), sim::components::load(r#"{"minecraft:max_stack_size":7}"#));
    assert!(!title.is_empty() && !comps.is_empty(), "前提：登记得上");
    let id = |s: &str| Identifier::parse(s).expect("写死的名字");
    let plain = ParticleCmd { particle: id("rmc_test:spark"), color: None, scale: 1.0, thing: None, pos: a, count: 0, dist: b, speed: 0.25 };
    let sound = |source, sound: &str| Show::Sound { sound: sound.into(), source, pos: a, volume: 0.75, pitch: 1.25, spread: 0.0 };
    vec![
        Show::Survey { pos: at },
        // 2001 在方块中心，2002 在方块底面中心（`LevelEventHandler`）
        Show::LevelEvent { event: DESTROY_BLOCK, pos: at.as_dvec3() + 0.5, data: STONE },
        Show::LevelEvent { event: POTION_SPLASH, pos: at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), data: diamond },
        sound(Source::Weather, "entity.lightning_bolt.thunder"),
        sound(Source::Blocks, "block.anvil.land"),
        sound(Source::Neutral, "entity.pig.ambient"),
        sound(Source::Players, "entity.player.levelup"),
        sound(Source::Of(9), "rmc_test:ding"),
        Show::StopSound { source: Some(6), sound: Some("entity.pig.ambient".into()) },
        Show::StopSound { source: None, sound: None },
        Show::LevelParticles { particle: Particle::Named("happy"), pos: a, dist: b, count: 5 },
        Show::LevelParticles { particle: Particle::Item(diamond), pos: a, dist: DVec3::ZERO, count: 8 },
        Show::Particles(plain),
        Show::Particles(ParticleCmd { particle: id("minecraft:dust"), color: Some(0xFF8000), scale: 1.5, count: 7, ..plain }),
        Show::Particles(ParticleCmd { particle: id("minecraft:block"), thing: Some(STONE), ..plain }),
        Show::Explode { center: a, radius: 3.5, volume: 4.0 },
        Show::Lid { pos: chest, open: true },
        Show::Ring { pos: bell, dir: 3 },
        Show::Lid { pos: chest, open: false },
        Show::Crash { wood: vec![(a, STONE), (b, STONE)], leaves: vec![(b, STONE)] },
        Show::Trail { pos: a, vel: b },
        Show::Firework { pos: a, vel: b, firework },
        Show::Flushed { pos: a, stack: Stack { damage: 6, tag: 7, ..Stack::new(diamond, 5) }.with_title(title).with_comps(comps) },
        Show::Ext(Fx::Dust { pos: a, v: b, id: STONE, at }),
        Show::Ext(Fx::EndRod { pos: a, v: b }),
        Show::Ext(Fx::Destroy(at, STONE)),
    ]
}

// net-effects / 世界的表现走下行包 / 每一种表现都到
#[test]
fn 每一种表现都到() {
    let mut s = Stage::new(GameMode::Creative);
    let (chest, bell) = (IVec3::new(3, 64, 3), IVec3::new(-3, 64, 3));
    s.set(chest, "chest");
    s.set(bell, "bell");
    let sent = every(chest, bell);
    assert_eq!(sent.iter().map(kind).collect::<BTreeSet<_>>().len(), KINDS, "前提：每一种都有");

    let got = s.show(sent.clone());
    for (i, (a, b)) in sent.iter().zip(&got).enumerate() {
        assert_eq!(text(b), text(a), "第 {i} 件");
    }
    assert_eq!(got.len(), sent.len());
    assert!(s.show(Vec::new()).is_empty(), "只来一次");
    s.known();
}

/// `code` 里有没有单独的 `what`（前后都不是名字的一部分）。
fn word(code: &str, what: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(what).any(|(i, _)| !code[..i].ends_with(part) && !code[i + what.len()..].starts_with(part))
}

/// 这一行直接读权威一侧的表现列表（`Ticked`、`Game` 的）吗。
/// `self.world.shows`（正在放的烟花）是客户端自己的，主人不叫这些名字，不算。
fn reads(line: &str) -> bool {
    let code = line.split("//").next().unwrap();
    ["t.shows", "t.guns", "t.missiles", "ticked.shows", "ticked.guns", "ticked.missiles", "g.shows", "game.shows"].iter().any(|k| word(code, k))
}

// net-effects / 世界的表现走下行包 / 渲染代码不直接读（现在一处例外也没有，所以没有名单）
#[test]
fn 渲染代码不直接读() {
    for bad in ["fx.show(std::mem::take(&mut t.shows), eye);", "self.show(std::mem::take(&mut t.guns), p, fx);", "self.missiles = std::mem::take(&mut t.missiles);", "let shows = std::mem::take(&mut l.g.shows);", "for s in self.game.shows.drain(..) {", "let n = ticked.guns.len();"] {
        assert!(reads(bad), "该认出来：{bad}");
    }
    for good in ["let mut shows = std::mem::take(&mut self.world.shows);", "self.shows.clear();", "for m in &self.missiles {", "self.camera.guns.reset();", "for (g, at) in gear.guns.iter().zip(at) {", "let body = c.shows_body();", "// 以前读 t.shows"] {
        assert!(!reads(good), "不该算：{good}");
    }
    let mut bad = Vec::new();
    let mut files = Vec::new();
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            if !name.ends_with(".rs") || name.starts_with("scenario_") || name == "testkit.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n");
            // 文件末尾的单元测试不算
            let text = text.split("\n#[cfg(test)]\nmod tests").next().unwrap();
            bad.extend(text.lines().enumerate().filter(|(_, l)| reads(l)).map(|(i, l)| format!("{name}:{}: {}", i + 1, l.trim())));
            files.push(name);
        }
    }
    assert!(files.len() > 50, "前提：扫到了源码，只有 {} 个文件", files.len());
    for must in ["camera.rs", "fx.rs", "tick_rate.rs", "entities.rs"] {
        assert!(files.iter().any(|f| f == must), "前提：扫到了 {must}");
    }
    assert!(bad.is_empty(), "声音、粒子这些表现要从 Controller::replica 的 effects 取：\n{}", bad.join("\n"));
}

// ---------------- 爆炸 ----------------

/// 10 格外一次威力 3 的爆炸。返回客户端拿到的里面和爆炸有关的，和照着放以后冒了几团烟。
fn explode(loud: f32) -> (Vec<Show>, usize) {
    let mut s = Stage::new(GameMode::Creative);
    s.c.game.lv.events.push(Event::Explode { pos: FEET + DVec3::X * 10.0, power: 3.0, seen: vec![0.0], loud, by: 0, own: true });
    let list = s.step();
    let p = &s.c.game.player;
    let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
    s.fx.show(list.clone(), eye);
    s.known();
    let about = list.into_iter().filter(|e| matches!(e, Show::Explode { .. }) || matches!(e, Show::Sound { sound, .. } if sound.contains("explode"))).collect();
    (about, s.fx.world.queued().iter().filter(|p| p.kind == Kind::Blast).count())
}

// net-effects / 爆炸 / 普通爆炸（客户端放声音和烟）
#[test]
fn 普通爆炸出烟() {
    let (list, smoke) = explode(4.0);
    let [Show::Explode { center, radius, .. }] = list[..] else { panic!("应正好一次爆炸，没有另外的声音：{list:?}") };
    assert_eq!((center, radius), (FEET + DVec3::X * 10.0, 3.0));
    assert!(smoke > 0, "要出烟");
}

// net-effects / 爆炸 / 枪的爆炸（客户端不出烟）
#[test]
fn 枪的爆炸不出烟() {
    let (list, smoke) = explode(4.01);
    let [Show::Sound { sound, pos, volume, .. }] = &list[..] else { panic!("应正好一个声音：{list:?}") };
    assert_eq!((sound.as_str(), *pos, *volume), ("entity.generic.explode", FEET + DVec3::X * 10.0, 4.01));
    assert_eq!(smoke, 0);
}

// ---------------- 停声音 ----------------

// net-effects / 停声音 / 只写类别
#[test]
fn 停声音只写类别() {
    let mut s = Stage::new(GameMode::Creative);
    s.c.send_line("/stopsound @s music");
    s.c.pump(&mut s.w);
    let list = s.step();
    let stops: Vec<_> = list.iter().filter_map(|e| if let Show::StopSound { source, sound } = e { Some((source.map(|n| Level::SOUND_SOURCES[n as usize]), sound.as_deref())) } else { None }).collect();
    assert_eq!(stops, [(Some("music"), None)]);
    s.known();
}

// ---------------- 箱盖和钟 ----------------

// net-effects / 箱盖和钟 / 开箱子和敲钟
#[test]
fn 开箱子和敲钟分得清() {
    let mut s = Stage::new(GameMode::Creative);
    let (box_at, bell_at) = (IVec3::new(0, 64, 2), IVec3::new(-2, 64, 0));
    let chest = s.set(box_at, "chest");
    // 立着的钟只有朝向那条轴的两面敲得响（26.3 BellBlock.isProperHit），从东面敲要朝东
    let bell = s.set(bell_at, "bell");
    s.w.apply(&[(bell_at.to_array(), reg().with(bell, "facing", "east"))]);
    s.c.game.open_menu(Menu::Chest(box_at, None), chest, &mut s.w);
    let hit = BlockHit { pos: bell_at, normal: IVec3::X, point: bell_at.as_dvec3() + DVec3::new(0.75, 0.5, 0.5), inside: false };
    s.c.game.act(Action::UseItemOn { hit }, &mut s.w);

    let (mut lids, mut rings) = (Vec::new(), Vec::new());
    for e in s.step() {
        match e {
            Show::Lid { pos, open } => lids.push((pos, open)),
            Show::Ring { pos, dir } => rings.push((pos, DIR_NAMES[dir])),
            _ => {}
        }
    }
    assert_eq!(lids, [(box_at, true)]);
    assert_eq!(rings, [(bell_at, "east")]);
    s.known();
}

// ---------------- 烟花一刻走一步 ----------------

/// 放一个三颗星、不闪烁的烟花，之后每一刻新冒出几个闪光（炸一颗星一个）。
fn bursts(s: &mut Stage) -> Vec<usize> {
    let star = Burst { shape: 0, colors: vec![0xB3312C], fade: Vec::new(), trail: false, twinkle: false };
    let firework = FireworkRef::new(&Firework { flight: 1, bursts: vec![star; 3] });
    s.c.game.lv.events.push(Event::Firework { pos: DVec3::new(0.5, 72.0, 8.5), vel: DVec3::ZERO, firework });
    let flashes = (0..8).map(|_| {
        s.frame();
        // 新粒子在这一刻末尾才加进去，加进去的那一刻年龄是 0
        s.fx.world.particles.iter().filter(|p| p.kind == Kind::Flash && p.age == 0).count()
    });
    flashes.collect()
}

const EACH_TICK: [usize; 8] = [1, 0, 1, 0, 1, 0, 0, 0];

// net-effects / 烟花一刻走一步 / 几颗星的烟花
#[test]
fn 三颗星隔两刻炸一颗() {
    let mut s = Stage::new(GameMode::Creative);
    s.frame();
    assert_eq!(bursts(&mut s), EACH_TICK);
    assert!(s.fx.world.shows.is_empty(), "放完了");
}

// ---------------- 生物死后的白烟 ----------------

// net-effects / 世界的表现走下行包 / 生物死后的白烟
#[test]
fn 死后冒白烟() {
    let mut s = Stage::new(GameMode::Creative);
    let (pos, spread) = (FEET + DVec3::new(4.0, 0.7, 0.0), DVec3::new(0.9, 0.7, 0.9));
    let list = s.show(vec![Show::LevelParticles { particle: Particle::Named("poof"), pos, dist: spread, count: 20 }]);
    s.fx.show(list, FEET);
    s.known();
    assert!(s.fx.world.queued().is_empty(), "不走旧的那条路（那里不认识的都画成黑烟）");
    let got: Vec<_> = s.fx.world.fx.iter().collect();
    assert_eq!(got.len(), 20);
    for (id, p) in got {
        assert_eq!(id.as_str(), "minecraft:poof");
        assert!(p.color[0] >= 0.7 && p.color.iter().all(|&c| c == p.color[0]), "灰白的：{:?}", p.color);
        // 位置往回退了 10 倍速度（正态分布乘 0.02，几乎都在 5 倍以内）
        assert!(((p.pos - pos).abs() - spread).max_element() < 1.0, "在身子周围：{}", p.pos - pos);
    }
}

// ---------------- 往堆肥桶里放东西 ----------------

// ComposterBlock.handleFill：10 个 `composter` 粒子，均匀地放在桶里那一块，速度是正态分布乘 0.02
#[test]
fn 堆肥桶的粒子在桶里() {
    let mut s = Stage::new(GameMode::Creative);
    let (pos, spread) = (FEET + DVec3::new(4.0, 0.7, 0.0), DVec3::new(0.3125, 0.3, 0.3125));
    let list = s.show(vec![Show::LevelParticles { particle: Particle::Named("composter"), pos, dist: spread, count: 10 }]);
    s.fx.show(list, FEET);
    s.known();
    assert!(s.fx.world.queued().is_empty(), "不走旧的那条路");
    let got: Vec<_> = s.fx.world.fx.iter().collect();
    assert_eq!(got.len(), 10);
    for (id, p) in got {
        assert_eq!(id.as_str(), "minecraft:composter");
        // 经过下行包，位置和散开的大小是 f32
        assert!(((p.pos - pos).abs() - spread).max_element() < 1.0e-5, "在桶里：{}", p.pos - pos);
        assert!((3..8).contains(&p.lifetime), "寿命 3～7 刻：{}", p.lifetime);
    }
}

// ---------------- 坏的包不影响游戏 ----------------

fn ding() -> ClientboundSound {
    let location = Identifier::parse("minecraft:block.anvil.land").unwrap();
    ClientboundSound { sound: SoundHolder::Direct { location, fixed_range: None }, source: SoundSource::Blocks, pos: [2.5, 64.0, 0.5], volume: 1.0, pitch: 1.0, seed: 0 }
}

// net-effects / 坏的包不影响游戏 / 内容不对
#[test]
fn 坏的包丢掉后面的照放() {
    let mut s = Stage::new(GameMode::Creative);
    let trail = Show::Trail { pos: DVec3::new(2.0, 65.0, 2.0), vel: DVec3::Y };
    let out = server::effects::write(trail, &mut Rng::new(1), &|_| AIR).expect("前提：写得出来");
    let whole = out.packet.downcast_ref::<ClientboundShow>().expect("前提：用自己的包").clone();
    s.send(whole.clone());
    s.c.news();
    assert!(matches!(s.c.replica.effects.take()[..], [Show::Trail { .. }]), "前提：整个的读得出来");

    let unknown = ClientboundShow { kind: 9999, data: whole.data.clone() };
    let half = ClientboundShow { kind: whole.kind, data: whole.data.slice(..whole.data.len() / 2) };
    for p in [&unknown, &half] {
        s.send(p.clone());
    }
    s.send(ding());
    s.c.news();
    let got = s.c.replica.effects.take();
    let [Show::Sound { sound, source, pos, .. }] = &got[..] else { panic!("只该有后面那个声音：{got:?}") };
    assert_eq!((sound.as_str(), category(*source), *pos), ("block.anvil.land", category(Source::Blocks), DVec3::new(2.5, 64.0, 0.5)));

    // 整帧也走得过去，连接还在，之后的表现照样到
    s.send(unknown);
    s.send(half);
    s.frame();
    s.frame();
    assert_eq!(s.c.local.server.players.len(), 1, "不断开");
    let list = s.show(vec![Show::Survey { pos: IVec3::new(1, 64, 1) }]);
    assert!(matches!(list[..], [Show::Survey { .. }]), "{list:?}");
    s.known();
}
