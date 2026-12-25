//! 场景测试：同一串按键，每一刻的结果相同（openspec 变更 game-crate，`specs/game-authority/spec.md`）。
//!
//! 按键、准星、潜行、换格子都由种子定，乱按几千刻，每刻记一行：玩家、背包、世界改动、动物、交互的事件、世界的事件。
//! 改交互的代码前后各写一份记录，逐行比就知道行为变没变：环境变量 `RMC_TRACE_OUT` 给一个目录，就把记录写进去。

use crate::testkit::Rig;
use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::player::GameMode;
use std::fmt::Write;
use world::blocks::reg;

/// 每个种子按多少刻。
const TICKS: u32 = 3000;

/// 按键脚本自己的随机数（xorshift），和游戏的分开。
struct Keys(u64);

impl Keys {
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

fn stock(rig: &mut Rig) {
    let hot = [("stone", 64), ("bread", 16), ("iron_pickaxe", 1), ("oak_planks", 64), ("shears", 1), ("bucket", 3), ("apple", 16), ("iron_sword", 1)];
    rig.inv.items = [None; 36];
    for (i, (name, n)) in hot.into_iter().enumerate() {
        rig.inv.items[i] = Some(Stack::named(name, n).unwrap_or_else(|| panic!("应有物品 {name}")));
    }
    rig.p.vitals.food = 10;
    rig.p.vitals.health = 20.0;
}

/// 玩家前面摆一排有反应的方块，再放几只动物。
fn furnish(rig: &mut Rig) {
    use crate::interact::EditWorld;
    let names = ["dirt", "crafting_table", "oak_planks", "lever", "sand", "furnace", "white_wool", "oak_fence", "glass"];
    for (i, n) in names.into_iter().enumerate() {
        let id = reg().default_of(n).unwrap_or_else(|| panic!("应有方块 {n}"));
        let x = i as i32 % 5 - 2;
        rig.w.apply(&[([x, 64 + i as i32 / 5, 3], id)]);
    }
    rig.chest_at(IVec3::new(0, 64, 2));
    for (kind, x) in [(sim::mob::Kind::Cow, -2.0), (sim::mob::Kind::Sheep, 2.0)] {
        rig.mobs.spawn(kind, DVec3::new(x, 64.0, 1.5), false, false);
    }
}

/// 乱按出来的一份记录，和里面各种事各发生了几次。
fn trace(seed: u64, mode: GameMode) -> (Vec<String>, [u32; 7]) {
    // 装着 Carry On，搬运那几步才走得到
    let rules = modtest::RulesDir::new();
    let hooks = sim::hooks::build(&modlist::selected(Some(&["carryon"])).unwrap(), &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).unwrap();
    let mut rig = Rig::new(std::sync::Arc::new(hooks), mode);
    let mut k = Keys(seed);
    let mut seen = [0; 7];
    let mut out = Vec::new();
    for t in 0..TICKS {
        if t % 300 == 0 {
            stock(&mut rig);
            // 一半时间副手空着，才搬得起东西
            rig.inv.offhand = if t % 600 == 0 { Stack::named("torch", 32) } else { None };
            rig.mobs.list.clear();
            furnish(&mut rig);
        }
        // 正用着东西时少动，够时间吃完
        let busy = rig.it.hands.eating.is_some();
        if k.chance(if busy { 1 } else { 6 }) {
            // 第 9 格是空的，多选几次：空手才搬得起东西
            rig.inv.selected = k.below(13).min(8) as usize;
        }
        if k.chance(8) {
            let to = DVec3::new(k.below(50) as f64 / 10.0 - 2.5, 62.5 + k.below(35) as f64 / 10.0, 1.0 + k.below(25) as f64 / 10.0);
            let d = to - rig.p.pos;
            rig.p.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            rig.aim(to);
        }
        if k.chance(5) {
            rig.shift = !rig.shift;
        }
        if k.chance(12) {
            rig.it.attack_down = !rig.it.attack_down;
            if rig.it.attack_down {
                rig.it.press_attack();
            }
        }
        if k.chance(if rig.it.use_down { 3 } else { 9 }) {
            rig.it.use_down = !rig.it.use_down;
            if rig.it.use_down {
                rig.it.press_use();
            }
        }
        if k.chance(1) {
            rig.it.press_pick();
        }
        let (food, health) = (rig.p.vitals.food, rig.mobs.list.iter().map(|m| m.health).sum::<f32>());
        let carrying = rig.inv.carry.is_some();
        rig.lv.time += 1;
        rig.tick();

        let blocks: std::collections::BTreeMap<_, _> = rig.w.0.iter().collect();
        let mut s = format!("{t} 潜行{} 格{}", rig.shift, rig.inv.selected);
        let p = &rig.p;
        write!(s, " 玩家{:?}{:?} 血{} 饱{} 用{} 火{}", p.pos, p.delta, p.vitals.health, p.vitals.food, p.vitals.using, p.vitals.fire).unwrap();
        write!(s, " 背包{:?} 副手{:?} 甲{:?} 抱{}", rig.inv.items, rig.inv.offhand, rig.inv.armor, rig.inv.carry.is_some()).unwrap();
        write!(s, " 裂纹{:?} 吃{:?} 准星{:?} 动物{}", rig.it.hands.crack(), rig.it.hands.eating.map(|e| (e.off, e.left)), rig.it.hit(), rig.it.mob()).unwrap();
        for m in &rig.mobs.list {
            write!(s, " {:?}{:?}血{}", m.kind, m.pos, m.health).unwrap();
        }
        let events = std::mem::take(&mut rig.it.hands.events);
        let world = std::mem::take(&mut rig.lv.events);
        write!(s, " 事件{events:?} 世界{world:?} 方块{blocks:?}").unwrap();

        use crate::interact::Event as E;
        for e in &events {
            match e {
                E::Placed { .. } => seen[0] += 1,
                E::Hit { .. } => seen[1] += 1,
                E::Open(_) => seen[2] += 1,
                _ => {}
            }
        }
        seen[3] += world.iter().filter(|e| matches!(e, sim::level::Event::Broke { .. })).count() as u32;
        seen[4] += (rig.p.vitals.food > food) as u32;
        seen[5] += (rig.mobs.list.iter().map(|m| m.health).sum::<f32>() < health) as u32;
        seen[6] += (rig.inv.carry.is_some() != carrying) as u32;
        out.push(s);
    }
    (out, seen)
}

// game-authority / 交互由动作驱动 / 同一串按键结果相同
#[test]
fn 同一串按键每刻结果相同() {
    let dir = std::env::var_os("RMC_TRACE_OUT").map(std::path::PathBuf::from);
    let mut all = [0; 7];
    for (seed, mode) in [(11, GameMode::Survival), (12, GameMode::Survival), (13, GameMode::Survival), (14, GameMode::Creative)] {
        let (a, seen) = trace(seed, mode);
        let (b, _) = trace(seed, mode);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x, y, "种子 {seed}：两遍不一样");
        }
        for (n, k) in all.iter_mut().zip(seen) {
            *n += k;
        }
        if let Some(d) = &dir {
            std::fs::write(d.join(format!("{seed}.txt")), a.join("\n")).unwrap();
        }
    }
    println!("放 挖 开 碎 吃 打 搬：{all:?}");
    for (n, what) in all.into_iter().zip(["放方块", "敲方块", "打开界面", "方块碎了", "吃东西", "打动物", "搬东西"]) {
        assert!(n > 0, "前提：乱按里应有{what}，一次也没有");
    }
}
