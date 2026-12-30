//! 炉灶、炒锅、油壶、搪瓷盆，和一口一口吃的菜。

use modapi::dir::*;
use modapi::{BlockCtx, BlockId, DVec3, HandlerCtx, HandlerView, IVec3, InteractionResult, ItemHandler, Slot, Stack, command::Text, rules};

use crate::addon::{self, addon};
use crate::blocks::{K, kind, nine};
use crate::hand::*;
use crate::recipes;
use crate::table::{block_name, st};

const PASS: InteractionResult = InteractionResult::Pass;
const DONE: InteractionResult = InteractionResult::Success;

// ---- 炉灶 ----

/// `StoveBlock.useItemOn`：打火石点着，铲子灭火（厨房铲上的油顺手没了）。
pub fn use_stove(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let Some(s) = held(c) else { return InteractionResult::TryEmptyHand };
    let lit = on(id, "lit");
    if !lit && is(Some(s.clone()), "kaleidoscope_cookery:lit_stove") {
        c.set(p, withb(id, "lit", true));
        let pitch = c.random_float() * 0.4 + 0.8;
        if s.name() == "fire_charge" {
            sound(c, p, "item.firecharge.use", 1.0, pitch);
            spend(c, 1);
        } else {
            sound(c, p, "item.flintandsteel.use", 1.0, pitch);
            c.hurt_held(1);
        }
        return DONE;
    }
    if lit && is(Some(s.clone()), "kaleidoscope_cookery:extinguish_stove") {
        if oily(&s) {
            c.set_held(Some(oil_shovel(s, false)));
        }
        c.set(p, withb(id, "lit", false));
        let pitch = 2.6 + spread(c) * 0.8;
        sound(c, p, "block.fire.extinguish", 0.5, pitch);
        c.hurt_held(1);
        return DONE;
    }
    InteractionResult::TryEmptyHand
}

/// 淋着雨就灭。
pub fn rain_on_stove(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if on(id, "lit") && c.is_raining_at(p + vec(UP)) {
        c.set(p, withb(id, "lit", false));
        sound(c, p, "block.fire.extinguish", 1.0, 1.0);
    }
}

// ---- 厨房铲上的油 ----

const SHOVEL_OIL: &str = "kaleidoscope_cookery:has_oil";

/// 厨房铲蘸着油。
pub fn oily(s: &Stack) -> bool {
    s.name() == "kaleidoscope_cookery:kitchen_shovel" && note::<bool>(s, SHOVEL_OIL).unwrap_or(false)
}

pub fn oil_shovel(s: Stack, oil: bool) -> Stack {
    with_note(s, SHOVEL_OIL, oil.then_some(&true))
}

// ---- 油壶 ----
// 方块实体：data[0] 几份油，data[1] 哪种油（0 动物油，别的归烧烤）。

const POT_OIL: &str = "kaleidoscope_cookery:oil";

/// 油壶物品里的 (几份, 哪种油)。
pub fn oil_of(s: &Stack) -> (u16, u8) {
    note(s, POT_OIL).unwrap_or_default()
}

pub fn oil_pot(s: Stack, n: u16, ty: u8) -> Stack {
    with_note(s, POT_OIL, (n > 0).then_some(&(n, ty)))
}

pub fn set_oil_type(c: &mut BlockCtx, p: IVec3, ty: u8) {
    let b = be(c, p);
    b.data[1] = ty as u16;
    b.data[0] = b.data[0].min(addon::oil_cap(ty));
    let id = c.get(p);
    c.set(p, with(id, "grilling_oil", addon::OILS[ty as usize & 3]));
}

pub fn set_oil(c: &mut BlockCtx, p: IVec3, n: u16) {
    let ty = be(c, p).data[1] as u8;
    let n = n.min(addon::oil_cap(ty));
    be(c, p).data[0] = n;
    let id = c.get(p);
    c.set(p, withb(id, "has_oil", n > 0));
    c.edits().analog_changed(p);
}

/// 放下去连油一起。
pub fn oil_pot_placed(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    let (n, ty) = oil_of(s);
    set_oil_type(c, p, ty);
    set_oil(c, p, n);
}

/// `OilPotBlock.useItemOn`：空手一次倒出最多一组油，拿油往里灌（满 256）。
pub fn use_oil_pot(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let [have, ty, ..] = be(c, p).data;
    let s = held(c);
    if let Some(r) = addon().and_then(|a| (a.use_oil_pot)(c, p, have, ty as u8)) {
        return r;
    }
    match s {
        None if have > 0 => {
            let n = have.min(64);
            c.set_held(st("oil", n as u8));
            set_oil(c, p, have - n);
            let pitch = c.random_float() * 0.2 + 0.8;
            sound(c, p, "block.lantern.hit", 1.0, pitch);
            DONE
        }
        Some(s) if s.name() == "kaleidoscope_cookery:oil" && have < 256 => {
            let n = (256 - have).min(s.count as u16);
            set_oil(c, p, have + n);
            spend(c, n as u8);
            let pitch = c.random_float() * 0.2 + 0.4;
            sound(c, p, "block.lantern.hit", 1.0, pitch);
            DONE
        }
        _ => PASS,
    }
}

/// `OilPotHandler`：漏斗往里灌动物油、往外抽；装着别的油时不接。
pub struct OilHopper;

impl ItemHandler for OilHopper {
    fn size(&self, _: &HandlerView) -> usize {
        1
    }

    fn get(&self, v: &HandlerView, _: usize) -> Slot {
        let [have, ty, ..] = v.numbers();
        if have == 0 || ty != 0 { None } else { st("oil", have.min(64) as u8) }
    }

    fn capacity(&self, _: &HandlerView, _: usize, _: Option<&Stack>) -> u32 {
        256
    }

    fn is_valid(&self, v: &HandlerView, _: usize, s: &Stack) -> bool {
        v.numbers()[1] == 0 && s.name() == "kaleidoscope_cookery:oil"
    }

    fn insert(&self, h: &mut HandlerCtx, i: usize, s: &Stack, n: u32) -> u32 {
        if !self.is_valid(&h.view(), i, s) {
            return 0;
        }
        let p = h.pos;
        let have = h.view().numbers()[0];
        let n = n.min(256u32.saturating_sub(have as u32)) as u16;
        if n > 0 {
            set_oil(&mut h.level(), p, have + n);
        }
        n as u32
    }

    fn extract(&self, h: &mut HandlerCtx, i: usize, s: &Stack, n: u32) -> u32 {
        if !self.is_valid(&h.view(), i, s) {
            return 0;
        }
        let p = h.pos;
        let have = h.view().numbers()[0];
        let n = n.min(have as u32) as u16;
        if n > 0 {
            set_oil(&mut h.level(), p, have - n);
        }
        n as u32
    }
}

// ---- 搪瓷盆 ----

/// `EnamelBasinBlock.useItemOn`：木棍敲着响；揭盖、盖上；灌油（满 32）；厨房铲蘸一下油，或者把铲上的油刮回去。
pub fn use_basin(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let oil = num(id, "oil_count");
    let h = held(c);
    if name_of(h.clone()) == "stick" {
        let pitch = 0.6 + c.random_float() * 0.2;
        sound(c, p, "block.lantern.break", 2.0, pitch);
        return DONE;
    }
    if on(id, "has_lid") {
        sound(c, p, "block.lantern.break", 0.8, 0.8);
        c.set(p, withb(id, "has_lid", false));
        return DONE;
    }
    let Some(s) = h else {
        sound(c, p, "block.lantern.break", 0.8, 0.4);
        c.set(p, withb(id, "has_lid", true));
        return DONE;
    };
    if s.name() == "kaleidoscope_cookery:oil" {
        if oil < 32 {
            let n = (32 - oil).min(s.count as u32);
            sound(c, p, "block.honey_block.break", 0.8, 0.8);
            c.set_held(s.with(s.count - n as u8));
            c.set(p, set_num(id, "oil_count", oil + n));
            c.edits().analog_changed(p);
        }
        return DONE;
    }
    if s.name() != "kaleidoscope_cookery:kitchen_shovel" {
        return InteractionResult::TryEmptyHand;
    }
    let dipped = oily(&s);
    if dipped && oil < 32 || !dipped && oil > 0 {
        sound(c, p, "block.honey_block.break", 0.8, if dipped { 0.8 } else { 1.2 });
        c.set_held(Some(oil_shovel(s, !dipped)));
        c.set(p, set_num(id, "oil_count", if dipped { oil + 1 } else { oil - 1 }));
        c.edits().analog_changed(p);
    }
    DONE
}

// ---- 摆着吃的菜 ----

/// `FoodBiteBlock.eat`：吃一口；吃光了再点一下收盘子（掉碗等）。3×3 的都按中间那格算。
pub fn bite(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let (x, z) = if kind(id) == K::Bite9 { nine(id) } else { (0, 0) };
    let at = p - IVec3::new(x, 0, z);
    let id = c.get(at);
    if !matches!(kind(id), K::Bite | K::Bite2 | K::Bite9) {
        return PASS;
    }
    let bites = num(id, "bites");
    if bites >= max_num(id, "bites") {
        // 旁边几格跟着形状更新没掉（不掉东西）
        c.destroy_block(at, true);
        return DONE;
    }
    let Some(b) = block_name(id).and_then(crate::table::bite_of) else { return PASS };
    if !munch(c, b.0, b.1, b.2) {
        return PASS;
    }
    for x in crate::items::affect(&b.3, &mut || c.random_float()) {
        c.cmd(x);
    }
    let pitch = c.random_float() * 0.1 + 0.9;
    sound(c, at, "entity.generic.eat", 0.5, pitch);
    c.set(at, set_num(id, "bites", bites + 1));
    DONE
}

// ---- 炒锅 ----
// 物品 0..9 下的料、9 炒好的菜；data[0] 状态（0 下料、1 炒、2 好了、3 糊了），data[1] 倒计时，data[2] 还要翻几下，
// data[3] 刷的什么油（0 没刷、1 动物油，别的归烧烤）；`Home::vessel` 盛菜用的东西（空 = 用锅铲）。

const PUT: u16 = 1200;
const READY: u16 = 800;
const BURNT: u16 = 400;
/// 下料的格数。
pub const INS: usize = 9;

fn vapour(c: &mut BlockCtx, p: IVec3, spread: f64, n: u32) {
    steam(c, p.as_dvec3() + DVec3::new(0.5, 0.25, 0.5), DVec3::splat(spread), n);
}

fn smoke(c: &mut BlockCtx, p: IVec3, n: u32) {
    c.puff("smoke", p.as_dvec3() + DVec3::new(0.5, 0.25, 0.5), DVec3::splat(0.33), n);
}

fn fizz(c: &mut BlockCtx, p: IVec3) {
    let pitch = spread(c) * 0.8;
    sound(c, p, "block.fire.extinguish", 1.0, pitch);
}

/// 锅里放着料。
pub fn has_ingredients(c: &mut BlockCtx, p: IVec3) -> bool {
    be(c, p).items[..INS].iter().any(Option::is_some)
}

/// 锅里的料，按格子的次序。
pub fn ingredients(c: &mut BlockCtx, p: IVec3) -> Vec<Stack> {
    be(c, p).items[..INS].iter().flatten().cloned().collect()
}

pub fn suspicious() -> Stack {
    st("suspicious_stir_fry", 1).expect("自己的物品")
}

/// 这些料炒出来的：(成品, 盛在什么里, 几刻, 翻几下)。
pub fn pot_result(have: &[BlockId]) -> (Stack, String, u16, u16) {
    let found = recipes::pot(have).and_then(|r| Some((r, r.out()?)));
    match found {
        Some((r, out)) => (out, r.carrier.flatten().map_or(String::new(), |i| Stack::new(i, 1).name().into()), r.time.unwrap_or(200), r.count.unwrap_or(3)),
        None => (suspicious(), "bowl".into(), 200, 0),
    }
}

pub fn pot_reset(c: &mut BlockCtx, p: IVec3) {
    let b = be(c, p);
    b.items.fill(None);
    (b.data, b.total) = ([0; 4], [0; 4]);
    let h = home(c, p);
    h.vessel.clear();
    h.season.clear();
    let id = c.get(p);
    c.set(p, withb(withb(id, "has_oil", false), "show_oil", false));
}

fn pot_start(c: &mut BlockCtx, p: IVec3) {
    let have: Vec<BlockId> = ingredients(c, p).iter().map(|s| s.id).collect();
    let (out, vessel, time, stir) = pot_result(&have);
    let b = be(c, p);
    b.items[INS] = Some(out);
    (b.data[0], b.data[1], b.data[2]) = (1, time, stir);
    home(c, p).vessel = vessel;
}

pub fn tick_pot(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if !on(id, "has_oil") || !hot(&c.view(), p) {
        return;
    }
    let [status, mut tick, stir, _] = be(c, p).data;
    if tick > 0 {
        tick -= 1;
        be(c, p).data[1] = tick;
        if tick % 20 == 0 {
            let (v, pitch) = (0.5 + c.random_float() / 0.5, 0.8 + c.random_float() / 0.5);
            sound(c, p, "block.fire.ambient", v, pitch);
        }
    }
    match status {
        0 => {
            if tick % 10 == 0 {
                vapour(c, p, 0.2, 1);
            }
            if tick == 0 {
                if has_ingredients(c, p) {
                    pot_start(c, p);
                } else {
                    pot_reset(c, p);
                    fizz(c, p);
                    vapour(c, p, 0.33, 8);
                }
            }
        }
        1 if tick == 0 => {
            fizz(c, p);
            let b = be(c, p);
            (b.data[0], b.data[1]) = (2, READY);
            if stir > 0 {
                // 没翻够：炒成可疑的菜
                b.items[INS] = Some(suspicious());
                home(c, p).vessel = "bowl".into();
            }
            let id = c.get(p);
            c.set(p, withb(id, "show_oil", false));
        }
        2 => {
            if tick % 10 == 0 {
                vapour(c, p, 0.1, 1);
            }
            if tick == 0 {
                let b = be(c, p);
                (b.data[0], b.data[1]) = (3, BURNT);
            }
        }
        3 => {
            if tick % 2 == 0 {
                smoke(c, p, 10u32.saturating_sub(tick as u32 / 5).max(1));
            }
            if tick == 0 {
                pot_reset(c, p);
                fizz(c, p);
                smoke(c, p, 8);
                let n = 1 + c.random(3) as u8;
                if let Some(s) = Stack::named("charcoal", n) {
                    c.drop(p, s);
                }
            }
        }
        _ => {}
    }
}

/// 从锅里拿回最后放的一样料：要容器的得拿着容器。Some(拿到了没有)，锅是空的返回 None。
pub fn take_back(c: &mut BlockCtx, p: IVec3) -> Option<bool> {
    let h = held(c);
    if h.is_some() && !is(h.clone(), "kaleidoscope_cookery:ingredient_container") {
        return None;
    }
    let i = be(c, p).items[..INS].iter().rposition(Option::is_some)?;
    let s = be(c, p).items[i].clone()?;
    match rules().remainder(s.id) {
        Some(need) if h.is_some_and(|x| x.id == need.id) => spend(c, 1),
        Some(need) => {
            say(c, "tip.kaleidoscope_cookery.kitchen.remove_ingredient.need_container", vec![title(need.id)]);
            return Some(false);
        }
        None => {}
    }
    be(c, p).items[i] = None;
    c.give(s);
    Some(true)
}

/// 往锅里放一样料，放不下返回 false。
pub fn put_in(c: &mut BlockCtx, p: IVec3, s: Stack) -> bool {
    if is(Some(s.clone()), "kaleidoscope_cookery:ingredient_blocklist") {
        return false;
    }
    let Some(i) = be(c, p).items[..INS].iter().position(Option::is_none) else { return false };
    be(c, p).items[i] = s.with(1);
    if let Some(left) = rules().remainder(s.id) {
        c.give(left);
    }
    spend(c, 1);
    true
}

/// `PotBlock.useItemOn`。
pub fn use_pot(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if let Some(r) = addon().and_then(|a| (a.season)(c, p)) {
        return r;
    }
    let h = held(c);
    let shovel = is(h.clone(), "kaleidoscope_cookery:kitchen_shovel");
    let hot = hot(&c.view(), p);
    let status = be(c, p).data[0];
    // 取料：空手，或拿着碗、桶、瓶子
    if status == 0 && take_back(c, p) == Some(true) {
        if hot {
            scald(c);
        }
        return DONE;
    }
    if matches!(status, 2 | 3) && serve(c, p, status == 2, shovel, hot) {
        return DONE;
    }
    if !hot {
        say(c, "tip.kaleidoscope_cookery.pot.need_lit_stove", vec![]);
        return DONE;
    }
    if !on(id, "has_oil") {
        if !pour_oil(c, p, id) {
            say(c, "tip.kaleidoscope_cookery.pot.need_oil", vec![]);
        }
        return DONE;
    }
    if shovel {
        if c.random_float() < 0.25 {
            c.hurt_held(1);
            if held(c).is_none() {
                let pitch = 0.8 + c.random_float() * 0.4;
                sound(c, p, "entity.item.break", 0.8, pitch);
            }
        }
        vapour(c, p, 0.33, 1);
        let [status, _, stir, _] = be(c, p).data;
        if status == 0 && has_ingredients(c, p) {
            pot_start(c, p);
        } else if status == 1 && stir > 0 {
            be(c, p).data[2] -= 1;
        }
        let pitch = 1.0 + spread(c) * 0.8;
        sound(c, p, "block.fire.extinguish", 0.5, pitch);
        return DONE;
    }
    match h {
        Some(s) if status == 0 && put_in(c, p, s.clone()) => {
            sound(c, p, "block.lantern.place", 1.0, 0.5);
            DONE
        }
        _ => InteractionResult::TryEmptyHand,
    }
}

/// `KitchenShovelItem.onItemUseFirst`：潜行拿铲子点炒好的锅，不用容器的菜直接盛走。盛出来的交回去由物品给人：
/// 物品自己的 `use_on` 里 `BlockCtx::give`、`shift` 这些不管用。
pub fn scoop(c: &mut BlockCtx, p: IVec3) -> Option<Stack> {
    if kind(c.get(p)) != K::Pot || be(c, p).data[0] != 2 || !home(c, p).vessel.is_empty() {
        return None;
    }
    let mut out = be(c, p).items[INS].clone()?;
    let oil = be(c, p).data[3];
    if let Some(a) = addon() {
        out = (a.serve)(c, p, out, Some(oil as u8));
    }
    pot_reset(c, p);
    Some(out)
}

/// 盛菜，盛出来了返回 true。
fn serve(c: &mut BlockCtx, p: IVec3, good: bool, shovel: bool, hot: bool) -> bool {
    let out = if good { be(c, p).items[INS].clone() } else { st("dark_cuisine", 1) };
    let Some(mut out) = out else { return false };
    let oil = be(c, p).data[3];
    if good && let Some(a) = addon() {
        out = (a.serve)(c, p, out, Some(oil as u8));
    }
    let vessel = home(c, p).vessel.clone();
    let h = held(c);
    if vessel.is_empty() {
        if shovel && shift(c) {
            c.give(out);
            pot_reset(c, p);
            return true;
        }
        if !shovel {
            if hot {
                scald(c);
            }
            say(c, "tip.kaleidoscope_cookery.pot.need_kitchen_shovel", vec![]);
        }
        return false;
    }
    if let Some(s) = h.filter(|s| s.name() == vessel) {
        if s.count < out.count && !c.creative() {
            say(c, "tip.kaleidoscope_cookery.pot.carrier_count_not_enough", vec![Text::literal(out.count.to_string()), title(s.id)]);
            return false;
        }
        spend(c, out.count);
        c.give(out);
        pot_reset(c, p);
        return true;
    }
    if !shovel {
        if hot {
            scald(c);
        }
        if let Some(s) = Stack::named(&vessel, 1) {
            say(c, "tip.kaleidoscope_cookery.pot.need_carrier", vec![title(s.id)]);
        }
    }
    false
}

/// 刷油：一块油、蘸着油的铲子、装着油的油壶。
fn pour_oil(c: &mut BlockCtx, p: IVec3, id: BlockId) -> bool {
    let Some(s) = held(c) else { return false };
    let (n, kind) = if s.name() == "kaleidoscope_cookery:oil_pot" { oil_of(&s) } else { (0, 0) };
    let mut ty = 0;
    if is(Some(s.clone()), "kaleidoscope_cookery:oil") {
        spend(c, 1);
    } else if oily(&s) {
        c.set_held(Some(oil_shovel(s, false)));
    } else if n > 0 {
        c.set_held(Some(oil_pot(s, n - 1, kind)));
        ty = kind;
    } else {
        return false;
    }
    let b = be(c, p);
    (b.data[1], b.data[3]) = (PUT, ty as u16 + 1);
    c.set(p, withb(withb(id, "has_oil", true), "show_oil", true));
    fizz(c, p);
    c.puff("smoke", p.as_dvec3() + DVec3::new(0.5, 0.4, 0.5), DVec3::splat(0.33), 10);
    true
}
