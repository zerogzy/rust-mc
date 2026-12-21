//! 事件总线的改前改后基准（openspec 变更 mod-event-bus，design.md D13）。属于端到端这一档，不进 `cargo test`。
//!
//! `cargo run --release -p sim --bin bench_hooks`
//!
//! 测三项，每项先预热一轮，再跑 5 轮取中位数：
//! 1. 填满石头的测试世界里用 `Edits::dig` 挖 10 万格，每格耗时；
//! 2. 爆炸 1000 次，每次耗时；
//! 3. 自然生成（`Mobs::tick`，玩家一直往前走、不停进新区块）跑 1000 刻，每刻耗时。

use glam::{DVec3, IVec3};
use sim::Aabb;
use sim::hooks::Actor;
use sim::item::Stack;
use sim::level::{Level, View};
use sim::mob::{Env, Mobs};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use std::time::Instant;
use world::blocks::reg;
use world::fast::Map;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Stone(Map<IVec3, BlockId>);

impl View for Stone {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.get(&p).copied().unwrap_or(if p.y < 64 { STONE } else { AIR })
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
}

impl Stone {
    fn write(&mut self, l: Vec<([i32; 3], BlockId)>) {
        self.0.extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
    }
}

/// 草地：y = 63 是草方块，下面是泥土。
struct Grass {
    grass: BlockId,
    dirt: BlockId,
}

impl View for Grass {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            63 => self.grass,
            ..63 => self.dirt,
            _ => AIR,
        }
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
}

const DIGS: usize = 100_000;
const BLASTS: usize = 1000;
const TICKS: usize = 1000;
const ROUNDS: usize = 5;

/// 挖 10 万格，返回每格的纳秒数。
fn dig_round() -> f64 {
    let mut w = Stone::default();
    let mut lv = Level::new(7);
    let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let who = Actor::new(&player, Stack::named("iron_pickaxe", 1));
    // 100 × 100 × 10 的一块，从上往下一层层挖
    let start = Instant::now();
    for i in 0..DIGS {
        let p = IVec3::new((i % 100) as i32, 63 - (i / 10_000) as i32, ((i / 100) % 100) as i32);
        let mut e = Edits::new(&w, &mut lv);
        e.dig(p, &who);
        let l = e.finish();
        w.write(l);
        lv.events.clear();
    }
    start.elapsed().as_nanos() as f64 / DIGS as f64
}

/// 爆炸 1000 次（各在一块没炸过的石头里），返回每次的纳秒数。
fn blast_round() -> f64 {
    let mut w = Stone::default();
    let mut lv = Level::new(7);
    let start = Instant::now();
    for i in 0..BLASTS {
        let c = DVec3::new((i % 32) as f64 * 20.0 + 0.5, 60.5, (i / 32) as f64 * 20.0 + 0.5);
        let mut e = Edits::new(&w, &mut lv);
        e.explode(c, 4.0);
        e.flush();
        let l = e.finish();
        w.write(l);
        lv.events.clear();
    }
    start.elapsed().as_nanos() as f64 / BLASTS as f64
}

/// 自然生成跑 1000 刻，返回每刻的纳秒数。
fn spawn_round() -> f64 {
    let r = reg();
    let v = Grass { grass: r.default_of("grass_block").unwrap(), dirt: r.default_of("dirt").unwrap() };
    let mut m = Mobs::new(7);
    let start = Instant::now();
    for t in 0..TICKS {
        // 每刻往前走 4 格：不停有新区块进范围
        let pos = DVec3::new(t as f64 * 4.0, 64.0, 0.5);
        let env = Env {
            pos,
            eye: pos + DVec3::Y * 1.62,
            bbox: Aabb::at_feet(pos, 0.6, 1.8),
            seen: true,
            prey: true,
            sneaking: false,
            held: None,
            off: None,
            worn: [None; 4],
            staff: false,
            day: 6000.0,
            radius: 8,
            rain: false,
            thunder: false,
            clock: 6000,
        };
        m.tick(&v, &env);
        m.out = Default::default();
    }
    let ns = start.elapsed().as_nanos() as f64 / TICKS as f64;
    assert!(m.count() > 0, "一只也没生成");
    ns
}

fn median(f: fn() -> f64) -> f64 {
    f();
    let mut v: Vec<f64> = (0..ROUNDS).map(|_| f()).collect();
    v.sort_by(f64::total_cmp);
    v[ROUNDS / 2]
}

fn main() {
    let dig = median(dig_round);
    let blast = median(blast_round);
    let spawn = median(spawn_round);
    println!("dig      {:>10.0} ns/格   （{DIGS} 格，{ROUNDS} 轮中位数）", dig);
    println!("explode  {:>10.0} ns/次   （{BLASTS} 次，{ROUNDS} 轮中位数）", blast);
    println!("spawn    {:>10.0} ns/刻   （{TICKS} 刻，{ROUNDS} 轮中位数）", spawn);
}
