//! 场景测试：物品冷却，客户端这一半（openspec 变更 vanilla-extra-shields，`specs/vanilla-extra-shields/spec.md` 的「物品冷却」）。
//! 规则在 `crates/game/tests/scenario/item_cooldowns.rs`，包发给谁、存不存在
//! `crates/server/tests/scenario/net_item_cooldowns.rs`。
//!
//! 测试台是 [`Party`]：真的专用服务器，两个客户端走 QUIC，右键走客户端真实的按键。
//! 写的时候还没有盾牌，用底层的金苹果代替：也是按住右键用，而且不饿也能吃。

use crate::options::Act;
use crate::scenario_player_attachments::Party;
use sim::item::Stack;

fn apple() -> Stack {
    Stack::named("golden_apple", 3).expect("前提：物品表里有金苹果")
}

/// `who` 的客户端觉得金苹果还剩多少冷却。
fn percent(p: &mut Party, who: &str) -> f32 {
    p.client(who).c.game.player.cooldowns.percent(&apple(), 0.0)
}

/// `who` 正在吃没有：(服务器上，他自己的客户端预测的)。
fn eating(p: &mut Party, who: &str) -> (bool, bool) {
    (p.there(who, |g| g.hands_on.eating.is_some()), p.client(who).c.predictor.hands().eating.is_some())
}

// vanilla-extra-shields / 物品冷却 / 只告诉本人（本人的客户端记下来，自己也不预测使用；另一个人照用）
#[test]
fn 本人的客户端也用不了() {
    let mut p = Party::new(&[]);
    p.enter("Alice", 0);
    p.enter("Bob", 4);
    for who in ["Alice", "Bob"] {
        p.there(who, |g| {
            g.inv.items = [const { None }; 36];
            (g.inv.items[0], g.inv.selected) = (Some(apple()), 0);
        });
        p.wait("手里有金苹果", |p| p.client(who).c.game.inv.selected_stack() == Some(apple()));
        // 抬头看天，右键点不到方块
        p.client(who).c.game.player.x_rot = -90.0;
    }
    p.run(2);

    // 比 100 刻长：包在路上的几刻也算在里面，下面那 20 刻要全在冷却当中
    p.there("Alice", |g| g.player.cooldowns.add(&apple(), 200));
    p.wait("Alice 的客户端知道在冷却", |p| percent(p, "Alice") > 0.0);
    assert_eq!(percent(&mut p, "Bob"), 0.0, "Bob 的客户端上没有冷却");

    // 两个人都按住右键
    let before = percent(&mut p, "Alice");
    for who in ["Alice", "Bob"] {
        p.client(who).c.act(Act::Use, true);
    }
    for n in 1..=20 {
        p.run(1);
        assert_eq!(eating(&mut p, "Alice"), (false, false), "按住第 {n} 刻，Alice 用不了");
    }
    assert_eq!(eating(&mut p, "Bob"), (true, true), "同样按着，Bob 在吃");
    assert!(p.there("Alice", |g| g.player.cooldowns.is_on_cooldown(&apple())), "前提：服务器上还在冷却");
    let after = percent(&mut p, "Alice");
    assert!(0.0 < after && after < before, "客户端自己也在走：{before} → {after}");
    p.client("Bob").c.act(Act::Use, false);

    // 一直按着，冷却完就吃起来
    p.wait("冷却完了 Alice 吃起来", |p| eating(p, "Alice") == (true, true));
    assert_eq!(percent(&mut p, "Alice"), 0.0, "客户端上的冷却也没了");
}
