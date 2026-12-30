//! 物品身上的烧烤数据（原模组写在 `custom_data` 里的那几条）和烟火气（FoodState）。

use kaleidoscope_cookery::hand::{note, with_note};
use modapi::{Slot, Stack, building::sim::item::max_stack};
use serde::{Deserialize, Serialize};

const KEY: &str = "kaleidoscope_grilling:rec";

fn zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 物品都记全名（原版的不带 `minecraft:`，和 `Stack::name` 一样）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rec {
    /// 穿上去的（SkewerIngredientStacks），最多 3 个。
    #[serde(skip_serializing_if = "zero")]
    pub ings: Vec<String>,
    /// 每一块的样子（SkewerModelVariants，4..9），和 ings 一一对应。
    #[serde(skip_serializing_if = "zero")]
    pub var: Vec<u8>,
    /// 撒的调料（SeasoningIngredients，一样东西可以有好几份）。
    #[serde(skip_serializing_if = "zero")]
    pub season: Vec<String>,
    /// 热到第几刻（HotUntil，按 100 刻取整；0 = 不热）。
    #[serde(skip_serializing_if = "zero")]
    pub hot: u64,
    /// 调料瓶用了几次（SeasoningUses，满 16 变空瓶）。
    #[serde(skip_serializing_if = "zero")]
    pub uses: u8,
    /// 秘制串烤好了（Cooked）。
    #[serde(skip_serializing_if = "zero")]
    pub cooked: bool,
    /// 调料瓶的样子（SeasoningVariant 0..7）。
    #[serde(skip_serializing_if = "zero")]
    pub look: u8,
    /// 秘制串是谁穿的（CreatorName）。
    #[serde(skip_serializing_if = "zero")]
    pub maker: String,
    /// 烤坏了的本来是什么（FailedSkewerSource，秘制串是 `custom`）。
    #[serde(skip_serializing_if = "zero")]
    pub failed: String,
}

pub fn rec(s: &Stack) -> Rec {
    note(s, KEY).unwrap_or_default()
}

pub fn put(s: Stack, r: &Rec) -> Stack {
    with_note(s, KEY, (*r != Rec::default()).then_some(r))
}

pub fn edit(s: &mut Stack, f: impl FnOnce(&mut Rec)) {
    let mut r = rec(s);
    f(&mut r);
    *s = put(s.clone(), &r);
}

// ---------------- 烟火气（FoodState） ----------------

/// 热着（HotUntil > 现在）。
pub fn is_hot(s: &Stack, now: u64) -> bool {
    rec(s).hot > now
}

/// FoodState.setHot：热到 `until`（按 100 刻往下取整）。
pub fn set_hot(s: &mut Stack, until: u64) {
    edit(s, |r| r.hot = until - until % 100);
}

/// FoodState.clearExpired：凉了就把热的标记去掉（好和凉的叠在一起）。返回变没变。
pub fn clear_expired(s: &mut Stack, now: u64) -> bool {
    if s.comps().is_empty() {
        return false;
    }
    let r = rec(s);
    if r.hot == 0 || r.hot > now {
        return false;
    }
    edit(s, |r| r.hot = 0);
    true
}

/// FoodState.canMergeHot：都热或都凉，除了热到几时、每块的样子、谁做的以外一模一样。
pub fn hot_same(now: u64, a: &Stack, b: &Stack) -> bool {
    let (ra, rb) = (rec(a), rec(b));
    if (ra.hot > now) != (rb.hot > now) {
        return false;
    }
    let plain = |s: &Stack, r: Rec| Stack { count: 1, ..put(s.clone(), &Rec { hot: 0, var: Vec::new(), maker: String::new(), ..r }) };
    plain(a, ra) == plain(b, rb)
}

/// FoodState.mergeHot：`source` 往 `target` 上并，都热就按件数平均剩下的热度。返回并了几件。
pub fn merge_hot(now: u64, target: &mut Stack, source: &mut Slot) -> u8 {
    let Some(s) = source.clone() else { return 0 };
    if !hot_same(now, target, &s) {
        return 0;
    }
    let moved = max_stack(target.id).saturating_sub(target.count).min(s.count);
    if moved == 0 {
        return 0;
    }
    let (ra, rb) = (rec(target), rec(&s));
    let both = ra.hot > now && rb.hot > now;
    let heat = (ra.hot.saturating_sub(now) * target.count as u64 + rb.hot.saturating_sub(now) * moved as u64) / (target.count as u64 + moved as u64);
    target.count += moved;
    *source = s.with(s.count - moved);
    if both {
        set_hot(target, now + heat);
    }
    moved
}

/// OilPotCompat.heatDuration：刷什么油烤出来热多久（刻）。
pub fn heat_ticks(oil: u8) -> u64 {
    match oil {
        2 => 12000,
        3 => 24000,
        _ => 1200,
    }
}
