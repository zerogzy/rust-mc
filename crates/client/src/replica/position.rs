//! 自己的位置：服务器传送就照做，每刻报一次走到哪了（openspec 变更 remote-world）。
//! 照 `ClientPacketListener.handleMovePlayer`、`LocalPlayer.sendPosition`。服务端的那一半在 `server/src/sync/walk.rs`。

use glam::DVec3;
use protocol::Received;
use protocol::game::player::*;
use protocol::game::types::Relative;
use sim::player::{Keys, Player};

/// 没动也隔这么多刻报一次。
const REMINDER: u32 = 20;
/// 动了这么多才算动（平方）。
const STILL: f64 = 2.0e-4 * 2.0e-4;
/// 变了以后一共报几刻：移动的包走不可靠通道，会丢。
const REPEAT: u32 = 3;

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
    /// 照做过的最后一次传送、报到第几个（`ServerboundWalk`）。
    pub teleport: i32,
    seq: i32,
    keys: Keys,
    crawl: bool,
    sprinting: bool,
    gliding: bool,
    /// 上次有变化以后还要报几刻。
    again: u32,
}

/// 这一刻要报的。发的是 [`Position::walk`]，里面的数只有测试看。
#[cfg_attr(not(test), allow(dead_code))]
pub enum Move {
    Pos(ServerboundMovePlayerPos),
    PosRot(ServerboundMovePlayerPosRot),
    Rot(ServerboundMovePlayerRot),
    Status(ServerboundMovePlayerStatusOnly),
}

impl Position {
    /// 照做过的最后一次传送的编号：没变就是服务器没有挪过人。
    pub fn last_teleport(&self) -> i32 {
        self.teleport
    }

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
            self.teleport = t.id;
            (self.at, self.rot) = (p.pos, [p.y_rot, p.x_rot]);
            out.push(ServerboundAcceptTeleportation { id: t.id, x: p.pos.x, y: p.pos.y, z: p.pos.z, y_rot: p.y_rot, x_rot: p.x_rot });
        }
        out
    }

    /// 走完一刻要发的：走到哪了、按着什么。[`Self::walked`] 说要报、按键变了时发，再重复两刻，后到的盖掉先到的。
    pub fn walk(&mut self, p: &Player, keys: Keys) -> Option<ServerboundWalk> {
        // 每刻都问，它自己数着刻
        let told = self.walked(p).is_some();
        let crawl = p.crawls();
        if told || (self.keys, self.crawl) != (keys, crawl) {
            (self.keys, self.crawl, self.again) = (keys, crawl, REPEAT);
        }
        self.again = self.again.checked_sub(1)?;
        self.seq = self.seq.wrapping_add(1);
        let Keys { forward, backward, left, right, jump, shift, sprint } = keys;
        let [x, y, z] = p.pos.to_array();
        Some(ServerboundWalk {
            teleport: self.teleport,
            seq: self.seq,
            x,
            y,
            z,
            y_rot: p.y_rot,
            x_rot: p.x_rot,
            on_ground: p.on_ground,
            horizontal_collision: p.horizontal_collision,
            input: Input { forward, backward, left, right, jump, shift, sprint },
            crawl,
        })
    }

    /// 开始、停止疾跑，张开鞘翅：变了就说一声（`LocalPlayer.sendIsSprintingIfNeeded`、`tryToStartFallFlying`）。
    pub fn commands(&mut self, p: &Player) -> impl Iterator<Item = ServerboundPlayerCommand> + use<> {
        let sprint = (p.sprinting != self.sprinting).then_some(if p.sprinting { PlayerCommandAction::StartSprinting } else { PlayerCommandAction::StopSprinting });
        let glide = (p.gliding > 0 && !self.gliding).then_some(PlayerCommandAction::StartFallFlying);
        (self.sprinting, self.gliding) = (p.sprinting, p.gliding > 0);
        sprint.into_iter().chain(glide).map(|action| ServerboundPlayerCommand { id: 0, action, data: 0 })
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
