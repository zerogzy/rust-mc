//! 系统电脑：创造模式拆掉（有编号才掉）、中键拿出来带编号。

use glam::IVec3;
use sim::level::{Event, Level, View};
use sim::place::Edits;
use std::cell::RefCell;
use std::collections::HashMap;
use world::blocks::reg;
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

fn edit<R>(map: &Map, lv: &mut Level, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(map, lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    map.0.borrow_mut().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
    r
}

fn pops(lv: &mut Level) -> Vec<sim::item::Stack> {
    lv.events.drain(..).filter_map(|e| if let Event::Pop { stack, .. } = e { Some(stack) } else { None }).collect()
}

#[test]
fn creative_break_and_pick() {
    let (map, mut lv) = (Map::default(), Level::new(1));
    let id = reg().default_of("system_computer").unwrap();
    let (a, b) = (IVec3::new(0, 10, 0), IVec3::new(2, 10, 0));
    edit(&map, &mut lv, |e| {
        e.set(a, id);
        e.set(b, id);
    });
    // 没开过机（没编号）：中键是普通的，创造拆掉什么都不掉
    assert_eq!(lv.cc_clone(b, id).unwrap().tag, 0);
    edit(&map, &mut lv, |e| e.dig_quiet(b, None, true));
    assert!(pops(&mut lv).is_empty());
    // 开过机：中键带编号，创造拆掉也掉一个带编号的
    let cid = edit(&map, &mut lv, |e| e.cc_use(a));
    let s = lv.cc_clone(a, id).unwrap();
    assert_eq!(sim::tech::cc::item_state(&s).0, Some(cid));
    lv.events.clear();
    edit(&map, &mut lv, |e| e.dig_quiet(a, None, true));
    let p = pops(&mut lv);
    assert_eq!(p.len(), 1);
    assert_eq!(sim::tech::cc::item_state(&p[0]).0, Some(cid));
}
