//! 家具怎么摆、怎么和旁边的连起来，每个状态的外形。

use modapi::dir::*;
use modapi::{AIR, BlockId, IVec3, PlaceCtx, StateView, Support, reg};
use std::sync::LazyLock;

use crate::home::{K, class, face, front, on, own, withb};
use crate::table::{Row, TABLE};

/// 只读地看世界。
pub type Look<'a> = &'a dyn Fn(IVec3) -> BlockId;

const HORIZONTAL: [usize; 4] = [E, W, S, N];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    /// 放下就是默认的样子（凳子、灯）。
    None,
    Facing,
    Chair,
    Table,
    Desk,
    Sofa,
    Cabinetry,
    /// 和橱柜拼拐角，自己不变。
    Unit,
    Cabinet,
    Hedge,
    Lattice,
    Trampoline,
    Bath,
    Fridge,
    Freezer,
    Fan,
    Doorbell,
    Pan,
    Toaster,
    /// 贴在墙、地、天花板上的：开关、顶灯。
    Attached,
}

#[rustfmt::skip]
const FORMS: [(&str, Form); 21] = [
    ("ChairBlock", Form::Chair), ("TableBlock", Form::Table), ("DeskBlock", Form::Desk), ("SofaBlock", Form::Sofa), ("KitchenCabinetryBlock", Form::Cabinetry),
    ("KitchenDrawerBlock", Form::Unit), ("KitchenSinkBlock", Form::Unit), ("StorageCabinetBlock", Form::Cabinet), ("HedgeBlock", Form::Hedge),
    ("LatticeFenceBlock", Form::Lattice), ("TrampolineBlock", Form::Trampoline), ("BathBlock", Form::Bath), ("FreezerBlock", Form::Freezer), ("FridgeBlock", Form::Fridge),
    ("CeilingFanBlock", Form::Fan), ("DoorbellBlock", Form::Doorbell), ("FryingPanBlock", Form::Pan), ("ToasterBlock", Form::Toaster),
    ("FurnitureHorizontalBlock", Form::Facing), ("FurnitureHorizontalEntityBlock", Form::Facing), ("FurnitureAttachedFaceBlock", Form::Attached),
];

/// 类链上最细的那一类说了算。
pub fn form_of(row: &Row) -> Form {
    row.classes.iter().find_map(|c| FORMS.iter().find(|f| f.0 == c)).map_or(Form::None, |f| f.1)
}

static BY_BLOCK: LazyLock<Vec<Form>> = LazyLock::new(|| {
    let find = |name: &str| TABLE.blocks.iter().find(|r| Some(r.name.as_str()) == name.strip_prefix(crate::home::NS));
    reg().blocks.iter().map(|b| find(b.name).map_or(Form::None, form_of)).collect()
});

pub fn form(id: BlockId) -> Form {
    BY_BLOCK[reg().state(id).block as usize]
}

/// 占两格的：(另一半在哪, 对应的话那里应该是什么)。
pub fn half(id: BlockId) -> Option<usize> {
    match form(id) {
        Form::Bath if reg().is(id, "type", "head") => Some(opposite(facing_of(id))),
        Form::Bath => Some(facing_of(id)),
        Form::Freezer => Some(UP),
        Form::Fridge => Some(DOWN),
        _ => None,
    }
}

/// 贴着哪边（开关、顶灯）。
pub fn behind(id: BlockId) -> usize {
    match reg().get(id, "face") {
        Some("floor") => DOWN,
        Some("ceiling") => UP,
        _ => opposite(facing_of(id)),
    }
}

/// 连着哪几边、哪几个角要画腿 → 样子的名字。
static BITS: LazyLock<[&str; 256]> = LazyLock::new(|| {
    let mut t = ["default"; 256];
    let shapes = TABLE.blocks.iter().find(|b| b.is("TrampolineBlock")).and_then(|b| b.props.iter().find(|p| p.0 == "shape"));
    for s in shapes.into_iter().flat_map(|p| &p.1) {
        let has = |w: &str| s.split('_').any(|x| x == w) as usize;
        let v = ["north", "east", "south", "west", "westnorth", "northeast", "eastsouth", "southwest"].iter().enumerate().map(|(i, w)| has(w) << i).sum::<usize>();
        t[v] = s;
    }
    t
});

fn horizontal(d: usize) -> bool {
    !matches!(d, UP | DOWN)
}

fn with(id: BlockId, p: &str, v: &str) -> BlockId {
    reg().with(id, p, v)
}

fn sturdy(at: Look, p: IVec3, d: usize) -> bool {
    reg().state(at(p)).sturdy(d, Support::Full)
}

/// `Block.isExceptionForConnection`。
fn no_connect(id: BlockId) -> bool {
    let b = reg().block(id);
    b.is("LeavesBlock") || ["barrier", "carved_pumpkin", "jack_o_lantern", "melon", "pumpkin"].contains(&b.name) || reg().tag(id, "shulker_boxes")
}

/// 栅栏门从 `d` 这边连不连得上（`FenceGateBlock.connectsToDirection`）。
fn gate_connects(id: BlockId, d: usize) -> bool {
    class(id, "LatticeFenceGateBlock") && matches!(facing_of(id), E | W) == matches!(cw(d), E | W)
}

fn joined(at: Look, p: IVec3, d: usize, f: Form) -> Option<usize> {
    let n = at(p + vec(d));
    (form(n) == f).then(|| facing_of(n))
}

/// 绿篱、格子栅栏这一面连不连。
fn crosses(at: Look, f: Form, p: IVec3, d: usize) -> bool {
    let n = at(p + vec(d));
    !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full) || form(n) == f || if f == Form::Hedge { reg().block(n).is("LeavesBlock") } else { gate_connects(n, opposite(d)) }
}

/// 按旁边的方块算出样子。
pub fn joined_up(at: Look, id: BlockId, p: IVec3) -> BlockId {
    let f = facing_of(id);
    match form(id) {
        Form::Table => HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], joined(at, p, d, Form::Table).is_some())),
        Form::Hedge | Form::Lattice => HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], crosses(at, form(id), p, d))),
        Form::Desk => {
            let s = withb(id, "left", joined(at, p, cw(f), Form::Desk) == Some(f));
            withb(s, "right", joined(at, p, ccw(f), Form::Desk) == Some(f))
        }
        Form::Sofa => {
            let side = |d: usize| match joined(at, p, d, Form::Sofa) {
                Some(o) => o == f || o == d,
                None => sturdy(at, p + vec(d), opposite(d)),
            };
            let shape = match joined(at, p, opposite(f), Form::Sofa) {
                Some(o) if o == cw(f) => "corner_right",
                Some(o) if o == ccw(f) => "corner_left",
                _ => match (side(ccw(f)), side(cw(f))) {
                    (true, true) => "middle",
                    (true, false) => "right",
                    (false, true) => "left",
                    _ => "default",
                },
            };
            with(id, "shape", shape)
        }
        Form::Cabinetry => {
            let near = |d: usize| joined(at, p, d, Form::Cabinetry).or(joined(at, p, d, Form::Unit));
            let shape = match near(opposite(f)) {
                Some(o) if o == cw(f) => "inside_corner_right",
                Some(o) if o == ccw(f) => "inside_corner_left",
                _ => match near(f) {
                    Some(o) if o == cw(f) => "outside_corner_left",
                    Some(o) if o == ccw(f) => "outside_corner_right",
                    _ => "default",
                },
            };
            with(id, "shape", shape)
        }
        Form::Trampoline => {
            let near = |x: i32, z: i32| form(at(p + IVec3::new(x, 0, z))) == Form::Trampoline;
            let (n, e, s, w) = (near(0, -1), near(1, 0), near(0, 1), near(-1, 0));
            let bits = [n, e, s, w, n && w && !near(-1, -1), n && e && !near(1, -1), s && e && !near(1, 1), s && w && !near(-1, 1)];
            with(id, "shape", BITS[bits.iter().enumerate().map(|(i, &b)| (b as usize) << i).sum::<usize>()])
        }
        _ => id,
    }
}

/// 点在方块的哪一侧（0 左 1 右，从玩家看）。
fn click_side(c: &PlaceCtx, f: usize) -> f64 {
    let q = c.click_location() - c.pos.as_dvec3();
    let d = cw(f);
    let v = if matches!(d, E | W) { q.x } else { q.z };
    if matches!(d, W | N) { 1.0 - v } else { v }
}

/// 放下去是什么状态。None = 放不下。
pub fn placement(c: &PlaceCtx) -> Option<BlockId> {
    let (id, p, f) = (c.default, c.pos, c.horizontal_direction());
    let at = |q: IVec3| c.view.get(q);
    let free = |q: IVec3| at(q) == AIR || reg().state(at(q)).flag(modapi::player::flag::REPLACEABLE);
    let turned = || face(id, f);
    match form(id) {
        Form::None => Some(id),
        Form::Hedge | Form::Lattice => {
            let wet = reg().state(at(p)).fluid == modapi::FluidState::Water.bits();
            Some(withb(joined_up(&at, id, p), "waterlogged", wet))
        }
        Form::Table | Form::Trampoline => Some(joined_up(&at, id, p)),
        Form::Desk | Form::Sofa | Form::Cabinetry => Some(joined_up(&at, turned(), p)),
        Form::Facing | Form::Chair | Form::Unit | Form::Fridge => Some(turned()),
        Form::Cabinet => Some(with(turned(), "hinge", if click_side(c, f) > 0.5 { "right" } else { "left" })),
        Form::Bath => free(p + vec(f)).then(turned),
        Form::Freezer => free(p + vec(UP)).then(turned),
        Form::Fan => Some(face(id, opposite(c.clicked_face()))),
        Form::Doorbell => Some(c.clicked_face()).filter(|&d| horizontal(d)).map(|d| face(id, opposite(d))).filter(|&s| survives(&at, s, p)),
        Form::Pan => Some(face(id, if click_side(c, f) < 0.5 { opposite(f) } else { f })).filter(|&s| survives(&at, s, p)),
        Form::Toaster => Some(face(id, if click_side(c, f) < 0.5 { f } else { opposite(f) })),
        // FaceAttachedHorizontalDirectionalBlock.getStateForPlacement
        Form::Attached => c
            .nearest_looking_directions()
            .iter()
            .map(|&d| match d {
                UP => face(with(id, "face", "ceiling"), f),
                DOWN => face(with(id, "face", "floor"), f),
                _ => face(with(id, "face", "wall"), opposite(d)),
            })
            .find(|&s| survives(&at, s, p)),
    }
}

/// 站不站得住。
pub fn survives(at: Look, id: BlockId, p: IVec3) -> bool {
    match form(id) {
        Form::Doorbell => sturdy(at, p + vec(facing_of(id)), opposite(facing_of(id))),
        Form::Pan => class(at(p + vec(DOWN)), "StoveBlock"),
        Form::Attached => sturdy(at, p + vec(behind(id)), opposite(behind(id))),
        _ => true,
    }
}

/// 旁边变了：`d` 那边现在是 `n`。
pub fn updated(at: Look, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
    match form(id) {
        Form::Table if horizontal(d) => withb(id, DIR_NAMES[d], form(n) == Form::Table),
        Form::Hedge | Form::Lattice if horizontal(d) => withb(id, DIR_NAMES[d], crosses(at, form(id), p, d)),
        Form::Desk | Form::Sofa | Form::Cabinetry | Form::Trampoline => joined_up(at, id, p),
        Form::Chair if on(id, "tucked") && d == front(id) && !tuckable(n) => withb(id, "tucked", false),
        Form::Doorbell | Form::Attached if !survives(at, id, p) => AIR,
        // 底下的灶台烧着就热着
        Form::Pan if d == DOWN => withb(id, "lit", on(n, "lit") && class(n, "StoveBlock")),
        Form::Bath if Some(d) == half(id) => {
            let pair = reg().same_block(n, id) && facing_of(n) == facing_of(id) && reg().get(n, "type") != reg().get(id, "type");
            if pair { id } else { AIR }
        }
        Form::Freezer if d == UP && form(n) != Form::Fridge => AIR,
        Form::Fridge if d == DOWN && form(n) != Form::Freezer => AIR,
        _ => id,
    }
}

/// 椅子推得进去的桌子。
pub fn tuckable(id: BlockId) -> bool {
    reg().tag(id, "refurbished_furniture:tuckable")
}

/// 放好以后补上另一半：(在哪, 是什么)。
pub fn rest(id: BlockId, p: IVec3) -> Option<(IVec3, BlockId)> {
    match form(id) {
        Form::Bath => Some((p + vec(facing_of(id)), with(id, "type", "head"))),
        Form::Freezer => {
            let name = reg().block(id).name.trim_start_matches(crate::home::NS).replace("freezer", "fridge");
            Some((p + vec(UP), face(own(&name), facing_of(id))))
        }
        _ => None,
    }
}

// ---------------- 外形 ----------------

/// 导出的表里这个状态是第几条。
fn state_index(row: &Row, s: &StateView) -> usize {
    let i = row.props.iter().fold(0, |i, (name, values)| i * values.len() + s.get(name).and_then(|v| values.iter().position(|x| x == v)).unwrap_or(0));
    if row.states.len() == 1 { 0 } else { i }
}

pub fn state(row: &'static Row, s: &StateView) -> [u16; 4] {
    row.states[state_index(row, s)]
}

pub fn boxes(i: u16) -> Vec<[f32; 6]> {
    TABLE.shapes[i as usize].clone()
}

/// 吊扇的叶片打得到的范围（相对方块）。
pub fn blades(f: usize) -> [[f64; 3]; 2] {
    match f {
        UP => [[-0.625, 0.5, -0.625], [1.625, 0.625, 1.625]],
        DOWN => [[-0.625, 0.375, -0.625], [1.625, 0.5, 1.625]],
        N => [[-0.625, -0.625, 0.375], [1.625, 1.625, 0.5]],
        S => [[-0.625, -0.625, 0.5], [1.625, 1.625, 0.625]],
        E => [[0.5, -0.625, -0.625], [0.625, 1.625, 1.625]],
        _ => [[0.375, -0.625, -0.625], [0.5, 1.625, 1.625]],
    }
}

// ---------------- 蹦床 ----------------

/// 蹦床最高能把人弹多高。
const BOUNCE: f64 = 8.0;

/// 这一块有多弹（四面八方都连着最弹）。
pub fn springiness(id: BlockId) -> f64 {
    let s = reg().get(id, "shape").unwrap_or("default");
    let (sides, legs) = s.split_once("_with_leg_").map_or((s, 0), |(a, b)| (a, b.split('_').count()));
    let n = if sides == "default" { 0 } else { sides.split('_').count() };
    let straight = matches!(sides, "north_south" | "east_west");
    match (n, legs) {
        (4, 0) => 1.0,
        (4, 1..=3) | (3, 0..=1) => 0.8,
        (2, 0) if !straight => 0.8,
        _ => 0.4,
    }
}

/// 站在上面起跳时跳跃力乘几（TrampolineBlock.getBlockJumpFactor）。
pub fn spring_jump(id: BlockId) -> f64 {
    (0.22 * BOUNCE * springiness(id)).sqrt() * 2.3
}

/// 从 `fall` 格高落下来以后往上弹多快。
pub fn spring_bounce(id: BlockId, fall: f64) -> f64 {
    let h = (fall * 2.0).min(BOUNCE * springiness(id) * 0.75 - 0.25).max(0.0);
    (0.22 * (h + 0.25)).sqrt()
}

/// 有几格。
pub fn slots(k: K) -> usize {
    match k {
        K::Drawer | K::MailBox => 9,
        K::Cupboard => 27,
        K::Jar => 18,
        K::Grill => 13,
        K::Workbench => 12,
        K::Stove | K::PostBox => 6,
        K::Board => 5,
        K::Recycle => 3,
        K::Freezer | K::Microwave | K::Toaster => 2,
        K::Dish | K::Pan | K::Generator => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每种样子都用得上，没有两种撞到一起。
    #[test]
    fn trampolines() {
        crate::testkit::install();
        let id = own("white_trampoline");
        let n = reg().block(id).props.iter().find(|p| p.name == "shape").unwrap().values.len();
        assert_eq!(BITS.iter().collect::<std::collections::HashSet<_>>().len(), n);
    }
}
