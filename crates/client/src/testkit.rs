//! client 测试共用的测试世界（只在测试时编译）。从 interact.rs 的测试里抽出来，场景测试也用。

use crate::interact::{Beasts, EditWorld};
use glam::DVec3;
use sim::Blocks;
use std::collections::HashMap;
use world::{AIR, BlockId};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { world::STONE } else { AIR })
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

/// 原点附近没有骑着东西的玩家；动物用传进来的这群。
pub fn nobody(mobs: &mut sim::mob::Mobs) -> Beasts<'_> {
    let env = sim::mob::Env { pos: DVec3::ZERO, eye: DVec3::ZERO, bbox: sim::Aabb::at_feet(DVec3::ZERO, 0.6, 1.8), seen: true, prey: true, sneaking: false, held: None, off: None, worn: [None; 4], staff: false, day: 6000.0, radius: 8, rain: false, thunder: false, clock: 6000 };
    Beasts { mobs, env, ride: None }
}
