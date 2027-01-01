//! 桌椅、长凳、八仙桌、盘子、摞着的竹筒饭、杯子、砂锅奶茶。

use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, DVec3, IVec3, InteractionResult, PlaceCtx, Slot, Stack, reg};

use crate::blocks::{K, kind};
use crate::hand::*;
use crate::table::{base, block_name, st};
use crate::teapot;

const DONE: InteractionResult = InteractionResult::Success;
const PASS: InteractionResult = InteractionResult::Pass;

/// PlateRegistry：盘子 → (最多几份, 一份给的东西)。
const PLATES: [(&str, u32, &[&str]); 11] = [
    ("shengjian_mantou_plate", 5, &["kaleidoscope_cookery:shengjian_mantou"]),
    ("baozi_plate", 5, &["kaleidoscope_cookery:baozi"]),
    ("qingtuan_plate", 4, &["kaleidoscope_cookery:qingtuan"]),
    ("sticky_candy_plate", 4, &["kaleidoscope_cookery:sticky_candy"]),
    ("sticky_rice_cake_plate", 5, &["kaleidoscope_cookery:sticky_rice_cake"]),
    ("zongzi_plate", 4, &["kaleidoscope_cookery:zongzi"]),
    ("berry_platter", 4, &["sweet_berries", "glow_berries"]),
    ("apple_platter", 4, &["apple"]),
    ("tomato_platter", 5, &["kaleidoscope_cookery:tomato"]),
    ("watermelon_platter", 3, &["melon_slice"]),
    ("chorus_fruit_platter", 5, &["chorus_fruit"]),
];

fn plate(id: BlockId) -> (u32, &'static [&'static str]) {
    PLATES.iter().find(|p| block_name(id) == Some(p.0)).map_or((max_num(id, "servings"), &[]), |p| (p.1, p.2))
}

fn is_carpet(s: Slot) -> bool {
    name_of(s).strip_suffix("_carpet").is_some_and(|c| DYES.contains(&c))
}

pub const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

/// 地毯是第几种颜色。
pub fn carpet_color(s: Slot) -> Option<usize> {
    let c = name_of(s).strip_suffix("_carpet")?;
    DYES.iter().position(|d| *d == c)
}

fn sit(c: &mut BlockCtx, p: IVec3, y: f64, yaw: f32) -> InteractionResult {
    c.sit(p.as_dvec3() + DVec3::new(0.5, y, 0.5), Some(yaw));
    DONE
}

/// 从方块中间往上 `up` 格的地方弹出来（`BlockDrop.popResource`）。
fn pop_at(c: &mut BlockCtx, p: IVec3, up: f64, s: Stack) {
    throw(c, p.as_dvec3() + DVec3::new(0.5, up, 0.5), DVec3::new(0.0, 0.1, 0.0), s);
}

// ---- 坐具、桌子 ----

/// 矮凳、长凳：坐上去（`SitEntity` 高 0.4375、0.5，乘客再 +0.0375）。
pub fn use_stool(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if shift(c) {
        return PASS;
    }
    if kind(id) == K::Bench {
        return sit(c, p, 0.5375, if reg().is(id, "axis", "x") { 0.0 } else { 270.0 });
    }
    sit(c, p, 0.475, yaw(facing_of(id)))
}

pub fn use_chair(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if is_carpet(held(c)) { lay_carpet(c, p, id, 0, 0.25) } else { sit(c, p, 0.55, yaw(facing_of(id))) }
}

/// 桌上最多摆几样；第 5 格是桌布。
pub const ON_TABLE: usize = 4;

/// `TableBlock.useWithOther`：最多摆 4 样，空手拿走最后放的。
pub fn use_table(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let h = held(c);
    if is_carpet(h.clone()) {
        return lay_carpet(c, p, id, ON_TABLE, 0.75);
    }
    let last = be(c, p).items[..ON_TABLE].iter().rposition(Option::is_some);
    match (h, last) {
        (None, Some(i)) => {
            let s = be(c, p).items[i].take();
            sound(c, p, "entity.item_frame.remove_item", 1.0, 1.0);
            if let Some(s) = s {
                pop_at(c, p, 0.75, s);
            }
            DONE
        }
        (Some(s), _) if last.is_none_or(|i| i + 1 < ON_TABLE) => {
            be(c, p).items[last.map_or(0, |i| i + 1)] = s.with(1);
            spend(c, 1);
            sound(c, p, "entity.item_frame.add_item", 1.0, 1.0);
            DONE
        }
        _ => PASS,
    }
}

/// `useWithCarpets`：铺地毯，换颜色把原来的弹出来。
fn lay_carpet(c: &mut BlockCtx, p: IVec3, id: BlockId, slot: usize, up: f64) -> InteractionResult {
    let h = held(c);
    let old = be(c, p).items[slot].clone();
    if on(id, "has_carpet") && old.is_some() && name_of(old.clone()) == name_of(h.clone()) {
        return PASS;
    }
    if let Some(o) = old {
        pop_at(c, p, up, o);
    }
    be(c, p).items[slot] = h.and_then(|s| s.with(1));
    c.set(p, withb(id, "has_carpet", true));
    sound(c, p, "block.wool.place", 1.0, 1.0);
    spend(c, 1);
    DONE
}

/// `LongBenchBlock.updateConnections`。
pub fn bench_links(v: &BlockView, p: IVec3, id: BlockId) -> BlockId {
    let ax = reg().get(id, "axis").unwrap_or("x");
    let neg = if ax == "x" { W } else { N };
    let link = |d: usize| {
        let s = v.get(p + vec(d));
        same_block(s, id) && reg().is(s, "axis", ax)
    };
    let n = match (link(neg), link(opposite(neg))) {
        (true, true) => 2,
        (true, false) => 1,
        (false, true) => 3,
        _ => 0,
    };
    set_num(id, "position", n)
}

pub fn bench_placement(c: &PlaceCtx, id: BlockId) -> BlockId {
    let a = if axis(cw(c.horizontal_direction())) == axis(E) { "x" } else { "z" };
    bench_links(&c.view, c.pos, with(id, "axis", a))
}

/// `TableBlock.checkEastWestState` / `checkNorthSouthState`：顺着 `ew` 那个方向和两边的桌子连成一条。
pub fn table_links(v: &BlockView, p: IVec3, id: BlockId, ew: bool) -> BlockId {
    let (mine, other, neg) = if ew { ("x", "z", W) } else { ("z", "x", N) };
    if reg().is(id, "axis", other) && num(id, "position") != 0 {
        return id;
    }
    let link = |d: usize| {
        let s = v.get(p + vec(d));
        same_block(s, id) && (!reg().is(s, "axis", other) || num(s, "position") == 0)
    };
    match (link(opposite(neg)), link(neg)) {
        (true, true) => with(set_num(id, "position", 2), "axis", mine),
        (true, false) => with(set_num(id, "position", 1), "axis", mine),
        (false, true) => with(set_num(id, "position", 3), "axis", mine),
        _ => set_num(id, "position", 0),
    }
}

// ---- 八仙桌 ----

/// 四格：(往前几格, 往左几格, 名字)。
const EIGHT: [(i32, i32, &str); 4] = [(0, 0, "right_bottom"), (0, 1, "left_bottom"), (1, 0, "right_top"), (1, 1, "left_top")];

fn eight_off(f: usize, fwd: i32, left: i32) -> IVec3 {
    vec(f) * fwd + vec(ccw(f)) * left
}

/// 朝人看的方向，往前、往左各占一格。
pub fn eight_placement(c: &PlaceCtx, id: BlockId) -> Option<BlockId> {
    let f = c.horizontal_direction();
    let ok = EIGHT.iter().all(|e| replaceable(c.view.get(c.pos + eight_off(f, e.0, e.1))));
    ok.then(|| with(face(id, f), "part", "right_bottom"))
}

pub fn eight_placed(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    for e in &EIGHT[1..] {
        c.set(p + eight_off(facing_of(id), e.0, e.1), with(id, "part", e.2));
    }
}

/// 四格里哪格没了整张都没。
pub fn eight_shape(id: BlockId, d: usize, n: BlockId) -> BlockId {
    let f = facing_of(id);
    let (a, b) = EIGHT.iter().find(|e| reg().is(id, "part", e.2)).map_or((0, 0), |e| (e.0, e.1));
    let (a, b) = (a + vec(d).dot(vec(f)), b + vec(d).dot(vec(ccw(f))));
    let inside = horizontal(d) && (0..2).contains(&a) && (0..2).contains(&b);
    if inside && !(same_block(n, id) && facing_of(n) == f) { AIR } else { id }
}

// ---- 盘子、竹筒饭 ----

/// `PlateBlock.useItemOn`：拿着同样的往上添，不然拿走一份，空盘子收掉。
pub fn use_plate(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let (max, give) = plate(id);
    let count = num(id, "servings");
    let h = held(c);
    if count < max && give.len() == 1 && name_of(h.clone()) == give[0] {
        spend(c, 1);
        sound(c, p, "entity.item_frame.add_item", 1.0, 1.0);
        c.set(p, set_num(id, "servings", count + 1));
    } else if count > 0 {
        for s in give.iter().filter_map(|g| Stack::named(g, 1)) {
            if h.is_none() { c.give(s) } else { c.drop(p, s) }
        }
        sound(c, p, "entity.item_frame.remove_item", 1.0, 1.0);
        c.set(p, set_num(id, "servings", count - 1));
    } else {
        c.destroy_block(p, true);
    }
    DONE
}

/// 坐着吃桌上的盘子：吃的是哪一份（`PlateBlock` 的随便一份），没有就是 None。
pub fn plate_food(id: BlockId) -> &'static [&'static str] {
    if num(id, "servings") > 0 { plate(id).1 } else { &[] }
}

/// `StackableFoodBlock.useItemOn`：竹筒饭摞起来，空手拿走一个。
pub fn use_stack(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let count = num(id, "count");
    let h = held(c);
    if name_of(h.clone()) == reg().block(id).name && count < max_num(id, "count") {
        c.set(p, set_num(id, "count", count + 1));
        placed(c, p, id);
        spend(c, 1);
        return DONE;
    }
    if h.is_some() {
        return PASS;
    }
    c.set(p, if count > 1 { set_num(id, "count", count - 1) } else { AIR });
    if let Some(s) = own(id, 1) {
        c.give(s);
    }
    DONE
}

// ---- 杯子 ----

/// 和方块同名的物品。
fn own(id: BlockId, n: u32) -> Slot {
    if n == 0 { None } else { st(block_name(id)?, n as u8) }
}

/// 拿着的是哪种茶，对应的方块。
fn tea_block(s: Slot) -> Option<BlockId> {
    reg().default_of(name_of(s)).filter(|t| kind(*t) == K::Teacup)
}

/// 手里的茶壶倒出来是哪种茶。
fn poured(s: Slot) -> Option<BlockId> {
    s.filter(|s| s.name() == "kaleidoscope_cookery:teapot").and_then(|s| teapot::pour_out(&s)).and_then(|t| tea_block(Some(Stack::new(t, 1))))
}

fn is_teapot(s: Slot) -> bool {
    name_of(s) == "kaleidoscope_cookery:teapot"
}

/// `EmptyCupBlock.useItemOn`。
pub fn use_cup(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let count = num(id, "cup_count");
    let h = held(c);
    // 拿茶壶倒：空杯子变成那种茶（多出来的空杯还给人）
    if is_teapot(h.clone()) {
        let Some(t) = poured(h) else { return DONE };
        let max = max_num(t, "cup_count");
        if let Some(s) = own(id, count.saturating_sub(max)) {
            c.give(s);
        }
        teapot::pour(c, p);
        c.set(p, face(set_num(set_num(t, "cup_count", count.min(max)), "tea_count", 1), facing_of(id)));
        return DONE;
    }
    if let Some(t) = tea_block(h.clone()) {
        if count < max_num(t, "cup_count") {
            c.set(p, face(set_num(set_num(t, "cup_count", count + 1), "tea_count", 1), facing_of(id)));
            placed(c, p, id);
            spend(c, 1);
        }
        return DONE;
    }
    if name_of(h.clone()) == "kaleidoscope_cookery:empty_cup" {
        if count < 4 {
            c.set(p, set_num(id, "cup_count", count + 1));
            placed(c, p, id);
            spend(c, 1);
        }
        return DONE;
    }
    if h.is_some() {
        return PASS;
    }
    hand_give(c, own(id, 1));
    c.set(p, if count == 1 { AIR } else { set_num(id, "cup_count", count - 1) });
    c.broke(p, id);
    DONE
}

/// `TeacupBlock.useItemOn`。
pub fn use_teacup(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let (cups, teas, max) = (num(id, "cup_count"), num(id, "tea_count"), max_num(id, "cup_count"));
    let h = held(c);
    if teas < cups && poured(h.clone()).is_some_and(|b| same_block(b, id)) {
        c.set(p, set_num(id, "tea_count", teas + 1));
        teapot::pour(c, p);
        return DONE;
    }
    if name_of(h.clone()) == "kaleidoscope_cookery:empty_cup" && cups < max {
        c.set(p, set_num(id, "cup_count", cups + 1));
        placed(c, p, id);
        spend(c, 1);
        return DONE;
    }
    if name_of(h.clone()) == reg().block(id).name {
        if cups < max {
            c.set(p, set_num(set_num(id, "cup_count", cups + 1), "tea_count", teas + 1));
            placed(c, p, id);
            spend(c, 1);
        }
        return DONE;
    }
    match (h, own(id, 1)) {
        (Some(_), Some(t)) => c.drop(p, t),
        (_, t) => hand_give(c, t),
    }
    let next = if cups == 1 {
        AIR
    } else if teas == 1 {
        face(set_num(base("empty_cup"), "cup_count", cups - 1), facing_of(id))
    } else {
        set_num(set_num(id, "tea_count", teas - 1), "cup_count", cups - 1)
    };
    c.set(p, next);
    c.broke(p, id);
    DONE
}

/// `ClayPotMilkTeaBlock.useWithoutItem`：整罐拿起来。
pub fn use_milk_tea(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if let Some(s) = own(id, 1) {
        c.give(s);
    }
    c.set(p, AIR);
    sound(c, p, "block.decorated_pot.break", 1.0, 1.0);
    DONE
}

/// 拆掉时按状态多掉的（各自的 `getDrops`）。
pub fn drops(id: BlockId) -> Vec<Stack> {
    let mut out = Vec::new();
    match kind(id) {
        K::Plate => {
            let n = num(id, "servings") as u8;
            out.extend(plate(id).1.iter().filter(|_| n > 0).filter_map(|g| Stack::named(g, n)));
        }
        K::Stack => out.extend(own(id, num(id, "count"))),
        K::Cup => out.extend(own(id, num(id, "cup_count"))),
        K::Teacup => {
            let (cups, teas) = (num(id, "cup_count"), num(id, "tea_count"));
            out.extend(st("empty_cup", cups.saturating_sub(teas) as u8).filter(|s| s.count > 0));
            out.extend(own(id, teas));
        }
        _ => {}
    }
    out
}
