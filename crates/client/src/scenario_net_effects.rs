//! 场景测试：声音、粒子和别的一次性表现走包，单人的客户端这一侧（openspec 变更 net-effects，`specs/net-effects/spec.md`）。
//! 发哪种包、发给多远的人在 `crates/server/tests/scenario/net_effects.rs`。
//!
//! 约定：
//! - 看客户端拿到了什么：[`Stage::step`]、[`Stage::show`] 走 `Local::ticked`，再从副本取出来，不放；
//! - 看放了什么：[`Stage::frame`] 走整帧的 `Controller::frame`，数粒子和弹道。测试里没有声音设备，响没响只能看拿到的表。

use crate::camera::Controller;
use crate::entities::Kind;
use crate::game::Game;
use crate::guns::effects::{Effects, Eye};
use crate::guns::look::Paint;
use crate::interact::{EditWorld, edit};
use crate::options::Act;
use crate::testkit::Flat;
use ::game::drops::Rng;
use ::game::guns::shoot::Flying;
use ::game::guns::{GunAct, stack};
use ::game::show::{DESTROY_BLOCK, POTION_SPLASH};
use ::game::{Action, NoHost, Particle, Show, Source, Ticked};
use glam::{DVec3, IVec3, Mat4, Quat};
use protocol::game::level::ClientboundSound;
use protocol::game::show::ClientboundShow;
use protocol::game::types::{SoundHolder, SoundSource};
use sim::collide::{BlockHit, Blocks};
use sim::item::{Burst, Firework, Stack, firework_id};
use sim::level::{Event, Level};
use sim::particle::ParticleCmd;
use sim::player::GameMode;
use sim::player::parkour::Fx;
use sim::uses::Menu;
use std::collections::BTreeSet;
use std::sync::LazyLock;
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

    /// 生存玩家手里拿着装满 30 发的步枪，枪已经拿好，准星朝 +Z 往上一点（打不到东西）。
    fn armed() -> Self {
        let mut s = Self::new(GameMode::Survival);
        let mut gun = Stack::named("ak47", 1).expect("应有 ak47");
        stack::change(&mut gun, |b| b.load(30));
        s.c.game.inv.items[0] = Some(gun);
        for _ in 0..10 {
            s.frame();
        }
        assert!(s.c.guns.main.is_some(), "前提：枪拿在手里");
        (s.c.game.player.y_rot, s.c.game.player.x_rot) = (0.0, -10.0);
        s
    }

    fn loaded(&self) -> u32 {
        stack::build(&self.c.game.inv.items[0].expect("手里应有枪")).loaded()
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

    /// 两刻之间收一次开枪的表现，返回客户端拿到的。
    fn between(&mut self) -> Vec<Show> {
        let Controller { game, local, replica, .. } = &mut self.c;
        local.effects(game, &self.w, replica);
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

fn eye(g: &Game) -> DVec3 {
    g.player.pos + DVec3::Y * g.player.eye_height_target() as f64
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
const KINDS: usize = 22;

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
        Show::Flip { .. } => 12,
        Show::Tap { .. } => 13,
        Show::Flushed { .. } => 14,
        Show::Bounce { .. } => 15,
        Show::GunHit { .. } => 16,
        Show::Burst { .. } => 17,
        Show::Smoke { .. } => 18,
        Show::Rumble { .. } => 19,
        Show::Launch(_) => 20,
        Show::Parkour(_) => 21,
    }
}

static TRAILS: LazyLock<Vec<String>> = LazyLock::new(|| vec!["grenade_trail".to_string()]);

fn flying(id: u32) -> Flying {
    let shot = ::game::guns::data::data().defs.iter().find(|d| d.shot.is_some()).expect("前提：有会飞的");
    Flying { id, item: &shot.name, pos: [DVec3::new(1.5, 65.0, 3.0), DVec3::new(1.5, 65.25, 4.0)], vel: DVec3::new(0.0, 0.25, 1.0), burning: true }
}

/// 每一种表现，都在玩家身边。小数都是二进制里写得准的。
fn every(chest: IVec3, bell: IVec3) -> Vec<Show> {
    let (a, b, at) = (DVec3::new(2.25, 65.5, -1.75), DVec3::new(-0.5, 0.125, 0.75), IVec3::new(-2, 65, 3));
    let diamond = reg().item("minecraft:diamond").expect("应有钻石");
    // 包里写的是内容，所以这几样要真的登记过
    let firework = firework_id(&Firework { flight: 2, bursts: vec![Burst { shape: 1, colors: vec![0xFF], fade: vec![0xFF00], trail: true, twinkle: true }] });
    let (title, comps) = (sim::item::title_id("老伙计"), sim::components::load(r#"{"minecraft:max_stack_size":7}"#));
    assert!(title != 0 && comps != 0, "前提：登记得上");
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
        sound(Source::Players, "guns.ak47"),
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
        Show::Firework { pos: a, vel: b, tag: firework },
        Show::Flip { pos: at, i: 3 },
        Show::Tap { pos: at },
        Show::Flushed { pos: a, stack: Stack { count: 5, damage: 6, tag: 7, title, comps, id: diamond } },
        Show::Bounce { pos: a, high: true },
        Show::Bounce { pos: a, high: false },
        Show::GunHit { off: true, muzzle: a, at: b, effects: vec!["laser", "tracer"] },
        Show::Burst { name: "blood_mist", pos: a, size: 1.5 },
        Show::Smoke { trails: &TRAILS, from: (a, b), to: (b, a) },
        Show::Rumble { pos: a, power: 3.0 },
        Show::Launch(flying(4)),
        Show::Parkour(Fx::Dust { pos: a, v: b, id: STONE, at }),
        Show::Parkour(Fx::EndRod { pos: a, v: b }),
        Show::Parkour(Fx::Destroy(at, STONE)),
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

// net-effects / 世界的表现走下行包 / 每一种表现都到（飞着的榴弹、火箭每刻换一份，没有了也要说一声）
#[test]
fn 飞着的东西每刻换一份() {
    let mut s = Stage::new(GameMode::Creative);
    let list = vec![flying(1), flying(2)];
    s.arrive(&mut Ticked { missiles: list.clone(), ran: true, ..Default::default() });
    assert_eq!(s.c.replica.effects.take_missiles(), Some(list));
    s.show(Vec::new());
    assert_eq!(s.c.replica.effects.take_missiles(), Some(Vec::new()), "没有了，换成空的");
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
    s.c.game.lv.events.push(Event::Explode { pos: FEET + DVec3::X * 10.0, power: 3.0, seen: vec![0.0], loud, by: 0 });
    let list = s.step();
    let eye = eye(&s.c.game);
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
    s.set(bell_at, "bell");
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

// ---------------- 开枪当场有反应 ----------------

/// 枪声和弹道各几件。
fn shots(list: &[Show]) -> (usize, usize) {
    let bang = |e: &&Show| matches!(e, Show::Sound { sound, .. } if sound.starts_with("guns."));
    (list.iter().filter(bang).count(), list.iter().filter(|e| matches!(e, Show::GunHit { .. })).count())
}

// net-effects / 开枪当场有反应 / 帧里开枪（客户端拿到什么）
#[test]
fn 两刻之间开枪当场拿到() {
    let mut s = Stage::armed();
    let ticks = s.c.game.ticks;
    let from = eye(&s.c.game);
    let muzzle = from + DVec3::Z;
    s.c.game.act(Action::Gun(GunAct::Fire { off: false, aiming: true, eye: from, muzzle, dirs: vec![DVec3::Z], target: None, seen: 0.0 }), &mut s.w);
    assert_eq!(s.loaded(), 29, "前提：真的打出去一发");

    let list = s.between();
    assert_eq!(s.c.game.ticks, ticks, "没有走刻");
    assert_eq!(shots(&list), (1, 1), "枪声和弹道各一件：{list:?}");
    let hit = list.iter().find_map(|e| if let Show::GunHit { muzzle, at, .. } = e { Some((*muzzle, *at)) } else { None });
    let (start, end) = hit.unwrap();
    assert!(start == muzzle && end.z > 20.0, "弹道从枪口往前画：{start} → {end}");

    assert!(s.between().is_empty(), "没再开枪就没有");
    for _ in 0..3 {
        assert_eq!(shots(&s.step()), (0, 0), "后面的刻里不再来一遍");
    }
    s.known();
}

/// 这些特效现在画出多少个顶点。
fn drawn(fx: &Effects, now: f64, from: DVec3) -> usize {
    let mut paint = Paint::default();
    fx.draw(now, 0.0, &Eye { pos: from, clip: Mat4::IDENTITY, q: Quat::IDENTITY }, &mut paint, |_| 1.0);
    paint.f.fx_vertices.len()
}

// net-effects / 开枪当场有反应 / 帧里开枪（整帧走一遍：按左键，同一帧就画出弹道，正好一条）
#[test]
fn 帧里开枪同一帧画出弹道() {
    let one = {
        let mut fx = Effects::default();
        fx.tracer(0.0, "tracer", FEET, FEET + DVec3::Z * 90.0);
        drawn(&fx, 0.0, FEET)
    };
    assert!(one > 0, "前提：一条弹道画得出来");

    let mut s = Stage::armed();
    let tracers = |s: &Stage| drawn(&s.c.guns.fx, s.c.guns.now, eye(&s.c.game));
    assert_eq!((s.loaded(), tracers(&s)), (30, 0), "前提：还没开枪");
    let ticks = s.c.game.ticks;
    s.c.act(Act::Attack, true);
    // 枪的状态机 5 毫秒一步，按下以后要几帧才真的打出去；都在一刻以内
    for _ in 0..7 {
        s.c.frame(0.006, &mut s.w, &mut s.fx);
        if s.loaded() < 30 {
            break;
        }
        assert_eq!(tracers(&s), 0, "还没打出去就没有弹道");
    }
    assert_eq!((s.loaded(), s.c.game.ticks), (29, ticks), "前提：打出去一发，没有走刻");
    assert_eq!(tracers(&s), one, "打出去的那一帧就有弹道，正好一条");
    assert!(s.c.replica.effects.take().is_empty(), "已经放掉了，不留到下一刻");

    s.c.act(Act::Attack, false);
    s.frame();
    assert_eq!(s.loaded(), 29, "前提：没有再打");
    assert_eq!(tracers(&s), one, "走完下一刻还是那一条，没有再来一遍");
    s.known();
}

// ---------------- 烟花一刻走一步 ----------------

/// 放一个三颗星、不闪烁的烟花，之后每一刻新冒出几个闪光（炸一颗星一个）。`each` 在每刻之前调。
fn bursts(s: &mut Stage, mut each: impl FnMut(&mut Stage, u32)) -> Vec<usize> {
    let star = Burst { shape: 0, colors: vec![0xB3312C], fade: Vec::new(), trail: false, twinkle: false };
    let tag = firework_id(&Firework { flight: 1, bursts: vec![star; 3] });
    s.c.game.lv.events.push(Event::Firework { pos: DVec3::new(0.5, 72.0, 8.5), vel: DVec3::ZERO, tag });
    let flashes = (0..8).map(|i| {
        each(s, i);
        s.frame();
        // 新粒子在这一刻末尾才加进去，加进去的那一刻年龄是 0
        s.fx.world.particles.iter().filter(|p| p.kind == Kind::Flash && p.age == 0).count()
    });
    flashes.collect()
}

const EACH_TICK: [usize; 8] = [1, 0, 1, 0, 1, 0, 0, 0];

// net-effects / 烟花一刻走一步 / 几颗星的烟花（手里没有枪）
#[test]
fn 三颗星隔两刻炸一颗() {
    let mut s = Stage::new(GameMode::Creative);
    s.frame();
    assert!(s.c.guns.main.is_none(), "前提：手里没有枪");
    assert_eq!(bursts(&mut s, |_, _| {}), EACH_TICK);
    assert!(s.fx.world.shows.is_empty(), "放完了");
}

// net-effects / 烟花一刻走一步 / 几颗星的烟花（手里有枪，还在开火）
#[test]
fn 开着枪烟花也一刻走一步() {
    let mut s = Stage::armed();
    assert_eq!(bursts(&mut s, |_, _| {}), EACH_TICK, "只拿着");

    let mut s = Stage::armed();
    // 从第 0 刻起一直按着；按一下就松，枪还没打出去就收了
    let got = bursts(&mut s, |s, i| {
        if i == 0 {
            s.c.act(Act::Attack, true);
        }
    });
    assert!(s.loaded() < 30, "前提：开了枪");
    assert_eq!(got, EACH_TICK, "开着火");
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
    let list = s.show(vec![Show::Tap { pos: IVec3::new(1, 64, 1) }]);
    assert!(matches!(list[..], [Show::Tap { .. }]), "{list:?}");
    s.known();
}
