//! 场景测试：能力 passable-foliage（openspec 变更 passable-foliage-mod，`specs/passable-foliage/spec.md`）的全部场景。
//! 没装模组时的对照在 `crates/sim/tests/scenario/leaves_vanilla.rs`。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block};
use sim::mob::Kind;
use sim::player::Keys;
use world::blocks::flag;
use world::{AIR, BlockId, GRASS, STONE, reg};

fn game() -> Game {
    modtest::install_test_mods_with(&[&passablefoliage::MOD]);
    Game::new(&[], RulesDir::new().path()).unwrap()
}

/// `ys` 这几层、(0, 0) 周围 `r` 格全是橡树树叶。
fn leaves(g: &Game, ys: std::ops::Range<i32>, r: i32) {
    let id = block("minecraft:oak_leaves");
    for y in ys {
        for z in -r..=r {
            for x in -r..=r {
                g.world.set(IVec3::new(x, y, z), id);
            }
        }
    }
}

// passable-foliage / 树叶能穿过 / 人穿过树叶落到地上
#[test]
fn player_falls_through_leaves() {
    let mut g = game();
    leaves(&g, 66..67, 3);
    g.player.pos = DVec3::new(0.5, 70.0, 0.5);
    g.walk(Keys::default(), 60);
    assert_eq!(g.player.pos.y, 64.0);
}

/// 默认的模组名单里有它；标签里正好是搬家前按类 `LeavesBlock` 认的那些方块。
#[test]
fn same_blocks_as_before_the_move() {
    game();
    let r = reg();
    for b in &r.blocks {
        assert_eq!(r.state(b.base).flag(flag::PASSABLE), b.is("LeavesBlock"), "{}", b.name);
    }
}

// passable-foliage / 树叶能穿过 / 出生点在树下
#[test]
fn spawn_is_under_the_tree() {
    struct Trees(BlockId);
    impl sim::Blocks for Trees {
        fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
            match y {
                ..63 => STONE,
                63 => GRASS,
                68..=70 => self.0,
                _ => AIR,
            }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
        fn height(&self) -> world::LevelHeight {
            world::LevelHeight::new(-64, 384).unwrap()
        }
    }
    game();
    let w = Trees(block("minecraft:oak_leaves"));
    for k in [0, 7, 100, 440, -1] {
        let at = game::spawn::Search::new(IVec3::new(0, 64, 0), k).run(&w).unwrap();
        assert_eq!(at.y, 64.0, "应站在地面上，不是树冠上：{at}");
    }
}

// passable-foliage / 在树叶里 / 走得慢
#[test]
fn slower_in_leaves() {
    let walk = |in_leaves: bool| {
        let mut g = game();
        if in_leaves {
            leaves(&g, 64..66, 12);
        }
        g.player.pos = DVec3::new(0.5, 64.0, 0.5);
        g.walk(Keys { forward: true,..Keys::default() }, 20);
        assert_eq!(g.player.pos.y, 64.0);
        (g.player.pos - DVec3::new(0.5, 64.0, 0.5)).length()
    };
    let (air, slow) = (walk(false), walk(true));
    assert!(slow > air * 0.5 && slow < air * 0.95, "空气里 {air}，树叶里 {slow}");
}

// passable-foliage / 在树叶里 / 摔进树叶
#[test]
fn long_fall_into_leaves() {
    let mut g = game();
    leaves(&g, 64..80, 2);
    g.player.pos = DVec3::new(0.5, 75.0, 0.5);
    g.player.delta = DVec3::new(0.0, -0.5, 0.0);
    g.player.fall_distance = 25.0;
    let before = g.player.vitals.health;
    g.walk(Keys::default(), 1);
    assert_eq!(before - g.player.vitals.health, 8.0);
    assert!(g.player.fall_distance <= 1.0, "{}", g.player.fall_distance);
    let hit = reg().block(block("minecraft:oak_leaves")).sounds[0];
    assert!(g.player.sounds.iter().any(|s| s.0 == hit), "{:?}", g.player.sounds);
}

/// 树叶：能走进去，慢一点；从高处掉进厚树叶里摔不死（从 `sim/src/player.rs` 的 `through_leaves` 搬来，数值没动）。
#[test]
fn through_leaves() {
    use sim::player::{GameMode, Options, Player};
    struct Crown(bool);
    impl sim::Blocks for Crown {
        fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
            if y < 64 { STONE } else if y < 70 && self.0 { reg().default_of("oak_leaves").unwrap() } else { AIR }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }
    game();
    let o = Options::default();
    let walk = |leaves: bool| {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        for _ in 0..40 {
            p.tick(&Crown(leaves), Keys { forward: true, ..Default::default() }, &o);
        }
        (p.pos - p.old_pos).length()
    };
    assert!(walk(true) > 0.05 && walk(true) < walk(false) * 0.9, "{} {}", walk(true), walk(false));
    let mut p = Player::new(DVec3::new(0.5, 110.0, 0.5), GameMode::Survival);
    for _ in 0..300 {
        p.tick(&Crown(true), Keys::default(), &o);
        p.live(&Crown(true));
    }
    assert!(p.on_ground && (p.pos.y - 64.0).abs() < 0.01 && p.alive() && p.vitals.health >= 11.0, "{} {}", p.pos.y, p.vitals.health);
}

// passable-foliage / 在树叶里 / 从不高的地方摔进树叶
#[test]
fn short_fall_is_cushioned() {
    let mut g = game();
    leaves(&g, 64..67, 2);
    g.player.pos = DVec3::new(0.5, 67.5, 0.5);
    g.player.delta = DVec3::new(0.0, -0.8, 0.0);
    g.player.fall_distance = 10.0;
    let before = g.player.vitals.health;
    g.walk(Keys::default(), 40);
    assert_eq!((g.player.pos.y, g.player.vitals.health), (64.0, before));
}

// passable-foliage / 在树叶里 / 生物摔进树叶（没装模组的那一半在 scenario_leaves_vanilla）
#[test]
fn cow_is_cushioned() {
    let mut g = game();
    leaves(&g, 64..67, 6);
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 76.0, 0.5), false, false);
    let full = g.mobs.list.iter().find(|m| m.id == id).unwrap().health;
    g.mob_ticks(80);
    let m = g.mobs.list.iter().find(|m| m.id == id).expect("牛应该还在");
    assert!(m.on_ground && m.pos.y < 65.0, "{}", m.pos);
    assert_eq!(m.health, full);
}

// passable-foliage / 在树叶里 / 创造模式飞着
#[test]
fn creative_flight_is_not_slowed() {
    let fly = |in_leaves: bool| {
        let mut g = game();
        if in_leaves {
            leaves(&g, 70..76, 24);
        }
        g.player.mode = sim::player::GameMode::Creative;
        g.player.flying = true;
        g.player.pos = DVec3::new(0.5, 72.0, 0.5);
        g.walk(Keys { forward: true, ..Keys::default() }, 20);
        assert!(g.player.flying, "前提：还在飞");
        g.player.pos
    };
    assert_eq!(fly(true), fly(false), "照原件：创造模式飞着的不管");
}
