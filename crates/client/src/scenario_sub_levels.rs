//! 场景测试：能力 mod-sub-levels（openspec 变更 physics-structures-mod）的场景。
//! 拿一个假的来源，看引擎把方块出成网格、跟着版本重出、没了就删。

use crate::scenario_chunk_sync::POOLS;
use crate::sub_levels::SubLevels;
use glam::{DQuat, DVec3, IVec3, UVec3};
use modapi::client::sub_level::*;
use modapi::{Env, ModDef, Registrar};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use world::stream::Streamer;

thread_local! {
    static NOW: RefCell<Vec<SubLevel>> = const { RefCell::new(Vec::new()) };
    static FETCHED: RefCell<usize> = const { RefCell::new(0) };
}

struct Fake;

impl SubLevelSource for Fake {
    fn update(&mut self, level: &SubLevelFrame) {
        assert!(level.loaded);
    }
    fn sub_levels(&self, _: Instant) -> Vec<SubLevel> {
        NOW.with(|n| n.borrow().clone())
    }
    fn fetch(&mut self, want: Vec<(SubLevelId, (u32, u32))>, out: Sender<SubLevelBlocks>) {
        for (id, versions) in want {
            FETCHED.with(|n| *n.borrow_mut() += 1);
            let sec = Section::from_fn(|i| if i < 1 + versions.0 as usize { world::STONE } else { world::AIR });
            let dry = DryCells { lo: IVec3::ZERO, dim: UVec3::ONE, base: 0.0, scale: 1.0, codes: Arc::new(vec![255]) };
            out.send(SubLevelBlocks { id, versions, sections: vec![(IVec3::ZERO, sec)], dry: Some(dry) }).unwrap();
        }
    }
    fn light(&self) -> fn(&[(IVec3, Section)]) -> LightPages {
        |s| s.iter().map(|(p, _)| (*p, vec![7; gfx::PAGE_WORDS as usize])).collect()
    }
}

static ONE: ModDef = ModDef { id: "one", deps: &[], init: |r: &mut Registrar| r.register_sub_levels(|| Box::new(Fake)) };
static TWO: ModDef = ModDef { id: "two", deps: &[], init: |r: &mut Registrar| r.register_sub_levels(|| Box::new(Fake)) };

fn body(versions: (u32, u32)) -> SubLevel {
    let id = SubLevelId { index: 0, generation: 3 };
    SubLevel { id, origin: DVec3::new(10.0, 70.0, 0.0), rot: DQuat::IDENTITY, lo: IVec3::ZERO, hi: IVec3::splat(1), versions, water_level: f32::NEG_INFINITY }
}

struct Rig {
    hooks: sim::hooks::Hooks,
    st: Streamer,
    s: SubLevels,
}

impl Rig {
    fn new(mods: &[&'static ModDef]) -> Rig {
        let st = Streamer::new(Arc::new(world::terrain_gen::Terrain::flat()), 2, POOLS.clone());
        Rig { hooks: modapi::build(mods, &Env::default()).unwrap(), st, s: SubLevels::default() }
    }

    fn update(&mut self) {
        self.s.update(&self.hooks, &mut self.st, (0, 0), DVec3::ZERO, true, &POOLS);
    }

    /// 走到没有在途的网格，返回交给渲染的：网格的面数和光照、删掉的区段。
    fn settle(&mut self) -> (Vec<(usize, u32, Option<Vec<u32>>)>, Vec<[i32; 4]>) {
        let start = Instant::now();
        self.update();
        while !self.s.idle() {
            assert!(start.elapsed() < Duration::from_secs(10), "网格一直没出好");
            std::thread::sleep(Duration::from_millis(2));
            self.update();
        }
        (self.s.meshes.drain(..).map(|m| (m.faces.len(), m.body, m.light)).collect(), std::mem::take(&mut self.s.removals))
    }

    fn frame(&mut self) -> (Vec<gfx::BodyDraw>, Vec<(u32, Option<Arc<Vec<u8>>>)>) {
        let mut glass = (Arc::new(Vec::new()), Vec::new(), 1);
        let (bodies, dry, _) = self.s.frame(DVec3::ZERO, &mut glass);
        (bodies, dry)
    }
}

// mod-sub-levels / 会动的方块由模组登记 / 出网格、改方块、拆掉
#[test]
fn 出网格改方块拆掉() {
    let mut r = Rig::new(&[&ONE]);
    NOW.with(|n| *n.borrow_mut() = vec![body((0, 0))]);
    let page = Some(vec![7; gfx::PAGE_WORDS as usize]);
    assert_eq!(r.settle(), (vec![(6, 1, page.clone())], vec![]), "一块石头六个面，带着模组算的光照");
    let (bodies, dry) = r.frame();
    assert_eq!((bodies.len(), bodies[0].pos, bodies[0].dry.is_some()), (1, [10.0, 70.0, 0.0], true));
    assert_eq!(dry.iter().map(|d| (d.0, d.1.is_some())).collect::<Vec<_>>(), [(0, true)]);
    assert!(r.s.settled());

    // 版本没变不重取
    assert_eq!((r.settle(), FETCHED.with(|n| *n.borrow())), ((vec![], vec![]), 1));
    NOW.with(|n| n.borrow_mut()[0].versions = (1, 0));
    let (meshes, gone) = r.settle();
    assert_eq!((meshes.len(), gone.len(), FETCHED.with(|n| *n.borrow())), (1, 0, 2), "改了方块重出一次");

    NOW.with(|n| n.borrow_mut().clear());
    assert_eq!(r.settle(), (vec![], vec![[-1, 0, 0, 0]]), "没了就删掉它的区段");
    let (bodies, dry) = r.frame();
    assert!(bodies.is_empty() && dry.iter().any(|d| d.0 == 0 && d.1.is_none()), "干格子表也删掉");
}

// mod-sub-levels / 会动的方块由模组登记 / 没有模组登记
#[test]
fn 没有模组登记() {
    let mut r = Rig::new(&[]);
    r.st.store.changed.insert([0, 4, 0]);
    assert_eq!(r.settle(), (vec![], vec![]));
    assert!(r.st.store.changed.is_empty(), "改过的区段照样取走，不越积越多");
    assert!(r.frame().0.is_empty() && r.s.settled());
}

// mod-sub-levels / 会动的方块由模组登记 / 两个来源
#[test]
fn 两个来源() {
    let e = modapi::build(&[&ONE, &TWO], &Env::default()).err().expect("第二个来源应该启动失败");
    assert!(e.contains("two"), "{e}");
}
