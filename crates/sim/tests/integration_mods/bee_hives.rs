//! 蜂箱每刻的更新（`mob/bee.rs` 的 `tick_hives`）。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir};

/// x、z 一正一负的蜂箱：错开更新用的 `x ^ z` 是负的，以前加刻数时溢出，调试版直接崩。
#[test]
fn hive_with_mixed_sign_coordinates() {
    let rules = RulesDir::new();
    let mut g = Game::new(&[], rules.path()).unwrap();
    let p = IVec3::new(-3, 64, 4);
    assert!((p.x ^ p.z) < 0, "前提：异或是负的");
    g.world.set(p, modtest::block("minecraft:beehive"));
    g.player.pos = DVec3::new(0.5, 64.0, 0.5);
    g.mobs.add_hive(p);
    g.mob_ticks(40);
    assert!(g.mobs.hives.contains_key(&p), "蜂箱还在，应还记着它");
}
