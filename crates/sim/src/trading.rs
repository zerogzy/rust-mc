//! 交易（openspec 变更 vanilla-extra-villager-mob，规格 villager-trading）。
//!
//! 照抄原版 26.3 net/minecraft/world/item/trading/{ItemCost,MerchantOffer,MerchantOffers}.java
//! 改动：数据包里的 `villager_trade`、`trade_set` 在 `commands/loot/trade.rs` 读和掷；这里只有掷好以后的一笔一笔。
//! 发给客户端的和存盘的是同一种写法（JSON），原版两种各写一份。

use crate::commands::item_nbt;
use crate::commands::nbt::{Compound, Tag};
use crate::components::{self, Patch};
use crate::item::{Slot, Stack};
use crate::mob::Mob;
use serde_json::{Map, Value, json};
use world::blocks::reg;

/// `ItemStack.CODEC`：存档里的一格，生物自己的字段里也这样写。
pub fn write_stack(s: &Stack) -> Value {
    components::to_json(&Tag::Compound(item_nbt::write(s)))
}

pub fn read_stack(v: &Value) -> Option<Stack> {
    item_nbt::read(components::of_json(v).as_compound()?)
}

/// 要付的一种物品（`ItemCost`）：带着的组件要一模一样，多出来的不管。
#[derive(Clone, Debug, PartialEq)]
pub struct ItemCost {
    /// `itemStack`：个数是没打折的价钱。
    pub stack: Stack,
    components: Patch,
}

impl ItemCost {
    pub fn new(stack: Stack) -> Self {
        Self { stack, components: Patch::new() }
    }

    pub(crate) fn with_components(mut stack: Stack, components: Patch) -> Self {
        components::apply(&mut stack, &components);
        Self { stack, components }
    }

    pub fn count(&self) -> i32 {
        self.stack.count as i32
    }

    /// 是不是这种物品（不看个数）。
    pub fn test(&self, s: &Slot) -> bool {
        s.as_ref().is_some_and(|s| s.id == self.stack.id && self.components.iter().all(|(k, want)| components::get(s, k).as_ref().zip(want.as_ref()).is_some_and(|(a, b)| components::equal(a, b))))
    }

    fn write(&self) -> Value {
        let id = reg().item_ident(self.stack.id).map_or_else(String::new, |i| i.as_str().to_string());
        let mut c = Compound::from([("id".to_string(), Tag::String(id)), ("count".to_string(), Tag::Int(self.count()))]);
        if !self.components.is_empty() {
            c.insert("components".into(), Tag::Compound(item_nbt::write_patch(&self.components)));
        }
        components::to_json(&Tag::Compound(c))
    }

    fn read(v: &Value) -> Option<Self> {
        let t = components::of_json(v);
        let c = t.as_compound()?;
        let components = c.get("components").and_then(Tag::as_compound).map(item_nbt::patch).unwrap_or_default();
        let count = c.get("count").map_or(1, |t| t.as_i64()).clamp(1, 99) as u8;
        Some(Self::with_components(Stack::named(c.get("id")?.as_str()?, count)?, components))
    }
}

/// 一笔交易（`MerchantOffer`）。
#[derive(Clone, Debug, PartialEq)]
pub struct MerchantOffer {
    pub base_cost_a: ItemCost,
    pub cost_b: Option<ItemCost>,
    pub result: Stack,
    pub uses: i32,
    pub max_uses: i32,
    pub reward_exp: bool,
    pub special_price_diff: i32,
    pub demand: i32,
    pub price_multiplier: f32,
    pub xp: i32,
}

impl MerchantOffer {
    pub fn new(base_cost_a: ItemCost, cost_b: Option<ItemCost>, result: Stack, max_uses: i32, xp: i32, price_multiplier: f32) -> Self {
        Self { base_cost_a, cost_b, result, uses: 0, max_uses, reward_exp: true, special_price_diff: 0, demand: 0, price_multiplier, xp }
    }

    /// `getModifiedCostCount`：第一种要付几个，算上需求和优惠，在 1 到一叠之间。
    pub fn cost_a_count(&self) -> i32 {
        let base = self.base_cost_a.count();
        // Java 先算整数乘积再乘浮点
        let demand = ((base.wrapping_mul(self.demand)) as f32 * self.price_multiplier).floor() as i32;
        (base.saturating_add(demand.max(0)).saturating_add(self.special_price_diff)).clamp(1, self.base_cost_a.stack.max() as i32)
    }

    /// `getCostA`
    pub fn cost_a(&self) -> Stack {
        Stack { count: self.cost_a_count() as u8, ..self.base_cost_a.stack.clone() }
    }

    pub fn update_demand(&mut self) {
        self.demand = self.demand.wrapping_add(self.uses).wrapping_sub(self.max_uses.wrapping_sub(self.uses));
    }

    pub fn is_out_of_stock(&self) -> bool {
        self.uses >= self.max_uses
    }

    pub fn needs_restock(&self) -> bool {
        self.uses > 0
    }

    pub fn satisfied_by(&self, a: &Slot, b: &Slot) -> bool {
        if !self.base_cost_a.test(a) || a.as_ref().map_or(0, |s| s.count as i32) < self.cost_a_count() {
            return false;
        }
        match &self.cost_b {
            None => b.is_none(),
            Some(c) => c.test(b) && b.as_ref().is_some_and(|s| s.count as i32 >= c.count()),
        }
    }

    /// 付得起就扣掉。返回付了没有。
    pub fn take(&self, a: &mut Slot, b: &mut Slot) -> bool {
        if !self.satisfied_by(a, b) {
            return false;
        }
        *a = a.take().and_then(|s| s.with(s.count - self.cost_a_count() as u8));
        if let Some(c) = &self.cost_b {
            *b = b.take().and_then(|s| s.with(s.count - c.stack.count));
        }
        true
    }

    /// `MerchantOffer.CODEC`
    pub fn write(&self) -> Value {
        let mut v = json!({
            "buy": self.base_cost_a.write(),
            "sell": write_stack(&self.result),
            "uses": self.uses,
            "maxUses": self.max_uses,
            "rewardExp": self.reward_exp,
            "specialPrice": self.special_price_diff,
            "demand": self.demand,
            "priceMultiplier": self.price_multiplier,
            "xp": self.xp,
        });
        if let (Some(b), Some(v)) = (&self.cost_b, v.as_object_mut()) {
            v.insert("buyB".into(), b.write());
        }
        v
    }

    pub fn read(v: &Value) -> Option<Self> {
        let int = |k: &str, or: i32| v.get(k).and_then(Value::as_f64).map_or(or, |n| n as i32);
        Some(Self {
            base_cost_a: ItemCost::read(v.get("buy")?)?,
            cost_b: v.get("buyB").and_then(ItemCost::read),
            result: read_stack(v.get("sell")?)?,
            uses: int("uses", 0),
            max_uses: int("maxUses", 4),
            reward_exp: v.get("rewardExp").and_then(|b| b.as_bool().or_else(|| b.as_f64().map(|n| n != 0.0))).unwrap_or(true),
            special_price_diff: int("specialPrice", 0),
            demand: int("demand", 0),
            price_multiplier: v.get("priceMultiplier").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            xp: int("xp", 1),
        })
    }
}

/// 一只商人的全部交易（`MerchantOffers`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MerchantOffers(pub Vec<MerchantOffer>);

impl MerchantOffers {
    /// `getRecipeFor`：原料格里的两叠对得上的那一笔；`hint` 大于 0 时只看选中的那一笔（选中第一笔和没选一样，照原版）。
    pub fn recipe_for(&self, a: &Slot, b: &Slot, hint: i32) -> Option<usize> {
        if hint > 0 && (hint as usize) < self.0.len() {
            return Some(hint as usize).filter(|&i| self.0[i].satisfied_by(a, b));
        }
        self.0.iter().position(|o| o.satisfied_by(a, b))
    }

    /// `MerchantOffers.CODEC`：`{Recipes: […]}`，空的不写。
    pub fn write(&self) -> Value {
        let mut m = Map::new();
        if !self.0.is_empty() {
            m.insert("Recipes".into(), self.0.iter().map(MerchantOffer::write).collect());
        }
        Value::Object(m)
    }

    /// 读不懂的那几笔（物品没有了）跳过。
    pub fn read(v: &Value) -> Self {
        Self(v.get("Recipes").and_then(Value::as_array).into_iter().flatten().filter_map(MerchantOffer::read).collect())
    }
}

/// 掷好了交给谁：收到这一组新掷出来的（可能是空的）。
pub type OffersDone = fn(&mut Mob, Vec<MerchantOffer>);

/// 一只生物要从一张 `trade_set` 里掷几笔（`AbstractVillager.addOffersFromTradeSet`）。
/// 战利品函数要整个世界才掷得了，所以先记下，生物这一步走完、菜单打开之前由持有世界的一方办。
#[derive(Clone, Debug)]
pub struct OfferRequest {
    /// 生物的编号。
    pub mob: u32,
    /// `trade_set` 的 id。
    pub trade_set: String,
    pub done: OffersDone,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(name: &str, n: u8) -> Slot {
        Stack::named(name, n)
    }

    /// 20 个小麦换 1 个绿宝石，系数 0.05。
    fn wheat() -> MerchantOffer {
        MerchantOffer::new(ItemCost::new(st("wheat", 20).unwrap()), None, st("emerald", 1).unwrap(), 16, 2, 0.05)
    }

    #[test]
    fn demand_raises_the_price_and_never_lowers_it() {
        let mut o = wheat();
        o.uses = 16;
        o.update_demand();
        assert_eq!((o.demand, o.cost_a_count()), (16, 36));
        o.uses = 0;
        for _ in 0..3 {
            o.update_demand();
        }
        assert_eq!((o.demand, o.cost_a_count()), (-32, 20));
    }

    #[test]
    fn the_price_stays_between_one_and_a_stack() {
        let mut o = wheat();
        o.special_price_diff = -100;
        assert_eq!(o.cost_a_count(), 1);
        o.special_price_diff = 100;
        assert_eq!(o.cost_a_count(), 64);
    }

    #[test]
    fn a_single_cost_refuses_a_filled_second_slot() {
        let o = wheat();
        assert!(o.satisfied_by(&st("wheat", 20), &None));
        assert!(!o.satisfied_by(&st("wheat", 19), &None));
        assert!(!o.satisfied_by(&st("wheat", 20), &st("dirt", 1)));
    }

    #[test]
    fn taking_uses_up_both_costs() {
        let o = MerchantOffer::new(ItemCost::new(st("emerald", 3).unwrap()), Some(ItemCost::new(st("compass", 1).unwrap())), st("map", 1).unwrap(), 12, 5, 0.2);
        let (mut a, mut b) = (st("emerald", 5), st("compass", 1));
        assert!(o.take(&mut a, &mut b));
        assert_eq!((&a, &b), (&st("emerald", 2), &None));
        assert!(!o.take(&mut a, &mut b));
    }

    #[test]
    fn the_first_offer_counts_as_no_selection() {
        let mut cheap = wheat();
        cheap.base_cost_a = ItemCost::new(st("wheat", 5).unwrap());
        let all = MerchantOffers(vec![wheat(), cheap]);
        assert_eq!(all.recipe_for(&st("wheat", 10), &None, 0), Some(1));
        assert_eq!(all.recipe_for(&st("wheat", 30), &None, 1), Some(1));
        assert_eq!(all.recipe_for(&st("wheat", 30), &None, 0), Some(0));
        assert_eq!(all.recipe_for(&st("wheat", 3), &None, 1), None);
    }

    #[test]
    fn survives_a_round_trip() {
        let mut o = MerchantOffer::new(ItemCost::new(st("emerald", 3).unwrap()), Some(ItemCost::new(st("compass", 1).unwrap())), st("map", 2).unwrap(), 12, 5, 0.2);
        (o.uses, o.demand, o.special_price_diff, o.reward_exp) = (3, -4, -2, false);
        let all = MerchantOffers(vec![o, wheat()]);
        assert_eq!(MerchantOffers::read(&all.write()), all);
        assert_eq!(MerchantOffers::read(&json!({})), MerchantOffers::default());
    }
}
