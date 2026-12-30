//! 作物：番茄、辣椒、生菜（引擎当小麦种，这里管右键收），三格高的水稻，茶树；还有镰刀和垂滴叶那样挂着的辣椒串、蘑菇串。

use modapi::building::world::blocks::flag;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, IVec3, InteractionResult, PlaceCtx, Stack, Support, reg};

use crate::blocks::{K, kind};
use crate::hand::*;
use crate::table::{block_name, st};

/// 成熟后右键收的东西（`BaseCropBlock.result`）。
fn result(id: BlockId) -> Option<&'static str> {
    Some(match block_name(id)? {
        "tomato_crop" => "tomato",
        "chili_crop" => "red_chili",
        "lettuce_crop" => "lettuce",
        _ => return None,
    })
}

fn top(id: BlockId) -> bool {
    num(id, "age") >= 7
}

/// `BaseCropBlock` / `ChiliCropBlock` / `TeaTreeBlock.useItemOn`：熟了的右键收一份，退回 5 龄（茶树 3 龄）；拿镰刀不收。
/// 水稻：原模组点哪格就把那格变成 5 龄的最下格（会浮空），这里整株退回 5 龄。
pub fn harvest(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if name_of(held(c)) == "kaleidoscope_cookery:sickle" {
        return InteractionResult::TryEmptyHand;
    }
    let (item, back) = match kind(id) {
        K::Tea if num(id, "age") >= 5 => ("fresh_tea_leaves", 3),
        K::Rice if top(id) => ("rice_panicle", 5),
        K::Crop if top(id) => match result(id) {
            Some("red_chili") if c.random(5) == 0 => ("green_chili", 5),
            Some(r) => (r, 5),
            None => return InteractionResult::TryEmptyHand,
        },
        _ => return InteractionResult::TryEmptyHand,
    };
    if let Some(s) = st(item, 1) {
        c.drop(p, s);
    }
    sound(c, p, "block.crop.break", 1.0, 1.0);
    if kind(id) == K::Rice {
        rice_age(c, foot(p, id), back);
    } else {
        c.set(p, set_num(id, "age", back));
    }
    InteractionResult::Success
}

// ---- 水稻 ----

/// 水稻最下面那格。
fn foot(p: IVec3, id: BlockId) -> IVec3 {
    p - IVec3::Y * num(id, "location") as i32
}

/// 三格的龄数一起变。
fn rice_age(c: &mut BlockCtx, bottom: IVec3, age: u32) {
    for l in 0..3 {
        let q = bottom + IVec3::Y * l;
        let s = c.get(q);
        if kind(s) == K::Rice && num(s, "location") == l as u32 {
            c.set(q, set_num(s, "age", age));
        }
    }
}

/// `RiceCropBlock.canSurvive`：最下一格种在耕地、稻田土上而且泡着水，上两格叠在下面那格上。
pub fn rice_stays(v: &BlockView, id: BlockId, p: IVec3) -> bool {
    let under = v.get(p + vec(DOWN));
    let lit = v.raw_brightness(p) >= 8 || v.can_see_sky(p);
    lit && match num(id, "location") {
        0 => (reg().block(under).is("FarmlandBlock") || tag(under, "kaleidoscope_cookery:rice_plantable")) && on(id, "waterlogged"),
        l => kind(under) == K::Rice && num(under, "location") == l - 1,
    }
}

pub fn rice_placement(c: &PlaceCtx) -> Option<BlockId> {
    let (p, v) = (c.pos, &c.view);
    let room = p.y + 2 <= v.max_y() && v.get(p + vec(UP)) == AIR && v.get(p + vec(UP) * 2) == AIR;
    (reg().state(v.get(p)).water() && room).then(|| withb(c.default, "waterlogged", true))
}

/// 放下去就是三格。
pub fn rice_placed(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    for l in 1..3 {
        c.set(p + IVec3::Y * l, withb(set_num(id, "location", l as u32), "waterlogged", false));
    }
}

pub fn rice_grows(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if num(id, "location") != 0 {
        return;
    }
    if c.edits().lv.is_night() {
        let (v, pitch) = (c.random_float() * 0.2 + 0.2, c.random_float() * 0.1 + 0.9);
        sound(c, p + vec(UP), "kaleidoscope_cookery:block.paddy", v, pitch);
    }
    let age = num(id, "age");
    if c.view().raw_brightness(p) >= 9 && age < 7 {
        // 鱼（rice_growth_booster）帮着长没做：这里没有鱼
        let speed = c.edits().growth_speed(p, id) / 2.0;
        if c.random((25.0 / speed) as i32 + 1) == 0 {
            rice_age(c, p, age + 1);
        }
    }
}

/// 茶树成行地种长得快些。
pub fn tea_grows(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let age = num(id, "age");
    let same = |c: &BlockCtx, d: usize| kind(c.get(p + vec(d))) == K::Tea;
    let row = (same(c, E) || same(c, W)) != (same(c, N) || same(c, S));
    if age < 5 && c.view().raw_brightness(p + vec(UP)) >= 9 && c.random(if row { 4 } else { 5 }) == 0 {
        c.set(p, set_num(id, "age", age + 1));
    }
}

/// 还催得动。
pub fn wants_bonemeal(id: BlockId) -> bool {
    num(id, "age") < max_num(id, "age")
}

pub fn bonemeal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let age = num(id, "age");
    if kind(id) == K::Rice {
        let grow = (age + 1 + c.random(2) as u32).min(7);
        rice_age(c, foot(p, id), grow);
    } else {
        c.set(p, set_num(id, "age", age + 1));
    }
}

// ---- 镰刀 ----

/// `SickleItem.useOn`：以点的那格为中心 5×2×5 收割。熟了的作物、茶树收一份退回 0 龄，草、花这类直接割掉。
pub fn sickle(c: &mut BlockCtx, p: IVec3, tool: Stack, creative: bool) {
    for x in -2..=2 {
        for y in 0..=1 {
            for z in -2..=2 {
                reap(c, p + IVec3::new(x, y, z), tool.clone(), creative);
            }
        }
    }
}

fn reap(c: &mut BlockCtx, mut q: IVec3, tool: Stack, creative: bool) {
    let mut id = c.get(q);
    if id == AIR || tag(id, "kaleidoscope_cookery:sickle_harvest_blacklist") {
        return;
    }
    // SickleHarvestNetherWartEvent：地狱疣只收熟了的，照样退回 0 龄
    if reg().block(id).name == "nether_wart" {
        if num(id, "age") >= 3 {
            c.edits().dig_quiet(q, Some(tool), creative);
            c.set(q, set_num(id, "age", 0));
        }
        return;
    }
    if kind(id) == K::Tea || reg().block(id).is("CropBlock") {
        if kind(id) == K::Rice {
            q = foot(q, id);
            id = c.get(q);
        }
        if !reg().block(id).has("age") || num(id, "age") < max_num(id, "age") {
            return;
        }
        // playerDestroy（空手的战利品表）+ 退回 0 龄，原地碎一下
        for s in c.drops(q, id, None) {
            c.drop(q, s);
        }
        c.broke(q, id);
        if kind(id) == K::Rice {
            rice_age(c, q, 0);
        } else {
            c.set(q, set_num(id, "age", 0));
        }
    } else if reg().block(id).is("VegetationBlock") {
        c.edits().dig_quiet(q, Some(tool), creative);
    }
}

// ---- 挂着的辣椒串、蘑菇串 ----

/// 挂在同类下面，或者上面实心的底面。
pub fn ristra_stays(v: &BlockView, id: BlockId, p: IVec3) -> bool {
    same_block(v.get(p + vec(UP)), id) || v.is_face_sturdy(p + vec(UP), DOWN, Support::Full)
}

/// 空手或者拿着同样的东西摘，一次 3 个，第二次整串没了。
pub fn pick_ristra(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let fruit = if block_name(id) == Some("chili_ristra") { "kaleidoscope_cookery:red_chili" } else { "brown_mushroom" };
    let h = held(c);
    if h.is_some() && name_of(h) != fruit {
        return InteractionResult::TryEmptyHand;
    }
    c.set(p, if on(id, "sheared") { AIR } else { withb(id, "sheared", true) });
    hand_give(c, Stack::named(fruit, 3));
    let pitch = 0.8 + c.random_float() * 0.4;
    sound(c, p, "block.sweet_berry_bush.pick_berries", 1.0, pitch);
    bits(c, id, p.as_dvec3() + 0.5, 20);
    InteractionResult::Success
}

/// 茶树种在土上（`BushBlock`）。
pub fn tea_stays(v: &BlockView, p: IVec3) -> bool {
    tag(v.get(p + vec(DOWN)), "substrate_overworld")
}

/// 掉下来的东西落在里面不算占着的那种（空气、草、水）。
pub fn hollow(id: BlockId) -> bool {
    id == AIR || reg().state(id).flag(flag::REPLACEABLE) || reg().block(id).is("BaseFireBlock") || reg().block(id).is("LiquidBlock")
}
