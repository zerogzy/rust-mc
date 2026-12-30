//! 照官方 jar 的 `trade_set`、`villager_trade` 掷交易（openspec 变更 vanilla-extra-villager-mob，规格 villager-trading）。
//!
//! 读本机的官方 jar，缺了直接失败。

use modtest::commandhost::CommandGame;
use modtest::sim;
use sim::mob::Kind;
use sim::trading::MerchantOffer;
use std::collections::BTreeSet;

const ROLLS: usize = 60;

/// 一局带官方 jar 的游戏，和一只拿来当商人的牛（不看商人是谁的交易都掷得出来）。
fn market() -> (CommandGame, u32) {
    crate::vanilla_extra::setup();
    let jar = assets::find_jar(None).expect("找不到 26.3 的官方 jar");
    let mut g = CommandGame::with_jar(&jar);
    let cow = g.mob(Kind::Cow, glam::DVec3::new(0.5, 64.0, 0.5));
    (g, cow)
}

fn roll(g: &mut CommandGame, mob: u32, set: &str) -> Vec<MerchantOffer> {
    g.commands.roll_offers(&mut g.host, mob, set)
}

/// (付什么, 几个, 给什么, 几个, 能换几次, 经验)
fn row(o: &MerchantOffer) -> (&'static str, i32, &'static str, u8, i32, i32) {
    (o.base_cost_a.stack.name(), o.base_cost_a.count(), o.result.name(), o.result.count, o.max_uses, o.xp)
}

/// 能力 villager-trading / 一级里掷出哪几笔 / 农民第一级
#[test]
fn a_level_offers_two_different_trades_from_its_list() {
    let (mut g, cow) = market();
    // jar 里 `villager_trade/farmer/1/` 的五份；没写的 xp 是 1、个数是 1
    let all = BTreeSet::from([
        ("wheat", 20, "emerald", 1, 16, 2),
        ("potato", 26, "emerald", 1, 16, 2),
        ("carrot", 22, "emerald", 1, 16, 2),
        ("beetroot", 15, "emerald", 1, 16, 2),
        ("emerald", 1, "bread", 6, 16, 1),
    ]);
    let mut seen = BTreeSet::new();
    for _ in 0..ROLLS {
        let offers = roll(&mut g, cow, "minecraft:farmer/level_1");
        let rows: BTreeSet<_> = offers.iter().map(row).collect();
        assert_eq!((offers.len(), rows.len()), (2, 2), "{rows:?}");
        assert!(offers.iter().all(|o| o.price_multiplier == 0.05 && o.uses == 0 && o.demand == 0));
        seen.extend(rows);
    }
    assert_eq!(seen, all);
}

/// 能力 villager-trading / 附魔的附加价 / 盔甲匠第四级
#[test]
fn enchanted_gear_costs_its_enchanting_level_more() {
    let (mut g, cow) = market();
    let mut prices = BTreeSet::new();
    for _ in 0..ROLLS {
        for o in roll(&mut g, cow, "minecraft:armorer/level_4") {
            assert!(o.result.name().starts_with("diamond_"), "{}", o.result.name());
            assert!(sim::components::get(&o.result, "minecraft:enchantments").is_some(), "{:?}", o.result);
            // 附加价只用来算价钱，不留在物品上
            assert!(sim::components::get(&o.result, "minecraft:additional_trade_cost").is_none());
            if o.result.name() == "diamond_boots" {
                prices.insert(o.base_cost_a.count());
            }
        }
    }
    // 底价 8，附加 5～19
    assert!(prices.len() > 3 && prices.iter().all(|p| (13..=27).contains(p)), "{prices:?}");
}

/// 能力 villager-trading / 交易只给对的商人 / 渔夫的船
#[test]
fn a_trade_for_one_villager_type_is_not_offered_to_others() {
    let (mut g, cow) = market();
    for _ in 0..ROLLS {
        // 牛不是哪一种村民，五种船一种也不收，只剩河豚那一笔
        let names: Vec<_> = roll(&mut g, cow, "minecraft:fisherman/level_5").iter().map(|o| o.base_cost_a.stack.name()).collect();
        assert_eq!(names, ["pufferfish"]);
    }
}

/// 能力 villager-trading / 一级里掷出哪几笔 / 没有这张表
#[test]
fn an_unknown_set_offers_nothing() {
    let (mut g, cow) = market();
    assert!(roll(&mut g, cow, "minecraft:rmc_nosuch/level_1").is_empty());
}
