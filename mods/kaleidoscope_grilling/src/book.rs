//! 串谱（SkewerRecipeBookItem、SkewerRecipeBlock、SkewerRecipeCraftingRecipe）：记着一串，拿着木棍照着穿；能贴在墙上。
//! 记的那串装在物品的 `container` 里；挂墙上的方块实体 items[0] = 串谱。

use kaleidoscope_cookery::hand::*;
use kaleidoscope_cookery::recipe_item::record;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, Cmd, EditCx, GameMode, IVec3, InteractionResult, ItemUse, PlayerItems, Slot, Stack, Support, command::Text};

use crate::effects;
use crate::kit::{msg, n as num_text, voice};
use crate::rec::{edit, rec};
use crate::skewer::{Sel, is_raw, make, own, wants};
use crate::table::base;

/// readRecipeStack：记的是哪串。
pub fn recorded(book: &Stack) -> Option<Stack> {
    unpack(book, 1).into_iter().flatten().next()
}

pub fn written(s: &Stack) -> Stack {
    pack(make("skewer_recipe_book", 1), &[s.with(1)])
}

/// isRecordableSkewer。
fn recordable(s: &Stack) -> bool {
    is_raw(s) || own(s) == "ordinary_skewer" || own(s) == "secret_skewer" && rec(s).ings.len() == 3
}

/// 合成格里正好一张空白菜谱、一串能记的：那串在第几格。
pub fn recording(grid: &[Slot]) -> Option<usize> {
    let used: Vec<usize> = (0..grid.len()).filter(|&i| grid[i].is_some()).collect();
    let [a, b] = used[..] else { return None };
    let blank = |i: usize| grid[i].clone().is_some_and(|s| s.name() == "kaleidoscope_cookery:recipe_item" && record(&s).is_none());
    let skewer = |i: usize| grid[i].clone().is_some_and(|s| recordable(&s));
    if blank(a) && skewer(b) {
        Some(b)
    } else {
        (blank(b) && skewer(a)).then_some(a)
    }
}

/// 每样料从背包哪一格拿、各拿几个（主手那格和副手不算）；缺了返回缺的那样。
pub fn gather(bag: &[Slot], skip: usize, want: &[Vec<Sel>]) -> Result<[u8; 36], usize> {
    let mut used = [0u8; 36];
    for (k, slot) in want.iter().enumerate() {
        let hit = (0..36).find(|&i| i != skip && bag[i].clone().is_some_and(|s| s.count > used[i] && slot.iter().any(|x| x.hit(s.name()))));
        used[hit.ok_or(k)?] += 1;
    }
    Ok(used)
}

/// SkewerRecipeBookItem.craft：照串谱穿一串，木棍在第 `stick` 格。
fn craft(cx: &mut EditCx, book: &Stack, stick: usize) {
    let Some(r) = recorded(book) else { return };
    let Some(want) = wants(&r) else { return };
    let creative = cx.player.mode == GameMode::Creative;
    if !cx.items.slots[stick].clone().is_some_and(|s| s.name() == "stick") {
        return;
    }
    let used = match gather(&cx.items.slots, cx.items.selected, &want) {
        Ok(u) => u,
        Err(k) => {
            let mut names = Vec::new();
            for s in want[k].iter().filter_map(Sel::show) {
                if !names.is_empty() {
                    names.push(Text::Literal("/".into()));
                }
                names.push(Text::ItemName(s));
            }
            cx.cmds.push(Cmd::Overlay(Text::with(msg!("skewer_book_missing"), vec![Text::Joined(names), num_text(1)])));
            return;
        }
    };
    if !creative {
        for (i, n) in used.into_iter().enumerate().chain([(stick, 1)]) {
            cx.items.slots[i] = cx.items.slots[i].clone().and_then(|s| s.with(s.count.saturating_sub(n)));
        }
    }
    let mut out = Stack { count: 1, ..r.clone() };
    if own(&r) == "secret_skewer" {
        edit(&mut out, |x| {
            x.cooked = false;
            x.maker = cx.player.name.clone();
        });
    }
    cx.cmds.push(Cmd::Give(out));
    cx.cmds.push(effects::sound(voice!("action_success"), cx.player.pos, 0.7, 1.0));
}

/// 拿着串谱、副手是木棍（use）。
pub fn use_book(u: &mut ItemUse) -> InteractionResult {
    let Some(book) = u.stack() else { return InteractionResult::Pass };
    if !recorded(&book).is_some_and(|r| wants(&r).is_some()) {
        return InteractionResult::Pass;
    }
    u.cmd(Cmd::edit(move |cx| craft(cx, &book, PlayerItems::OFFHAND)));
    InteractionResult::Success
}

/// useOn：点在方块侧面，贴上去。
pub fn hang(c: &mut BlockCtx, u: &mut ItemUse, clicked: IVec3, side: usize) -> InteractionResult {
    if !horizontal(side) {
        return InteractionResult::Pass;
    }
    let Some(book) = u.stack().filter(|b| recorded(b).is_some()) else { return InteractionResult::Fail };
    let at = clicked + vec(side);
    if !replaceable(c.get(at)) || !c.view().is_face_sturdy(at + vec(opposite(side)), side, Support::Full) {
        return InteractionResult::Fail;
    }
    c.set(at, face(base("skewer_recipe"), side));
    be(c, at).items[0] = book.with(1);
    sound(c, at, "entity.item_frame.place", 0.8, 1.0);
    u.consume(1);
    InteractionResult::Success
}

pub fn use_block(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    let Some(book) = be(c, p).items[0].clone() else { return InteractionResult::Pass };
    match held(c) {
        Some(s) if s.name() == "stick" => {
            let off = offhand(c);
            c.cmd(Cmd::edit(move |cx| {
                let i = if off { PlayerItems::OFFHAND } else { cx.items.selected };
                craft(cx, &book, i);
            }));
        }
        // 把串谱取下来
        _ => {
            be(c, p).items[0] = None;
            c.set(p, AIR);
            c.give(book);
            sound(c, p, "entity.item_frame.remove_item", 0.8, 1.0);
        }
    }
    InteractionResult::Success
}
