//! 旁观者从谁的眼睛看（openspec 变更 net-dialogs-camera，design.md D3）。照 `ServerPlayer.setCamera`。
//! 客户端的那一半在 `client/src/camera.rs`。

use super::entity::whose;
use game::Game;
use protocol::ConnectionHandle;
use protocol::game::misc::ClientboundSetCamera;
use sim::commands::EntityId;

/// 他现在附在谁身上；None = 看自己的。
#[derive(Default)]
pub struct Seen(Option<EntityId>);

impl Seen {
    /// 收的人是 `game.id`。
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle) {
        let now = game.cmd.engine.watching().map(|w| w.target);
        if self.0 != now {
            self.0 = now;
            let _ = to.send(ClientboundSetCamera { camera_id: whose(now.unwrap_or(EntityId::Player(game.id))) });
        }
    }
}
