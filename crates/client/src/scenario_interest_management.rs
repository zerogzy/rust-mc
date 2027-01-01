//! 场景测试：每个人只收够近的实体，位置隔几刻发一次（openspec 变更 interest-management，
//! `specs/interest-management/spec.md`，一个场景一个测试）。
//!
//! 台子是区块同步的那个：真的 [`server::Server`]、真的区块，客户端经回环地址上的 QUIC 连进来。
//! 生物不自己走，由测试挪，这样每一刻该在哪是定好的。
//!
//! 后一半是掉落物和飞着的自己走（openspec 变更 net-entity-pace）：世界由 `Game::tick_all` 真的走，见 [`Flying`]。

use crate::game::drops::ItemEntity;
use crate::scenario_block_prediction::Stored;
use crate::scenario_chunk_sync::{Client, Stage, nap, view};
use ::game::{NoHost, Someone};
use glam::{DVec3, IVec3};
use net::Scheme;
use protocol::game::chunk::ClientboundLevelChunkWithLight;
use protocol::game::entity::{ClientboundEntityPositionSync, ClientboundSetEntityData, PositionPath};
use protocol::game::misc::{ClientboundDebugSample, ClientboundProjectilePower};
use protocol::game::motion::ClientboundEntityMove;
use protocol::{ClientEvent, ConnectionProtocol, PacketFlow, Protocols, Received, Uuid};
use server::sync::entity::{Class, wire};
use server::sync::object::Thing;
use server::sync::{item, object};
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::item::Stack;
use sim::level::{Falling, Tnt};
use sim::mob::{Kind, Mob, PLAYER, Shot};
use sim::player::{GameMode, Player};
use sim::things::Stand;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::chunks::Columns;
use world::{SAND, STONE};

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
    s.game.lv.stands.push(Stand { pos: at(170.0), old: at(170.0), vel: DVec3::ZERO, yaw: 0.0, gear: [const { None }; 3], hit: 0, on_ground: true, key: 7 });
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

#[test]
fn 球还在视距内时目标走远再回来() {
    let mut s = stage(4);
    let mut bob = Someone::new(Me::new("B", Uuid::offline_player("B").0), GameMode::Creative);
    bob.player = Player::new(at(62.0), GameMode::Creative);
    bob.spawned = true;
    let id = s.game.join(bob);
    let mut orb = sim::orb::Orb::new(at(58.0), DVec3::ZERO, 3);
    orb.following = Some(id);
    s.game.lv.add_orb(orb);
    let key = s.game.lv.orbs[0].key;
    let mut look = |x: f64| {
        s.game.player.pos = at(x);
        tick(&mut s);
        let r = &s.clients[0].replica;
        (r.entities.people.list().len(), r.objects.orb(key).unwrap().following)
    };
    assert_eq!(look(0.0), (1, Some(id)));
    assert_eq!(look(-4.0), (0, None));
    assert_eq!(look(0.0), (1, Some(id)));
    s.game.leave(id).unwrap();
    let mut next = Someone::new(Me::new("C", Uuid::offline_player("C").0), GameMode::Creative);
    next.player = Player::new(at(62.0), GameMode::Creative);
    next.spawned = true;
    assert_eq!(s.game.join(next), id);
    tick(&mut s);
    assert_eq!(s.clients[0].replica.objects.orb(key).unwrap().following, None);
    // 先让球重新跟上丙，再在同一次广播之间换成丁并推进世界，权威目标编号恰好不变。
    let follow = |s: &mut Stage| {
        s.game.tick_all(&mut Stored(&mut s.store), &mut [] as &mut [(u32, NoHost)]);
        assert_eq!(s.game.lv.orbs.iter().find(|o| o.key == key).unwrap().following, Some(id));
        tick(s);
        assert_eq!(s.clients[0].replica.objects.orb(key).unwrap().following, Some(id));
    };
    follow(&mut s);
    s.game.leave(id).unwrap();
    let mut replacement = Someone::new(Me::new("D", Uuid::offline_player("D").0), GameMode::Creative);
    replacement.player = Player::new(at(62.0), GameMode::Creative);
    replacement.spawned = true;
    assert_eq!(s.game.join(replacement), id);
    follow(&mut s);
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
        // 台子走的是 QUIC，会取整；真的单人走内存连接，一位不差的在 `scenario_entity_sync`
        let shown = s.clients[0].replica.entities.mob(id).expect("不限范围").pos;
        assert!(near(shown, pos), "第 {t} 刻：{shown} 和 {pos}");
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
    for (t, (a, b)) in shown[2..].iter().zip(&path[..58]).enumerate() {
        assert!(near(*a, *b), "以后每刻一步，晚两刻：第 {t} 刻 {a} 和 {b}");
    }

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

// interest-management / 隔几刻发一次位置 / 报得不齐的玩家
#[test]
fn 报得不齐的玩家() {
    let mut s = stage(6);
    let mut bob = Someone::new(Me::new("B", Uuid::offline_player("B").0), GameMode::Creative);
    bob.player = Player::new(at(3.0), GameMode::Creative);
    bob.spawned = true;
    let bob = s.game.join(bob);
    // 进来的那一刻状态全发，从那以后两刻看一次
    tick(&mut s);
    let copy = |s: &Stage| s.clients[0].replica.entities.people.list()[0].player.pos.x;
    let mut shown = vec![copy(&s)];
    let mut x = 3.0;
    // 每刻到了几份，一份走 0.28 格
    for n in [0, 2, 1, 1, 2, 0, 0, 2, 1, 1, 0, 2, 2, 0, 1, 1] {
        x += n as f64 * 0.28;
        s.game.as_player(bob, |g| g.player.pos = at(x)).expect("乙应在场");
        tick(&mut s);
        shown.push(copy(&s));
    }
    let steps: Vec<f64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(steps[0], 0.0, "头一刻还没收到");
    assert!(steps[1..].iter().all(|d| (d - 0.28).abs() < 5e-4), "每刻应走 0.28 格：{steps:?}");
}

// interest-management / 隔几刻发一次位置 / 几份一起到
#[test]
fn 几份一起到() {
    let mut s = stage(6);
    let id = cow(&mut s, 3.0);
    tick(&mut s);
    // 服务端走 9 刻，这边一刻也没走
    for t in 1..=9 {
        real(&mut s, id).pos = at(3.0 + t as f64 * 0.1);
        s.server.send(&mut s.game);
    }
    // 照 `SteppedInterpolationHandler` 的式子另算的，每刻放到第几步：剩下的（留一刻不算）除以间隔是要的快慢，每刻靠近它三分之一
    for (t, step) in [1.0, 2.5556, 4.3086, 5.9986, 7.4588, 8.7655, 9.0].into_iter().enumerate() {
        tick(&mut s);
        let x = s.clients[0].replica.entities.mob(id).unwrap().pos.x;
        assert!((x - 3.0 - step * 0.1).abs() < 2e-4, "第 {t} 刻走到第 {} 步，应是 {step}", (x - 3.0) * 10.0);
    }
}

// interest-management / 隔几刻发一次位置 / 晚过一次以后不再停
#[test]
fn 晚过一次以后不再停() {
    let mut s = stage(6);
    let id = cow(&mut s, 3.0);
    tick(&mut s);
    let mut x = 3.0;
    let walk = |s: &mut Stage, x: &mut f64| {
        *x += 0.1;
        real(s, id).pos = at(*x);
        s.server.send(&mut s.game);
        s.fence();
    };
    let show = |s: &mut Stage| {
        let c = &mut s.clients[0].replica;
        c.tick();
        c.entities.settle(true);
        c.entities.mob(id).unwrap().pos.x
    };
    let mut shown = Vec::new();
    for t in 0..60 {
        // 第 20 刻服务端晚了，这边先走；第 21 刻补上
        if t != 20 {
            walk(&mut s, &mut x);
        }
        if t == 21 {
            walk(&mut s, &mut x);
        }
        shown.push(show(&mut s));
    }
    let steps: Vec<f64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
    let still = steps[5..].iter().filter(|d| **d < 1e-6).count();
    assert!(still <= 1, "最多停一刻：{steps:?}");
    assert!(steps[25..].iter().all(|d| (d - 0.1).abs() < 5e-4), "以后每刻一步：{steps:?}");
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
    assert!(near(s.clients[0].replica.entities.mob(id).unwrap().pos, at(3.1)), "攒着的位置一起发来了");
}

/// 在原版线上的精度以内：每个坐标差不到半个 1/4096 格（openspec 变更 net-vanilla-precision）。
fn near(a: DVec3, b: DVec3) -> bool {
    (a - b).abs().max_element() <= 1.0 / 8192.0 + 1e-9
}

// interest-management / 位置只说差多少 / 转过一圈
#[test]
fn 转过一圈() {
    let mut s = stage(6);
    let id = cow(&mut s, 3.0);
    // 身体和头转得不一样快，各超过一圈。生出来朝哪是随机的，先定好
    let real_at = |t: f32| [t * 7.0, t * -9.0];
    let m = real(&mut s, id);
    [m.yaw, m.head] = real_at(0.0);
    tick(&mut s);
    let mut was: Option<[f32; 2]> = None;
    for t in 1..=90 {
        let m = real(&mut s, id);
        [m.yaw, m.head] = real_at(t as f32);
        tick(&mut s);
        let m = s.clients[0].replica.entities.mob(id).unwrap();
        let now = [m.yaw, m.head];
        // 晚两刻，头两刻还没收到
        if t > 2 {
            let then = real_at(t as f32 - 2.0);
            for k in 0..2 {
                let off = (then[k] - now[k] + 180.0).rem_euclid(360.0) - 180.0;
                assert!((-0.01..360.0 / 256.0 + 0.01).contains(&off), "第 {t} 刻 {k}：{now:?} 和 {then:?}");
            }
            if let Some(was) = was {
                let step = [now[0] - was[0], was[1] - now[1]];
                assert!(step.iter().all(|d| (0.0..20.0).contains(d)), "第 {t} 刻倒着转了：{was:?} 到 {now:?}");
            }
            was = Some(now);
        }
    }
}

// interest-management / 位置只说差多少 / 一步太远
#[test]
fn 一步太远() {
    let mut s = stage(8);
    let id = cow(&mut s, 3.0);
    tick(&mut s);
    let m = real(&mut s, id);
    (m.pos, m.head) = (at(103.1), 77.7);
    for _ in 0..8 {
        tick(&mut s);
    }
    let m = s.clients[0].replica.entities.mob(id).expect("还在 8 个区块里");
    assert_eq!((m.pos, m.head), (at(103.1), 77.7), "发的是绝对的，头也到了");
}

// interest-management / 位置只说差多少 / 二十头牛省了多少
#[test]
fn 二十头牛省了多少() {
    use protocol::game::entity::{ClientboundSetEntityData, DataValue, PositionStep};
    use protocol::game::motion::Pose;
    use protocol::{ConnectionProtocol, PacketFlow, Protocols};
    use server::sync::entity::{Class, HEAD, wire};
    const TICKS: usize = 160;
    let info = Protocols::game(Default::default()).unwrap().get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);

    let mut s = stage(6);
    let ids: Vec<u32> = (0..20).map(|i| cow(&mut s, 1.0 + i as f64)).collect();
    // 和 `traffic_bench` 一样：来回走，边走边转身、转头
    let pose = |i: usize, t: usize| {
        let n = (t + i * 3) % 80;
        let z = n.min(80 - n) as f64 * 0.2159;
        (at(1.0 + i as f64) + DVec3::Z * z, [t as f32 * 0.7 + i as f32, 0.0], t as f32 * 0.9)
    };
    let place = |s: &mut Stage, t: usize| {
        for (i, id) in ids.iter().enumerate() {
            let (pos, turn, head) = pose(i, t);
            let m = real(s, *id);
            (m.pos, m.yaw, m.pitch, m.head) = (pos, turn[0], turn[1], head);
        }
    };
    // 出现时就在第 0 刻的地方：从别处一下挪过来，远的超过 8 格，发的是绝对位置
    place(&mut s, 0);
    tick(&mut s);
    raw(&mut s);
    for t in 1..=TICKS {
        place(&mut s, t);
        s.server.send(&mut s.game);
    }
    let got = raw(&mut s);
    let moves: Vec<&Received> = got.iter().filter(|p| p.is::<ClientboundEntityMove>()).collect();
    let steps: usize = moves.iter().map(|p| p.get::<ClientboundEntityMove>().unwrap().steps.len()).sum();
    assert!(steps >= 20 * (TICKS - 2), "前提：每头牛每一步都在里面，{steps} 步");
    let mut data = got.iter().filter_map(|p| p.get::<ClientboundSetEntityData>()).flat_map(|p| &p.packed_items);
    assert!(!data.any(|v| v.id == HEAD), "头在移动的包里，不另发");
    let after: usize = moves.iter().map(|p| info.encode(&*p.packet).unwrap().len()).sum();

    // 同样的动作用改以前的写法：一位不差，头另发
    let mut before = 0;
    for (i, id) in ids.iter().enumerate() {
        let id = wire(Class::Mob, *id);
        for t in (3..=TICKS).step_by(3) {
            let (from, turn, _) = pose(i, t - 3);
            let path: Vec<PositionStep> = (1..=3).map(|n| PositionStep { position: pose(i, t - 3 + n).0.to_array(), tick_offset: n as i32 }).collect();
            let (_, to, head) = pose(i, t);
            let m = ClientboundEntityMove::between(id, Pose { pos: from.to_array(), turn }, &path, to, true).unwrap();
            let head = DataValue { id: HEAD, serializer: 1, value: head.to_be_bytes().to_vec().into() };
            before += info.encode(&m).unwrap().len() + info.encode(&ClientboundSetEntityData { id, packed_items: vec![head] }).unwrap().len();
        }
    }
    let each = |n: usize| n * 20 / TICKS;
    println!("二十头牛在走，移动的包每秒：{} → {} 字节", each(before), each(after));
    assert!(after * 2 < before, "每秒 {} → {} 字节", each(before), each(after));
}

// ---------------- 掉落物和飞着的自己走（openspec 变更 net-entity-pace） ----------------

/// 空中一块石头平台的顶面，从 -24 到 24，高过地形。
const FLOOR: i32 = 41;
/// 规格里的误差。
const CLOSE: f64 = 0.01;

/// 高出平台 `up` 格。
fn above(x: f64, up: f64) -> DVec3 {
    DVec3::new(x, FLOOR as f64 + up, 0.5)
}

/// 世界真的走。甲的副本自己算，看的是他自己手里的方块；乙和甲看到的一样，收到的包原样留着好数。
struct Flying {
    s: Stage,
    b: Client,
}

/// 一刻里说到某一个实体的包各几个。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Told {
    /// 位置：和上次差多少的、绝对的。
    places: usize,
    /// 带速度的状态。
    motions: usize,
    /// 状态，带不带速度都算。
    states: usize,
}

impl Told {
    /// 说它在哪的包：一次纠正是位置、速度各一个，成对的算一个；只来了一样的也算一个。
    fn pairs(self) -> usize {
        self.places.max(self.motions)
    }
}

/// `slot` = 这类实体的速度是第几项状态。
fn told(packets: &[Received], id: i32, slot: u8) -> Told {
    let mut t = Told::default();
    for p in packets {
        let moved = p.get::<ClientboundEntityMove>().is_some_and(|p| p.id == id) || p.get::<ClientboundEntityPositionSync>().is_some_and(|p| p.id == id);
        t.places += moved as usize;
        if let Some(d) = p.get::<ClientboundSetEntityData>().filter(|d| d.id == id) {
            t.states += 1;
            t.motions += d.packed_items.iter().any(|v| v.id == slot) as usize;
        }
    }
    t
}

/// [`Stage::fence`] 发的三种。
fn is_fence(p: &Received) -> bool {
    p.is::<ClientboundDebugSample>() || p.is::<ClientboundLevelChunkWithLight>() || p.is::<ClientboundProjectilePower>()
}

impl Flying {
    fn new() -> Self {
        let mut s = stage(5);
        // 不让动物冒出来，包里只有要数的
        s.game.lv.game_rules.set(Rule::SPAWN_MOBS, 0);
        let pad: Vec<_> = (-24..=24).flat_map(|x| (-24..=24).map(move |z| ([x, FLOOR - 1, z], STONE))).collect();
        assert!(s.store.set_blocks(&pad), "前提：平台铺上了");
        // 乙不在 `Game` 里，按甲的位置看
        s.views.insert("B".into(), view((0, 0), 5));
        s.join("B", Scheme::Quic);
        s.finish();
        for c in &s.clients {
            assert_eq!(c.replica.chunk.block([20, FLOOR - 1, 20]), STONE, "前提：客户端手里也有平台");
        }
        let b = s.clients.remove(1);
        Self { s, b }
    }

    /// 走一刻，次序照 `DedicatedServer::tick` 和 `replica::Local::heard`。返回乙这一刻收到的包。
    fn step(&mut self) -> Vec<Received> {
        let s = &mut self.s;
        let replica = &mut s.clients[0].replica;
        replica.tick();
        let runs = replica.level.tick_rate.runs();
        let round = s.game.tick_all(&mut Stored(&mut s.store), &mut [] as &mut [(u32, NoHost)]);
        s.server.foresee(&mut s.game, round.ran, &Stored(&mut s.store));
        s.tick();
        s.fence();
        let replica = &mut s.clients[0].replica;
        if runs {
            replica.fly(&s.game.player);
        }
        replica.entities.settle(true);
        replica.objects.settle(true);
        self.hear()
    }

    /// 乙收到三道栅栏为止，栅栏去掉。
    fn hear(&mut self) -> Vec<Received> {
        let start = Instant::now();
        let mut out: Vec<Received> = Vec::new();
        while out.iter().filter(|p| is_fence(p)).count() < 3 {
            assert!(start.elapsed() < WAIT, "发给乙的包一直没收完");
            self.b.connection.tick(&mut ());
            self.b.connection.process(&mut out, |out: &mut Vec<Received>, e| match e {
                ClientEvent::Packet(p) => out.push(p),
                ClientEvent::Bundle(all) => out.extend(all),
                _ => {}
            });
            nap();
        }
        out.retain(|p| !is_fence(p));
        out
    }

    /// 放一个掉落物，合不起来的那种，不会被旁边的并走。
    fn drop_at(&mut self, pos: DVec3) {
        self.s.game.drops.spawn_item(pos, DVec3::ZERO, single(), 10);
    }

    /// 唯一的那个掉落物：服务端的、副本里的。
    fn drops(&self) -> (&ItemEntity, &ItemEntity) {
        let (real, mine) = (&self.s.game.drops.list, self.s.clients[0].replica.entities.drops());
        assert_eq!((real.len(), mine.len()), (1, 1), "两边都正好一个掉落物");
        assert_eq!(real[0].id, mine[0].id);
        (&real[0], &mine[0])
    }

    /// 唯一的那个蛋。
    fn shots(&self) -> (&Shot, &Shot) {
        let (real, mine) = (&self.s.game.mobs.shots, self.s.clients[0].replica.entities.shots());
        assert_eq!((real.len(), mine.len()), (1, 1), "两边都正好一个蛋");
        assert_eq!(real[0].id, mine[0].id);
        (&real[0], &mine[0])
    }

    /// 副本里的物件。
    fn thing(&self, key: u32) -> &Thing {
        self.s.clients[0].replica.objects.iter().find(|(k, _)| *k == key).expect("副本里应有它").1
    }

    /// 掉落物在平台上停稳。
    fn rest(&mut self, x: f64) {
        self.drop_at(above(x, 1.0));
        (0..50).for_each(|_| _ = self.step());
        let was = self.drops().0.pos;
        (0..10).for_each(|_| _ = self.step());
        let (real, mine) = self.drops();
        assert!(real.on_ground && real.pos == was, "前提：停在地上了，却从 {was} 到了 {}", real.pos);
        assert!(mine.pos.distance(real.pos) < CLOSE);
    }
}

/// 一格只放得下一个的物品。
fn single() -> Stack {
    let s = Stack::named("iron_pickaxe", 1).expect("前提：有铁镐");
    assert_eq!(s.max(), 1, "前提：合不起来");
    s
}

// interest-management / 掉落物和飞着的自己走 / 掉在地上的
#[test]
fn 掉在地上的自己走() {
    let mut f = Flying::new();
    f.drop_at(above(8.5, 10.0));
    let (mut before, mut sent, mut air) = (above(8.5, 10.0), 0, 0);
    // 出现的那一刻，加上 100 刻
    for t in 0..=100 {
        let packets = f.step();
        let (real, mine) = f.drops();
        sent += told(&packets, wire(Class::Drop, real.id), item::MOTION).pairs();
        if !real.on_ground {
            assert!(real.pos.y < before.y, "前提：第 {t} 刻还在往下落");
            air += 1;
        }
        assert!(mine.pos.distance(real.pos) < CLOSE, "第 {t} 刻：副本在 {}，应在 {}", mine.pos, real.pos);
        before = real.pos;
    }
    assert!(air > 15, "前提：落了一阵，只有 {air} 刻");
    assert!(f.drops().0.on_ground && (before.y - FLOOR as f64).abs() < 1e-6, "前提：落到平台上了，在 {before}");
    assert!(sent <= 7, "说它位置的包发了 {sent} 个");
}

// interest-management / 掉落物和飞着的自己走：停着的隔 400 刻才补（需求正文，没有单独的场景）
#[test]
fn 停着的掉落物很久才补() {
    let mut f = Flying::new();
    f.rest(8.5);
    let id = wire(Class::Drop, f.drops().0.id);
    // 停稳以前最后一次补的到现在不会超过 60 刻，再过 100 刻离 400 还远
    let sent: Vec<(i32, Told)> = (0..100).map(|t| (t, told(&f.step(), id, item::MOTION))).filter(|(_, t)| t.pairs() > 0).collect();
    assert!(sent.is_empty(), "停着不该发，却在这几刻发了：{sent:?}");
}

// interest-management / 掉落物和飞着的自己走：方块照服务器说的（没有单独的场景）。自己先挖掉、服务器还没答应的那一格上面的不往下掉
#[test]
fn 没确认的挖掘掉落物不往下掉() {
    let mut f = Flying::new();
    f.rest(8.5);
    let under = [8, FLOOR - 1, 0];
    let chunk = &mut f.s.clients[0].replica.chunk;
    chunk.pending.start(above(8.5, 0.0));
    assert!(chunk.predict(under, world::AIR), "前提：先挖掉了");
    chunk.pending.stop();
    for t in 0..10 {
        f.step();
        assert_eq!(f.s.clients[0].replica.chunk.block(under), world::AIR, "前提：第 {t} 刻还没确认");
        let (real, mine) = f.drops();
        assert_eq!(mine.pos, real.pos, "第 {t} 刻");
    }
}

// interest-management / 掉落物和飞着的自己走 / 扔出去的
#[test]
fn 扔出去的蛋自己飞() {
    let mut f = Flying::new();
    let from = above(0.5, 25.0);
    assert!(f.s.game.mobs.throw_egg("egg", from, DVec3::new(1.0, 0.3, 0.2)));
    let (mut before, mut sent) = (from, 0);
    for t in 0..=30 {
        let packets = f.step();
        let (real, mine) = f.shots();
        sent += told(&packets, wire(Class::Shot, real.id), item::SHOT_MOTION).pairs();
        assert!(real.pos.distance(before) > 0.5, "前提：第 {t} 刻在飞");
        assert!(mine.pos.distance(real.pos) < CLOSE, "第 {t} 刻：副本在 {}，应在 {}", mine.pos, real.pos);
        before = real.pos;
    }
    assert!(sent <= 4, "说它位置的包发了 {sent} 个");
}

// interest-management / 掉落物和飞着的自己走 / 扔出去的：瓶子也是，飞了几刻自己数
#[test]
fn 扔出去的瓶子自己飞() {
    let mut f = Flying::new();
    let from = above(0.5, 35.0);
    let bottle = Stack::named("glass_bottle", 1).expect("前提：有玻璃瓶");
    f.s.game.lv.throw_item(from, DVec3::new(0.6, 0.3, 0.1), bottle, 0.05, 0);
    let (mut before, mut sent) = (from, 0);
    for t in 0..=30u32 {
        let packets = f.step();
        let real = f.s.game.lv.thrown[0].clone();
        sent += told(&packets, wire(Class::Object, real.key), object::MOTION).pairs();
        assert!(real.pos.distance(before) > 0.3, "前提：第 {t} 刻在飞");
        assert_eq!(real.life, t + 1, "前提：飞一刻数一刻");
        let Thing::Thrown(mine) = f.thing(real.key) else { panic!("副本里不是瓶子") };
        assert!(mine.pos.distance(real.pos) < CLOSE, "第 {t} 刻：副本在 {}，应在 {}", mine.pos, real.pos);
        assert_eq!(mine.life, real.life, "第 {t} 刻：飞了几刻");
        before = real.pos;
    }
    assert!(sent <= 4, "说它位置的包发了 {sent} 个");
}

// interest-management / 掉落物和飞着的自己走 / 落沙和 TNT
#[test]
fn 落沙和点燃的炸药自己落() {
    let mut f = Flying::new();
    let (sand, tnt) = (above(8.5, 40.0), above(-8.5, 40.0));
    f.s.game.lv.falling.push(Falling { pos: sand, old: sand, vel: DVec3::ZERO, id: SAND, time: 0, fall: 0.0, key: 0 });
    f.s.game.lv.tnt.push(Tnt { pos: tnt, old: tnt, vel: DVec3::ZERO, fuse: 80, barrel: false, key: 0, by: 0 });
    let mut before = [sand.y, tnt.y];
    // 各自的位置、状态
    let mut sent = [[0; 2]; 2];
    for t in 0..=30 {
        let packets = f.step();
        let (s, b) = (&f.s.game.lv.falling[0], &f.s.game.lv.tnt[0]);
        for (n, key) in [s.key, b.key].into_iter().enumerate() {
            let t = told(&packets, wire(Class::Object, key), object::MOTION);
            sent[n][0] += t.places;
            sent[n][1] += t.states;
        }
        assert!(s.pos.y < before[0] && b.pos.y < before[1], "前提：第 {t} 刻都在往下落");
        assert_eq!(b.fuse, 79 - t, "前提：引线在烧");
        let Thing::Falling(mine) = f.thing(s.key) else { panic!("副本里不是落沙") };
        assert_eq!(mine.pos, s.pos, "第 {t} 刻：落沙");
        let Thing::Tnt(mine) = f.thing(b.key) else { panic!("副本里不是 TNT") };
        assert_eq!((mine.pos, mine.fuse), (b.pos, b.fuse), "第 {t} 刻：TNT");
        before = [s.pos.y, b.pos.y];
    }
    for (name, [places, states]) in ["落沙", "TNT"].into_iter().zip(sent) {
        assert!(places <= 5 && states <= 5, "{name}：位置的包 {places} 个，状态的包 {states} 个");
    }
}

// interest-management / 掉落物和飞着的自己走 / 被推了一下
#[test]
fn 掉落物被推了一下() {
    let mut f = Flying::new();
    f.rest(8.5);
    let from = f.drops().0.pos;
    f.s.game.drops.list[0].delta.x = 0.5;
    for t in 0..40 {
        let packets = f.step();
        let (real, mine) = f.drops();
        if t == 0 {
            assert!(real.pos.x - from.x > 0.3, "前提：推动了，在 {}", real.pos);
            let now = told(&packets, wire(Class::Drop, real.id), item::MOTION);
            assert_eq!((now.places, now.motions), (1, 1), "当刻就发位置和速度");
        }
        assert!(mine.pos.distance(real.pos) < CLOSE, "推了以后第 {t} 刻：副本在 {}，应在 {}", mine.pos, real.pos);
    }
    assert!(f.drops().0.pos.x - from.x > 1.0, "前提：滑出去一格多");
}

// interest-management / 掉落物和飞着的自己走 / 被带着走
#[test]
fn 掉落物被带着走() {
    let mut f = Flying::new();
    f.rest(-8.5);
    for t in 0..40 {
        let before = f.drops().0.pos;
        f.s.game.drops.list[0].pos.x += 0.1;
        let packets = f.step();
        let (real, mine) = f.drops();
        assert!(real.pos.x - before.x > 0.09, "前提：第 {t} 刻挪动了");
        assert_eq!(told(&packets, wire(Class::Drop, real.id), item::MOTION).places, 1, "第 {t} 刻要发位置");
        assert_eq!(mine.pos, real.pos, "第 {t} 刻");
    }
}

// interest-management / 掉落物和飞着的自己走 / 世界停住（点燃的 TNT 一起看：引线也要停）
#[test]
fn 世界停住时都不动() {
    let mut f = Flying::new();
    f.drop_at(above(8.5, 30.0));
    let tnt = above(-8.5, 30.0);
    f.s.game.lv.tnt.push(Tnt { pos: tnt, old: tnt, vel: DVec3::ZERO, fuse: 80, barrel: false, key: 0, by: 0 });
    // 两边都一样；返回掉落物在哪、引线多长
    let same = |f: &Flying, when: &str| {
        let (real, mine) = f.drops();
        assert_eq!(mine.pos, real.pos, "{when}：掉落物");
        let b = &f.s.game.lv.tnt[0];
        let Thing::Tnt(t) = f.thing(b.key) else { panic!("副本里不是 TNT") };
        assert_eq!((t.pos, t.fuse), (b.pos, b.fuse), "{when}：TNT");
        (real.pos, b.pos, b.fuse)
    };
    let mut at = (above(8.5, 30.0), tnt, 80);
    let mut fall = |f: &mut Flying, n: i32, when: &str| {
        for t in 0..n {
            f.step();
            let now = same(&*f, &format!("{when}第 {t} 刻"));
            assert!(now.0.y < at.0.y && now.1.y < at.1.y && now.2 == at.2 - 1, "前提：{when}第 {t} 刻在走，{at:?} → {now:?}");
            at = now;
        }
        at
    };
    let stop = fall(&mut f, 5, "冻结以前");
    f.s.game.lv.tick.set_frozen(true);
    for t in 0..20 {
        f.step();
        assert!(f.s.clients[0].replica.level.tick_rate.is_frozen(), "前提：客户端收到了");
        assert_eq!(same(&f, &format!("冻结第 {t} 刻")), stop, "冻结第 {t} 刻不该动");
        let mine = f.drops().1;
        assert_eq!(mine.old, mine.pos, "冻结第 {t} 刻：画在最后的位置");
    }
    f.s.game.lv.tick.set_frozen(false);
    fall(&mut f, 20, "放开以后");
}

// interest-management / 掉落物和飞着的自己走：单人照旧每刻发（需求正文，没有单独的场景）。
// 不限范围时发的节奏和单人一样；位置不一样：台子走的是 QUIC，会取整，真的单人走内存连接，不取整
#[test]
fn 不限范围的掉落物照旧每刻发() {
    let mut f = Flying::new();
    f.s.server.broadcast = None;
    f.drop_at(above(8.5, 20.0));
    for t in 0..20 {
        let packets = f.step();
        let (real, mine) = f.drops();
        let now = told(&packets, wire(Class::Drop, real.id), item::MOTION);
        // 头一刻的位置在出现的包里
        assert_eq!((now.places, now.motions), ((t > 0) as usize, 0), "第 {t} 刻");
        assert!(near(mine.pos, real.pos), "第 {t} 刻：副本在 {}，应在 {}", mine.pos, real.pos);
    }
}

/// 200 个刚掉出来的掉落物、50 个飞着的蛋，出现以后过 100 刻：发给乙的全部包编出来多少字节，最后各在哪。
fn crowd(broadcast: Option<i32>) -> (usize, Vec<DVec3>) {
    let mut f = Flying::new();
    f.s.server.broadcast = broadcast;
    let g = &mut f.s.game;
    // 离玩家远一点，不给捡走
    let cells = (-10..10).flat_map(|x: i32| (-10..10).map(move |z: i32| (x * 2, z * 2))).filter(|(x, z)| x.abs().max(z.abs()) > 4);
    for (x, z) in cells.take(200) {
        g.drops.pop_resource(IVec3::new(x, FLOOR, z), single());
    }
    for i in 0..50 {
        let (sin, cos) = (i as f64 / 50.0 * std::f64::consts::TAU).sin_cos();
        // 几乎朝天扔，100 刻里落不到平台
        assert!(g.mobs.throw_egg("egg", above(0.5, 29.0) + DVec3::new(cos, 0.0, sin) * 4.0, DVec3::new(cos * 0.3, 1.0, sin * 0.3)));
    }
    let info = Protocols::game(Arc::default()).unwrap().get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let mut bytes = 0;
    // 哪种包几个、多少字节，出现的那一刻另算
    let mut kinds = std::collections::BTreeMap::<(bool, String), (usize, usize)>::new();
    for t in 0..=100 {
        for p in f.step() {
            let n = info.encode(&*p.packet).unwrap_or_else(|e| panic!("{p:?} 编不回去：{e}")).len();
            bytes += n;
            let name = format!("{p:?}").chars().filter(|c| !c.is_ascii_digit()).take(70).collect();
            let kind = kinds.entry((t == 0, name)).or_default();
            *kind = (kind.0 + 1, kind.1 + n);
        }
    }
    for ((first, name), (count, n)) in kinds {
        println!("{broadcast:?} {} {count} 个 {n} 字节 {name}", if first { "出现" } else { "之后" });
    }
    let g = &f.s.game;
    assert_eq!((g.drops.list.len(), g.mobs.shots.len(), g.mobs.list.len()), (200, 50, 0), "前提：掉落物和蛋一个没少，没有别的生物");
    (bytes, g.drops.list.iter().map(|d| d.pos).chain(g.mobs.shots.iter().map(|s| s.pos)).collect())
}

// interest-management / 掉落物和飞着的自己走 / 省了多少
#[test]
fn 省下四成的字节() {
    // 不限范围的每刻发位置、不带速度、取整，没有这个变更时收到的就是这样
    let (old, there) = crowd(None);
    let (new, here) = crowd(Some(100));
    println!("200 个掉落物、50 个蛋，100 刻：每刻都发 {old} 字节，自己走 {new} 字节，是原来的 {:.1}%", new as f64 / old as f64 * 100.0);
    assert_eq!(here, there, "前提：两次的世界走得一样");
    assert!(new * 10 < old * 6, "每刻都发 {old} 字节，自己走 {new} 字节，没省到四成");
}

// experience-orbs / 联机的经验球 / 落下时一样
#[test]
fn 经验球落下时一样() {
    let mut f = Flying::new();
    let feet = above(0.5, 0.0);
    f.s.game.player.pos = feet;
    f.s.game.player.on_ground = true;
    // 甲看得见球，但离它水平 12 格，乙只收包，不在游戏里。
    let from = above(12.5, 5.0);
    let chunk = &f.s.clients[0].replica.chunk;
    assert_eq!(chunk.block([12, FLOOR - 1, 0]), STONE, "前提：球下方有石头平台");
    for y in FLOOR..=FLOOR + 5 {
        assert_eq!(chunk.block([12, y, 0]), world::AIR, "前提：下落路径的 Y={y} 是空气");
    }
    f.s.game.lv.add_orb(sim::orb::Orb::new(from, DVec3::ZERO, 3));
    assert_eq!(f.s.game.lv.orbs.len(), 1, "前提：只有一个经验球");
    assert_eq!((f.s.game.lv.orbs[0].pos, f.s.game.lv.orbs[0].delta), (from, DVec3::ZERO), "前提：球在平台上方 5 格处静止");

    let mut before = from;
    let mut still = 0;
    let mut last_update = None;
    let mut positions = 0;
    for t in 1..=160 {
        let packets = f.step();
        let [real] = f.s.game.lv.orbs.as_slice() else { panic!("第 {t} 刻：服务端应有一个经验球") };
        let Thing::Orb(mine) = f.thing(real.key) else { panic!("第 {t} 刻：副本里应是经验球") };
        assert!((real.pos.x - f.s.game.player.pos.x).abs() > 8.0, "前提：第 {t} 刻没有玩家能吸引球");
        if t == 1 {
            assert!(real.pos.y < from.y && !real.on_ground, "前提：第一刻已经开始下落，仍在空中");
        }
        let distance = mine.pos.distance(real.pos);
        assert!(distance < 0.001, "第 {t} 刻：副本在 {}，服务端在 {}，相差 {distance} 格", mine.pos, real.pos);

        let on_platform = real.on_ground && (real.pos.y - FLOOR as f64).abs() < 1e-9;
        still = if on_platform && real.pos == before { still + 1 } else { 0 };
        before = real.pos;

        // 出现时的位置在生成包里，从后续的位置和速度包量间隔。
        if t > 1 {
            let update = told(&packets, wire(Class::Object, real.key), object::MOTION);
            assert!(update.pairs() <= 1, "第 {t} 刻：同一刻发了多次位置或速度：{update:?}");
            if update.pairs() != 0 {
                if let Some(last) = last_update {
                    assert!(t - last >= 20, "第 {last} 刻和第 {t} 刻都发了位置或速度，间隔不足 20 刻");
                }
                last_update = Some(t);
            }
            positions += update.places;
            if still > 40 {
                assert_eq!((update.places, update.motions), (0, 0), "第 {t} 刻：已经停住 {still} 刻");
            }
        }
        // 停住满 40 刻后继续观察 40 刻，覆盖两个检查周期。
        if still == 80 {
            break;
        }
    }
    assert_eq!(still, 80, "应落到平台上并连续停住 80 刻");
    assert!(positions > 0, "下落到停稳期间应至少收到一个后续位置包");
}

// experience-orbs / 联机的经验球 / 飞向玩家时一样
#[test]
fn 经验球飞向玩家时一样() {
    // 独立按 26.3 ExperienceOrb.tick / followNearbyPlayer 和 Entity.move 逐刻推算：
    // 先减 0.03，向半眼高 1.62F / 2 加单位方向 × (1 - 距离 / 8)² × 0.1。
    // 移动撞地时竖直速度清零，空气阻力 0.98F，着地乘石头摩擦 0.6F（先作 float 乘法）。
    // 撞地前速度低于 -0.03 时按 0.4 反弹。两种起点都在第 8、14 刻反弹，第 16 刻起贴地。
    let remaining = attraction(6, 40);
    assert!((remaining - 4.509359590807315).abs() < 1e-6, "第 40 刻水平距离 {remaining}");
}

#[test]
fn 经验球从五格外飞近玩家() {
    let remaining = attraction(5, 26);
    assert!(remaining <= 2.5, "第 26 刻应飞到离玩家水平 2.5 格以内，实际还差 {remaining} 格");
}

fn attraction(start: i32, ticks: i32) -> f64 {
    let mut f = Flying::new();
    let feet = above(0.5, 0.0);
    f.s.game.player.pos = feet;
    f.s.game.player.on_ground = true;
    // 球从静止起飞，双方之间的平台上方是空的。
    let from = above(start as f64 + 0.5, 1.0);
    let chunk = &f.s.clients[0].replica.chunk;
    for x in 0..=6 {
        assert_eq!(chunk.block([x, FLOOR - 1, 0]), STONE, "前提：X={x} 的平台是石头");
        for y in FLOOR..=FLOOR + 1 {
            assert_eq!(chunk.block([x, y, 0]), world::AIR, "前提：X={x}、Y={y} 的路径是空气");
        }
    }
    f.s.game.lv.add_orb(sim::orb::Orb::new(from, DVec3::ZERO, 3));
    assert_eq!(f.s.game.lv.orbs.len(), 1, "前提：只有一个经验球");
    assert_eq!((f.s.game.lv.orbs[0].pos, f.s.game.lv.orbs[0].delta), (from, DVec3::ZERO), "前提：球从静止开始");

    let mut remaining = from.x - feet.x;
    assert_eq!(remaining, start as f64, "前提：球在吸引范围内，离玩家水平 {start} 格");
    for t in 1..=ticks {
        f.step();
        let player = &f.s.game.player;
        assert_eq!(player.pos, feet, "前提：第 {t} 刻玩家站着没动");
        assert!(player.alive() && player.vitals.health > 0.0 && player.mode != GameMode::Spectator, "前提：第 {t} 刻玩家活着且不旁观");
        let [real] = f.s.game.lv.orbs.as_slice() else { panic!("第 {t} 刻：服务端应有一个经验球") };
        let Thing::Orb(mine) = f.thing(real.key) else { panic!("第 {t} 刻：副本里应是经验球") };
        let forward = real.pos.x - feet.x;
        assert!(forward > 0.0 && forward < remaining, "第 {t} 刻：球应飞向玩家，横向距离从 {remaining} 变为 {forward}");
        remaining = forward;
        let distance = mine.pos.distance(real.pos);
        assert!(distance < 0.05, "第 {t} 刻：副本在 {}，服务端在 {}，相差 {distance} 格", mine.pos, real.pos);
        if start == 5 && t < 26 {
            assert!(remaining > 2.5, "第 {t} 刻过早进入 2.5 格：{remaining}");
        }
    }
    remaining
}
