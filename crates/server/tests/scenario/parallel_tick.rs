//! 场景测试：实体分给几条线程发，每个人收到的和先后与一条线程时一样（openspec 变更 parallel-tick，specs/parallel-tick/spec.md）。

use game::{Game, Someone};
use glam::DVec3;
use protocol::game::entity::*;
use protocol::{ClientConnection, ClientEvent, GameProfile, Received, Uuid};
use server::{EmbeddedHooks, Server};
use sim::commands::Me;
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::{GameMode, Player};
use sim::sweep::Threads;
use std::sync::Arc;

const PEOPLE: usize = 12;

/// 一个包写成字，只管实体那几种；别的只写名字。
fn text(p: &Received) -> String {
    macro_rules! one {
        ($($t:ty),*) => { $(if let Some(p) = p.get::<$t>() { return format!("{p:?}"); })* };
    }
    one!(
        ClientboundAddEntity, ClientboundEntityPositionSync, ClientboundSetEntityData, ClientboundRemoveEntities, ClientboundSetPassengers, ClientboundSetEntityLink,
        ClientboundTakeItemEntity
    );
    format!("{p:?}")
}

/// 12 个人、一群牛、一些掉落物，走 40 刻。返回每个人每一刻收到的包，按先后。
fn run(threads: Option<Threads>) -> Vec<Vec<Vec<String>>> {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused) = (1.0, true);
    g.lv.threads = threads;
    // 每人一条自己的内存连接，在线的人都归第一个服务端
    let mut servers = Vec::new();
    let mut clients: Vec<ClientConnection> = Vec::new();
    for i in 0..PEOPLE {
        let name = format!("P{i}");
        let (mut s, c) = Server::embedded(GameProfile::offline(&name)).expect("内嵌的服务端应建得起来");
        if i > 0 {
            let mut one = Someone::new(Me::new(&name, Uuid::offline_player(&name).0), GameMode::Survival);
            one.player = Player::new(DVec3::new(i as f64 * 3.0, 64.0, 0.5), GameMode::Survival);
            one.spawned = true;
            s.players[0].id = Some(g.join(one));
        }
        servers.push(s);
        clients.push(c);
    }
    let others: Vec<_> = servers[1..].iter_mut().flat_map(|s| s.players.drain(..)).collect();
    servers[0].players.extend(others);

    let cows: Vec<u32> = (0..60).map(|i| g.mobs.spawn(Kind::Cow, DVec3::new(i as f64, 64.0, 5.0), i % 3 == 0, false)).collect();
    (0..30).for_each(|i| g.drops.spawn_item(DVec3::new(i as f64, 64.0, 9.0), DVec3::ZERO, Stack::new(world::STONE, 1 + i), 10));
    let mut got = vec![Vec::new(); PEOPLE];
    for t in 0..40u32 {
        for (i, m) in g.mobs.list.iter_mut().enumerate() {
            if (i as u32 + t).is_multiple_of(3) {
                m.pos.x += 0.3;
                m.yaw += 20.0;
            }
            m.hurt = if (i as u32 + t).is_multiple_of(7) { 10 } else { 0 };
        }
        // 走掉几只、捡走几个
        g.mobs.list.retain(|m| m.id != cows[t as usize]);
        if t % 2 == 0 {
            g.drops.list.pop();
        }
        g.ride = (t > 20).then_some(cows[59]);
        servers[0].receive(&mut g, &mut EmbeddedHooks);
        servers[0].send(&mut g);
        for (c, got) in clients.iter_mut().zip(&mut got) {
            c.tick(&mut ());
            let mut now = Vec::new();
            c.process(&mut now, |now: &mut Vec<String>, e| match e {
                ClientEvent::Packet(p) => now.push(text(&p)),
                ClientEvent::Bundle(all) => now.extend(all.iter().map(text)),
                _ => {}
            });
            got.push(now);
        }
    }
    got
}

// 结果和线程数无关 / 发给各人的
#[test]
fn everyone_gets_the_same_packets_on_any_number_of_threads() {
    let want = run(None);
    for (i, his) in want.iter().enumerate() {
        let all: Vec<&String> = his.iter().flatten().collect();
        for kind in ["ClientboundAddEntity", "ClientboundEntityPositionSync", "ClientboundSetEntityData", "ClientboundRemoveEntities", "ClientboundSetPassengers"] {
            assert!(all.iter().any(|p| p.starts_with(kind)), "前提：第 {i} 个人收到过 {kind}");
        }
    }
    for n in [1, 4, 15] {
        let got = run(Some(Threads { crowd: 0, ..Threads::new(Arc::new(jobs::pools_of(n))) }));
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            for (t, (got, want)) in got.iter().zip(want).enumerate() {
                assert_eq!(got, want, "{n} 条线程：第 {i} 个人第 {t} 刻");
            }
        }
    }
}
