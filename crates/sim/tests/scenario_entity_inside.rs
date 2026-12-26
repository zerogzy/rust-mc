//! 场景测试：能力 entity-inside（openspec 变更 passable-foliage-mod，`specs/entity-inside/spec.md`）里
//! 「标签不存在」「每一格一次」。没有模组时的两个场景在 `scenario/leaves_vanilla.rs`。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_wool`。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir};
use sim::entity_inside::InsideCtx;
use sim::hooks::{Env, ModDef, Registrar, build_all};
use sim::player::Keys;
use std::sync::Mutex;

/// 回调记下来的（方块名、是不是第一格、是不是玩家）。
static SEEN: Mutex<Vec<(&'static str, bool, bool)>> = Mutex::new(Vec::new());

fn note(c: &mut InsideCtx) {
    SEEN.lock().unwrap().push((world::reg().block(c.state).name, c.first, c.entity.is_player()));
}

/// 羊毛没有碰撞。
static WOOL: ModDef = ModDef { id: "rmc_test_wool", deps: &[], init: |r: &mut Registrar| r.no_collision_blocks("minecraft:wool", note) };
static NO_TAG: ModDef = ModDef { id: "rmc_test_no_tag", deps: &[], init: |r: &mut Registrar| r.no_collision_blocks("minecraft:no_such_tag", note) };

// entity-inside / 实体在方块里的回调 / 每一格一次
#[test]
fn called_once_per_block() {
    modtest::install_test_mods_with(&[&WOOL]);
    let rules = RulesDir::new();
    let mut g = Game::new(&[], rules.path()).unwrap();
    let wool = modtest::block("minecraft:white_wool");
    for y in 64..66 {
        g.world.set(IVec3::new(0, y, 0), wool);
    }
    g.player.pos = DVec3::new(0.5, 64.0, 0.5);
    g.walk(Keys::default(), 1);
    assert_eq!(g.player.pos, DVec3::new(0.5, 64.0, 0.5), "羊毛不该把人挤开");
    assert_eq!(g.player.vitals.health, 20.0, "埋在羊毛里不该闷伤");
    assert_eq!(*SEEN.lock().unwrap(), [("white_wool", true, true), ("white_wool", false, true)]);
    assert!(!world::reg().collision(wool).is_empty(), "形状表不该变");
}

// entity-inside / 按标签去掉实体碰撞 / 标签不存在
#[test]
fn unknown_tag_is_an_error() {
    let rules = RulesDir::new();
    let e = build_all(&[&NO_TAG], &Env { rules_dir: rules.path().to_path_buf() }).err().expect("应该报错");
    assert!(e.contains("rmc_test_no_tag") && e.contains("minecraft:no_such_tag"), "{e}");
}
