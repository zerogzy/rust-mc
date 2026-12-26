//! 各条命令，照原版 26.3 `server/commands`。反馈和报错的语言键、返回值都照原版。

pub(super) mod data;
mod enchant;
pub(super) mod execute;
mod function;
mod item;
mod loot;
pub(super) mod on;
mod output;
mod player;
pub(super) mod random;
mod recipe;
mod rules;
mod scoreboard;
mod structure;
mod tag;
mod team;
mod terrain;
mod time;
mod world;

pub(super) use loot::{spilled, unpack as unpack_loot};
pub use terrain::poi_tags;

use super::args::Ty;
use super::exec::Ctx;
use super::tree::{Node, arg, lit};
use super::{coords::Coords, err, source::Source};
use crate::hooks::command::{CommandError, PermissionLevel};
use glam::IVec3;

type Res<T> = Result<T, CommandError>;

/// 原版有、引擎还没有的命令：(名字, 权限等级)。只认名字，后面不检查。
pub(super) const UNDONE: &[(&str, PermissionLevel)] = {
    use PermissionLevel::*;
    &[
        ("advancement", Gamemasters),
        ("attribute", Gamemasters),
        ("ban", Admins),
        ("ban-ip", Admins),
        ("banlist", Admins),
        ("bossbar", Gamemasters),
        ("clone", Gamemasters),
        ("compute", Gamemasters),
        ("damage", Gamemasters),
        ("datapack", Gamemasters),
        ("debug", Admins),
        ("deop", Admins),
        ("dialog", Gamemasters),
        ("experience", Gamemasters),
        ("fetchprofile", Gamemasters),
        ("forceload", Gamemasters),
        ("help", All),
        ("jfr", Owners),
        ("kick", Admins),
        ("list", All),
        ("me", All),
        ("msg", All),
        ("op", Admins),
        ("pardon", Admins),
        ("pardon-ip", Admins),
        ("perf", Owners),
        ("posteffect", Gamemasters),
        ("publish", Owners),
        ("ride", Gamemasters),
        ("rotate", Gamemasters),
        ("save-all", Owners),
        ("save-off", Owners),
        ("save-on", Owners),
        ("setidletimeout", Admins),
        ("spectate", Gamemasters),
        ("spreadplayers", Gamemasters),
        ("stop", Owners),
        ("stopsound", Gamemasters),
        ("stopwatch", Gamemasters),
        ("swing", Gamemasters),
        ("tell", All),
        ("transfer", Admins),
        ("unpublish", Owners),
        ("version", Gamemasters),
        ("w", All),
        ("waypoint", Gamemasters),
        ("whitelist", Admins),
        ("worldborder", Gamemasters),
        ("xp", Gamemasters),
    ]
};

/// 整棵树第一层的节点。
pub(super) fn commands() -> Vec<Node> {
    let mut all = vec![
        execute::node(),
        data::node(),
        scoreboard::node(),
        tag::node(),
        time::node(),
        random::node(),
    ];
    all.extend(function::nodes());
    all.extend(world::nodes());
    all.extend(structure::nodes());
    all.push(terrain::fillbiome_node());
    all.extend([item::node(), loot::node(), enchant::node(), recipe::node()]);
    all.extend(player::nodes());
    all.extend(output::nodes());
    for n in &mut all {
        // 模式照原版：random 的读数谁都能用
        if n.name != "random" {
            n.level = PermissionLevel::Gamemasters;
        }
    }
    // 这几条的权限各不一样，自己写好了
    all.extend(rules::nodes());
    all.extend(team::nodes());
    all.extend(UNDONE.iter().map(|&(name, level)| undone(lit(name).level(level), format!("命令 {name}")).then(arg("args", Ty::Rest).run(never))));
    all
}

/// 引擎还没有的部分：能解析，执行到就报错。
fn undone(n: Node, what: impl Into<String>) -> Node {
    n.missing(what).run(never)
}

/// 缺的部分执行不到这里（`Ctx::execute` 先看 `Stage::missing`）。
fn never(_: &mut Ctx, _: &Source, _: &super::tree::Args) -> Res<i32> {
    Err(err("command.failed", &[]))
}

/// `BlockPosArgument.getLoadedBlockPos`
fn loaded_pos(c: &Ctx, s: &Source, p: &Coords) -> Res<IVec3> {
    let p = p.block(s, c.host);
    if !c.host.view().loaded(p.x >> 4, p.z >> 4) {
        return Err(err("argument.pos.unloaded", &[]));
    }
    if !c.host.view().height().contains(p.y) {
        return Err(err("argument.pos.outofworld", &[]));
    }
    Ok(p)
}

/// `Level.isInSpawnableBounds`：按所在的方块算，水平 -30000000 到 29999999。
fn spawnable(p: glam::DVec3) -> bool {
    let p = p.floor();
    (-3e7..3e7).contains(&p.x) && (-3e7..3e7).contains(&p.z) && (-2e7..2e7).contains(&p.y)
}
