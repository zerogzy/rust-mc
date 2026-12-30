//! 调料瓶（SeasoningBottleBlock、SeasoningBottleBlockEntity、SeasoningData、SeasoningUse）。
//! 方块实体 items[0..4] = 叠着的瓶子，下面的先放。

use kaleidoscope_cookery::hand::*;
use modapi::{AIR, BlockCtx, IVec3, InteractionResult, Stack};

use crate::kit::{msg, voice};
use crate::rec::{Rec, edit, put, rec};
use crate::skewer::{make, own};

/// SeasoningTooltip.REQUIRED：青椒粉、花椒、洋葱粉三样底料。
pub const BASE: [&str; 3] = ["kaleidoscope_grilling:green_chili_powder", "kaleidoscope_grilling:sichuan_pepper", "kaleidoscope_grilling:onion_powder"];

/// 一瓶撒几次、装几样。
pub const USES: usize = 16;
pub const ROOM: usize = 8;

/// `seasoning_effects`：调料里每样东西算哪一类。
pub fn kind_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "redstone" => "speed",
        "gunpowder" => "strength",
        "kaleidoscope_grilling:houttuynia_powder" => "duration",
        "kaleidoscope_grilling:totem_powder" => "totem",
        "kaleidoscope_grilling:dragon_egg_powder" => "vitality",
        "kaleidoscope_grilling:sichuan_pepper" => "numbness",
        _ => return None,
    })
}

/// GrillingDataManager.seasoningCount：调料里某一类有几份。
pub fn count(season: &[String], kind: &str) -> usize {
    season.iter().filter(|n| kind_of(n) == Some(kind)).count()
}

pub fn missing(season: &[String]) -> Vec<&'static str> {
    BASE.iter().copied().filter(|b| !season.iter().any(|s| s == b)).collect()
}

/// 三样底料，加上有效果的。
pub fn valid(name: &str) -> bool {
    BASE.contains(&name) || kind_of(name).is_some()
}

pub fn is_bottle(s: &Stack) -> bool {
    matches!(own(s), "empty_seasoning_bottle" | "pending_seasoning" | "special_seasoning")
}

/// 还能撒几次。
pub fn left(s: &Stack) -> usize {
    USES.saturating_sub(rec(s).uses as usize)
}

/// 撒掉 `n` 次；用光了剩空瓶。
pub fn used(mut s: Stack, n: usize) -> Stack {
    if left(&s) <= n {
        return make("empty_seasoning_bottle", 1);
    }
    edit(&mut s, |r| r.uses += n as u8);
    s
}

/// normalizeForPickup：空瓶里底料齐了就成了待摇匀的调料。
fn settle(s: Stack) -> Stack {
    let r = rec(&s);
    if own(&s) == "empty_seasoning_bottle" && missing(&r.season).is_empty() { put(make("pending_seasoning", 1), &r) } else { s }
}

/// PendingSeasoningItem.finishUsingItem：摇匀了，随机一种瓶子。
pub fn shaken(s: &Stack, look: u8) -> Stack {
    put(make("special_seasoning", 1), &Rec { season: rec(s).season, look, ..Rec::default() })
}

/// 往锅里撒一次（SeasoningUse.apply）。
pub fn season_pot(c: &mut BlockCtx, p: IVec3) -> Option<InteractionResult> {
    let s = held(c).filter(|s| own(s) == "special_seasoning" && !offhand(c))?;
    let season = rec(&s).season;
    if !season.is_empty() {
        home(c, p).season = season;
        sound(c, p, voice!("season"), 0.85, 1.0);
        if !c.creative() {
            c.set_held(Some(used(s, 1)));
        }
    }
    Some(InteractionResult::Success)
}

fn bottles(c: &mut BlockCtx, p: IVec3) -> usize {
    be(c, p).items.iter().flatten().count()
}

/// 方块的 `count` 跟着瓶子数。
pub fn sync(c: &mut BlockCtx, p: IVec3) {
    let n = bottles(c, p).max(1) as u32;
    let id = c.get(p);
    c.set(p, set_num(id, "count", n));
}

/// 放下去那一瓶。
pub fn placed(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    be(c, p).items[0] = s.with(1);
}

pub fn use_bottle(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    const DONE: InteractionResult = InteractionResult::Success;
    let n = bottles(c, p);
    let Some(h) = held(c) else {
        // 空手拿走最上面一瓶，拿完了方块就没了
        let Some(top) = n.checked_sub(1).and_then(|i| be(c, p).items[i].take()) else { return InteractionResult::Pass };
        let s = settle(top);
        if n == 1 {
            c.set(p, AIR);
        } else {
            sync(c, p);
        }
        c.set_held(Some(s.clone()));
        sound(c, p, voice!("seasoning_bottle_place"), 1.0, 1.0);
        let season = rec(&s).season;
        if !season.is_empty() && !missing(&season).is_empty() {
            say(c, msg!("missing_base_seasoning"), vec![]);
        }
        return DONE;
    };
    if is_bottle(&h) {
        if n < 4 {
            be(c, p).items[n] = h.with(1);
            sync(c, p);
            spend(c, 1);
            sound(c, p, voice!("seasoning_bottle_stack"), 1.0, 1.0);
        }
        return DONE;
    }
    // 往最上面那瓶里加
    let Some(mut top) = n.checked_sub(1).and_then(|i| be(c, p).items[i].clone()) else { return InteractionResult::Pass };
    let have = rec(&top).season.len();
    if own(&top) != "special_seasoning" && have < ROOM && valid(h.name()) {
        edit(&mut top, |r| r.season.push(h.name().to_string()));
        be(c, p).items[n - 1] = Some(settle(top));
        spend(c, 1);
        sound(c, p, voice!("action_success"), 0.65, 1.0);
    } else {
        say(c, if have >= ROOM { msg!("bottle_full") } else { msg!("invalid_seasoning") }, vec![]);
    }
    DONE
}
