//! 场景测试：一个世界、一个玩家的状态不和别的共用（openspec 变更 global-state，`specs/global-state/spec.md`）。
//! 网格和画面的几条在 `crates/client/src/scenario_global_state.rs`，扫源码的在 `crates/sim/tests/scenario/global_state.rs`。

use game::access::{EditWorld, edit};
use game::{Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::Stack;
use sim::player::GameMode;
use std::collections::HashMap;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn item(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("应有物品 {name}"))
}

fn game() -> Game {
    let mut g = Game::new(FEET, GameMode::Survival);
    (g.player.on_ground, g.spawned) = (true, true);
    g.inv = Default::default();
    g
}

fn tick(g: &mut Game, w: &mut Flat) {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
}

/// 离玩家远远的地方有一条朝东的传送带，上面躺着一块铁锭。
fn belt() -> (Game, Flat) {
    let (mut g, mut w) = (game(), Flat::default());
    let id = reg().with(reg().default_of("conveyor_basic").expect("应有传送带"), "facing", "east");
    edit(&mut w, &mut g.lv, |e| (10..14).for_each(|x| e.set(IVec3::new(x, 64, 10), id)));
    g.drops.spawn_item(DVec3::new(10.5, 64.13, 10.5), DVec3::ZERO, item("iron_ingot"), 0);
    (g, w)
}

// global-state / 世界的状态不和别的世界共用 / 两个世界的传送带
#[test]
fn 两个世界的传送带() {
    const TICKS: usize = 20;
    let (mut g, mut w) = belt();
    (0..TICKS).for_each(|_| tick(&mut g, &mut w));
    let alone = g.drops.list[0].pos;
    assert!(alone.x > 11.0, "前提：只有一个世界时被带着走：{alone}");

    let mut two = [belt(), belt()];
    for _ in 0..TICKS {
        two.iter_mut().for_each(|(g, w)| tick(g, w));
        assert_eq!(two[0].0.lv.time, two[1].0.lv.time, "前提：同一个游戏刻");
    }
    assert_eq!(two[0].0.drops.list[0].id, two[1].0.drops.list[0].id, "前提：掉落物的编号相同");
    assert_eq!([&two[0], &two[1]].map(|(g, _)| g.drops.list[0].pos), [alone; 2]);
}
