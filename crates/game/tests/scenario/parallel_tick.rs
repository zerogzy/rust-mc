//! 场景测试：生物碰没碰到刺网、机器分给几条线程看，结果与一条线程时一样（openspec 变更 parallel-tick，specs/parallel-tick/spec.md）。

use game::Game;
use game::access::EditWorld;
use glam::DVec3;
use sim::Blocks;
use sim::mob::Kind;
use sim::player::GameMode;
use sim::sweep::Threads;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE, id_of};

/// y < 64 是石头，每隔 12 格立着一张刀片刺网。
struct Fenced {
    wire: BlockId,
    over: HashMap<[i32; 3], BlockId>,
}

impl Blocks for Fenced {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let bare = match y {
            ..64 => STONE,
            64 if x % 12 == 0 && z % 12 == 0 => self.wire,
            _ => AIR,
        };
        self.over.get(&[x, y, z]).copied().unwrap_or(bare)
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Fenced {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.over.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 400 头牛站在刺网中间走 40 刻。返回每刻每头牛的编号、血、位置、速度。
fn run(threads: Option<Threads>) -> Vec<Vec<(u32, f32, DVec3, DVec3)>> {
    let mut w = Fenced { wire: id_of("immersiveengineering:razor_wire").expect("有刀片刺网"), over: HashMap::new() };
    let mut g = Game::new(DVec3::new(30.5, 64.0, 30.5), GameMode::Creative);
    g.lv.threads = threads;
    for i in 0..400 {
        g.mobs.spawn(Kind::Cow, DVec3::new((i % 20) as f64 * 3.0 + 0.5, 64.0, (i / 20) as f64 * 3.0 + 0.5), false, false);
    }
    (0..40)
        .map(|_| {
            g.world_tick(&mut w, false);
            g.mobs.list.iter().map(|m| (m.id, m.health, m.pos, m.vel)).collect()
        })
        .collect()
}

// 结果和线程数无关 / 碰到刺网的生物
#[test]
fn razor_wire_hurts_the_same_mobs_on_any_number_of_threads() {
    let want = run(None);
    let full = want[0].iter().map(|m| m.1).fold(0.0, f32::max);
    let hurt = |t: &[(u32, f32, DVec3, DVec3)]| t.iter().filter(|m| m.1 < full).count();
    assert!((1..400).contains(&hurt(&want[0])), "前提：第一刻有的扎着、有的没扎着，扎着 {}", hurt(&want[0]));
    for n in [1, 4, 15] {
        let got = run(Some(Threads::new(Arc::new(jobs::pools_of(n)))));
        for (t, (got, want)) in got.iter().zip(&want).enumerate() {
            assert_eq!(got, want, "{n} 条线程：第 {t} 刻");
        }
    }
}
