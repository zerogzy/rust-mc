//! 茶壶（TeapotBlock / TeapotBlockEntity / TeapotItem）。
//!
//! 方块实体：物品 0 放进去的料、1 煮好的茶（12 杯）；data[0] 状态（0 放料、1 煮着、2 煮好），data[1] 壶里的水
//! （0 空、1 水、2 岩浆、3 牛奶），data[2] 还要几刻 + 1（0 = -1），data[3] 煮好以后下面还有没有火（画面用）。

use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, DVec3, HandlerCtx, HandlerView, IVec3, InteractionResult, ItemHandler, ItemUse, PlaceCtx, Slot, Stack, reg};
use serde::{Deserialize, Serialize};

use crate::hand::*;
use crate::recipes;
use crate::table::st;

const DONE: InteractionResult = InteractionResult::Success;

/// 壶里能装的：(名字, 桶, 倒进去的声音)。
const FLUIDS: [(&str, &str, &str); 3] =
    [("minecraft:water", "water_bucket", "item.bucket.empty"), ("minecraft:lava", "lava_bucket", "item.bucket.empty_lava"), ("minecraft:milk", "milk_bucket", "item.bucket.empty")];
pub const LAVA: u8 = 2;

// ---- 物品 ----

const KEY: &str = "kaleidoscope_cookery:teapot";

/// 茶壶物品里装着的：没泡的水，或者几杯茶。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Filled {
    /// 哪种水，0 是没有。
    #[serde(default)]
    pub fluid: u8,
    /// 茶的物品名和几杯。
    #[serde(default)]
    pub tea: Option<(String, u8)>,
}

pub fn filled(s: &Stack) -> Filled {
    note(s, KEY).unwrap_or_default()
}

pub fn fill(s: Stack, f: &Filled) -> Stack {
    with_note(s, KEY, (*f != Filled::default()).then_some(f))
}

/// 茶壶物品里倒得出来的茶（`TeapotItem.getPourOut`）。
pub fn pour_out(s: &Stack) -> Option<BlockId> {
    let (name, n) = filled(s).tea?;
    (n > 0).then(|| reg().item(&name)).flatten()
}

/// 倒掉一杯，倒光了变回空壶。
pub fn poured(s: Stack) -> Stack {
    let mut f = filled(&s);
    f.tea = f.tea.and_then(|(name, n)| (n > 1).then(|| (name, n - 1)));
    fill(s, &f)
}

/// 拿手里的茶壶往 `p` 倒一杯。
pub fn pour(c: &mut BlockCtx, p: IVec3) {
    let h = held(c);
    c.set_held(h.map(poured));
    sound(c, p, "block.brewing_stand.brew", 1.0, 1.0);
    let r = 0.12 + c.random_float() as f64 * 0.04;
    steam(c, p.as_dvec3() + DVec3::new(0.5, 0.35, 0.5), DVec3::new(r, 0.08, r), 4);
}

/// `TeapotItem.use`：空茶壶对着水、岩浆源头舀一壶。
pub fn scoop(c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
    let Some(s) = u.stack().filter(|s| filled(s) == Filled::default()) else { return InteractionResult::Pass };
    let p = u.player();
    let Some(at) = c.pick_fluid(p.pos + DVec3::Y * p.eye_height as f64, p.look_vector().as_dvec3(), p.block_range()) else { return InteractionResult::Pass };
    let fluid = match name_of(c.pickup_block(at)) {
        "water_bucket" => 1,
        "lava_bucket" => LAVA,
        _ => return InteractionResult::Pass,
    };
    u.set_stack(Some(fill(s, &Filled { fluid, tea: None })));
    DONE
}

// ---- 方块 ----

/// 从下面点上去且上面能挂就吊着，不然下面不实心就带个架子。
pub fn placement(c: &PlaceCtx, id: BlockId) -> BlockId {
    if c.clicked_face() == DOWN && hook(&c.view, c.pos) {
        set_num(id, "variant", 2)
    } else {
        set_num(id, "variant", !floor(&c.view, c.pos) as u32)
    }
}

pub fn shape(v: &BlockView, id: BlockId, p: IVec3, d: usize) -> BlockId {
    match num(id, "variant") {
        0 | 1 if d == DOWN => set_num(id, "variant", !floor(v, p) as u32),
        0 | 2 if d == UP => set_num(id, "variant", if hook(v, p) { 2 } else { 0 }),
        _ => id,
    }
}

/// 拆下来的：放料时料和带水的壶，煮着只给空壶，煮好了壶里带着茶。
pub fn drops(items: &[Slot], data: &[u16; 4]) -> Vec<Stack> {
    let item = |i: usize| items.get(i).cloned().flatten();
    let f = match data[0] {
        0 => Filled { fluid: data[1] as u8, tea: None },
        1 => Filled::default(),
        _ => Filled { fluid: 0, tea: item(1).map(|t| (t.name().to_owned(), t.count)) },
    };
    let input = if data[0] == 0 { item(0) } else { None };
    input.into_iter().chain(st("teapot", 1).map(|s| fill(s, &f))).collect()
}

pub fn placed_with(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    let f = filled(s);
    let b = be(c, p);
    b.data = [0, f.fluid as u16, 0, 0];
    if let Some(t) = f.tea.and_then(|(name, n)| Stack::named(&name, n)) {
        (b.data[0], b.data[1], b.items[1]) = (2, 1, Some(t));
    }
}

/// 剩几刻，记的时候 + 1（0 是 -1）。
fn left(data: &[u16; 4]) -> i32 {
    data[2] as i32 - 1
}

fn set_left(c: &mut BlockCtx, p: IVec3, t: i32) {
    be(c, p).data[2] = (t.max(-1) + 1) as u16;
}

/// `TeapotBlock.useItemOn`。
pub fn use_teapot(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let (items, data) = { let b = be(c, p); ([b.items[0].clone(), b.items[1].clone()], b.data) };
    let [status, fluid, ..] = data;
    let h = held(c);
    if let Some(i) = FLUIDS.iter().position(|f| f.1 == name_of(h.clone())) {
        if status != 0 {
            say(c, "tooltip.kaleidoscope_cookery.teapot.add_tea_fluid.state_incorrect", vec![]);
        } else if fluid != 0 {
            say(c, "tooltip.kaleidoscope_cookery.teapot.add_tea_fluid.has_fluid", vec![]);
        } else {
            be(c, p).data[1] = i as u16 + 1;
            sound(c, p, FLUIDS[i].2, 1.0, 1.0);
            trade(c, Stack::named("bucket", 1));
        }
        return DONE;
    }
    if name_of(h.clone()) == "bucket" {
        if status == 0 && fluid != 0 && items[0].is_none() {
            be(c, p).data[1] = 0;
            set_left(c, p, -1);
            sound(c, p, if fluid == LAVA as u16 { "item.bucket.fill_lava" } else { "item.bucket.fill" }, 1.0, 1.0);
            trade(c, Stack::named(FLUIDS[fluid as usize - 1].1, 1));
        } else {
            say(c, "tooltip.kaleidoscope_cookery.teapot.take_tea_fluid.blocked", vec![]);
        }
        return DONE;
    }
    if let Some(s) = h {
        if status != 0 {
            say(c, "tooltip.kaleidoscope_cookery.teapot.add_ingredient.state_incorrect", vec![]);
        } else if fluid == 0 {
            say(c, "tooltip.kaleidoscope_cookery.teapot.add_ingredient.no_fluid", vec![]);
        } else if items[0].is_some() {
            say(c, "tooltip.kaleidoscope_cookery.teapot.add_ingredient.has_ingredient", vec![]);
        } else {
            be(c, p).items[0] = s.with(1);
            set_left(c, p, 200);
            c.set_held(s.with(s.count - 1));
        }
        return DONE;
    }
    if shift(c) {
        if status == 0 {
            let s = be(c, p).items[0].take();
            hand_give(c, s);
        }
        return DONE;
    }
    // takeTeapot：整个拿起来
    if status == 1 {
        say(c, "tooltip.kaleidoscope_cookery.teapot.take_teapot.state_incorrect", vec![]);
        return DONE;
    }
    be(c, p).items.fill(None);
    for s in drops(&items, &data) {
        hand_give(c, Some(s));
    }
    let pitch = 0.8 + c.random_float() * 0.2;
    sound(c, p, "block.lantern.break", 0.6, pitch);
    c.set(p, AIR);
    DONE
}

/// `TeapotBlockEntity.tick`：每 23 刻看一次火，煮好以后每 11 刻冒一次热气。
pub fn tick(c: &mut BlockCtx, p: IVec3) {
    let data = be(c, p).data;
    let [status, fluid, ..] = data;
    let at = c.game_time() as i64 + (p.y as i64 + p.z as i64 * 31) * 31 + p.x as i64;
    let hot = hot(&c.view(), p);
    if status == 2 {
        if at.rem_euclid(11) != 0 {
            return;
        }
        be(c, p).data[3] = hot as u16;
        if !hot {
            return breath(c, p);
        }
        let pitch = 0.8 + c.random_float() * 0.2;
        sound(c, p, "block.fire.extinguish", 0.4, pitch);
        let off = DVec3::new(c.random_float() as f64, 0.6 + c.random_float() as f64 / 5.0, c.random_float() as f64);
        steam(c, p.as_dvec3() + off, DVec3::new(0.025, 0.1, 0.025), 3);
        return;
    }
    if at.rem_euclid(23) != 0 || !hot || status == 0 && fluid == 0 {
        return;
    }
    let pitch = 0.8 + c.random_float() * 0.2;
    sound(c, p, "kaleidoscope_cookery:block.teapot.processing", 0.6, pitch);
    breath(c, p);
    let input = be(c, p).items[0].clone();
    if status == 0 && input.is_none() {
        return;
    }
    let t = left(&data);
    if t > 0 {
        return set_left(c, p, t - 23);
    }
    if status == 1 {
        be(c, p).data[0] = 2;
        return set_left(c, p, -1);
    }
    let water = FLUIDS.get(fluid as usize - 1).map_or("", |f| f.0);
    let found = input.and_then(|s| recipes::teapot(s.id, water)).and_then(|r| Some((r.out()?.with(12), r.time.unwrap_or(240))));
    let (out, ticks) = found.unwrap_or_else(|| (st("mystery_tea", 4), 2400));
    let b = be(c, p);
    (b.items[1], b.data[0]) = (out, 1);
    set_left(c, p, ticks as i32);
}

/// 壶嘴冒一口热气。
fn breath(c: &mut BlockCtx, p: IVec3) {
    let at = DVec3::new(0.5, 0.8 + c.random_float() as f64 / 3.0, 0.5);
    steam(c, p.as_dvec3() + at, DVec3::new(0.25, 0.0, 0.25), 1);
}

/// 空壶，接得了滴水石锥的水。
fn waiting(c: &mut BlockCtx, p: IVec3) -> bool {
    let b = be(c, p);
    b.data[0] == 0 && b.data[1] == 0 && b.items[0].is_none()
}

/// `TeapotBlock.randomTick`：空壶在滴水石锥下面，过一会儿接满水或岩浆。
pub fn random_tick(c: &mut BlockCtx, p: IVec3) {
    if waiting(c, p) && c.view().drip_into(p).is_some() {
        let tip = (1..=11).find(|&k| c.get(p + IVec3::Y * k) != AIR).unwrap_or(1);
        c.schedule(p, 50 + tip as u64);
    }
}

/// 接到了。
pub fn drip(c: &mut BlockCtx, p: IVec3) {
    if !waiting(c, p) {
        return;
    }
    let Some(lava) = c.view().drip_into(p) else { return };
    be(c, p).data[1] = if lava { LAVA as u16 } else { 1 };
    sound(c, p, if lava { "block.pointed_dripstone.drip_lava_into_cauldron" } else { "block.pointed_dripstone.drip_water_into_cauldron" }, 1.0, 1.0);
}

/// 漏斗：往放料那格放一个，煮着、煮好了不收；不能抽。
pub struct Hopper;

impl ItemHandler for Hopper {
    fn size(&self, _: &HandlerView) -> usize {
        1
    }

    fn capacity(&self, _: &HandlerView, _: usize, _: Option<&Stack>) -> u32 {
        1
    }

    fn insert(&self, h: &mut HandlerCtx, _: usize, s: &Stack, n: u32) -> u32 {
        let p = h.pos;
        let c = &mut h.level();
        let b = be(c, p);
        if n == 0 || b.data[0] != 0 || b.data[1] == 0 || b.items[0].is_some() {
            return 0;
        }
        b.items[0] = s.with(1);
        set_left(c, p, 200);
        1
    }

    fn extract(&self, _: &mut HandlerCtx, _: usize, _: &Stack, _: u32) -> u32 {
        0
    }
}
