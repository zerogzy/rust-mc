//! 场景测试：单人的服务端在自己的线程上时客户端那一半（openspec 变更 server-thread，`specs/integrated-server/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。`App` 要窗口，这里照它的次序自己走。服务端那一半在
//! `crates/server/tests/scenario/integrated_server.rs`。

use std::sync::Arc;
use std::time::{Duration, Instant};

use game::access::EditWorld;
use glam::DVec3;
use server::integrated::{Extras, Opening, Started};
use server::world::session::{Create, Place};
use server::{IntegratedServer, WorldSetup};
use sim::player::GameMode;
use world::lod::LodStreamer;
use world::stream::Streamer;

use crate::WorldEdit;
use crate::beside::{Beside, Coming, PanelWorld, Plan, Ready, wait_login};

/// 只供场景测试核对权威状态，禁止在游戏帧里等待服务端。
pub(crate) fn inspect<R: Send + 'static>(b: &Beside, f: impl FnOnce(&mut ::game::Game, &mut server::world::StoreEdit) -> R + Send + 'static) -> R {
    b.on_server(f).expect("单人服务端还在")
}
use crate::gui::menu::{Menu, Page};
use crate::camera::Controller;
use crate::options::Act;
use crate::replica::{Replica, chunk};
use crate::scenario_chunk_sync::{POOLS, id};
use crate::scenario_remote_world::{LONG, TempDir, nap};

const VIEW: i32 = 4;

struct Single {
    c: Controller,
    st: Streamer,
    lod: LodStreamer,
    fx: crate::fx::Fx,
    /// 收到过的列，后来卸掉的也在。
    arrived: std::collections::HashSet<(i32, i32)>,
}

impl Single {
    fn open(dir: &TempDir) -> Single {
        Single::with(dir, WorldSetup::plain(), Default::default())
    }

    fn opening(dir: &TempDir, setup: WorldSetup, client: Arc<protocol::NetworkRegistry>) -> Opening {
        Opening {
            setup,
            saves: Some(dir.0.clone()),
            dir_name: "World".into(),
            new: Create { name: "World".into(), seed: 42, mode: GameMode::Creative, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None },
            extra_packs: Vec::new(),
            debug: None,
            place: Place::Last,
            time: Some(6000.0),
            view: VIEW,
            sim_radius: VIEW,
            far: 0,
            me: protocol::GameProfile::offline("Alice"),
            client,
            lan: None,
        }
    }

    fn with(dir: &TempDir, setup: WorldSetup, client: Arc<protocol::NetworkRegistry>) -> Single {
        Single::start(Single::opening(dir, setup, client))
    }

    fn start(opening: Opening) -> Single {
        let hooks = opening.setup.hooks.clone();
        let Started { server, mut connection, extras, terrain, .. } = IntegratedServer::start(opening).unwrap_or_else(|e| panic!("开不了：{e}"));
        let mut replica = Replica { chunk: chunk::Chunks::beside(terrain.height()), ..Default::default() };
        wait_login(&server, &mut connection, &mut replica).unwrap();
        // 占位的位置和模式都和服务端的不同，要由它改过来
        let mut c = Controller::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Survival);
        // 照 `session::shadow`
        c.game.lv.set_hooks(hooks.clone());
        c.game.mobs.set_hooks(hooks);
        c.join(connection, replica);
        c.local.beside = Some(Beside::new(server, extras));
        let st = Streamer::beside(terrain.clone(), VIEW, POOLS.clone());
        let lod = LodStreamer::new(terrain, ((VIEW - 1) * 16) as f32, 0, POOLS.clone());
        let mut s = Single { c, st, lod, fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)), arrived: Default::default() };
        s.wait("脚下的区块到了，人站到地上", |s| s.c.replica.position.placed && s.c.game.player.on_ground);
        s
    }

    /// 服务端那边几格区块以内在走。
    fn walks(&self) -> i32 {
        self.beside().on_server(|g, _| g.sim_radius).unwrap()
    }

    fn beside(&self) -> &Beside {
        self.c.local.beside.as_ref().unwrap()
    }

    /// `App::deliver_chunks`。
    fn deliver(&mut self) {
        let extras = self.beside().take();
        let c = &mut self.c;
        let changes = c.local.chunks(&mut self.st.store, &mut c.replica);
        self.arrived.extend(changes.iter().filter_map(|c| if let world::chunks::Change::Load(at, _) = c { Some(*at) } else { None }));
        self.st.receive(changes);
        for Extras { lights, tops, edits, .. } in extras {
            // 说的那些列都已经收到了。光照还在算的时候人传送走了，列到了又卸掉，光照才到：这不算先到
            for l in &lights {
                assert!(self.arrived.contains(&l.col), "光照比列先到：{:?}", l.col);
            }
            self.st.give(lights, tops, edits);
        }
        self.beside().wake();
    }

    fn frame(&mut self) {
        self.st.update_data(self.c.column(), (0.0, 0.0));
        self.deliver();
        self.c.frame(0.05, &mut WorldEdit(&mut self.st, &self.lod), &mut self.fx);
        self.deliver();
        self.c.remote_menus();
        assert_eq!(self.c.replica.lost, None, "断开了");
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Single) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.frame();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}；人在 {}", self.c.game.player.pos);
            // 一帧走一刻，和服务端差不多快
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn put(&self, p: [i32; 3], name: &'static str) {
        assert_eq!(self.beside().on_server(move |_, w| w.apply(&[(p, id(name))])), Some(true), "前提：{name} 放得下");
    }

    fn there(&self, [x, y, z]: [i32; 3]) -> Option<world::BlockId> {
        self.beside().on_server(move |_, w| w.store.block(x, y, z)).flatten()
    }
}

// integrated-server / 世界在自己的线程上走 / 进得去：方块、光照都是服务端给的，自己不算
#[test]
fn 进到自己的世界() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    assert_eq!(s.c.game.player.mode, GameMode::Creative, "模式照服务端的");
    let col = s.c.column();
    s.wait("脚下的光照到了", |s| s.st.lights.column(col.0, col.1).is_some());
    let theirs = s.beside().on_server(move |_, w| w.lights().column(col.0, col.1)).flatten().unwrap();
    assert!(std::sync::Arc::ptr_eq(&theirs, &s.st.lights.column(col.0, col.1).unwrap()), "同一份光照");
    assert_eq!(s.st.block(col.0 * 16, -61, col.1 * 16), s.there([col.0 * 16, -61, col.1 * 16]), "地面一样");
}

// integrated-server / 世界在自己的线程上走 / 挖一格：当场没了，服务端也认
// chunk-replica / 单人的区块经内存连接当场送到 / 在自己的线程上挖一格
#[test]
fn 挖一格() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    s.c.game.player.x_rot = 90.0;
    let p = (s.c.game.player.pos - DVec3::Y * 0.5).floor().as_ivec3();
    let at = [p.x, p.y, p.z];
    assert_ne!(s.st.block(p.x, p.y, p.z), Some(world::AIR), "前提：脚下是地面");
    s.c.act(Act::Attack, true);
    s.frame();
    s.c.act(Act::Attack, false);
    assert_eq!(s.st.block(p.x, p.y, p.z), Some(world::AIR), "不等服务端，当场就没了");
    s.wait("服务端办了、确认了", |s| s.there(at) == Some(world::AIR) && s.c.replica.chunk.pending.is_empty());
    assert_eq!(s.st.block(p.x, p.y, p.z), Some(world::AIR), "确认以后还是没有");
}

// 设置页的模拟距离（原版 `simulationDistance`）：服务端照它走，不超过渲染距离；主手也传得过去
#[test]
fn 模拟距离和主手() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    for (view, sim, walks) in [(12, 5, 5), (12, 12, 12), (4, 12, 4)] {
        s.beside().set_view(view, sim, 0);
        assert_eq!(s.walks(), walks, "渲染距离 {view}、模拟距离 {sim}");
    }
    for (main_hand, left) in [(crate::options::MainHand::Left, true), (crate::options::MainHand::Right, false)] {
        s.c.apply_options(&crate::options::Options { main_hand, ..Default::default() });
        s.wait("服务端知道换了手", |s| s.beside().on_server(|g, _| g.player.left_handed) == Some(left));
    }
}

// integrated-server / 两刻之间办包 / 没确认的格子：同一列别处变了，自己刚改的还在；服务端说的记着
#[test]
fn 没确认的格子() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let feet = s.c.game.player.pos.floor().as_ivec3();
    let (x, z) = ((feet.x >> 4) * 16, (feet.z >> 4) * 16);
    let (mine, other) = ([x + 2, 100, z + 2], [x + 9, 100, z + 9]);
    // 只改手里的，不发给服务端，所以一直没确认
    let chunk = &mut s.c.replica.chunk;
    chunk.pending.start(DVec3::ZERO);
    assert!(chunk.predict(mine, id("gold_block")), "前提：预测了一格");
    chunk.pending.stop();

    s.put(other, "stone");
    let see = |s: &Single, [x, y, z]: [i32; 3]| s.st.block(x, y, z);
    s.wait("别处的改动到了", |s| see(s, other) == Some(id("stone")));
    assert_eq!(see(&s, mine), Some(id("gold_block")), "自己改的那格没被整列盖掉");
    assert_eq!(s.c.replica.chunk.block(mine), id("gold_block"));

    // 服务端说那一格其实是石头：先记着，画面不变
    s.put(mine, "stone");
    s.put(other, "dirt");
    s.wait("后一处改动到了", |s| see(s, other) == Some(id("dirt")));
    assert_eq!(see(&s, mine), Some(id("gold_block")), "还没确认，画面不变");
    let known: Vec<_> = s.c.replica.chunk.pending.end_up_to(i32::MAX).into_iter().map(|k| (k.0, k.1)).collect();
    assert_eq!(known, [(mine, id("stone"))], "确认时要换成的是服务端后来说的");
}

// integrated-server / 暂停 / 停住再接着走：客户端这头
#[test]
fn 停住() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let ticks = |s: &Single| s.beside().on_server(|g, _| g.ticks).unwrap();
    s.c.local.beside.as_mut().unwrap().pause(true);
    let stopped = ticks(&s);
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        s.deliver();
        nap();
    }
    assert_eq!(ticks(&s), stopped, "停着");
    s.c.local.beside.as_mut().unwrap().pause(false);
    s.wait("接着走", |s| ticks(s) > stopped);
}

// integrated-server / 手里的世界照抄刻数和天色 / 夜里下雨
#[test]
fn 影子的刻数和天色() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    assert_eq!(s.c.game.lv.sky_darken(), 0, "前提：中午");
    s.beside().post(|g, _| {
        g.time.set(18_000.0);
        g.lv.weather.set(1, 100_000);
    });
    s.wait("天黑了、下雨了", |s| s.c.game.lv.is_night() && s.c.game.lv.weather.is_raining());
    let from = s.c.game.lv.time;
    s.wait("刻数在走", |s| s.c.game.lv.time > from + 5);
    let there = s.beside().on_server(|g, _| g.lv.time).unwrap();
    let here = s.c.game.lv.time;
    assert!(here.abs_diff(there) < 100, "和服务端的是同一个数：这边 {here}，那边 {there}");
}

// integrated-server / 开发面板改服务端的世界 / 拖时刻、改倍速、换天气
#[test]
fn 面板() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    // 画了一帧，什么也没动：服务端的不变
    let old = PanelWorld::of(&s.c);
    old.clone().apply(&old, &mut s.c);
    let look = |s: &Single| s.beside().on_server(|g, _| (g.time.now(), g.time.speed, g.time.paused, g.lv.weather.raining)).unwrap();
    let (t, speed, paused, raining) = look(&s);
    assert!((6000.0..7000.0).contains(&t) && speed == 1.0 && !paused && !raining, "{t} {speed} {paused} {raining}");

    let old = PanelWorld::of(&s.c);
    let mut new = old.clone();
    new.time.set(13_000.0);
    (new.time.speed, new.time.paused) = (50.0, true);
    new.weather.set(2, 18_000);
    new.apply(&old, &mut s.c);
    assert_eq!(look(&s), (13_000.0, 50.0, true, true));
    s.wait("画面上也是", |s| s.c.replica.level.clock.now() == 13_000.0 && s.c.replica.level.weather.raining);

    // 只松开暂停：时刻从停着的地方接着走，不倒回去
    let old = PanelWorld::of(&s.c);
    assert!(old.time.speed == 50.0 && old.time.paused, "面板记得上次改的");
    let mut new = old.clone();
    new.time.paused = false;
    new.apply(&old, &mut s.c);
    s.wait("按 50 倍走", |s| s.c.replica.level.clock.now() > 13_500.0);
    assert!(look(&s).3, "天气没动");
}

// player-state / 睡觉由服务端说 / 躺下，点起床
#[test]
fn 睡觉() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let head = s.c.game.player.pos.floor().as_ivec3() + glam::IVec3::X * 2;
    let r = world::blocks::reg();
    let bed = |part| r.with(r.with(id("red_bed"), "facing", "north"), "part", part);
    let cells = [(head.to_array(), bed("head")), ((head + glam::IVec3::Z).to_array(), bed("foot"))];
    s.beside().post(move |g, w| {
        w.apply(&cells);
        g.time.set(18_000.0);
        g.sleep = Some((head, 0));
    });
    s.wait("躺下了，屏幕在变黑", |s| s.c.game.sleep.is_some_and(|b| b.0 == head) && s.c.game.sleep_timer > 5);
    s.c.get_up(&mut WorldEdit(&mut s.st, &s.lod));
    assert!(s.c.game.sleep.is_some(), "服务端说了才起来");
    s.wait("起来了", |s| s.c.game.sleep.is_none());
    assert_eq!(s.beside().on_server(|g, _| g.sleep), Some(None));
    s.wait("站到服务端说的床边", |s| {
        let there = s.beside().on_server(|g, _| g.player.pos).unwrap();
        there.distance(s.c.game.player.pos) < 0.5
    });
}

// player-state / 烟花的推力 / 两枚
#[test]
fn 烟花的推力() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    s.beside().post(|g, _| {
        let rocket = sim::firework::Rocket { pos: g.player.pos, old: g.player.pos, vel: DVec3::ZERO, firework: Default::default(), life: 0, lifetime: 40, rider: g.id, angled: false };
        g.lv.rockets.extend(std::array::from_fn::<_, 2, _>(|_| rocket.clone()));
    });
    s.wait("两枚在推", |s| s.c.game.player.boost == 2);
    s.wait("烧完了", |s| s.c.game.player.boost == 0);
}

// integrated-server / 指南针指向世界出生点 / 改出生点
#[test]
fn 指南针() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let first = s.beside().on_server(|g, _| g.world_spawn).flatten().expect("前提：超平坦世界有出生点");
    s.wait("进来就知道", |s| s.c.game.world_spawn == Some(first));
    for at in [glam::IVec3::new(20, 64, 20), glam::IVec3::new(300, 70, -40)] {
        s.beside().post(move |g, _| g.world_spawn = Some(at));
        s.wait("设了、改了都知道", |s| s.c.game.world_spawn == Some(at));
        assert_eq!(s.beside().on_server(|g, _| g.home()), Some(s.c.game.home()), "指南针指的地方一样");
    }
}

// net-commands / 聊天栏的一行走上行包 / 在自己的线程上执行命令
#[test]
fn 执行命令() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    s.c.send_line("/setblock 3 100 3 minecraft:gold_block");
    s.wait("放上了，画面上也看得到", |s| s.st.store.block(3, 100, 3) == Some(id("gold_block")));
    s.wait("说了结果", |s| s.c.take_lines(&|k, _| k.to_string()).iter().any(|l| l.0.contains("commands.setblock.success")));
}

// player-movement / 服务端转头 / 单人分线程转头不改变传送编号
#[test]
fn 分线程转头不传送() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let id = s.c.replica.position.last_teleport();
    s.c.send_line("/rotate @s 57 -24");
    s.wait("转向到了客户端", |s| (s.c.game.player.y_rot, s.c.game.player.x_rot) == (57.0, -24.0));
    assert_eq!(s.c.replica.position.last_teleport(), id);
}

// net-commands / 补全读收到的命令树 / 在自己的线程上问服务端
#[test]
fn 补全问服务端() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let pack = dir.0.join("World").join("datapacks").join("rmc-test-pack");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#).unwrap();
    let enabled = |s: &Single| s.beside().on_server(|g, _| g.cmd.engine.packs().is_enabled("file/rmc-test-pack")).unwrap();
    s.c.send_line("/reload");
    s.wait("数据包启用了", |s| enabled(s));
    s.c.send_line("/datapack disable \"file/rmc-test-pack\"");
    s.wait("数据包停用了", |s| !enabled(s));

    let hints = |s: &Single| crate::commands::hints("datapack enable", &s.c);
    let has = |s: &Single| hints(s).iter().any(|h| h == "\"file/rmc-test-pack\"");
    assert!(!has(&s), "还没问");
    assert!(s.c.replica.commands.ask().is_some_and(|p| s.c.local.connection.send(p).is_ok()), "有要问的");
    s.wait("回答到了", |s| has(s));
    assert!(s.c.replica.commands.ask().is_none(), "只问一次");
}

// block-entity-sync / 单人的方块实体同一刻送到 / 在自己的线程上
#[test]
fn 方块实体() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let at = glam::IVec3::new(3, 100, 3);
    s.put(at.to_array(), "oak_sign");
    s.beside().post(move |g, _| _ = g.lv.entities.insert(at, crate::scenario_block_entity_sync::sign("你好")));
    s.wait("字到了", |s| s.c.replica.block_entities.get(at) == Some(&crate::scenario_block_entity_sync::sign("你好")));
}

// integrated-server / 占位的世界不读数据包 / 没读
#[test]
fn 占位的世界不读数据包() {
    let o = crate::session::shadow(VIEW, &POOLS, &Default::default(), crate::hooks::shared(), true);
    let engine = &o.camera.game.cmd.engine;
    assert!(engine.functions().is_empty() && engine.gaps().is_empty() && engine.failed().is_empty());
    assert!(engine.packs().jar().is_none(), "官方 jar 也没打开");
    assert!(o.save.is_none(), "不碰存档");
}

// compat-bridge-players / 同一个进程里跟着服务端的客户端（两个场景都要这条线程先说明过；真客户端里数次数的结果写在提交说明里）
//
// 每条线程各记各的，所以在新开的线程里看。
#[test]
fn 占位的世界跟着服务端() {
    let shadow = |beside| _ = crate::session::shadow(VIEW, &POOLS, &Default::default(), crate::hooks::shared(), beside);
    std::thread::spawn(move || {
        use jvmbridge::{Role, role};
        assert_eq!(role(), Role::Server, "没开过世界的线程");
        shadow(true);
        assert_eq!(role(), Role::Client { beside: true }, "服务端在同一个进程里");
        assert_eq!(std::thread::spawn(role).join().unwrap(), Role::Server, "别的线程（服务端）不受影响");
        shadow(false);
        assert_eq!(role(), Role::Client { beside: false }, "换到别的进程的服务器");
    })
    .join()
    .unwrap();
}

// integrated-server / 单人默认在自己的线程上 / 平常玩、跑分、老的测试视图
#[test]
fn 默认() {
    let args = crate::Args::default;
    assert!(args().beside(&["appleskin"]), "平常玩");
    assert!(crate::Args { world: Some("甲".into()), ..args() }.beside(&[]));
    assert!(crate::Args { bench: Some(10.0), offscreen: true, ..args() }.beside(&[]), "跑分量的是玩家用的那条路");
    let old = [
        crate::Args { ui_test: Some("thunder".into()), ..args() },
        crate::Args { test_walk: true, ..args() },
        crate::Args { test_edit: true, ..args() },
        crate::Args { fly: Some(30.0), ..args() },
    ];
    assert!(old.iter().all(|a| !a.beside(&[])), "直接改手里的世界的那些");
    assert!(crate::Args { server_thread: Some(true), test_walk: true, ..args() }.beside(&[]), "写了的照写的");
    assert!(!crate::Args { server_thread: Some(false), ..args() }.beside(&[]));
}

// integrated-server / 单人默认在自己的线程上 / 装着联机时还缺功能的模组
#[test]
fn 有缺口的模组() {
    let args = crate::Args::default;
    for (id, _) in crate::beside::GAPS {
        assert!(modlist::ALL.iter().any(|m| m.id == *id), "没有编号是 {id} 的模组，写错了就等于没拦");
    }
    // 清单现在是空的，拿一条假的看它拦不拦
    for gaps in [crate::beside::GAPS, &[("jei", "例子")]] {
        for (id, what) in gaps {
            assert!(!args().beside_with(gaps, &["appleskin", id]), "{id} 还缺{what}");
            assert!(crate::Args { server_thread: Some(true), ..args() }.beside_with(gaps, &[id]), "写了的照写的");
        }
        assert!(args().beside_with(gaps, &["appleskin"]), "没装着的不管");
    }
}

// integrated-server / 单人默认在自己的线程上 / 默认装的模组
#[test]
fn 默认装的模组没有缺口() {
    let mods: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    let bad: Vec<_> = crate::beside::GAPS.iter().filter(|g| mods.contains(&g.0)).collect();
    assert!(crate::Args::default().beside(&mods), "默认装着有缺口的 {bad:?}，平常玩就还在走老路");
}

// carryon / 别人看得见搬着的东西 / 单人的服务端在自己的线程上
#[test]
fn 装着搬运模组() {
    crate::testkit::with_mods(concat!(module_path!(), "::装着搬运模组"), &[&carryon::MOD], || {
        assert!(crate::Args::default().beside(&["carryon"]), "装着它也走新路");
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let client = server::payloads::client_registry(&hooks, crate::replica::down).unwrap();
        let dir = TempDir::new();
        let mut s = Single::with(&dir, WorldSetup { hooks: hooks.clone(), ..WorldSetup::plain() }, client);
        let at = (s.c.game.player.pos + DVec3::Z * 2.0).floor().as_ivec3();
        s.put(at.to_array(), "chest");
        s.beside().post(move |g, _| {
            g.inv.items = [const { None }; 36];
            let mut items = vec![None; 27];
            items[0] = sim::item::Stack::named("diamond", 3);
            g.lv.restore(at, sim::level::Kind::Chest, sim::level::BlockEntity { items, ..Default::default() });
        });
        let chest = id("chest");
        s.wait("看见箱子，手空着", |s| s.st.block(at.x, at.y, at.z) == Some(chest) && s.c.game.inv.items.iter().all(|i| i.is_none()));

        let content = modapi::client::ClientContent::of(&hooks);
        let key = content.keys().iter().find(|k| k.name() == carryon::client::CARRY_KEY).expect("登记过");
        key.press();
        s.c.act(Act::Sneak, true);
        s.wait("服务端知道搬运键按着", |s| {
            let pressed = |g: &mut game::Game| {
                let k = g.lv.hooks.attachment::<carryon::State>("carryon:state").unwrap();
                g.player.keys.shift && g.player.attachments.get(k).is_some_and(|s| s.key_pressed)
            };
            s.beside().on_server(move |g, _| pressed(g)) == Some(true)
        });
        (s.c.game.player.y_rot, s.c.game.player.x_rot) = (0.0, 30.0);
        s.frame();
        s.c.act(Act::Use, true);
        s.frame();
        s.c.act(Act::Use, false);
        s.wait("手里的影子知道搬着箱子，手占着", |s| {
            let g = &s.c.game;
            let held = crate::testkit::carried(&g.player, &g.lv.hooks);
            g.inv.hands.busy && matches!(held, Some(carryon::Carry::Block(b)) if world::blocks::reg().block(b.state).name == "chest")
        });
        s.wait("箱子离开了地面", |s| s.st.block(at.x, at.y, at.z) == Some(world::AIR));
        key.release();
        s.c.act(Act::Sneak, false);
    });
}

fn plan(dir: &TempDir) -> Plan {
    Plan::plain(Single::opening(dir, WorldSetup::plain(), Default::default()))
}

/// 一毫秒问一次，等到开好或者开不了；返回问了几次。
#[track_caller]
fn come(coming: &Coming) -> (u32, Result<Ready, String>) {
    let end = Instant::now() + LONG;
    let mut asked = 1;
    loop {
        if let Some(r) = coming.poll() {
            return (asked, r);
        }
        assert!(Instant::now() < end, "一直没开好");
        asked += 1;
        nap();
    }
}

// integrated-server / 开世界时画面照走 / 点下去马上返回
#[test]
fn 点下去马上返回() {
    let dir = TempDir::new();
    let from = Instant::now();
    let coming = plan(&dir).spawn().unwrap();
    let took = from.elapsed();
    assert!(took < Duration::from_millis(50), "画面停了 {took:?}");
    assert!(coming.poll().is_none(), "前提：这时还没开好，不是同步开的");
    let (asked, ready) = come(&coming);
    assert!(asked > 1);
    assert!(ready.is_ok_and(|r| r.new), "开好了，记着是新建的");
    assert!(dir.0.join("World").join("world.json").exists(), "新建的当场存了");
}

// integrated-server / 开世界时画面照走 / 开不了的退回菜单
#[test]
fn 开不了的退回菜单() {
    let dir = TempDir::new();
    std::fs::create_dir_all(dir.0.join("World")).unwrap();
    std::fs::write(dir.0.join("World").join("world.json"), "不是 JSON").unwrap();
    let coming = plan(&dir).spawn().unwrap();
    let why = come(&coming).1.err().expect("存档是坏的，应该开不了");
    assert!(!why.is_empty());

    let mut g = crate::gui::Gui::new(None, None, "zh_cn");
    g.resize(1280, 720);
    let mut o = crate::options::Options::default();
    let mut m = Menu::title(&mut g, &o, false);
    m.open(Page::Worlds, &g, &o);
    // 一个世界都没有的机器上，打开世界列表直接到新建世界
    let (under, depth) = (m.page(), m.depth());
    assert!(matches!(under, Page::Worlds | Page::Create), "{under:?}");
    m.start_loading();
    assert_eq!((m.page(), m.page().id()), (Page::Loading, "minecraft:menu/level_loading"));
    m.key(&mut g, &mut o, winit::keyboard::KeyCode::Escape, None, false, false, false, &mut || None);
    assert_eq!(m.page(), Page::Loading, "Esc 关不掉");
    m.failed_loading("打不开".into(), why);
    assert_eq!((m.page(), m.depth()), (Page::Message, depth + 1), "加载画面换成说明");
    m.back();
    assert_eq!((m.page(), m.depth()), (under, depth), "回到开世界之前的那一页");
}

// integrated-server / 开世界时画面照走 / 开到一半退出
#[test]
fn 开到一半退出() {
    let dir = TempDir::new();
    let coming = plan(&dir).spawn().unwrap();
    assert!(coming.poll().is_none(), "前提：还没开好");
    coming.abandon();
    assert!(dir.0.join("World").join("world.json").exists(), "存好了");
    // 存档的锁放开了，读得了
    drop(Single::open(&dir));
}

// integrated-server / 平常的一帧不进服务端线程 / 源码里没有
#[test]
fn 源码里没有() {
    /// 要等服务端答的地方，都不在平常的一帧里。
    const MAY: [&str; 2] = ["beside.rs", "scenario_beside.rs"];
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) -> usize {
        let mut seen = 0;
        for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                seen += walk(&e, out);
            } else if e.extension().is_some_and(|x| x == "rs") {
                seen += 1;
                if std::fs::read_to_string(&e).unwrap().contains(".on_server(") {
                    out.push(e.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        seen
    }
    let mut found = Vec::new();
    let seen = walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert!(seen > 100, "前提：扫到了源码，只有 {seen} 个文件");
    found.sort();
    assert_eq!(found, MAY, "平常的一帧里等服务端，画面就会跟着它卡");
    // 名单里的那个文件只有世界选项页一处
    let own = include_str!("beside.rs");
    assert_eq!(own.matches(".on_server(").count(), 1, "beside.rs 里只有世界选项页问现值");
}

/// 地图上「传送到这里」走的那条路（`modframe::Level`）。
fn map_teleport(c: &mut Controller, st: &mut Streamer, x: f64, y: Option<f64>, z: f64) {
    use modapi::client::frame::ClientLevel;
    let hooks = c.game.lv.hooks.clone();
    let mut level = crate::modframe::Level { camera: c, streamer: st, hooks: &hooks, pools: &POOLS, textures: Default::default(), save_dir: None, loading: false, view: None };
    level.teleport(x, y, z);
}

// integrated-server / 模组传送玩家 / 传到没加载的地方
// 引入：单人的服务端搬到自己的线程上以后，地图的传送只挪了客户端的影子，服务端不知道，两边互相等
#[test]
fn 地图传送到远处() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let home = s.c.column();
    // 近处、很远、更远、再回来；最后一次给了高度
    for (x, y, z) in [(40.5, None, 8.5), (339_797.5, None, -260_944.5), (-1_200_000.5, None, 900_000.5), (8.5, None, 8.5), (5_000.5, Some(-50.0), 5_000.5)] {
        map_teleport(&mut s.c, &mut s.st, x, y, z);
        s.wait("到了那里，站在地面上", |s| {
            let p = &s.c.game.player;
            (p.pos.x, p.pos.z) == (x, z) && (p.pos.y + 60.0).abs() < 1e-6 && p.on_ground
        });
        // 往下掉是客户端自己先算、再报给服务端的，服务端晚几刻才落地
        s.wait("服务端也在那里", |s| s.beside().on_server(|g, _| g.player.pos).unwrap().distance(s.c.game.player.pos) < 0.1);
        let (cx, cz) = s.c.column();
        s.wait("周围的区块都到了", |s| (-VIEW..=VIEW).flat_map(|dx| (-VIEW..=VIEW).map(move |dz| (dx, dz))).filter(|(dx, dz)| dx * dx + dz * dz <= VIEW * VIEW).all(|(dx, dz)| s.st.store.column_loaded((cx + dx) * 16, (cz + dz) * 16)));
        if (cx - home.0).abs() > 2 * VIEW + 8 {
            assert!(!s.st.store.column_loaded(home.0 * 16, home.1 * 16), "原来的地方卸掉了");
        }
    }
    // 命令走的是另一条路
    s.c.send_line("/tp @s 700000.5 -50 700000.5");
    s.wait("用命令也到得了", |s| {
        let p = &s.c.game.player;
        (p.pos.x, p.pos.z) == (700_000.5, 700_000.5) && p.on_ground
    });
}

// integrated-server / 模组传送玩家 / 传到海上
#[test]
fn 地图传送到海上() {
    let dir = TempDir::new();
    let mut opening = Single::opening(&dir, WorldSetup::plain(), Default::default());
    // 到处是 4 格深的水，最上面一层是 y = -60；找不到旱地
    let layers = serde_json::json!([{ "block": "minecraft:bedrock", "height": 1 }, { "block": "minecraft:water", "height": 4 }]);
    opening.new.settings = Some(serde_json::json!({ "settings": { "layers": layers } }));
    // 创造的人飞着，出生时才停得住
    let mut s = Single::start(opening);
    // 第二次让服务端以为他看得比实际远（服务器把视距改小了就是这样）：等不到的列只等几秒，这几秒里停着
    for (x, view) in [(300_000, None), (600_000, Some(32))] {
        if let Some(v) = view {
            s.beside().on_server(move |g, _| g.client.view_distance = v).unwrap();
        }
        map_teleport(&mut s.c, &mut s.st, x as f64 + 0.5, None, 8.5);
        let mut held = 0;
        s.wait("放到水面上", |s| {
            let p = s.c.game.player.pos;
            if (p.x, p.z) != (x as f64 + 0.5, 8.5) {
                return false;
            }
            if p.y > 0.0 {
                assert_eq!(p.y, game::Game::LANDING_Y, "找落脚的地方时往下掉了");
                held += s.st.store.column_loaded(x, 8) as u32;
                return false;
            }
            true
        });
        assert!(view.is_none() || held > 0, "前提：区块到了以后还找了一会儿");
    }
    let there = s.beside().on_server(|g, _| (g.spawned, g.player.pos)).unwrap();
    assert!(there.0 && there.1.y > -62.0, "服务端放下来了，不在海底：{there:?}");
}

// integrated-server / 模组传送玩家 / 连着传
#[test]
fn 地图连着传送() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    for i in 0..6 {
        let far = if i % 2 == 0 { 339_797.5 } else { 8.5 };
        map_teleport(&mut s.c, &mut s.st, far, None, 8.5);
        // 不等加载好就传下一次
        s.frame();
    }
    map_teleport(&mut s.c, &mut s.st, -250_000.5, None, 70_000.5);
    s.wait("停在最后一次的地方", |s| {
        let p = &s.c.game.player;
        (p.pos.x, p.pos.z) == (-250_000.5, 70_000.5) && p.on_ground
    });
}

// player-movement / 服务端挪他 / 传到没加载的地方：区块还没好，先告诉他新位置
#[test]
fn 先告诉新位置() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let before = s.c.replica.position.last_teleport();
    // 那里的列一直生成不出来也要先知道自己在哪，所以在服务端的同一次里看
    let out = s.beside().on_server(|g, _| {
        g.teleport(700_000.5, None, 8.5);
        g.walks.as_ref().map(|w| w.out.iter().map(|p| p.pos.x).collect::<Vec<_>>())
    });
    assert_eq!(out.flatten(), Some(vec![700_000.5]), "当场排好了要告诉他的");
    s.wait("客户端到了", |s| s.c.game.player.pos.x == 700_000.5);
    assert!(s.c.replica.position.last_teleport() > before);
}

// 复现：单人的房主每刻只收到箭的位置，收不到朝向和扎着没有，箭不低头，扎进去不抖，药箭扎着还照飞着的冒粒子
#[test]
fn 自己世界里的箭() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let at = s.c.game.player.pos + DVec3::new(2.0, 2.0, 2.0);
    let item = id("stone");
    let shoot = move |g: &mut game::Game| {
        // 抛的角度是 76 度。朝向是慢慢跟过去的，开头比它陡，才会从头到尾只往下低
        let mut shot = sim::mob::Shot::arrow_replica(9_000, at, item, 0.0, 80.0);
        // 抛高一点，飞 2 秒左右：机器卡一下也看得到它落地
        shot.vel = DVec3::new(0.0, 0.8, 0.2);
        g.mobs.shots = vec![shot];
    };
    s.beside().on_server(move |g, _| shoot(g)).expect("服务端在");
    let arrow = |s: &Single| s.c.replica.entities.shots().first().and_then(|x| x.arrow);
    s.wait("看见箭", |s| arrow(s).is_some());
    let (mut pitch, mut shakes) = (vec![], vec![]);
    s.wait("箭扎在地上，抖完了", |s| {
        let a = arrow(s).expect("箭还在");
        if a.in_ground {
            shakes.push(a.shake);
        } else {
            assert_eq!(a.shake, 0, "飞着不抖");
            pitch.push(a.x_rot);
        }
        a.in_ground && a.shake == 0
    });
    assert!(pitch.len() > 5, "前提：看它飞了 {} 帧", pitch.len());
    assert!(pitch.is_sorted_by(|a, b| a >= b) && pitch.last().unwrap() < &0.0, "往下掉时低头：{pitch:?}");
    shakes.dedup();
    assert_eq!(shakes, [7, 6, 5, 4, 3, 2, 1, 0], "从 7 刻抖到 0");
    let there = s.beside().on_server(|g, _| g.mobs.shots[0].arrow.unwrap()).unwrap();
    let here = arrow(&s).unwrap();
    assert_eq!((here.y_rot, here.x_rot), (there.y_rot, there.x_rot), "朝向和服务端一样");
    let ground = here.ground;
    s.wait("数着扎了几刻，药箭每 5 刻才冒一个", |s| arrow(s).unwrap().ground > ground + 5);
}
