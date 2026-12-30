//! 摆酒的架子：酒架（1 瓶）、斜酒架（3）、圆酒架（6）、酒窖柜（9）、酒柜（2）、杯架（4 个空杯）。

use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{BlockCtx, BlockId, BlockView, DVec3, IVec3, InteractionResult, item_tag, reg};

use crate::blocks::{K, kind};
use crate::bottles::{MOLOTOV, POTION, is_bottle, is_drink};
use crate::hand::*;
use crate::table::{NS, own};

/// AbstractStorageBlock.getClickedSlot；None = 不算点在格子上。
fn slot(id: BlockId, rel: DVec3, clicked: usize) -> Option<usize> {
    let f = facing_of(id);
    // getLocalX / getLocalZ：转到朝南看的坐标里
    let (x, z) = match f {
        N => (1.0 - rel.x, rel.z),
        S => (rel.x, 1.0 - rel.z),
        E => (1.0 - rel.z, 1.0 - rel.x),
        W => (rel.z, rel.x),
        _ => (0.5, 0.5),
    };
    Some(match kind(id) {
        K::Tilted => (x * 3.0).clamp(0.0, 2.0) as usize,
        K::Circular => {
            let a = ((z - 0.5).atan2(x - 0.5).to_degrees() + 360.0) % 360.0;
            match a {
                a if a > 300.0 => 5,
                a if a > 240.0 => 0,
                a if a > 180.0 => 1,
                a if a > 120.0 => 2,
                a if a > 60.0 => 3,
                _ => 4,
            }
        }
        // 酒窖柜只认正面，九宫格
        K::Cellar if clicked != f => return None,
        K::Cellar => (x * 3.0) as usize % 3 + (2 - (rel.y * 3.0) as usize % 3) * 3,
        _ => 0,
    })
}

/// AbstractStorageBlock.handleUse。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId, point: DVec3, clicked: usize) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    if offhand(c) {
        return Pass;
    }
    let Some(slot) = slot(id, point - p.as_dvec3(), clicked) else { return Pass };
    let have = c.edits().entity(p).items[slot].clone();
    let Some(s) = held(c) else {
        if have.is_none() {
            return Pass;
        }
        c.edits().entity(p).items[slot] = None;
        c.set_held(have);
        c.edits().lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
        return Success;
    };
    if !is_bottle(&s) {
        say(c, "message.kaleidoscope_tavern.rack.not_drink");
        return Success;
    }
    let list = match kind(id) {
        K::Holder => "holder_blocklist",
        K::Tilted => "tilted_rack_blocklist",
        K::Circular => "circular_rack_blocklist",
        _ => "cellar_cabinet_blocklist",
    };
    if item_tag(&s, &format!("{NS}{list}")) {
        say(c, "message.kaleidoscope_tavern.rack.irregular");
        return Success;
    }
    if have.is_some() {
        return Pass;
    }
    c.edits().entity(p).items[slot] = s.with(1);
    c.set_held(s.with(s.count - 1));
    c.edits().lv.sound(p, "block.stone.place", 1.0, 1.0);
    Success
}

/// AbstractStorageBlock.neighborChanged：通上电那一下随机弹出一瓶。
pub fn signal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let v = c.has_neighbor_signal(p);
    if v == on(id, "powered") {
        return;
    }
    if v {
        pop(c.edits(), p, id);
    }
    let now = c.get(p);
    c.set(p, withb(now, "powered", v));
}

fn pop(e: &mut Edits, p: IVec3, id: BlockId) {
    let items = e.entity(p).items.clone();
    let slots: Vec<usize> = (0..items.len()).filter(|&i| items[i].clone().is_some_and(|s| is_bottle(&s))).collect();
    if slots.is_empty() {
        return;
    }
    let slot = slots[e.lv.int(slots.len() as i32) as usize];
    let Some(s) = items[slot].clone() else { return };
    let drink = is_drink(&s);
    // 空瓶不弹
    if !drink && own(&s) != Some("molotov") {
        return;
    }
    e.entity(p).items[slot] = None;
    let n = vec(facing_of(id)).as_dvec3();
    let o = p.as_dvec3();
    let r = e.float() as f64;
    let (at, vel) = match kind(id) {
        K::Holder => (o + DVec3::new(0.5, 0.875, 0.5) + n * 0.5, DVec3::new(n.x, 0.375, n.z) * (r + 0.5)),
        K::Tilted => (o + DVec3::new(0.5, 0.875, 0.5) - n * 0.5, DVec3::new(-n.x, 0.75, -n.z) * (r + 0.5)),
        K::Circular => (o + 0.5, DVec3::new(0.0, r * 2.0 + 0.5, 0.0)),
        _ => (o + 0.5 + n * 0.5, DVec3::new(n.x, 0.1, n.z) * (r * 2.0 + 0.5)),
    };
    e.lv.throw_item(at, vel, s, if drink { POTION } else { MOLOTOV }, 0);
    if drink {
        e.lv.sound(p, "kaleidoscope_tavern:block.holder.pop", 0.9, 1.0);
    }
}

/// 占满整格的异形瓶（白兰地、佳丽酿）。
pub fn is_odd(s: &modapi::Stack) -> bool {
    item_tag(s, &format!("{NS}bar_cabinet_irregular"))
}

/// BarCabinetBlock.useItemOn：左右两瓶；异形瓶占整格，只放左边。
pub fn cabinet(c: &mut BlockCtx, p: IVec3, id: BlockId, point: DVec3) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    if offhand(c) {
        return Pass;
    }
    let rel = point - p.as_dvec3();
    let mut left = match facing_of(id) {
        N => rel.x > 0.5,
        S => rel.x < 0.5,
        E => rel.z < 0.5,
        W => rel.z > 0.5,
        _ => false,
    };
    let hand = held(c);
    let bottle = hand.clone().filter(is_bottle);
    let items = &mut c.edits().entity(p).items;
    let (l, r) = (items[0].clone(), items[1].clone());
    let single = l.clone().is_some_and(|s| is_odd(&s));
    if single {
        if bottle.is_some() {
            return Pass;
        }
        left = true;
    } else if let Some(s) = &bottle {
        if is_odd(s) {
            if l.is_some() || r.is_some() {
                return Pass;
            }
            left = true;
        } else if l.is_some() != r.is_some() {
            // 一边有了就放另一边
            left = l.is_none();
        }
    } else if hand.is_none() && l.is_some() != r.is_some() {
        // 只有一边有，点哪边都拿它
        left = l.is_some();
    }
    let i = !left as usize;
    match (hand.clone(), bottle) {
        (None, _) if items[i].is_some() => {
            let s = items[i].take();
            c.set_held(s);
        }
        (_, Some(s)) if items[i].is_none() => {
            items[i] = s.with(1);
            c.set_held(s.with(s.count - 1));
        }
        _ => return Pass,
    }
    let pitch = c.random_float() * 0.2 + if hand.is_none() { 0.8 } else { 0.2 };
    let vol = c.random_float() * 0.2 + 0.8;
    c.edits().lv.sound(p, "block.glass.place", vol, pitch);
    Success
}

/// GlasswareHolderBlock.useItemOn：四个角各挂一个空杯；点哪个角就是哪格（不随朝向转）。
pub fn glasses(c: &mut BlockCtx, p: IVec3, point: DVec3) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    if offhand(c) {
        return Pass;
    }
    let rel = point - p.as_dvec3();
    let slot = (rel.x > 0.5) as usize + 2 * (rel.z > 0.5) as usize;
    let have = c.edits().entity(p).items[slot].clone();
    match held(c) {
        Some(s) if own(&s) == Some("empty_glassware") => {
            if have.is_some() {
                return Success;
            }
            c.edits().entity(p).items[slot] = s.with(1);
            spend(c);
        }
        None if have.is_some() => {
            c.edits().entity(p).items[slot] = None;
            c.set_held(have);
        }
        _ => return Pass,
    }
    c.edits().lv.sound(p, "block.amethyst_block.place", 1.0, 1.0);
    Success
}

/// 酒窖柜、酒柜的 position：左右挨着同朝向的同种柜子就连起来。
pub fn position(v: &BlockView, id: BlockId, p: IVec3) -> BlockId {
    let f = facing_of(id);
    let same = |q: IVec3| {
        let s = v.get(q);
        reg().state(s).block == reg().state(id).block && facing_of(s) == f
    };
    let to = match (same(p + vec(cw(f))), same(p + vec(ccw(f)))) {
        (true, true) => "middle",
        (true, false) => "right",
        (false, true) => "left",
        _ => "single",
    };
    with(id, "position", to)
}
