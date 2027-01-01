//! 自己在客户端走路的人：收他报来的位置和按键，拉回、传送时告诉他（openspec 变更 remote-world、prediction-move）。
//! 照 `ServerGamePacketListenerImpl.handleMovePlayer`、`handleAcceptTeleportPacket`、`teleport`。
//! 怎么检查在 `game::walk`，客户端的那一半在 `client/src/replica/position.rs`。

use game::Game;
use game::walk::{Place, Rein, Report};
use super::entity::{Class, unwire};
use protocol::game::misc::{ClientboundMoveVehicle, ClientboundPlayerLookAt, ClientboundPlayerRotation, EntityAnchor, LookAtEntity};
use sim::commands::{Rotation, Turn};
use glam::DVec3;
use protocol::game::player::*;
use protocol::game::types::{PositionMoveRotation, Relative};
use protocol::{Component, ConnectionHandle, Received};
use sim::player::Keys;

/// 收他报的一个包，`g` 里换上来的是他。不认的返回 None，认的返回他动了没有（没动也隔一阵报一次）；
/// 数不对就要断开，返回原因。
pub fn packet(p: &Received, g: &mut Game) -> Result<Option<bool>, Component> {
    if let Some(r) = p.get::<ServerboundRide>() {
        if ![r.x, r.y, r.z, r.y_rot as f64].iter().all(|v| v.is_finite()) {
            return Err(Component::translatable("multiplayer.disconnect.invalid_vehicle_movement"));
        }
        let (Some(walk), (Class::Mob, vehicle)) = (&mut g.walks, unwire(r.vehicle)) else { return Ok(Some(false)) };
        let pos = DVec3::new(r.x, r.y, r.z);
        let moved = g.ride == Some(vehicle) && g.mobs.get(vehicle).is_some_and(|m| m.pos != pos);
        return Ok(Some(walk.rein(Rein { vehicle, pulls: r.pulls, seq: r.seq, pos, yaw: r.y_rot, on_ground: r.on_ground }) && moved));
    }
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
        walk.off |= keys.shift;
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
    for (pos, [y_rot, x_rot]) in walk.pulled.drain(..) {
        let _ = to.send(ClientboundMoveVehicle { moving_to: PositionAndRotation { position: pos.to_array(), y_rot, x_rot } });
    }
    let mut rotations = walk.rotations.drain(..).peekable();
    let mut places = walk.out.drain(..);
    for i in 0..=places.len() {
        while let Some((_, rotation)) = rotations.next_if(|(at, _)| *at == i) {
            match rotation {
                Rotation::Angles(Turn([(relative_y, y_rot), (relative_x, x_rot)])) => {
                    let _ = to.send(ClientboundPlayerRotation { y_rot, relative_y, x_rot, relative_x });
                }
                Rotation::Look { eyes, at, target } => {
                    let anchor = |eyes| if eyes { EntityAnchor::Eyes } else { EntityAnchor::Feet };
                    let at_entity = target.map(|(id, eyes)| LookAtEntity { entity: super::entity::whose(id), to_anchor: anchor(eyes) });
                    let _ = to.send(ClientboundPlayerLookAt { from_anchor: anchor(eyes), position: at.to_array(), at_entity });
                }
            }
        }
        let Some(Place { id, pos, turn }) = places.next() else { break };
        let [(y_rel, y_rot), (x_rel, x_rot)] = turn.0;
        let flag = |on: bool, f: Relative| if on { f } else { Relative::NONE };
        let relatives = flag(y_rel, Relative::Y_ROT).union(flag(x_rel, Relative::X_ROT));
        let change = PositionMoveRotation { position: pos.to_array(), delta_movement: [0.0; 3], y_rot, x_rot };
        // 发不出去的已经断了
        let _ = to.send(ClientboundPlayerPosition { id, change, relatives });
    }
}
