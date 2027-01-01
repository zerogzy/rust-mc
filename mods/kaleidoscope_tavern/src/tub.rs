//! 压榨桶（PressingTubBlock）：放葡萄、浆果，跳上去踩出果汁，拿桶舀。

use modapi::building::sim::level::Event;
use modapi::dir::*;
use modapi::{BlockCtx, BlockId, DVec3, IVec3, InteractionResult, Stack};
use modapi::building::sim::place::Edits;
use serde::{Deserialize, Serialize};

use crate::hand::*;
use crate::table::{BUCKETS, bucket_sound, recipes, st};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tub {
    /// 满了是 1000。
    pub amount: u16,
    /// 液体种类，见 `table::FLUIDS`。
    pub kind: u16,
}

saved!(Tub);

const FULL: u16 = 1000;

/// useItemOn：空手拿出 1 个（潜行 64 个）；拿着桶舀 1000；不然放进去。
pub fn used(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    let shift = shift(c);
    let hand = held(c);
    let e = c.edits();
    let have = e.entity(p).items[0].clone();
    let Some(s) = hand else {
        let Some(t) = have else { return Pass };
        let k = if shift { 64 } else { 1 }.min(t.count);
        e.entity(p).items[0] = t.with(t.count - k);
        noise(e, p, "entity.item_frame.remove_item");
        if let Some(t) = t.with(k) {
            c.give(t);
        }
        return Success;
    };
    // getResult：满 1000 才能舀（FluidUtils.fillItem 只认空桶）
    let v = data::<Tub>(e, p);
    if v.amount >= FULL && s.name() == "bucket" && v.kind != 0 {
        let t = v.kind;
        v.amount -= FULL;
        if v.amount == 0 {
            v.kind = 0;
        }
        e.lv.sound(p, bucket_sound(t, true), 1.0, 1.0);
        spend(c);
        if let Some(b) = Stack::named(BUCKETS[t as usize - 1], 1) {
            c.give(b);
        }
        return Success;
    }
    // addIngredient：一格最多放到物品自己的上限
    if have.clone().is_some_and(|x| !x.same(&s)) {
        return Pass;
    }
    let n = have.map_or(0, |x| x.count);
    let put = s.max().saturating_sub(n).min(s.count);
    if put == 0 {
        return Pass;
    }
    e.entity(p).items[0] = s.with(n + put);
    noise(e, p, "entity.item_frame.add_item");
    c.set_held(s.with(s.count - put));
    Success
}

fn noise(e: &mut Edits, p: IVec3, name: &'static str) {
    let (v, pitch) = (0.5 + e.float(), e.float() * 0.7 + 0.6);
    e.lv.sound(p, name, v, pitch);
}

/// 踩一下以后怎样。
#[derive(Clone, Copy, PartialEq)]
enum Press {
    Good,
    Bad,
    /// 已经满了。
    Full,
}

/// fallOn → press：从 0.5 格以上摔上来踩一下；对得上配方就出果汁、少一个料。返回有没有踩出东西。
pub fn press(e: &mut Edits, p: IVec3, id: BlockId, distance: f64) -> bool {
    if on(id, "tilt") || distance < 0.5 {
        return false;
    }
    let at = p.as_dvec3() + 0.5;
    let s = e.entity(p).items[0].clone();
    let v = data::<Tub>(e, p).clone();
    let Some(s) = s else {
        effect(e, at, if v.amount > 0 { Press::Good } else { Press::Bad }, None);
        return false;
    };
    let Some(r) = recipes().tub.iter().find(|r| r.ins.contains(&s.id)).filter(|r| v.amount == 0 || v.kind == r.fluid) else {
        effect(e, at, Press::Bad, Some(s));
        spill(e, p);
        return false;
    };
    if v.amount >= FULL {
        effect(e, at, Press::Full, None);
        return false;
    }
    *data::<Tub>(e, p) = Tub { amount: (v.amount + r.amount).min(FULL), kind: r.fluid };
    e.entity(p).items[0] = s.with(s.count - 1);
    effect(e, at, Press::Good, Some(s));
    true
}

/// playSuccess / playFail / playFinishedPressEffect：成了是史莱姆落地声，不成是木头落地声，满了是蜂蜜块。
fn effect(e: &mut Edits, at: DVec3, k: Press, s: Option<Stack>) {
    let (v, pitch) = (0.5 + e.float(), e.float() * 0.3 + 0.7);
    let name = match k {
        Press::Good => "block.slime_block.fall",
        Press::Bad => "block.wood.fall",
        Press::Full => "block.honey_block.hit",
    };
    e.lv.sound(at.floor().as_ivec3(), name, v, pitch);
    match s.or_else(|| (k == Press::Bad).then(|| st("pressing_tub", 1)).flatten()) {
        Some(s) => e.lv.events.push(Event::Bits { id: s.id, pos: at, count: 10 }),
        None => e.lv.puff("rain", at, DVec3::new(0.25, 0.2, 0.25), 10),
    }
}

/// dropContents（PressingTubDropContentsOnNonJuiceable 默认开）：东西往八个方向撒出去。
fn spill(e: &mut Edits, p: IVec3) {
    let Some(s) = e.entity(p).items[0].take() else { return };
    let n = 8.min(s.count as usize);
    let k = std::f64::consts::FRAC_1_SQRT_2;
    let dirs = [(1.0, 0.0), (k, k), (0.0, 1.0), (-k, k), (-1.0, 0.0), (-k, -k), (0.0, -1.0), (k, -k)];
    let (each, rem) = (s.count as usize / n, s.count as usize % n);
    for (i, (dx, dz)) in dirs.iter().take(n).enumerate() {
        let pos = p.as_dvec3() + DVec3::new(0.5 + dx * 0.3, 0.5 + e.float() as f64 * 0.1, 0.5 + dz * 0.3);
        let vel = DVec3::new(dx * 0.15, 0.1, dz * 0.15);
        if let Some(stack) = s.with((each + (i < rem) as usize) as u8) {
            e.lv.events.push(Event::Throw { pos, vel, stack });
        }
    }
}

/// 点侧面就斜着靠上去，点上下面朝着人。
pub fn placement(id: BlockId, clicked: usize, look: usize) -> BlockId {
    let side = horizontal(clicked);
    withb(face(id, if side { clicked } else { opposite(look) }), "tilt", side)
}

