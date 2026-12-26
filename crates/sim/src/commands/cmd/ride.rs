//! `ride`，照抄原版 26.3 `RideCommand`。谁骑着谁在 `commands/riding.rs`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

pub fn node() -> Node {
    lit("ride").then(arg("target", Ty::ENTITY).then(lit("mount").then(arg("vehicle", Ty::ENTITY).run(mount))).then(lit("dismount").run(dismount)))
}

fn mount(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.entity(s, a.target("target")?)?;
    let on = c.entity(s, a.target("vehicle")?)?;
    let name = c.name(who);
    if let Some(now) = c.cmds.vehicle(c.host, who) {
        return Err(err("commands.ride.already_riding", &[&name, &c.name(now)]));
    }
    if on == EntityId::Player {
        return Err(err("commands.ride.mount.failure.cant_ride_players", &[]));
    }
    if c.cmds.carries(c.host, who, on) {
        return Err(err("commands.ride.mount.failure.loop", &[]));
    }
    let vehicle = c.name(on);
    if !c.cmds.mount(c.host, who, on) {
        return Err(err("commands.ride.mount.failure.generic", &[&name, &vehicle]));
    }
    c.success(s, "commands.ride.mount.success", &[&name, &vehicle]);
    Ok(1)
}

fn dismount(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.entity(s, a.target("target")?)?;
    let name = c.name(who);
    let Some(was) = c.cmds.dismount(c.host, who, true) else { return Err(err("commands.ride.not_riding", &[&name])) };
    let vehicle = c.name(was);
    c.success(s, "commands.ride.dismount.success", &[&name, &vehicle]);
    Ok(1)
}
