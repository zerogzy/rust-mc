//! 场景测试：管理命令在哪里注册、单人里的 `kick`（openspec 变更 commands-admin，specs/commands-admin/spec.md）。
//! 别的场景要真的名单和连接，在 `server` 的 `tests/scenario/commands_admin.rs`。

use modtest::commandhost::CommandGame;
use sim::hooks::command::PermissionLevel::{self, Admins, Gamemasters, Owners};

const ADMINS: [&str; 11] = ["ban", "ban-ip", "banlist", "deop", "kick", "op", "pardon", "pardon-ip", "setidletimeout", "transfer", "whitelist"];
const OWNERS: [&str; 4] = ["save-all", "save-off", "save-on", "stop"];

fn error(c: &mut CommandGame, level: PermissionLevel, line: &str) -> String {
    let o = c.run_as(level, line);
    o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results)).key().unwrap_or_default().to_owned()
}

/// 能力 commands-admin / 需求「在哪里注册」 / 场景「单人没有」
#[test]
fn single_player_has_only_kick() {
    let mut c = CommandGame::new();
    for line in ["ban Player", "stop"] {
        assert_eq!(error(&mut c, Owners, line), "command.unknown.command", "{line}");
    }
    let here: Vec<_> = ADMINS.into_iter().chain(OWNERS).filter(|n| c.commands.has_command(n, Owners)).collect();
    assert_eq!(here, ["kick"]);
}

/// 能力 commands-admin / 需求「在哪里注册」 / 场景「权限等级」
#[test]
fn levels_on_a_dedicated_server() {
    let c = CommandGame::dedicated();
    for (names, needed) in [(&ADMINS[..], Admins), (&OWNERS[..], Owners)] {
        for name in names {
            for level in [Gamemasters, Admins, Owners] {
                assert_eq!(c.commands.has_command(name, level), level >= needed, "{name} 在 {level:?}");
            }
        }
    }
}

/// 能力 commands-admin / 需求「kick 命令」 / 场景「单人游戏」
#[test]
fn nobody_to_kick_in_single_player() {
    let mut c = CommandGame::new();
    assert_eq!(error(&mut c, Admins, "kick @s"), "commands.kick.singleplayer.failed");
    assert_eq!(error(&mut c, Admins, "kick Nobody"), "argument.entity.notfound.player");
}
