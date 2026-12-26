//! `publish`、`unpublish`，照原版 26.3 `PublishCommand`、`UnpublishCommand`。
//! 改动：端口写 0 时原版把 0 当成端口报出来，这里报系统真正分到的（openspec 变更 open-to-lan D3）。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;

pub fn nodes() -> [Node; 2] {
    let port = arg("port", Ty::Int(0, 65535)).run(publish);
    [
        lit("publish").level(PermissionLevel::Owners).run(publish).then(arg("allowCommands", Ty::Bool).run(publish).then(port)),
        lit("unpublish").level(PermissionLevel::Owners).run(unpublish),
    ]
}

fn publish(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    if let Some(port) = c.host.published() {
        return Err(err("commands.publish.alreadyPublished.lan", &[&port.to_string()]));
    }
    // 参数类型已经限在 0..=65535，没写就是 0：系统分配
    let port = a.opt_int("port").unwrap_or(0) as u16;
    let Some(port) = c.host.publish(a.opt_bool("allowCommands").unwrap_or(false), port) else {
        return Err(err("commands.publish.failed", &[]));
    };
    c.success(s, "commands.publish.started.lan", &[&port.to_string()]);
    Ok(port as i32)
}

fn unpublish(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    if !c.host.unpublish() {
        return Err(err("commands.unpublish.notPublished", &[]));
    }
    c.success(s, "commands.unpublish.success", &[]);
    Ok(1)
}
