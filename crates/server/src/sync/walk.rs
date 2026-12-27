//! 自己在客户端走路的人：收他报来的位置和按键，拉回、传送时告诉他（openspec 变更 remote-world、prediction-move）。
//! 照 `ServerGamePacketListenerImpl.handleMovePlayer`、`handleAcceptTeleportPacket`、`teleport`。
//! 怎么检查在 `game::walk`，客户端的那一半在 `client/src/replica/position.rs`。

use game::Game;
use game::walk::{Place, Report};
use glam::DVec3;
use protocol::game::player::*;
use protocol::game::types::{PositionMoveRotation, Relative};
use protocol::{Component, ConnectionHandle, Received};
use sim::player::Keys;

/// 收他报的一个包，`g` 里换上来的是他。不认的返回 None，认的返回他动了没有（没动也隔一阵报一次）；
/// 数不对就要断开，返回原因。
pub fn packet(p: &Received, g: &mut Game) -> Result<Option<bool>, Component> {
    let mut keys = None;
    let (seq, teleport, pos, turn, on_ground, horizontal_collision) = if let Some(m) = p.get::<ServerboundWalk>() {
        let i = m.input;
        keys = Some((Keys { forward: i.forward, backward: i.backward, left: i.left, right: i.right, jump: i.jump, shift: i.shift, sprint: i.sprint }, m.crawl));
        (Some(m.seq), Some(m.teleport), Some([m.x, m.y, m.z]), Some([m.y_rot, m.x_rot]), m.on_ground, m.horizontal_collision)
    } else if let Some(m) = p.get::<ServerboundMovePlayerPos>() {
        (None, None, Some([m.x, m.y, m.z]), None, m.on_ground, m.horizontal_collision)
    } else if let Some(m) = p.get::<ServerboundMovePlayerPosRot>() {
        (None, None, Some([m.x, m.y, m.z]), Some([m.y_rot, m.x_rot]), m.on_ground, m.horizontal_collision)
    } else if let Some(m) = p.get::<ServerboundMovePlayerRot>() {
        (None, None, None, Some([m.y_rot, m.x_rot]), m.on_ground, m.horizontal_collision)
    } else if let Some(m) = p.get::<ServerboundMovePlayerStatusOnly>() {
        (None, None, None, None, m.on_ground, m.horizontal_collision)
    } else if let Some(a) = p.get::<ServerboundAcceptTeleportation>() {
        (None, Some(a.id), Some([a.x, a.y, a.z]), Some([a.y_rot, a.x_rot]), false, false)
    } else if let Some(c) = p.get::<ServerboundPlayerCommand>() {
        match c.action {
            PlayerCommandAction::StartSprinting => g.player.sprinting = true,
            PlayerCommandAction::StopSprinting => g.player.sprinting = false,
            PlayerCommandAction::StartFallFlying => g.player.start_gliding(),
            _ => return Ok(None),
        }
        return Ok(Some(true));
    } else {
        return Ok(None);
    };
    if pos.is_some_and(|p| p.iter().any(|v| v.is_nan())) || turn.is_some_and(|r| r.iter().any(|v| !v.is_finite())) {
        return Err(Component::translatable("multiplayer.disconnect.invalid_player_movement"));
    }
    let Some(walk) = &mut g.walks else { return Ok(Some(false)) };
    let pos = pos.map(DVec3::from_array);
    let me = &g.player;
    let mut active = pos.is_some_and(|v| v != me.pos) || turn.is_some_and(|t| t != [me.y_rot, me.x_rot]);
    if !walk.report(Report { teleport, seq, pos, turn, on_ground, horizontal_collision }) {
        return Ok(Some(false));
    }
    if let Some((keys, crawl)) = keys {
        let h = &mut g.hands_on;
        active |= h.keys != keys || g.player.forced_crawl != crawl;
        (h.keys, h.shift) = (keys, keys.shift);
        g.player.forced_crawl = crawl;
    }
    Ok(Some(active))
}

/// 一刻走完：在这里被挪走、被拉回的告诉他。
pub fn send(g: &mut Game, to: &ConnectionHandle) {
    let Some(walk) = &mut g.walks else { return };
    for Place { id, pos, turn } in walk.out.drain(..) {
        let ([y_rot, x_rot], relatives) = match turn {
            Some(turn) => (turn, Relative::NONE),
            None => ([0.0; 2], Relative(Relative::Y_ROT.0 | Relative::X_ROT.0)),
        };
        let change = PositionMoveRotation { position: pos.to_array(), delta_movement: [0.0; 3], y_rot, x_rot };
        // 发不出去的已经断了
        let _ = to.send(ClientboundPlayerPosition { id, change, relatives });
    }
}
