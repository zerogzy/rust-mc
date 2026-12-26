//! 红石、流体、掉落、熔炉、漏斗、作物跑起来对不对。

use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::{Event, Level, View, kind};
use sim::place::{Edits, Use};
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
    fn growing(&self, x: i32, z: i32) -> u128 {
        if x == 0 && z == 0 { 0xFFFF } else { 0 }
    }
}

struct Sim {
    map: Map,
    lv: Level,
}

fn v(p: [i32; 3]) -> IVec3 {
    IVec3::from(p)
}

impl Sim {
    fn new() -> Self {
        Self { map: Map::default(), lv: Level::new(11) }
    }
    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
        let mut e = Edits::new(&self.map, &mut self.lv);
        let r = f(&mut e);
        e.flush();
        let l = e.finish();
        self.write(l);
        r
    }
    fn write(&mut self, l: Vec<([i32; 3], BlockId)>) {
        self.map.0.borrow_mut().extend(l.into_iter().map(|(p, id)| (v(p), id)));
    }
    fn set(&mut self, p: [i32; 3], s: &str) {
        let id = reg().parse(s).unwrap_or_else(|| panic!("{s}"));
        self.edit(|e| e.set(v(p), id));
    }
    fn run(&mut self, n: u32) {
        for _ in 0..n {
            let l = self.lv.tick(&self.map, IVec3::new(8, 10, 8), 0);
            self.write(l);
        }
    }
    fn name(&self, p: [i32; 3]) -> String {
        reg().full_name(self.map.block(v(p)))
    }
    fn prop(&self, p: [i32; 3], k: &str) -> &'static str {
        reg().get(self.map.block(v(p)), k).unwrap_or("?")
    }
    fn block(&self, p: [i32; 3]) -> &'static str {
        reg().block(self.map.block(v(p))).name
    }
    fn click(&mut self, p: [i32; 3]) {
        let u = Use { pos: v(p), face: 2, point: v(p).as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 60.0, shift: false };
        self.edit(|e| {
            let mut h = sim::uses::Hand { held: &mut None, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            e.use_block(&u, &mut h)
        });
    }
}

#[test]
fn wire_lamp_repeater() {
    let mut s = Sim::new();
    s.set([0, 10, 0], "lever[face=floor,facing=north]");
    for x in 1..=16 {
        s.set([x, 10, 0], "redstone_wire");
    }
    s.set([17, 10, 0], "redstone_lamp");
    s.set([5, 10, 1], "redstone_lamp");
    s.click([0, 10, 0]);
    assert_eq!((s.prop([1, 10, 0], "power"), s.prop([15, 10, 0], "power"), s.prop([16, 10, 0], "power")), ("15", "1", "0"));
    // 横着的线只给线头方向和下面供电；灯在旁边时线会拐过去？不会——灯不连线
    assert_eq!(s.prop([5, 10, 1], "lit"), "false");
    assert_eq!(s.prop([17, 10, 0], "lit"), "false");
    // 中间换成中继器（输入在西边）就能传到头
    s.set([8, 10, 0], "repeater[facing=west,delay=2]");
    assert_eq!(s.prop([9, 10, 0], "power"), "0");
    s.run(5);
    assert_eq!((s.prop([9, 10, 0], "power"), s.prop([17, 10, 0], "lit")), ("15", "true"), "{}", s.name([8, 10, 0]));
    s.click([0, 10, 0]);
    s.run(12);
    assert_eq!((s.prop([1, 10, 0], "power"), s.prop([16, 10, 0], "power"), s.prop([17, 10, 0], "lit")), ("0", "0", "false"));
}

#[test]
fn torch_clock_and_button() {
    let mut s = Sim::new();
    // 火把倒相：拉杆给石头充能，石头顶上的火把灭
    s.set([0, 10, 0], "stone");
    s.set([0, 11, 0], "redstone_torch");
    s.set([1, 10, 0], "lever[face=wall,facing=east]");
    s.click([1, 10, 0]);
    s.run(3);
    assert_eq!(s.prop([0, 11, 0], "lit"), "false");
    s.click([1, 10, 0]);
    s.run(3);
    assert_eq!(s.prop([0, 11, 0], "lit"), "true");
    s.set([5, 10, 5], "stone_button[face=floor]");
    s.set([5, 10, 6], "iron_door[facing=north,half=lower]");
    s.click([5, 10, 5]);
    assert_eq!(s.prop([5, 10, 5], "powered"), "true");
    assert_eq!(s.prop([5, 10, 6], "open"), "true");
    s.run(21);
    assert_eq!((s.prop([5, 10, 5], "powered"), s.prop([5, 10, 6], "open")), ("false", "false"));
}

#[test]
fn pistons() {
    let mut s = Sim::new();
    s.set([0, 10, 0], "sticky_piston[facing=east]");
    s.set([1, 10, 0], "stone");
    s.set([2, 10, 0], "oak_planks");
    s.set([0, 10, 1], "lever[face=floor]");
    s.click([0, 10, 1]);
    assert_eq!(s.block([1, 10, 0]), "stone", "活塞走方块事件，下一刻才动");
    s.run(1);
    assert_eq!(s.block([1, 10, 0]), "moving_piston");
    s.run(3);
    assert_eq!((s.block([1, 10, 0]), s.block([2, 10, 0]), s.block([3, 10, 0])), ("piston_head", "stone", "oak_planks"));
    assert_eq!(s.prop([0, 10, 0], "extended"), "true");
    s.click([0, 10, 1]);
    s.run(4);
    assert_eq!((s.block([0, 10, 0]), s.block([1, 10, 0]), s.block([2, 10, 0]), s.block([3, 10, 0])), ("sticky_piston", "stone", "air", "oak_planks"));
    assert!(s.lv.moving.is_empty());
    // 黏液块带着旁边的一起走；推不动超过 12 个
    s.set([0, 14, 5], "piston[facing=east]");
    s.set([1, 14, 5], "slime_block");
    s.set([1, 15, 5], "glass");
    s.set([0, 15, 5], "redstone_block");
    s.run(4);
    assert_eq!((s.block([2, 14, 5]), s.block([2, 15, 5]), s.block([1, 14, 5])), ("slime_block", "glass", "piston_head"), "{}", s.name([0, 14, 5]));
    s.set([0, 10, 8], "piston[facing=east]");
    for x in 1..=13 {
        s.set([x, 10, 8], "stone");
    }
    s.set([0, 11, 8], "redstone_block");
    s.run(4);
    assert_eq!((s.prop([0, 10, 8], "extended"), s.block([1, 10, 8])), ("false", "stone"));
}

#[test]
fn water_and_lava() {
    let mut s = Sim::new();
    s.set([0, 10, 0], "water");
    s.run(60);
    assert_eq!(s.prop([1, 10, 0], "level"), "1");
    assert_eq!(s.prop([7, 10, 0], "level"), "7", "{}", s.name([7, 10, 0]));
    assert_eq!(s.block([8, 10, 0]), "air");
    // 拿走源头就退
    s.set([0, 10, 0], "air");
    s.run(120);
    assert_eq!((s.block([1, 10, 0]), s.block([5, 10, 0])), ("air", "air"));
    // 两个源头中间补成源头
    for x in 0..3 {
        for z in -1..=1 {
            if (x + z) & 1 == 0 {
                s.set([x, 9, z], "water");
            } else {
                s.set([x, 9, z], "air");
            }
        }
    }
    s.run(40);
    assert_eq!(s.prop([1, 9, 0], "level"), "0", "{}", s.name([1, 9, 0]));
    // 岩浆碰水
    s.set([20, 10, 20], "lava");
    s.set([21, 10, 20], "water");
    assert_eq!(s.block([20, 10, 20]), "obsidian");
    // 火把会被冲掉，栅栏会含水
    s.set([30, 10, 0], "torch");
    s.set([31, 10, 1], "oak_fence");
    s.set([31, 10, 0], "water");
    s.run(10);
    assert_eq!(s.block([30, 10, 0]), "water");
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Pop { stack, .. } if stack.name() == "torch")));
    // 水从台子边流下去
    s.set([40, 14, 0], "stone");
    s.set([40, 15, 0], "water");
    s.run(80);
    assert_eq!(s.block([41, 12, 0]), "water");
}

#[test]
fn sand_furnace_hopper() {
    let mut s = Sim::new();
    s.set([0, 20, 0], "sand");
    s.run(3);
    assert_eq!((s.block([0, 20, 0]), s.lv.falling.len()), ("air", 1));
    s.run(40);
    assert_eq!((s.block([0, 10, 0]), s.lv.falling.len()), ("sand", 0));
    // 箱子 → 漏斗 → 熔炉 → 漏斗 → 箱子
    s.set([3, 10, 3], "chest");
    s.set([3, 11, 3], "hopper[facing=down]");
    s.set([3, 12, 3], "furnace");
    s.set([3, 13, 3], "hopper[facing=down]");
    s.set([3, 14, 3], "chest");
    s.edit(|e| {
        e.entity(v([3, 14, 3])).items[0] = Stack::named("sand", 5);
        e.entity(v([3, 12, 3])).items[1] = Stack::named("coal", 1);
    });
    s.run(1200);
    let got = s.lv.entities[&v([3, 10, 3])].items[0];
    assert_eq!(got.map(|s| (s.name(), s.count)), Some(("glass", 5)), "{:?}", s.lv.entities);
    assert_eq!(s.prop([3, 12, 3], "lit"), "true");
    // 比较器读箱子
    s.set([4, 10, 3], "comparator[facing=west]");
    s.run(3);
    assert_eq!((s.prop([4, 10, 3], "powered"), s.lv.entities[&v([4, 10, 3])].data[0]), ("true", 1));
}

#[test]
fn growing() {
    let mut s = Sim::new();
    for x in 0..9 {
        for z in 0..9 {
            s.set([x, 9, z], "farmland[moisture=7]");
            s.set([x, 10, z], "wheat");
        }
    }
    s.set([4, 9, 4], "water");
    s.set([12, 9, 12], "grass_block");
    s.set([12, 10, 12], "oak_sapling");
    s.run(8000);
    let ages: u32 = (0..9).flat_map(|x| (0..9).map(move |z| [x, 10, z])).filter(|p| s.block(*p) == "wheat").map(|p| s.prop(p, "age").parse::<u32>().unwrap()).sum();
    assert!(ages > 60, "8000 刻总共只长了 {ages}");
    // 骨粉催树苗
    for _ in 0..60 {
        s.edit(|e| e.bone_meal(v([12, 10, 12]), 2));
    }
    assert_eq!(s.block([12, 10, 12]), "oak_branch");
    let leaves = (8..17).flat_map(|x| (8..17).flat_map(move |z| (12..24).map(move |y| [x, y, z]))).filter(|p| s.block(*p).ends_with("leaves")).count();
    assert!(leaves > 20, "{leaves}");
}

#[test]
fn tnt_blows_up() {
    let mut s = Sim::new();
    s.set([0, 10, 0], "tnt");
    s.set([1, 10, 0], "dirt");
    s.set([0, 10, 1], "redstone_block");
    assert_eq!((s.block([0, 10, 0]), s.lv.tnt.len()), ("air", 1));
    s.run(82);
    assert_eq!((s.lv.tnt.len(), s.block([1, 10, 0])), (0, "air"));
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Explode { .. })));
}

/// 所有状态都戳一遍，不能崩。
#[test]
fn every_state_survives_poking() {
    let r = reg();
    for b in &r.blocks {
        for id in (b.base..b.base + b.count).step_by((b.count as usize / 12).max(1)) {
            let mut s = Sim::new();
            s.edit(|e| e.set(IVec3::new(5, 12, 5), id));
            s.edit(|e| e.random_tick(IVec3::new(5, 12, 5), id));
            s.click([5, 12, 5]);
            s.edit(|e| e.bone_meal(IVec3::new(5, 12, 5), 2));
            s.set([5, 13, 5], "redstone_block");
            s.run(12);
            s.edit(|e| e.dig_quiet(IVec3::new(5, 12, 5), Stack::named("diamond_pickaxe", 1), false));
            let _ = kind(id);
        }
    }
}

/// 每种树都能从树苗一直长到头，砍断底下整棵倒掉，不留一片叶子，木头掉出来。
#[test]
fn trees_grow_and_topple() {
    for (sapling, big) in [
        ("oak_sapling", false),
        ("birch_sapling", false),
        ("spruce_sapling", false),
        ("spruce_sapling", true),
        ("jungle_sapling", true),
        ("acacia_sapling", false),
        ("dark_oak_sapling", true),
        ("cherry_sapling", false),
        ("azalea", false),
        ("mangrove_propagule", false),
    ] {
        let mut s = Sim::new();
        for x in -14..15 {
            for z in -14..15 {
                s.set([x, 9, z], "grass_block");
            }
        }
        for (x, z) in if big { vec![(0, 0), (1, 0), (0, 1), (1, 1)] } else { vec![(0, 0)] } {
            s.set([x, 10, z], sapling);
        }
        for _ in 0..120 {
            s.edit(|e| e.bone_meal(v([0, 10, 0]), 2));
        }
        let count = |s: &Sim, end: &str| (-14..15).flat_map(|x| (-14..15).flat_map(move |z| (10..60).map(move |y| [x, y, z]))).filter(|p| s.block(*p).ends_with(end)).count();
        let (wood, leaves) = (count(&s, "_branch"), count(&s, "_leaves"));
        println!("{sapling} {big}: {wood} {leaves}");
        assert!(wood > 8 && leaves > 30, "{sapling}：{wood} {leaves}");
        assert_eq!(s.lv.timber.len(), 0);
        for (x, z) in if big { vec![(0, 0), (1, 0), (0, 1), (1, 1)] } else { vec![(0, 0)] } {
            // 大树用创造模式砍：砍的那几格不掉东西（原版 ServerPlayerGameMode.destroyBlock）
            s.edit(|e| e.dig_quiet(v([x, 10, z]), None, big));
        }
        let own = s.lv.events.iter().filter(|e| matches!(e, Event::Pop { stack, .. } if stack.name().ends_with("_log") || stack.name() == "stick")).count();
        assert!(!big || own == 0, "{sapling}：创造模式砍掉了 {own} 份");
        if sapling != "mangrove_propagule" {
            assert_eq!((count(&s, "_branch"), count(&s, "_leaves")), (0, 0), "{sapling}");
            assert_eq!(s.lv.timber.len(), 1);
        }
        s.lv.events.clear();
        let mut ticks = 0;
        while !s.lv.timber.is_empty() {
            s.run(1);
            ticks += 1;
            assert!(ticks < 400, "{sapling} 倒不下去");
        }
        let logs: u32 = s.lv.events.iter().map(|e| if let Event::Pop { stack, .. } = e { if stack.name().ends_with("_log") { stack.count as u32 } else { 0 } } else { 0 }).sum();
        println!("  倒了 {ticks} 刻，{logs} 根原木");
        assert!(logs > 0);
    }
}

#[test]
fn grilling_pepper_and_houttuynia() {
    let mut s = Sim::new();
    for x in -3..4 {
        for z in -3..4 {
            s.set([x, 9, z], "grass_block");
        }
    }
    // 花椒树苗：骨粉催两段，长成 3~4 格树干 + 花椒叶
    s.set([0, 10, 0], "pepper_sapling");
    for _ in 0..60 {
        s.edit(|e| e.bone_meal(v([0, 10, 0]), 2));
    }
    assert_eq!(s.block([0, 10, 0]), "pepper_log");
    let leaves: Vec<[i32; 3]> = (-1..2).flat_map(|x| (-1..2).flat_map(move |z| (10..16).map(move |y| [x, y, z]))).filter(|p| s.block(*p) == "pepper_leaves").collect();
    assert!(leaves.len() >= 9, "{}", leaves.len());
    // 挂着花椒的点一下摘下来
    let p = leaves[0];
    let id = reg().with(s.map.block(v(p)), "has_pepper", "true");
    s.edit(|e| e.set(v(p), id));
    s.lv.events.clear();
    s.click(p);
    assert_eq!(s.prop(p, "has_pepper"), "false");
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Pop { stack, .. } if stack.name() == "sichuan_pepper")));
    // 鱼腥草：红的长大还是红的（没有灵魂沙）
    s.set([3, 9, 3], "farmland[moisture=7]");
    s.set([3, 10, 3], "houttuynia_crop[red_variant=true]");
    s.edit(|e| e.bone_meal(v([3, 10, 3]), 2));
    assert_eq!(s.block([3, 10, 3]), "houttuynia_crop");
    assert_eq!(s.prop([3, 10, 3], "red_variant"), "true");
}

/// 屠宰工艺：肉钩挂牛（占位两格）、拿桶放血掉血桶进下一步、拆了占位跟着没；绞肉机装刀头和碎肉摇出肉馅。
#[test]
fn butchercraft_hook_and_grinder() {
    let mut s = Sim::new();
    let use_with = |s: &mut Sim, p: [i32; 3], item: &str| -> Option<Stack> {
        let mut held = Stack::named(item, 1);
        let u = Use { pos: v(p), face: 2, point: v(p).as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 60.0, shift: false };
        s.edit(|e| {
            let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            e.use_block(&u, &mut h);
        });
        held
    };
    s.set([0, 14, 0], "stone");
    s.set([0, 13, 0], "meat_hook[facing=north,waterlogged=false]");
    assert!(use_with(&mut s, [0, 13, 0], "cow_carcass").is_none());
    assert_eq!(s.prop([0, 12, 0], "dummy"), "1");
    assert_eq!(s.prop([0, 11, 0], "dummy"), "2");
    // 点下面的占位格也算：拿桶放血
    s.lv.events.clear();
    let left = use_with(&mut s, [0, 11, 0], "bucket");
    assert!(left.is_none(), "{left:?}");
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "blood_fluid_bucket")));
    assert_eq!(s.lv.entities[&v([0, 13, 0])].data[0], 1);
    // 拆掉钩子：占位跟着没，挂着的牛也没了（不撒）
    s.lv.events.clear();
    s.set([0, 13, 0], "air");
    assert_eq!(s.block([0, 12, 0]), "air");
    assert_eq!(s.block([0, 11, 0]), "air");
    assert!(!s.lv.events.iter().any(|e| matches!(e, Event::Pop { stack, .. } if stack.name() == "cow_carcass")));

    s.set([3, 10, 0], "grinder[facing=north,waterlogged=false]");
    assert!(use_with(&mut s, [3, 10, 0], "grinder_tip").is_none());
    let mut scraps = Stack::named("beef_scraps", 4);
    let u = Use { pos: v([3, 10, 0]), face: 2, point: v([3, 10, 0]).as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 60.0, shift: false };
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut scraps, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h);
    });
    assert!(scraps.is_none());
    s.lv.events.clear();
    for _ in 0..5 {
        s.click([3, 10, 0]);
    }
    let out: Vec<&str> = s.lv.events.iter().filter_map(|e| if let Event::Throw { stack, .. } = e { Some(stack.name()) } else { None }).collect();
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(s.lv.entities[&v([3, 10, 0])].items[0].map(|x| x.count), Some(3));
}
