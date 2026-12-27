//! 什么是饲料，槽里有没有。

use crate::util::*;
use modapi::{BlockId, IVec3, reg};

pub const SEEDS: &[&str] = &["wheat_seeds", "melon_seeds", "pumpkin_seeds", "beetroot_seeds", "torchflower_seeds", "pitcher_pod"];
pub const ROOTS: &[&str] = &["carrot", "potato", "beetroot"];

/// 这东西是哪种槽里的饲料。
pub fn feed(name: &str) -> Option<&'static str> {
    match name {
        "wheat" => Some("hay"),
        n if ROOTS.contains(&n) => Some("pig"),
        n if SEEDS.contains(&n) => Some("chicken"),
        _ => None,
    }
}

pub fn is_trough(id: BlockId) -> bool {
    is(id, "farmers_dislikes:trough")
}

/// 两格朝向在同一条轴上，能连成一条。
pub fn joins(n: BlockId, id: BlockId) -> bool {
    is_trough(n) && facing(n) / 2 == facing(id) / 2
}

/// 同一条长槽的另一半在哪。
pub fn partner(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId) -> Option<IVec3> {
    let side = vec(cw(facing(id)));
    let q = match reg().get(id, "connection")? {
        "right" => p + side,
        "left" => p - side,
        _ => return None,
    };
    joins(get(q), id).then_some(q)
}

/// 槽里有没有这种饲料；有就返回吃掉一份以后哪格变成什么。
pub fn serving(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, want: &str) -> Option<(IVec3, BlockId)> {
    let id = get(p);
    if !is_trough(id) {
        return None;
    }
    let has = |id: BlockId| reg().is(id, "feed_type", want) && num(id, "level") > 0;
    let q = if has(id) { p } else { partner(get, p, id).filter(|&q| has(get(q)))? };
    let id = get(q);
    let n = num(id, "level") - 1;
    let id = set_num(id, "level", n);
    Some((q, if n == 0 { reg().with(id, "feed_type", "empty") } else { id }))
}

/// 往槽里加一层，自己满了加到连着的那格：返回哪格变成什么；不收是 None。
pub fn fill(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId, f: &str) -> Option<(IVec3, BlockId)> {
    let other = partner(get, p, id);
    let takes = |id: BlockId| reg().is(id, "feed_type", "empty") || reg().is(id, "feed_type", f);
    if !takes(id) || other.is_some_and(|q| !takes(get(q))) {
        return None;
    }
    let q = [Some(p), other].into_iter().flatten().find(|&q| num(get(q), "level") < 4)?;
    let s = get(q);
    Some((q, set_num(reg().with(s, "feed_type", f), "level", num(s, "level") + 1)))
}
