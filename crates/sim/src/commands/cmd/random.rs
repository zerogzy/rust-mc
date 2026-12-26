//! `random`，照抄原版 26.3 `RandomCommand`、`world/RandomSequences`。
//! 同一个世界种子、同一个序列名抽出来的数和原版一样；没写序列名的用世界自己的随机数。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::err;
use crate::hooks::command::PermissionLevel;
use levelgen::RandomSource;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `RandomSequences`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sequences {
    salt: i32,
    world_seed: bool,
    sequence_id: bool,
    /// 序列名 → Xoroshiro 的 128 位状态。
    states: BTreeMap<String, [u64; 2]>,
}

impl Default for Sequences {
    fn default() -> Self {
        Self { salt: 0, world_seed: true, sequence_id: true, states: BTreeMap::new() }
    }
}

impl Sequences {
    /// 拿出一个序列来抽（战利品表用），抽完用 [`Self::put`] 放回去。
    pub(in crate::commands) fn take(&self, id: &str, world: u64) -> RandomSource {
        let state = self.states.get(id).copied().unwrap_or_else(|| start(id, world, self.salt, self.world_seed, self.sequence_id));
        RandomSource::from_state(state)
    }

    pub(in crate::commands) fn put(&mut self, id: &str, r: &RandomSource) {
        self.states.insert(id.to_string(), r.state().unwrap_or_default());
    }
}

/// splitmix64：数值提供器抽数用（`numbers.rs`）。
pub(in crate::commands) fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let z = (*state ^ (*state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `RandomSequences.createSequence`
fn start(id: &str, world: u64, salt: i32, world_seed: bool, sequence_id: bool) -> [u64; 2] {
    let seed = if world_seed { world as i64 } else { 0 } ^ salt as i64;
    RandomSource::sequence(seed, sequence_id.then_some(id)).state().unwrap_or_default()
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
            let first = start(id, world, q.salt, q.world_seed, q.sequence_id);
            let state = q.states.entry(id.to_string()).or_insert(first);
            let mut r = RandomSource::from_state(*state);
            let n = r.next_int_bounded(span as i32 + 1);
            *state = r.state().unwrap_or_default();
            n
        }
    };
    let v = min + n;
    if a.has("roll") {
        // 全服的消息，不算反馈
        let who = s.name(c.cmds, c.host);
        let text = c.host.translate("commands.random.roll", &[who, v.to_string(), min.to_string(), max.to_string()]);
        c.host.broadcast(text, None);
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
        q.states.insert(id.to_string(), start(id, world, salt, world_seed, sequence_id));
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
