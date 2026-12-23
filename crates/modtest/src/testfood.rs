//! 测试模组 `rmc_test_a` 的食物（openspec 变更 mod-item-blockentity，规格 item-behavior）：
//! `snack`、`feast`、`drink`、`soup`、`stew`、`pebble`、`tonic`、`gamble`。
//!
//! `tonic` 的行为每被调用一次，就把调用时读到的玩家饥饿值记进本线程的记录 [`tonic_calls`]。

use sim::hooks::{Cmd, Registrar};
use sim::item_behavior::{ItemBehaviour, ItemCtx};
use sim::vitals::Effect;
use std::cell::RefCell;
use world::blocks::{FoodProps, ItemProps};

thread_local! {
    static TONIC: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

/// 本线程里 `tonic` 的行为被调用的记录：每次调用时玩家的饥饿值。
pub fn tonic_calls() -> Vec<i32> {
    TONIC.with(|t| t.borrow().clone())
}

/// 清空本线程的 `tonic` 记录。
pub fn clear_tonic_calls() {
    TONIC.with(|t| t.borrow_mut().clear());
}

/// `tonic`：给玩家加抗火 400 刻、amplifier 1，记下调用时的饥饿值。
struct Tonic;

impl ItemBehaviour for Tonic {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        TONIC.with(|t| t.borrow_mut().push(c.food_level()));
        c.cmd(Cmd::Potion(Effect::FireResistance, 400, 1));
    }
}

/// `gamble`：30% 的概率给玩家加中毒 100 刻、amplifier 0。
struct Gamble;

impl ItemBehaviour for Gamble {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        if c.random_float() < 0.3 {
            c.cmd(Cmd::Potion(Effect::Poison, 100, 0));
        }
    }
}

pub(crate) fn register(r: &mut Registrar) {
    let p = ItemProps::of;
    r.item("snack", p().food(FoodProps::of(4, 1.2)));
    r.item("feast", p().food(FoodProps::of(14, 5.0)));
    r.item("drink", p().food(FoodProps::of(3, 0.8).always_edible()).using_converts_to("minecraft:glass_bottle"));
    r.item("soup", p().stacks_to(1).food(FoodProps::of(6, 0.6)).consume_seconds(1.5).using_converts_to("minecraft:bowl"));
    r.item("stew", p().stacks_to(16).food(FoodProps::of(6, 0.6)).using_converts_to("minecraft:bowl"));
    r.item("pebble", p());
    r.item_with("tonic", p().food(FoodProps::of(2, 0.5)), Tonic);
    r.item_with("gamble", p().food(FoodProps::of(1, 0.1).always_edible()), Gamble);
}
