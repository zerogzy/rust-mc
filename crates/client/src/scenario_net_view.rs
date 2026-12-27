//! 场景测试：对话框、旁观附身、定位栏的副本（openspec 变更 net-dialogs-camera，`specs/net-view/spec.md`）。
//! 联机的走真的 QUIC 连接和专用服务器（`scenario_remote_world`）；不变就不发在 `crates/server/tests/scenario/net_view.rs`。

use crate::camera::Controller;
use crate::gui::bars::{Bars, Dot, Eye};
use crate::options::Act;
use crate::scenario_remote_world::{Remote, TempDir, person};
use crate::testkit::Flat;
use glam::DVec3;
use net::Scheme;
use protocol::codec::byte_buf_codecs::Either;
use protocol::game::scoreboard::WaypointTarget;
use server::DedicatedServer;
use sim::commands::dialog::Dialog;
use sim::commands::nbt::Tag;
use sim::commands::{Commands, EntityId};
use sim::player::GameMode;
use std::path::Path;
use std::sync::Arc;

/// 这么近就算同一个地方。
const CLOSE: f64 = 1e-3;

/// 写一个数据包到 `packs` 目录里。
fn pack(packs: &Path, files: &[(&str, &str)]) {
    let meta = ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#);
    for (path, text) in std::iter::once(meta).chain(files.iter().copied()) {
        let f = packs.join("rmc-test-pack").join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
}

const FIRST: &str = r#"{"type":"minecraft:notice","title":"头一个"}"#;
const SECOND: &str = r#"{"type":"minecraft:notice","title":{"text":"第二个","color":"red"},"body":{"type":"minecraft:plain_message","contents":"字"}}"#;

/// 带着对话框的服务器，和进来了的 Alice。
fn with_dialogs() -> (TempDir, TempDir, DedicatedServer, Remote) {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    pack(&dir.0.join("world/datapacks"), &[
        ("data/t/dialog/a.json", FIRST),
        ("data/t/dialog/b.json", SECOND),
        ("data/minecraft/tags/dialog/quick_actions.json", r#"{"values":["t:b"]}"#),
        ("data/minecraft/tags/dialog/pause_screen_additions.json", r#"{"values":["t:a"]}"#),
    ]);
    let mut server = dir.start();
    let r = Remote::enter(&mut server, &home, Scheme::Quic);
    (dir, home, server, r)
}

#[track_caller]
fn console(server: &mut DedicatedServer, line: &str) {
    let out = server.execute_console(line);
    assert!(!out.is_empty(), "前提：`{line}` 有回话");
}

// net-view / 对话框发给客户端 / 联机时打开和关掉
#[test]
fn 联机时打开和关掉() {
    let (_dir, _home, mut server, mut r) = with_dialogs();
    let named = server.game_mut().cmd.engine.dialogs().get("t:a").expect("前提：读到了数据包里的").clone();
    let inline = r#"{type:"minecraft:notice",title:"写在命令里的"}"#;
    for line in ["dialog show Alice t:a", &format!("dialog show Alice {inline}"), "dialog clear Alice"] {
        console(&mut server, line);
    }
    r.wait(&mut server, "三次都收到了", |_, r| r.c.replica.dialogs.asked.len() >= 3);
    let asked = std::mem::take(&mut r.c.replica.dialogs.asked);
    let text = |d: &Option<Arc<Dialog>>| d.as_ref().map(|d| d.to_bytes());
    let string = |s: &str| Tag::String(s.into());
    let written = Tag::Compound([("type".into(), string("minecraft:notice")), ("title".into(), string("写在命令里的"))].into_iter().collect());
    let want = [Some(named.to_bytes()), Some(written.to_bytes()), None];
    assert_eq!(asked.iter().map(text).collect::<Vec<_>>(), want);
}

// net-view / 对话框发给客户端 / 进来就有注册表
#[test]
fn 进来就有注册表() {
    let (_dir, _home, mut server, r) = with_dialogs();
    let (mine, theirs) = (&r.c.replica.dialogs.library, server.game_mut().cmd.engine.dialogs());
    let whole = |l: &sim::commands::dialog::Dialogs| l.iter().map(|(id, d)| (id.clone(), d.to_bytes())).collect::<Vec<_>>();
    assert!(theirs.get("t:b").is_some(), "前提：读到了数据包里的");
    assert_eq!(whole(mine), whole(theirs));
    let named = |id: &str| mine.get(id).unwrap().to_bytes();
    assert_eq!(mine.quick_actions().expect("有快捷操作").to_bytes(), named("t:b"));
    assert_eq!(mine.pause_additions().expect("暂停界面有").to_bytes(), named("t:a"));
}

/// 单人的一个世界。
struct Play {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Play {
    fn tick(&mut self) {
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }
}

// net-view / 对话框发给客户端 / 重读以后跟着变
#[test]
fn 重读以后跟着变() {
    let feet = DVec3::new(0.5, 64.0, 0.5);
    let mut c = Controller::new(feet, GameMode::Creative);
    c.game.place(feet, 0.0, 0.0);
    let mut p = Play { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
    p.tick();
    let titles = |p: &Play| p.c.replica.dialogs.library.get("t:a").map(|d| d.to_bytes());
    assert_eq!(titles(&p), None);
    for text in [FIRST, SECOND] {
        let dir = TempDir::new();
        pack(&dir.0, &[("data/t/dialog/a.json", text)]);
        p.c.game.cmd.engine = Commands::new(Some(dir.0.clone()), &p.c.game.lv.hooks);
        p.tick();
        p.tick();
        let now = p.c.game.cmd.engine.dialogs().get("t:a").expect("前提：读到了").to_bytes();
        assert_eq!(titles(&p), Some(now));
        // 再读一遍，内容一样：不再发
        let had = p.c.replica.dialogs.library.clone();
        p.c.game.cmd.engine = Commands::new(Some(dir.0.clone()), &p.c.game.lv.hooks);
        (0..3).for_each(|_| p.tick());
        assert!(Arc::ptr_eq(&had, &p.c.replica.dialogs.library), "没有变时不发");
    }
}

/// 服务器那边唯一的猪：(编号, 脚, 眼睛, 头的偏航, 俯仰)。
fn pig(server: &mut DedicatedServer) -> Option<(u32, DVec3, DVec3, f32, f32)> {
    server.game_mut().mobs.list.iter().find(|m| m.alive()).map(|m| (m.id, m.pos, m.eye_at(1.0), m.head, m.pitch))
}

/// 放一头猪，全世界只有它：超平坦自己会刷动物，先清掉，不再刷。返回编号。
#[track_caller]
fn only_pig(server: &mut DedicatedServer, at: DVec3, nbt: &str) -> u32 {
    console(server, "gamerule spawn_mobs false");
    server.game_mut().mobs.list.clear();
    console(server, &format!("summon minecraft:pig {:?} {:?} {:?} {nbt}", at.x, at.y, at.z));
    assert_eq!(server.game_mut().mobs.list.len(), 1, "前提：只有这一头");
    pig(server).expect("前提：有猪").0
}

/// 旁观的 Alice 附在一头猪上。
fn attached(server: &mut DedicatedServer, r: &mut Remote) {
    let near = r.pos().with_y(64.0) + DVec3::new(4.0, 0.0, 4.0);
    let id = only_pig(server, near, "{NoAI:1b}");
    console(server, "gamemode spectator Alice");
    r.wait(server, "收到猪和模式", |_, r| r.c.replica.entities.mob(id).is_some() && r.c.game.player.mode == GameMode::Spectator);
    console(server, "spectate @e[type=pig,limit=1] Alice");
    r.wait(server, "附上了", |_, r| r.c.watching() == Some(EntityId::Mob(id)));
}

fn turn(a: f32, b: f32) -> f32 {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
}

// net-view / 从附着的实体看 / 联机时附身
#[test]
fn 联机时附身() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut r = Remote::enter(&mut server, &home, Scheme::Quic);
    attached(&mut server, &mut r);
    // 按着前进也挪不动
    r.c.act(Act::Forward, true);
    for (x, yaw, pitch) in [(4.5, 0.0, 0.0), (7.5, 90.0, 20.0), (9.5, -170.0, -30.0)] {
        console(&mut server, &format!("tp @e[type=pig,limit=1] {x} 64 6.5 {yaw} {pitch}"));
        // 猪有 AI，之后会自己走、自己转头，所以只在当场核对；后面和服务端那一刻的猪比
        let (_, feet, _, head, tilt) = pig(&mut server).unwrap();
        assert_eq!(feet, DVec3::new(x, 64.0, 6.5), "前提：猪挪了");
        assert!(turn(head, yaw) < 0.01 && (tilt - pitch).abs() < 0.01, "前提：猪转了：{head} {tilt}");
        r.wait(&mut server, "画面到了猪的眼睛", |s, r| {
            let (id, feet, eye, head, tilt) = pig(s).unwrap();
            let me = person(s, |g| g.player.pos).unwrap();
            assert!(me.distance(feet) < CLOSE, "服务端的玩家在 {me}，猪在 {feet}");
            assert_eq!(r.c.unseen(), Some(EntityId::Mob(id)), "第一人称不画这头猪");
            let (y, x) = r.c.facing();
            r.view().distance(eye) < CLOSE && turn(y, head) < 1.5 && (x - tilt).abs() < 1.5 && r.pos().distance(feet) < CLOSE
        });
    }
}

// net-view / 从附着的实体看 / 联机时附在命令实体上
#[test]
fn 联机时附在命令实体上() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut r = Remote::enter(&mut server, &home, Scheme::Quic);
    let at = r.pos().with_y(66.0) + DVec3::new(4.0, 0.0, 4.0);
    console(&mut server, &format!("summon interaction {:?} {:?} {:?} {{width:1f,height:2f,Rotation:[90f,20f]}}", at.x, at.y, at.z));
    let t = server.game_mut().cmd.engine.things()[0].clone();
    assert_eq!((t.pos, t.yaw, t.pitch), (at, 90.0, 20.0), "前提：放在这里、朝这边");
    console(&mut server, "gamemode spectator Alice");
    r.wait(&mut server, "收到它和模式", |_, r| r.c.replica.display.things().any(|k| k.id == t.id) && r.c.game.player.mode == GameMode::Spectator);
    console(&mut server, "spectate @e[type=interaction,limit=1] Alice");
    let far = at + DVec3::X * 5.0;
    for (to, line) in [(at, None), (far, Some(format!("tp @e[type=interaction] {:?} {:?} {:?}", far.x, far.y, far.z)))] {
        if let Some(line) = line {
            console(&mut server, &line);
        }
        r.wait(&mut server, "从它的眼睛、照它的朝向看", |_, r| {
            let (y, x) = r.c.facing();
            r.c.watching() == Some(EntityId::Thing(t.id)) && r.view().distance(to + DVec3::Y * 1.7) < CLOSE && turn(y, 90.0) < 1.5 && (x - 20.0).abs() < 1.5
        });
    }
}

// net-view / 从附着的实体看 / 看回自己
#[test]
fn 看回自己() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut r = Remote::enter(&mut server, &home, Scheme::Quic);
    for how in ["潜行", "命令", "猪没了"] {
        attached(&mut server, &mut r);
        match how {
            "潜行" => assert!(r.c.act(Act::Sneak, true)),
            "命令" => console(&mut server, "execute as Alice run spectate"),
            _ => console(&mut server, "kill @e[type=pig]"),
        }
        r.wait(&mut server, "看回自己", |_, r| r.c.watching().is_none());
        r.c.act(Act::Sneak, false);
        assert_eq!(r.c.unseen(), None);
        console(&mut server, "gamemode survival Alice");
        r.wait(&mut server, "换了模式", |_, r| r.c.game.player.mode == GameMode::Survival);
        let to = r.walk(&mut server);
        let p = &r.c.game.player;
        assert!(r.view().distance(to + DVec3::Y * p.eye_height_at(1.0) as f64) < CLOSE, "{how}：从自己的眼睛看");
        if how != "猪没了" {
            console(&mut server, "kill @e[type=pig]");
        }
        r.wait(&mut server, "猪都没了", |s, _| pig(s).is_none());
    }
}

/// 她这一帧的定位栏。
fn bar(r: &Remote) -> Vec<Dot> {
    let (yaw, pitch) = r.c.facing();
    let mut b = Bars::default();
    b.track(&r.c.replica, r.c.watching(), Eye { pos: r.view(), yaw, pitch, fov: 70.0, body: r.c.camera_feet() }, 1.0);
    b.dots().to_vec()
}

// net-view / 路标发给客户端 / 联机时有定位栏
#[test]
fn 联机时有定位栏() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut r = Remote::enter(&mut server, &home, Scheme::Quic);
    r.settle(&mut server);
    assert!(bar(&r).is_empty(), "前提：没有谁发信号");
    let at = r.pos() + DVec3::Z * 10.0;
    console(&mut server, &format!("tp Alice {:?} {:?} {:?} 0 0", r.pos().x, r.pos().y, r.pos().z));
    let id = only_pig(&mut server, at, "{NoAI:1b,attributes:[{id:\"waypoint_transmit_range\",base:1000}]}");
    r.wait(&mut server, "有一个点，正对着服务端那边的猪", |s, r| {
        // 猪会走，所以和它这一刻在哪比：朝南看，偏西的在右边
        let to = pig(s).unwrap().1 - r.pos();
        let dots = bar(r);
        let right = |d: &Dot| (d.angle - (-to.x).atan2(to.z).to_degrees()).abs() < 0.5 && (d.distance - to.length()).abs() < 1.0;
        r.c.facing().0.abs() < 0.01 && r.c.replica.entities.mob(id).is_some() && dots.len() == 1 && right(&dots[0])
    });
    let color = |s: &mut DedicatedServer| s.game_mut().cmd.engine.waypoint_icon(EntityId::Mob(id)).0;
    let d = bar(&r).remove(0);
    let before = color(&mut server);
    assert_eq!(d.color, before);

    console(&mut server, "waypoint modify @e[type=pig,limit=1] color red");
    let after = color(&mut server);
    assert_ne!(before, after, "前提：换了颜色");
    r.wait(&mut server, "颜色跟着变", |_, r| bar(r).first().is_some_and(|d| d.color == after));
    assert_eq!(bar(&r).len(), 1);

    console(&mut server, "gamerule locator_bar false");
    r.wait(&mut server, "点没有了", |_, r| r.c.replica.waypoints.is_empty());
}

/// 自己的定位栏上有谁。
fn marked(r: &Remote) -> Vec<EntityId> {
    r.c.replica.waypoints.iter().filter_map(|w| r.c.replica.marked(&w.id)).collect()
}

// net-view / 路标发给客户端 / 看得见别的玩家
#[test]
fn 看得见别的玩家() {
    let (dir, homes) = (TempDir::server(""), [TempDir::new(), TempDir::new()]);
    let mut server = dir.start();
    let mut a = Remote::enter(&mut server, &homes[0], Scheme::Quic);
    let mut b = Remote::enter_as("Bob", &mut server, &homes[1], Scheme::Quic);
    let (alice, bob) = (EntityId::Player(a.c.replica.own.id()), EntityId::Player(b.c.replica.own.id()));
    assert_ne!(alice, bob, "前提：不是同一个人");
    a.wait(&mut server, "都看得见对方", |_, a| {
        b.alone();
        marked(a) == [bob] && marked(&b) == [alice]
    });
    b.c.act(Act::Sneak, true);
    a.wait(&mut server, "潜行的不见了", |_, a| {
        b.alone();
        a.c.replica.waypoints.is_empty()
    });
    assert_eq!(marked(&b), [alice], "没潜行的还在");
    b.c.act(Act::Sneak, false);
    a.wait(&mut server, "站起来又回来", |_, a| {
        b.alone();
        marked(a) == [bob]
    });
}

// net-view / 路标发给客户端 / 越远给得越粗
#[test]
fn 越远给得越粗() {
    let (dir, homes) = (TempDir::server(""), [TempDir::new(), TempDir::new()]);
    let mut server = dir.start();
    let mut a = Remote::enter(&mut server, &homes[0], Scheme::Quic);
    let mut b = Remote::enter_as("Bob", &mut server, &homes[1], Scheme::Quic);
    let home = a.settle(&mut server);
    console(&mut server, &format!("tp Alice {:?} {:?} {:?} 0 0", home.x, home.y, home.z));
    // 都在正南方，看过去是正前方
    let mut step = |south: f64, right: &dyn Fn(&WaypointTarget) -> bool| {
        console(&mut server, &format!("tp Bob {:?} {:?} {:?}", home.x, home.y, home.z + south));
        a.wait(&mut server, "收到这一种", |_, a| {
            b.alone();
            a.c.replica.waypoints.iter().any(|w| matches!(w.id, Either::Left(_)) && right(&w.target)) && a.c.facing().0.abs() < 0.1
        });
        let dots = bar(&a);
        assert_eq!(dots.len(), 1);
        assert!(dots[0].angle.abs() < 5.0, "南 {south} 格：{dots:?}");
        dots[0].distance
    };
    let near = step(8.0, &|t| matches!(t, WaypointTarget::Position(p) if p[2] == (home.z + 8.0).floor() as i32));
    assert!((near - 8.0).abs() < 1.0, "{near}");
    let middle = step(200.0, &|t| matches!(t, WaypointTarget::Chunk(c) if c[1] == ((home.z + 200.0).floor() as i32) >> 4));
    assert!((middle - 200.0).abs() < 12.0, "{middle}");
    assert_eq!(step(600.0, &|t| matches!(t, WaypointTarget::Azimuth(a) if a.abs() < 0.02)), f64::INFINITY);
}
