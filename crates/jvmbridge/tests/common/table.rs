//! 真的 `game::Game` 加一个平地：走刻是没有宿主的 `Game::tick_all`，和专用服务器一样。要看一刻里的先后、两刻之间的任务用它。

use super::{Started, said};
use game::access::{EditWorld, Sight, edit};
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::hooks::{LevelLoad, LevelUnload};
use sim::player::GameMode;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use world::log::Capture;
use world::{AIR, BlockId, STONE};

/// [`Table::ask`] 放方块的地方。
pub const AT: IVec3 = IVec3::new(2, 64, 2);

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(HashMap<[i32; 3], BlockId>);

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

/// 一局游戏，只有甲。建的时候触发世界打开，丢掉时触发世界关闭，甲也走。
pub struct Table {
    pub g: Game,
    pub w: Flat,
}

impl Table {
    pub fn new(s: &Started) -> Self {
        s.hooks.clear_payloads();
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.lv.set_hooks(s.hooks.clone());
        g.mobs.set_hooks(s.hooks.clone());
        g.player.on_ground = true;
        g.spawned = true;
        g.inv = Default::default();
        g.set_me(Me::new("甲", 1));
        let w = Flat::default();
        g.lv.fire_world::<LevelLoad>(&Sight(&w), |level| LevelLoad { level });
        Self { g, w }
    }

    pub fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        }
    }

    pub fn block(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 在 `p` 放 `block`，照真的放：带方块实体的才会有。
    pub fn put(&mut self, p: IVec3, block: &str) {
        let id = world::id_of(block).unwrap_or_else(|| panic!("应有 {block}"));
        edit(&mut self.w, &mut self.g.lv, |e| e.set(p, id));
        assert_eq!(self.block(p), id, "前提：放上了 {block}");
    }

    /// 在 [`AT`] 放 `block`，空手右键它一次，返回模组说的话。
    pub fn ask(&mut self, block: &str) -> Vec<String> {
        self.put(AT, block);
        let log = Capture::start();
        let hit = BlockHit { pos: AT, normal: IVec3::Y, point: AT.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        said(&log.lines())
    }

    /// 办排着的任务，离下一刻还有 `left`；返回模组说的话。
    pub fn run(&mut self, left: Duration) -> Vec<String> {
        let log = Capture::start();
        self.g.run_mod_tasks(&mut self.w, Instant::now() + left);
        said(&log.lines())
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            // 先后照 `session::close`
            if let Some(t) = self.g.lv.hooks.tasks() {
                t.stopped();
            }
            self.g.lv.fire_world::<LevelUnload>(&Sight(&self.w), |level| LevelUnload { level });
            self.g.lv.hooks.clear_payloads();
            // 甲也走，桥才不再记着这个名字：别的测试的世界里那个编号没有名字。`Game::leave` 会留一个同编号的空位子，不用它
            if let Some(r) = self.g.lv.hooks.riders() {
                r.left(sim::mob::PLAYER);
            }
        }
    }
}
