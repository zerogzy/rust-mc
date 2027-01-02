// 照抄原版 26.3 net/minecraft/world/inventory/{MerchantMenu,MerchantContainer,MerchantResultSlot}.java，
// 和 net/minecraft/world/entity/npc/villager/AbstractVillager.java 的 notifyTrade、notifyTradeUpdated
// 改动：选哪一笔是按钮编号（原版是 `ServerboundSelectTradePacket`）；交易表、等级、经验一起当多发的数据给客户端

//! 交易菜单的规则。

use super::{MAX_LEVEL, Villager, XP, rolled, trade_set};
use modapi::serde_json::{self, Value, json};
use modapi::trading::{ItemCost, MerchantOffers};
use modapi::{EntityMenu, EntityMenuCtx, MenuItems, MenuKey, MenuSlot, MenuType, Mob, MoveTo, Registrar, Slot, Stack, Text};
use std::sync::OnceLock;

/// `MenuType.MERCHANT`
pub const KEY: &str = "minecraft:merchant";

/// 发给客户端的（`ClientboundMerchantOffersPacket`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub offers: MerchantOffers,
    pub level: u8,
    pub xp: i32,
    /// 拿走现在的结果会涨多少经验（`getFutureTraderXp`）。
    pub future_xp: i32,
}

impl Extra {
    pub fn write(&self) -> Vec<u8> {
        json!({ "offers": self.offers.write(), "level": self.level, "xp": self.xp, "future": self.future_xp }).to_string().into_bytes()
    }

    pub fn read(b: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(b).ok()?;
        let int = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0) as i32;
        Some(Self { offers: MerchantOffers::read(v.get("offers")?), level: int("level").clamp(0, u8::MAX as i32) as u8, xp: int("xp"), future_xp: int("future") })
    }

    /// 经验条走了几个像素、拿走结果会再走几个，一共 102 个（`extractProgressBar`）；满级的没有条。
    pub fn progress(&self) -> Option<(i32, i32)> {
        let l = self.level as usize;
        if !(1..MAX_LEVEL as usize).contains(&l) {
            return None;
        }
        let (lo, hi) = (XP[l - 1], XP[l]);
        if self.xp < lo {
            return Some((0, 0));
        }
        let multiplier = 102.0 / (hi - lo) as f32;
        let w = ((multiplier * (self.xp - lo) as f32).floor() as i32).min(102);
        Some((w, ((self.future_xp as f32 * multiplier).floor() as i32).min(102 - w)))
    }
}

#[derive(Default)]
pub struct Trade {
    seen: Extra,
    title: String,
    trader: Option<u32>,
    hint: i32,
    /// 现在的结果是哪一笔的。
    active: Option<usize>,
    /// 上次算结果时原料格里是什么。
    inputs: [Slot; 2],
    /// 这一次点击里的事，按先后，还没办到村民身上。
    told: Vec<Told>,
}

/// 告诉村民的（`Merchant`）。
enum Told {
    /// `notifyTrade`：做成了第几笔。
    Sold(usize),
    /// `notifyTradeUpdated`：又算了一次结果，换得成吗。
    Updated(bool),
}

pub fn rules() -> Box<dyn EntityMenu> {
    Box::new(Trade::default())
}

impl Trade {
    /// `updateSellItem`：现在的原料做得成哪一笔。每算一次都告诉村民；没放原料时不算。
    fn update_sell_item(&mut self, inputs: &[Slot]) {
        self.active = None;
        let empty = None;
        let [a, b] = if inputs[0].is_none() { [&inputs[1], &empty] } else { [&inputs[0], &inputs[1]] };
        if a.is_none() {
            return;
        }
        let offers = &self.seen.offers;
        let stocked = |i: &usize| !offers.0[*i].is_out_of_stock();
        self.active = offers.recipe_for(a, b, self.hint).filter(stocked).or_else(|| offers.recipe_for(b, a, self.hint).filter(stocked));
        self.told.push(Told::Updated(self.active.is_some()));
    }

    /// `moveFromInventoryToPaymentSlot`
    fn pay(&mut self, items: &mut MenuItems, input: usize, cost: &ItemCost) {
        // 菜单里的次序：背包 27 格在前，快捷栏在后
        for k in (9..36).chain(0..9) {
            let slot = &items.inventory[k];
            let Some(s) = slot.as_ref().filter(|_| cost.test(slot)) else { continue };
            let have = items.inputs[input].as_ref();
            if have.is_some_and(|h| !h.same(s)) {
                continue;
            }
            let had = have.map_or(0, |h| h.count);
            let max = s.max();
            let n = max.saturating_sub(had).min(s.count);
            items.inputs[input] = s.with(had + n);
            items.inventory[k] = s.with(s.count - n);
            self.update_sell_item(items.inputs);
            if had + n >= max {
                break;
            }
        }
    }
}

impl EntityMenu for Trade {
    fn refresh(&mut self, m: &Mob) {
        let Some(d) = m.data::<Villager>() else { return };
        self.seen.offers = d.offers.clone().unwrap_or_default();
        (self.seen.level, self.seen.xp) = (d.level, d.xp);
        self.trader = d.trading.map(|t| t.0);
        self.title = format!("entity.minecraft.villager.{}", d.profession_name());
    }

    fn still_valid(&self, m: &Mob, player: u32) -> bool {
        m.data::<Villager>().and_then(|d| d.trading).is_some_and(|t| t.0 == player)
    }

    /// `updateSellItem`
    fn result(&mut self, inputs: &[Slot]) -> Slot {
        let now = [inputs[0].clone(), inputs[1].clone()];
        if std::mem::replace(&mut self.inputs, now) == self.inputs {
            // 原料没动，框架又问了一次：不算村民看见的那种
            let told = self.told.len();
            self.update_sell_item(inputs);
            self.told.truncate(told);
        } else {
            self.update_sell_item(inputs);
        }
        let offer = self.active.map(|i| &self.seen.offers.0[i]);
        self.seen.future_xp = offer.map_or(0, |o| o.xp);
        offer.map(|o| o.result.clone())
    }

    fn result_moved(&mut self, inputs: &[Slot]) {
        self.update_sell_item(inputs);
    }

    /// `MerchantResultSlot.onTake`
    fn take(&mut self, inputs: &mut [Slot]) {
        let Some(i) = self.active else { return };
        let [a, b] = inputs else { return };
        let o = &mut self.seen.offers.0[i];
        if o.take(a, b) || o.take(b, a) {
            o.uses += 1;
            self.told.push(Told::Sold(i));
        }
    }

    /// `setSelectionHint`、`tryMoveItems`：原来的原料退回去，再从物品栏里拿这一笔要的。
    fn button(&mut self, id: i32, items: &mut MenuItems) {
        self.hint = id;
        self.update_sell_item(items.inputs);
        let Some(o) = usize::try_from(id).ok().and_then(|i| self.seen.offers.0.get(i)).cloned() else { return };
        for k in 0..2 {
            if let Some(s) = items.inputs[k].clone() {
                let rest = items.move_to_inventory(s, true);
                let unchanged = rest == items.inputs[k];
                items.inputs[k] = rest;
                // 一点都搬不动时不接着搬
                if unchanged {
                    return;
                }
                self.update_sell_item(items.inputs);
            }
        }
        if items.inputs[0].is_none() && items.inputs[1].is_none() {
            self.pay(items, 0, &o.base_cost_a);
            if let Some(b) = &o.cost_b {
                self.pay(items, 1, b);
            }
        }
    }

    fn commit(&mut self, c: &mut EntityMenuCtx) {
        let (told, now) = (std::mem::take(&mut self.told), c.game_time());
        for t in told {
            let Some(d) = c.mob_mut().and_then(|m| m.data_mut::<Villager>()) else { return };
            match t {
                Told::Sold(i) => {
                    d.notify_trade(i);
                    d.said = now;
                    let (result, levels) = (d.offers.as_ref().and_then(|o| o.0.get(i)).map(|o| o.result.clone()), std::mem::take(&mut d.to_roll));
                    let profession = d.profession_name();
                    c.traded(result);
                    for n in levels {
                        c.roll_offers(&trade_set(profession, n), rolled);
                    }
                }
                // 做成一笔、出过一次声以后一秒不出声
                Told::Updated(yes) if now > d.said + 20 => {
                    d.said = now;
                    c.make_sound(if yes { "minecraft:entity.villager.yes" } else { "minecraft:entity.villager.no" });
                }
                Told::Updated(_) => {}
            }
        }
    }

    fn closed(&mut self, c: &mut EntityMenuCtx) {
        let player = c.player;
        if let Some(d) = c.mob_mut().and_then(|m| m.data_mut::<Villager>())
            && d.trading.is_some_and(|t| t.0 == player)
        {
            d.stop_trading();
        }
    }

    fn title(&self) -> Option<Text> {
        Some(Text::key(self.title.clone()))
    }

    fn extra(&self) -> Vec<u8> {
        self.seen.write()
    }
}

/// `quickMoveStack`
fn quick_move(index: usize, _: &Stack) -> Vec<MoveTo> {
    vec![match index {
        2 => MoveTo::new(3, 39, true),
        0 | 1 => MoveTo::new(3, 39, false),
        3..30 => MoveTo::new(30, 39, false),
        _ => MoveTo::new(3, 30, false),
    }]
}

static REGISTERED: OnceLock<MenuKey> = OnceLock::new();

pub fn key() -> MenuKey {
    *REGISTERED.get().expect("先登记菜单")
}

pub fn register(r: &mut Registrar) -> MenuKey {
    let slots = vec![MenuSlot::input(0, 136, 37), MenuSlot::input(1, 162, 37), MenuSlot::result(220, 37)];
    let k = r.menu_type("merchant", MenuType::new(slots, quick_move).standard_inventory_slots(108, 84).no_pickup_all());
    *REGISTERED.get_or_init(|| k)
}
