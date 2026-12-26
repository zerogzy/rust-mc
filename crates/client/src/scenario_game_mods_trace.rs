//! 场景测试：枪和成片放置走整帧的入口，每一刻的权威状态相同（openspec 变更 game-mods design.md D7）。
//!
//! 和 `scenario_game_tick_trace.rs` 一样，环境变量 `RMC_TRACE_OUT` 给一个目录就把记录写进去：
//! 规则从 `client` 搬进 `game` 前后各写一份，逐行比。枪上记的组装是表里的编号，写成内容再记。

use crate::camera::Controller;
use crate::effortless::shape::Mode;
use crate::interact::EditWorld;
use crate::options::Act;
use crate::testkit::Flat;
use glam::DVec3;
use sim::item::{Slot, Stack};
use sim::player::GameMode;
use std::fmt::Write;
use world::blocks::reg;

const TICKS: u32 = 1200;
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

struct Rand(u64);

impl Rand {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % n as u64) as u32
    }
    fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
}

/// 一格东西。枪写出组装的内容（里面有弹药数、模式、配件）。
fn show(s: Slot) -> String {
    let Some(s) = s else { return "-".into() };
    if crate::guns::data::gun_of(s.id).is_some() {
        return format!("{}[{}]", s.name(), crate::guns::stack::write(&crate::guns::stack::build(&s)));
    }
    format!("{}x{}损{}#{}", s.name(), s.count, s.damage, s.tag)
}

/// 玩家放回原地，背包补满，前面立一排方块（有玻璃），放三只动物。
fn reset(c: &mut Controller, w: &mut Flat) {
    let hot = [("ak47", 1), ("smaw", 1), ("glock17", 1), ("grenade", 8), ("stone", 64), ("oak_planks", 40), ("iron_pickaxe", 1), ("stone", 9)];
    let rest = [("ammo762", 64), ("ammo762", 20), ("grenade", 8), ("ammo9mm", 40), ("smaw_rocket", 4), ("glass", 32)];
    c.game.inv.items = [None; 36];
    for (i, (name, n)) in hot.into_iter().chain([("", 0)]).chain(rest).enumerate() {
        if n > 0 {
            c.game.inv.items[i] = Some(Stack::named(name, n).unwrap_or_else(|| panic!("应有物品 {name}")));
        }
    }
    c.game.inv.offhand = None;
    (c.game.player.vitals.food, c.game.player.vitals.health) = (20, 20.0);
    c.game.place(FEET, 0.0, 0.0);
    w.0.clear();
    for x in -4..=4 {
        for y in 64..67 {
            let n = if (x + y) % 3 == 0 { "glass" } else { "oak_planks" };
            w.apply(&[([x, y, 12], reg().default_of(n).unwrap())]);
        }
    }
    c.game.mobs.list.clear();
    for (kind, x) in [(sim::mob::Kind::Cow, -2.0), (sim::mob::Kind::Sheep, 1.0), (sim::mob::Kind::Pig, 3.0)] {
        c.game.mobs.spawn(kind, DVec3::new(x, 64.0, 8.0), false, false);
    }
}

/// 一份记录，和各种事各发生了几次：花弹药、打到动物、方块变了、有飞行物、成片放了、撤销了。
fn trace(seed: u64, mode: GameMode) -> (Vec<String>, [u32; 6]) {
    let mut c = Controller::new(FEET, mode);
    c.game.time.set(6000.0);
    (c.game.time.speed, c.game.time.paused) = (1.0, false);
    let mut w = Flat::default();
    let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
    let mut k = Rand(seed);
    let mut seen = [0; 6];
    let mut out = Vec::new();
    let mut down = [false; 2];
    for t in 0..TICKS {
        if t % 300 == 0 {
            c.eff.set_mode(Mode::Disabled);
            reset(&mut c, &mut w);
        }
        // 前 200 刻打枪，后 100 刻成片放置
        let building = t % 300 >= 200;
        if t % 300 == 200 {
            for (i, a) in [Act::Attack, Act::Use].into_iter().enumerate() {
                down[i] = false;
                c.act(a, false);
            }
            c.eff.set_mode([Mode::Line, Mode::Wall, Mode::Cuboid][k.below(3) as usize]);
        }
        if k.chance(3) || t % 300 == 200 {
            let n = if building { 4 + k.below(4) } else { k.below(4) } as usize;
            if let Some(n) = { let Controller { guns, game, .. } = &mut c; guns.select(&game.inv, n) } {
                c.game.inv.selected = n;
            }
        }
        if k.chance(10) {
            let to = DVec3::new(k.below(80) as f64 / 10.0 - 4.0, 63.8 + k.below(30) as f64 / 10.0, 6.0 + k.below(30) as f64 / 10.0);
            let p = &mut c.game.player;
            let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
            p.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            p.x_rot = (-(d.y / d.length().max(1e-6)).asin()).to_degrees() as f32;
        }
        for (i, a) in [Act::Attack, Act::Use].into_iter().enumerate() {
            if k.chance(if building { 25 } else if i == 0 { 15 } else { 5 }) {
                down[i] = !down[i];
                c.act(a, down[i]);
            }
        }
        for (a, p) in [(Act::Reload, 6), (Act::FireMode, 2), (Act::ScopeSwitch, 2), (Act::Inspect, 1)] {
            if !building && k.chance(p) {
                c.act(a, true);
            }
        }
        // 每一刻重新定枪的随机数：画特效用掉几个不影响下一刻打到哪
        crate::guns::motion::reseed(seed << 32 | (t as u64 + 1));
        let ammo = |c: &Controller| c.game.inv.items.iter().flatten().filter(|s| s.name().starts_with("ammo") || s.name() == "smaw_rocket").map(|s| s.count as u32).sum::<u32>();
        let (health, blocks, before) = (c.game.mobs.list.iter().map(|m| m.health).sum::<f32>(), w.0.clone(), ammo(&c));
        c.frame(0.05, &mut w, &mut fx);
        let mut undone = false;
        if building && k.chance(6) {
            let had = w.0.clone();
            c.eff_history(k.chance(35), &mut w);
            undone = w.0 != had;
        }
        let g = &c.game;
        let p = &g.player;
        let mut s = format!("{t} 格{} 疾跑{} 玩家{:?} 血{} 饱{}", g.inv.selected, p.sprinting, p.pos, p.vitals.health, p.vitals.food);
        write!(s, " 背包{}", g.inv.items.iter().map(|&s| show(s)).collect::<Vec<_>>().join(",")).unwrap();
        write!(s, " 副手{} 飞{:?}", show(g.inv.offhand), c.guns.missiles.iter().map(|m| (m.item, m.pos)).collect::<Vec<_>>()).unwrap();
        for m in &g.mobs.list {
            write!(s, " {:?}{:?}血{}", m.kind, m.pos, m.health).unwrap();
        }
        for d in &g.drops.list {
            write!(s, " 掉{:?}{}x{}", d.pos, d.stack.name(), d.stack.count).unwrap();
        }
        write!(s, " 方块{:?}", w.0.iter().collect::<std::collections::BTreeMap<_, _>>()).unwrap();
        seen[0] += (ammo(&c) < before) as u32;
        seen[1] += (g.mobs.list.iter().map(|m| m.health).sum::<f32>() < health) as u32;
        seen[2] += (!building && w.0 != blocks) as u32;
        seen[3] += (!c.guns.missiles.is_empty()) as u32;
        seen[4] += (building && !undone && w.0 != blocks) as u32;
        seen[5] += undone as u32;
        out.push(s);
    }
    (out, seen)
}

// game-authority / 枪由权威一侧结算、成片放置由权威一侧结算：和搬之前逐刻相同
#[test]
fn 开枪和成片放置每刻结果相同() {
    let dir = std::env::var_os("RMC_TRACE_OUT").map(std::path::PathBuf::from);
    let mut all = [0; 6];
    for (seed, mode) in [(31, GameMode::Survival), (32, GameMode::Survival), (33, GameMode::Creative)] {
        let (a, seen) = trace(seed, mode);
        let (b, _) = trace(seed, mode);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x, y, "种子 {seed}：两遍不一样");
        }
        for (n, k) in all.iter_mut().zip(seen) {
            *n += k;
        }
        if let Some(d) = &dir {
            std::fs::write(d.join(format!("mods-{seed}.txt")), a.join("\n")).unwrap();
        }
    }
    println!("弹药 打中 打碎 飞行物 成片 撤销：{all:?}");
    for (n, what) in all.into_iter().zip(["花弹药", "打到动物", "打坏方块", "飞行物", "成片放置", "撤销"]) {
        assert!(n > 0, "前提：记录里应有{what}，一次也没有");
    }
}
