//! 场景测试：每个人只收够近的实体，位置隔几刻发一次（openspec 变更 interest-management，
//! `specs/interest-management/spec.md`，一个场景一个测试）。
//!
//! 台子是区块同步的那个：真的 [`server::Server`]、真的区块，客户端经回环地址上的 QUIC 连进来。
//! 生物不自己走，由测试挪，这样每一刻该在哪是定好的。

use crate::scenario_chunk_sync::{Stage, nap, view};
use game::Someone;
use glam::DVec3;
use net::Scheme;
use protocol::game::entity::{ClientboundEntityPositionSync, PositionPath};
use protocol::game::misc::ClientboundProjectilePower;
use protocol::game::motion::ClientboundEntityMove;
use protocol::{ClientEvent, Received, Uuid};
use sim::commands::Me;
use sim::item::Stack;
use sim::mob::{Kind, Mob, PLAYER};
use sim::player::{GameMode, Player};
use sim::things::Stand;
use std::time::{Duration, Instant};
use world::chunks::Columns;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const WAIT: Duration = Duration::from_secs(60);

fn at(x: f64) -> DVec3 {
    DVec3::new(x, 64.0, 0.5)
}

/// 0 号位的甲站在原点，视距 `radius`，该发的列都发完了；照专用服务器那样限范围。
fn stage(radius: i32) -> Stage {
    let mut s = Stage::new(radius + 2);
    s.server.broadcast = Some(100);
    s.load(view((0, 0), radius).columns());
    s.views.insert("A".into(), view((0, 0), radius));
    s.join("A", Scheme::Quic);
    s.server.players[0].id = Some(PLAYER);
    s.finish();
    s
}

fn cow(s: &mut Stage, x: f64) -> u32 {
    s.game.mobs.spawn(Kind::Cow, at(x), false, false)
}

fn real(s: &mut Stage, id: u32) -> &mut Mob {
    s.game.mobs.list.iter_mut().find(|m| m.id == id).expect("牛应还在")
}

/// 走一刻，发出去的都收完，放进副本。
fn tick(s: &mut Stage) {
    s.tick();
    s.fence();
    for c in &mut s.clients {
        c.replica.tick();
        c.replica.entities.settle(true);
    }
}

/// 第 `i` 个客户端看不看得见这只。
fn sees(s: &Stage, i: usize, id: u32) -> bool {
    s.clients[i].replica.entities.mob(id).is_some()
}

// interest-management / 只发够近的实体 / 走近和走远
#[test]
fn 走近和走远() {
    let mut s = stage(12);
    let id = cow(&mut s, 170.0);
    let mut look = |x: f64| {
        s.game.player.pos = at(x);
        tick(&mut s);
        sees(&s, 0, id)
    };
    assert!(!look(0.0), "170 格外的牛不发");
    assert!(look(20.0), "走到 150 格，发");
    assert!(!look(0.0), "又走远了，去掉");
    assert!(look(20.0), "再走近，再发");
}

// interest-management / 只发够近的实体 / 视距更小
#[test]
fn 视距更小() {
    let mut s = stage(4);
    let (far, near) = (cow(&mut s, 80.0), cow(&mut s, 60.0));
    tick(&mut s);
    assert!(!sees(&s, 0, far), "视距 4 个区块，80 格外的不发");
    assert!(sees(&s, 0, near), "60 格外的发");
}

// interest-management / 只发够近的实体 / 列还没发
#[test]
fn 列还没发() {
    let mut s = Stage::new(3);
    s.server.broadcast = Some(100);
    s.load(view((0, 0), 2).columns());
    s.views.insert("A".into(), view((0, 0), 8));
    s.join("A", Scheme::Quic);
    s.server.players[0].id = Some(PLAYER);
    let id = cow(&mut s, 100.0);
    for _ in 0..20 {
        tick(&mut s);
    }
    let has = |s: &Stage| s.clients[0].replica.chunk.column(6, 0).is_some();
    assert!(s.clients[0].replica.chunk.column(0, 0).is_some() && !has(&s), "前提：脚下的列发了，牛那一列服务端还没有");
    assert!(!sees(&s, 0, id), "列还没发，牛不发");

    s.center = (6, 0);
    let start = Instant::now();
    while !has(&s) {
        assert!(start.elapsed() < WAIT, "牛那一列一直没发过来");
        assert!(!sees(&s, 0, id), "牛比它的列先到");
        tick(&mut s);
        nap();
    }
    tick(&mut s);
    assert!(sees(&s, 0, id), "列发了，牛也发");
}

// interest-management / 只发够近的实体 / 各看各的
#[test]
fn 各看各的() {
    let mut s = stage(6);
    let mut bob = Someone::new(Me::new("B", Uuid::offline_player("B").0), GameMode::Creative);
    bob.player = Player::new(at(300.5), GameMode::Creative);
    bob.spawned = true;
    let bob = s.game.join(bob);
    s.views.insert("B".into(), view((0, 0), 6));
    s.join("B", Scheme::Quic);
    s.server.players[1].id = Some(bob);
    s.finish();
    let id = cow(&mut s, 3.0);
    tick(&mut s);
    assert!(sees(&s, 0, id), "甲在旁边");
    assert!(!sees(&s, 1, id), "乙在 300 格外，牛那一列发给他了也不算近");
}

// interest-management / 只发够近的实体 / 调范围
#[test]
fn 调范围() {
    let mut s = stage(8);
    s.server.broadcast = Some(50);
    let (far, near) = (cow(&mut s, 100.0), cow(&mut s, 70.0));
    tick(&mut s);
    assert!(!sees(&s, 0, far), "打五折是 80 格，100 格外的不发");
    assert!(sees(&s, 0, near), "70 格外的发");
}

// interest-management / 只发够近的实体 / 走近和走远：盔甲架这类、掉落物、别的玩家各照各的范围
#[test]
fn 各类的范围() {
    let mut s = stage(12);
    s.game.lv.stands.push(Stand { pos: at(170.0), old: at(170.0), vel: DVec3::ZERO, yaw: 0.0, gear: [None; 3], hit: 0, on_ground: true, key: 7 });
    s.game.drops.spawn_item(at(110.0), DVec3::ZERO, Stack::new(world::STONE, 1), 10);
    let mut bob = Someone::new(Me::new("B", Uuid::offline_player("B").0), GameMode::Creative);
    bob.player = Player::new(at(200.0), GameMode::Creative);
    bob.spawned = true;
    s.game.join(bob);
    let mut look = |x: f64| {
        s.game.player.pos = at(x);
        tick(&mut s);
        let r = &s.clients[0].replica;
        (r.objects.len(), r.entities.drops().len(), r.entities.people.list().len())
    };
    // 盔甲架 160 格，掉落物 96 格，玩家只受视距 192 格的限
    assert_eq!(look(0.0), (0, 0, 0));
    assert_eq!(look(9.0), (0, 0, 1));
    assert_eq!(look(12.0), (1, 0, 1));
    assert_eq!(look(16.0), (1, 1, 1));
    assert_eq!(look(0.0), (0, 0, 0));
}

// interest-management / 只发够近的实体 / 单人不变
#[test]
fn 单人不变() {
    let mut s = stage(4);
    s.server.broadcast = None;
    let id = cow(&mut s, 300.0);
    for t in 0..20 {
        let pos = at(300.0 + t as f64 * 0.1);
        real(&mut s, id).pos = pos;
        tick(&mut s);
        assert_eq!(s.clients[0].replica.entities.mob(id).expect("不限范围").pos, pos, "第 {t} 刻");
    }
}

/// 收甲的包，收到栅栏为止。栅栏和位置的包走同一条通道，别的通道的不一定收完了。
fn raw(s: &mut Stage) -> Vec<Received> {
    let fence = ClientboundProjectilePower { id: 0, acceleration_power: 0.0 };
    s.server.players[0].connection.send(fence).unwrap();
    let start = Instant::now();
    let mut out: Vec<Received> = Vec::new();
    while !out.iter().any(|p| p.get::<ClientboundProjectilePower>().is_some()) {
        assert!(start.elapsed() < WAIT, "发出去的包一直没收完");
        s.clients[0].connection.tick(&mut ());
        s.clients[0].connection.process(&mut out, |out: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => out.push(p),
            ClientEvent::Bundle(all) => out.extend(all),
            _ => {}
        });
        nap();
    }
    out
}

// interest-management / 隔几刻发一次位置 / 走着的牛
#[test]
fn 走着的牛() {
    let mut s = stage(6);
    let id = cow(&mut s, 3.0);
    tick(&mut s);

    // 副本：一刻一步，晚两刻。来回拐弯，漏一步、并一步都看得出来
    let path: Vec<DVec3> = (1..=60).map(|t| at(3.0 + t as f64 * 0.1).with_z((t as f64 * 0.3).sin())).collect();
    let mut shown = Vec::new();
    for p in &path {
        real(&mut s, id).pos = *p;
        tick(&mut s);
        shown.push(s.clients[0].replica.entities.mob(id).unwrap().pos);
    }
    assert_eq!(shown[..2], [at(3.0); 2], "头两刻还没收到");
    assert_eq!(shown[2..], path[..58], "以后每刻一步，晚两刻");

    // 包：先让上面剩下的走完
    for _ in 0..5 {
        tick(&mut s);
    }
    raw(&mut s);
    for t in 1..=60 {
        real(&mut s, id).pos = at(9.0 + t as f64 * 0.1);
        s.server.send(&mut s.game);
    }
    let got = raw(&mut s);
    // 绝对的和说差多少的都算
    let steps = |p: &Received| match p.get::<ClientboundEntityPositionSync>().map(|p| &p.position) {
        Some(PositionPath::Stepped(s)) => Some(s.len()),
        Some(_) => Some(1),
        None => p.get::<ClientboundEntityMove>().map(|m| m.steps.len()),
    };
    let syncs: Vec<usize> = got.iter().filter_map(steps).collect();
    assert!((20..=21).contains(&syncs.len()), "60 刻发了 {} 个位置的包", syncs.len());
    assert_eq!(syncs.iter().sum::<usize>(), 60, "一刻一步，一步不少");
}

// interest-management / 隔几刻发一次位置 / 挨打马上看见
#[test]
fn 挨打马上看见() {
    let mut s = stage(6);
    let id = cow(&mut s, 3.0);
    tick(&mut s);
    real(&mut s, id).pos = at(3.1);
    tick(&mut s);
    assert_eq!(s.clients[0].replica.entities.mob(id).unwrap().pos, at(3.0), "前提：没到间隔，位置还没发");
    let m = real(&mut s, id);
    (m.pos, m.hurt) = (at(3.2), 10);
    tick(&mut s);
    assert!(s.clients[0].replica.entities.mob(id).unwrap().hurt > 0, "当刻就闪红");
    assert_eq!(s.clients[0].replica.entities.mob(id).unwrap().pos, at(3.1), "攒着的位置一起发来了");
}
