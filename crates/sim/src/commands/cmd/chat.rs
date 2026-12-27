//! 聊天和信息：`help`、`list`、`me`、`msg`（`tell`、`w`）、`version`，照抄原版 26.3 `HelpCommand`、`ListPlayersCommand`、
//! `EmoteCommands`、`MsgCommand`、`VersionCommand`、`commands/arguments/MessageArgument`、`network/chat/ChatType`
//! （openspec 变更 commands-chat）。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::component::color;
use crate::commands::entities::{split, uuid_text};
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, To, arg, lit};
use crate::hooks::command::{PermissionLevel, Text};

/// 官方 26.3 jar 的 `version.json`。
pub mod version {
    pub const ID: &str = "26.3";
    pub const NAME: &str = "26.3";
    pub const DATA: u32 = 5023;
    pub const SERIES: &str = "main";
    pub const PROTOCOL: u32 = 777;
    /// `2026-09-15T11:20:48+00:00` 的 `Date.toString()`，时区是 UTC 时的样子。
    pub const BUILD_TIME: &str = "Tue Sep 15 11:20:48 UTC 2026";
    pub const RESOURCE_PACK: &str = "97.1";
    pub const DATA_PACK: &str = "121.0";
}

pub fn nodes(dedicated: bool) -> Vec<Node> {
    let message = || arg("message", Ty::Message).run(msg);
    vec![
        lit("help").run(help).then(arg("command", Ty::Rest).run(help_one)),
        lit("list").run(list).then(lit("uuids").run(list)),
        lit("me").then(arg("action", Ty::Message).run(me)),
        lit("msg").then(arg("targets", Ty::PLAYERS).then(message())),
        lit("tell").to(To::Command("msg")),
        lit("w").to(To::Command("msg")),
        // 单人（内嵌服务器）不查权限
        lit("version").level(if dedicated { PermissionLevel::Gamemasters } else { PermissionLevel::All }).run(show_version),
    ]
}

fn help(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let mut lines = c.cmds.usage(s.level);
    lines.extend(c.host.more_usage(s.level).into_iter().flat_map(|m| m.1));
    for l in &lines {
        c.literal(s, format!("/{l}"));
    }
    Ok(lines.len() as i32)
}

fn help_one(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let line = a.str("command")?;
    let lines = match c.cmds.usage_of(line, s.level) {
        Some(l) => l.into_iter().map(|u| format!("/{line} {u}")).collect(),
        // 引擎的树里没有：FTB 和模组的指令，给整条的用法
        None => {
            let first = line.split(' ').next().unwrap_or_default();
            let found = c.host.more_usage(s.level).into_iter().find(|m| m.0 == first);
            found.ok_or_else(|| err("commands.help.failed", &[]))?.1.into_iter().map(|u| format!("/{u}")).collect::<Vec<_>>()
        }
    };
    let n = lines.len() as i32;
    lines.into_iter().for_each(|l| c.literal(s, l));
    Ok(n)
}

fn list(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let players = c.host.players();
    let names: Vec<String> = players
        .iter()
        .map(|(id, name)| if a.has("uuids") { c.host.translate("commands.list.nameAndId", &[name.clone(), uuid_text(split(*id))]) } else { name.clone() })
        .collect();
    let max = c.host.player_limit().to_string();
    c.success(s, "commands.list.players", &[&players.len().to_string(), &max, &names.join(", ")]);
    Ok(players.len() as i32)
}

fn me(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let text = c.message_text(s, a.message("action")?)?;
    let line = c.host.translate("chat.type.emote", &[s.name(c.cmds, c.host), text]);
    // `PlayerList.broadcastChatMessage`：每个在线的人一行
    for (id, _) in c.host.players() {
        c.host.send_to(id, line.clone(), None);
    }
    Ok(1)
}

fn msg(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let text = c.message_text(s, a.message("message")?)?;
    let gray = color("gray");
    let from = s.name(c.cmds, c.host);
    let line = c.host.translate("commands.message.display.incoming", &[from, text.clone()]);
    for &e in &who {
        let to = c.name(e);
        let out = c.host.translate("commands.message.display.outgoing", &[to, text.clone()]);
        c.system(s, out, gray);
        c.on(e, |c| c.host.message(line.clone(), gray));
    }
    Ok(who.len() as i32)
}

fn show_version(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    use version::*;
    let (data, protocol, hex) = (DATA.to_string(), PROTOCOL.to_string(), format!("{PROTOCOL:#x}"));
    let lines: [(&'static str, &[&str]); 10] = [
        ("commands.version.header", &[]),
        ("commands.version.id", &[ID]),
        ("commands.version.name", &[NAME]),
        ("commands.version.data", &[&data]),
        ("commands.version.series", &[SERIES]),
        ("commands.version.protocol", &[&protocol, &hex]),
        ("commands.version.build_time", &[BUILD_TIME]),
        ("commands.version.pack.resource", &[RESOURCE_PACK]),
        ("commands.version.pack.data", &[DATA_PACK]),
        ("commands.version.stable.yes", &[]),
    ];
    for (key, args) in lines {
        let line = Text::translatable(key, args).render(&|k, a| c.host.translate(k, a));
        c.system(s, line, None);
    }
    Ok(1)
}
