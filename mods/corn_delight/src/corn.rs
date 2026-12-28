//! 两格高的玉米（CornCrop，mmlib 的 HighCropBlock）。

use farmersdelight::hand::{num, on, set_num, withb};
use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{AIR, BlockId, BlockView, IVec3, reg};

use crate::NS;

/// CornCrop.getGrowUpperAge：下半截长到 4 龄才冒上半截。
pub const UPPER_AGE: u32 = 4;

pub fn is_corn(id: BlockId) -> bool {
    reg().block(id).name.strip_prefix(NS) == Some("corn_crop")
}

/// 上半截要下面是没长上半截的、够 4 龄的玉米；下半截种在耕地上。
pub fn stays(v: &BlockView, p: IVec3) -> bool {
    let under = v.get(p + vec(DOWN));
    let bright = v.raw_brightness(p) >= 8 || v.can_see_sky(p);
    bright && if is_corn(under) { !on(under, "upper") && num(under, "age") >= UPPER_AGE } else { reg().tag(under, "supports_crops") }
}

fn fresh(id: BlockId) -> BlockId {
    withb(reg().block(id).base, "upper", true)
}

pub fn grow(e: &mut Edits, p: IVec3, id: BlockId) {
    if e.raw_light(p) < 9 {
        return;
    }
    let n = (25.0 / e.growth_speed(p, id)) as i32 + 1;
    let age = num(id, "age");
    if age < 7 && e.lv.int(n) == 0 {
        e.set(p, set_num(id, "age", age + 1));
    }
    let up = p + vec(UP);
    if !on(id, "upper") && age >= UPPER_AGE && e.lv.int(n) == 0 && e.get(up) == AIR && e.survives(fresh(id), up) {
        e.set(up, fresh(id));
    }
}

/// 骨粉还有没有用：有上半截看上半截。
pub fn can_grow(v: &BlockView, p: IVec3, id: BlockId) -> bool {
    let top = v.get(p + vec(UP));
    if is_corn(top) { num(top, "age") < 7 } else { !on(id, "upper") || num(id, "age") < 7 }
}

/// 下半截长满了接着催上半截（没有就长出来，余下的龄数给它）。
pub fn meal(e: &mut Edits, p: IVec3, id: BlockId) {
    let grow = (num(id, "age") + 2 + e.lv.int(4) as u32).min(15);
    if grow <= 7 {
        return e.set(p, set_num(id, "age", grow));
    }
    e.set(p, set_num(id, "age", 7));
    if on(id, "upper") {
        return;
    }
    let up = p + vec(UP);
    let top = e.get(up);
    if is_corn(top) {
        meal(e, up, top);
    } else if top == AIR && e.survives(fresh(id), up) {
        e.set(up, set_num(fresh(id), "age", grow - 8));
    }
}
