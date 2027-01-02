//! 菜谱（RecipeItem / RecipeBlock）：白纸对着锅记下锅里的料，记过的从背包里一键下料；贴在墙上的那张在方块实体物品 0。

use modapi::{AIR, BlockCtx, BlockId, Cmd, IVec3, InteractionResult, ItemUse, SavedStacks, Slot, Stack, command::Text, rules};
use serde::{Deserialize, Serialize};

use crate::blocks::{K, kind};
use crate::hand::*;
use crate::stockpot::{self, SOUPS};
use crate::stove::{INS, ingredients, pot_result};

const KEY: &str = "kaleidoscope_cookery:recipe";

/// 菜谱上记的。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Record {
    /// 是汤锅的。
    pub stockpot: bool,
    pub output: SavedStacks,
    pub input: SavedStacks,
}

pub fn record(s: &Stack) -> Option<Record> {
    let Some(stockpot) = note::<bool>(s, KEY) else { return note(s, KEY) };
    let mut items = s.contents().iter().flatten().cloned();
    Some(Record { stockpot, output: SavedStacks(vec![items.next()?]), input: SavedStacks(items.collect()) })
}

/// 记好一道菜的菜谱。
pub fn written(s: Stack, stockpot: bool, output: Stack, input: Vec<Stack>) -> Stack {
    // 第一格是成品，接着是原料；只把锅的种类记在自定义数据里。
    with_note(s, KEY, Some(&stockpot)).with_contents(std::iter::once(output).chain(input).map(Some).collect())
}

/// `RecipeItem.useOn` 对着炒锅、汤锅；不是锅返回 Pass（照常贴上去）。
pub fn use_on_pot(c: &mut BlockCtx, u: &mut ItemUse, p: IVec3) -> InteractionResult {
    let id = c.get(p);
    let stock = match kind(id) {
        K::Pot => false,
        K::Stockpot => true,
        _ => return InteractionResult::Pass,
    };
    let Some(s) = u.stack() else { return InteractionResult::Pass };
    let have = ingredients(c, p);
    let status = be(c, p).data[0];
    // 炒锅要在下料（0），汤锅要在放了汤底（1）
    let ready = status == stock as u16;
    match record(&s) {
        None if ready && !have.is_empty() => {
            let ids: Vec<BlockId> = have.iter().map(|s| s.id).collect();
            let out = if stock { stockpot::result(&ids, soup(c, p)) } else { pot_result(&ids).0 };
            // itemInHand.split(1)：创造模式也拿走一张
            u.shrink(1);
            u.cmd(Cmd::Give(written(s.with(1).expect("有一张"), stock, out, have)));
        }
        Some(r) => {
            let open = if stock { !on(id, "has_lid") } else { on(id, "has_oil") };
            if r.stockpot == stock && ready && open && have.is_empty() {
                fill_from_bag(u, p, stock, r.input.0);
            }
        }
        None => {}
    }
    InteractionResult::Success
}

/// 锅里的汤底。
fn soup(c: &mut BlockCtx, p: IVec3) -> &'static str {
    SOUPS.get(be(c, p).data[3] as usize).map_or("minecraft:water", |s| s.0)
}

/// `RecipeItem.handlePutRecipe`：背包里料够才一次全扣、全下锅；不够就说缺什么。
fn fill_from_bag(u: &mut ItemUse, p: IVec3, stock: bool, want: Vec<Stack>) {
    u.cmd(Cmd::edit(move |cx| {
        let mut need: Vec<(BlockId, u32)> = Vec::new();
        for s in &want {
            match need.iter_mut().find(|n| n.0 == s.id) {
                Some(n) => n.1 += 1,
                None => need.push((s.id, 1)),
            }
        }
        let bag = &mut cx.items.slots;
        let have = |id: BlockId| bag.iter().flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum::<u32>();
        let missing: Vec<Text> = need.iter().filter(|(i, n)| have(*i) < *n).flat_map(|&(i, n)| [title(i), Text::literal((n - have(i)).to_string())]).collect();
        if !missing.is_empty() {
            cx.cmds.push(Cmd::Overlay(Text::with("tooltip.kaleidoscope_cookery.recipe_item.missing", missing)));
            return;
        }
        for (i, mut n) in need {
            for slot in bag.iter_mut() {
                let Some(s) = slot.clone().filter(|s| s.id == i && n > 0) else { continue };
                let k = n.min(s.count as u32);
                *slot = s.with(s.count - k as u8);
                n -= k;
            }
        }
        for (i, s) in want.iter().take(INS).enumerate() {
            cx.cmds.extend(rules().remainder(s.id).map(Cmd::Give));
            cx.edits.entity(p).items[i] = s.with(1);
        }
        if stock {
            let pitch = ((cx.edits.float() - cx.edits.float()) * 0.7 + 1.0) * 2.0;
            cx.edits.lv.sound(p, "entity.item.pickup", 0.2, pitch);
        } else {
            cx.edits.lv.sound(p, "block.lantern.place", 1.0, 0.5);
        }
    }));
}

/// `RecipeBlock.useItemOn`：空手把贴着的菜谱揭下来（方块没了，不掉东西）。
pub fn take_down(c: &mut BlockCtx, p: IVec3) -> InteractionResult {
    if held(c).is_some() {
        return InteractionResult::Pass;
    }
    let s: Slot = be(c, p).items[0].take();
    if s.is_none() {
        return InteractionResult::Pass;
    }
    c.set_held(s);
    c.set(p, AIR);
    sound(c, p, "kaleidoscope_cookery:block.recipe_block", 1.0, 1.0);
    InteractionResult::Success
}

/// 贴上去：手上那一张整个放进方块实体。
pub fn placed(c: &mut BlockCtx, p: IVec3, s: &Stack) {
    be(c, p).items[0] = s.with(1);
}
