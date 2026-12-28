//! 绳子、绳栅栏、榻榻米。

use modapi::building::sim::level::Event;
use modapi::dir::*;
use modapi::{BlockCtx, BlockId, BlockView, IVec3, InteractionResult, PlaceCtx, Support, reg};

use crate::hand::*;
use crate::table::{block_name, st};

const SIDES: [usize; 4] = [N, E, S, W];

/// Block.isExceptionForConnection。
fn never(id: BlockId) -> bool {
    let b = reg().block(id);
    b.is("LeavesBlock") || ["barrier", "carved_pumpkin", "jack_o_lantern", "melon", "pumpkin"].contains(&b.name) || tag(id, "shulker_boxes")
}

fn ties(n: BlockId) -> bool {
    reg().block(n).is("IronBarsBlock") || tag(n, "walls")
}

fn bell(id: BlockId) -> bool {
    reg().block(id).name == "bell"
}

/// RopeBlock.getStateWithConnections：横着放能拴在实心面上，竖着放只连绳子、铁栏杆和墙。
pub fn rope_state(v: &BlockView, id: BlockId, p: IVec3, sideways: bool) -> BlockId {
    let s = withb(id, "tied_to_bell", bell(v.get(p + vec(UP))));
    SIDES.iter().fold(s, |s, &d| {
        let q = p + vec(d);
        let n = v.get(q);
        withb(s, DIR_NAMES[d], ties(n) || sideways && !never(n) && v.is_face_sturdy(q, opposite(d), Support::Full))
    })
}

pub fn rope_shape(id: BlockId, d: usize, n: BlockId) -> BlockId {
    match d {
        UP => withb(id, "tied_to_bell", bell(n)),
        DOWN => id,
        _ => withb(id, DIR_NAMES[d], ties(n)),
    }
}

/// 空手：潜行收绳（从最底下那截收），不潜行敲上面的钟。
pub fn use_rope(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    let rope = |c: &BlockCtx, q| block_name(c.get(q)) == Some("rope");
    if let Some(s) = held(c) {
        return if s.name() == "farmersdelight:rope" { InteractionResult::TryEmptyHand } else { Pass };
    }
    if shift(c) {
        let mut q = p;
        while rope(c, q + vec(DOWN)) {
            q += vec(DOWN);
        }
        if !c.creative()
            && let Some(s) = st("rope", 1)
        {
            c.give(s);
        }
        c.destroy_block(q, false);
        return Success;
    }
    let mut q = p + vec(UP);
    for _ in 0..24 {
        let a = c.get(q);
        if bell(a) {
            let e = c.edits();
            e.lv.sound(q, "block.bell.use", 2.0, 1.0);
            e.lv.events.push(Event::Ring { pos: q, dir: cw(facing_of(a)) });
            return Success;
        } else if !rope(c, q) {
            break;
        }
        q += vec(UP);
    }
    Pass
}

/// RopeFenceBlock.connectsTo：`d` 那边。
fn fence_connects(v: &BlockView, p: IVec3, d: usize) -> bool {
    let q = p + vec(d);
    let n = v.get(q);
    match block_name(n) {
        Some("rope_fence") => true,
        Some("rope_fence_gate") if axis(facing_of(n)) != axis(d) => true,
        _ => !never(n) && v.is_face_sturdy(q, opposite(d), Support::Full),
    }
}

pub fn fence_state(v: &BlockView, id: BlockId, p: IVec3) -> BlockId {
    SIDES.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], fence_connects(v, p, d)))
}

pub fn fence_shape(v: &BlockView, id: BlockId, p: IVec3, d: usize) -> BlockId {
    if horizontal(d) { withb(id, DIR_NAMES[d], fence_connects(v, p, d)) } else { id }
}

// ---------------- 榻榻米 ----------------

fn lone(id: BlockId) -> bool {
    block_name(id) == Some("tatami") && !on(id, "paired")
}

pub fn tatami_placement(c: &PlaceCtx) -> BlockId {
    let d = opposite(c.clicked_face());
    withb(face(c.default, d), "paired", !c.sneaking && lone(c.view.get(c.pos + vec(d))))
}

pub fn tatami_placed(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let d = facing_of(id);
    let q = p + vec(d);
    if !shift(c) && lone(c.get(q)) {
        c.set(q, withb(face(id, opposite(d)), "paired", true));
    }
}

pub fn tatami_shape(id: BlockId, d: usize, n: BlockId) -> BlockId {
    if d == facing_of(id) && on(id, "paired") && block_name(n) != Some("tatami") { withb(id, "paired", false) } else { id }
}

/// 整张的榻榻米垫：另一半在哪边。
pub fn mat_other(id: BlockId) -> usize {
    let f = facing_of(id);
    if reg().is(id, "part", "foot") { f } else { opposite(f) }
}

pub fn is_mat_half(n: BlockId, id: BlockId) -> bool {
    reg().same_block(n, id) && reg().get(n, "part") != reg().get(id, "part")
}
