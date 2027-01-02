//! 场景测试：联机时骑乘（openspec 变更 net-mounts，`specs/net-mounts/spec.md`）。
//! 只看服务端怎么检查的在 `crates/game/tests/scenario/net_mounts.rs`。
//! 能骑着走的（驯鹿）是模组的动物，这里直接把人放到一头牛背上：除了猪，骑上去都是一样走。

use crate::options::Act;
use crate::scenario_player_movement::Pair;
use crate::scenario_player_sync::Stage;
use crate::scenario_remote_world::{Remote, TempDir, person};
use crate::testkit::Flat;
use glam::DVec3;
use net::Scheme;
use protocol::game::player::ServerboundRide;
use server::DedicatedServer;
use server::sync::entity::{Class, wire};
use sim::mob::Kind;
use sim::player::Keys;

const AT: DVec3 = DVec3::new(4.5, 64.0, 2.5);

/// 乙骑上牛，在哪只上。
fn rider(s: &mut Stage) -> (u32, u32) {
    let yi = s.join("乙", AT);
    let cow = s.g.mobs.spawn(Kind::Cow, AT, false, false);
    s.on(yi, |g, _| g.ride = Some(cow));
    (yi, cow)
}

/// 甲看见乙正好在坐骑背上，这一刻插值的两头都是。
#[track_caller]
fn seated(s: &Stage, yi: u32, cow: u32, when: &str) {
    let (p, m) = (&s.copy(yi).expect("看得见乙").player, s.r.entities.mob(cow).expect("看得见牛"));
    let up = DVec3::Y * Kind::Cow.seat();
    assert!(p.pos.distance(m.pos + up) < 0.001 && p.old_pos.distance(m.old + up) < 0.001, "{when}：人 {} → {}，牛 {} → {}", p.old_pos, p.pos, m.old, m.pos);
}

// net-mounts / 看得见谁骑着谁 / 别人骑着走、别人下来
#[test]
fn 别人骑着走再下来() {
    let mut s = Stage::new();
    let (yi, cow) = rider(&mut s);
    s.tick();
    s.press(yi, Keys { forward: true, ..Default::default() });
    for t in 0..40 {
        s.tick();
        seated(&s, yi, cow, &format!("第 {t} 刻"));
    }
    let far = s.r.entities.mob(cow).unwrap().pos.distance(AT);
    assert!(far > 3.0, "前提：牛走开了，{far}");

    s.press(yi, Keys { shift: true, ..Default::default() });
    s.tick();
    s.press(yi, Keys::default());
    s.tick();
    let cow = s.g.mobs.find(cow).unwrap();
    s.g.mobs.list[cow].pos += DVec3::Z * 5.0;
    // 位置隔几刻才发一次
    for _ in 0..8 {
        s.tick();
    }
    let real = s.g.body_of(yi).unwrap().pos;
    assert_eq!(s.copy(yi).unwrap().player.pos, real, "不再跟着牛");
}

// net-mounts / 看得见谁骑着谁 / 后来才进来
#[test]
fn 后来才进来() {
    let mut s = Stage::new();
    let (yi, cow) = rider(&mut s);
    // 甲还没收到过任何东西
    for _ in 0..5 {
        s.g.tick_all(&mut s.w, &mut [] as &mut [(u32, game::NoHost)]);
    }
    s.tick();
    seated(&s, yi, cow, "头一次看见");
}

/// Alice 在专用服务器里骑上牛，两边都知道了。
fn mounted(server: &mut DedicatedServer, home: &TempDir) -> (Remote, u32) {
    let mut a = Remote::enter(server, home, Scheme::Quic);
    let at = a.settle(server);
    let cow = person(server, |g| {
        let cow = g.mobs.spawn(Kind::Cow, at, false, false);
        g.ride = Some(cow);
        cow
    });
    let cow = cow.expect("Alice 在世界里");
    a.wait(server, "客户端知道自己骑上了", |_, r| r.c.replica.entities.mounts.driving.is_some());
    assert_eq!(a.c.game.ride, Some(cow));
    (a, cow)
}

/// 服务器那边牛在哪。
fn there(server: &mut DedicatedServer, cow: u32) -> DVec3 {
    person(server, |g| g.mobs.get(cow).expect("牛还在").pos).expect("Alice 在世界里")
}

fn here(a: &Remote) -> DVec3 {
    a.c.replica.entities.mounts.driving.as_ref().expect("骑着").pos
}

// net-mounts / 自己骑的坐骑在客户端算 / 专服转骑手的头
#[test]
fn 专服转骑手的头() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let (mut a, cow) = mounted(&mut server, &home);
    let id = a.c.replica.position.last_teleport();
    server.execute_console("rotate Alice 67 -23");
    a.wait(&mut server, "转向到了骑手的客户端", |_, r| (r.c.game.player.y_rot, r.c.game.player.x_rot) == (67.0, -23.0));
    assert_eq!(a.c.game.ride, Some(cow));
    assert_eq!(a.c.replica.position.last_teleport(), id);
}

// net-mounts / 自己骑的坐骑在客户端算 / 按下就动
#[test]
fn 按下就动() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let (mut a, cow) = mounted(&mut server, &home);
    let from = here(&a);
    a.c.act(Act::Forward, true);
    // 服务器一刻也不走
    for _ in 0..3 {
        a.alone();
    }
    let to = here(&a);
    assert!(to.distance(from) > 0.1, "从 {from} 只到 {to}");
    assert_eq!(a.c.replica.entities.mob(cow).unwrap().pos, to, "画面上的也是");
    assert_eq!(a.pos(), to + DVec3::Y * Kind::Cow.seat(), "人在背上");
}

// net-mounts / 自己骑的坐骑在客户端算 / 走一段两边一样、按潜行下来
#[test]
fn 走一段两边一样再下来() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let (mut a, cow) = mounted(&mut server, &home);
    let from = here(&a);
    a.c.act(Act::Forward, true);
    let mut high = 0.0f64;
    for t in 0..100 {
        a.c.act(Act::Jump, t % 30 > 15);
        a.c.game.player.y_rot += if t % 10 < 3 { 5.0 } else { 0.0 };
        a.frame(&mut server);
        high = high.max(here(&a).y - from.y);
    }
    a.c.act(Act::Jump, false);
    a.c.act(Act::Forward, false);
    a.wait(&mut server, "停下来两边一样", |s, r| there(s, cow) == here(r));
    assert!(here(&a).distance(from) > 5.0 && high > 0.5, "前提：走开了、跳过了：{from} → {}，最高 {high}", here(&a));
    assert_eq!(a.c.replica.entities.mounts.pulls(), 0, "拉回过");

    a.c.act(Act::Sneak, true);
    a.wait(&mut server, "两边都下来了", |s, r| r.c.game.ride.is_none() && person(s, |g| g.ride) == Some(None));
    a.c.act(Act::Sneak, false);
    let beside = person(&mut server, |g| (g.player.pos - g.mobs.get(cow).unwrap().pos).with_y(0.0).length()).unwrap();
    assert!(beside > 0.5 && beside < 3.0, "在旁边：{beside}");
    a.walk(&mut server);
}

// net-mounts / 服务端检查坐骑的移动：不是有限的数就断开
#[test]
fn 坐骑的位置不是数() {
    let mut s = Pair::new(AT, Flat::default());
    s.conn.send(ServerboundRide { vehicle: wire(Class::Mob, 1), pulls: 0, seq: 1, x: f64::INFINITY, y: 64.0, z: 0.5, y_rot: 0.0, on_ground: true }).unwrap();
    for _ in 0..3 {
        s.serve();
    }
    assert!(s.lost, "应当断开");
}

/// Alice 断开、离开世界；断开之前的人和坐骑在哪。
fn gone(server: &mut DedicatedServer, a: Remote) {
    drop(a);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while person(server, |_| ()).is_some() {
        assert!(std::time::Instant::now() < end, "Alice 一直没离开");
        server.tick();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

// net-mounts / 坐骑跟着骑手走 / 骑着断线再进来
#[test]
fn 骑着断线再进来() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let (a, deer) = mounted(&mut server, &home);
    server.game_mut().mobs.list.iter_mut().find(|m| m.id == deer).unwrap().health = 9.0;
    let at = there(&mut server, deer);
    let others = server.game_mut().mobs.list.len() - 1;
    gone(&mut server, a);
    assert!(server.game_mut().mobs.get(deer).is_none(), "坐骑跟着人走");
    assert_eq!(server.game_mut().mobs.list.len(), others);

    let mut a = Remote::enter(&mut server, &home, Scheme::Quic);
    a.wait(&mut server, "客户端知道自己骑着", |_, r| r.c.replica.entities.mounts.driving.is_some());
    let deer = person(&mut server, |g| g.ride).unwrap().expect("服务器那边也骑着");
    assert_eq!(a.c.game.ride, Some(deer));
    let m = server.game_mut().mobs.get(deer).unwrap();
    assert_eq!((m.kind, m.health), (Kind::Cow, 9.0));
    assert!(m.pos.distance(at) < 0.1, "{at} → {}", m.pos);
    assert_eq!(server.game_mut().mobs.list.len(), others + 1, "没有多出一只");
    // 还能接着骑
    let from = here(&a);
    a.c.act(Act::Forward, true);
    (0..40).for_each(|_| a.frame(&mut server));
    assert!(here(&a).distance(from) > 2.0);
    assert_eq!(a.c.replica.entities.mounts.pulls(), 0, "拉回过");
}

// net-mounts / 坐骑跟着骑手走 / 没骑着的不动
#[test]
fn 下来以后离开坐骑留下() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let (mut a, deer) = mounted(&mut server, &home);
    a.c.act(Act::Sneak, true);
    a.wait(&mut server, "下来了", |s, _| person(s, |g| g.ride) == Some(None));
    gone(&mut server, a);
    assert!(server.game_mut().mobs.get(deer).is_some(), "坐骑还在");
    let mut a = Remote::enter(&mut server, &home, Scheme::Quic);
    a.settle(&mut server);
    assert_eq!(person(&mut server, |g| g.ride), Some(None));
}
