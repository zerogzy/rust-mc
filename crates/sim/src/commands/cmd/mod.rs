//! 各条命令，照原版 26.3 `server/commands`。反馈和报错的语言键、返回值都照原版。

mod advancement;
mod chat;
mod compute;
pub(super) mod data;
mod datapack;
pub(super) mod debug;
mod enchant;
pub(super) mod execute;
mod function;
mod item;
mod loot;
pub(super) mod on;
mod output;
mod player;
mod profile;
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
pub(super) use player::hand_over;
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
        ("attribute", Gamemasters),
        ("ban", Admins),
        ("ban-ip", Admins),
        ("banlist", Admins),
        ("bossbar", Gamemasters),
        ("clone", Gamemasters),
        ("damage", Gamemasters),
        ("deop", Admins),
        ("dialog", Gamemasters),
        ("experience", Gamemasters),
        ("forceload", Gamemasters),
        ("kick", Admins),
        ("op", Admins),
        ("pardon", Admins),
        ("pardon-ip", Admins),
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
        ("transfer", Admins),
        ("unpublish", Owners),
        ("waypoint", Gamemasters),
        ("whitelist", Admins),
        ("worldborder", Gamemasters),
        ("xp", Gamemasters),
    ]
};

/// 整棵树第一层的节点。
pub(super) fn commands(dedicated: bool) -> Vec<Node> {
    let mut all = vec![
        execute::node(),
        data::node(),
        scoreboard::node(),
        tag::node(),
        time::node(),
        random::node(),
        profile::node(),
        datapack::node(),
        compute::node(),
    ];
    all.extend(function::nodes());
    all.extend(world::nodes());
    all.extend(structure::nodes());
    all.push(terrain::fillbiome_node());
    all.extend([item::node(), loot::node(), enchant::node(), recipe::node(), advancement::node()]);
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
    all.extend(chat::nodes(dedicated));
    all.extend(debug::nodes(dedicated));
    all.extend(team::nodes());
    all.extend(UNDONE.iter().map(|&(name, level)| undone(lit(name).level(level), format!("命令 {name}")).then(arg("args", Ty::Rest).run(never))));
    all.sort_by_key(|n| ORDER.iter().position(|o| *o == n.name).unwrap_or(ORDER.len()));
    all
}

/// 原版注册的次序（`Commands` 的构造函数），`/help` 按它列。只在专用服务器注册的在最后。
const ORDER: &[&str] = &[
    "advancement", "attribute", "execute", "bossbar", "clear", "clone", "compute", "damage", "data", "datapack", "debug", "defaultgamemode", "dialog",
    "difficulty", "effect", "me", "enchant", "experience", "xp", "fill", "fillbiome", "forceload", "function", "gamemode", "gamerule", "give", "help", "item",
    "kick", "kill", "list", "locate", "loot", "msg", "tell", "w", "swing", "particle", "place", "playsound", "posteffect", "random", "reload", "recipe",
    "fetchprofile", "return", "ride", "rotate", "say", "schedule", "scoreboard", "seed", "version", "setblock", "spawnpoint", "setworldspawn", "spectate",
    "spreadplayers", "stopsound", "stopwatch", "summon", "tag", "team", "teammsg", "tm", "teleport", "tp", "tellraw", "tick", "time", "title", "trigger",
    "waypoint", "weather", "worldborder", "jfr", "ban-ip", "banlist", "ban", "deop", "op", "pardon", "pardon-ip", "perf", "save-all", "save-off", "save-on",
    "setidletimeout", "stop", "transfer", "whitelist", "publish", "unpublish",
];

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
