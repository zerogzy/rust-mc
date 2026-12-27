//! 种田：耕地长杂草、骨粉催不到头、熟肥、收成偶尔多一份、镰刀割一片。
// 照抄 Farmers Dislikes（农夫琐事2）event/{CropEvents,HarvestEvents}.java、item/{SickleItem,MatureCompostItem}.java、mixin/{FarmBlockMixin,ComposterBlockMixin}.java

use crate::util::*;
use crate::{blocks, tips};
use modapi::{
    AIR, AttachKey, AttachmentType, BlockBroken, BlockCtx, BlockId, BonemealEvent, Cmd, ComposterExtract, DVec3, FarmlandRandomTick, IVec3, ItemUse, Prio, Registrar, Stack, reg,
};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// 耕地每次随机刻长杂草的机会：几分之一。
const WEEDS: f32 = 512.0;
/// 多收一份的机会：平常、施过熟肥。
const BOUNTY: [f32; 2] = [0.06, 0.18];

/// 施过熟肥、还没收成的耕地。
static FERTILE: OnceLock<AttachKey<BTreeSet<[i32; 3]>>> = OnceLock::new();

/// 骨粉催到倒数第二段就停：(现在几, 最多几, 原版一次催几段从几到几)。
fn limit(id: BlockId) -> Option<(u32, u32, [u32; 2])> {
    let (max, step) = match reg().block(id).name {
        "wheat" | "carrots" | "potatoes" | "pumpkin_stem" | "melon_stem" => (6, [2, 5]),
        // 原版的甜菜先掷 2..=5 再除以 3
        "beetroots" => (2, [0, 1]),
        "torchflower_crop" => (1, [1, 1]),
        "pitcher_crop" => (3, [1, 1]),
        _ => return None,
    };
    Some((num(id, "age"), max, step))
}

/// 熟没熟、熟了主要收什么（瓜藤没有）。
fn ripe(id: BlockId) -> Option<&'static str> {
    let (max, crop) = match reg().block(id).name {
        "wheat" => (7, "wheat"),
        "carrots" => (7, "carrot"),
        "potatoes" => (7, "potato"),
        "beetroots" => (3, "beetroot"),
        "pitcher_crop" => (4, "pitcher_plant"),
        "pumpkin_stem" | "melon_stem" => (7, ""),
        "attached_pumpkin_stem" | "attached_melon_stem" => return Some(""),
        _ => return None,
    };
    (num(id, "age") >= max).then_some(crop)
}

/// 催一次以后几段（不过倒数第二段）；`roll` 是 0..1 的随机数。
fn boosted(id: BlockId, roll: f32) -> Option<BlockId> {
    let (age, max, [a, b]) = limit(id)?;
    let n = 2 + (roll * 4.0) as u32;
    let n = if is(id, "beetroots") { n / 3 } else { n.clamp(a, b) };
    Some(set_num(id, "age", (age + n).min(max)))
}

/// 熟肥：点在耕地、地里的庄稼上，3×3 一起催一次，下次收成更好。返回有没有哪株到头了；没点在地里是 None。
pub fn compost_field(c: &mut BlockCtx, p: IVec3) -> Option<bool> {
    let mid = (0..3).map(|k| p - IVec3::Y * k).find(|&q| is(c.get(q), "farmland"))?;
    let mut full = false;
    for q in (-1..=1).flat_map(|x| (-1..=1).map(move |z| mid + IVec3::new(x, 0, z))) {
        if !is(c.get(q), "farmland") {
            continue;
        }
        if let Some(&k) = FERTILE.get() {
            c.level_data(k).insert(q.to_array());
        }
        let crop = q + IVec3::Y;
        let id = c.get(crop);
        let Some((age, max, _)) = limit(id) else { continue };
        if age < max {
            if is(id, "pitcher_crop") {
                c.perform_bonemeal(crop);
            } else {
                let roll = c.random_float();
                c.set(crop, boosted(id, roll).unwrap_or(id));
            }
        }
        full |= limit(c.get(crop)).is_some_and(|(age, max, _)| age >= max);
    }
    let at = mid.as_dvec3();
    c.sound_at(at + 0.5, "item.bone_meal.use", 1.0, 0.9);
    c.puff("happy", at + DVec3::new(0.5, 1.1, 0.5), DVec3::new(1.25, 0.2, 1.25), 12);
    Some(full)
}

/// 收了一株熟的：偶尔多给一份，施过熟肥的机会更大（用掉那份肥）。
fn bounty(c: &mut BlockCtx, p: IVec3, crop: &str) -> Option<Stack> {
    let rich = FERTILE.get().is_some_and(|&k| c.level_data(k).remove(&(p - IVec3::Y).to_array()));
    if c.random_float() >= BOUNTY[rich as usize] {
        return None;
    }
    c.puff("happy", p.as_dvec3() + DVec3::new(0.5, 0.8, 0.5), DVec3::new(0.25, 0.2, 0.25), 5);
    c.sound_at(p.as_dvec3() + 0.5, "entity.player.levelup", 0.8, 1.35);
    Stack::named(crop, 1)
}

/// 镰刀：一次割一片熟的，东西直接进背包。
pub fn reap(c: &mut BlockCtx, u: &mut ItemUse, p: IVec3, n: i32) -> bool {
    let ready = |id: BlockId| ["wheat", "carrots", "potatoes", "beetroots"].contains(&reg().block(id).name) && ripe(id).is_some();
    if !ready(c.get(p)) {
        return false;
    }
    let cells = |s: i32| (s..s + n).flat_map(move |x| (s..s + n).map(move |z| p + IVec3::new(x, 0, z)));
    // 边长是双数时挑割得最多的摆法
    let start = if n % 2 == 1 { -(n / 2) } else { (1 - n..=0).rev().max_by_key(|&s| cells(s).filter(|&q| ready(c.get(q))).count()).unwrap_or(0) };
    let mut lucky = false;
    for q in cells(start) {
        let id = c.get(q);
        let Some(crop) = ripe(id).filter(|_| ready(id)) else { continue };
        let tool = u.stack();
        if tool.is_none() {
            break;
        }
        let mut got = c.drops(q, id, tool);
        c.set(q, AIR);
        let more = bounty(c, q, crop);
        lucky |= more.is_some();
        got.extend(more);
        for s in got {
            u.cmd(Cmd::Give(s));
        }
        u.hurt_and_break(1);
    }
    u.cmd(tips::first("farmers_dislikes.msg.first_harvest"));
    c.sound_at(p.as_dvec3() + 0.5, "block.crop.break", 0.9, if lucky { 1.25 } else { 1.0 });
    true
}

pub fn register(r: &mut Registrar) {
    let _ = FERTILE.set(r.attachment("fertile", AttachmentType::builder(BTreeSet::<[i32; 3]>::new).serialize().build()));

    // 耕地上长出杂草：空着的、庄稼还没长到六成的
    r.on::<FarmlandRandomTick>(Prio::Normal, |ev, ctx| {
        if ctx.random() * WEEDS >= 1.0 {
            return;
        }
        let up = ev.pos + IVec3::Y;
        let id = ctx.block(up);
        let young = match limit(id) {
            Some((age, max, _)) => age as f32 <= (max + 1) as f32 * 0.6 && !reg().is(id, "half", "upper"),
            None => id == AIR,
        };
        let weed = base(if ctx.random() * 5.0 < 1.0 { "farmers_dislikes:fern_weeds" } else { "farmers_dislikes:short_weeds" });
        if young && blocks::weed_stands(ev.state) {
            ctx.cmd(Cmd::SetBlock(up, weed));
        }
    });

    // 骨粉最多催到倒数第二段
    r.on::<BonemealEvent>(Prio::Normal, |ev, ctx| {
        let Some((age, max, _)) = limit(ev.state).filter(|_| !ev.cancel) else { return };
        if age >= max {
            ev.set_successful(false);
            return ctx.cmd(tips::say("farmers_dislikes.msg.crop_final_stage_natural", &[]));
        }
        // 瓶子草一次只长一段，长出来的上半截归原版管
        if is(ev.state, "pitcher_crop") {
            return;
        }
        let roll = ctx.random();
        if let Some(new) = boosted(ev.state, roll) {
            ev.set_successful(true);
            ctx.cmd(Cmd::SetBlock(ev.pos, new));
            if num(new, "age") >= max {
                ctx.cmd(tips::say("farmers_dislikes.msg.crop_final_stage_natural", &[]));
            }
        }
    });

    // 堆肥桶出熟肥
    r.on::<ComposterExtract>(Prio::Normal, |ev, _| {
        if let Some(s) = one("farmers_dislikes:mature_compost") {
            ev.result = s;
        }
    });

    // 亲手挖掉（生存）
    r.on::<BlockBroken>(Prio::Normal, |ev, ctx| {
        if ev.actor.is_none_or(|a| a.creative()) {
            return;
        }
        if is(ev.state, "farmers_dislikes:dung_block") && reg().is(ev.state, "natural", "true") {
            ctx.cmd(tips::first("farmers_dislikes.msg.first_mature_compost"));
        }
        if let Some(crop) = ripe(ev.state) {
            let p = ev.pos;
            ctx.cmd(tips::first("farmers_dislikes.msg.first_harvest"));
            ctx.cmd(Cmd::edit(move |cx| {
                let mut c = cx.level();
                if let Some(s) = bounty(&mut c, p, crop) {
                    c.drop(p, s);
                }
            }));
        }
    });
}
