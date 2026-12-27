//! `dialog`，照抄原版 26.3 `DialogCommand`（openspec 变更 commands-display）。对话框的写法在 `commands/dialog.rs`，界面在客户端。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::dialog::Dialog;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;
use std::sync::Arc;

pub fn node() -> Node {
    lit("dialog")
        .level(PermissionLevel::Gamemasters)
        .then(lit("show").then(arg("targets", Ty::PLAYERS).then(arg("dialog", Ty::Dialog).run(show))))
        .then(lit("clear").then(arg("targets", Ty::PLAYERS).run(clear)))
}

fn send(c: &mut Ctx, s: &Source, a: &Args, d: Option<Arc<Dialog>>, keys: [&'static str; 2]) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let tally = c.each(&who, |c| {
        c.host.dialog(d.clone());
        Ok(1)
    })?;
    Ok(tally.send_any(c, s, keys, |who, _| vec![who.to_string()]))
}

fn show(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let d = a.dialog("dialog")?.clone();
    send(c, s, a, Some(d), ["commands.dialog.show.single", "commands.dialog.show.multiple"])
}

fn clear(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    send(c, s, a, None, ["commands.dialog.clear.single", "commands.dialog.clear.multiple"])
}
