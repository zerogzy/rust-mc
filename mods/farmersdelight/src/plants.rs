//! 作物、野生作物、蘑菇群落、沃土、有机肥：站不站得住、怎么长、骨粉、右键。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::building::world::blocks::flag;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, DVec3, IVec3, InteractionResult, Stack, reg};

use crate::hand::*;
use crate::table::{base, block_name, st};

type Did = InteractionResult;

fn named(id: BlockId, n: &str) -> bool {
    block_name(id) == Some(n)
}

/// BushBlock.mayPlaceOn，加上原模组的 `#dirt`。
fn dirt(id: BlockId) -> bool {
    tag(id, "substrate_overworld") || reg().block(id).is("FarmlandBlock")
}

/// 整格水。
pub fn source(id: BlockId) -> bool {
    reg().state(id).water() && reg().state(id).fluid_amount() == 8
}

fn bright(v: &BlockView, p: IVec3) -> bool {
    v.raw_brightness(p) >= 8 || v.can_see_sky(p)
}

// ---------------- 站不站得住 ----------------

pub fn budding_stays(v: &BlockView, p: IVec3) -> bool {
    tag(v.get(p + vec(DOWN)), "supports_crops") && v.raw_brightness(p) >= 8
}

pub fn tomato_stays(v: &BlockView, p: IVec3) -> bool {
    let under = v.get(p + vec(DOWN));
    (matches!(block_name(under), Some("tomatoes" | "tomatoes_on_rope")) || tag(under, "supports_crops")) && bright(v, p)
}

/// RiceBlock.canSurvive：泥土上的整格水里。自己带着水，所以种下以后这一格也算水。
pub fn rice_stays(v: &BlockView, p: IVec3) -> bool {
    dirt(v.get(p + vec(DOWN))) && source(v.get(p))
}

pub fn panicles_stay(v: &BlockView, p: IVec3) -> bool {
    named(v.get(p + vec(DOWN)), "rice") && bright(v, p)
}

pub fn colony_stays(v: &BlockView, p: IVec3) -> bool {
    let under = v.get(p + vec(DOWN));
    tag(under, "overrides_mushroom_light_requirement") || v.raw_brightness(p) < 13 && reg().state(under).flag(flag::SOLID_RENDER)
}

/// 野生作物：泥土、沙子上。
pub fn wild_stays(v: &BlockView, p: IVec3) -> bool {
    let under = v.get(p + vec(DOWN));
    dirt(under) || tag(under, "sand")
}

pub fn shrub_stays(v: &BlockView, p: IVec3) -> bool {
    tag(v.get(p + vec(DOWN)), "sand")
}

pub fn wild_rice_stays(v: &BlockView, id: BlockId, p: IVec3) -> bool {
    if half(id, "upper") {
        let under = v.get(p + vec(DOWN));
        named(under, "wild_rice") && half(under, "lower")
    } else {
        wild_stays(v, p) && source(v.get(p))
    }
}

/// 上下两半谁没了，另一半也没。
pub fn wild_rice_shape(v: &BlockView, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
    let low = half(id, "lower");
    let other = if low { UP } else { DOWN };
    if d == other && !(named(n, "wild_rice") && reg().get(n, "half") != reg().get(id, "half")) || d == DOWN && !wild_rice_stays(v, id, p) { AIR } else { id }
}

// ---------------- 长 ----------------

fn chance(e: &Edits, p: IVec3, id: BlockId) -> i32 {
    (25.0 / e.growth_speed(p, id)) as i32 + 1
}

pub fn budding_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    if e.raw_light(p) < 9 {
        return;
    }
    let (age, n) = (num(id, "age"), chance(e, p, id));
    if age <= 3 && e.lv.int(n) == 0 {
        e.set(p, if age >= 3 { base("tomatoes") } else { set_num(id, "age", age + 1) });
    }
}

pub fn tomato_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    if on(id, "ropelogged") {
        return e.set(p, set_num(base("tomatoes_on_rope"), "age", num(id, "age")));
    }
    if e.raw_light(p) >= 9 {
        let age = num(id, "age");
        // 番茄长得快：速度固定 5
        if age < 3 && e.lv.int(6) == 0 {
            e.set(p, set_num(id, "age", age + 1));
        }
        climb_rope(e, p);
    }
}

pub fn rice_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    let (up, age) = (p + vec(UP), num(id, "age"));
    if e.raw_light(up) < 6 || age > 3 || e.lv.int(3) != 0 {
        return;
    }
    if age < 3 {
        return e.set(p, set_num(id, "age", age + 1));
    }
    let top = base("rice_panicles");
    if e.get(up) == AIR && e.survives(top, up) {
        e.set(up, top);
    }
}

/// CropBlock.randomTick，最多 3 龄。
pub fn panicles_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    let age = num(id, "age");
    if e.raw_light(p) >= 9 && age < 3 {
        let n = chance(e, p, id);
        if e.lv.int(n) == 0 {
            e.set(p, set_num(id, "age", age + 1));
        }
    }
}

pub fn colony_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    let age = num(id, "age");
    if age < 3 && tag(e.get(p + vec(DOWN)), "farmersdelight:mushroom_colony_growable_on") && e.lv.int(4) == 0 {
        e.set(p, set_num(id, "age", age + 1));
    }
}

/// OrganicCompostBlock.randomTick：四周的菌、光和水越多烂得越快。
pub fn compost_tick(e: &mut Edits, p: IVec3, id: BlockId) {
    let (mut chance, mut wet, mut sky) = (0.0f32, false, 0);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let q = p + IVec3::new(x, y, z);
                if tag(e.get(q), "farmersdelight:compost_activators") {
                    chance += 0.02;
                }
                wet |= e.water_at(q);
                sky = sky.max(e.world.light(q + vec(UP))[0]);
            }
        }
    }
    chance += if sky > 12 { 0.1 } else { 0.05 } + if wet { 0.1 } else { 0.0 };
    if e.float() <= chance {
        let c = num(id, "composting");
        e.set(p, if c == 7 { base("rich_soil") } else { set_num(id, "composting", c + 1) });
    }
}

// ---------------- 沃土 ----------------

pub fn rich_soil_tick(c: &mut BlockCtx, p: IVec3) {
    let up = p + vec(UP);
    let colony = match reg().block(c.get(up)).name {
        "brown_mushroom" => "brown_mushroom_colony",
        "red_mushroom" => "red_mushroom_colony",
        _ => return boost(c, p),
    };
    c.set(up, base(colony));
}

/// RichSoilFarmlandBlock.randomTick：不会干成土；湿透了还能催旁边的作物。
pub fn farmland_tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let raining = c.is_raining_at(p + vec(UP));
    let e = c.edits();
    let wet = raining || (-4..=4).any(|x| (-4..=4).any(|z| (0..=1).any(|y| e.water_at(p + IVec3::new(x, y, z)))));
    match num(id, "moisture") {
        0 if !wet => {}
        m if !wet => e.set(p, set_num(id, "moisture", m - 1)),
        7 => boost(c, p),
        _ => e.set(p, set_num(id, "moisture", 7)),
    }
}

/// 上面压着整块的就变回沃土；西瓜、南瓜除外。
pub fn farmland_stays(v: &BlockView, p: IVec3) -> bool {
    let up = v.get(p + vec(UP));
    !reg().state(up).flag(flag::BLOCKS_MOTION) || reg().block(up).is("FenceGateBlock") || reg().block(up).is("MovingPistonBlock") || matches!(reg().block(up).name, "melon" | "pumpkin")
}

/// RichSoilBlock.tryBoostingPlantsAboveAndBelow：两成机会给上面（或者挂在下面的洞穴藤）用一次骨粉。
fn boost(c: &mut BlockCtx, p: IVec3) {
    if c.random_float() > 0.2 {
        return;
    }
    let (a, b) = (p + vec(UP), p + vec(DOWN));
    let below = |id| tag(id, "farmersdelight:planted_from_below");
    if !below(c.get(a)) && boost_plant(c, a) {
        return;
    }
    if below(c.get(b)) {
        boost_plant(c, b);
    }
}

fn boost_plant(c: &mut BlockCtx, q: IVec3) -> bool {
    let id = c.get(q);
    if id == AIR || tag(id, "farmersdelight:unaffected_by_rich_soil") || !c.perform_bonemeal(q) {
        return false;
    }
    c.puff("happy", q.as_dvec3() + 0.5, DVec3::splat(0.4), 6);
    true
}

/// 锄头：上面空着的沃土翻成耕地。
pub fn till(c: &mut BlockCtx, p: IVec3) -> Did {
    if !held(c).is_some_and(|s| s.name().ends_with("_hoe")) || c.get(p + vec(UP)) != AIR {
        return Did::Pass;
    }
    sound(c.edits(), p, "item.hoe.till", 1.0, 1.0);
    c.set(p, base("rich_soil_farmland"));
    c.hurt_held(1);
    Did::Success
}

// ---------------- 番茄 ----------------

/// TomatoBlock.climbRopeAbove：上面是绳子、下面番茄不到三格高就爬上去。
fn climb_rope(e: &mut Edits, p: IVec3) {
    let up = p + vec(UP);
    if !tag(e.get(up), "farmersdelight:ropes") {
        return;
    }
    let me = e.get(p);
    let mut h = 1;
    while reg().same_block(e.get(p - IVec3::Y * h), me) {
        h += 1;
    }
    if h < 3 {
        e.set(up, base("tomatoes_on_rope"));
    }
}

/// 自己没长满，或者上面两格里还有能爬、能长的。
pub fn tomato_can_grow(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId) -> bool {
    if num(id, "age") < 3 {
        return true;
    }
    for y in 1..=2 {
        let n = get(p + IVec3::Y * y);
        if tag(n, "farmersdelight:ropes") {
            return true;
        }
        if !named(n, "tomatoes_on_rope") {
            return false;
        }
        if num(n, "age") < 3 {
            return true;
        }
    }
    false
}

pub fn tomato_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    if on(id, "ropelogged") {
        return e.set(p, set_num(base("tomatoes_on_rope"), "age", num(id, "age")));
    }
    let age = num(id, "age") + (2 + e.lv.int(4)) as u32 / 2;
    if age <= 3 {
        e.set(p, set_num(id, "age", age));
        if e.float() < 0.3 {
            climb_rope(e, p);
        }
        return;
    }
    let up = p + vec(UP);
    let a = e.get(up);
    if tag(a, "farmersdelight:ropes") {
        climb_rope(e, p);
    } else if named(a, "tomatoes_on_rope") && tomato_can_grow(&|q| e.get(q), up, a) {
        tomato_meal(e, up, a);
    }
}

pub fn pick_tomatoes(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Did {
    if num(id, "age") < 3 {
        return Did::Pass;
    }
    let n = 1 + c.random(2) as u8;
    let bad = c.random_float() < 0.05;
    for s in [st("tomato", n), st("rotten_tomato", 1).filter(|_| bad)].into_iter().flatten() {
        c.drop(p, s);
    }
    let pitch = 0.8 + c.random_float() * 0.4;
    sound(c.edits(), p, "farmersdelight:block.tomatoes.pick_tomatoes", 1.0, pitch);
    c.set(p, set_num(id, "age", 0));
    Did::Success
}

/// 番茄下面没得站了：掉东西，原来爬着的绳子留着。
pub fn tomato_falls(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if !c.view().can_survive(id, p) {
        c.destroy_block(p, true);
        if on(id, "ropelogged") {
            c.set(p, rope(&c.view(), p));
        }
    }
}

/// HangingTomatoBlock.placeRope：绳子上的番茄没了，剩下绳子。
pub fn rope(v: &BlockView, p: IVec3) -> BlockId {
    crate::ropes::rope_state(v, base("rope"), p, false)
}

// ---------------- 骨粉 ----------------

pub fn budding_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    let age = (num(id, "age") + 1 + e.lv.int(4) as u32).min(7);
    e.set(p, if age <= 3 { set_num(id, "age", age) } else { set_num(base("tomatoes"), "age", age - 4) });
}

pub fn rice_can_grow(v: &BlockView, p: IVec3) -> bool {
    let top = v.get(p + vec(UP));
    !(named(top, "rice_panicles") && num(top, "age") >= 3)
}

pub fn rice_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    let up = p + vec(UP);
    let top = e.get(up);
    let age = (num(id, "age") + 1 + e.lv.int(4) as u32).min(7);
    if age <= 3 {
        e.set(p, set_num(id, "age", age));
    } else if named(top, "rice_panicles") {
        panicles_meal(e, up, top);
    } else {
        let panicles = base("rice_panicles");
        if top == AIR && e.survives(panicles, up) {
            e.set(p, set_num(id, "age", 3));
            e.set(up, set_num(panicles, "age", age - 4));
        }
    }
}

pub fn panicles_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    let n = (2 + e.lv.int(4)) as u32 / 3;
    e.set(p, set_num(id, "age", (num(id, "age") + n).min(3)));
}

pub fn colony_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    let n = 1 + e.lv.int(2) as u32;
    e.set(p, set_num(id, "age", (num(id, "age") + n).min(3)));
}

/// WildCropBlock.performBonemeal：八成机会；周围 9×3×9 里同种不到 10 株就在旁边再长一株。
pub fn wild_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    if e.float() >= 0.8 {
        return;
    }
    let mut near = 0;
    for x in -4..=4 {
        for y in -1..=1 {
            for z in -4..=4 {
                near += reg().same_block(e.get(p + IVec3::new(x, y, z)), id) as u32;
            }
        }
    }
    if near >= 10 {
        return;
    }
    let step = |e: &mut Edits| IVec3::new(e.lv.int(3) - 1, e.lv.int(2) - e.lv.int(2), e.lv.int(3) - 1);
    let free = |e: &Edits, q| e.get(q) == AIR && e.survives(id, q);
    let mut at = p;
    let mut q = at + step(e);
    for _ in 0..4 {
        if free(e, q) {
            at = q;
        }
        q = at + step(e);
    }
    if free(e, q) {
        e.set(q, id);
    }
}

pub fn wild_rice_meal(e: &mut Edits, p: IVec3) {
    if e.float() < 0.3
        && let Some(s) = st("wild_rice", 1)
    {
        e.pop(p, s);
    }
}

/// 沙地灌木丛的随机一片：在周围试几次。
pub fn shrub_meal(e: &mut Edits, p: IVec3, id: BlockId) {
    for _ in 0..32 {
        let mut near = |n| e.lv.int(n) - e.lv.int(n);
        let q = p + vec(UP) + IVec3::new(near(7), near(3), near(7));
        if e.get(q) == AIR && e.survives(id, q) {
            e.set(q, id);
        }
    }
}

// ---------------- 蘑菇群落 ----------------

/// 剪刀剪一朵，刀一次割光。
pub fn cut_colony(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Did {
    let age = num(id, "age");
    let mushroom = |n: u32| Stack::named(if named(id, "brown_mushroom_colony") { "brown_mushroom" } else { "red_mushroom" }, n as u8);
    if age == 0 {
        return Did::Pass;
    }
    let got = if shears(held(c)) {
        c.set(p, set_num(id, "age", age - 1));
        sound(c.edits(), p, "entity.sheep.shear", 1.0, 1.0);
        mushroom(1)
    } else if knife(held(c)) {
        c.set(p, set_num(id, "age", 0));
        c.edits().lv.sound(p, reg().block(id).sounds[0].to_string(), 1.0, 1.0);
        mushroom(age)
    } else {
        return Did::Pass;
    };
    if let Some(s) = got {
        c.drop(p, s);
    }
    c.hurt_held(1);
    Did::Success
}

/// 碎屑。
pub fn bits(e: &mut Edits, p: IVec3, id: BlockId, y: f64) {
    e.lv.events.push(Event::Bits { id: reg().item_id(id).unwrap_or(id), pos: p.as_dvec3() + DVec3::new(0.5, y, 0.5), count: 3 });
}
