//! 葡萄：藤架（TrellisBlock）、三种葡萄藤架（GrapevineTrellisBlock）、挂在下面的葡萄（GrapeCropBlock）、野葡萄藤。

use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, DVec3, IVec3, InteractionResult, PlaceCtx, Stack, Support, reg};

use crate::blocks::{K, kind};
use crate::hand::*;
use crate::table::{NS, base, block_name, own, st};

/// 藤架和三种葡萄藤架（ITrellis）。
fn is_trellis(id: BlockId) -> bool {
    matches!(kind(id), K::Trellis | K::VineTrellis)
}

/// ITrellis.getTypeForPlacement：两三根轴有邻居就照邻居，只有一根轴看点的哪一面。
fn trellis_place_type(has: [bool; 3], click: usize) -> &'static str {
    let [x, y, z] = has;
    match (x, y, z) {
        (true, true, true) => "six_direction",
        (true, true, _) => "cross_east_west",
        (_, true, true) => "cross_north_south",
        (true, _, true) => "cross_up_down",
        (true, _, _) => ["east_west", "cross_east_west", "cross_up_down"][click],
        (_, true, _) => ["cross_east_west", "single", "cross_north_south"][click],
        (_, _, true) => ["cross_up_down", "cross_north_south", "north_south"][click],
        _ => ["east_west", "single", "north_south"][click],
    }
}

/// ITrellis.updateType：自己那根轴不丢，别的轴按邻居加减。
fn trellis_update_type(cur: &str, has: [bool; 3]) -> &'static str {
    let [x, y, z] = has;
    match cur {
        "single" => if x && z { "six_direction" } else if x { "cross_east_west" } else if z { "cross_north_south" } else { "single" },
        "north_south" => if x && y { "six_direction" } else if x { "cross_up_down" } else if y { "cross_north_south" } else { "north_south" },
        "east_west" => if y && z { "six_direction" } else if y { "cross_east_west" } else if z { "cross_up_down" } else { "east_west" },
        "cross_north_south" => if x { "six_direction" } else if z && y { "cross_north_south" } else if z { "north_south" } else { "single" },
        "cross_east_west" => if z { "six_direction" } else if x && y { "cross_east_west" } else if x { "east_west" } else { "single" },
        "cross_up_down" => if y { "six_direction" } else if x && z { "cross_up_down" } else if x { "east_west" } else { "north_south" },
        _ => {
            if x && y && z {
                "six_direction"
            } else if x && y {
                "cross_east_west"
            } else if y && z {
                "cross_north_south"
            } else if x && z {
                "cross_up_down"
            } else if x {
                "east_west"
            } else if z {
                "north_south"
            } else {
                "single"
            }
        }
    }
}

/// 葡萄藤架下面长出来的葡萄。
fn crop_of(vine: BlockId) -> &'static str {
    match block_name(vine) {
        Some("ice_grapevine_trellis") => "ice_grape_crop",
        Some("gold_grapevine_trellis") => "gold_grape_crop",
        _ => "grape_crop",
    }
}

/// 剪下来给的果子。
fn grape_of(crop: BlockId) -> &'static str {
    block_name(crop).and_then(|n| n.strip_suffix("_crop")).unwrap_or("grape")
}

/// axisHasTrellis：x、y、z 轴两头有没有藤架。
fn axes(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> [bool; 3] {
    let mut has = [false; 3];
    for d in 0..6 {
        has[axis(d)] |= is_trellis(get(p + vec(d)));
    }
    has
}

pub fn placement(c: &PlaceCtx) -> BlockId {
    with(c.default, "type", trellis_place_type(axes(&|q| c.view.get(q), c.pos), axis(c.clicked_face())))
}

/// 藤架的 updateShape。
pub fn trellis_shape(v: &BlockView, id: BlockId, p: IVec3) -> BlockId {
    let cur = reg().get(id, "type").unwrap_or("single");
    with(id, "type", trellis_update_type(cur, axes(&|q| v.get(q), p)))
}

/// 葡萄挂得住：上面是长满的葡萄藤架（GrapeCropBlock.canSurvive）。
pub fn hangs(above: BlockId) -> bool {
    kind(above) == K::VineTrellis && num(above, "age") >= 3
}

/// 生长概率（GrowPerTickProbability）：冰葡萄在冷的地方（基础气温 < 0.15）、金葡萄在热的地方（> 1.0）0.8，别的 0.25。
fn odds(e: &Edits, p: IVec3, id: BlockId) -> f32 {
    let t = e.world.climate(p.x, p.z).temp;
    let n = block_name(id).unwrap_or("");
    if n.starts_with("ice_") && t < 0.15 || n.starts_with("gold_") && t > 1.0 { 0.8 } else { 0.25 }
}

/// GrapevineTrellisBlock 的 CHECK_DIRECTION：先往上，再东西南北。
const SPREAD: [usize; 5] = [UP, E, W, S, N];

fn free(id: BlockId) -> bool {
    kind(id) == K::Trellis && !on(id, "waxed")
}

/// GrapevineTrellisBlock.canGrow：没长满，或者长满了能往旁边空藤架爬、下面能挂葡萄。
pub fn vine_can_grow(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId) -> bool {
    num(id, "age") < 3 || SPREAD.iter().any(|&d| free(get(p + vec(d)))) || get(p + vec(DOWN)) == AIR
}

/// GrapevineTrellisBlock.doGrow。
pub fn vine_grow(e: &mut Edits, p: IVec3, id: BlockId) {
    let age = num(id, "age");
    if age < 3 {
        // 单根一级级长；别的形态直接长满
        let next = if reg().is(id, "type", "single") { age + 1 } else { 3 };
        return e.set(p, set_num(id, "age", next));
    }
    for d in SPREAD {
        let q = p + vec(d);
        let s = e.get(q);
        if free(s) {
            let t = reg().get(s, "type").unwrap_or("single");
            let grown = set_num(with(reg().block(id).base, "type", t), "age", if d == UP { 0 } else { 3 });
            return e.set(q, withb(grown, "waterlogged", on(s, "waterlogged")));
        }
    }
    let q = p + vec(DOWN);
    if e.get(q) == AIR && e.world.height().contains(q.y) {
        e.set(q, base(crop_of(id)));
    }
}

pub fn vine_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    if e.float() < odds(e, p, id) && vine_can_grow(&|q| e.get(q), p, id) {
        vine_grow(e, p, id);
    }
}

pub fn crop_grow(e: &mut Edits, p: IVec3, id: BlockId) {
    let n = num(id, "age") + 1 + e.lv.int(2) as u32;
    e.set(p, set_num(id, "age", n.min(5)));
}

pub fn crop_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    if num(id, "age") < 5 && e.float() < odds(e, p, id) {
        crop_grow(e, p, id);
    }
}

// ---------------- 野葡萄藤（GrowingPlantHeadBlock / GrowingPlantBodyBlock，往下长） ----------------

fn wild(id: BlockId) -> bool {
    matches!(kind(id), K::WildVine | K::WildBody)
}

/// 上面挂得住：接着藤，或者底面是整的，或者是树叶（canAttachTo）。
pub fn wild_hangs(above: BlockId) -> bool {
    wild(above) || reg().state(above).sturdy(DOWN, Support::Full) || reg().tag(above, "leaves")
}

/// 底下还有藤的是茎，没有的是头。
pub fn wild_shape(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId) -> BlockId {
    if !wild_hangs(get(p + vec(UP))) {
        return AIR;
    }
    let more = wild(get(p + vec(DOWN)));
    if more == (kind(id) == K::WildBody) { id } else { base(if more { "wild_grapevine_plant" } else { "wild_grapevine" }) }
}

/// randomTick：剪过就不长；0.15 的机会往下长一格。
pub fn wild_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    let q = p + vec(DOWN);
    if !on(id, "sheared") && num(id, "age") < 25 && e.float() < 0.15 && e.get(q) == AIR && e.world.height().contains(q.y) {
        e.set(q, set_num(id, "age", num(id, "age") + 1));
    }
}

/// 从茎往下找到头。
fn wild_head(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> Option<IVec3> {
    let mut h = p;
    while kind(get(h)) == K::WildBody {
        h += vec(DOWN);
    }
    let head = get(h);
    (kind(head) == K::WildVine && !on(head, "sheared") && get(h + vec(DOWN)) == AIR).then_some(h)
}

pub fn wild_can_grow(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> bool {
    wild_head(get, p).is_some()
}

pub fn wild_grow(e: &mut Edits, p: IVec3) {
    let Some(h) = wild_head(&|q| e.get(q), p) else { return };
    let (q, head) = (h + vec(DOWN), e.get(h));
    if e.world.height().contains(q.y) {
        e.set(q, set_num(head, "age", (num(head, "age") + 1).min(25)));
    }
}

// ---------------- 右键 ----------------

pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    let Some(s) = held(c) else { return Pass };
    let name = s.name();
    let shears = name == "shears";
    match kind(id) {
        K::Trellis => trellis_used(c, p, id, s),
        // 剪刀剪下藤，留下空藤架
        K::VineTrellis if shears => {
            let t = reg().get(id, "type").unwrap_or("single");
            c.set(p, withb(with(base("trellis"), "type", t), "waterlogged", on(id, "waterlogged")));
            drop(c, p, "grapevine", 1);
            sheared(c, p, "block.beehive.shear");
            Success
        }
        // 熟了的葡萄用剪刀剪：三串，30% 再多 1～2 串青葡萄
        K::Grape if shears && num(id, "age") >= 5 => {
            c.set(p, AIR);
            drop(c, p, grape_of(id), 3);
            if c.random_float() < 0.3 {
                let n = 1 + c.random(2) as u8;
                drop(c, p, "green_grape", n);
            }
            sheared(c, p, "block.beehive.shear");
            Success
        }
        K::WildVine if shears => {
            if !on(id, "sheared") {
                c.set(p, withb(id, "sheared", true));
                sheared(c, p, "entity.sheep.shear");
            }
            Success
        }
        _ => Pass,
    }
}

fn drop(c: &mut BlockCtx, p: IVec3, name: &str, n: u8) {
    if let Some(s) = st(name, n) {
        c.drop(p, s);
    }
}

fn sheared(c: &mut BlockCtx, p: IVec3, sound: &'static str) {
    c.hurt_held(1);
    c.edits().lv.sound(p, sound, 1.0, 1.0);
}

fn trellis_used(c: &mut BlockCtx, p: IVec3, id: BlockId, s: Stack) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    // 打蜡（蜜脾）、去蜡（斧子，不掉耐久）
    let waxed = on(id, "waxed");
    let wax = match s.name() {
        n if waxed && n.ends_with("_axe") => Some(("item.axe.wax_off", "wax_off")),
        "honeycomb" if !waxed => Some(("item.honeycomb.wax_on", "wax_on")),
        _ => None,
    };
    if let Some((sound, puff)) = wax {
        c.set(p, withb(id, "waxed", !waxed));
        c.edits().lv.sound(p, sound, 1.0, 1.0);
        c.puff(puff, p.as_dvec3() + 0.5, DVec3::splat(0.6), 15);
        return Success;
    }
    if own(&s) != Some("grapevine") || !reg().is(id, "type", "single") {
        return Pass;
    }
    // PlantGrapeEvent：看脚下的土种哪种葡萄；都不对也算用掉了这次右键
    let under = c.get(p + vec(DOWN));
    let grows = |n: &str| reg().tag(under, &format!("{NS}can_grow_{n}grape"));
    let vine = if grows("gold_") {
        "gold_grapevine_trellis"
    } else if grows("ice_") {
        "ice_grapevine_trellis"
    } else if grows("") {
        "grapevine_trellis"
    } else {
        return Success;
    };
    c.set(p, withb(base(vine), "waterlogged", on(id, "waterlogged")));
    c.edits().lv.sound(p, "item.crop.plant", 1.0, 1.0);
    spend(c);
    Success
}
