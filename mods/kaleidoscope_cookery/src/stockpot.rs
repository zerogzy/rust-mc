//! 汤锅（StockpotBlock / StockpotBlockEntity）。
//!
//! 物品 0..9 下的料、9 成品、10 锅盖；data[0] 状态（0 空、1 有汤底、2 炖着、3 好了），data[1] 剩几刻，data[2] 还能盛几碗，
//! data[3] 汤底；`Home::recipe` 是配方号（从 1 数），`Home::vessel` 是盛的容器。

use modapi::{BlockCtx, BlockId, DVec3, IVec3, InteractionResult, Stack};

use crate::addon::addon;
use crate::hand::*;
use crate::recipes;
use crate::stove::{INS, has_ingredients, ingredients, put_in, take_back};
use crate::table::st;

const LID: usize = 10;
const DONE: InteractionResult = InteractionResult::Success;

/// 汤底（ModSoupBases）：(名字, 桶, 冒泡的颜色)。
pub const SOUPS: [(&str, &str, u32); 9] = [
    ("minecraft:water", "water_bucket", WATER),
    ("minecraft:lava", "lava_bucket", 0xFF9838),
    ("minecraft:milk", "milk_bucket", 0xFFF2D6),
    ("minecraft:axolotl_bucket", "axolotl_bucket", WATER),
    ("minecraft:cod_bucket", "cod_bucket", WATER),
    ("minecraft:salmon_bucket", "salmon_bucket", WATER),
    ("minecraft:tropical_fish_bucket", "tropical_fish_bucket", WATER),
    ("minecraft:pufferfish_bucket", "pufferfish_bucket", WATER),
    ("minecraft:tadpole_bucket", "tadpole_bucket", WATER),
];
const WATER: u32 = 0x3F76E4;
/// 岩浆汤底。
const LAVA: u16 = 1;

pub fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let [status, tick, _, base] = be(c, p).data;
    if status == 0 || !hot(&c.view(), p) {
        return;
    }
    let lid = on(id, "has_lid");
    let time = c.game_time();
    if time % 15 == 0 {
        let (v, pitch) = if lid { (0.075, 0.1 + c.random_float() * 0.05) } else { (0.2, 1.0 + c.random_float() * 0.1) };
        sound(c, p, "kaleidoscope_cookery:block.stockpot", v, pitch);
    }
    if !lid {
        if c.random_float() < 0.25 {
            let color = match status {
                2 => 0xFFEBC3,
                3 => recipes::stock_of(home(c, p).recipe).and_then(|r| r.bubble).unwrap_or(0xF4AA8B),
                _ => SOUPS.get(base as usize).map_or(WATER, |s| s.2),
            };
            let at = DVec3::new(0.25 + c.random_float() as f64 * 0.5, 0.375, 0.25 + c.random_float() as f64 * 0.5);
            stew(c, p.as_dvec3() + at, color);
        }
        return;
    }
    if c.random_float() < 0.05 {
        steam(c, p.as_dvec3() + DVec3::new(0.5, 0.375, 0.5), DVec3::splat(0.33), 1);
    }
    match status {
        1 if time % 5 == 0 && has_ingredients(c, p) => {
            cook(c, p);
            be(c, p).data[0] = 2;
        }
        2 if tick > 0 => be(c, p).data[1] = tick - 1,
        2 => {
            let b = be(c, p);
            b.data[0] = 3;
            b.items[..INS].fill(None);
        }
        _ => {}
    }
}

/// 对不上配方时的谜之炖菜；引擎还没有这种物品，拿吃起来一样的蘑菇煲顶着。
fn odd_stew() -> Stack {
    Stack::named("suspicious_stew", 1).or_else(|| Stack::named("mushroom_stew", 1)).expect("原版有蘑菇煲")
}

/// 这些料在这种汤底里会炖出什么。
pub fn result(have: &[BlockId], base: &str) -> Stack {
    recipes::stockpot(have, base).and_then(|(_, r)| r.out()).unwrap_or_else(odd_stew)
}

/// `StockpotBlockEntity.setRecipe`：先找整套的，再找去重后的，都不对就是谜之炖菜。
fn cook(c: &mut BlockCtx, p: IVec3) {
    let have: Vec<BlockId> = ingredients(c, p).iter().map(|s| s.id).collect();
    let base = SOUPS.get(be(c, p).data[3] as usize).map_or("minecraft:water", |s| s.0);
    let found = recipes::stockpot(&have, base).and_then(|(n, r)| Some((n, r, r.out()?)));
    let (n, out, time, vessel) = match found {
        Some((n, r, out)) => {
            // 没写容器的用碗，写成空的不用
            let vessel = r.carrier.map_or(String::from("bowl"), |v| v.map_or(String::new(), |i| Stack::new(i, 1).name().into()));
            (n, Some(out), r.time.unwrap_or(300), vessel)
        }
        None => (0, Some(odd_stew()), 300, "bowl".into()),
    };
    let b = be(c, p);
    b.items[INS] = out.clone();
    b.data[1] = time;
    b.data[2] = out.map_or(1, |s| s.count.min(9) as u16);
    let h = home(c, p);
    (h.recipe, h.vessel) = (n, vessel);
}

fn reset(c: &mut BlockCtx, p: IVec3) {
    let b = be(c, p);
    b.items[..LID].fill(None);
    b.data = [0; 4];
    *home(c, p) = Home::default();
}

/// `StockpotBlock.useItemOn`：盖子 → 加汤底 → 舀回汤底 → 下料 → 捞料 → 盛。
pub fn use_stockpot(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if let Some(r) = addon().and_then(|a| (a.season)(c, p)) {
        return r;
    }
    let h = held(c);
    let name = name_of(h.clone());
    if on(id, "has_lid") {
        let lid = be(c, p).items[LID].take().or_else(|| st("stockpot_lid", 1));
        match (h, lid) {
            (Some(_), Some(l)) => c.drop(p, l),
            (_, l) => c.set_held(l),
        }
        c.set(p, withb(id, "has_lid", false));
        sound(c, p, "block.lantern.break", 0.5, 0.5);
        return DONE;
    }
    if name == "kaleidoscope_cookery:stockpot_lid" {
        be(c, p).items[LID] = h.and_then(|s| s.with(1));
        spend(c, 1);
        c.set(p, withb(id, "has_lid", true));
        sound(c, p, "block.lantern.place", 0.5, 0.5);
        return DONE;
    }
    let [status, _, _, base] = be(c, p).data;
    if status == 0
        && let Some(i) = SOUPS.iter().position(|s| s.1 == name)
    {
        let b = be(c, p);
        (b.data[0], b.data[3]) = (1, i as u16);
        sound(c, p, if i as u16 == LAVA { "item.bucket.empty_lava" } else { "item.bucket.empty" }, 1.0, 1.0);
        trade(c, Stack::named("bucket", 1));
        return DONE;
    }
    if status == 1 && name == "bucket" && !has_ingredients(c, p) {
        reset(c, p);
        sound(c, p, if base == LAVA { "item.bucket.fill_lava" } else { "item.bucket.fill" }, 1.0, 1.0);
        trade(c, SOUPS.get(base as usize).and_then(|s| Stack::named(s.1, 1)));
        return DONE;
    }
    if status == 1 {
        if let Some(s) = h
            && put_in(c, p, s)
        {
            let pitch = (spread(c) * 0.7 + 1.0) * 2.0;
            sound(c, p, "entity.item.pickup", 0.2, pitch);
            return DONE;
        }
        if let Some(got) = take_back(c, p) {
            if got && base == LAVA {
                scald(c);
            }
            return DONE;
        }
    }
    if status == 3 { serve(c, p) } else { InteractionResult::Pass }
}

fn serve(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let left = be(c, p).data[2];
    let Some(mut out) = be(c, p).items[INS].clone().filter(|_| left > 0) else { return InteractionResult::Pass };
    let vessel = home(c, p).vessel.clone();
    if !vessel.is_empty() {
        if name_of(held(c)) != vessel {
            if let Some(s) = Stack::named(&vessel, 1) {
                say(c, "tip.kaleidoscope_cookery.pot.need_carrier", vec![title(s.id)]);
            }
            return InteractionResult::Pass;
        }
        spend(c, 1);
    }
    out.count = 1;
    if let Some(a) = addon() {
        out = (a.serve)(c, p, out, None);
    }
    c.give(out);
    be(c, p).data[2] = left - 1;
    if left == 1 {
        reset(c, p);
    }
    DONE
}
