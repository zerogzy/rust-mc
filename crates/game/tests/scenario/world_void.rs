//! 场景测试：掉落物掉出世界（openspec 变更 vanilla-parity-2，`specs/world-height/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::Game;
use game::access::EditWorld;
use glam::DVec3;
use sim::Blocks;
use sim::item::Stack;
use sim::player::GameMode;
use world::{AIR, BlockId, LevelHeight, STONE};

/// 超平坦：0 到 63 是石头，别处是空气，高度用默认的 0 到 2047。
struct Flat {
    /// 列加载好了没有。
    loaded: bool,
}

impl Blocks for Flat {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if (0..64).contains(&y) { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        self.loaded
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

/// 在高度 y 放一个静止的掉落物，过一刻。玩家在 100 多格外，捡不到。
fn after_one_tick(loaded: bool, y: f64) -> Game {
    let w = Flat { loaded };
    assert_eq!(w.height(), LevelHeight::TALL, "前提：最低 0，虚空线在 -64");
    let mut g = Game::new(DVec3::new(100.5, 64.0, 100.5), GameMode::Survival);
    g.drops.spawn_item(DVec3::new(0.5, y, 0.5), DVec3::ZERO, Stack::named("dirt", 1).unwrap(), 0);
    assert_eq!(g.drops.list.len(), 1, "前提：掉落物放进去了");
    let picked = g.drops.tick(&w, &g.player, true, &mut g.inv, &mut g.lv, false);
    assert!(picked.is_empty(), "前提：没有被玩家捡走");
    g
}

// world-height / 掉出世界 / 掉落物
#[test]
fn 虚空线以下的掉落物过一刻就没了() {
    assert!(after_one_tick(true, -70.0).drops.list.is_empty());
}

// world-height / 掉出世界 / 掉落物（对照：低于最低高度，还没到虚空线）
#[test]
fn 虚空线以上的掉落物还在() {
    assert_eq!(after_one_tick(true, -60.0).drops.list.len(), 1);
}

// world-height / 掉出世界 / 没加载的列
#[test]
fn 没加载的列里掉落物不动() {
    let g = after_one_tick(false, -70.0);
    assert_eq!(g.drops.list.len(), 1, "没加载的列里不应消失");
    assert_eq!(g.drops.list[0].pos, DVec3::new(0.5, -70.0, 0.5), "没加载的列里不应动");
}
