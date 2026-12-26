//! 玩家自己的位置：客户端报上来的照收，这里把人挪走了（传送、重生）就告诉他（openspec 变更 remote-world）。
//! 照 `ServerGamePacketListenerImpl.teleport`、`handleMovePlayer`、`handleAcceptTeleportPacket`，
//! 不查走得合不合理（`prediction-move`）。

use game::Game;
use glam::DVec3;
use protocol::game::player::*;
use protocol::game::types::{PositionMoveRotation, Relative};
use protocol::{Component, ConnectionHandle, Received};

/// 原版的界限（`ServerGamePacketListenerImpl.clampHorizontal`、`clampVertical`）。
const FAR: f64 = 3.0e7;
const HIGH: f64 = 2.0e7;

/// 他自己以为在哪。
#[derive(Default)]
pub struct Seen {
    at: Option<DVec3>,
    rot: [f32; 2],
    /// 发出去还没回的传送；没回之前他报的都不算。
    waiting: Option<i32>,
    id: i32,
}

impl Seen {
    /// 收他报的一个包，`g` 里换上来的是他。不认的返回 None，认的返回他动了没有（没动也隔一阵报一次）；
    /// 数不对就要断开，返回原因。
    pub fn packet(&mut self, p: &Received, g: &mut Game) -> Result<Option<bool>, Component> {
        let (pos, rot, ground) = if let Some(m) = p.get::<ServerboundMovePlayerPos>() {
            (Some([m.x, m.y, m.z]), None, m.on_ground)
        } else if let Some(m) = p.get::<ServerboundMovePlayerPosRot>() {
            (Some([m.x, m.y, m.z]), Some([m.y_rot, m.x_rot]), m.on_ground)
        } else if let Some(m) = p.get::<ServerboundMovePlayerRot>() {
            (None, Some([m.y_rot, m.x_rot]), m.on_ground)
        } else if let Some(m) = p.get::<ServerboundMovePlayerStatusOnly>() {
            (None, None, m.on_ground)
        } else if let Some(a) = p.get::<ServerboundAcceptTeleportation>() {
            if self.waiting == Some(a.id) {
                self.waiting = None;
            }
            return Ok(Some(false));
        } else {
            return Ok(None);
        };
        if pos.is_some_and(|p| p.iter().any(|v| v.is_nan())) || rot.is_some_and(|r| r.iter().any(|v| !v.is_finite())) {
            return Err(Component::translatable("multiplayer.disconnect.invalid_player_movement"));
        }
        let Some(walk) = g.walks.as_mut().filter(|_| self.waiting.is_none() && self.at.is_some()) else { return Ok(Some(false)) };
        let was = (self.at, self.rot);
        if let Some([y_rot, x_rot]) = rot {
            self.rot = [y_rot, x_rot.clamp(-90.0, 90.0)];
            [g.player.y_rot, g.player.x_rot] = self.rot;
        }
        let to = pos.map(|[x, y, z]| DVec3::new(x.clamp(-FAR, FAR), y.clamp(-HIGH, HIGH), z.clamp(-FAR, FAR)));
        let to = to.or(self.at).expect("上面看过有");
        walk.report(g.player.pos, to, ground);
        self.at = Some(to);
        Ok(Some(was != (self.at, self.rot)))
    }

    /// 一刻走完：在这里被挪走了就传送他。骑着、坐着的跟着坐骑走，不算。
    pub fn send(&mut self, g: &Game, to: &ConnectionHandle) {
        // 还没落脚
        if !g.spawned || g.walks.is_none() {
            return;
        }
        let p = &g.player;
        let rot = [p.y_rot, p.x_rot];
        if self.at == Some(p.pos) && self.rot == rot {
            return;
        }
        let carried = self.at.is_some() && (g.ride.is_some() || g.seat.is_some());
        (self.at, self.rot) = (Some(p.pos), rot);
        if carried {
            return;
        }
        self.id = self.id.wrapping_add(1);
        self.waiting = Some(self.id);
        let change = PositionMoveRotation { position: p.pos.to_array(), delta_movement: [0.0; 3], y_rot: p.y_rot, x_rot: p.x_rot };
        // 发不出去的已经断了
        let _ = to.send(ClientboundPlayerPosition { id: self.id, change, relatives: Relative::NONE });
    }
}
