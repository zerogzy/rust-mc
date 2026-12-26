//! 自己的位置：服务器传送就照做，每刻报一次走到哪了（openspec 变更 remote-world）。
//! 照 `ClientPacketListener.handleMovePlayer`、`LocalPlayer.sendPosition`。服务端的那一半在 `server/src/sync/position.rs`。

use glam::DVec3;
use protocol::Received;
use protocol::game::player::*;
use protocol::game::types::Relative;
use sim::player::Player;

/// 没动也隔这么多刻报一次。
const REMINDER: u32 = 20;
/// 动了这么多才算动（平方）。
const STILL: f64 = 2.0e-4 * 2.0e-4;

#[derive(Default)]
pub struct Position {
    /// 收到还没照做的传送。
    pub teleports: Vec<ClientboundPlayerPosition>,
    /// 传送过一次，知道自己在哪了。
    pub placed: bool,
    at: DVec3,
    rot: [f32; 2],
    ground: bool,
    wall: bool,
    since: u32,
}

/// 这一刻要报的。
pub enum Move {
    Pos(ServerboundMovePlayerPos),
    PosRot(ServerboundMovePlayerPosRot),
    Rot(ServerboundMovePlayerRot),
    Status(ServerboundMovePlayerStatusOnly),
}

impl Position {
    pub fn packet(&mut self, p: &Received) -> bool {
        let Some(t) = p.get::<ClientboundPlayerPosition>() else { return false };
        self.teleports.push(t.clone());
        true
    }

    /// 照收到的传送挪过去，返回要回的（照 `PositionMoveRotation.calculateAbsolute`）。
    pub fn place(&mut self, p: &mut Player) -> Vec<ServerboundAcceptTeleportation> {
        let mut out = Vec::new();
        for t in self.teleports.drain(..) {
            let has = |f: Relative| t.relatives.0 & f.0 != 0;
            let base = DVec3::new(if has(Relative::X) { p.pos.x } else { 0.0 }, if has(Relative::Y) { p.pos.y } else { 0.0 }, if has(Relative::Z) { p.pos.z } else { 0.0 });
            let v = DVec3::new(if has(Relative::DELTA_X) { p.delta.x } else { 0.0 }, if has(Relative::DELTA_Y) { p.delta.y } else { 0.0 }, if has(Relative::DELTA_Z) { p.delta.z } else { 0.0 });
            p.pos = base + DVec3::from_array(t.change.position);
            p.old_pos = p.pos;
            p.delta = v + DVec3::from_array(t.change.delta_movement);
            p.y_rot = t.change.y_rot + if has(Relative::Y_ROT) { p.y_rot } else { 0.0 };
            p.x_rot = (t.change.x_rot + if has(Relative::X_ROT) { p.x_rot } else { 0.0 }).clamp(-90.0, 90.0);
            (p.y_body_rot, p.y_body_rot_o) = (p.y_rot, p.y_rot);
            p.fall_distance = 0.0;
            self.placed = true;
            (self.at, self.rot) = (p.pos, [p.y_rot, p.x_rot]);
            out.push(ServerboundAcceptTeleportation { id: t.id, x: p.pos.x, y: p.pos.y, z: p.pos.z, y_rot: p.y_rot, x_rot: p.x_rot });
        }
        out
    }

    /// 走完一刻。
    pub fn walked(&mut self, p: &Player) -> Option<Move> {
        self.since += 1;
        let ([x, y, z], [y_rot, x_rot]) = (p.pos.to_array(), [p.y_rot, p.x_rot]);
        let (on_ground, horizontal_collision) = (p.on_ground, p.horizontal_collision);
        let moved = p.pos.distance_squared(self.at) > STILL || self.since >= REMINDER;
        let turned = self.rot != [y_rot, x_rot];
        let status = (self.ground, self.wall) != (on_ground, horizontal_collision);
        if moved {
            (self.at, self.since) = (p.pos, 0);
        }
        (self.rot, self.ground, self.wall) = ([y_rot, x_rot], on_ground, horizontal_collision);
        Some(match (moved, turned) {
            (true, true) => Move::PosRot(ServerboundMovePlayerPosRot { x, y, z, y_rot, x_rot, on_ground, horizontal_collision }),
            (true, false) => Move::Pos(ServerboundMovePlayerPos { x, y, z, on_ground, horizontal_collision }),
            (false, true) => Move::Rot(ServerboundMovePlayerRot { y_rot, x_rot, on_ground, horizontal_collision }),
            (false, false) if status => Move::Status(ServerboundMovePlayerStatusOnly { on_ground, horizontal_collision }),
            _ => return None,
        })
    }
}
