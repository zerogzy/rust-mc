//! 作物和花椒树：菜籽、洋葱、红薯和小麦一样长；折耳根还能种在灵魂沙上，有红的；花椒叶长花椒、扎人、绊脚
//! （`world/*CropBlock`、PepperLeavesBlock、PepperSaplingBlock、PepperTreeFeature、StrippingHandler）。

use kaleidoscope_cookery::hand::*;
use modapi::combat::Edits;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, BlockView, Cause, Cmd, EditCx, IVec3, InsideCtx, InsideEntity, InteractionResult, Prio, Registrar, UseItemOn, reg};

use crate::blocks::{K, kind};
use crate::skewer::make;
use crate::table::base;

fn soul(id: BlockId) -> bool {
    // 引擎没有灵魂沙（docs/总纲/内容取舍.md 不做下界），别的模组加了同名的就认
    reg().block(id).name == "soul_sand"
}

/// HouttuyniaCropBlock.canSurvive：灵魂沙上怎么都行，耕地上要亮。
pub fn houttuynia_stays(v: &BlockView, p: IVec3) -> bool {
    let under = v.get(p + vec(DOWN));
    soul(under) || reg().block(under).is("FarmlandBlock") && v.raw_brightness(p) >= 8
}

/// 三成是红的，灵魂沙上一定红。
pub fn houttuynia_placed(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let red = soul(c.get(p + vec(DOWN))) || c.random_float() < 0.3;
    c.set(p, withb(id, "red_variant", red));
}

// ---- 花椒叶 ----

pub fn leaves_grow(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let mut id = id;
    if !on(id, "has_pepper") && c.random(20) == 0 {
        id = withb(id, "has_pepper", true);
        c.set(p, id);
    }
    // 离树干太远的枯掉（LeavesBlock.randomTick）
    if !on(id, "persistent") && num(id, "distance") == 7 {
        c.destroy_block(p, true);
    }
}

pub fn pick_pepper(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if !on(id, "has_pepper") {
        return InteractionResult::Pass;
    }
    let n = 1 + c.random(2) as u8;
    c.drop(p, make("sichuan_pepper", n));
    c.set(p, withb(id, "has_pepper", false));
    let pitch = 0.8 + c.random_float() * 0.4;
    sound(c, p, "block.sweet_berry_bush.pick_berries", 1.0, pitch);
    InteractionResult::Success
}

/// 一秒扎一下，狐狸和蜜蜂不怕。
pub fn sting(e: &mut dyn InsideEntity) {
    if !matches!(e.type_name(), "fox" | "bee") && e.tick_count().is_multiple_of(20) {
        e.hurt(Cause::BerryBush, 1.0);
    }
}

fn inside(c: &mut InsideCtx) {
    if c.first {
        sting(c.entity);
    }
}

// ---- 花椒树 ----

pub fn sapling_stays(v: &BlockView, p: IVec3) -> bool {
    tag(v.get(p + vec(DOWN)), "supports_vegetation")
}

/// advanceTree：先长大一截，再长成树；长不成就还是树苗。
pub fn sapling_grows(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if num(id, "stage") == 0 {
        c.set(p, set_num(id, "stage", 1));
        return;
    }
    c.set(p, AIR);
    if !pepper_tree(c.edits(), p) {
        c.set(p, id);
    }
}

pub fn sapling_ticks(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if c.view().raw_brightness(p + vec(UP)) >= 9 && c.random(7) == 0 {
        sapling_grows(c, p, id);
    }
}

/// PepperTreeFeature.place：树干 3～4 格，顶上一圈叶子加十字冠，下面零散几片；`o` = 树干底。
pub fn pepper_tree(e: &mut Edits, o: IVec3) -> bool {
    let height = 2 + e.int(2);
    if (0..height + 3).any(|y| !replaceable(e.get(o + IVec3::Y * y))) {
        return false;
    }
    // 1.21.1 的 #dirt 在 26.3 叫 substrate_overworld
    if !tag(e.get(o - IVec3::Y), "substrate_overworld") {
        return false;
    }
    let log = base("pepper_log");
    for y in 0..=height {
        e.set(o + IVec3::Y * y, log);
    }
    // 离树干最近的曼哈顿距离，最多 7
    let far = |q: IVec3| (0..=height).map(|y| (q - o - IVec3::Y * y).abs().element_sum()).min().unwrap_or(7).clamp(1, 7) as u32;
    let leaf = |e: &mut Edits, d: IVec3| {
        let q = o + d;
        if e.get(q) == AIR {
            let pepper = e.int(4) == 0;
            e.set(q, withb(set_num(base("pepper_leaves"), "distance", far(q)), "has_pepper", pepper));
        }
    };
    for dx in -1..=1 {
        for dz in -1..=1 {
            leaf(e, IVec3::new(dx, height, dz));
        }
    }
    for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
        leaf(e, IVec3::new(dx, height + 1, dz));
    }
    for dx in -1..=1 {
        for dz in -1..=1 {
            if (dx != 0 || dz != 0) && e.float() >= 0.4 {
                leaf(e, IVec3::new(dx, height - 1, dz));
            }
        }
    }
    if height > 2 {
        for d in [-1, 1] {
            if e.float() >= 0.5 {
                leaf(e, IVec3::new(d, height - 2, 0));
                leaf(e, IVec3::new(0, height - 2, d));
            }
        }
    }
    true
}

/// 选中的那件掉 1 点耐久。
pub fn wear(cx: &mut EditCx) {
    let i = cx.items.selected;
    if cx.player.mode == modapi::GameMode::Creative {
        return;
    }
    if let Some(s) = cx.items.slots[i].clone() {
        cx.items.slots[i] = cx.edits.lv.wear(s, 1);
        if cx.items.slots[i].is_none() {
            cx.edits.lv.sound_at(cx.player.pos, "entity.item.break", 0.8, 1.0);
        }
    }
}

pub fn register(r: &mut Registrar) {
    r.entity_inside_blocks("kaleidoscope_grilling:pepper_leaves", inside);
    // StrippingHandler：花椒原木剥了皮是去皮橡木原木
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        if ev.cancel || kind(ev.state) != K::Log || !ev.actor.held.clone().is_some_and(|s| s.name().ends_with("_axe")) {
            return;
        }
        ev.cancel = true;
        let (p, axis) = (ev.pos, reg().get(ev.state, "axis").unwrap_or("y"));
        ctx.cmd(Cmd::edit(move |cx| {
            cx.edits.set(p, with(base_vanilla("stripped_oak_log"), "axis", axis));
            cx.edits.lv.sound(p, "item.axe.strip", 1.0, 1.0);
            wear(cx);
        }));
        ctx.cmd(Cmd::Swing { offhand: false });
    });
}
