//! 场景测试：生物没变的时候不发包（openspec 变更 entity-sync，`specs/embedded-server/spec.md`）。
//! 副本和真的对不对得上在 `crates/client/src/scenario_entity_sync.rs`。

use game::Game;
use glam::DVec3;
use protocol::game::entity::{ClientboundAddEntity, ClientboundEntityPositionSync};
use protocol::{ClientConnection, ClientEvent, GameProfile, Received};
use server::sync::entity::{Class, unwire, wire};
use server::{EmbeddedHooks, Server};
use sim::mob::{Kind, PLAYER, player_id};
use sim::player::GameMode;

fn tick(g: &mut Game, s: &mut Server, c: &mut ClientConnection) -> Vec<Received> {
    s.receive(g, &mut EmbeddedHooks);
    s.send(g);
    c.tick(&mut ());
    let mut out = Vec::new();
    c.process(&mut out, |out: &mut Vec<Received>, e| {
        if let ClientEvent::Packet(p) = e {
            out.push(p);
        }
    });
    out
}

// embedded-server / 生物由包更新 / 站着不动不发
#[test]
fn 站着不动不发() {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused, g.mobs.freeze) = (1.0, true, true);
    let (mut s, mut c) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
    for i in 0..5 {
        g.mobs.spawn(Kind::Cow, DVec3::new(i as f64 * 3.0, 64.0, 5.0), false, false);
    }
    let first = tick(&mut g, &mut s, &mut c);
    assert_eq!(first.iter().filter(|p| p.get::<ClientboundAddEntity>().is_some()).count(), 5);
    let mut syncs = 0;
    for t in 1..=800 {
        for p in tick(&mut g, &mut s, &mut c) {
            if p.get::<ClientboundEntityPositionSync>().is_some() {
                assert_eq!(t % 400, 0, "第 {t} 刻不该发位置");
                syncs += 1;
            } else {
                assert!(p.get::<protocol::game::level::ClientboundSetTime>().is_some(), "第 {t} 刻不该发 {p:?}");
            }
        }
    }
    assert_eq!(syncs, 10, "每 400 刻每只发一次位置");
}

// embedded-server / 生物由包更新 / 站着不动不发（踢翻很久的奶桶，刻数到顶了）
#[test]
fn 奶桶数到顶不发() {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused, g.mobs.freeze) = (1.0, true, true);
    let (mut s, mut c) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
    g.mobs.pails.push(sim::mob::farm::Pail { id: 1, spilt: u16::MAX, ..sim::mob::farm::Pail::new(DVec3::new(2.0, 64.0, 5.0), 0) });
    let first = tick(&mut g, &mut s, &mut c);
    assert_eq!(first.iter().filter(|p| p.get::<ClientboundAddEntity>().is_some()).count(), 1);
    for t in 1..=20 {
        for p in tick(&mut g, &mut s, &mut c) {
            assert!(p.get::<protocol::game::level::ClientboundSetTime>().is_some(), "第 {t} 刻不该发 {p:?}");
        }
    }
}

// embedded-server / 生物的位置丢包也不偏 / 可丢的全丢了
#[test]
fn 可丢的全丢了也不偏() {
    use protocol::game::entity::*;
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused, g.mobs.freeze) = (1.0, true, true);
    let (mut s, mut c) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(3.0, 64.0, 5.0), false, false);
    let line = wire(Class::Mob, id);
    let mut there = (DVec3::ZERO, [0.0f32; 3], false);
    for t in 0..100 {
        // 走一步、转身、转头、跳起来各有各的快慢，也有不变的时候
        let m = g.mobs.list.iter_mut().find(|m| m.id == id).unwrap();
        if t % 3 != 0 {
            m.pos += DVec3::new(0.1, if t % 7 == 0 { 0.4 } else { 0.0 }, 0.07);
        }
        if t % 5 == 0 {
            (m.yaw, m.pitch) = (m.yaw + 11.0, m.pitch - 0.5);
        }
        if t % 4 == 0 {
            m.head -= 7.0;
        }
        m.on_ground = t % 7 != 0;
        let real = (m.pos, [m.yaw, m.head, m.pitch], m.on_ground);
        for p in tick(&mut g, &mut s, &mut c) {
            // 登记在不可靠通道的（net-protocol「移动走不可靠通道」）一个也没到
            let lost = p.get::<ClientboundMoveEntityPos>().is_some()
                || p.get::<ClientboundMoveEntityPosRot>().is_some()
                || p.get::<ClientboundMoveEntityRot>().is_some()
                || p.get::<ClientboundRotateHead>().is_some()
                || p.get::<ClientboundSetEntityMotion>().is_some();
            if lost {
                continue;
            }
            if let Some(p) = p.get::<ClientboundAddEntity>() {
                there = (p.pos.into(), [p.y_rot, p.y_head_rot, p.x_rot], p.data != 0);
            } else if let Some(p) = p.get::<ClientboundEntityPositionSync>().filter(|p| p.id == line) {
                there = (p.position.end_position().unwrap().into(), [p.y_rot, there.1[1], p.x_rot], p.on_ground);
            } else if let Some(p) = p.get::<ClientboundSetEntityData>().filter(|p| p.id == line) {
                for v in &p.packed_items {
                    if let Ok(server::sync::entity::Value::Head(y)) = server::sync::entity::read(v) {
                        there.1[1] = y;
                    }
                }
            }
        }
        assert_eq!(there, real, "第 {t} 刻");
    }
}

// embedded-server / 实体在线上有不重复的编号 / 不撞号
#[test]
fn 线上的编号() {
    let all = [(Class::Mob, 1), (Class::Drop, 1), (Class::Shot, 1), (Class::Mob, 2), (Class::Player, PLAYER), (Class::Player, player_id(1))];
    let ids: std::collections::BTreeSet<i32> = all.iter().map(|(c, id)| wire(*c, *id)).collect();
    assert_eq!(ids.len(), all.len(), "{ids:?}");
    for (c, id) in all {
        assert!(wire(c, id) > 0, "0 留给没拴着");
        assert_eq!(unwire(wire(c, id)), (c, id));
    }
}
