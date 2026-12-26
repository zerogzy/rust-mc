//! `dialog`，照抄原版 26.3 `DialogCommand`（openspec 变更 commands-display）。对话框的写法在 `commands/dialog.rs`，界面在客户端。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;

pub fn node() -> Node {
    lit("dialog")
        .level(PermissionLevel::Gamemasters)
        .then(lit("show").then(arg("targets", Ty::PLAYERS).then(arg("dialog", Ty::Dialog).run(show))))
        .then(lit("clear").then(arg("targets", Ty::PLAYERS).run(clear)))
}

fn one(c: &mut Ctx, s: &Source, keys: [&'static str; 2]) -> Res<i32> {
    let mut t = Tally::default();
    t.add(Who::Entity(EntityId::Player), 1);
    Ok(t.send_any(c, s, keys, |who, _| vec![who.to_string()]))
}

fn show(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    c.host.dialog(Some(a.dialog("dialog")?.clone()));
    one(c, s, ["commands.dialog.show.single", "commands.dialog.show.multiple"])
}

fn clear(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    c.host.dialog(None);
    one(c, s, ["commands.dialog.clear.single", "commands.dialog.clear.multiple"])
}
