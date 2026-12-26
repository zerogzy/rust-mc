//! 场景测试：各种生物、掉落物、飞着的蛋，每一刻画面要用的样子相同（openspec 变更 entity-sync D7）。
//!
//! 走 `Controller::frame`。画面改读副本前后各写一份记录逐行比：环境变量 `RMC_TRACE_OUT` 给一个目录，就把记录写进去。

use crate::camera::Controller;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::Stack;
use sim::mob::{PLAYER, kind::ALL};
use sim::player::GameMode;
use std::fmt::Write;

const TICKS: u32 = 600;
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

/// 每种各一大一小，围着玩家一圈。
fn ring(c: &mut Controller) {
    let n = ALL.len() as f64 * 2.0;
    for (i, (kind, baby)) in ALL.into_iter().flat_map(|k| [(k, false), (k, true)]).enumerate() {
        let a = i as f64 / n * std::f64::consts::TAU;
        c.game.mobs.spawn(kind, FEET + DVec3::new(a.cos(), 0.0, a.sin()) * (6.0 + i as f64 % 3.0 * 2.0), baby, i % 5 == 0);
    }
}

/// 一份记录，和各种事发生了几次：走动、受伤、死亡、飞着的蛋、掉落物少了。
fn trace(seed: u64) -> (Vec<String>, [u32; 5]) {
    let mut c = Controller::new(FEET, GameMode::Creative);
    c.game.mobs = sim::mob::Mobs::new(seed);
    c.game.time.set(6000.0);
    (c.game.time.speed, c.game.time.paused) = (1.0, false);
    let mut w = Flat::default();
    let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
    ring(&mut c);
    let (mut out, mut seen) = (Vec::new(), [0; 5]);
    for t in 0..TICKS {
        // 每 20 刻打一只，轮着打：有的受惊跑开，有的打死
        if t % 20 == 10 && !c.game.mobs.list.is_empty() {
            let i = (t / 20 * 7) as usize % c.game.mobs.list.len();
            c.game.mobs.hurt(&|p: IVec3| w.block(p.x, p.y, p.z), i, if t % 60 == 10 { 100.0 } else { 1.0 }, PLAYER, Some(FEET), 0.4);
        }
        if t % 25 == 0 {
            let a = t as f64 * 0.7;
            c.game.mobs.throw_egg("egg", FEET + DVec3::Y * 1.6, DVec3::new(a.cos(), 0.4, a.sin()).normalize());
        }
        // 成对丢，好合并；有的落在脚边被捡起来
        if t % 30 < 2 {
            let at = FEET + DVec3::new((t / 30 % 4) as f64 * 1.5, 1.0, 0.0);
            c.game.drops.spawn_item(at, DVec3::new(0.02, 0.1, 0.0), Stack::named("dirt", 3).unwrap(), 10);
        }
        let (mobs, drops) = (c.game.mobs.list.len(), c.game.drops.list.len());
        c.frame(0.05, &mut w, &mut fx);
        let g = &c.game;
        let mut s = format!("{t}");
        for m in &g.mobs.list {
            write!(s, "\n {} {:?} 样{} 色{} 标{:x} 位{:?}{:?}{:?} 向{:?}{:?}{:?}", m.id, m.kind, m.variant, m.color, m.flags, m.pos, m.old, m.vel, (m.yaw, m.yaw_o), (m.head, m.head_o), (m.pitch, m.pitch_o)).unwrap();
            write!(s, " 走{:?} 立{:?} 翅{:?}{:?}", (m.walk, m.stride, m.stride_o), (m.stand, m.stand_o), (m.flap, m.flap_o), (m.spread, m.spread_o)).unwrap();
            write!(s, " 血{} 伤{} 死{} 龄{} 爱{} 地{} 吃{} 啄{} 盯{} 冷{} 光{} 摞{} 绳{:?} 磨{:?}", m.health, m.hurt, m.death, m.age, m.love, m.on_ground, m.eat, m.peck, m.target, m.cooldown, m.glow, m.on, m.leash, (m.mill, m.mill_rot)).unwrap();
            write!(s, " 照料{:?}", m.care).unwrap();
            seen[0] += (m.pos.distance(m.old) > 0.05) as u32;
            seen[1] += (m.hurt > 0) as u32;
            seen[2] += (m.death > 0) as u32;
        }
        for x in &g.mobs.shots {
            write!(s, "\n 飞{:?}{:?}{:?}{}", x.pos, x.old, x.vel, x.item).unwrap();
            seen[3] += 1;
        }
        for d in &g.drops.list {
            write!(s, "\n 掉{} {:?}{:?} {}x{} 过{} 捡{:?} 地{}", d.id, d.pos, d.old, d.stack.name(), d.stack.count, d.tick_count, d.picked, d.on_ground).unwrap();
        }
        seen[4] += (g.drops.list.len() < drops) as u32;
        assert!(t > 0 || mobs == ALL.len() * 2, "前提：每种都放出来了");
        out.push(s);
    }
    (out, seen)
}

// embedded-server / 生物由包更新 / 走着的生物（改之前和改之后逐刻相同）
#[test]
fn 各种生物和掉落物每刻的样子相同() {
    let dir = std::env::var_os("RMC_TRACE_OUT").map(std::path::PathBuf::from);
    let mut all = [0; 5];
    for seed in [41, 42] {
        let (a, seen) = trace(seed);
        let (b, _) = trace(seed);
        for (x, y) in a.iter().zip(&b) {
            assert!(x == y, "种子 {seed}：两遍不一样\n{x}\n---\n{y}");
        }
        all.iter_mut().zip(seen).for_each(|(n, k)| *n += k);
        if let Some(d) = &dir {
            std::fs::write(d.join(format!("entity-{seed}.txt")), a.join("\n")).unwrap();
        }
    }
    println!("走 伤 死 飞 掉落物少了：{all:?}");
    for (n, what) in all.into_iter().zip(["走动", "受伤", "死亡", "飞着的蛋", "掉落物合并或捡起"]) {
        assert!(n > 0, "前提：应有{what}，一次也没有");
    }
}
