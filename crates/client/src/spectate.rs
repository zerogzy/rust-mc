//! 旁观附身的画面（openspec 变更 net-dialogs-camera，design.md D3）。照 `ClientPacketListener.handleSetCamera`、`Camera.setup`：
//! 附在谁身上听服务端的，从那个实体的眼睛看；联机时自己的身体跟着它。

use crate::camera::{CameraType, Controller};
use crate::replica::entity::Gaze;
use glam::DVec3;
use sim::commands::EntityId;

/// 正附在它身上。朝向一刻一变，画面在两刻之间匀着转。
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    id: EntityId,
    from: (f32, f32),
    to: (f32, f32),
}

impl Controller {
    /// 附着的实体这一帧在哪。手里没有它是 None。
    fn watched(&self, id: EntityId, pt: f64) -> Option<Gaze> {
        // 单人直接读世界，联机读收到的
        if let EntityId::Thing(n) = id {
            let t = if self.remote() { self.replica.display.things().find(|t| t.id == n) } else { self.game.cmd.engine.thing(n) }?;
            return Some(Gaze { now: t.pos, eye: t.pos + DVec3::Y * t.size().1 * 0.85, turn: (t.yaw, t.pitch) });
        }
        self.replica.entities.gaze(id, pt)
    }

    /// 每刻收完包以后：换到服务端说的那个实体，记下它朝哪。
    pub(crate) fn watch_tick(&mut self) {
        let me = EntityId::Player(self.replica.own.id());
        let found = self.replica.camera.filter(|id| *id != me).and_then(|id| Some((id, self.watched(id, 1.0)?)));
        let was = self.watch.filter(|w| found.as_ref().is_some_and(|f| f.0 == w.id));
        self.watch = found.as_ref().map(|(id, g)| Watch { id: *id, from: was.map_or(g.turn, |w| w.to), to: g.turn });
        // 单人的身体世界那边已经挪了
        if let Some((_, g)) = found.filter(|_| self.remote()) {
            let p = &mut self.game.player;
            (p.old_pos, p.pos, p.delta) = (p.pos, g.now, DVec3::ZERO);
            (p.y_rot, p.x_rot) = g.turn;
        }
    }

    /// 正附在谁身上看。
    pub fn watching(&self) -> Option<EntityId> {
        self.watch.map(|w| w.id)
    }

    /// 附身时从哪看：眼睛和朝向。
    pub(crate) fn watch_view(&self) -> Option<(DVec3, (f32, f32))> {
        let w = self.watch?;
        let pt = self.pt();
        let turn = (w.to.0 - w.from.0 + 180.0).rem_euclid(360.0) - 180.0;
        Some((self.watched(w.id, pt as f64)?.eye, (w.from.0 + turn * pt, w.from.1 + (w.to.1 - w.from.1) * pt)))
    }

    /// 这一帧朝哪看（度），正面的第三人称转过身来（`Camera.setup`）。
    pub fn facing(&self) -> (f32, f32) {
        let p = &self.game.player;
        let (y, x) = self.watch_view().map_or((p.y_rot, p.x_rot), |v| v.1);
        if self.camera_type == CameraType::ThirdFront { (y + 180.0, -x) } else { (y, x) }
    }

    /// 本刻结束时的眼睛位置。第三人称的镜头后退不改变取光点。
    pub fn camera_eye(&self) -> DVec3 {
        let p = &self.game.player;
        self.watch.and_then(|w| self.watched(w.id, 1.0)).map_or_else(|| p.pos + DVec3::Y * p.eye_height_target() as f64, |g| g.eye)
    }

    /// 镜头跟的那个实体的脚在哪（`Camera.entity().position()`）。
    pub fn camera_feet(&self) -> DVec3 {
        self.watch.and_then(|w| self.watched(w.id, 1.0)).map_or(self.game.player.pos, |g| g.now)
    }
}
