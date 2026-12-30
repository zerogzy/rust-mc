//! 炉灶、厨锅、平底锅、砧板、篮子：右键、每刻、拆掉以前。
//!
//! 几刻了这些每刻都变的数只给开着界面的人（`prepare_update`）。

use modapi::building::sim::item::put;
use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::command::Text;
use modapi::building::sim::Aabb;
use modapi::{BlockCtx, BlockId, Cmd, DVec3, Extra, IVec3, InteractionResult, Slot, Stack, Tag, item_tag, reg, rules};
use serde::{Deserialize, Serialize};

use crate::hand::*;
use crate::menu::Menus;
use crate::recipes::{cooking, cutting, remainder};

type Did = InteractionResult;

/// 拿 serde 当存档格式；`$clear` 去掉每刻都变的。
macro_rules! cooked {
    ($t:ty, $clear:expr) => {
        impl modapi::BlockEntityData for $t {
            fn load_additional(&mut self, t: &Tag) {
                *self = serde_json::from_value(serde_json::Value::Object(t.clone())).unwrap_or_default();
            }
            fn save_additional(&self, out: &mut Tag) {
                if let Ok(serde_json::Value::Object(m)) = serde_json::to_value(self) {
                    out.extend(m);
                }
            }
            fn prepare_update(&mut self) {
                let clear: fn(&mut Self) = $clear;
                clear(self);
            }
        }
    };
}

/// 炉灶每格 [烤了几刻, 一共几刻]。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stove {
    pub cooks: [[u16; 2]; 6],
}
cooked!(Stove, |s| s.cooks = Default::default());

/// 厨锅。格子：0..6 原料，6 盛好的饭，7 容器，8 出口。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pot {
    pub time: u16,
    pub need: u16,
    /// 锅里的饭要用什么盛，空的 = 不用。
    pub vessel: String,
    /// 底下热着。
    pub hot: bool,
}
cooked!(Pot, |p| (p.time, p.need) = (0, 0));

/// 平底锅：正在煎的这一个。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Skillet {
    pub time: u16,
    pub need: u16,
    /// 这口锅磨损了多少，拆下来还给它。
    pub damage: u16,
}
cooked!(Skillet, |s| *s = Self::default());

/// 砧板：上面是插着当摆设的工具。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub carved: bool,
}
cooked!(Board, |_| ());

/// 篮子：还有几刻才收下一件。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Basket {
    pub cool: u8,
}
cooked!(Basket, |b| b.cool = 0);

// ---------------- 热源 ----------------

/// 是热源（有 lit 的要点着）。
fn heat(id: BlockId) -> bool {
    tag(id, "farmersdelight:heat_sources") && (reg().get(id, "lit").is_none() || on(id, "lit"))
}

/// HeatableBlockEntity.isHeated：正下方是热源，或者隔一格导热的。
pub fn heated(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> bool {
    let below = get(p + vec(DOWN));
    heat(below) || tag(below, "farmersdelight:heat_conductors") && heat(get(p + vec(DOWN) * 2))
}

/// 锅底下是营火、火、岩浆：架子放下来。
pub fn tray(below: BlockId) -> bool {
    tag(below, "farmersdelight:tray_heat_sources")
}

pub fn pot_support(below: BlockId) -> &'static str {
    if tray(below) { "tray" } else { "none" }
}

/// SkilletBlock.getSkilletCookingTime：原来的两成，最少 3 秒。
pub fn skillet_time(time: u16) -> u16 {
    ((((time as i32 / 20) as f32 * 0.2) as u16) * 20).clamp(60, time.max(60))
}

// ---------------- 炉灶 ----------------

/// 上面的东西挡住烤的那块（3..13 × 0..1）。
fn covered(e: &Edits, p: IVec3) -> bool {
    let (lo, hi) = (3.0 / 16.0, 13.0 / 16.0);
    reg().outline(e.get(p + vec(UP))).iter().any(|b| b[0] < hi && b[3] > lo && b[2] < hi && b[5] > lo && b[1] < 1.0 / 16.0)
}

pub fn use_stove(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Did {
    let Some(s) = held(c) else { return Did::Pass };
    if on(id, "lit") {
        if s.name().ends_with("_shovel") {
            sound(c.edits(), p, "block.fire.extinguish", 0.5, 2.6);
            c.set(p, withb(id, "lit", false));
            c.hurt_held(1);
            return Did::Success;
        }
        if s.name() == "water_bucket" {
            sound(c.edits(), p, "entity.generic.extinguish_fire", 1.0, 1.0);
            c.set(p, withb(id, "lit", false));
            if !c.creative() {
                c.set_held(Stack::named("bucket", 1));
            }
            return Did::Success;
        }
    } else if s.name() == "flint_and_steel" {
        let pitch = c.random_float() * 0.4 + 0.8;
        sound(c.edits(), p, "item.flintandsteel.use", 1.0, pitch);
        c.set(p, withb(id, "lit", true));
        c.hurt_held(1);
        return Did::Success;
    } else if s.name() == "fire_charge" {
        let pitch = (c.random_float() - c.random_float()) * 0.2 + 1.0;
        sound(c.edits(), p, "item.firecharge.use", 1.0, pitch);
        c.set(p, withb(id, "lit", true));
        spend(c);
        return Did::Success;
    }
    // 放上去烤（营火的配方），一格一个
    let Some((_, time)) = rules().campfire_cook(s.id) else { return Did::TryEmptyHand };
    if covered(c.edits(), p) {
        return Did::Pass;
    }
    let e = c.edits();
    let Some(i) = e.entity(p).items.iter().take(6).position(Option::is_none) else { return Did::Consume };
    e.entity(p).items[i] = s.with(1);
    data::<Stove>(e, p).cooks[i] = [0, time];
    sound(e, p, "block.lantern.place", 0.5, 1.0);
    spend(c);
    Did::Success
}

/// 高斯分布的一个数（Box-Muller）。
fn gauss(e: &mut Edits) -> f64 {
    let (a, b) = (e.float().max(1e-6) as f64, e.float() as f64);
    (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
}

/// AbstractStoveBlockEntity.serverTick。
pub fn tick_stove(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let e = c.edits();
    if e.entity(p).items.iter().all(Option::is_none) {
        return;
    }
    if covered(e, p) {
        let items: Vec<Stack> = e.entity(p).items.iter_mut().filter_map(Option::take).collect();
        items.into_iter().for_each(|s| e.pop(p, s));
        return;
    }
    let lit = on(id, "lit");
    for i in 0..6 {
        let Some(s) = e.entity(p).items[i].clone() else { continue };
        let c = &mut data::<Stove>(e, p).cooks[i];
        if c[1] == 0 {
            // 没记时长（直接塞进来的）：按营火配方补上
            c[1] = rules().campfire_cook(s.id).map_or(600, |o| o.1);
        }
        if !lit {
            c[0] = c[0].saturating_sub(2);
            continue;
        }
        c[0] += 1;
        if c[0] >= c[1] {
            *c = [0, 0];
            e.entity(p).items[i] = None;
            let vel = DVec3::new(gauss(e) * 0.01, 0.1, gauss(e) * 0.01);
            throw(e, p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), vel, rules().campfire_cook(s.id).map_or(s, |o| o.0));
        }
    }
}

// ---------------- 厨锅 ----------------

pub fn use_pot(c: &mut BlockCtx, p: IVec3, id: BlockId, menus: &Menus) -> Did {
    let hand = held(c);
    if hand.is_none() && shift(c) {
        let support = if reg().is(id, "support", "handle") { pot_support(c.get(p + vec(DOWN))) } else { "handle" };
        c.set(p, with(id, "support", support));
        sound(c.edits(), p, "block.lantern.place", 0.7, 1.0);
        return Did::Success;
    }
    // 拿着碗之类的直接盛一份
    if let Some(s) = hand {
        let e = c.edits();
        let vessel = data::<Pot>(e, p).vessel.clone();
        if let Some(meal) = e.entity(p).items[6].clone().filter(|_| !vessel.is_empty() && s.name() == vessel) {
            e.entity(p).items[6] = meal.with(meal.count - 1);
            sound(e, p, "farmersdelight:block.food.take_portion", 1.0, 1.0);
            spend(c);
            c.give(Stack { count: 1, ..meal });
            return Did::Success;
        }
    }
    c.open_menu(p, menus.pot);
    Did::Success
}

/// 饭能不能搬 `n` 份到出口：出口还放得下几个。
fn room(out: Slot, meal: &Stack) -> u8 {
    match out {
        None => meal.max(),
        Some(o) if o.id == meal.id => meal.max().saturating_sub(o.count),
        Some(_) => 0,
    }
}

/// CookingPotBlockEntity.cookingTick。
pub fn tick_pot(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let e = c.edits();
    let hot = heated(&|q| e.get(q), p);
    let items = e.entity(p).items.clone();
    let recipe = if hot && items[..6].iter().any(Option::is_some) { cooking(&items[..6]) } else { None };
    let fits = |o: &Stack| items[6].clone().is_none_or(|m| m.id == o.id && m.count as u32 + o.count as u32 <= 64);
    let pot = data::<Pot>(e, p);
    pot.hot = hot;
    let mut eject = Vec::new();
    match recipe.filter(|r| fits(&r.out)) {
        Some(r) => {
            pot.time += 1;
            pot.need = r.time;
            if pot.time >= pot.need {
                pot.time = 0;
                pot.vessel = r.vessel().map_or(String::new(), |c| Stack::new(c, 1).name().to_owned());
                let be = e.entity(p);
                be.items[6] = Some(be.items[6].clone().map_or(r.out.clone(), |m| Stack { count: m.count + r.out.count, ..m }));
                for slot in be.items[..6].iter_mut() {
                    let Some(s) = slot.clone() else { continue };
                    eject.extend(remainder(&s));
                    *slot = s.with(s.count - 1);
                }
                e.analog_changed(p);
            }
        }
        None if pot.time > 0 => pot.time = pot.time.saturating_sub(2).min(pot.need),
        None => {}
    }
    serve(e, p);
    let side = vec(ccw(facing_of(id))).as_dvec3();
    for s in eject {
        throw(e, p.as_dvec3() + DVec3::new(0.5 + side.x * 0.25, 0.7, 0.5 + side.z * 0.25), DVec3::new(side.x * 0.08, 0.25, side.z * 0.08), s);
    }
}

/// 盛饭：不用容器的直接进出口；有容器的用容器格里的。
fn serve(e: &mut Edits, p: IVec3) {
    let Some(meal) = e.entity(p).items[6].clone() else { return };
    let vessel = data::<Pot>(e, p).vessel.clone();
    let be = e.entity(p);
    let free = room(be.items[8].clone(), &meal);
    let n = if vessel.is_empty() && rules().remainder(meal.id).is_none() {
        meal.count.min(free)
    } else if let Some(c) = be.items[7].clone().filter(|c| !vessel.is_empty() && c.name() == vessel) {
        let n = meal.count.min(c.count).min(free);
        be.items[7] = c.with(c.count - n);
        n
    } else {
        0
    };
    if n > 0 {
        be.items[8] = Some(Stack { count: be.items[8].clone().map_or(0, |o| o.count) + n, ..meal.clone() });
        be.items[6] = meal.with(meal.count - n);
        e.analog_changed(p);
    }
}

// ---------------- 平底锅 ----------------

pub fn use_skillet(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Did {
    let on_it = c.edits().entity(p).items[0].clone();
    let Some(s) = held(c) else {
        if on_it.is_some() {
            c.edits().entity(p).items[0] = None;
            if !c.creative() {
                c.set_held(on_it);
            }
        }
        return Did::Success;
    };
    let Some((_, time)) = rules().campfire_cook(s.id) else { return Did::TryEmptyHand };
    if on_it.is_some() || on(id, "waterlogged") {
        return Did::Pass;
    }
    let e = c.edits();
    e.entity(p).items[0] = Some(s);
    let k = data::<Skillet>(e, p);
    (k.time, k.need) = (0, skillet_time(time));
    if heated(&|q| e.get(q), p) {
        sound(e, p, "farmersdelight:block.skillet.add_food", 0.8, 1.0);
    }
    sound(e, p, "block.lantern.place", 0.7, 1.0);
    if !c.creative() {
        c.set_held(None);
    }
    Did::Success
}

/// SkilletBlockEntity.cookingTick。
pub fn tick_skillet(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let e = c.edits();
    let Some(s) = e.entity(p).items[0].clone() else {
        data::<Skillet>(e, p).time = 0;
        return;
    };
    if on(id, "waterlogged") {
        e.entity(p).items[0] = None;
        return e.pop(p, s);
    }
    let hot = heated(&|q| e.get(q), p);
    let k = data::<Skillet>(e, p);
    if !hot {
        k.time = k.time.saturating_sub(2).min(k.need);
        return;
    }
    let done = rules().campfire_cook(s.id);
    if k.need == 0 {
        k.need = done.clone().map_or(600, |o| skillet_time(o.1));
    }
    k.time += 1;
    if k.time < k.need {
        return;
    }
    k.time = 0;
    if let Some((out, _)) = done {
        e.entity(p).items[0] = s.with(s.count - 1);
        let side = vec(cw(facing_of(id))).as_dvec3();
        throw(e, p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5), DVec3::new(side.x * 0.08, 0.25, side.z * 0.08), out);
    }
}

// ---------------- 砧板 ----------------

/// CuttingBoardBlock.useItemOn，加上潜行插工具的 ToolCarvingEvent。
pub fn use_board(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Did {
    let carved = data::<Board>(c.edits(), p).carved;
    let on_it = c.edits().entity(p).items[0].clone();
    let Some(s) = held(c) else {
        if offhand(c) {
            return Did::Pass;
        }
        if let Some(t) = on_it {
            c.edits().entity(p).items[0] = None;
            data::<Board>(c.edits(), p).carved = false;
            if !c.creative() {
                c.give(t);
            }
            sound(c.edits(), p, "farmersdelight:block.cutting_board.remove_item", 0.25, 0.5);
        }
        return Did::Success;
    };
    // 潜行把工具插在板上当摆设
    if shift(c) && on_it.is_none() && s.durability() > 0 && s.max() == 1 {
        c.edits().entity(p).items[0] = Some(s);
        data::<Board>(c.edits(), p).carved = true;
        if !c.creative() {
            c.set_held(None);
        }
        sound(c.edits(), p, "farmersdelight:block.cutting_board.carve_tool", 1.0, 0.8);
        return Did::Success;
    }
    if carved {
        return Did::Consume;
    }
    let recipe = on_it.clone().and_then(|t| cutting(t, s.clone()));
    let fits = on_it.clone().map_or(s.max(), |t| if t.same(&s) { t.max().saturating_sub(t.count) } else { 0 }).min(s.count);
    if recipe.is_none() && fits > 0 {
        c.edits().entity(p).items[0] = Some(Stack { count: on_it.map_or(0, |t| t.count) + fits, ..s.clone() });
        if !c.creative() {
            c.set_held(s.with(s.count - fits));
        }
        sound(c.edits(), p, "farmersdelight:block.cutting_board.place_item", 1.0, 0.8);
        return Did::Success;
    }
    let (Some(t), Some(r)) = (on_it, recipe) else {
        say(c, "block.farmersdelight.cutting_board.invalid_tool");
        return Did::Consume;
    };
    let side = vec(ccw(facing_of(id))).as_dvec3();
    for (out, chance) in &r.out {
        let n = (0..out.count).filter(|_| c.random_float() <= *chance).count() as u8;
        if let Some(out) = out.with(n) {
            throw(c.edits(), p.as_dvec3() + DVec3::new(0.5 + side.x * 0.2, 0.2, 0.5 + side.z * 0.2), DVec3::new(side.x * 0.2, 0.0, side.z * 0.2), out);
        }
    }
    c.hurt_held(1);
    let e = c.edits();
    e.lv.events.push(Event::Bits { id: t.id, pos: p.as_dvec3() + DVec3::new(0.5, 0.2, 0.5), count: 5 });
    match &r.sound {
        Some(n) => e.lv.sound(p, n.clone(), 1.0, 1.0),
        None if shears(Some(s.clone())) => sound(e, p, "entity.sheep.shear", 1.0, 1.0),
        None if knife(Some(s)) => sound(e, p, "farmersdelight:block.cutting_board.knife_cut", 0.8, 1.0),
        None => {
            let n = reg().as_block(t.id).map_or_else(|| "block.wood.break".to_owned(), |b| b.sounds[0].to_string());
            e.lv.sound(p, n, 1.0, 0.8);
        }
    }
    let left = t.with(t.count - 1);
    e.entity(p).items[0] = left.clone();
    // 还剩几个；切完了把上一次的话清掉
    let text = match left {
        Some(s) => Text::translatable("block.farmersdelight.cutting_board.remaining_items", &[&s.count.to_string()]),
        None => Text::Literal(String::new()),
    };
    c.cmd(Cmd::Overlay(text));
    Did::Success
}

// ---------------- 篮子 ----------------

/// BasketBlockEntity.pushItemsTick：每 8 刻从开口那边收一件掉落物。
pub fn tick_basket(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let e = c.edits();
    let b = data::<Basket>(e, p);
    if b.cool > 1 {
        b.cool -= 1;
        return;
    }
    b.cool = 0;
    if !on(id, "enabled") || e.entity(p).items.iter().all(|s| s.clone().is_some_and(|s| s.count >= s.max())) {
        return;
    }
    // 收的范围：自己这格加开口那边一格
    let f = vec(facing_of(id)).as_dvec3();
    let area = Aabb::new(p.as_dvec3() + f.min(DVec3::ZERO), p.as_dvec3() + DVec3::ONE + f.max(DVec3::ZERO));
    for k in 0..e.lv.loose.len() {
        let l = e.lv.loose[k].clone();
        let Some(s) = l.stack.filter(|_| Aabb::at_feet(l.pos, 0.125, 0.25).intersects(&area)) else { continue };
        // 先叠到同类上，再找空格
        let mut left = s.count;
        for empty in [false, true] {
            for slot in e.entity(p).items.iter_mut().filter(|d| d.is_none() == empty) {
                if left > 0 {
                    left = put(slot, Stack { count: left, ..s.clone() });
                }
            }
        }
        if left < s.count {
            e.lv.loose[k].stack = s.with(left);
            e.analog_changed(p);
            if left == 0 {
                data::<Basket>(e, p).cool = 8;
                return;
            }
        }
    }
}

/// 是不是给砧板平放的（`#farmersdelight:flat_on_cutting_board`）。
pub fn lies_flat(s: &Stack) -> bool {
    item_tag(s, "farmersdelight:flat_on_cutting_board")
}

/// 截图、测试里直接摆一口锅。
pub fn fill(e: &mut Edits, p: IVec3, items: &[(usize, Slot)], pot: Option<Pot>) {
    for (i, s) in items {
        e.entity(p).items[*i] = s.clone();
    }
    if let Some(pot) = pot {
        e.entity(p).extra = Extra::new(pot);
    }
}
