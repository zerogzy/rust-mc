//! 蒸笼（SteamerBlock / SteamerBlockEntity）：半个的 4 格，叠成整个 8 格，能一直往上叠。
//!
//! 物品 0..4 下层、4..8 上层；`Home::cooks[i]` = (蒸了多久, 要蒸多久)，蒸好了「要蒸多久」记成 `u16::MAX`；data[0] 是火力（0..4）。

use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, DVec3, IVec3, InteractionResult, Slot, Stack, Support, reg};

use crate::blocks::{K, kind};
use crate::crops::hollow;
use crate::hand::*;
use crate::recipes::{Tool, single};
use crate::table::st;

const DONE: InteractionResult = InteractionResult::Success;
const COOKED: u16 = u16::MAX;
/// 半个蒸笼几格。
pub const LAYER: usize = 4;

fn is_steamer(id: BlockId) -> bool {
    kind(id) == K::Steamer
}

/// `SteamerBlock.shouldHasBase`：下面是蒸笼不要锅架，是热源或者不实心要；底下空着要掉的也不要。
pub fn has_base(v: &BlockView, p: IVec3) -> bool {
    let b = v.get(p + vec(DOWN));
    if hollow(b) || is_steamer(b) {
        return false;
    }
    reg().block(b).has("lit") || tag(b, "kaleidoscope_cookery:heat_source_blocks_without_lit") || !floor(v, p)
}

fn cooks<'a>(c: &'a mut BlockCtx, p: IVec3) -> &'a mut Vec<[u16; 2]> {
    let list = &mut home(c, p).cooks;
    list.resize(2 * LAYER, [0; 2]);
    list
}

pub fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let half = on(id, "half");
    if c.game_time() % 5 == 0 {
        // updateLitLevel：下面有火 4 级，往上每层整蒸笼少一级，半个的不往上传
        let q = p + vec(DOWN);
        let below = c.get(q);
        if hot(&c.view(), p) {
            be(c, p).data[0] = 4;
        } else if is_steamer(below) {
            let lit = if on(below, "half") { 0 } else { be(c, q).data[0].saturating_sub(1) };
            be(c, p).data[0] = lit;
        }
        if cooks(c, p).iter().any(|x| x[1] == COOKED) && c.random_float() < 0.5 {
            let y = if half { 0.5 } else { 1.0 };
            steam(c, p.as_dvec3() + DVec3::new(0.5, y, 0.5), DVec3::new(0.8, 0.25, 0.8), 1);
        }
    }
    if be(c, p).data[0] == 0 {
        // cooldownTick：凉下来进度往回退
        for x in cooks(c, p).iter_mut().filter(|x| x[0] > 0 && x[1] != COOKED) {
            x[0] = x[0].saturating_sub(2).min(x[1]);
        }
        return;
    }
    if !is_steamer(c.get(p + vec(UP))) {
        if c.random_float() < 0.1 {
            let y = if half { 0.75 } else { 1.25 };
            steam(c, p.as_dvec3() + DVec3::new(0.5, y, 0.5), DVec3::new(0.5, 0.25, 0.5), 1);
        }
        if !on(id, "has_lid") {
            return;
        }
    }
    for i in 0..2 * LAYER {
        let Some(s) = be(c, p).items[i].clone() else { continue };
        let x = &mut cooks(c, p)[i];
        if x[1] == COOKED {
            continue;
        }
        let was = x[0];
        x[0] = was.saturating_add(1);
        if was >= x[1] {
            x[1] = COOKED;
            be(c, p).items[i] = single(Tool::Steamer, s.id).and_then(|r| r.out()).or(Some(s));
        }
    }
}

/// `SteamerBlock.useItemOn`。
pub fn use_steamer(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let h = held(c);
    let (lid, half) = (on(id, "has_lid"), on(id, "half"));
    let above = is_steamer(c.get(p + vec(UP)));
    // 空手潜行：开关盖子
    if h.is_none() && shift(c) && !(!lid && above) {
        c.set(p, withb(id, "has_lid", !lid));
        return DONE;
    }
    if let Some(s) = h.clone().filter(|s| s.name() == "kaleidoscope_cookery:steamer") {
        return stack_up(c, p, id, s);
    }
    if c.view().is_face_sturdy(p + vec(UP), DOWN, Support::Full) {
        return InteractionResult::Pass;
    }
    let end = if half { LAYER } else { 2 * LAYER };
    // placeFood：一下把这一笼的空格都放满
    if let Some(s) = h
        && let Some(r) = single(Tool::Steamer, s.id)
    {
        let mut n = 0;
        for i in 0..end {
            if n < s.count && be(c, p).items[i].is_none() {
                be(c, p).items[i] = s.with(1);
                cooks(c, p)[i] = [0, r.time.unwrap_or(1200)];
                n += 1;
            }
        }
        if n > 0 {
            spend(c, n);
            return DONE;
        }
    }
    // takeFood：全拿出来；本来就空的就把这一层蒸笼收回来
    let got: Vec<Stack> = be(c, p).items[..end].iter_mut().filter_map(Option::take).collect();
    if !got.is_empty() {
        cooks(c, p)[..end].fill([0; 2]);
        got.into_iter().for_each(|s| c.give(s));
        return DONE;
    }
    if lid || above {
        return InteractionResult::Pass;
    }
    if let Some(s) = st("steamer", 1) {
        c.give(s);
    }
    sound(c, p, "block.bamboo.break", 1.0, 1.0);
    c.set(p, if half { AIR } else { withb(id, "half", true) });
    DONE
}

/// 拿着蒸笼点：一直往上找到最上面那层再放（半个的变整个）。
fn stack_up(c: &mut BlockCtx, p: IVec3, id: BlockId, s: Stack) -> InteractionResult {
    let (mut q, mut b) = (p, id);
    while is_steamer(b) && !on(b, "has_lid") && !on(b, "half") {
        q += vec(UP);
        b = c.get(q);
    }
    let state = if is_steamer(b) && on(b, "half") && !on(b, "has_lid") {
        withb(b, "half", false)
    } else if replaceable(b) {
        with(crate::table::base("steamer"), "facing", reg().get(id, "facing").unwrap_or("north"))
    } else {
        return InteractionResult::Pass;
    };
    let state = withb(state, "has_base", has_base(&c.view(), q));
    c.set(q, state);
    placed_with(c, q, &s);
    sound(c, q, "block.bamboo.place", 1.0, 0.8);
    spend(c, 1);
    DONE
}

/// 放下去：物品里带着的装进下层，叠成整个的装进上层。
pub fn placed_with(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    let at = if on(c.get(p), "half") { 0 } else { LAYER };
    for (k, x) in unpack(s, LAYER).into_iter().enumerate() {
        be(c, p).items[at + k] = x.clone();
        cooks(c, p)[at + k] = [0, x.and_then(|x| single(Tool::Steamer, x.id)).map_or(COOKED, |r| r.time.unwrap_or(1200))];
    }
}

/// 拆掉：每层是一个装着自己那 4 格的蒸笼。
pub fn drops(id: BlockId, items: &[Slot]) -> Vec<Stack> {
    let layers = if on(id, "half") { 1 } else { 2 };
    items.chunks(LAYER).chain(std::iter::repeat(&[][..])).take(layers).filter_map(|x| Some(pack(st("steamer", 1)?, x))).collect()
}

/// 底下空了：里面的先弹出来，蒸笼变成掉落的方块。
pub fn tick_fall(c: &mut BlockCtx, p: IVec3) {
    if !hollow(c.get(p + vec(DOWN))) {
        return;
    }
    let items: Vec<Stack> = be(c, p).items.iter_mut().filter_map(Option::take).collect();
    items.into_iter().for_each(|s| c.drop(p, s));
    c.fall(p);
}
