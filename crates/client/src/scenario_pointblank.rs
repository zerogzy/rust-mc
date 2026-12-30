//! 场景测试：装着枪的客户端（openspec 变更 pointblank-mod，`mods/pointblank`，`specs/pointblank/spec.md`）：整帧走下来开枪、
//! 联机时动作走消息。只要服务端的在 `mods/pointblank/tests/scenario/`。每个测试在子进程里装上这个模组（[`installed`]）。
//!
//! 逐刻记录的那个和 `scenario_game_tick_trace.rs` 一样，环境变量 `RMC_TRACE_OUT` 给一个目录就把记录写进去。

use crate::camera::Controller;
use crate::entities::Kind as Speck;
use crate::interact::EditWorld;
use crate::options::Act;
use crate::scenario_remote_world::{Remote, TempDir, person};
use crate::testkit::{Flat, with_mods};
use ::pointblank::act::Host;
use ::pointblank::client::app::Shared;
use ::pointblank::client::effects::{Effects, Eye};
use ::pointblank::client::look::Paint;
use ::pointblank::net::Ask;
use ::game::menu::{ContainerInput, SlotRef, UiAct};
use ::game::{Action, Game};
use ::pointblank::{bench, client::motion, data, setup, stack};
use glam::{DVec3, Mat4, Quat};
use modapi::Payload;
use modapi::client::client_frame::HotbarInput;
use modapi::client::ClientContent;
use modapi::client::models::{ModelCanvas, ModelDraw, ModelTexture, QuadVertex};
use net::Scheme;
use server::DedicatedServer;
use sim::hooks::{Env, Hooks, ModDef, build};
use sim::item::{Burst, Firework, FireworkRef, Slot, Stack};
use sim::level::Event;
use sim::player::GameMode;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;
use world::blocks::reg;

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

type Made = (Host, Payload<Ask>, Shared);

thread_local! {
    /// 建事件总线时登记拿到的，最后建的那一份。
    static MADE: RefCell<Option<Made>> = const { RefCell::new(None) };
}

static GUNS: ModDef = ModDef { id: "pointblank", deps: &[], init: |r| MADE.set(Some(setup(r))) };

/// 在子进程里装上枪跑，给它登记时拿到的句柄。
fn installed(test: &str, body: impl FnOnce(Made)) {
    with_mods(test, &[&curios::MOD, &GUNS], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("pointblank", ::pointblank::RESOURCES);
        modjar::install(jars).expect("装得上");
        body(MADE.take().expect("init 登记过"));
    });
}

fn item(name: &str, n: u8) -> Stack {
    Stack::named(name, n).or_else(|| Stack::named(&data::full(name), n)).unwrap_or_else(|| panic!("应有物品 {name}"))
}

fn loaded_gun(name: &str, n: u32) -> Stack {
    let mut s = item(name, 1);
    stack::change(&mut s, |b| b.load(n));
    s
}

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
    app: Shared,
}

impl Stage {
    fn new(mode: GameMode, app: Shared) -> Self {
        let mut c = Controller::new(FEET, mode);
        c.game.lv.set_hooks(crate::hooks::shared());
        c.game.mobs.set_hooks(crate::hooks::shared());
        c.game.time.set(6000.0);
        c.game.allow_commands = true;
        Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)), app }
    }

    /// 生存玩家手里拿着装满 30 发的步枪，枪已经拿好，准星朝 +Z 往上一点（打不到东西）。
    fn armed(app: Shared) -> Self {
        let mut s = Self::new(GameMode::Survival, app);
        s.c.game.inv.items[0] = Some(loaded_gun("ak47", 30));
        for _ in 0..10 {
            s.frame();
        }
        assert!(s.app.lock().guns.main.is_some(), "前提：枪拿在手里");
        (s.c.game.player.y_rot, s.c.game.player.x_rot) = (0.0, -10.0);
        s
    }

    fn loaded(&self) -> u32 {
        stack::build(&self.c.game.inv.items[0].clone().expect("手里应有枪")).loaded()
    }

    /// 走一整帧，正好一刻。
    fn frame(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 现在画出来的弹道等特效多少个顶点。
    fn tracers(&self) -> usize {
        let g = &self.c.game;
        let eye = g.player.pos + DVec3::Y * g.player.eye_height_target() as f64;
        let a = self.app.lock();
        drawn(&a.guns.fx, a.guns.now, eye)
    }
}

/// 只数画了几个顶点。
#[derive(Default)]
struct Count(usize);

impl ModelCanvas for Count {
    fn model(&mut self, _: &ModelDraw) {}
    fn mark(&self) -> usize {
        0
    }
    fn hole(&mut self, _: usize, _: Mat4, _: Mat4, _: bool) {}
    fn quads(&mut self, _: ModelTexture, _: Option<&str>, _: bool, quads: &[QuadVertex]) {
        self.0 += quads.len();
    }
    fn back(&mut self, _: ModelTexture, _: bool, _: &[QuadVertex]) {}
    fn panel(&mut self, _: Mat4) {}
}

fn drawn(fx: &Effects, now: f64, from: DVec3) -> usize {
    let mut n = Count::default();
    fx.draw(now, 0.0, &Eye { pos: from, clip: Mat4::IDENTITY, q: Quat::IDENTITY }, &mut Paint(&mut n), |_| 1.0);
    n.0
}

// pointblank / 联机时开枪 / 帧里开枪（整帧走一遍：按左键，同一帧就画出弹道，正好一条）
#[test]
fn 帧里开枪同一帧画出弹道() {
    installed(concat!(module_path!(), "::帧里开枪同一帧画出弹道"), |(_, _, app)| {
        let one = {
            let mut fx = Effects::default();
            fx.tracer(0.0, "tracer", FEET, FEET + DVec3::Z * 90.0);
            drawn(&fx, 0.0, FEET)
        };
        assert!(one > 0, "前提：一条弹道画得出来");

        let mut s = Stage::armed(app);
        assert_eq!((s.loaded(), s.tracers()), (30, 0), "前提：还没开枪");
        let ticks = s.c.game.ticks;
        s.c.act(Act::Attack, true);
        // 枪的状态机 5 毫秒一步，按下以后要几帧才真的打出去；都在一刻以内
        for _ in 0..7 {
            s.c.frame(0.006, &mut s.w, &mut s.fx);
            if s.loaded() < 30 {
                break;
            }
            assert_eq!(s.tracers(), 0, "还没打出去就没有弹道");
        }
        assert_eq!((s.loaded(), s.c.game.ticks), (29, ticks), "前提：打出去一发，没有走刻");
        assert_eq!(s.tracers(), one, "打出去的那一帧就有弹道，正好一条");

        s.c.act(Act::Attack, false);
        s.frame();
        assert_eq!(s.loaded(), 29, "前提：没有再打");
        assert_eq!(s.tracers(), one, "走完下一刻还是那一条，没有再来一遍");
        assert!(s.c.replica.unknown.is_empty(), "有没人认的包：{:?}", s.c.replica.unknown);
    });
}

// mod-client-frame / 世界里每帧能做的事 / 不让疾跑（枪瞄着的时候跑不起来，不瞄了又能跑）
#[test]
fn 瞄着不能疾跑() {
    installed(concat!(module_path!(), "::瞄着不能疾跑"), |(_, _, app)| {
        let mut s = Stage::armed(app);
        s.c.act(Act::Forward, true);
        s.c.act(Act::Sprint, true);
        (0..5).for_each(|_| s.frame());
        assert!(s.c.game.player.sprinting, "前提：在疾跑");
        s.c.act(Act::Use, true);
        (0..5).for_each(|_| s.frame());
        assert!(s.app.lock().guns.main.as_ref().is_some_and(|m| m.m.aiming), "前提：瞄着");
        assert!(!s.c.game.player.sprinting, "瞄着的时候跑不起来");
        s.frame();
        assert!(!s.c.game.player.sprinting);
        s.c.act(Act::Use, false);
        (0..10).for_each(|_| s.frame());
        assert!(s.c.game.player.sprinting, "不瞄了又能跑");
    });
}

/// 放一个三颗星、不闪烁的烟花，之后每一刻新冒出几个闪光（炸一颗星一个）。`each` 在每刻之前调。
fn bursts(s: &mut Stage, mut each: impl FnMut(&mut Stage, u32)) -> Vec<usize> {
    let star = Burst { shape: 0, colors: vec![0xB3312C], fade: Vec::new(), trail: false, twinkle: false };
    let firework = FireworkRef::new(&Firework { flight: 1, bursts: vec![star; 3] });
    s.c.game.lv.events.push(Event::Firework { pos: DVec3::new(0.5, 72.0, 8.5), vel: DVec3::ZERO, firework });
    let flashes = (0..8).map(|i| {
        each(s, i);
        s.frame();
        // 新粒子在这一刻末尾才加进去，加进去的那一刻年龄是 0
        s.fx.world.particles.iter().filter(|p| p.kind == Speck::Flash && p.age == 0).count()
    });
    flashes.collect()
}

const EACH_TICK: [usize; 8] = [1, 0, 1, 0, 1, 0, 0, 0];

// net-effects / 烟花一刻走一步 / 几颗星的烟花（手里有枪，还在开火）
#[test]
fn 开着枪烟花也一刻走一步() {
    installed(concat!(module_path!(), "::开着枪烟花也一刻走一步"), |(_, _, app)| {
        let mut s = Stage::armed(app.clone());
        assert_eq!(bursts(&mut s, |_, _| {}), EACH_TICK, "只拿着");

        app.restart();
        let mut s = Stage::armed(app);
        // 从第 0 刻起一直按着；按一下就松，枪还没打出去就收了
        let got = bursts(&mut s, |s, i| {
            if i == 0 {
                s.c.act(Act::Attack, true);
            }
        });
        assert!(s.loaded() < 30, "前提：开了枪");
        assert_eq!(got, EACH_TICK, "开着火");
    });
}

// ---------------- 逐刻记录 ----------------

const TICKS: u32 = 1200;

struct Rand(u64);

impl Rand {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % n as u64) as u32
    }
    fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
}

/// 一格东西。枪写出组装的内容（里面有弹药数、模式、配件）。
fn show(s: Slot) -> String {
    let Some(s) = s else { return "-".into() };
    if data::gun_of(s.id).is_some() {
        return format!("{}[{}]", s.name(), stack::write(&stack::build(&s)));
    }
    format!("{}x{}损{}#{}", s.name(), s.count, s.damage, s.tag)
}

/// 玩家放回原地，背包补满，前面立一排方块（有玻璃），放三只动物。
fn reset(c: &mut Controller, w: &mut Flat) {
    let hot = [("ak47", 1), ("smaw", 1), ("glock17", 1), ("grenade", 8), ("stone", 64), ("oak_planks", 40), ("iron_pickaxe", 1), ("stone", 9)];
    let rest = [("ammo762", 64), ("ammo762", 20), ("grenade", 8), ("ammo9mm", 40), ("smaw_rocket", 4), ("glass", 32)];
    c.game.inv.items = [const { None }; 36];
    for (i, (name, n)) in hot.into_iter().chain([("", 0)]).chain(rest).enumerate() {
        if n > 0 {
            c.game.inv.items[i] = Some(item(name, n));
        }
    }
    c.game.inv.offhand = None;
    (c.game.player.vitals.food, c.game.player.vitals.health) = (20, 20.0);
    c.game.place(FEET, 0.0, 0.0);
    w.0.clear();
    for x in -4..=4 {
        for y in 64..67 {
            let n = if (x + y) % 3 == 0 { "glass" } else { "oak_planks" };
            w.apply(&[([x, y, 12], reg().default_of(n).unwrap())]);
        }
    }
    c.game.mobs.list.clear();
    for (kind, x) in [(sim::mob::Kind::Cow, -2.0), (sim::mob::Kind::Sheep, 1.0), (sim::mob::Kind::Pig, 3.0)] {
        c.game.mobs.spawn(kind, DVec3::new(x, 64.0, 8.0), false, false);
    }
}

/// 一份记录，和各种事各发生了几次：花弹药、打到动物、方块变了、有飞行物。
fn trace(seed: u64, mode: GameMode, app: &Shared) -> (Vec<String>, [u32; 4]) {
    app.restart();
    let Stage { mut c, mut w, mut fx, .. } = Stage::new(mode, app.clone());
    (c.game.time.speed, c.game.time.paused) = (1.0, false);
    let hooks = crate::hooks::shared();
    let mut k = Rand(seed);
    let mut seen = [0; 4];
    let mut out = Vec::new();
    let mut down = [false; 2];
    let flying = || app.lock().guns.missiles.iter().map(|m| (m.item.clone(), m.pos)).collect::<Vec<_>>();
    for t in 0..TICKS {
        if t % 300 == 0 {
            reset(&mut c, &mut w);
        }
        if k.chance(3) {
            let n = k.below(4) as usize;
            if !c.hotbar_taken(HotbarInput::Slot(n)) {
                c.game.inv.selected = n;
            }
        }
        if k.chance(10) {
            let to = DVec3::new(k.below(80) as f64 / 10.0 - 4.0, 63.8 + k.below(30) as f64 / 10.0, 6.0 + k.below(30) as f64 / 10.0);
            let p = &mut c.game.player;
            let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
            p.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            p.x_rot = (-(d.y / d.length().max(1e-6)).asin()).to_degrees() as f32;
        }
        for (i, a) in [Act::Attack, Act::Use].into_iter().enumerate() {
            if k.chance(if i == 0 { 15 } else { 5 }) {
                down[i] = !down[i];
                c.act(a, down[i]);
            }
        }
        for (a, p) in [("reload", 6), ("firemode", 2), ("scope_switch", 2), ("inspect", 1)] {
            if k.chance(p) {
                let name = format!("key.pointblack.{a}");
                ClientContent::of(&hooks).keys().iter().find(|k| k.name() == name).unwrap_or_else(|| panic!("应有按键 {name}")).press();
            }
        }
        // 每一刻重新定枪的随机数：画特效用掉几个不影响下一刻打到哪
        motion::reseed(seed << 32 | (t as u64 + 1));
        let ammo = |c: &Controller| {
            let short = |s: &Stack| data::short(s.name()).is_some_and(|n| n.starts_with("ammo") || n == "smaw_rocket");
            c.game.inv.items.iter().flatten().filter(|s| short(s)).map(|s| s.count as u32).sum::<u32>()
        };
        let (health, blocks, before) = (c.game.mobs.list.iter().map(|m| m.health).sum::<f32>(), w.0.clone(), ammo(&c));
        c.frame(0.05, &mut w, &mut fx);
        let g = &c.game;
        let p = &g.player;
        let mut s = format!("{t} 格{} 疾跑{} 玩家{:?} 血{} 饱{}", g.inv.selected, p.sprinting, p.pos, p.vitals.health, p.vitals.food);
        write!(s, " 背包{}", g.inv.items.iter().map(|s| show(s.clone())).collect::<Vec<_>>().join(",")).unwrap();
        write!(s, " 副手{} 飞{:?}", show(g.inv.offhand.clone()), flying()).unwrap();
        for m in &g.mobs.list {
            write!(s, " {:?}{:?}血{}", m.kind, m.pos, m.health).unwrap();
        }
        for d in &g.drops.list {
            write!(s, " 掉{:?}{}x{}", d.pos, d.stack.name(), d.stack.count).unwrap();
        }
        write!(s, " 方块{:?}", w.0.iter().collect::<BTreeMap<_, _>>()).unwrap();
        seen[0] += (ammo(&c) < before) as u32;
        seen[1] += (g.mobs.list.iter().map(|m| m.health).sum::<f32>() < health) as u32;
        seen[2] += (w.0 != blocks) as u32;
        seen[3] += (!flying().is_empty()) as u32;
        out.push(s);
    }
    (out, seen)
}

// pointblank / 枪由服务端结算：整帧走两遍，每一刻的权威状态相同
#[test]
fn 开枪每刻结果相同() {
    installed(concat!(module_path!(), "::开枪每刻结果相同"), |(_, _, app)| {
        let dir = std::env::var_os("RMC_TRACE_OUT").map(std::path::PathBuf::from);
        let mut all = [0; 4];
        for (seed, mode) in [(31, GameMode::Survival), (32, GameMode::Survival), (33, GameMode::Creative)] {
            let (a, seen) = trace(seed, mode, &app);
            let (b, _) = trace(seed, mode, &app);
            for (x, y) in a.iter().zip(&b) {
                assert_eq!(x, y, "种子 {seed}：两遍不一样");
            }
            for (n, k) in all.iter_mut().zip(seen) {
                *n += k;
            }
            if let Some(d) = &dir {
                std::fs::write(d.join(format!("mods-{seed}.txt")), a.join("\n")).unwrap();
            }
        }
        println!("弹药 打中 打碎 飞行物：{all:?}");
        for (n, what) in all.into_iter().zip(["花弹药", "打到动物", "打坏方块", "飞行物"]) {
            assert!(n > 0, "前提：记录里应有{what}，一次也没有");
        }
    });
}

// ---------------- 联机 ----------------

/// 客户端自己的一份：两台机器各装一份模组。
fn guest_hooks() -> (Arc<Hooks>, Payload<Ask>) {
    let rules = modtest::RulesDir::new();
    let hooks = build(&[&curios::MOD, &GUNS], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("应通过启动检查：{e}"));
    (Arc::new(hooks), MADE.take().expect("init 登记过").1)
}

/// 连着服务器的 Alice：生存，手里是 `held`，站稳了。
struct Online {
    server: DedicatedServer,
    r: Remote,
    ask: Payload<Ask>,
    _dirs: (TempDir, TempDir),
}

impl Online {
    fn new(held: Stack) -> Online {
        let (dir, home) = (TempDir::server(""), TempDir::new());
        let mut server = dir.start_with(crate::hooks::shared());
        // 种子是随机的，自然刷的羊、猪可能正好站在枪口前面。要在有人进来以前关：人一进来就刷
        server.execute_console("gamerule spawn_mobs false");
        let (hooks, ask) = guest_hooks();
        let mut r = Remote::enter_with(&mut server, &home, Scheme::Quic, hooks);
        r.settle(&mut server);
        server.execute_console("gamemode survival Alice");
        person(&mut server, |g| (g.inv.items[0], g.inv.selected) = (Some(held.clone()), 0));
        r.wait(&mut server, "手里的东西到了", |_, r| r.c.game.player.mode == GameMode::Survival && r.c.game.inv.items[0] == Some(held.clone()));
        Online { server, r, ask, _dirs: (dir, home) }
    }

    fn gun(&mut self) -> stack::Build {
        let s = person(&mut self.server, |g| g.inv.items[0].clone()).flatten().expect("手里有枪");
        (*stack::build(&s)).clone()
    }

    fn eye(&mut self) -> DVec3 {
        person(&mut self.server, |g| g.player.pos + DVec3::Y * g.player.eye_height_target() as f64).expect("Alice 在世界里")
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut DedicatedServer) -> bool) {
        self.r.wait(&mut self.server, what, |s, _| done(s));
    }
}

fn held(s: &mut DedicatedServer) -> stack::Build {
    (*stack::build(&person(s, |g| g.inv.items[0].clone()).flatten().expect("手里有枪"))).clone()
}

// pointblank / 联机时开枪 / 联机开火
#[test]
fn 联机开火() {
    installed(concat!(module_path!(), "::联机开火"), |_| {
        let mut o = Online::new(loaded_gun("ak47", 30));
        // 牛躲人，子弹晚到几刻它就跑出了瞄的地方。世界停着，人照样开枪，打没打中照样由服务器判
        o.server.execute_console("tick freeze");
        let feet = person(&mut o.server, |g| g.player.pos).expect("在世界里");
        let at = feet + DVec3::Z * 4.0;
        let mobs = |s: &mut DedicatedServer| s.game_mut().mobs.list.iter().map(|m| (m.id, m.kind.spec().name, m.bbox(), m.health)).collect::<Vec<_>>();
        let out = o.server.execute_console(&format!("summon minecraft:cow {} {} {}", at.x, at.y, at.z));
        let all = mobs(&mut o.server);
        let [(id, "cow", body, full)] = all[..] else { panic!("前提：只有召唤出来的那只牛，没有别的挡着：{out:?}，{all:?}") };
        let eye = o.eye();
        let dir = ((body.min + body.max) * 0.5 - eye).normalize();
        o.ask.send_to_server(Ask::Fire { off: false, aiming: true, eye: eye.into(), muzzle: (eye + dir * 0.5).into(), dirs: vec![dir.into()], target: None, seen: 12.5 });
        o.wait("打出去了", |s| held(s).loaded() == 29);
        // 打死了就不在了
        let now = mobs(&mut o.server);
        assert!(now.iter().all(|c| c.0 != id || c.3 < full), "牛 {id} 应当掉血：从 {eye} 往 {dir} 打，现在 {now:?}");
    });
}

// pointblank / 联机时开枪 / 联机装弹和换模式
#[test]
fn 联机装弹和换模式() {
    installed(concat!(module_path!(), "::联机装弹和换模式"), |_| {
        let mut o = Online::new(loaded_gun("ak47", 10));
        let b = o.gun();
        let round = item(b.rounds()[0], 64);
        person(&mut o.server, |g| g.inv.items[9] = Some(round));
        o.ask.send_to_server(Ask::Load { off: false, count: 5 });
        o.wait("装上了", |s| held(s).loaded() == 15);
        assert_eq!(person(&mut o.server, |g| g.inv.items[9].clone().map(|s| s.count)).flatten(), Some(59));

        let mut next = o.gun();
        next.next_mode();
        let want = next.mode().map(|m| m.name.clone());
        assert_ne!(want, b.mode().map(|m| m.name.clone()), "前提：不止一种模式");
        o.ask.send_to_server(Ask::NextMode);
        o.wait("换过去了", |s| held(s).mode().map(|m| m.name.clone()) == want);
    });
}

// pointblank / 联机时开枪 / 联机扔手雷
#[test]
fn 联机扔手雷() {
    installed(concat!(module_path!(), "::联机扔手雷"), |(host, _, _)| {
        let mut o = Online::new(item("grenade", 3));
        let eye = o.eye();
        o.ask.send_to_server(Ask::Throw { eye: eye.into(), dir: DVec3::Y.into() });
        o.wait("扔出去了", |s| s.game_mut().lv.attachments.get_data(host.arms).flying() == 1);
        assert_eq!(person(&mut o.server, |g| g.inv.items[0].clone().map(|s| s.count)).flatten(), Some(2));
    });
}

/// 先用 `take` 把配件拿到鼠标上，同一帧点改枪界面的配件格。来回很多次：两样走的不是一条通道的话，总有一次会反过来。
fn part_after(mode: &str, take: impl Fn(&mut Game, Stack) -> Action) {
    let gun = item("ak47", 1);
    let fits = stack::build(&gun);
    let good = data::data().defs.iter().filter(|d| d.part.is_some()).map(|d| d.id).find(|&id| bench::takes(&fits, id)).expect("前提：有装得上的");
    let part = Stack::new(good, 1);
    let mut o = Online::new(gun.clone());
    o.server.execute_console(&format!("gamemode {mode} Alice"));
    for i in 0..20 {
        let first = person(&mut o.server, |g| {
            (g.inv.items, g.inv.carried, g.inv.selected) = ([const { None }; 36], None, 0);
            g.inv.items[0] = Some(gun.clone());
            take(g, part.clone())
        })
        .expect("Alice 在世界里");
        o.wait("手里又是空枪", |_| true);
        o.r.act(first);
        o.ask.send_to_server(Ask::Part { path: "/".into(), at: None, shift: false });
        o.wait("配件装上了", |s| held(s).parts.iter().any(|p| p.id == part.id));
        assert_eq!(person(&mut o.server, |g| g.inv.carried.clone()), Some(None), "第 {i} 次：鼠标上空了");
    }
}

// pointblank / 联机时开枪 / 按发出的先后（配件从背包里拿）
#[test]
fn 按发出的先后_点格子() {
    installed(concat!(module_path!(), "::按发出的先后_点格子"), |_| {
        part_after("survival", |g, part| {
            g.inv.items[9] = Some(part);
            let slot = g.menu.slots.iter().position(|r| *r == SlotRef::Inv(9)).expect("自己的物品栏里有这一格");
            Action::ContainerClick { container_id: 0, slot_num: slot as i16, button_num: 0, input: ContainerInput::Pickup }
        });
    });
}

// pointblank / 联机时开枪 / 按发出的先后（配件从创造模式的物品页拿）
#[test]
fn 按发出的先后_创造模式() {
    installed(concat!(module_path!(), "::按发出的先后_创造模式"), |_| part_after("creative", |_, part| Action::Ui(UiAct::CreativeCarried(Some(part)))));
}
