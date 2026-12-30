//! 场景测试：同一串按键，走整帧的入口，每一刻的权威状态相同（openspec 变更 game-tick，`specs/game-authority/spec.md`）。
//!
//! 和 `scenario_game_authority_trace.rs` 不同的是这里走 `Controller::frame`：移动、世界、生物、掉落物、时间都在里面。
//! 按键由种子定，乱按几千刻，每刻记一行。改一刻的次序前后各写一份记录，逐行比就知道权威状态变没变：
//! 环境变量 `RMC_TRACE_OUT` 给一个目录，就把记录写进去。

use crate::camera::Controller;
use crate::interact::EditWorld;
use crate::options::Act;
use crate::testkit::Flat;
use glam::DVec3;
use sim::item::Stack;
use sim::player::GameMode;
use std::fmt::Write;
use world::blocks::reg;

/// 每个种子按多少刻。
const TICKS: u32 = 2400;

/// 按键脚本自己的随机数（xorshift），和游戏的分开。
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

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

/// 每 300 刻：玩家放回原地，背包补满，面前摆一排方块，放两只动物。
fn reset(c: &mut Controller, w: &mut Flat, t: u32) {
    let hot = [("stone", 64), ("bread", 16), ("iron_pickaxe", 1), ("oak_planks", 64), ("shears", 1), ("bucket", 3), ("apple", 16), ("iron_sword", 1)];
    c.game.inv.items = [const { None }; 36];
    for (i, (name, n)) in hot.into_iter().enumerate() {
        c.game.inv.items[i] = Some(Stack::named(name, n).unwrap_or_else(|| panic!("应有物品 {name}")));
    }
    c.game.inv.offhand = if t % 600 == 0 { Stack::named("torch", 32) } else { None };
    (c.game.player.vitals.food, c.game.player.vitals.health) = (10, 20.0);
    c.game.place(FEET, 0.0, 0.0);
    w.0.clear();
    let names = ["dirt", "crafting_table", "oak_planks", "lever", "sand", "furnace", "white_wool", "oak_fence", "glass"];
    for (i, n) in names.into_iter().enumerate() {
        let id = reg().default_of(n).unwrap_or_else(|| panic!("应有方块 {n}"));
        w.apply(&[([i as i32 % 5 - 2, 64 + i as i32 / 5, 3], id)]);
    }
    c.game.mobs.list.clear();
    for (kind, x) in [(sim::mob::Kind::Cow, -2.0), (sim::mob::Kind::Sheep, 2.0)] {
        c.game.mobs.spawn(kind, DVec3::new(x, 64.0, 1.5), false, false);
    }
}

/// 乱按出来的一份记录，和里面各种事各发生了几次：方块变了、吃了、打了动物、走动了、捡了东西、跳起来了。
fn trace(seed: u64, mode: GameMode) -> (Vec<String>, [u32; 6]) {
    let rules = modtest::RulesDir::new();
    let hooks = sim::hooks::build(&modlist::selected(Some(&["carryon"])).unwrap(), &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).unwrap();
    let hooks = std::sync::Arc::new(hooks);
    let mut c = Controller::new(FEET, mode);
    let carry = modapi::client::ClientContent::of(&hooks).keys().iter().find(|k| k.name() == "key.carry.desc").cloned().expect("应注册了搬运键");
    c.game.lv.set_hooks(hooks.clone());
    c.game.mobs.set_hooks(hooks);
    c.game.time.set(6000.0);
    (c.game.time.speed, c.game.time.paused) = (1.0, false);
    let mut w = Flat::default();
    let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
    let mut k = Rand(seed);
    let mut seen = [0; 6];
    let mut out = Vec::new();
    let mut down = [false; 9];
    const KEYS: [Act; 9] = [Act::Forward, Act::Back, Act::Left, Act::Right, Act::Jump, Act::Sneak, Act::Sprint, Act::Attack, Act::Use];
    for t in 0..TICKS {
        if t % 300 == 0 {
            reset(&mut c, &mut w, t);
        }
        let busy = c.game.hands_on.eating.is_some();
        if k.chance(if busy { 1 } else { 5 }) {
            c.game.inv.selected = k.below(13).min(8) as usize;
        }
        // 转头：多数时候对着面前那排东西，偶尔乱转
        if k.chance(8) {
            let to = DVec3::new(k.below(50) as f64 / 10.0 - 2.5, 62.5 + k.below(35) as f64 / 10.0, 1.0 + k.below(25) as f64 / 10.0);
            let p = &mut c.game.player;
            let d = to - (p.pos + DVec3::Y * p.eye_height_target() as f64);
            p.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            p.x_rot = (-(d.y / d.length().max(1e-6)).asin()).to_degrees() as f32;
        }
        if k.chance(3) {
            c.mouse(k.below(400) as f64 - 200.0, k.below(100) as f64 - 50.0);
        }
        for (i, a) in KEYS.into_iter().enumerate() {
            // 移动键按得短，免得走出去太远；左右键多按
            let p = match (i, down[i]) {
                (0..=3, false) => 2,
                (0..=3, true) => 25,
                (4, _) => 6,
                (5 | 6, _) => 3,
                (7, _) => 12,
                (_, false) => 9,
                (_, true) => if busy { 1 } else { 4 },
            };
            if k.chance(p) {
                down[i] = !down[i];
                c.act(a, down[i]);
                // 搬运键和潜行默认是同一个键
                match (a, down[i]) {
                    (Act::Sneak, true) => carry.press(),
                    (Act::Sneak, false) => carry.release(),
                    _ => {}
                }
            }
        }
        if k.chance(1) {
            c.act(Act::Pick, true);
        }
        let g = &c.game;
        let (food, health, pos, items, ground) = (g.player.vitals.food, g.mobs.list.iter().map(|m| m.health).sum::<f32>(), g.player.pos, g.inv.items.clone(), g.player.on_ground);
        let blocks = w.0.len();
        let n = c.game.ticks;
        c.frame(0.05, &mut w, &mut fx);
        assert_eq!(c.game.ticks, n + 1, "前提：一帧正好走一刻");

        let g = &c.game;
        let p = &g.player;
        let mut s = format!("{t} 刻{} 时{} 格{}", g.ticks, g.time.now(), g.inv.selected);
        write!(s, " 玩家{:?}{:?} 朝{},{} 地{} 血{} 饱{} 用{} 火{}", p.pos, p.delta, p.y_rot, p.x_rot, p.on_ground, p.vitals.health, p.vitals.food, p.vitals.using, p.vitals.fire).unwrap();
        write!(s, " 背包{:?} 副手{:?} 甲{:?} 手上{:?} 抱{}", g.inv.items, g.inv.offhand, g.inv.armor, g.inv.carried, g.inv.hands.busy).unwrap();
        write!(s, " 裂纹{:?} 吃{:?} 骑{:?} 睡{:?} 容器{}", g.hands_on.crack(), g.hands_on.eating.map(|e| (e.off, e.left)), g.ride, g.sleep, g.menu_id).unwrap();
        for m in &g.mobs.list {
            write!(s, " {:?}{:?}{:?}血{}", m.kind, m.pos, m.old, m.health).unwrap();
        }
        for d in &g.drops.list {
            write!(s, " 掉{:?}{:?}{}x{}", d.pos, d.delta, d.stack.name(), d.stack.count).unwrap();
        }
        let b: std::collections::BTreeMap<_, _> = w.0.iter().collect();
        write!(s, " 方块{b:?}").unwrap();

        seen[0] += (w.0.len() != blocks) as u32;
        seen[1] += (p.vitals.food > food) as u32;
        seen[2] += (g.mobs.list.iter().map(|m| m.health).sum::<f32>() < health) as u32;
        seen[3] += (p.pos.distance(pos) > 0.05) as u32;
        seen[4] += (g.inv.items != items) as u32;
        seen[5] += (ground && !p.on_ground) as u32;
        out.push(s);
    }
    (out, seen)
}

// game-authority / 一刻由一个入口推进 / 和拆之前逐刻相同
#[test]
fn 整帧走同一串按键每刻结果相同() {
    let dir = std::env::var_os("RMC_TRACE_OUT").map(std::path::PathBuf::from);
    let mut all = [0; 6];
    for (seed, mode) in [(21, GameMode::Survival), (22, GameMode::Survival), (23, GameMode::Creative)] {
        let (a, seen) = trace(seed, mode);
        let (b, _) = trace(seed, mode);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x, y, "种子 {seed}：两遍不一样");
        }
        for (n, k) in all.iter_mut().zip(seen) {
            *n += k;
        }
        if let Some(d) = &dir {
            std::fs::write(d.join(format!("frame-{seed}.txt")), a.join("\n")).unwrap();
        }
    }
    println!("方块 吃 打 走 背包 跳：{all:?}");
    for (n, what) in all.into_iter().zip(["方块变了", "吃东西", "打动物", "走动", "背包变了", "跳起来"]) {
        assert!(n > 0, "前提：乱按里应有{what}，一次也没有");
    }
}
