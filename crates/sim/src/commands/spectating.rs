//! 旁观者附在别的实体上看（openspec 变更 commands-entity-actions design.md D7），照原版 26.3 `ServerPlayer.{setCamera,tick}`。
//! 不存档，原版也不存。

use super::entity::{self, EntityId};
use super::{Commands, Host, Turn};
use crate::player::GameMode;
use glam::DVec3;

/// 附着的对象。画面从哪看是客户端的事（`client/src/camera.rs`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Watching {
    pub target: EntityId,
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
        self.dismount(host, self.myself(), false);
        let p = host.player_mut();
        (p.pos, p.old_pos, p.delta) = (e.pos, e.pos, DVec3::ZERO);
        // 原版这里写了朝向（`ServerPlayer.setCamera`）
        let turn = [host.player().y_rot, host.player().x_rot];
        host.teleported(Turn::to(turn));
        self.watching = Some(Watching { target: t });
    }

    /// 每刻玩家的身体走之前：跟着对象转，返回身体该在哪。对象没了、不再旁观、按了潜行就看回自己（返回 None）。
    pub fn follow_watched(&mut self, host: &mut dyn Host, shift: bool) -> Option<DVec3> {
        let w = self.watching?;
        let there = entity::alive(self, host, w.target) && host.player().mode == GameMode::Spectator && !shift;
        let Some(e) = entity::get(self, host, w.target).filter(|_| there) else {
            self.watching = None;
            return None;
        };
        // absSnapTo
        let p = host.player_mut();
        (p.y_rot, p.x_rot) = (e.yaw, e.pitch);
        Some(e.pos)
    }
}
