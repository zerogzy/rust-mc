//! 玩家能用的命令（openspec 变更 net-commands，design.md D4）。照 `PlayerList.sendPlayerPermissionLevel`。

use game::Game;
use protocol::ConnectionHandle;
use sim::hooks::command::PermissionLevel;
use std::sync::Arc;

/// 发的时候是几级权限、哪一份事件总线（模组指令在里面）。都没变，树就没变；数据包改不了它。
#[derive(Default)]
pub struct Seen(Option<(PermissionLevel, usize)>);

impl Seen {
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle) {
        let now = (game.command_level(), Arc::as_ptr(&game.lv.hooks) as usize);
        if self.0 != Some(now) {
            self.0 = Some(now);
            let _ = to.send(crate::chat::commands(game.command_tree()));
        }
    }
}
