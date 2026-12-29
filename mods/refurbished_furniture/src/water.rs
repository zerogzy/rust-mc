//! 水槽、洗手盆、浴缸、马桶里的水和岩浆。

use modapi::building::sim::level::Event;
use modapi::dir::*;
use modapi::{BlockCtx, BlockId, DVec3, Hit, IVec3, InteractionResult, Stack, reg};

use crate::home::*;

pub const WATER: u8 = 1;
pub const LAVA: u8 = 2;
/// 一桶、一瓶。
const BUCKET: u16 = 1000;

/// 装得下多少。
pub fn capacity(id: BlockId) -> u16 {
    if class(id, "KitchenSinkBlock") {
        3000
    } else if class(id, "BathBlock") {
        10000
    } else {
        1000
    }
}

/// 浴缸的水存在头那一半。
pub fn tank_at(p: IVec3, id: BlockId) -> IVec3 {
    if reg().is(id, "type", "bottom") { p + vec(facing_of(id)) } else { p }
}

/// 水的范围（相对方块）：装满时 y 到顶。
pub fn surface(id: BlockId) -> [f32; 6] {
    let b: [f32; 6] = if class(id, "KitchenSinkBlock") {
        [2.0, 8.0, 2.0, 12.0, 15.0, 14.0]
    } else if class(id, "BasinBlock") {
        [4.0, 13.0, 2.0, 12.0, 15.0, 14.0]
    } else if class(id, "ToiletBlock") {
        [3.0, 5.0, 5.0, 11.0, 8.0, 11.0]
    } else if reg().is(id, "type", "head") {
        [0.0, 4.0, 2.0, 12.0, 15.0, 14.0]
    } else {
        [2.0, 4.0, 2.0, 16.0, 15.0, 14.0]
    };
    let [x0, y0, z0, x1, y1, z1] = b.map(|v| v / 16.0);
    match facing_of(id) {
        W => [1.0 - x1, y0, 1.0 - z1, 1.0 - x0, y1, 1.0 - z0],
        N => [z0, y0, 1.0 - x1, z1, y1, 1.0 - x0],
        S => [1.0 - z1, y0, x0, 1.0 - z0, y1, x1],
        _ => [x0, y0, z0, x1, y1, z1],
    }
}

fn fill(c: &mut BlockCtx, p: IVec3, fluid: u8, amount: u16) {
    let h = c.edits().home(p);
    (h.fluid, h.amount) = (if amount > 0 { fluid } else { 0 }, amount);
}

fn tap(c: &mut BlockCtx, p: IVec3) {
    let now = c.game_time();
    c.edits().home(p).tap = now;
}

/// 什么都没做返回 Pass（马桶接着让人坐下）。
pub fn use_tank(c: &mut BlockCtx, p: IVec3, id: BlockId, hit: Hit) -> InteractionResult {
    let done = InteractionResult::Success;
    let toilet = kind(id) == K::Toilet;
    let tank = tank_at(p, id);
    if kind(c.get(tank)) != kind(id) {
        return InteractionResult::Pass;
    }
    let max = capacity(id);
    let (fluid, amount) = {
        let h = c.edits().home(tank);
        (h.fluid, h.amount)
    };
    let at = p.as_dvec3() + CENTER;
    if toilet && amount > 0 && hit.point.y - p.y as f64 > 0.625 {
        let (min, max) = (p.as_dvec3(), p.as_dvec3() + 1.0);
        let e = c.edits();
        if e.lv.loose.iter().any(|l| l.stack.is_some() && l.pos.cmpge(min).all() && l.pos.cmplt(max).all()) {
            e.lv.events.push(Event::Swallow { min, max });
            c.schedule(p, 40);
            return done;
        }
    }
    let room = |f: u8| fluid == 0 || fluid == f;
    // 给出去的空名字是水瓶（有没有药水不一样，见 `modapi::water_bottle`）
    let water_bottle = "";
    let swap = match held(c).map_or("", |s| s.name()) {
        "glass_bottle" if fluid == WATER && amount >= BUCKET => Some((WATER, amount - BUCKET, water_bottle, "item.bottle.fill")),
        _ if held(c).is_some_and(|s| modapi::is_water_bottle(&s)) && room(WATER) && amount < max => Some((WATER, (amount + BUCKET).min(max), "glass_bottle", "item.bottle.empty")),
        "water_bucket" if room(WATER) && max - amount >= BUCKET => Some((WATER, amount + BUCKET, "bucket", "item.bucket.empty")),
        "lava_bucket" if room(LAVA) && max - amount >= BUCKET => Some((LAVA, amount + BUCKET, "bucket", "item.bucket.empty_lava")),
        "bucket" if amount >= BUCKET && fluid == WATER => Some((WATER, amount - BUCKET, "water_bucket", "item.bucket.fill")),
        "bucket" if amount >= BUCKET => Some((LAVA, amount - BUCKET, "lava_bucket", "item.bucket.fill_lava")),
        "water_bucket" | "lava_bucket" => return done,
        _ => None,
    };
    if let Some((fluid, amount, give, sound)) = swap {
        fill(c, tank, fluid, amount);
        trade(c, if give == water_bottle { modapi::water_bottle() } else { Stack::named(give, 1) });
        c.edits().lv.sound(p, sound, 1.0, 1.0);
        return done;
    }
    if hit.face == DOWN {
        return InteractionResult::Pass;
    }
    if room(WATER) && amount < max {
        fill(c, tank, WATER, (amount + BUCKET).min(max));
        if toilet {
            c.puff("splash", at, DVec3::ZERO, 10);
        } else {
            tap(c, tank);
            c.edits().play(at, "block.kitchen_sink.fill", 1.0, 1.0);
        }
        c.edits().lv.sound(p, "item.bucket.empty", 1.0, 1.0);
        return done;
    }
    if fluid == LAVA && amount >= BUCKET {
        // 水龙头冲到岩浆上
        fill(c, tank, LAVA, amount - BUCKET);
        let top = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        if let Some(s) = Stack::named("obsidian", 1) {
            c.edits().toss(top, 0.2, s);
        }
        c.edits().lv.sound(p, "block.lava.extinguish", 1.0, 1.0);
        c.puff("large_smoke", top, DVec3::splat(0.3), 8);
        tap(c, tank);
        return done;
    }
    InteractionResult::Pass
}

/// 冲马桶的尾声。
pub fn flushed(c: &mut BlockCtx, p: IVec3) {
    let at = p.as_dvec3() + CENTER;
    match c.edits().home(p).fluid {
        WATER => {
            c.puff("splash", at, DVec3::ZERO, 10);
            c.edits().lv.sound(p, "item.bucket.empty", 1.0, 1.0);
        }
        LAVA => {
            c.puff("smoke", at, DVec3::ZERO, 5);
            c.edits().lv.sound(p, "block.fire.extinguish", 1.0, 1.0);
        }
        _ => {}
    }
}
