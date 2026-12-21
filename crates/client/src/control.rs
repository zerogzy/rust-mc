//! 规则（InControl）在玩家这边的事：挖、放、左右键、身上的效果。规则本身在 sim::control。

use crate::interact::EditWorld;
use crate::inventory::Inventory;
use glam::{DVec3, IVec3};
use sim::control::{Acts, Ask, List, Verdict, roll};
use sim::level::Level;
use sim::player::Player;
use world::BlockId;

/// 问一下这件事让不让做。没写规则时直接放行，什么也不算。
/// 返回 (让不让, 要做的事)。
pub fn check(list: &'static List, pos: IVec3, p: &Player, inv: &Inventory, w: &impl EditWorld, herd: &[(&'static str, usize)], block: Option<BlockId>) -> (bool, Option<&'static Acts>) {
    check_if(list, |_| true, pos, p, inv, w, herd, block)
}

#[allow(clippy::too_many_arguments)]
fn check_if(list: &'static List, keep: impl Fn(&sim::control::Rule) -> bool, pos: IVec3, p: &Player, inv: &Inventory, w: &impl EditWorld, herd: &[(&'static str, usize)], block: Option<BlockId>) -> (bool, Option<&'static Acts>) {
    if list.is_empty() {
        return (true, None);
    }
    let get = |q: IVec3| if Some(q) == block.map(|_| pos) { block.unwrap() } else { w.block(q.x, q.y, q.z) };
    let count = |m: Option<&str>| herd.iter().filter(|x| m.is_none_or(|m| x.0 == m)).map(|x| x.1).sum();
    let mut rnd = roll;
    let armor = inv.armor.map(|s| s.map(|s| s.name()));
    let mut a = Ask {
        pos,
        spot: pos,
        mob: None,
        player: Some((p.pos, inv.selected_stack().map(|s| s.name()), inv.offhand.map(|s| s.name()), armor)),
        light: w.light(pos),
        sky: pos.y >= w.roof(pos.x, pos.z),
        block: &get,
        count: &count,
        random: &mut rnd,
    };
    match list.iter().filter(|r| keep(r)).find(|r| r.matches(&mut a)) {
        Some(r) => (r.result != Verdict::Deny, Some(&r.acts)),
        None => (true, None),
    }
}

/// effects.json：每隔 timeout 刻对玩家看一次，第一条对上的做。
pub fn effects(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, mobs: &sim::mob::Mobs, note: &mut Option<String>) {
    let list = &sim::control::rules().effects;
    if list.is_empty() || !p.alive() || !list.iter().any(|r| n % r.timeout as u64 == 0) {
        return;
    }
    let mut herd = Vec::new();
    census(mobs, &mut herd);
    let pos = p.pos.floor().as_ivec3();
    if let (_, Some(a)) = check_if(list, |r| n % r.timeout as u64 == 0, pos, p, inv, w, &herd, None) {
        apply(a, pos, p, inv, w, lv, note);
    }
}

/// 各种动物有几只（只在写了规则时数）。
pub fn census(mobs: &sim::mob::Mobs, out: &mut Vec<(&'static str, usize)>) {
    out.clear();
    let r = sim::control::rules();
    if r.breaks.is_empty() && r.places.is_empty() && r.left.is_empty() && r.right.is_empty() && r.effects.is_empty() {
        return;
    }
    for m in mobs.list.iter().filter(|m| m.alive()) {
        let n = m.kind.spec().name;
        match out.iter_mut().find(|x| x.0 == n) {
            Some(x) => x.1 += 1,
            None => out.push((n, 1)),
        }
    }
}

/// 照规则做事：提示、给东西、掉东西、扣血、着火、效果、换方块。
pub fn apply(acts: &Acts, at: IVec3, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    if let Some(m) = &acts.message {
        *note = Some(m.clone());
    }
    for (n, k) in &acts.give {
        if let Some(s) = sim::item::Stack::named(n, *k) {
            let left = inv.add(s, false);
            if let Some(s) = s.with(left) {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
            }
        }
    }
    for (n, k) in &acts.drop {
        if let Some(stack) = sim::item::Stack::named(n, *k) {
            lv.events.push(sim::level::Event::Throw { pos: at.as_dvec3() + DVec3::splat(0.5), vel: DVec3::new(0.0, 0.2, 0.0), stack });
        }
    }
    if acts.damage > 0.0 {
        p.hurt(sim::vitals::Cause::Magic, acts.damage);
    }
    if acts.fire > 0 {
        p.vitals.fire = p.vitals.fire.max(acts.fire * 20);
    }
    for (n, t, amp) in &acts.potion {
        if let Some(e) = sim::vitals::Effect::parse(n) {
            p.affect(e, *t, *amp);
        }
    }
    if let Some(id) = acts.set_block {
        crate::interact::edit(w, lv, |e| e.set(at, id));
    }
}
