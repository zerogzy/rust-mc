//! `ride`，照抄原版 26.3 `RideCommand`。谁骑着谁在 `commands/riding.rs`。
//! 参考 Horizon 833aa39ae 的 `crates/horizon-client/src/game/administration/commands/` 下的 `world_cmds/ride.rs` 和 `execute.rs`。
//! 改动：按原版顺序检查骑乘关系和维度，用 `Ctx::beside` 在乘客所在世界尝试上车。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity;
use crate::commands::{err, err_with};
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

pub fn node() -> Node {
    lit("ride").then(arg("target", Ty::ENTITY).then(lit("mount").then(arg("vehicle", Ty::ENTITY).run(mount))).then(lit("dismount").run(dismount)))
}

fn mount(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.entity(s, a.target("target")?)?;
    let on = c.entity(s, a.target("vehicle")?)?;
    let (name, vehicle) = c.beside(who, |c| {
        let name = c.name(who);
        if let Some(now) = c.cmds.vehicle(c.host, who) {
            return Err(err_with("commands.ride.already_riding", vec![name, c.name(now)]));
        }
        if on.is_player() {
            return Err(err("commands.ride.mount.failure.cant_ride_players", &[]));
        }
        if c.cmds.carries(c.host, who, on) {
            return Err(err("commands.ride.mount.failure.loop", &[]));
        }
        if entity::resident(c.cmds, c.host, on) != c.host.level().dimension {
            return Err(err("commands.ride.mount.failure.wrong_dimension", &[]));
        }
        let vehicle = c.name(on);
        if !c.cmds.mount(c.host, who, on) {
            return Err(err_with("commands.ride.mount.failure.generic", vec![name, vehicle]));
        }
        Ok((name, vehicle))
    })?;
    c.success_with(s, "commands.ride.mount.success", vec![name, vehicle]);
    Ok(1)
}

fn dismount(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.entity(s, a.target("target")?)?;
    let (name, vehicle) = c.beside(who, |c| {
        let name = c.name(who);
        let Some(was) = c.cmds.dismount(c.host, who, true) else { return Err(err_with("commands.ride.not_riding", vec![name])) };
        Ok((name, c.name(was)))
    })?;
    c.success_with(s, "commands.ride.dismount.success", vec![name, vehicle]);
    Ok(1)
}
