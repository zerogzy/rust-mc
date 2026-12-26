//! 场景测试：别的玩家没变的时候不发包（openspec 变更 player-sync，`specs/player-sync/spec.md`）。
//! 副本和真的对不对得上在 `crates/client/src/scenario_player_sync.rs`。

use game::{Game, Someone};
use glam::DVec3;
use protocol::game::entity::{ClientboundAddEntity, ClientboundEntityPositionSync};
use protocol::{ClientConnection, ClientEvent, GameProfile, Received, Uuid};
use server::sync::entity::{Class, wire};
use server::{EmbeddedHooks, Server};
use sim::commands::Me;
use sim::player::{GameMode, Player};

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

// player-sync / 别的玩家由包更新 / 站着不动不发
#[test]
fn 站着不动不发() {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused) = (1.0, true);
    let (mut s, mut c) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
    let uuid = Uuid::offline_player("Alice");
    let mut alice = Someone::new(Me::new("Alice", uuid.0), GameMode::Survival);
    alice.player = Player::new(DVec3::new(3.5, 64.0, 0.5), GameMode::Survival);
    alice.spawned = true;
    let id = wire(Class::Player, g.join(alice));

    let first = tick(&mut g, &mut s, &mut c);
    let added: Vec<_> = first.iter().filter_map(|p| p.get::<ClientboundAddEntity>()).map(|p| (p.id, p.uuid)).collect();
    assert_eq!(added, [(id, uuid)], "只有别人，没有他自己");
    let mut syncs = 0;
    for t in 1..=800 {
        for p in tick(&mut g, &mut s, &mut c) {
            if let Some(p) = p.get::<ClientboundEntityPositionSync>() {
                assert_eq!((t % 400, p.id), (0, id), "第 {t} 刻不该发位置");
                syncs += 1;
            } else {
                assert!(p.get::<protocol::game::level::ClientboundSetTime>().is_some(), "第 {t} 刻不该发 {p:?}");
            }
        }
    }
    assert_eq!(syncs, 2, "每 400 刻发一次位置");
}
