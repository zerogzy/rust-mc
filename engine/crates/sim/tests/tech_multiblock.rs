//! 沉浸工程 / 沉浸原油多方块：每个模板照原样搭起来，工程师锤能成形，拆一格整台还原。

use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::{Event, Level, View};
use sim::place::{Edits, Use};
use sim::tech::multiblock::templates;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use world::blocks::reg;
use world::turn::{mirror_state, rotate_state};
use world::{AIR, BlockId, STONE};

#[derive(Default)]
struct Map(RefCell<HashMap<IVec3, BlockId>>);

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.borrow().get(&p).copied().unwrap_or(if p.y < 10 { STONE } else { AIR })
    }
    fn growing(&self, _: i32, _: i32) -> u128 {
        0
    }
}

struct Sim {
    map: Map,
    lv: Level,
}

impl Sim {
    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
        let mut e = Edits::new(&self.map, &mut self.lv);
        let r = f(&mut e);
        e.flush();
        let l = e.finish();
        self.map.0.borrow_mut().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        r
    }
    fn hammer(&mut self, p: IVec3, face: usize) -> bool {
        let u = Use { pos: p, face, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        let mut held = Stack::named("hammer", 1);
        self.edit(|e| {
            let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            e.use_item_on(&u, &mut h) == sim::uses::Did::Done
        })
    }
}

fn place(p: IVec3, mirror: bool, q: i32) -> IVec3 {
    let p = if mirror { IVec3::new(-p.x, p.y, p.z) } else { p };
    match q {
        1 => IVec3::new(-p.z, p.y, p.x),
        2 => IVec3::new(-p.x, p.y, -p.z),
        3 => IVec3::new(p.z, p.y, -p.x),
        _ => p,
    }
}

/// 照模板搭一台（转 q 下、可镜像），锤触发方块；返回各格世界坐标。
fn build(s: &mut Sim, i: usize, mirror: bool, q: i32) -> Vec<(IVec3, BlockId)> {
    let t = &templates()[i];
    let origin = IVec3::new(0, 20, 0);
    let mut out = Vec::new();
    for &(p, st) in &t.blocks {
        let at = origin + place(p, mirror, q);
        let st = rotate_state(if mirror { mirror_state(st, 0) } else { st }, q);
        s.map.0.borrow_mut().insert(at, st);
        out.push((at, st));
    }
    // 朝向 = 点的那面的反面；北 → 转 q 下
    let facing = [5usize, 0, 4, 1][q as usize];
    let side = facing ^ 1;
    let trig = origin + place(t.trigger, mirror, q);
    assert!(s.hammer(trig, side), "{} 没成形（mirror={mirror} q={q}）", reg().block(t.block).name);
    out
}

#[test]
fn every_multiblock_forms_and_breaks() {
    for (i, t) in templates().iter().enumerate() {
        let name = reg().block(t.block).name;
        let mirrors: &[bool] = if t.mirror { &[false, true] } else { &[false] };
        for &m in mirrors {
            for q in 0..4 {
                let mut s = Sim { map: Map::default(), lv: Level::new(1) };
                let cells = build(&mut s, i, m, q);
                let mut parts = HashSet::new();
                let mut masters = 0;
                for &(p, _) in &cells {
                    let id = s.map.block(p);
                    assert!(reg().same_block(id, t.block), "{name}：{p} 没变成机器（{}）", reg().full_name(id));
                    if reg().get(id, "multiblockslave") == Some("false") {
                        masters += 1;
                    }
                    if let Some(part) = reg().get(id, "part") {
                        assert!(parts.insert(part), "{name}：零件 {part} 重复");
                    }
                }
                assert_eq!(masters, 1, "{name}：主方块不止一个");
                // 拆一格（第一格），别的还原
                let (hit, orig) = cells[cells.len() / 2];
                s.lv.events.clear();
                s.edit(|e| e.dig(hit, Stack::named("diamond_pickaxe", 1), false));
                assert_eq!(s.map.block(hit), AIR);
                for &(p, st) in &cells {
                    // 还原的管道会接上旁边的液体口（连接样子是方块属性），只比方块
                    if p != hit && reg().block(st).name == "fluid_pipe" {
                        assert!(reg().same_block(s.map.block(p), st), "{name}：{p} 没还原");
                    } else if p != hit {
                        assert_eq!(reg().full_name(s.map.block(p)), reg().full_name(st), "{name}：{p} 没还原");
                    }
                }
                let dropped: Vec<&str> = s.lv.events.iter().filter_map(|e| if let Event::Pop { stack, .. } = e { Some(stack.name()) } else { None }).collect();
                let want = reg().item_id(orig).map(|it| Stack::new(it, 1).name());
                // 无线电塔：原版这一版没有掉落表、也不在镐子标签里，打掉什么都不掉
                if let Some(w) = want.filter(|_| name != "radio_tower") {
                    assert!(dropped.contains(&w), "{name}：打掉 {} 掉了 {dropped:?}", reg().full_name(orig));
                }
            }
        }
    }
}

/// 储罐（MBMemorizeStructure）：铁板换成铝板也能成形，拆了还是铝板。
#[test]
fn tank_remembers_sheetmetal() {
    let i = templates().iter().position(|t| reg().block(t.block).name == "tank").unwrap();
    let t = &templates()[i];
    let alu = reg().default_of("sheetmetal_aluminum").unwrap();
    let iron = reg().default_of("sheetmetal_iron").unwrap();
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let origin = IVec3::new(0, 20, 0);
    let mut swapped = Vec::new();
    for &(p, st) in &t.blocks {
        let st = if st == iron && p.y == 2 { swapped.push(origin + p); alu } else { st };
        s.map.0.borrow_mut().insert(origin + p, st);
    }
    assert!(!swapped.is_empty());
    assert!(s.hammer(origin + t.trigger, 4));
    assert!(reg().same_block(s.map.block(swapped[0]), t.block));
    let hit = origin + t.master;
    s.edit(|e| e.dig(hit, Stack::named("diamond_pickaxe", 1), false));
    for p in swapped {
        if p != hit {
            assert_eq!(s.map.block(p), alu, "{p}");
        }
    }
}
