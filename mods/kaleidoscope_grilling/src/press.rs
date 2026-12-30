//! 榨油机、大缸（OilPressBlock、BigVatBlock）。
//! 榨油机 data = [油饼数, 进度 0..16, 完成倒计时, 等着放油的缸]；大缸 data = [多少毫桶（≤8000）, 装的什么（[`VAT`] 的下标）]。

use kaleidoscope_cookery::hand::*;
use kaleidoscope_cookery::stove::{oil_of, oil_pot};
use modapi::dir::*;
use modapi::{BlockCtx, DVec3, IVec3, InteractionResult, Stack};

use crate::blocks::{K, kind};
use crate::kit::{kit, msg, n as num_text};
use crate::skewer::{make, own};

const DONE: InteractionResult = InteractionResult::Success;
const CAKES: u16 = 4;
const FULL: u16 = 16;
pub const ROOM: u16 = 8000;
/// 一批出多少油。
const BATCH: u16 = 4000;

/// 大缸里能装的：空、水、三种油、岩浆。
pub const VAT: [&str; 6] = ["", "water", "canola", "secret_chili", "premium_chili", "lava"];
const CANOLA: u16 = 2;
/// 装着它的桶。
const BUCKETS: [&str; 6] = [
    "",
    "water_bucket",
    "kaleidoscope_grilling:canola_oil_bucket",
    "kaleidoscope_grilling:secret_chili_oil_bucket",
    "kaleidoscope_grilling:premium_chili_oil_bucket",
    "lava_bucket",
];

/// OilFillingHandler.type：哪种油桶（油壶里的编号）。
pub fn bucket_oil(s: &Stack) -> Option<u8> {
    BUCKETS[2..5].iter().position(|b| *b == s.name()).map(|i| i as u8 + 1)
}

/// 倒进油壶、大缸：油越多音越高，熔岩辣椒油是岩浆的声音。
pub fn pour_sound(oil: usize) -> &'static str {
    if oil == 3 { "item.bucket.empty_lava" } else { "item.bucket.empty" }
}

/// 一桶油进油壶：同一种油、装得下才行，返回新的油壶。
pub fn fill_pot(pot: Stack, oil: u8) -> Option<Stack> {
    let (n, ty) = oil_of(&pot);
    (n <= 56 && (n == 0 || ty == oil)).then(|| oil_pot(pot, n + 8, oil))
}

/// OilPressTools.progress：铁砧砸一下 4 分，几种石头 1 分。
fn power_of(name: &str) -> u16 {
    match name {
        "anvil" | "chipped_anvil" | "damaged_anvil" => 4,
        "stone" | "cobblestone" | "deepslate" | "cobbled_deepslate" | "blackstone" => 1,
        _ => 0,
    }
}

/// 方块的油饼数、压下去几格跟着方块实体。
fn sync(c: &mut BlockCtx, p: IVec3) {
    let d = be(c, p).data;
    let id = c.get(p);
    let to = set_num(set_num(id, "cake_count", d[0].min(CAKES) as u32), "press_stage", d[1].div_ceil(4).min(4) as u32);
    if to != id {
        c.set(p, to);
    }
}

/// tryFinish：附近（±4、±2、±4）找大缸倒 4 桶菜籽油；倒成了吐 4 个油渣，不然等着。返回要说的话。
fn finish(c: &mut BlockCtx, p: IVec3) -> Option<&'static str> {
    let mut why = None;
    let mut near: Vec<IVec3> = c.edits().lv.entities.keys().copied().filter(|q| (q - p).abs().cmple(IVec3::new(4, 2, 4)).all()).collect();
    near.sort_by_key(|q| (q.x, q.y, q.z));
    for q in near {
        if kind(c.get(q)) != K::Vat {
            continue;
        }
        let [have, what, ..] = be(c, q).data;
        if have > 0 && what != CANOLA {
            why = why.or(Some(msg!("press_wrong_vat")));
        } else if have + BATCH > ROOM {
            why = Some(msg!("press_vat_full"));
        } else {
            let b = be(c, q);
            (b.data[0], b.data[1]) = (have + BATCH, CANOLA);
            let f = vec(facing_of(c.get(p))).as_dvec3();
            throw(c, p.as_dvec3() + DVec3::new(0.5 + f.x * 0.72, 0.58, 0.5 + f.z * 0.72), DVec3::new(f.x * 0.22, 0.18, f.z * 0.22), make("oil_residue", 4));
            be(c, p).data = [0; 4];
            sound(c, p, "block.piston.contract", 0.8, 0.9);
            sync(c, p);
            return None;
        }
    }
    let b = be(c, p);
    (b.data[1], b.data[3]) = (FULL - 1, 1);
    sync(c, p);
    Some(why.unwrap_or(msg!("press_no_vat")))
}

pub fn tick(c: &mut BlockCtx, p: IVec3) {
    let k = kit(c, p);
    k.cool = k.cool.saturating_sub(1);
    let b = be(c, p);
    if b.data[2] > 0 {
        b.data[2] -= 1;
        if b.data[2] == 0 && b.data[1] >= FULL {
            finish(c, p);
        }
    }
    // tickPendingImpacts：抡下去 6 刻后才砸到
    let k = kit(c, p);
    if k.impact == 0 {
        return;
    }
    k.impact -= 1;
    let (hit, power) = (k.impact == 0, k.power);
    let b = be(c, p);
    if hit && b.data[0] == CAKES && b.data[3] == 0 {
        b.data[1] = (b.data[1] + power).min(FULL);
        if b.data[1] >= FULL && b.data[2] == 0 {
            b.data[2] = 10;
        }
        let pitch = 0.82 + c.random_float() * 0.12;
        sound(c, p, "block.anvil.land", 1.15, pitch);
        sync(c, p);
    }
}

fn status(c: &mut BlockCtx, cakes: u16, progress: u16) {
    say(c, msg!("press_status"), vec![num_text(cakes), num_text(progress), num_text(FULL)]);
}

pub fn use_press(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let [cakes, progress, _, waiting] = be(c, p).data;
    // 等着放缸：再看一眼
    if waiting != 0 {
        if let Some(why) = finish(c, p) {
            say(c, why, vec![]);
        }
        return DONE;
    }
    let h = held(c);
    if h.clone().is_some_and(|s| own(&s) == "oil_cake") {
        if cakes < CAKES {
            be(c, p).data[0] += 1;
            sync(c, p);
            spend(c, 1);
            sound(c, p, "block.grass.place", 0.8, 1.0);
        } else {
            say(c, msg!("press_full"), vec![]);
        }
        return DONE;
    }
    let power = power_of(name_of(h));
    if power == 0 {
        status(c, cakes, progress);
    } else if cakes < CAKES {
        say(c, msg!("press_need_full_batch"), vec![num_text(cakes), num_text(CAKES)]);
    } else if progress < FULL && kit(c, p).cool == 0 {
        let k = kit(c, p);
        (k.impact, k.power, k.cool) = (6, power, 10);
        status(c, cakes, (progress + power).min(FULL));
    }
    DONE
}

pub fn use_vat(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let [amount, what, ..] = be(c, p).data;
    let h = held(c);
    let name = name_of(h.clone());
    let reject = |c: &mut BlockCtx| say(c, msg!("big_vat_reject"), vec![]);
    let status = |c: &mut BlockCtx| say(c, msg!("big_vat_status"), vec![num_text(format!("{:.1}", amount as f32 / 1000.0)), num_text(8)]);
    // 油壶舀油（fillOilPot）：每 8 份一桶
    if let Some(s) = h.filter(|s| s.name() == "kaleidoscope_cookery:oil_pot" && (2..=4).contains(&what) && amount > 0) {
        let (count, ty) = oil_of(&s);
        let oil = what as u8 - 1;
        let buckets = (amount / 1000).min(64u16.saturating_sub(count) / 8);
        if (count == 0 || ty == oil) && buckets > 0 {
            let b = be(c, p);
            b.data[0] -= buckets * 1000;
            if b.data[0] == 0 {
                b.data[1] = 0;
            }
            let n = count + buckets * 8;
            c.set_held(Some(oil_pot(s, n, oil)));
            sound(c, p, pour_sound(oil as usize), 0.9, 0.8 + 0.5 * n as f32 / 64.0);
        } else {
            reject(c);
        }
        return DONE;
    }
    // 倒进去一桶
    if let Some(pour) = BUCKETS.iter().skip(1).position(|b| *b == name).map(|i| i as u16 + 1) {
        let oil = (2..=4).contains(&pour);
        if (amount == 0 || what == pour) && amount + 1000 <= ROOM {
            let b = be(c, p);
            (b.data[0], b.data[1]) = (amount + 1000, pour);
            if oil {
                sound(c, p, pour_sound(pour as usize - 1), 0.9, 0.8 + 0.5 * (amount + 1000) as f32 / ROOM as f32);
            } else {
                sound(c, p, if pour == 1 { "item.bucket.empty" } else { "item.bucket.empty_lava" }, 1.0, 1.0);
            }
            if !c.creative() {
                c.set_held(Stack::named("bucket", 1));
            }
        } else if oil {
            reject(c);
        } else {
            status(c);
        }
        return DONE;
    }
    // 空桶舀一桶出来；油没有舀的声音
    if name == "bucket" && amount >= 1000 && what > 0 {
        let b = be(c, p);
        b.data[0] -= 1000;
        if b.data[0] == 0 {
            b.data[1] = 0;
        }
        match what {
            1 => sound(c, p, "item.bucket.fill", 1.0, 1.0),
            5 => sound(c, p, "item.bucket.fill_lava", 1.0, 1.0),
            _ => {}
        }
        trade(c, Stack::named(BUCKETS[what as usize], 1));
        return DONE;
    }
    status(c);
    DONE
}

/// 物品里记着装了什么：[毫桶, 种类]。
const VAT_KEY: &str = "kaleidoscope_grilling:vat";

pub fn vat_item(s: Stack, d: &[u16; 4]) -> Stack {
    with_note(s, VAT_KEY, (d[0] > 0).then_some(&(d[0], d[1])))
}

pub fn vat_placed(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    let (n, what) = note::<(u16, u16)>(s, VAT_KEY).filter(|v| v.0 <= ROOM && (v.1 as usize) < VAT.len()).unwrap_or_default();
    let b = be(c, p);
    (b.data[0], b.data[1]) = (n, what);
}
