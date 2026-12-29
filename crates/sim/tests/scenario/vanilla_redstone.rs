//! 场景测试：红石的原版行为、站不住的方块晚一刻掉（openspec 变更 vanilla-redstone，`specs/vanilla-redstone/spec.md`）。
//! 更新次序的两个场景是 `sim::updates` 里的单元测试。

use glam::{DVec3, IVec3};
use sim::level::{Event, Level, View};
use sim::place::{Edits, Use};
use std::sync::RwLock;
use std::collections::HashMap;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

/// y < 10 全是石头，上面是空气。
#[derive(Default)]
struct Map(RwLock<HashMap<IVec3, BlockId>>);

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.read().unwrap().get(&p).copied().unwrap_or(if p.y < 10 { STONE } else { AIR })
    }
}

struct Sim {
    map: Map,
    lv: Level,
}

impl Sim {
    fn new() -> Self {
        Self { map: Map::default(), lv: Level::new(11) }
    }
    fn edit(&mut self, f: impl FnOnce(&mut Edits)) {
        let mut e = Edits::new(&self.map, &mut self.lv);
        f(&mut e);
        e.flush();
        let l = e.finish();
        self.write(l);
    }
    fn write(&mut self, l: Vec<([i32; 3], BlockId)>) {
        self.map.0.write().unwrap().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
    }
    fn set(&mut self, p: [i32; 3], s: &str) {
        let id = reg().parse(s).unwrap_or_else(|| panic!("{s}"));
        self.edit(|e| e.set(p.into(), id));
    }
    fn run(&mut self, n: u32) {
        for _ in 0..n {
            let l = self.lv.tick(&self.map, IVec3::new(8, 10, 8), 0);
            self.write(l);
        }
    }
    fn pull_lever(&mut self, p: [i32; 3]) {
        let pos = IVec3::from(p);
        let u = Use { pos, face: 2, point: pos.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 60.0, shift: false };
        self.edit(|e| {
            let mut h = sim::uses::Hand { held: &mut None, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            e.use_block(&u, &mut h);
        });
    }
    fn block(&self, p: [i32; 3]) -> &'static str {
        reg().block(self.map.block(p.into())).name
    }
    fn prop(&self, p: [i32; 3], k: &str) -> &'static str {
        reg().get(self.map.block(p.into()), k).unwrap_or("?")
    }
}

// 邻居更新照原版的次序 / 线的强度
#[test]
fn wire_fades_and_climbs() {
    let mut s = Sim::new();
    let line = [[1, 10, 0], [2, 10, 0], [3, 10, 0], [4, 11, 0], [5, 10, 0]];
    s.set([4, 10, 0], "stone");
    for p in line {
        s.set(p, "redstone_wire");
    }
    s.set([0, 10, 0], "redstone_block");
    let power = |s: &Sim| line.map(|p| s.prop(p, "power"));
    assert_eq!(power(&s), ["15", "14", "13", "12", "11"]);
    s.set([3, 11, 0], "stone");
    assert_eq!(power(&s), ["15", "14", "13", "0", "0"], "头上压着实心方块，上不了那一阶");
    s.set([3, 11, 0], "air");
    assert_eq!(power(&s), ["15", "14", "13", "12", "11"]);
    s.set([0, 10, 0], "air");
    assert_eq!(power(&s), ["0"; 5]);
}

// 半连接 / 活塞被上面一格激活
#[test]
fn piston_powered_through_the_block_above() {
    let mut s = Sim::new();
    s.set([0, 12, 0], "piston[facing=east]");
    s.set([0, 14, 0], "redstone_block");
    s.run(4);
    assert_eq!(s.prop([0, 12, 0], "extended"), "false", "没收到更新，不知道有电了");
    s.set([-1, 12, 0], "stone");
    s.run(4);
    assert_eq!((s.prop([0, 12, 0], "extended"), s.block([1, 12, 0])), ("true", "piston_head"));
}

// 半连接 / 发射器有、合成器没有
#[test]
fn dispenser_but_not_crafter() {
    let mut s = Sim::new();
    for (x, b) in [(0, "dispenser"), (5, "crafter")] {
        s.set([x, 12, 0], b);
        s.set([x, 14, 0], "redstone_block");
        s.set([x - 1, 12, 0], "stone");
    }
    assert_eq!((s.prop([0, 12, 0], "triggered"), s.prop([5, 12, 0], "triggered")), ("true", "false"));
}

// 活塞走方块事件 / 下一刻才动
#[test]
fn piston_moves_next_tick() {
    let mut s = Sim::new();
    s.set([0, 10, 0], "piston[facing=east]");
    s.set([0, 10, 1], "lever[face=floor]");
    s.pull_lever([0, 10, 1]);
    assert_eq!((s.prop([0, 10, 1], "powered"), s.prop([0, 10, 0], "extended"), s.block([1, 10, 0])), ("true", "false", "air"));
    s.run(1);
    assert_eq!((s.prop([0, 10, 0], "extended"), s.block([1, 10, 0])), ("true", "moving_piston"));
}

// 活塞走方块事件 / 短脉冲丢下方块
#[test]
fn short_pulse_drops_the_block() {
    let mut s = Sim::new();
    let row = |s: &Sim| [0, 1, 2].map(|x| s.block([x, 10, 0]));
    s.set([0, 10, 0], "sticky_piston[facing=east]");
    s.set([1, 10, 0], "stone");
    s.set([0, 11, 0], "redstone_block");
    s.run(1);
    s.set([0, 11, 0], "air");
    s.run(5);
    assert_eq!(row(&s), ["sticky_piston", "air", "stone"]);
    assert_eq!(s.prop([0, 10, 0], "extended"), "false");
    s.set([0, 11, 0], "redstone_block");
    s.run(5);
    s.set([0, 11, 0], "air");
    s.run(5);
    assert_eq!(row(&s), ["sticky_piston", "stone", "air"], "伸到位再断电，照常拉回来");
}

// 红石火把烧断 / 快速闪烁的火把烧断
#[test]
fn flickering_torch_burns_out() {
    let mut s = Sim::new();
    let torch = [0, 11, 0];
    s.set([0, 10, 0], "stone");
    s.set(torch, "redstone_torch");
    for i in 0..8 {
        assert_eq!(s.prop(torch, "lit"), "true", "第 {i} 次");
        s.set([0, 10, 0], "redstone_block");
        s.run(2);
        assert_eq!(s.prop(torch, "lit"), "false", "第 {i} 次");
        s.set([0, 10, 0], "stone");
        s.run(2);
    }
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Sound { name, .. } if name == "block.redstone_torch.burnout")));
    s.run(100);
    assert_eq!(s.prop(torch, "lit"), "false", "烧断了");
    s.run(60);
    assert_eq!(s.prop(torch, "lit"), "true", "160 刻以后又亮");
}

// 站不住的方块晚一刻掉 / 甘蔗从下往上一刻掉一节
#[test]
fn sugar_cane_falls_one_by_one() {
    let mut s = Sim::new();
    s.set([0, 9, 0], "grass_block");
    s.set([1, 9, 0], "water");
    for y in 10..13 {
        s.set([0, y, 0], "sugar_cane");
    }
    let rest = |s: &Sim| [11, 12].map(|y| s.block([0, y, 0]));
    s.set([0, 10, 0], "air");
    assert_eq!(rest(&s), ["sugar_cane", "sugar_cane"]);
    s.run(1);
    assert_eq!(rest(&s), ["air", "sugar_cane"]);
    s.run(1);
    assert_eq!(rest(&s), ["air", "air"]);
}

// 站不住的方块晚一刻掉 / 钟乳石整串落下
#[test]
fn stalactite_falls_whole() {
    let mut s = Sim::new();
    s.set([0, 23, 0], "stone");
    let ys = [22, 21, 20];
    for y in ys {
        s.set([0, y, 0], "pointed_dripstone[vertical_direction=down]");
    }
    let left = |s: &Sim| ys.iter().filter(|&&y| s.block([0, y, 0]) == "pointed_dripstone").count();
    s.set([0, 23, 0], "air");
    s.run(1);
    assert_eq!((left(&s), s.lv.falling.len()), (3, 0));
    s.run(1);
    assert_eq!((left(&s), s.lv.falling.len()), (0, 3));
}

// 站不住的方块晚一刻掉 / 耕地被压住
#[test]
fn covered_farmland_turns_to_dirt() {
    let mut s = Sim::new();
    s.set([0, 9, 0], "farmland");
    s.set([0, 10, 0], "stone");
    assert_eq!(s.block([0, 9, 0]), "farmland");
    s.run(1);
    assert_eq!(s.block([0, 9, 0]), "dirt");
}

// 站不住的方块晚一刻掉 / 脚手架
#[test]
fn unsupported_scaffolding_collapses() {
    let mut s = Sim::new();
    let all = [[0, 11, 0], [1, 11, 0], [2, 11, 0]];
    for p in [[0, 10, 0]].into_iter().chain(all) {
        s.set(p, "scaffolding");
        s.run(2);
    }
    assert_eq!(all.map(|p| s.prop(p, "distance")), ["0", "1", "2"]);
    s.set([0, 10, 0], "air");
    assert_eq!(all.map(|p| s.block(p)), ["scaffolding"; 3]);
    s.run(20);
    assert_eq!(all.map(|p| s.block(p)), ["air"; 3]);
}
