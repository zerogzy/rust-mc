//! 场景测试：穿墙接线器的外观递给网格、画背包看客户端的那一份（openspec 变更 global-state，
//! `specs/global-state/spec.md`）。世界和玩家的几条在 `crates/game/tests/scenario/global_state.rs`。

use crate::scenario_block_prediction::Stored;
use crate::scenario_chunk_sync::{POOLS, STILL, WAIT, nap};
use ::game::access::edit;
use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::Level;
use sim::place::{Edits, Use};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::blocks::reg;
use world::mesher::Event;
use world::stream::Streamer;
use world::terrain_gen::Terrain;
use world::{AIR, BlockId};

/// 中间那格；两头在东西两边。
const MID: IVec3 = IVec3::new(6, 70, 5);
/// 它们所在的区段。
const SECTION: [i32; 3] = [0, 4, 0];

/// 一块网格：面、各桶几个。
type Mesh = (Vec<u64>, Vec<u32>);

struct Place {
    s: Streamer,
    lv: Level,
}

impl Place {
    fn new() -> Self {
        Place { s: Streamer::new(Arc::new(Terrain::flat()), 2, POOLS.clone()), lv: Level::new(1) }
    }

    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
        edit(&mut Stored(&mut self.s.store), &mut self.lv, f)
    }

    fn get(&self, p: IVec3) -> BlockId {
        self.s.store.block(p.x, p.y, p.z).expect("前提：这一列加载好了")
    }

    /// 照 `App::deliver_chunks`：外观先交，再转到网格和光照都做完。返回这个区段先后出过的网格，没有面的也算。
    fn draw(&mut self) -> Vec<Mesh> {
        for (p, id) in self.lv.cover_changes.drain() {
            self.s.cover(p.to_array(), id);
        }
        let (start, mut last, mut seen) = (Instant::now(), Instant::now(), Vec::new());
        loop {
            self.s.update((0, 0), STILL);
            for e in self.s.mesh.events.drain(..).chain(self.s.mesh.urgent.drain(..)) {
                last = Instant::now();
                match e {
                    Event::Mesh(m) if m.pos == SECTION => seen.push((m.faces, m.counts.to_vec())),
                    Event::Remove(p) if p == SECTION => seen.push(Default::default()),
                    _ => {}
                }
            }
            if self.s.settled() && self.s.lights.settled(&self.s.store) && last.elapsed() > Duration::from_millis(300) {
                return seen;
            }
            assert!(start.elapsed() < WAIT, "等网格做完，超时");
            nap();
        }
    }

    /// 一堵墙（一块石砖），两面各贴一个对着的接线器。
    fn wall(&mut self) {
        self.draw();
        let connector = |f| reg().with(reg().default_of("connector_lv").unwrap(), "facing", f);
        self.edit(|e| {
            e.set(MID, bricks());
            e.set(MID - IVec3::X, connector("east"));
            e.set(MID + IVec3::X, connector("west"));
        });
    }

    /// 锤子敲西边那个接线器。
    fn hammer(&mut self) {
        let at = MID - IVec3::X;
        let u = Use { pos: at, face: 0, point: at.as_dvec3() + DVec3::new(1.0, 0.5, 0.5), inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        let mut held = Stack::named("hammer", 1);
        let eye = at.as_dvec3() + DVec3::new(0.5, 1.0, 3.0);
        self.edit(|e| {
            let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            let _ = e.use_block(&u, &mut h) == sim::uses::Did::Done || e.use_item_on(&u, &mut h) == sim::uses::Did::Done;
        });
        assert_eq!(reg().block(self.get(MID)).name, "feedthrough", "前提：装成了");
    }

    /// 三格现在各是什么。
    fn three(&self) -> [BlockId; 3] {
        [-1, 0, 1].map(|x| self.get(MID + IVec3::X * x))
    }
}

fn bricks() -> BlockId {
    reg().default_of("stone_bricks").unwrap()
}

/// 三格真的是这几种方块时的网格，不经过外观。测试进程没有官方资源，只有实心的整格方块有面；一个面也没有时不出网格，
/// 和 `draw` 里撤掉的区段一样记成空的。
fn plain(three: [BlockId; 3]) -> Mesh {
    let mut p = Place::new();
    p.draw();
    let list: Vec<_> = [-1, 0, 1].iter().zip(three).map(|(&x, id)| ((MID + IVec3::X * x).to_array(), id)).collect();
    assert!(p.s.store.set_blocks(&list), "前提：放上了");
    let mesh = p.draw().pop();
    let faces = three.iter().any(|&id| reg().state(id).flag(world::blocks::flag::SOLID_RENDER));
    assert_eq!(mesh.is_some(), faces, "前提：有实心方块才出网格");
    mesh.unwrap_or_default()
}

// global-state / 接线器的外观递给网格 / 装上和拆掉
#[test]
fn 装上和拆掉() {
    let mut p = Place::new();
    p.wall();
    assert!(!p.draw().is_empty(), "前提：放了墙应出网格");
    p.hammer();
    let three = p.three();
    let want = plain([three[0], bricks(), three[2]]);
    let own = plain(three);
    assert_ne!(own, want, "前提：接线器自己的方块画出来不一样");

    let seen = p.draw();
    assert_eq!(seen.last(), Some(&want), "装上以后中间画成石砖");
    assert!(!seen.contains(&own), "中间出过接线器自己的方块");

    // 拆掉一头：中间变回石砖，另一头变回接线器
    p.edit(|e| e.set(MID - IVec3::X, AIR));
    assert_eq!(p.get(MID), bricks(), "前提：拆开了");
    let want = plain(p.three());
    assert_eq!(p.draw().last(), Some(&want), "拆掉以后");

    // 中间再换成别的，不会还画着石砖（外观没撤掉的话会）
    let other = reg().default_of("cobblestone").unwrap();
    p.edit(|e| e.set(MID, other));
    let want = plain(p.three());
    assert_eq!(p.draw().last(), Some(&want));
}

// global-state / 接线器的外观递给网格 / 读档
#[test]
fn 读档() {
    let mut old = Place::new();
    old.wall();
    old.hammer();
    let three = old.three();
    let (edits, entity) = (old.s.edits().clone(), old.lv.entities.get(&MID).expect("前提：有方块实体").clone());

    let mut p = Place::new();
    p.s.load_edits(edits);
    p.lv.entities.insert(MID, entity);
    p.lv.adopt(MID, three[1]);
    let seen = p.draw();
    let want = plain([three[0], bricks(), three[2]]);
    assert!(!seen.is_empty(), "应出网格");
    assert!(seen.iter().all(|m| *m == want), "第一次出就画成石砖，一共出了 {} 次", seen.len());
}

// global-state / 接线器的外观递给网格 / 换世界
#[test]
fn 换世界() {
    let mut old = Place::new();
    old.wall();
    old.hammer();
    old.draw();

    // 旧世界还在的时候打开新世界
    let other = [reg().default_of("cobblestone").unwrap(); 3];
    let mut p = Place::new();
    p.draw();
    let list: Vec<_> = [-1, 0, 1].iter().map(|&x| ((MID + IVec3::X * x).to_array(), other[0])).collect();
    assert!(p.s.store.set_blocks(&list));
    let got = p.draw().pop().expect("应出网格");
    drop(old);
    assert_eq!(got, plain(other));
    assert_ne!(got, plain([bricks(); 3]), "前提：和石砖画出来不一样");
}

// global-state / 画物品看客户端的那一份 / 样子跟着变
#[test]
fn 样子跟着变() {
    let mut lv = Level::new(1);
    let named = |n: &str| Stack::named(n, 1).unwrap_or_else(|| panic!("应有物品 {n}"));
    let mut s = named("backpack");
    let i = lv.pack_of(&mut s).expect("前提：是背包");
    lv.refresh_look(i);
    crate::gui::show_looks(&lv.pack_looks);
    let mut card = named("tank_upgrade");
    lv.upgrade_of(&mut card).expect("前提：是升级卡");
    lv.backpacks[i].upgrades[0] = Some(card);
    lv.refresh_look(i);
    assert!(lv.pack_look(s.tag).tanks[0].is_some(), "前提：世界里装上了");
    assert_eq!(crate::gui::pack_look(s.tag).tanks, [None; 2], "客户端还没更新");
    crate::gui::show_looks(&lv.pack_looks);
    assert_eq!(crate::gui::pack_look(s.tag), lv.pack_look(s.tag));
}
