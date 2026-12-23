//! item-behavior 能力在 sim 层的场景测试（openspec 变更 mod-item-blockentity，
//! 规格 `openspec/changes/mod-item-blockentity/specs/item-behavior/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖：「注册物品时写食物数值」1 个（饱和不超过饥饿值）、「吃完时调用物品行为」3 个
//! （吃完调用一次、调用时食物数值已经加上、随机数是确定的）、「原版食物不受影响」1 个（面包的数值不变）。
//! 其余场景要走物品栏、按住使用键计时，在 client 测。
//!
//! 约定（design.md D1～D3）：
//! - 用 `modtest::Game`（模组列表里放 `modtest::TEST_A`），玩家是生存模式；
//! - 吃完的结算走 `sim::item_behavior::settle`（加饥饿值和饱和 → 调行为），返回行为交出的命令（还没执行）；
//! - 命令的执行路径在测试里模拟：`Cmd::Potion(e, t, a)` 用 `Player::affect(e, t, a)` 加到玩家身上；
//! - `tonic` 的调用记录是本线程的（`modtest::tonic_calls`），每个测试开头先清掉；
//! - 期望值一律来自规格。

use modtest::{Game, RulesDir, TEST_A, clear_tonic_calls, install_test_mods, tonic_calls};
use sim::hooks::Cmd;
use sim::item_behavior::settle;
use sim::player::GameMode;
use sim::vitals::Effect;
use world::BlockId;
use world::blocks::reg;

// ---------------- 辅助 ----------------

/// 用 `rmc_test_a` 建一局（种子 1）。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    (g, rules)
}

/// 物品名字 → 背包编号。
fn item(name: &str) -> BlockId {
    install_test_mods();
    reg().item(name).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 把玩家设成生存模式、这个饥饿值和饱和、身上没有效果。
fn set_vitals(g: &mut Game, food: i32, saturation: f32) {
    g.player.mode = GameMode::Survival;
    g.player.vitals.food = food;
    g.player.vitals.saturation = saturation;
    g.player.vitals.effects.clear();
}

/// 模拟命令的执行路径：把命令里的药水效果加到玩家身上。
fn apply_potions(g: &mut Game, cmds: &[Cmd]) {
    for c in cmds {
        if let Cmd::Potion(e, t, a) = c {
            g.player.affect(*e, *t, *a);
        }
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-4
}

// ---------------- 注册物品时写食物数值 ----------------

// item-behavior / 注册物品时写食物数值 / 饱和不超过饥饿值
#[test]
fn feast_saturation_capped_by_food_level() {
    let (mut g, _rules) = game();
    set_vitals(&mut g, 18, 18.0);
    let feast = item("rmc_test_a:feast");
    let _ = settle(&mut g.player, feast, &mut g.lv);
    assert_eq!(g.player.vitals.food, 20, "饥饿值 18 + 营养 14 应封顶到 20");
    assert!(near(g.player.vitals.saturation, 20.0), "饱和应不超过新的饥饿值 20，实际 {}", g.player.vitals.saturation);
}

// ---------------- 吃完时调用物品行为 ----------------

// item-behavior / 吃完时调用物品行为 / 吃完调用一次
#[test]
fn tonic_behaviour_called_once() {
    let (mut g, _rules) = game();
    clear_tonic_calls();
    set_vitals(&mut g, 10, 0.0);
    let tonic = item("rmc_test_a:tonic");
    let cmds = settle(&mut g.player, tonic, &mut g.lv);
    assert_eq!(tonic_calls().len(), 1, "行为应被调用恰好 1 次，记录 {:?}", tonic_calls());
    let fire: Vec<&Cmd> = cmds.iter().filter(|c| matches!(c, Cmd::Potion(Effect::FireResistance, ..))).collect();
    assert_eq!(fire, vec![&Cmd::Potion(Effect::FireResistance, 400, 1)], "返回的命令里应恰好有一条抗火 400 刻 amplifier 1，实际 {cmds:?}");
    apply_potions(&mut g, &cmds);
    let got: Vec<_> = g.player.vitals.effects.iter().filter(|(e, ..)| *e == Effect::FireResistance).copied().collect();
    assert_eq!(got, vec![(Effect::FireResistance, 400, 1)], "玩家身上应有抗火，剩余 400 刻、amplifier 1，实际 {:?}", g.player.vitals.effects);
}

// item-behavior / 吃完时调用物品行为 / 调用时食物数值已经加上
#[test]
fn tonic_sees_food_already_added() {
    let (mut g, _rules) = game();
    clear_tonic_calls();
    set_vitals(&mut g, 10, 0.0);
    let tonic = item("rmc_test_a:tonic");
    let _ = settle(&mut g.player, tonic, &mut g.lv);
    assert_eq!(tonic_calls(), vec![12], "行为调用时读到的饥饿值应是 10 + 营养 2 = 12");
}

// item-behavior / 吃完时调用物品行为 / 随机数是确定的
#[test]
fn gamble_random_is_deterministic() {
    let gamble = item("rmc_test_a:gamble");
    let run = || {
        let (mut g, _rules) = game();
        (0..100)
            .map(|_| {
                set_vitals(&mut g, 10, 0.0);
                let cmds = settle(&mut g.player, gamble, &mut g.lv);
                cmds.iter().any(|c| matches!(c, Cmd::Potion(Effect::Poison, ..)))
            })
            .collect::<Vec<bool>>()
    };
    let a = run();
    let b = run();
    assert_eq!(a.len(), 100);
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        assert_eq!(x, y, "同一个种子，第 {i} 次有没有中毒应相同");
    }
    assert!(a.iter().any(|&x| x) && a.iter().any(|&x| !x), "100 次里应有中有不中（30% 概率），实际中了 {} 次", a.iter().filter(|&&x| x).count());
}

// ---------------- 原版食物不受影响 ----------------

// item-behavior / 原版食物不受影响 / 面包的数值不变
#[test]
fn bread_values_unchanged() {
    let (mut g, _rules) = game();
    set_vitals(&mut g, 10, 0.0);
    let bread = item("minecraft:bread");
    let _ = settle(&mut g.player, bread, &mut g.lv);
    assert_eq!(g.player.vitals.food, 15, "饥饿值 10 + 面包营养 5 = 15");
    assert!(near(g.player.vitals.saturation, 6.0), "饱和应是 5 × 0.6 × 2 = 6，实际 {}", g.player.vitals.saturation);
}
