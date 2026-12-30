//! 绞肉机（GrinderBlock、GrinderBlockEntity）：三格是料（最多 8 个）、刀头、肠衣。装上刀头，放料，空手一下下摇，够了从出口掉成品。

use modapi::building::sim::level::Event;
use modapi::dir::*;
use modapi::{BlockCtx, BlockEntityData, BlockId, DVec3, Extra, IVec3, InteractionResult, Slot, Stack, Tag, item_tag};

use crate::table::{grind, is_own, recipes};

/// 摇到哪了。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mill {
    /// 摇了几下、要摇几下、一次用几个料。
    pub grinds: u16,
    pub max: u16,
    pub used: u8,
    /// 装的是灌肠头，要有肠衣才出。
    pub extruder: bool,
    /// 第几条配方 + 1，0 = 没有。
    pub recipe: u16,
}

impl BlockEntityData for Mill {
    fn load_additional(&mut self, t: &Tag) {
        let n = |k: &str| t.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as u16;
        *self = Mill { grinds: n("grinds"), max: n("max"), used: n("used") as u8, extruder: n("extruder") != 0, recipe: n("recipe") };
    }

    fn save_additional(&self, out: &mut Tag) {
        for (k, v) in [("grinds", self.grinds), ("max", self.max), ("used", self.used as u16), ("extruder", self.extruder as u16), ("recipe", self.recipe)] {
            out.insert(k.into(), v.into());
        }
    }
}

const INPUT: usize = 0;
const TIP: usize = 1;
const CASING: usize = 2;

fn item<'a>(c: &'a mut BlockCtx<'_, '_>, p: IVec3, i: usize) -> &'a mut Slot {
    &mut c.edits().entity(p).items[i]
}

fn mill<'a>(c: &'a mut BlockCtx<'_, '_>, p: IVec3) -> &'a mut Mill {
    let x = &mut c.edits().entity(p).extra;
    if x.get::<Mill>().is_none() {
        *x = Extra::new(Mill::default());
    }
    x.get_mut().expect("刚放进去")
}

/// useItemOn：潜行拿东西出来；手里有东西就放进去；空手摇一下。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId, shift: bool) -> InteractionResult {
    if shift {
        // extractItem：先料，再肠衣，最后刀头
        for k in [INPUT, CASING, TIP] {
            if let Some(s) = item(c, p, k).take() {
                *mill(c, p) = Mill::default();
                c.give(s);
                break;
            }
        }
        return InteractionResult::Success;
    }
    match c.held().and_then(|h| h.1) {
        Some(s) => {
            let left = insert(c, p, s);
            c.set_held(left);
            InteractionResult::Success
        }
        None => turn(c, p, id),
    }
}

/// insertItem：挨个格子试，放进第一个空着又收得下的，返回剩下的。
fn insert(c: &mut BlockCtx, p: IVec3, s: Stack) -> Slot {
    let tip = item(c, p, TIP).clone();
    if item(c, p, INPUT).is_none() && grind(Some(s.clone()), tip.clone()).is_some() {
        return feed(c, p, s);
    }
    let slot = if tip.is_none() && item_tag(&s, "butchercraft:grinder_attachment") {
        TIP
    } else if item(c, p, CASING).is_none() && is_own(tip, "extruder_tip") && item_tag(&s, "butchercraft:sausage_casing") {
        CASING
    } else {
        return Some(s);
    };
    *item(c, p, slot) = s.with(1);
    s.with(s.count - 1)
}

/// 放料并照配方算好要摇几下（setupRecipe）；对不上的、放不下的还回来。
fn feed(c: &mut BlockCtx, p: IVec3, s: Stack) -> Slot {
    let tip = item(c, p, TIP).clone();
    let Some(i) = grind(Some(s.clone()), tip.clone()) else { return Some(s) };
    let r = &recipes().grinder[i];
    let k = s.count.min(8);
    *item(c, p, INPUT) = s.with(k);
    *mill(c, p) = Mill { grinds: 0, max: r.grinds, used: r.count, extruder: is_own(tip, "extruder_tip"), recipe: i as u16 + 1 };
    s.with(s.count - k)
}

/// grind：没摇够就摇一下；够了出东西，剩下的料再放回去。
fn turn(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let m = mill(c, p).clone();
    let (input, casing) = (item(c, p, INPUT).clone(), item(c, p, CASING).clone());
    let (Some(input), Some(recipe)) = (input, (m.recipe as usize).checked_sub(1).and_then(|i| recipes().grinder.get(i))) else { return InteractionResult::Pass };
    if m.extruder && casing.is_none() || input.count < m.used {
        return InteractionResult::Pass;
    }
    if m.grinds < m.max {
        mill(c, p).grinds += 1;
        let count = 1 + c.random(4) as u32;
        c.edits().lv.events.push(Event::Bits { id: input.id, pos: p.as_dvec3() + DVec3::new(0.5, 0.25, 0.25), count });
        c.sound_at(p.as_dvec3() + 0.5, "block.grindstone.use", 1.0, 1.0);
        return InteractionResult::Success;
    }
    for _ in 0..casing.map_or(1, |s| s.count) {
        drop(c, p, id, recipe.out.clone());
    }
    *item(c, p, INPUT) = None;
    *item(c, p, CASING) = None;
    *mill(c, p) = Mill::default();
    if let Some(rest) = input.with(input.count - m.used).and_then(|s| feed(c, p, s)) {
        drop(c, p, id, rest);
    }
    InteractionResult::Success
}

/// dropLoot：按朝向从出口掉出来。
fn drop(c: &mut BlockCtx, p: IVec3, id: BlockId, stack: Stack) {
    let o = p.as_dvec3();
    let (pos, vel) = match facing_of(id) {
        N => (o + DVec3::X, DVec3::ZERO),
        S => (o + DVec3::new(0.5, 0.0, 1.25), DVec3::new(0.0, 0.0, 0.1)),
        E => (o + DVec3::Z, DVec3::ZERO),
        _ => (o - DVec3::Z, DVec3::ZERO),
    };
    c.edits().lv.events.push(Event::Throw { pos, vel, stack });
}
