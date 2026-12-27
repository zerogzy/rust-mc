//! `fetchprofile`，照抄原版 26.3 `FetchProfileCommand`（openspec 变更 commands-chat，design.md D7）。
//! 改动：不联网，按名字、按编号总是查不到；反馈里的四个方括号没有点击动作。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entities::uuid_text;
use crate::commands::entity::EntityId;
use crate::commands::err_with;
use crate::hooks::command::{ChatFormatting, Text};
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

pub fn node() -> Node {
    lit("fetchprofile")
        .then(lit("name").then(arg("name", Ty::Rest).run(by_name)))
        .then(lit("id").then(arg("id", Ty::Uuid).run(by_id)))
        .then(lit("entity").then(arg("entity", Ty::ENTITY).run(by_entity)))
}

fn by_name(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    unknown(c, s, "commands.fetchprofile.name.failure", a.str("name")?)
}

fn by_id(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    unknown(c, s, "commands.fetchprofile.id.failure", a.str("id")?)
}

/// 命令先成功，后台查完再给失败的那一行。
fn unknown(c: &mut Ctx, s: &Source, key: &'static str, what: &str) -> Res<i32> {
    c.tell_sender(s, Text::translatable(key, &[what]).color(ChatFormatting::Red));
    Ok(1)
}

fn by_entity(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let e = c.entity(s, a.target("entity")?)?;
    let name = c.name(e);
    let who = match e {
        EntityId::Player(n) => c.cmds.person(n),
        _ => None,
    };
    let Some(who) = who else { return Err(err_with("commands.fetchprofile.no_profile", vec![name])) };
    let head = format!("[{} {}]", who.name, uuid_text(who.uuid));
    let parts = ["copy_component", "give_item", "summon_mannequin", "copy_text"]
        .map(|k| Text::with(format!("commands.fetchprofile.{k}"), if k == "copy_text" { texts![&head] } else { Vec::new() }).bracketed());
    c.success_with(s, "commands.fetchprofile.entity.success", vec![name, Text::separated(parts, &" ".into())]);
    Ok(1)
}
