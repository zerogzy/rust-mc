//! 厨房：灶台、冰柜、微波炉、回收箱、烤面包机、平底锅、烤架、砧板，还有盘子和储物罐。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{BlockCtx, BlockEntity, BlockId, DVec3, Hit, IVec3, InteractionResult, Slot, Stack, rules};

use crate::home::*;
use crate::shape::slots;
use crate::table::{self, Ids, bake, recipes};

type Did = InteractionResult;

/// 烤架前九格是木炭，后四格是烤的东西。
pub const COALS: usize = 9;

/// 平底锅、烤架能做的：平底锅自己的配方，再加上营火的。
pub fn pan_recipe(id: BlockId, pan: bool) -> Option<(Stack, u16)> {
    pan.then(|| bake(&recipes().fry, id)).flatten().or_else(|| rules().campfire(id).map(|(o, t)| (Stack::new(o, 1), t)))
}

/// 烤架上第 i 个位置的中心。
pub fn spot(p: IVec3, i: usize) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.3 + 0.4 * (i % 2) as f64, 1.0, 0.3 + 0.4 * (i / 2) as f64)
}

fn fits(out: Slot, s: Stack) -> bool {
    out.is_none_or(|o| o.same(&s) && o.count + s.count <= o.max())
}

fn one(s: Stack) -> Slot {
    Some(Stack { count: 1, ..s })
}

fn home_of(be: &mut BlockEntity) -> &mut Home {
    be.extra.get_mut().expect("家具都带着自己的数据")
}

/// 第 i 格用掉一个；剩下的空桶之类留在格子里，放不下就掉出来。
pub fn use_one(e: &mut Edits, p: IVec3, i: usize) {
    let slot = e.slot(p, i);
    let Some(s) = slot.clone() else { return };
    let back = rules().remainder(s.id);
    *slot = s.with(s.count - 1);
    if slot.is_none() {
        *slot = back;
    } else if let Some(b) = back {
        e.pop(p + vec(UP), b);
    }
    e.analog_changed(p);
}

fn push_out(e: &mut Edits, p: IVec3, i: usize, s: Stack) {
    let slot = e.slot(p, i);
    *slot = Some(slot.clone().map_or(s.clone(), |o| Stack { count: o.count + s.count, ..o }));
    e.analog_changed(p);
}

/// 冰柜、微波炉。
pub fn tick_processor(e: &mut Edits, p: IVec3, k: K) {
    let list = if k == K::Freezer { &recipes().freeze } else { &recipes().microwave };
    let (input, output) = (e.slot(p, 0).clone(), e.slot(p, 1).clone());
    let recipe = input.and_then(|s| bake(list, s.id));
    let h = e.home(p);
    let Some((out, need)) = recipe.filter(|r| h.powered && h.enabled && fits(output, r.0.clone())) else {
        (h.time, h.working) = (0, false);
        return;
    };
    (h.working, h.need) = (true, need);
    h.time += 1;
    if h.time >= need {
        h.time = 0;
        use_one(e, p, 0);
        push_out(e, p, 1, out);
    }
}

/// 回收箱：每半秒吃掉一个。
pub fn tick_recycle(e: &mut Edits, p: IVec3) {
    let slot = e.entity(p).items[..slots(K::Recycle)].iter().position(|s| s.is_some());
    let h = e.home(p);
    let Some(i) = slot.filter(|_| h.powered && h.enabled) else {
        (h.time, h.working) = (0, false);
        return;
    };
    (h.working, h.need) = (true, 10);
    h.time += 1;
    if h.time >= 10 {
        h.time = 0;
        let slot = e.slot(p, i);
        *slot = slot.clone().and_then(|s| s.with(s.count - 1));
        e.analog_changed(p);
    }
}

/// 灶台：上面的锅，里面三格烤箱。
pub fn tick_stove(e: &mut Edits, p: IVec3, id: BlockId) {
    let lit = on(id, "powered") && e.home(p).enabled;
    if on(id, "lit") != lit {
        e.set(p, withb(id, "lit", lit));
    }
    let pan = p + vec(UP);
    let need = if lit { pan_need(e, pan) } else { None };
    let h = e.home(p);
    h.working = need.is_some();
    h.time = if need.is_some() { h.time + 1 } else { 0 };
    if need.is_some_and(|n| h.time >= n) {
        (h.time, h.working) = (0, false);
        pan_done(e, pan);
    }
    for i in 0..3 {
        let recipe = e.slot(p, i).clone().and_then(|s| bake(&recipes().oven, s.id));
        let output = e.slot(p, i + 3).clone();
        let c = &mut e.home(p).cook[i];
        c.total = recipe.clone().map_or(0, |r| r.1);
        let Some((out, need)) = recipe.filter(|r| lit && fits(output, r.0.clone())) else {
            c.time = 0;
            continue;
        };
        c.time += 1;
        if c.time >= need {
            c.time = 0;
            use_one(e, p, i);
            push_out(e, p, i + 3, out);
        }
    }
}

/// 锅里的东西一面要煎多久；空的、等着翻面的返回 None。
fn pan_need(e: &mut Edits, p: IVec3) -> Option<u16> {
    if kind(e.get(p)) != K::Pan || e.peek(p).is_some_and(|h| h.turn) {
        return None;
    }
    let s = e.slot(p, 0).as_ref()?;
    pan_recipe(s.id, true).map(|r| (r.1 / 2).max(1))
}

fn pan_done(e: &mut Edits, p: IVec3) {
    let h = e.home(p);
    if !h.flipped {
        h.turn = true;
        return;
    }
    let Some(s) = e.slot(p, 0).clone() else { return };
    let Some((out, _)) = pan_recipe(s.id, true) else { return };
    *e.slot(p, 0) = Some(out);
    if let Some(b) = rules().remainder(s.id) {
        e.pop(p, b);
    }
}

pub fn use_pan(c: &mut BlockCtx, p: IVec3, hit: Hit, yaw: f32) -> Did {
    if hit.face == DOWN {
        return Did::Success;
    }
    let at = p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5);
    let now = c.game_time();
    let hand = held(c);
    let spatula = hand.clone().is_some_and(|s| is_own(&s, "spatula"));
    let e = c.edits();
    let pitch = e.soft();
    let food = e.slot(p, 0).clone();
    let home = e.home(p);
    let mut put = false;
    if spatula && home.turn && !home.flipped {
        (home.flipped, home.turn) = (true, false);
        home.flips[0] = now;
    } else if let Some(s) = food {
        (home.flipped, home.turn) = (false, false);
        *e.slot(p, 0) = None;
        e.toss(at, 0.2, s);
    } else if let Some(s) = hand.filter(|_| !spatula) {
        (home.flipped, home.turn, home.rot) = (false, false, turn(yaw));
        *e.slot(p, 0) = one(s);
        put = true;
        e.play(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), "block.frying_pan.place_ingredient", 1.0, 0.85);
    }
    if spatula {
        e.play(at, "item.spatula.scoop", 1.0, pitch);
    }
    if put {
        spend(c);
    }
    Did::Success
}

pub fn use_grill(c: &mut BlockCtx, p: IVec3, hit: Hit, yaw: f32) -> Did {
    if hit.face != UP {
        return Did::Success;
    }
    let q = (hit.point.x - p.x as f64 > 0.5) as usize + (hit.point.z - p.z as f64 > 0.5) as usize * 2;
    let at = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    let now = c.game_time();
    let hand = held(c);
    let e = c.edits();
    let pitch = e.soft();
    let coal = e.entity(p).items[..COALS].iter().position(|s| s.is_none());
    let food = e.slot(p, COALS + q).clone();
    let mut put = false;
    match (hand, coal) {
        (Some(s), _) if is_own(&s, "spatula") => {
            let h = e.home(p);
            let k = &mut h.cook[q];
            if food.is_some() && k.time == k.total {
                if k.flipped {
                    grill_take(e, p, q);
                } else {
                    (k.flipped, k.time) = (true, 0);
                    h.flips[q] = now;
                }
            }
            e.play(at, "item.spatula.scoop", 1.0, pitch);
        }
        (Some(s), Some(i)) if s.name() == "charcoal" => {
            *e.slot(p, i) = one(s);
            put = true;
            e.lv.sound(p, "block.ancient_debris.hit", 1.0, 1.5);
        }
        (Some(s), _) => {
            if food.is_none()
                && let Some((_, time)) = pan_recipe(s.id, false)
            {
                *e.slot(p, COALS + q) = one(s);
                e.home(p).cook[q] = Cook { time: 0, total: time / 2, flipped: false, rot: turn(yaw) };
                put = true;
                e.play(spot(p, q), "block.frying_pan.place_ingredient", 1.0, 0.85);
            }
        }
        (None, _) => grill_take(e, p, q),
    }
    if put {
        spend(c);
    }
    Did::Success
}

fn grill_take(e: &mut Edits, p: IVec3, q: usize) {
    if let Some(s) = e.slot(p, COALS + q).take() {
        e.home(p).cook[q] = Cook::default();
        e.toss(spot(p, q) + DVec3::Y * 0.1, 0.2, s);
    }
}

/// 烤架：有没烤好的就烧炭；烤好一面停下等着翻。
pub fn tick_grill(e: &mut Edits, p: IVec3) {
    e.home(p);
    let be = e.entity(p);
    let mut items = std::mem::take(&mut be.items);
    let h = home_of(be);
    let raw = |h: &Home, items: &[Slot], i: usize| items[COALS + i].is_some() && h.cook[i].time < h.cook[i].total;
    h.working = (0..4).any(|i| raw(h, &items, i));
    if h.working {
        if h.energy == 0
            && let Some(c) = items[..COALS].iter_mut().rev().find_map(|s| s.take())
        {
            h.energy = rules().fuel(c.id).max(1) as u32;
        }
        h.working = h.energy > 0;
    }
    if h.working {
        h.energy -= 1;
        for i in 0..4 {
            if !raw(h, &items, i) {
                continue;
            }
            let c = &mut h.cook[i];
            c.time += 1;
            if c.time == c.total
                && c.flipped
                && let Some((out, _)) = items[COALS + i].clone().and_then(|s| pan_recipe(s.id, false))
            {
                items[COALS + i] = Some(out);
            }
        }
    }
    be.items = items;
}

pub fn use_toaster(c: &mut BlockCtx, p: IVec3, id: BlockId, hit: Hit, shift: bool) -> Did {
    let hand = held(c);
    let e = c.edits();
    let items = [e.slot(p, 0).clone(), e.slot(p, 1).clone()];
    let (heating, powered) = (on(id, "powered"), e.home(p).powered);
    let at = p.as_dvec3() + CENTER;
    if shift || hit.face == ccw(facing_of(id)) {
        if heating || powered && items.iter().any(|s| s.is_some()) {
            heat(e, p, !heating);
        }
    } else if heating {
    } else if let (Some(s), Some(i)) = (hand, items.iter().position(|s| s.is_none())) {
        if bake(&recipes().toast, s.id).is_some() {
            *e.slot(p, i) = one(s);
            let pitch = e.soft();
            e.play(at, "block.toaster.insert", 0.5, pitch);
            spend(c);
        }
    } else if let Some((i, s)) = items.iter().enumerate().find_map(|(i, s)| Some((i, s.clone()?))) {
        *e.slot(p, i) = None;
        e.toss(at, 0.2, s);
    }
    Did::Success
}

/// 按下、弹起烤面包机的拉杆。
fn heat(e: &mut Edits, p: IVec3, to: bool) {
    let id = e.get(p);
    e.home(p).time = 0;
    e.set(p, withb(id, "powered", to));
    let pitch = e.soft();
    e.play(p.as_dvec3() + CENTER, if to { "block.toaster.down" } else { "block.toaster.pop" }, 1.0, pitch);
}

pub fn tick_toaster(e: &mut Edits, p: IVec3, id: BlockId) {
    if !on(id, "powered") {
        return;
    }
    let items = [e.slot(p, 0).clone(), e.slot(p, 1).clone()];
    let toast = |s: &Stack| bake(&recipes().toast, s.id);
    let need = items.iter().flatten().filter_map(toast).map(|r| r.1).max();
    let h = e.home(p);
    let Some(need) = need.filter(|_| h.powered) else { return heat(e, p, false) };
    h.time += 1;
    if h.time >= need {
        for (i, s) in items.iter().enumerate() {
            if let Some((out, _)) = s.as_ref().and_then(toast) {
                *e.slot(p, i) = None;
                e.toss(p.as_dvec3() + CENTER, 0.35, out);
            }
        }
        heat(e, p, false);
    }
}

pub fn use_board(c: &mut BlockCtx, p: IVec3) -> Did {
    let at = p.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5);
    let hand = held(c);
    let e = c.edits();
    let items: Vec<Slot> = e.entity(p).items[..slots(K::Board)].to_vec();
    let head = items.iter().rposition(|s| s.is_some());
    match hand {
        Some(k) if is_own(&k, "knife") => {
            if head == Some(0)
                && let Some(s) = items[0].clone()
                && let Some(out) = table::slice(s.id)
            {
                e.play(p.as_dvec3() + CENTER, "item.knife.chop", 1.0, 1.0);
                e.lv.events.push(Event::Bits { id: s.id, pos: at + DVec3::Y * 0.05, count: 8 });
                *e.slot(p, 0) = None;
                e.toss(at, 0.15, out);
                c.hurt_held(1);
            }
        }
        Some(s) => {
            let place = head.map_or(0, |i| i + 1);
            let mut stack: Vec<BlockId> = items.iter().flatten().map(|s| s.id).collect();
            stack.push(s.id);
            let starts = |k: &[Ids]| k.len() >= stack.len() && stack.iter().zip(k).all(|(s, k)| k.contains(s));
            let next = place < items.len() && recipes().combine.iter().any(|(k, _)| starts(k));
            if !next && !(place == 0 && table::slice(s.id).is_some()) {
                return Did::Pass;
            }
            *e.slot(p, place) = one(s);
            e.play(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), "block.cutting_board.place_ingredient", 1.0, 1.0);
            // 一整份都叠好了：变成成品
            if let Some((_, out)) = recipes().combine.iter().find(|(k, _)| k.len() == stack.len() && starts(k)) {
                e.entity(p).items.fill(None);
                e.lv.events.push(Event::Bits { id: out.id, pos: at + DVec3::Y * 0.05, count: 8 });
                e.lv.puff("composter", at, DVec3::new(0.3, 0.0, 0.3), 8);
                e.lv.sound(p, "entity.experience_orb.pickup", 1.0, 1.0);
                e.toss(at, 0.15, out.clone());
                for b in stack.iter().filter_map(|&s| rules().remainder(s)) {
                    e.toss(at, 0.15, b);
                }
            }
            spend(c);
        }
        None => {
            let Some((i, s)) = head.and_then(|i| Some((i, items[i].clone()?))) else { return Did::Pass };
            *e.slot(p, i) = None;
            e.toss(at, 0.15, s);
        }
    }
    Did::Success
}

/// 盘子：坐着就吃，不然放上去、拿下来。
pub fn use_dish(c: &mut BlockCtx, p: IVec3, yaw: f32) -> Did {
    let have = c.edits().slot(p, 0).clone();
    if let Some(food) = &have
        && c.seated()
        && c.eat(food.clone())
    {
        if !c.creative() {
            *c.edits().slot(p, 0) = food.with(food.count - 1);
        }
        return Did::Success;
    }
    match (have, held(c)) {
        (None, Some(s)) => {
            let e = c.edits();
            *e.slot(p, 0) = one(s);
            e.home(p).rot = turn(yaw);
            spend(c);
            Did::Success
        }
        (Some(s), _) => {
            let e = c.edits();
            *e.slot(p, 0) = None;
            e.toss(p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5), 0.2, s);
            Did::Success
        }
        _ => Did::Pass,
    }
}

/// 储物罐：一个一个往里放同一样东西。
pub fn use_jar(c: &mut BlockCtx, p: IVec3) -> Did {
    let Some(s) = held(c) else { return Did::Pass };
    let e = c.edits();
    if e.slot(p, 0).clone().is_some_and(|f| !f.same(&s)) {
        return Did::Success;
    }
    let Some(i) = e.entity(p).items.iter().position(|x| x.is_none()) else { return Did::Success };
    *e.slot(p, i) = one(s);
    e.play(p.as_dvec3() + CENTER, "block.storage_jar.insert_item", 1.0, 0.9 + 0.3 * (i + 1) as f32 / 18.0);
    e.analog_changed(p);
    spend(c);
    Did::Success
}
