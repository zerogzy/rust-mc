//! 移植 Horizon 833aa39ae，crates/horizon-gameplay/src/commands/forceload.rs 和
//! crates/horizon-client/src/game/administration/commands/command_host/forceload.rs。
//! 用命令源的维度名反馈，强制票仍按执行世界保存。
//! `forceload`：强制加载的区块，照抄原版 26.3 `ForceLoadCommand`（openspec 变更 commands-world）。记在 `Level::forceloads`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::{PermissionLevel, Text};

/// 一次最多几个区块。
const MOST: i64 = 256;

pub fn node() -> Node {
    let area = |f| arg("from", Ty::ColumnPos).run(f).then(arg("to", Ty::ColumnPos).run(f));
    lit("forceload")
        .level(PermissionLevel::Gamemasters)
        .then(lit("add").then(area(change)))
        .then(lit("remove").then(area(change)).then(lit("all").run(remove_all)))
        .then(lit("query").run(list).then(arg("pos", Ty::ColumnPos).run(query)))
}

/// `ChunkPos.toString`
fn text((x, z): (i32, i32)) -> String {
    format!("[{x}, {z}]")
}

fn query(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let p = a.coords("pos")?.block(s, c.host);
    let at = (p.x >> 4, p.z >> 4);
    if !c.host.level().forceloads.contains(&at) {
        return Err(err("commands.forceload.query.failure", &[&text(at), s.dimension.as_str()]));
    }
    c.success(s, "commands.forceload.query.success", &[&text(at), s.dimension.as_str()]);
    Ok(1)
}

fn list(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let mut all: Vec<(i32, i32)> = c.host.level().forceloads.iter().copied().collect();
    // `ChunkPos.pack` 从小到大：z 在高 32 位，x 在低 32 位、当无符号的比
    all.sort_by_key(|&(x, z)| (z, x as u32));
    let shown = all.iter().map(|&p| text(p)).collect::<Vec<_>>().join(", ");
    let n = all.len();
    match n {
        0 => c.complain(s, Text::translatable("commands.forceload.added.none", &[s.dimension.as_str()])),
        1 => c.success(s, "commands.forceload.list.single", &[s.dimension.as_str(), &shown]),
        _ => c.success(s, "commands.forceload.list.multiple", &[&n.to_string(), s.dimension.as_str(), &shown]),
    }
    Ok(n as i32)
}

fn remove_all(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    c.host.level_mut().forceloads.clear();
    c.success(s, "commands.forceload.removed.all", &[s.dimension.as_str()]);
    Ok(0)
}

fn change(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let from = a.coords("from")?.block(s, c.host);
    let to = a.opt_coords("to").map_or(from, |p| p.block(s, c.host));
    let (min, max) = (from.min(to), from.max(to));
    if min.x < -30_000_000 || min.z < -30_000_000 || max.x >= 30_000_000 || max.z >= 30_000_000 {
        return Err(err("argument.pos.outofworld", &[]));
    }
    let (min, max) = ((min.x >> 4, min.z >> 4), (max.x >> 4, max.z >> 4));
    let count = (max.0 - min.0 + 1) as i64 * (max.1 - min.1 + 1) as i64;
    if count > MOST {
        return Err(err("commands.forceload.toobig", &[&MOST.to_string(), &count.to_string()]));
    }
    let add = a.has("add");
    let forced = &mut c.host.level_mut().forceloads;
    let mut changed = Vec::new();
    for x in min.0..=max.0 {
        for z in min.1..=max.1 {
            if if add { forced.insert((x, z)) } else { forced.remove(&(x, z)) } {
                changed.push((x, z));
            }
        }
    }
    let [none, single, multiple] = if add {
        ["commands.forceload.added.failure", "commands.forceload.added.single", "commands.forceload.added.multiple"]
    } else {
        ["commands.forceload.removed.failure", "commands.forceload.removed.single", "commands.forceload.removed.multiple"]
    };
    match changed[..] {
        [] => return Err(err(none, &[])),
        [one] => c.success(s, single, &[&text(one), s.dimension.as_str()]),
        _ => c.success(s, multiple, &[&changed.len().to_string(), s.dimension.as_str(), &text(min), &text(max)]),
    }
    Ok(changed.len() as i32)
}
