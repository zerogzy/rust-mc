//! `random`，照抄原版 26.3 `RandomCommand`、`world/RandomSequences`。
//! 改动：随机数用引擎自己的算法，序列的数和原版不同；同一个种子、同一个序列名每次得到的一样。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::err;
use crate::hooks::command::PermissionLevel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `RandomSequences`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sequences {
    salt: i32,
    world_seed: bool,
    sequence_id: bool,
    states: BTreeMap<String, u64>,
}

impl Default for Sequences {
    fn default() -> Self {
        Self { salt: 0, world_seed: true, sequence_id: true, states: BTreeMap::new() }
    }
}

/// splitmix64
pub(in crate::commands) fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let z = (*state ^ (*state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn seed(id: &str, world: u64, salt: i32, world_seed: bool, sequence_id: bool) -> u64 {
    // FNV-1a
    let name = id.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3));
    let mut s = (if world_seed { world } else { 0 }) ^ salt as u32 as u64 ^ if sequence_id { name } else { 0 };
    next(&mut s)
}

pub fn node() -> Node {
    let draw = |k: &'static str| lit(k).then(arg("range", Ty::IntRange).run(sample).then(arg("sequence", Ty::Id).level(PermissionLevel::Gamemasters).run(sample)));
    let seeds = || {
        let id = arg("includeSequenceId", Ty::Bool).run(reset);
        arg("seed", Ty::INT).run(reset).then(arg("includeWorldSeed", Ty::Bool).run(reset).then(id))
    };
    lit("random").then(draw("value")).then(draw("roll")).then(
        lit("reset").level(PermissionLevel::Gamemasters).then(lit("*").run(reset).then(seeds())).then(arg("sequence", Ty::Id).run(reset).then(seeds())),
    )
}

fn sample(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let r = a.ints("range")?;
    let (min, max) = (r.min.unwrap_or(i32::MIN), r.max.unwrap_or(i32::MAX));
    let span = max as i64 - min as i64;
    if span == 0 {
        return Err(err("commands.random.error.range_too_small", &[]));
    }
    if span >= i32::MAX as i64 {
        return Err(err("commands.random.error.range_too_large", &[]));
    }
    let n = match a.opt_str("sequence") {
        None => c.host.level_mut().int(span as i32 + 1),
        Some(id) => {
            let world = c.host.level().seed;
            let q = &mut c.cmds.sequences;
            let first = seed(id, world, q.salt, q.world_seed, q.sequence_id);
            (next(q.states.entry(id.to_string()).or_insert(first)) % (span as u64 + 1)) as i32
        }
    };
    let v = min + n;
    if a.has("roll") {
        // 全服的消息，不算反馈
        let who = s.name(c.cmds, c.host);
        let text = c.host.translate("commands.random.roll", &[who, v.to_string(), min.to_string(), max.to_string()]);
        c.host.message(text, None);
    } else {
        c.success(s, "commands.random.sample.success", &[&v.to_string()]);
    }
    Ok(v)
}

fn reset(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let world = c.host.level().seed;
    let q = &mut c.cmds.sequences;
    let given = a.opt_int("seed").map(|salt| (salt, a.opt_bool("includeWorldSeed").unwrap_or(true), a.opt_bool("includeSequenceId").unwrap_or(true)));
    if let Some(id) = a.opt_str("sequence") {
        // 没写种子时用现在的默认
        let (salt, world_seed, sequence_id) = given.unwrap_or((q.salt, q.world_seed, q.sequence_id));
        q.states.insert(id.to_string(), seed(id, world, salt, world_seed, sequence_id));
        c.success(s, "commands.random.reset.success", &[id]);
        return Ok(1);
    }
    if let Some(g) = given {
        (q.salt, q.world_seed, q.sequence_id) = g;
    }
    let n = q.states.len();
    q.states.clear();
    c.success(s, "commands.random.reset.all.success", &[&n.to_string()]);
    Ok(n as i32)
}
