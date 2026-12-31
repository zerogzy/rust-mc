//! 垃圾桶和茶旗。
//!
//! 垃圾桶：三格；data[0]、data[1]、data[2] = 放进去、拿出来、摔进去那一刻（时间低 16 位，0 = 没有），画面拿来放动画。
//! 茶旗：data[0] 底色 + 1（0 = 红），data[1] 图案 + 1（0 = 默认的「茶」字）。

use modapi::dir::*;
use modapi::{BlockCtx, BlockId, DVec3, IVec3, InteractionResult, LevelTick, Slot, Stack};

use crate::blocks::{K, kind};
use crate::deco::DYES;
use crate::hand::*;
use crate::shelf::fill;
use crate::table::st;

const DONE: InteractionResult = InteractionResult::Success;
const PASS: InteractionResult = InteractionResult::Pass;

// ---- 垃圾桶 ----

pub const TRASH: usize = 3;

/// 动画开始的刻（不能是 0）。
fn stamp(time: u64) -> u16 {
    (time as u16).max(1)
}

fn lid(c: &mut BlockCtx, p: IVec3, name: &str, pitch: f32) {
    c.puff("smoke", p.as_dvec3() + DVec3::new(0.5, 1.25, 0.5), DVec3::new(0.25, 0.05, 0.25), 3);
    sound(c, p, name, 1.0, pitch);
    c.edits().analog_changed(p);
}

/// `TrashCanBlock.useItemOn`：空手潜行拿出最后放的那组，手里有东西就整组扔进去（放不下就挤掉最早的）。
pub fn use_trash(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let time = stamp(c.game_time());
    let Some(s) = held(c) else {
        if !shift(c) {
            return PASS;
        }
        let b = be(c, p);
        let Some(s) = b.items[..TRASH].iter_mut().rev().find_map(Option::take) else { return DONE };
        b.data[1] = time;
        c.set_held(Some(s));
        lid(c, p, "block.barrel.close", 0.8);
        return DONE;
    };
    let cells = &mut be(c, p).items[..TRASH];
    let left = fill(cells, s.clone());
    if left == s.count {
        // 满了：往前挤一格，最早的那组没了
        cells.rotate_left(1);
        cells[TRASH - 1] = Some(s.clone());
    }
    be(c, p).data[0] = time;
    c.set_held(if left == s.count { None } else { s.with(left) });
    lid(c, p, "block.barrel.open", 0.5);
    DONE
}

/// `TrashCanBlock.fallOn`：从 1 格以上摔进去就坐在里面。
pub fn fall_in(c: &mut BlockCtx, p: IVec3, id: BlockId, distance: f64) {
    if distance > 1.0 {
        let time = stamp(c.game_time());
        be(c, p).data[2] = time;
        c.sit(p.as_dvec3() + DVec3::new(0.5, 0.875, 0.5), Some(yaw(facing_of(id))));
    }
}

/// 跟着红石信号开关。
pub fn signal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let power = c.has_neighbor_signal(p);
    if power != on(id, "powered") {
        c.set(p, withb(id, "powered", power));
    }
}

/// `TrashCanBlock.entityInside`（通电时）：掉在桶顶上那 1/16 格里的掉落物，桶里有同样的东西就收进那一格，
/// 放不下的也一起没了（原模组就是直接 discard）。
pub fn swallow(t: &mut LevelTick) {
    let e = &mut *t.edits;
    for k in 0..e.lv.loose.len() {
        let (pos, Some(s)) = (e.lv.loose[k].pos, e.lv.loose[k].stack.clone()) else { continue };
        let q = (pos + DVec3::new(0.0, 0.01, 0.0)).floor().as_ivec3();
        let id = e.get(q);
        if kind(id) != K::Trash || !on(id, "powered") || pos.y + 0.25 <= q.y as f64 + 15.0 / 16.0 {
            continue;
        }
        let Some(cell) = e.entity(q).items[..TRASH].iter_mut().flatten().find(|x| x.id == s.id) else { continue };
        if cell.same(&s) {
            cell.count += s.count.min(cell.max().saturating_sub(cell.count));
        }
        e.lv.loose[k].stack = None;
        e.lv.puff("cloud", pos + DVec3::new(0.0, 0.2125, 0.0), DVec3::splat(0.1), 1);
        e.analog_changed(q);
    }
}

// ---- 茶旗 ----

/// 认得的旗帜图案。
pub const PATTERNS: [&str; 8] = ["creeper", "skull", "flower", "mojang", "globe", "piglin", "flow", "guster"];
const RED: usize = 14;

/// 底色（染料编号）。
pub fn color(data: u16) -> usize {
    if data == 0 { RED } else { (data as usize - 1).min(15) }
}

/// 图案贴图名。
pub fn pattern(data: u16) -> &'static str {
    PATTERNS.get((data as usize).wrapping_sub(1)).copied().unwrap_or("tea")
}

fn pattern_item(data: u16) -> Slot {
    if data == 0 { None } else { Stack::named(&format!("{}_banner_pattern", pattern(data)), 1) }
}

/// `TeaBannerBlock.useItemOn`：染料换底色，旗帜图案换图案（换下来的弹出来），剪刀剪掉图案。
pub fn use_banner(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let h = held(c);
    let name = name_of(h);
    let [dye, old, ..] = be(c, p).data;
    if let Some(k) = name.strip_suffix("_dye").and_then(|n| DYES.iter().position(|d| *d == n)) {
        if color(dye) == k {
            return PASS;
        }
        be(c, p).data[0] = k as u16 + 1;
        spend(c, 1);
        sound(c, p, "item.dye.use", 1.0, 1.0);
        return DONE;
    }
    let new = match name.strip_suffix("_banner_pattern").and_then(|n| PATTERNS.iter().position(|d| *d == n)) {
        Some(k) => k as u16 + 1,
        None if name == "shears" => 0,
        None => return PASS,
    };
    if new == old {
        return PASS;
    }
    be(c, p).data[1] = new;
    if let Some(s) = pattern_item(old) {
        c.drop(p, s);
    }
    if new == 0 {
        c.hurt_held(1);
        sound(c, p, "entity.sheep.shear", 1.0, 1.0);
    } else {
        spend(c, 1);
        sound(c, p, "block.wool.place", 1.0, 1.0);
    }
    DONE
}

const BANNER: &str = "kaleidoscope_cookery:banner";

/// 茶旗物品上记的 [底色, 图案]，数法和方块实体一样。
pub fn banner_of(s: &Stack) -> [u16; 2] {
    note(s, BANNER).unwrap_or_default()
}

pub fn banner_placed(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    let [dye, pattern] = banner_of(s);
    let b = be(c, p);
    (b.data[0], b.data[1]) = (dye.min(16), pattern.min(PATTERNS.len() as u16));
}

/// 掉一面带着底色和图案的茶旗（战利品表是空的，全靠 getDrops）。
pub fn banner_drop(data: &[u16; 4]) -> Slot {
    let d = [data[0], data[1]];
    st("tea_banner", 1).map(|s| with_note(s, BANNER, (d != [0; 2]).then_some(&d)))
}
