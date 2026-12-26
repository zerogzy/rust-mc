//! 场景测试：没有模组时树叶照原版是实心的（openspec 变更 passable-foliage-mod，`specs/entity-inside/spec.md`
//! 「按标签去掉实体碰撞」的前两个场景，和 `specs/passable-foliage/spec.md`「生物摔进树叶」没装模组的那一半）。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block};
use sim::mob::Kind;
use sim::player::Keys;

fn game_with_leaves(ys: std::ops::Range<i32>) -> Game {
    let g = Game::new(&[], RulesDir::new().path()).unwrap();
    let id = block("minecraft:oak_leaves");
    for y in ys {
        for z in -6..=6 {
            for x in -6..=6 {
                g.world.set(IVec3::new(x, y, z), id);
            }
        }
    }
    g
}

// entity-inside / 按标签去掉实体碰撞 / 没有模组时树叶站得住人
#[test]
fn leaves_hold_a_player() {
    let mut g = game_with_leaves(66..67);
    g.player.pos = DVec3::new(0.5, 70.0, 0.5);
    g.walk(Keys::default(), 60);
    assert_eq!(g.player.pos.y, 67.0);
    assert!(g.player.on_ground);
}

// entity-inside / 按标签去掉实体碰撞 / 没有模组时生物绕不进树叶
#[test]
fn leaves_have_a_full_box() {
    modtest::install_test_mods();
    assert_eq!(sim::collide::solid_boxes(block("minecraft:oak_leaves")), [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
}

// passable-foliage / 在树叶里 / 生物摔进树叶（没装模组时）
#[test]
fn cow_is_hurt_on_top_of_leaves() {
    let mut g = game_with_leaves(64..67);
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 76.0, 0.5), false, false);
    let full = g.mobs.list.iter().find(|m| m.id == id).unwrap().health;
    g.mob_ticks(80);
    let m = g.mobs.list.iter().find(|m| m.id == id).expect("牛应该还在");
    assert!(m.on_ground && m.pos.y >= 67.0, "{}", m.pos);
    assert!(m.health < full);
}
