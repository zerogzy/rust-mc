//! 旁观者附在别的实体上看（openspec 变更 commands-entity-actions design.md D7），照原版 26.3 `ServerPlayer.{setCamera,tick}`。
//! 不存档，原版也不存。

use super::entity::{self, EntityId};
use super::{Commands, Host};
use crate::player::GameMode;
use glam::DVec3;

/// 附着的对象，和画面要的两刻之间的视角。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Watching {
    pub target: EntityId,
    /// 对象的眼睛比脚高多少。
    pub eye: f64,
    /// (偏航, 俯仰)：上一刻、这一刻。
    pub from: (f32, f32),
    pub to: (f32, f32),
}

impl Commands {
    /// 玩家附在谁身上看；没有是 None。
    pub fn watching(&self) -> Option<&Watching> {
        self.watching.as_ref()
    }

    /// `setCamera`：换过去的当时就传送到它那里；None = 看回自己。
    pub(crate) fn watch_from(&mut self, host: &mut dyn Host, target: Option<EntityId>) {
        let Some(t) = target else {
            self.watching = None;
            return;
        };
        if self.watching.is_some_and(|w| w.target == t) {
            return;
        }
        let Some(e) = entity::get(self, host, t) else { return };
        self.dismount(host, EntityId::Player, false);
        let p = host.player_mut();
        (p.pos, p.old_pos, p.delta) = (e.pos, e.pos, DVec3::ZERO);
        host.teleported();
        let rot = (e.yaw, e.pitch);
        self.watching = Some(Watching { target: t, eye: e.eye, from: rot, to: rot });
    }

    /// 每刻玩家的身体走之前：跟着对象转，返回身体该在哪。对象没了、不再旁观、按了潜行就看回自己（返回 None）。
    pub fn follow_watched(&mut self, host: &mut dyn Host, shift: bool) -> Option<DVec3> {
        let w = self.watching?;
        let there = entity::alive(self, host, w.target) && host.player().mode == GameMode::Spectator && !shift;
        let Some(e) = entity::get(self, host, w.target).filter(|_| there) else {
            self.watching = None;
            return None;
        };
        let to = (e.yaw, e.pitch);
        // absSnapTo
        let p = host.player_mut();
        (p.y_rot, p.x_rot) = to;
        self.watching = Some(Watching { eye: e.eye, from: w.to, to, ..w });
        Some(e.pos)
    }
}
