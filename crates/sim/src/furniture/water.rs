//! 水槽、洗手盆、浴缸、马桶里的水和岩浆。

use super::CENTER;
use crate::item::{Stack, WATER_BOTTLE};
use crate::level::{Event, Kind, kind};
use crate::place::*;
use crate::uses::{Did, Hand};
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

pub const WATER: u8 = 1;
pub const LAVA: u8 = 2;
/// 一桶、一瓶。
const BUCKET: u16 = 1000;

/// 装得下多少。
pub fn capacity(id: BlockId) -> u16 {
    if is(id, "KitchenSinkBlock") {
        3000
    } else if is(id, "BathBlock") {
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
    let b: [f32; 6] = if is(id, "KitchenSinkBlock") {
        [2.0, 8.0, 2.0, 12.0, 15.0, 14.0]
    } else if is(id, "BasinBlock") {
        [4.0, 13.0, 2.0, 12.0, 15.0, 14.0]
    } else if is(id, "ToiletBlock") {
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

impl Edits<'_> {
    /// 什么都没做返回 Pass（马桶接着让人坐下）。
    pub(super) fn use_tank(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let toilet = kind(id) == Kind::Toilet;
        let tank = tank_at(p, id);
        if kind(self.get(tank)) != kind(id) {
            return Did::Pass;
        }
        let max = capacity(id);
        let (fluid, amount) = {
            let h = self.home(tank);
            (h.fluid, h.amount)
        };
        let at = p.as_dvec3() + CENTER;
        if toilet && amount > 0 && u.point.y - p.y as f64 > 0.625 {
            let (min, max) = (p.as_dvec3(), p.as_dvec3() + 1.0);
            if self.lv.loose.iter().any(|l| l.stack.is_some() && l.pos.cmpge(min).all() && l.pos.cmplt(max).all()) {
                self.lv.events.push(Event::Swallow { min, max });
                self.lv.schedule(p, 40, 0, false);
                return Did::Done;
            }
        }
        let room = |f: u8| fluid == 0 || fluid == f;
        let held = h.held.map_or("", |s| s.name());
        let swap = match held {
            "glass_bottle" if fluid == WATER && amount >= BUCKET => Some((WATER, amount - BUCKET, WATER_BOTTLE, "item.bottle.fill")),
            WATER_BOTTLE if room(WATER) && amount < max => Some((WATER, (amount + BUCKET).min(max), "glass_bottle", "item.bottle.empty")),
            "water_bucket" if room(WATER) && max - amount >= BUCKET => Some((WATER, amount + BUCKET, "bucket", "item.bucket.empty")),
            "lava_bucket" if room(LAVA) && max - amount >= BUCKET => Some((LAVA, amount + BUCKET, "bucket", "item.bucket.empty_lava")),
            "bucket" if amount >= BUCKET && fluid == WATER => Some((WATER, amount - BUCKET, "water_bucket", "item.bucket.fill")),
            "bucket" if amount >= BUCKET => Some((LAVA, amount - BUCKET, "lava_bucket", "item.bucket.fill_lava")),
            "water_bucket" | "lava_bucket" => return Did::Done,
            _ => None,
        };
        if let Some((fluid, amount, give, sound)) = swap {
            self.fill(tank, fluid, amount);
            h.trade(Stack::named(give, 1));
            self.lv.sound(p, sound, 1.0, 1.0);
            return Did::Done;
        }
        if u.face == DOWN {
            return Did::Pass;
        }
        if room(WATER) && amount < max {
            self.fill(tank, WATER, (amount + BUCKET).min(max));
            if toilet {
                self.lv.puff("splash", at, DVec3::ZERO, 10);
            } else {
                self.lv.events.push(Event::Tap { pos: tank });
                self.play(at, "block.kitchen_sink.fill", 1.0, 1.0);
            }
            self.lv.sound(p, "item.bucket.empty", 1.0, 1.0);
            return Did::Done;
        }
        if fluid == LAVA && amount >= BUCKET {
            // 水龙头冲到岩浆上
            self.fill(tank, LAVA, amount - BUCKET);
            let top = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
            if let Some(s) = Stack::named("obsidian", 1) {
                self.toss(top, 0.2, s);
            }
            self.lv.sound(p, "block.lava.extinguish", 1.0, 1.0);
            self.lv.puff("large_smoke", top, DVec3::splat(0.3), 8);
            self.lv.events.push(Event::Tap { pos: tank });
            return Did::Done;
        }
        Did::Pass
    }

    fn fill(&mut self, p: IVec3, fluid: u8, amount: u16) {
        let h = self.home(p);
        (h.fluid, h.amount) = (if amount > 0 { fluid } else { 0 }, amount);
    }

    /// 冲马桶的尾声。
    pub(crate) fn flushed(&mut self, p: IVec3) {
        let at = p.as_dvec3() + CENTER;
        match self.home(p).fluid {
            WATER => {
                self.lv.puff("splash", at, DVec3::ZERO, 10);
                self.lv.sound(p, "item.bucket.empty", 1.0, 1.0);
            }
            LAVA => {
                self.lv.puff("smoke", at, DVec3::ZERO, 5);
                self.lv.sound(p, "block.fire.extinguish", 1.0, 1.0);
            }
            _ => {}
        }
    }
}
