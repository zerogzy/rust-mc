//! 数据包里的交易（openspec 变更 vanilla-extra-villager-mob，规格 villager-trading）。
//!
//! 照抄原版 26.3 net/minecraft/world/item/trading/{TradeCost,TradeSet,VillagerTrade}.java、
//! world/entity/npc/villager/AbstractVillager.java 的 addOffersFromTradeSet
//! 改动：引擎还没有的物品，那一笔当没有，每种只写一行日志。

use super::number::{Float, Int};
use super::read::{P, R, boolean, id, map, need, opt};
use super::{Cond, Env, Func, Item, Kind, Made, Params};
use crate::commands::entity::EntityId;
use crate::commands::exec::Ctx;
use crate::commands::{Commands, Host};
use crate::commands::item_nbt;
use crate::commands::nbt::Tag;
use crate::components::Patch;
use crate::item::Stack;
use crate::trading::{ItemCost, MerchantOffer};
use std::sync::Arc;
use world::blocks::reg;

/// `DataComponents.ADDITIONAL_TRADE_COST`：战利品函数算出来的附加价，只在掷交易的时候用。
pub(super) const ADDITIONAL_TRADE_COST: &str = "minecraft:additional_trade_cost";

/// `TradeCost`
struct TradeCost {
    id: String,
    count: Int,
    components: Patch,
}

/// `VillagerTrade`
pub(crate) struct VillagerTrade {
    wants: TradeCost,
    additional_wants: Option<TradeCost>,
    gives: Item,
    max_uses: Int,
    xp: Int,
    reputation_discount: Float,
    merchant_predicate: Option<Cond>,
    given_item_modifier: Option<Func>,
    double_trade_price_enchantments: Option<Vec<String>>,
}

/// `TradeSet`
pub(crate) struct TradeSet {
    trades: Vec<String>,
    amount: Int,
    allow_duplicates: bool,
    sequence: Option<String>,
}

fn known(id: &str) -> bool {
    let has = reg().item(id).is_some();
    if !has {
        // 每种只说一次
        world::log::warn_once(format!("交易里的物品 {id} 还没有，用到它的交易先不出现"));
    }
    has
}

impl TradeCost {
    /// `toItemCost`；算出来不到 1 个、引擎没有这种物品是 None。
    fn item_cost(&self, e: &mut Env, additional: i32) -> Option<ItemCost> {
        let count = e.int(&self.count).saturating_add(additional);
        let one = Stack::new(reg().item(&self.id)?, 1);
        let count = count.clamp(0, one.max() as i32) as u8;
        Some(ItemCost::with_components(one.with(count)?, self.components.clone()))
    }
}

impl VillagerTrade {
    /// `getOffer`
    fn offer(&self, e: &mut Env) -> Option<MerchantOffer> {
        if !self.merchant_predicate.as_ref().is_none_or(|c| c(e)) {
            return None;
        }
        let ids = [Some(&self.gives.id), Some(&self.wants.id), self.additional_wants.as_ref().map(|w| &w.id)];
        if !ids.into_iter().flatten().all(|id| known(id)) {
            return None;
        }
        let mut result = self.gives.clone();
        if let Some(f) = &self.given_item_modifier {
            result = f(e, result);
            if result.empty() {
                return None;
            }
        }
        let mut additional = result.int(ADDITIONAL_TRADE_COST).unwrap_or(0);
        result.set(ADDITIONAL_TRADE_COST, None);
        if let Some(l) = &self.double_trade_price_enchantments
            && result.get("minecraft:stored_enchantments").as_ref().and_then(Tag::as_compound).is_some_and(|c| c.keys().any(|k| l.contains(k)))
        {
            additional = additional.saturating_mul(2);
        }
        let cost = self.wants.item_cost(e, additional)?;
        let cost_b = match &self.additional_wants {
            Some(w) => Some(w.item_cost(e, 0)?),
            None => None,
        };
        let (max_uses, xp) = (e.int(&self.max_uses).max(1), e.int(&self.xp).max(0));
        let discount = e.float(&self.reputation_discount).max(0.0);
        Some(MerchantOffer::new(cost, cost_b, result.stack()?, max_uses, xp, discount))
    }
}

impl TradeSet {
    /// `addOffersFromItemListings`、`addOffersFromItemListingsWithoutDuplicates`
    fn offers(&self, e: &mut Env) -> Vec<MerchantOffer> {
        let (book, amount) = (e.book.clone(), e.int(&self.amount));
        let mut left: Vec<Arc<VillagerTrade>> = self.trades.iter().filter_map(|id| if let Made::Trade(t) = book.loot.get(Kind::Trade, id, &book)? { Some(t) } else { None }).collect();
        let mut out = Vec::new();
        while (out.len() as i32) < amount && !left.is_empty() {
            let roll = e.rng.next_int_bounded(left.len() as i32) as usize;
            let offer = left[roll].offer(e);
            // 可以重复时，只有掷不出来的才拿掉
            if !self.allow_duplicates || offer.is_none() {
                left.remove(roll);
            }
            out.extend(offer);
        }
        out
    }
}

impl P<'_> {
    fn trade_cost(&self, t: &Tag) -> R<TradeCost> {
        let c = map(t)?;
        let id = id(need(c, "id")?)?;
        self.item(&id)?;
        let count = match c.get("count") {
            Some(t) => self.int(t)?,
            None => self.int(&Tag::Int(1))?,
        };
        let components = opt(c, "components", |t| Ok(item_nbt::patch(map(t)?)))?.unwrap_or_default();
        Ok(TradeCost { id, count, components })
    }

    pub(super) fn villager_trade(&self, t: &Tag) -> R<VillagerTrade> {
        let c = map(t)?;
        let gives = Item::read(map(need(c, "gives")?)?).ok_or("gives 要有 id")?;
        self.item(&gives.id)?;
        let int = |k: &str, or: i32| c.get(k).map_or_else(|| self.int(&Tag::Int(or)), |t| self.int(t));
        Ok(VillagerTrade {
            wants: self.trade_cost(need(c, "wants")?)?,
            additional_wants: opt(c, "additional_wants", |t| self.trade_cost(t))?,
            gives,
            max_uses: int("max_uses", 4)?,
            xp: int("xp", 1)?,
            reputation_discount: c.get("reputation_discount").map_or_else(|| self.float(&Tag::Float(0.0)), |t| self.float(t))?,
            merchant_predicate: opt(c, "merchant_predicate", |t| self.cond(t))?,
            given_item_modifier: opt(c, "given_item_modifier", |t| self.func(t))?,
            double_trade_price_enchantments: opt(c, "double_trade_price_enchantments", |t| self.set("enchantment", t))?,
        })
    }

    pub(super) fn trade_set(&self, t: &Tag) -> R<TradeSet> {
        let c = map(t)?;
        Ok(TradeSet {
            trades: self.set(Kind::Trade.dir(), need(c, "trades")?)?,
            amount: self.int(need(c, "amount")?)?,
            allow_duplicates: opt(c, "allow_duplicates", boolean)?.unwrap_or(false),
            sequence: opt(c, "random_sequence", id)?,
        })
    }
}

impl Commands {
    /// 照 `set` 这张交易表给生物 `mob` 掷几笔；没有这张表是空的（原版只写一行调试日志）。
    pub fn roll_offers(&mut self, host: &mut dyn Host, mob: u32, set: &str) -> Vec<MerchantOffer> {
        let book = self.lib.book.clone();
        let Some(Made::TradeSet(t)) = book.loot.get(Kind::TradeSet, &crate::commands::full_id(set), &book) else { return Vec::new() };
        let Some(origin) = host.mobs().get(mob).map(|m| m.pos) else { return Vec::new() };
        let p = Params { origin, this: Some(EntityId::Mob(mob)), trade: true, ..Params::default() };
        Ctx::new(self, host).env(p, 0, t.sequence.as_deref(), |e| t.offers(e))
    }
}
