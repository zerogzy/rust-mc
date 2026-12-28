//! 路标、对话框、镜头的包（openspec 变更 net-dialogs-camera，`specs/net-view/spec.md`）。客户端收下以后怎样在 client 的
//! `scenario_net_view.rs`。

use crate::player_state::{Stage, all};
use game::Someone;
use glam::DVec3;
use protocol::game::commands::ClientboundDialogs;
use protocol::game::misc::ClientboundSetCamera;
use protocol::game::scoreboard::{ClientboundTrackedWaypoint, ClientboundWaypointMoves, WaypointMove, WaypointOperation, WaypointStep};
use sim::commands::Me;
use sim::player::{GameMode, Player};

// net-view / 路标发给客户端 / 不变就不发（对话框、镜头也一样）
#[test]
fn 不变就不发() {
    let mut s = Stage::new(GameMode::Creative);
    let mut alice = Someone::new(Me::new("Alice", 5), GameMode::Survival);
    alice.player = Player::new(DVec3::new(3.5, 64.0, 0.5), GameMode::Survival);
    alice.spawned = true;
    let id = s.g.join(alice);

    let sent = |s: &mut Stage| {
        let l = s.tick();
        assert_eq!((all::<ClientboundDialogs>(&l).len(), all::<ClientboundSetCamera>(&l).len()), (0, 0));
        let whole = all::<ClientboundTrackedWaypoint>(&l).into_iter().map(|w| w.operation).collect::<Vec<_>>();
        (whole, all::<ClientboundWaypointMoves>(&l).into_iter().map(|p| p.moves).collect::<Vec<_>>())
    };
    let nothing = (vec![], vec![]);
    assert_eq!(sent(&mut s), (vec![WaypointOperation::Track], vec![]), "头一次");
    for t in 0..50 {
        assert_eq!(sent(&mut s), nothing, "第 {t} 刻");
    }
    s.g.as_player(id, |g| g.player.pos.x += 1.0).expect("前提：她在");
    assert_eq!(sent(&mut s), (vec![], vec![vec![WaypointMove { slot: 0, step: WaypointStep::Position([1, 0, 0]) }]]), "走了一格");
    assert_eq!(sent(&mut s), nothing);
}
