//! 沉浸工程的多方块机器：搭好、成形、放料、走几刻，看产物。

use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::{Level, View};
use sim::place::{Edits, Use};
use sim::tech::multiblock::templates;
use std::cell::RefCell;
use std::collections::HashMap;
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
    fn tick(&mut self, n: usize) {
        for _ in 0..n {
            let ch = self.lv.tick(&self.map, IVec3::new(0, 20, 0), 2);
            self.map.0.borrow_mut().extend(ch.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        }
    }
    fn hammer(&mut self, p: IVec3, face: usize) -> bool {
        self.hammer_with(p, face, false)
    }
    fn shift_hammer(&mut self, p: IVec3, face: usize) -> bool {
        self.hammer_with(p, face, true)
    }
    fn hammer_with(&mut self, p: IVec3, face: usize, shift: bool) -> bool {
        let u = Use { pos: p, face, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift };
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
    build_at(s, i, mirror, q, IVec3::new(0, 20, 0))
}

fn build_at(s: &mut Sim, i: usize, mirror: bool, q: i32, origin: IVec3) -> Vec<(IVec3, BlockId)> {
    let t = &templates()[i];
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

fn find_master(s: &Sim, cells: &[(IVec3, BlockId)]) -> IVec3 {
    cells.iter().map(|c| c.0).find(|&p| reg().get(s.map.block(p), "multiblockslave") == Some("false")).expect("没有主方块")
}

fn index(name: &str) -> usize {
    templates().iter().position(|t| reg().block(t.block).name == name).unwrap()
}

/// 焦炉：两块煤 → 焦煤、杂酚油；烧的时候整台亮。
#[test]
fn coke_oven_makes_coke() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("coke_oven"), false, 0);
    let m = find_master(&s, &cells);
    // 右键开界面
    let u = Use { pos: cells[0].0, face: 2, point: cells[0].0.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let mut none = None;
    let did = s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut none, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h)
    });
    assert_eq!(did, sim::uses::Did::Open(sim::uses::Menu::Device(m)));
    s.lv.entities.get_mut(&m).unwrap().items[0] = Stack::named("coal", 2);
    s.tick(2);
    assert!(reg().is(s.map.block(m), "active", "true"), "没点着");
    let t = s.lv.entities[&m].tech.as_ref().unwrap().v;
    assert!(t[0] > 0 && t[1] > 0, "{t:?}");
    s.tick(t[0] as usize * 2 + 4);
    let be = &s.lv.entities[&m];
    assert_eq!(be.items[1].map(|x| (x.name(), x.count)), Some(("coal_coke", 2)));
    let tank = be.tech.as_ref().unwrap().tanks[0];
    assert_eq!(sim::tech::fluid::fluid_name(tank.fluid), "immersiveengineering:creosote");
    assert!(tank.amount > 0);
    assert!(!reg().is(s.map.block(m), "active", "true"), "烧完还亮着");
    // 空桶装杂酚油
    s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().tanks[0].amount = 1500;
    s.lv.entities.get_mut(&m).unwrap().items[2] = Stack::named("bucket", 1);
    s.tick(1);
    assert_eq!(s.lv.entities[&m].items[3].map(|x| x.name()), Some("creosote_bucket"));
}

fn stack_of(s: &Sim, m: IVec3, i: usize) -> Option<(&'static str, u8)> {
    s.lv.entities[&m].items[i].map(|x| (x.name(), x.count))
}

/// 高炉：铁锭 + 焦煤 → 钢锭和炉渣（1200 刻一块）。
#[test]
fn blast_furnace_makes_steel() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("ie_blast_furnace"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|e| {
        e.entity(m).items = vec![Stack::named("iron_ingot", 2), Stack::named("coal_coke", 2), None, None];
    });
    s.tick(5);
    assert!(reg().is(s.map.block(m), "active", "true"), "没点着");
    assert_eq!(stack_of(&s, m, 1), Some(("coal_coke", 1)));
    s.tick(1200);
    assert_eq!(stack_of(&s, m, 2).map(|x| x.0), Some("ie_ingot_steel"));
    assert_eq!(stack_of(&s, m, 3).map(|x| x.0), Some("slag"));
    assert_eq!(stack_of(&s, m, 0), Some(("iron_ingot", 1)));
}

/// 改良高炉：两边的预热器有电就快三倍、吃电。
#[test]
fn advanced_blast_furnace_with_preheaters() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("advanced_blast_furnace"), false, 0);
    let m = find_master(&s, &cells);
    let heaters = s.edit(|e| {
        let id = e.get(m);
        let mut v = Vec::new();
        for h in [IVec3::new(-1, 0, 1), IVec3::new(3, 0, 1)] {
            let q = e.mb_abs(m, id, h).unwrap();
            let st = reg().with(reg().default_of("blastfurnace_preheater").unwrap(), "facing", "north");
            e.set(q, st);
            e.ie_placed(q, st);
            e.tech(q).energy = 8000;
            v.push(q);
        }
        e.entity(m).items = vec![Stack::named("iron_ingot", 1), Stack::named("coal_coke", 1), None, None];
        v
    });
    assert!(reg().is(s.map.block(heaters[0] + IVec3::Y * 2), "multiblockslave", "true"));
    // 预热器 8000 FE、每刻 32：250 刻里三倍速
    s.tick(200);
    let v = s.lv.entities[&m].tech.as_ref().unwrap().v;
    assert!(v[0] <= 1200 - 3 * 195, "没加速：{v:?}");
    let e0 = s.lv.entities[&heaters[0]].tech.as_ref().unwrap().energy;
    assert!(e0 <= 8000 - 32 * 195, "预热器没吃电：{e0}");
    s.lv.entities.get_mut(&m).unwrap().items[1] = Stack::named("coal_coke", 1);
    s.tick(700);
    assert_eq!(stack_of(&s, m, 2).map(|x| x.0), Some("ie_ingot_steel"));
    // 烧完：预热器停
    s.tick(5);
    assert_eq!(s.lv.entities[&heaters[0]].tech.as_ref().unwrap().v[0], 0);
}

/// 合金窑：铜 + 镍 → 两块康铜（200 刻）。
#[test]
fn alloy_smelter_makes_constantan() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("alloy_smelter"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|e| {
        e.entity(m).items = vec![Stack::named("ingot_nickel", 1), Stack::named("copper_ingot", 1), Stack::named("coal", 1), None];
    });
    s.tick(205);
    assert_eq!(stack_of(&s, m, 3), Some(("ingot_constantan", 2)));
    assert_eq!(stack_of(&s, m, 0), None);
    assert_eq!(stack_of(&s, m, 1), None);
}

fn pops(s: &Sim) -> Vec<(&'static str, u8)> {
    s.lv.events.iter().filter_map(|e| match e {
        sim::level::Event::Pop { stack, .. } => Some((stack.name(), stack.count)),
        _ => None,
    }).collect()
}

/// 金属冲压机：装板模、通电，从上面喂铁锭 → 铁板掉出来；没模具不收。
#[test]
fn metal_press_makes_plates() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("metal_press"), false, 0);
    let m = find_master(&s, &cells);
    let (input, id) = s.edit(|e| {
        let id = e.get(m);
        (e.mb_abs(m, id, IVec3::new(0, 1, 0)).unwrap(), id)
    });
    let iid = s.map.block(input);
    let left = s.edit(|e| e.mb_insert(input, iid, Stack::named("iron_ingot", 1).unwrap(), false));
    assert!(left.is_some(), "没模具也收了");
    s.edit(|e| {
        e.entity(m).items[0] = Stack::named("mold_plate", 1);
        e.tech(m).energy = 16000;
    });
    let _ = id;
    let left = s.edit(|e| e.mb_insert(input, iid, Stack::named("iron_ingot", 3).unwrap(), false));
    assert_eq!(left.map(|x| x.count), Some(2), "一次只收一个 {:?}", s.lv.entities[&m].items);
    s.tick(130);
    let p = pops(&s);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].0.contains("plate") && p[0].0.contains("iron"), "{p:?}");
    assert!(s.lv.entities[&m].tech.as_ref().unwrap().energy < 16000);
}

/// 粉碎机：通电、从顶上丢粗铁 → 铁粉。
#[test]
fn crusher_grinds() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("ie_crusher"), false, 0);
    let m = find_master(&s, &cells);
    let top = s.edit(|e| {
        let id = e.get(m);
        e.tech(m).energy = 32000;
        e.mb_abs(m, id, IVec3::new(2, 2, 1)).unwrap()
    });
    let tid = s.map.block(top);
    let left = s.edit(|e| e.mb_insert(top, tid, Stack::named("raw_iron", 2).unwrap(), false));
    assert!(left.is_none(), "{left:?}");
    s.tick(120);
    let p = pops(&s);
    let dust: u32 = p.iter().filter(|x| x.0.contains("dust_iron")).map(|x| x.1 as u32).sum();
    assert!(dust >= 2, "{p:?}");
}

/// 漏斗：焦炉上面的漏斗送煤进去，下面的漏斗把焦煤抽出来；冲压机只认右边那面。
#[test]
fn hoppers_feed_machines() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("coke_oven"), false, 0);
    let m = find_master(&s, &cells);
    let top = cells.iter().map(|c| c.0).max_by_key(|p| (p.y, p.x == m.x && p.z == m.z)).unwrap();
    let bottom = IVec3::new(top.x, cells.iter().map(|c| c.0.y).min().unwrap(), top.z);
    let hop = reg().default_of("hopper").unwrap();
    s.edit(|e| {
        e.set(top + IVec3::Y, hop);
        e.entity(top + IVec3::Y).items[0] = Stack::named("coal", 2);
        e.set(bottom - IVec3::Y, hop);
    });
    s.tick(40);
    assert_eq!(stack_of(&s, m, 0).map(|x| x.0), Some("coal"), "没送进去");
    s.lv.entities.get_mut(&m).unwrap().items[1] = Stack::named("coal_coke", 3);
    s.tick(40);
    let below = &s.lv.entities[&(bottom - IVec3::Y)].items;
    assert!(below.iter().flatten().any(|x| x.name() == "coal_coke"), "没抽出来 {below:?}");
    assert!(!below.iter().flatten().any(|x| x.name() == "coal"), "原料格被抽了");
}

/// 锯木机：装锯片、通电，送进一根原木 → 木板从尾巴出来，木屑从侧面出来；锯片掉耐久。
#[test]
fn sawmill_cuts_logs() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("sawmill"), false, 0);
    let m = find_master(&s, &cells);
    let input = s.edit(|e| {
        let id = e.get(m);
        e.tech(m).energy = 32000;
        e.mb_abs(m, id, IVec3::new(0, 1, 1)).unwrap()
    });
    // 拿锯片右键装上
    let u = Use { pos: m, face: 2, point: m.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let mut blade = Stack::named("sawblade", 1);
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut blade, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h)
    });
    assert!(blade.is_none());
    let iid = s.map.block(input);
    let left = s.edit(|e| e.mb_insert(input, iid, Stack::named("oak_log", 2).unwrap(), false));
    assert_eq!(left.map(|x| x.count), Some(1), "一次只收一根");
    s.tick(85);
    let p = pops(&s);
    assert!(p.contains(&("oak_planks", 6)), "{p:?}");
    assert_eq!(p.iter().filter(|x| x.0 == "dust_wood").count(), 2, "剥皮一份、锯开一份 {p:?}");
    let b = s.lv.entities[&m].items[0].unwrap();
    assert_eq!(b.damage, 5);
}

/// 榨汁机：甜菜种子 → 植物油进罐；发酵机：苹果 → 乙醇。
#[test]
fn squeezer_and_fermenter() {
    for (name, input, fluid, per) in [("squeezer", "beetroot_seeds", "immersiveengineering:plantoil", 60), ("fermenter", "apple", "immersiveengineering:ethanol", 80)] {
        let mut s = Sim { map: Map::default(), lv: Level::new(1) };
        let cells = build(&mut s, index(name), false, 0);
        let m = find_master(&s, &cells);
        s.edit(|e| {
            e.tech(m).energy = 16000;
            let be = e.entity(m);
            be.items.resize(11, None);
            be.items[0] = Stack::named(input, 3);
        });
        // 三份一起榨，每刻 3×80 FE：一直补电
        for _ in 0..100 {
            s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 16000;
            s.tick(1);
        }
        let be = &s.lv.entities[&m];
        let t = be.tech.as_ref().unwrap();
        assert_eq!(sim::tech::fluid::fluid_name(t.tanks[0].fluid), fluid, "{name} {:?} {:?} {:?}", t.procs, t.tanks, be.items);
        assert_eq!(t.tanks[0].amount, per * 3, "{name}");
        assert_eq!(be.items[0], None, "{name}");
        assert_eq!(t.v[0], 0, "{name} 干完了还亮着");
    }
}

/// 精炼厂：植物油 + 乙醇 + 硝石粉 → 生物柴油；拿桶对着原料口倒油。
#[test]
fn refinery_makes_biodiesel() {
    use sim::tech::fluid::{Tank, fluid};
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("refinery"), false, 0);
    let m = find_master(&s, &cells);
    let left = s.edit(|e| {
        let id = e.get(m);
        e.tech(m).energy = 16000;
        let be = e.entity(m);
        be.items = vec![Stack::named("dust_saltpeter", 1), None, None];
        be.tech.as_mut().unwrap().tanks = vec![Tank::default(), Tank { fluid: fluid("immersiveengineering:ethanol"), amount: 1000 }, Tank::default()];
        e.mb_abs(m, id, IVec3::new(0, 0, 1)).unwrap()
    });
    assert_eq!(sim::tech::recipe::REFINERY.len(), 6, "带药水的那条不要");
    // 植物油桶右键左边原料口
    let mut held = Stack::named("plantoil_bucket", 1);
    let u = Use { pos: left, face: 2, point: left.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h)
    });
    assert_eq!(held.map(|x| x.name()), Some("bucket"));
    s.tick(20);
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    assert_eq!(sim::tech::fluid::fluid_name(t.tanks[2].fluid), "immersiveengineering:biodiesel", "{:?}", t.tanks);
    assert!(t.tanks[2].amount >= 16 * 18, "{:?}", t.tanks);
    assert_eq!(s.lv.entities[&m].items[0].map(|x| x.count), Some(1), "催化剂不消耗");
}

/// 搅拌机：水 + 红石粉 → 红石酸（一边搅一边换）；用掉一份粉。
#[test]
fn mixer_makes_redstone_acid() {
    use sim::tech::fluid::{Tank, fluid, fluid_name};
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("mixer"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|e| {
        e.tech(m).energy = 16000;
        let be = e.entity(m);
        be.items = vec![None; 8];
        be.items[0] = Stack::named("redstone", 2);
        be.tech.as_mut().unwrap().tanks = vec![Tank { fluid: fluid("minecraft:water"), amount: 2000 }];
    });
    for _ in 0..120 {
        s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 16000;
        s.tick(1);
    }
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    let acid = t.tanks.iter().find(|x| fluid_name(x.fluid) == "immersiveengineering:redstone_acid").map_or(0, |x| x.amount);
    assert!(acid > 0 && acid < 250, "边搅边换 {:?}", t.tanks);
    assert_eq!(acid + t.tanks.iter().find(|x| fluid_name(x.fluid) == "minecraft:water").map_or(0, |x| x.amount), 2000);
    for _ in 0..300 {
        s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 16000;
        s.tick(1);
    }
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    let acid = t.tanks.iter().find(|x| fluid_name(x.fluid) == "immersiveengineering:redstone_acid").map_or(0, |x| x.amount);
    assert!(acid >= 250, "{:?}", t.tanks);
    assert!(s.lv.entities[&m].items[0].is_some_and(|x| x.count < 2), "红石粉没扣");
}

/// 灌装机：水 + 混凝土粉 → 混凝土；空桶装满水。
#[test]
fn bottling_machine() {
    use sim::tech::fluid::{Tank, fluid};
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("bottling_machine"), false, 0);
    let m = find_master(&s, &cells);
    let input = s.edit(|e| {
        let id = e.get(m);
        e.tech(m).energy = 16000;
        e.entity(m).tech.as_mut().unwrap().tanks = vec![Tank { fluid: fluid("minecraft:water"), amount: 2000 }];
        e.mb_abs(m, id, IVec3::new(0, 1, 1)).unwrap()
    });
    let body = sim::Aabb::new(input.as_dvec3() + 0.4, input.as_dvec3() + 0.6);
    let mut items = vec![Stack::named("red_concrete_powder", 3).unwrap(), Stack::named("bucket", 1).unwrap()];
    assert!(s.edit(|e| e.mb_collide_items(input, &mut items, &body)));
    assert_eq!(items[0].count, 2);
    s.tick(30);
    // 前一件还没走够（1 - (20 + 3.75) / 60），不收
    let mut b = vec![Stack::named("bucket", 1).unwrap()];
    assert!(!s.edit(|e| e.mb_collide_items(input, &mut b, &body)));
    s.tick(10);
    assert!(s.edit(|e| e.mb_collide_items(input, &mut b, &body)));
    assert_eq!(b[0].count, 0);
    s.tick(100);
    let p = pops(&s);
    assert!(p.contains(&("red_concrete", 1)), "{p:?}");
    assert!(p.contains(&("water_bucket", 1)), "{p:?}");
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    assert_eq!(t.tanks[0].amount, 2000 - 125 - 1000);
}

/// 电弧炉：铁锭 + 焦炭粉 → 钢锭 + 炉渣；电极磨损；原料口按格分；铁矿两锭。
#[test]
fn arc_furnace_makes_steel() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("arc_furnace"), false, 0);
    let m = find_master(&s, &cells);
    assert!(sim::tech::recipe::ARC.len() > 30, "{}", sim::tech::recipe::ARC.len());
    let e = Stack::named("graphite_electrode", 1).unwrap();
    assert_eq!(e.durability(), 48000);
    s.edit(|ed| {
        ed.tech(m).energy = 64000;
        let be = ed.entity(m);
        be.items = vec![None; 26];
        be.items[0] = Stack::named("ingot_iron", 2).or(Stack::named("iron_ingot", 2));
        be.items[1] = Stack::named("raw_iron", 1);
        be.items[12] = Stack::named("dust_coke", 1);
        for i in 23..26 {
            be.items[i] = Some(e);
        }
    });
    for _ in 0..102 {
        s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 64000;
        s.tick(1);
    }
    let items = &s.lv.entities[&m].items;
    let names: Vec<_> = items.iter().map(|x| x.map(|s| (s.name(), s.count))).collect();
    assert!(names[16..22].iter().any(|x| *x == Some(("ie_ingot_steel", 1))), "{names:?}");
    assert!(names[16..22].iter().any(|x| matches!(x, Some(("iron_ingot", 1..=2)))), "{names:?}");
    assert_eq!(names[22], Some(("slag", 1)), "{names:?}");
    assert_eq!(names[12], None, "焦炭粉用掉");
    assert_eq!(names[0], Some(("iron_ingot", 1)), "第二个铁锭没有焦炭粉了");
    let d = items[23].unwrap().damage;
    assert!((50..=52).contains(&d), "电极磨损 {d}");
}

/// 电弧炉回收：用掉一半的铁镐 → 1 铁锭 + 4 铁粒（3 × 0.5 = 1.5）。
#[test]
fn arc_furnace_recycles() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("arc_furnace"), false, 0);
    let m = find_master(&s, &cells);
    let mut pick = Stack::named("iron_pickaxe", 1).unwrap();
    pick.damage = pick.durability() / 2;
    s.edit(|ed| {
        ed.tech(m).energy = 64000;
        let be = ed.entity(m);
        be.items = vec![None; 26];
        be.items[0] = Some(pick);
        for i in 23..26 {
            be.items[i] = Stack::named("graphite_electrode", 1);
        }
    });
    for _ in 0..102 {
        s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 64000;
        s.tick(1);
    }
    let names: Vec<_> = s.lv.entities[&m].items.iter().map(|x| x.map(|s| (s.name(), s.count))).collect();
    assert_eq!(names[0], None, "{names:?}");
    assert!(names[16..22].contains(&Some(("iron_ingot", 1))), "{names:?}");
    assert!(names[16..22].contains(&Some(("iron_nugget", 4))), "{names:?}");
}

/// 装配机：配方 0 = 原木 → 木板，配方 1 = 两块木板 → 木棍；木板是后面配方的原料，留在机器里先给配方 1 用。
#[test]
fn assembler_chains_patterns() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("assembler"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|ed| {
        ed.tech(m).energy = 32000;
        let be = ed.entity(m);
        be.items = vec![None; 48];
        be.items[0] = Stack::named("oak_log", 1);
        be.items[21] = Stack::named("oak_log", 1);
        be.items[30] = Stack::named("oak_planks", 1);
        be.items[33] = Stack::named("oak_planks", 1);
    });
    assert_eq!(sim::tech::assembler::pattern_output(&s.lv.entities[&m].items, 1).map(|x| (x.name(), x.count)), Some(("stick", 4)));
    s.tick(17);
    let names: Vec<_> = s.lv.entities[&m].items.iter().map(|x| x.map(|s| (s.name(), s.count))).collect();
    assert_eq!(names[0], None, "{names:?}");
    assert_eq!(names[18], Some(("oak_planks", 2)), "{names:?}");
    assert_eq!(names[19], Some(("stick", 4)), "{names:?}");
    assert_eq!(names[21], Some(("oak_log", 1)), "配方格不动");
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().energy, 32000 - 160);
}

/// 工程师工作台：放下占两格；放蓝图和料，能做的东西出来，拿一个扣料（ModWorkbenchContainer / BlueprintInventory）。
#[test]
fn workbench_blueprint() {
    use sim::tech::workbench as wb;
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(4, 20, 4);
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let placed = s.edit(|e| e.place(reg().default_of("ie_workbench").unwrap(), u, &sim::collide::Aabb::new(DVec3::new(0.0, 30.0, 0.0), DVec3::new(0.5, 31.0, 0.5))));
    assert!(placed.is_some());
    // 朝南，点在 x ≥ 0.5：另一半放东边，不是顺时针（西）那边 → 点的那格是占位，主格在东边
    let m = p + IVec3::X;
    assert_eq!(reg().block(s.map.block(m)).name, "ie_workbench");
    assert!(reg().is(s.map.block(p), "multiblockslave", "true"));
    assert!(reg().is(s.map.block(m), "multiblockslave", "false"));
    // 蓝图类别都有（bullet 只剩空霰弹壳和霰弹：沉浸原油勘测仪要用）
    assert_eq!(wb::categories().len(), 6);
    assert!(wb::categories().contains(&"bullet"));
    let bp = wb::blueprint("components").unwrap();
    assert_eq!(wb::category(&bp), Some("components"));
    s.edit(|e| {
        let be = e.entity(m);
        be.items.resize(wb::slots(), None);
        be.items[0] = Some(bp);
        be.items[1] = Stack::named("plate_iron", 3);
        be.items[2] = Stack::named("copper_ingot", 2);
    });
    s.tick(2);
    assert!(reg().is(s.map.block(m), "blueprint", "true"));
    assert!(reg().is(s.map.block(p), "blueprint", "true"));
    let outs: Vec<&str> = s.lv.entities[&m].items[wb::OUT0..].iter().flatten().map(|x| x.name()).collect();
    assert_eq!(outs, ["component_iron"]);
    let got = s.edit(|e| e.desk_take(m, wb::recipes("components").iter().position(|&r| wb::BLUEPRINT[r].out.name() == "component_iron").unwrap()));
    assert_eq!(got.map(|x| x.name()), Some("component_iron"));
    let it = &s.lv.entities[&m].items;
    assert_eq!((it[1].map(|x| x.count), it[2].map(|x| x.count)), (Some(1), Some(1)));
    // 料不够了，产物格空了
    assert!(it[wb::OUT0..].iter().all(|x| x.is_none()));
    // 打掉：两半都没
    s.edit(|e| e.set(p, AIR));
    assert_eq!(s.map.block(m), AIR);
}

/// 自动工作台：选零件蓝图的铁零件，每 16 刻扣一份料，180 刻后从右边掉出来（AutoWorkbenchLogic）。
#[test]
fn auto_workbench_crafts() {
    use sim::tech::workbench as wb;
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("auto_workbench"), false, 0);
    let m = find_master(&s, &cells);
    let iron = wb::recipes("components").iter().position(|&r| wb::BLUEPRINT[r].out.name() == "component_iron").unwrap();
    s.edit(|ed| {
        ed.tech(m).energy = 32000;
        let be = ed.entity(m);
        be.items = vec![None; 17];
        be.items[0] = wb::blueprint("components");
        be.items[1] = Stack::named("plate_iron", 4);
        be.items[2] = Stack::named("copper_ingot", 1);
        ed.auto_workbench_select(m, iron);
    });
    s.lv.events.clear();
    s.tick(17);
    let it = &s.lv.entities[&m].items;
    assert_eq!((it[1].map(|x| x.count), it[2]), (Some(2), None), "扣了一份");
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().procs.len(), 1);
    s.tick(200);
    let got: Vec<_> = s.lv.events.iter().filter_map(|e| if let sim::level::Event::Pop { stack, .. } = e { Some(stack.name()) } else { None }).collect();
    assert_eq!(got, ["component_iron"]);
    // 23040 电 / 180 刻 = 每刻 128
    assert!(s.lv.entities[&m].tech.as_ref().unwrap().procs.is_empty());
}

/// 筒仓：漏斗从顶上塞进去，按数量存；底下的箱子在机器开着时每 8 刻收 1 个；打掉整组整组地掉（SiloLogic）。
#[test]
fn silo_stores_and_outputs() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("silo"), false, 0);
    let m = find_master(&s, &cells);
    let id = s.map.block(m);
    let (top, bottom) = s.edit(|e| (e.mb_abs(m, id, IVec3::new(1, 7, 1)).unwrap(), e.mb_abs(m, id, IVec3::new(1, -1, 1)).unwrap()));
    let hopper = reg().with(reg().default_of("hopper").unwrap(), "facing", "down");
    s.edit(|e| {
        e.set(top, hopper);
        e.entity(top).items[0] = Stack::named("cobblestone", 64);
        e.set(bottom, reg().default_of("chest").unwrap());
    });
    s.tick(8 * 10);
    // 默认要红石信号才出：箱子里还是空的
    assert!(s.lv.entities[&bottom].items.iter().all(|x| x.is_none()));
    let stored = s.lv.entities[&m].tech.as_ref().unwrap().v[0];
    assert!(stored >= 9, "漏斗塞进去了 {stored}");
    assert_eq!(s.lv.entities[&m].items[0].map(|x| x.name()), Some("cobblestone"));
    // 反过来（螺丝刀）：没信号也出
    s.edit(|e| e.tech(m).v[7] = 0);
    s.tick(16);
    let out: u32 = s.lv.entities[&bottom].items.iter().flatten().map(|x| x.count as u32).sum();
    assert_eq!(out, 2);
    s.lv.events.clear();
    s.edit(|e| e.set(m, AIR));
    let dropped: u32 = s.lv.events.iter().filter_map(|e| if let sim::level::Event::Pop { stack, .. } = e { (stack.name() == "cobblestone").then_some(stack.count as u32) } else { None }).sum();
    let left = 64 - s.lv.entities.get(&top).map_or(0, |b| b.items.iter().flatten().map(|x| x.count as u32).sum::<u32>());
    assert_eq!(dropped + out, left, "存的都掉出来");
}

/// 金属储罐：拿水桶右键灌进去、空桶右键取出来（SheetmetalTankLogic.click）。
#[test]
fn tank_buckets() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("tank"), false, 0);
    let m = find_master(&s, &cells);
    let p = cells[cells.len() / 2].0;
    let click = |s: &mut Sim, held: &mut Option<Stack>| {
        let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        s.edit(|e| {
            let mut h = sim::uses::Hand { held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            e.use_block(&u, &mut h)
        })
    };
    let mut held = Stack::named("water_bucket", 1);
    click(&mut s, &mut held);
    assert_eq!(held.map(|x| x.name()), Some("bucket"));
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().tanks[0].amount, 1000);
    click(&mut s, &mut held);
    assert_eq!(held.map(|x| x.name()), Some("water_bucket"));
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().tanks[0].amount, 0);
}

#[test]
fn diesel_generator_burns_into_capacitor() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("diesel_generator"), false, 0);
    let m = find_master(&s, &cells);
    // (1,1,4) 头顶放个低压电容，底面进
    let id = s.map.block(m);
    let cap = s.edit(|e| e.mb_abs(m, id, IVec3::new(1, 2, 4))).unwrap();
    let r = reg();
    s.map.0.borrow_mut().insert(cap, r.with(r.default_of("capacitor_lv").unwrap(), "down", "in"));
    s.edit(|e| {
        e.tech(m).tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("immersiveengineering:biodiesel"), amount: 1000 }];
    });
    s.tick(20);
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    assert_eq!(t.v[0], 1, "在转");
    // 250 burnTime：每 10 刻 40 mB，20 刻抽两次
    assert_eq!(t.tanks[0].amount, 920);
    let stored = s.lv.entities.get(&cap).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.energy);
    assert!(stored > 0, "电容收到电 {stored}");
}

#[test]
fn lightning_rod_pushes_energy() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("ie_lightning_rod"), false, 0);
    let m = find_master(&s, &cells);
    let id = s.map.block(m);
    // 主方块往北两格（模板 -z）放电容，朝南那面进
    let cap = s.edit(|e| e.mb_abs(m, id, IVec3::new(1, 1, -1))).unwrap();
    let side = s.edit(|e| e.mb_dir(m, id, IVec3::Z)).unwrap();
    let r = reg();
    let face = world::blocks::DIR_NAMES[side];
    s.map.0.borrow_mut().insert(cap, r.with(r.default_of("capacitor_lv").unwrap(), face, "in"));
    // 端口（y=1、x+z 奇数）只出不进
    let port = s.edit(|e| e.mb_abs(m, id, IVec3::new(0, 1, 1))).unwrap();
    assert!(s.edit(|e| e.fe_cap(port, 0)).is_some_and(|c| c.extract && !c.receive));
    s.edit(|e| e.tech(m).energy = 1000);
    s.tick(2);
    let got = s.lv.entities.get(&cap).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.energy);
    assert_eq!(got, 512);
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().energy, 488);
}

#[test]
fn radio_towers_talk() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let ca = build_at(&mut s, index("radio_tower"), false, 0, IVec3::new(0, 20, 0));
    let a = find_master(&s, &ca);
    let cb = build_at(&mut s, index("radio_tower"), false, 0, IVec3::new(40, 20, 0));
    let b = find_master(&s, &cb);
    s.edit(|e| {
        e.tech(a).energy = 64000;
        e.tech(b).energy = 64000;
    });
    s.tick(2);
    for m in [a, b] {
        let t = s.lv.entities[&m].tech.as_ref().unwrap();
        assert_eq!((t.v[0], t.v[1]), (142, 1), "在线、默认频率");
        assert!(t.v[2] >= 16, "范围 {}", t.v[2]);
    }
    assert_eq!(s.lv.radios.len(), 2);
    // A 发第 3 路 9：B 收到
    s.edit(|e| {
        let t = e.tech(a);
        t.ext[16 + 3] = 9;
        t.v[3] = 1;
    });
    s.tick(2);
    assert_eq!(s.lv.entities[&b].tech.as_ref().unwrap().ext[32 + 3], 9);
    // B 换频率：收不到了
    s.edit(|e| e.radio_set_frequency(b, 200));
    s.tick(2);
    assert_eq!(s.lv.entities[&b].tech.as_ref().unwrap().ext[32 + 3], 0);
}

#[test]
fn radio_tower_all_parts() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("radio_tower"), false, 0);
    let r = reg();
    let mut parts: Vec<String> = cells.iter().filter(|c| r.block(s.map.block(c.0)).name == "radio_tower").map(|c| r.get(s.map.block(c.0), "part").unwrap_or("?").to_string()).collect();
    parts.sort();
    parts.dedup();
    assert_eq!(parts.len(), 207, "{parts:?}");
}

fn click_with(s: &mut Sim, p: IVec3, held: &mut Option<Stack>, shift: bool) -> sim::uses::Did {
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift };
    s.edit(|e| {
        let mut h = sim::uses::Hand { held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h)
    })
}

/// 木箱：没封打掉东西撒出来；锤 6 下封上，打不开，打掉连东西带走，放下东西回来。
#[test]
fn crate_seals() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    let c = reg().default_of("crate").unwrap();
    s.edit(|e| {
        e.set(p, c);
        e.entity(p).items[3] = Stack::named("iron_ingot", 5);
    });
    let mut held = None;
    assert!(matches!(click_with(&mut s, p, &mut held, false), sim::uses::Did::Open(_)));
    let mut hammer = Stack::named("hammer", 1);
    for _ in 0..6 {
        click_with(&mut s, p, &mut hammer, true);
        s.tick(10);
    }
    assert_eq!(click_with(&mut s, p, &mut held, false), sim::uses::Did::Done, "封了还能打开");
    let drops = s.edit(|e| e.drops(p, c, None));
    assert_eq!(drops.len(), 1);
    assert_ne!(drops[0].tag, 0, "东西没跟着箱子走");
    s.edit(|e| {
        e.set(p, AIR);
        e.set(p, c);
        e.unpack(p, drops[0]);
    });
    assert_eq!(s.lv.entities[&p].items[3].map(|x| (x.name(), x.count)), Some(("iron_ingot", 5)));
    assert_eq!(click_with(&mut s, p, &mut held, false).clone(), sim::uses::Did::Open(sim::uses::Menu::Device(p)), "放下后应该没封");
}

/// 货架：放上木箱，顶上的漏斗往里塞东西（顶面接口，往下 3 个箱子）。潜行空手拿下箱子，东西在箱子里。
#[test]
fn shelf_takes_crates_and_hoppers() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("shelf"), false, 0);
    let m = find_master(&s, &cells);
    let top = *cells.iter().map(|c| &c.0).max_by_key(|p| p.y).unwrap();
    let mut held = Stack::named("crate", 1);
    let d = click_with(&mut s, top, &mut held, false);
    assert_eq!(d, sim::uses::Did::Done);
    assert!(held.is_none());
    let hop = reg().default_of("hopper").unwrap();
    s.edit(|e| {
        e.set(top + IVec3::Y, hop);
        e.entity(top + IVec3::Y).items[0] = Stack::named("coal", 3);
    });
    s.tick(60);
    let c = s.lv.entities[&m].items.iter().flatten().next().copied().unwrap();
    let inside = sim::tech::crates::contents(&s.lv.packs, &c);
    assert_eq!(inside[0].map(|x| (x.name(), x.count)), Some(("coal", 3)), "{inside:?}");
    let mut hand = None;
    click_with(&mut s, top, &mut hand, true);
    assert_eq!(hand.map(|x| x.name()), Some("crate"));
    assert!(s.lv.entities[&m].items.iter().all(|x| x.is_none()));
}

/// 挖掘机：成形时连斗轮一起；先挖掉轮子底下的石头，再从矿脉里挖矿（矿脉越挖越少），东西从后面掉出来。
#[test]
fn excavator_digs_veins() {
    use sim::tech::excavator::WHEEL_CENTER;
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let origin = IVec3::new(0, 20, 0);
    // 斗轮的方块先摆好：挖掘机朝北（点南面），斗轮按南面逆时针 = 东面成形，朝西（q = 3）
    let wt = &templates()[index("bucket_wheel")];
    let center = origin + WHEEL_CENTER;
    let wo = center - place(wt.trigger, false, 3);
    for &(p, st) in &wt.blocks {
        s.map.0.borrow_mut().insert(wo + place(p, false, 3), rotate_state(st, 3));
    }
    let cells = build_at(&mut s, index("excavator"), false, 0, origin);
    let m = find_master(&s, &cells);
    let w = s.map.block(center);
    assert_eq!(reg().block(w).name, "bucket_wheel");
    assert_eq!(reg().get(w, "multiblockslave"), Some("false"));
    // 这里放一条铁矿脉，附近区块不再自己生成
    for cx in -3..=3 {
        for cz in -3..=3 {
            s.lv.vein_chunks.insert((cx, cz));
        }
    }
    s.lv.veins.push(sim::tech::mineral::Vein { x: center.x, z: center.z, mineral: "mineral/banded_iron".into(), radius: 30, depletion: 0 });
    let rock = origin + IVec3::new(1, -3, 1);
    s.map.0.borrow_mut().insert(rock, world::STONE);
    let mut got: HashMap<&'static str, u32> = HashMap::new();
    for _ in 0..800 {
        s.edit(|e| e.tech(m).energy = 64000);
        s.lv.events.clear();
        s.tick(1);
        for (n, k) in pops(&s) {
            *got.entry(n).or_default() += k as u32;
        }
    }
    assert_eq!(s.map.block(rock), AIR, "石头挖掉了");
    assert!(s.lv.entities[&center].tech.as_ref().unwrap().v[1] != 0, "轮子在转");
    assert!(got.get("cobblestone").copied().unwrap_or(0) >= 1, "{got:?}");
    assert!(got.get("iron_ore").copied().unwrap_or(0) >= 3, "{got:?}");
    assert!(s.lv.veins[0].depletion > 0);
    // 没电就停
    s.edit(|e| e.tech(m).energy = 0);
    s.tick(2);
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().v[0], 0);
}

/// 岩芯钻：右键开钻，200 刻后出样本，样本记着脚下的矿脉；再右键拿走。
#[test]
fn sample_drill_takes_core() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    s.map.0.borrow_mut().insert(p - IVec3::Y, world::STONE);
    let d = reg().with(reg().default_of("sample_drill").unwrap(), "facing", "north");
    s.edit(|e| {
        e.set(p, d);
        e.ie_placed(p, d);
        e.tech(p).energy = 8000;
    });
    for cx in -3..=3 {
        for cz in -3..=3 {
            s.lv.vein_chunks.insert((cx, cz));
        }
    }
    s.lv.veins.push(sim::tech::mineral::Vein { x: 5, z: 0, mineral: "mineral/silt".into(), radius: 20, depletion: 100 });
    let mut held = None;
    // 点上面那格也行
    click_with(&mut s, p + IVec3::Y * 2, &mut held, false);
    s.tick(205);
    let t = s.lv.entities[&p].tech.as_ref().unwrap();
    assert_eq!(t.v[0], 0);
    let sample = s.lv.entities[&p].items[0].expect("样本");
    match sim::tech::item_data(sample.tag) {
        Some(sim::tech::ItemData::Coresample { x, z, veins, .. }) => {
            assert_eq!((*x, *z), (0, 0));
            assert_eq!(veins.len(), 1);
            assert_eq!(veins[0].0, "mineral/silt");
            assert_eq!(veins[0].1, 100);
            assert!((veins[0].3 - 1.0).abs() < 1e-9);
        }
        o => panic!("{o:?}"),
    }
    let mut held = None;
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let give = s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h);
        h.give
    });
    assert_eq!(give.len(), 1);
    assert!(s.lv.entities[&p].items[0].is_none());
}

#[test]
fn coresample_is_item() {
    let s = Stack::named("coresample", 1).unwrap();
    assert!(s.id >= world::blocks::ITEM_BASE, "岩芯样本不该是方块物品");
}

/// 拿着方块点 against 的 face 面放下去（玩家站得远远的）。
fn put(s: &mut Sim, name: &str, against: IVec3, face: usize, yaw: f32) -> bool {
    let n = sim::place::vec(face);
    let u = Use { pos: against, face, point: against.as_dvec3() + 0.5 + n.as_dvec3() * 0.5, inside: false, yaw, pitch: 0.0, shift: false };
    let far = sim::collide::Aabb::new(DVec3::new(100.0, 30.0, 100.0), DVec3::new(100.5, 31.0, 100.5));
    let item = reg().default_of(name).or_else(|| reg().item(name)).unwrap();
    s.edit(|e| e.place(item, u, &far)).is_some()
}

fn energy(s: &Sim, p: IVec3) -> i64 {
    s.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.energy)
}

/// 风车点在动能发电机的北面：朝北，空旷地方转起来，发电机把电推给旁边的加热器。
#[test]
fn windmill_turns_dynamo() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let d = IVec3::new(0, 20, 0);
    s.map.0.borrow_mut().insert(d - IVec3::Y, STONE);
    // 站在北边朝南放：动能发电机朝北
    assert!(put(&mut s, "dynamo", d - IVec3::Y, 2, 0.0));
    assert_eq!(reg().get(s.map.block(d), "facing"), Some("north"));
    assert!(put(&mut s, "windmill", d, 5, 0.0));
    let w = d - IVec3::Z;
    assert_eq!(reg().get(s.map.block(w), "facing"), Some("north"));
    // 加帆
    let mut sail = Stack::named("windmill_sail", 4);
    click_with(&mut s, w, &mut sail, false);
    assert_eq!(s.lv.entities[&w].tech.as_ref().unwrap().v[0], 1);
    s.map.0.borrow_mut().insert(d + IVec3::X - IVec3::Y, STONE);
    assert!(put(&mut s, "furnace_heater", d + IVec3::X - IVec3::Y, 2, 0.0));
    s.tick(260);
    let t = s.lv.entities[&w].tech.as_ref().unwrap();
    assert_eq!(f32::from_bits(t.v[1] as u32), 399.0, "前面全空");
    // 5e-5 × 0.75 × 0.66 × (0.5 + 0.125) × 399 × 2400 ≈ 14.8 → 每刻 14
    let e = energy(&s, d + IVec3::X);
    assert!(e >= 14 * 120 && e <= 14 * 260, "{e}");
    // 打掉带着帆
    let drops = s.edit(|e| e.drops(w, e.get(w), None));
    match sim::tech::item_data(drops[0].tag) {
        Some(sim::tech::ItemData::Sails(1)) => {}
        o => panic!("{o:?}"),
    }
}

/// 温差发电机：下面岩浆、上面冰（岩浆往下流不影响这一格），差 1040 度 → √1040/2 = 16。
#[test]
fn thermoelectric_from_lava_and_ice() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    let g = reg().default_of("thermoelectric_generator").unwrap();
    s.map.0.borrow_mut().insert(p - IVec3::Y, reg().default_of("lava").unwrap());
    s.edit(|e| {
        e.set(p, g);
        e.tech(p);
    });
    s.edit(|e| e.set(p + IVec3::Y, reg().default_of("ice").unwrap()));
    s.tick(1);
    // 岩浆 1300、冰 260
    assert_eq!(s.lv.entities[&p].tech.as_ref().unwrap().v[0], 16);
    s.map.0.borrow_mut().insert(p + IVec3::X - IVec3::Y, STONE);
    assert!(put(&mut s, "furnace_heater", p + IVec3::X - IVec3::Y, 2, 0.0));
    s.tick(10);
    assert_eq!(energy(&s, p + IVec3::X), 160);
}

/// 外置加热器：有电就让旁边的熔炉烧起来，不用燃料也能炼。
#[test]
fn heater_runs_furnace() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    let h = reg().default_of("furnace_heater").unwrap();
    let f = reg().with(reg().default_of("furnace").unwrap(), "facing", "north");
    s.edit(|e| {
        e.set(p, h);
        e.tech(p).energy = 32000;
        e.set(p + IVec3::X, f);
        e.entity(p + IVec3::X).items[0] = Stack::named("raw_iron", 2);
    });
    s.tick(5);
    let be = &s.lv.entities[&(p + IVec3::X)];
    assert!(be.data[0] > 0);
    assert!(world::blocks::reg().get(s.map.block(p + IVec3::X), "lit") == Some("true"));
    assert!(world::blocks::reg().get(s.map.block(p), "active") == Some("true"));
    s.tick(400);
    let be = &s.lv.entities[&(p + IVec3::X)];
    assert_eq!(be.items[2].map(|x| (x.name(), x.count)), Some(("iron_ingot", 2)));
    assert!(energy(&s, p) < 32000);
}

/// 充电站：放进电容，电往电容里走；右键空手拿回来。
#[test]
fn charger_fills_capacitor() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    let c = reg().default_of("charging_station").unwrap();
    s.edit(|e| {
        e.set(p, c);
        e.tech(p).energy = 32000;
    });
    let mut held = Stack::named("capacitor_lv", 1);
    click_with(&mut s, p, &mut held, false);
    assert!(held.is_none());
    s.tick(10);
    let it = s.lv.entities[&p].items[0].unwrap();
    let (e, max) = sim::tech::power::item_energy(&it).unwrap();
    assert_eq!(max, 100_000);
    assert_eq!(e, 2560);
    assert_eq!(energy(&s, p), 32000 - 2560);
    let mut empty = None;
    click_with(&mut s, p, &mut empty, false);
    assert!(s.lv.entities[&p].items[0].is_none());
}

/// 水车：放下占 21 格，打掉一格整个没了只掉一个。
#[test]
fn watermill_dummies() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 30, 0);
    s.map.0.borrow_mut().insert(p + IVec3::Z, STONE);
    // 点石头北面：朝北，轮子在 xy 平面
    assert!(put(&mut s, "watermill", p + IVec3::Z, 5, 0.0));
    let n = (-2..=2).flat_map(|y| (-2..=2).map(move |x| p + IVec3::new(x, y, 0))).filter(|&q| sim::tech::tk(s.map.block(q)) == sim::tech::Tk::Watermill).count();
    assert_eq!(n, 21);
    s.tick(3);
    s.edit(|e| e.dig(p + IVec3::new(2, 1, 0), Stack::named("diamond_axe", 1), false));
    let left = (-2..=2).flat_map(|y| (-2..=2).map(move |x| p + IVec3::new(x, y, 0))).filter(|&q| s.map.block(q) != AIR).count();
    assert_eq!(left, 0);
}

/// 一个掉落物：位置、速度、东西、分流带的方向。
struct Drop {
    pos: DVec3,
    delta: DVec3,
    stack: Option<Stack>,
    split: Vec<(IVec3, u8)>,
    id: u32,
    age: u32,
}

/// 掉落物走 n 刻（只做重力、落在传送带面上 / 石头上、碰传送带、摩擦）。
fn ride(s: &mut Sim, drops: &mut [Drop], n: usize) {
    for t in 0..n {
        for d in drops.iter_mut() {
            let Some(st) = d.stack.filter(|x| x.count > 0) else { continue };
            d.delta.y -= 0.04;
            let old_y = d.pos.y;
            d.pos += d.delta;
            let c = d.pos.floor().as_ivec3();
            let floor = if sim::tech::conveyor::conv(s.map.block(c)).is_some() { c.y as f64 + 0.125 } else if s.map.block(c - IVec3::Y) != AIR { c.y as f64 } else { f64::MIN };
            let ground = d.pos.y <= floor;
            if ground {
                d.pos.y = floor;
                d.delta.y = 0.0;
            }
            let lo = (d.pos - DVec3::new(0.125, 0.0, 0.125)).floor().as_ivec3();
            let hi = (d.pos + DVec3::new(0.125, 0.25, 0.125)).floor().as_ivec3();
            let mut split = std::mem::take(&mut d.split);
            let mut b = sim::tech::conveyor::Body { id: d.id, pos: d.pos, old_y, delta: d.delta, width: 0.25, height: 0.25, player: false, living: false, shift: false, flying: false, on_ground: ground, fall: 0.0, tick_count: t as u32 + 5, stack: Some(st), age: d.age, pickup_delay: 0, no_magnet: false, split: &mut split, chute: (None, 0, 0) };
            s.edit(|e| {
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            e.conveyor_collide(IVec3::new(x, y, z), &mut b);
                        }
                    }
                }
            });
            (d.pos, d.delta, d.stack, d.age) = (b.pos, b.delta, b.stack, b.age + 1);
            d.split = split;
            let f = if ground { 0.6 * 0.98 } else { 0.98 };
            d.delta.x *= f;
            d.delta.y *= 0.98;
            d.delta.z *= f;
        }
        s.tick(1);
    }
}

fn chest_count(s: &Sim, p: IVec3) -> u32 {
    s.lv.entities.get(&p).map_or(0, |b| b.items.iter().flatten().map(|x| x.count as u32).sum())
}

/// 朝东的普通传送带把东西送进前面的箱子。
#[test]
fn conveyor_feeds_chest() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 10, 0);
    // 站在西边朝东（yaw -90）点地面：点上面按象限，点在东半边 → 朝东
    let u = Use { pos: p - IVec3::Y, face: 2, point: DVec3::new(0.9, 10.0, 0.5), inside: false, yaw: -90.0, pitch: 0.0, shift: false };
    let far = sim::collide::Aabb::new(DVec3::new(100.0, 30.0, 100.0), DVec3::new(100.5, 31.0, 100.5));
    let item = reg().default_of("conveyor_basic").unwrap();
    assert!(s.edit(|e| e.place(item, u, &far)).is_some());
    assert_eq!(reg().get(s.map.block(p), "facing"), Some("east"));
    s.map.0.borrow_mut().insert(p + IVec3::X, reg().default_of("chest").unwrap());
    s.edit(|e| {
        e.entity(p + IVec3::X);
    });
    let mut d = [Drop { pos: DVec3::new(0.3, 10.125, 0.3), delta: DVec3::ZERO, stack: Stack::named("iron_ingot", 5), split: vec![], id: 1, age: 0 }];
    ride(&mut s, &mut d, 40);
    assert_eq!(chest_count(&s, p + IVec3::X), 5, "{:?} {:?}", d[0].pos, d[0].stack);
    // 别的方块（漏斗）往传送带里放：没堵就扔一个掉落物在中间
    s.lv.events.clear();
    let left = s.edit(|e| e.put_into(p, 2, Stack::named("stone", 3).unwrap()));
    assert!(left.is_none());
    assert!(s.lv.events.iter().any(|e| matches!(e, sim::level::Event::Throw { stack, .. } if stack.count == 3)));
}

/// 抽取带：从背后的箱子每 20 刻抽一个出来；螺丝刀改成一次 4 个；有红石信号就停。
#[test]
fn extract_conveyor_pulls() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 10, 0);
    // 点西边箱子的东面 → 朝东（点侧面朝里 = opposite(face)）：先放箱子
    s.map.0.borrow_mut().insert(p - IVec3::X, reg().default_of("chest").unwrap());
    s.edit(|e| {
        e.entity(p - IVec3::X).items[0] = Stack::named("cobblestone", 20);
    });
    s.map.0.borrow_mut().insert(p + IVec3::X, STONE);
    assert!(put(&mut s, "conveyor_extract", p + IVec3::X, 1, 0.0));
    assert_eq!(reg().get(s.map.block(p), "facing"), Some("east"));
    s.lv.events.clear();
    s.tick(45);
    let n = |s: &Sim| s.lv.events.iter().filter(|e| matches!(e, sim::level::Event::Throw { .. })).count();
    assert!(n(&s) >= 2, "抽了 {}", n(&s));
    assert_eq!(chest_count(&s, p - IVec3::X), 20 - n(&s) as u32);
    let mut sd = Stack::named("screwdriver", 1);
    click_with(&mut s, p, &mut sd, false);
    assert_eq!(s.lv.entities[&p].tech.as_ref().unwrap().v[5], 1);
    click_with(&mut s, p, &mut sd, false);
    s.lv.events.clear();
    let before = chest_count(&s, p - IVec3::X);
    s.tick(21);
    assert_eq!(before - chest_count(&s, p - IVec3::X), 4);
    // 红石块挨着：停
    s.map.0.borrow_mut().insert(p + IVec3::Z, reg().default_of("redstone_block").unwrap());
    s.edit(|e| e.conveyor_neighbor(p));
    let before = chest_count(&s, p - IVec3::X);
    s.tick(45);
    assert_eq!(chest_count(&s, p - IVec3::X), before);
}

/// 分流带：一个往左、下一个往右。
#[test]
fn splitter_alternates() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 10, 0);
    s.map.0.borrow_mut().insert(p + IVec3::Z, STONE);
    assert!(put(&mut s, "conveyor_splitter", p + IVec3::Z, 5, 0.0));
    assert_eq!(reg().get(s.map.block(p), "facing"), Some("south"));
    let mut d = [
        Drop { pos: DVec3::new(0.5, 10.125, 0.2), delta: DVec3::ZERO, stack: Stack::named("iron_ingot", 1), split: vec![], id: 1, age: 0 },
        Drop { pos: DVec3::new(0.5, 10.125, 0.2), delta: DVec3::ZERO, stack: None, split: vec![], id: 2, age: 0 },
    ];
    ride(&mut s, &mut d, 30);
    d[1].stack = Stack::named("gold_ingot", 1);
    ride(&mut s, &mut d, 30);
    let (a, b) = (d[0].pos.x, d[1].pos.x);
    assert!((a - 0.5) * (b - 0.5) < 0.0, "两个往两边：{a} {b}");
}

/// 溜槽：东西落到底送进下面的箱子；东边有往西送的传送带，那面不画墙；锤子潜行变斜的。
#[test]
fn chute_feeds_down() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 11, 0);
    s.map.0.borrow_mut().insert(p - IVec3::Y, reg().default_of("chest").unwrap());
    s.edit(|e| {
        e.entity(p - IVec3::Y);
    });
    assert!(put(&mut s, "chute_iron", p - IVec3::Y, 2, 0.0));
    assert_eq!(reg().get(s.map.block(p), "north"), Some("true"));
    // 东边一条朝西的传送带（站在东边朝西点它下面的方块）
    s.map.0.borrow_mut().insert(p + IVec3::X - IVec3::Y, STONE);
    let u = Use { pos: p + IVec3::X - IVec3::Y, face: 2, point: DVec3::new(1.1, 11.0, 0.5), inside: false, yaw: 90.0, pitch: 0.0, shift: false };
    let far = sim::collide::Aabb::new(DVec3::new(100.0, 30.0, 100.0), DVec3::new(100.5, 31.0, 100.5));
    let item = reg().default_of("conveyor_basic").unwrap();
    assert!(s.edit(|e| e.place(item, u, &far)).is_some());
    assert_eq!(reg().get(s.map.block(p + IVec3::X), "facing"), Some("west"));
    assert_eq!(reg().get(s.map.block(p), "east"), Some("false"), "往里送的那面开口");
    assert_eq!(reg().get(s.map.block(p), "west"), Some("true"));
    // 掉落物落到溜槽底
    let mut split = vec![];
    let mut b = sim::tech::conveyor::Body { id: 7, pos: DVec3::new(0.5, 11.05, 0.5), old_y: 11.2, delta: DVec3::new(0.0, -0.2, 0.0), width: 0.25, height: 0.25, player: false, living: false, shift: false, flying: false, on_ground: false, fall: 0.0, tick_count: 9, stack: Stack::named("iron_ingot", 3), age: 0, pickup_delay: 0, no_magnet: false, split: &mut split, chute: (None, 0, 0) };
    s.edit(|e| e.conveyor_collide(p, &mut b));
    assert_eq!(b.stack.map_or(0, |x| x.count), 0);
    assert_eq!(chest_count(&s, p - IVec3::Y), 3);
    // 漏斗之类往溜槽里放：中间扔一个
    s.lv.events.clear();
    assert!(s.edit(|e| e.put_into(p, 2, Stack::named("stone", 2).unwrap())).is_none());
    assert!(s.lv.events.iter().any(|e| matches!(e, sim::level::Event::Throw { .. })));
    // 潜行锤子：变斜
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: true };
    let mut held = Stack::named("hammer", 1);
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: true, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_item_on(&u, &mut h)
    });
    assert_eq!(reg().get(s.map.block(p), "diagonal"), Some("true"));
}

fn tank_of(s: &Sim, p: IVec3) -> i32 {
    s.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()).map_or(0, |t| t.amount)
}

/// 木桶（底面出）→ 两根管子 → 下面的木桶（顶面进）：不加压每刻 50。
#[test]
fn barrel_pipes_barrel() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let b = IVec3::new(0, 10, 0);
    assert!(put(&mut s, "wooden_barrel", b - IVec3::Y, 2, 0.0));
    assert!(put(&mut s, "fluid_pipe", b, 2, 0.0));
    assert!(put(&mut s, "fluid_pipe", b + IVec3::Y, 0, 0.0));
    assert!(put(&mut s, "wooden_barrel", b + IVec3::new(1, 1, 0), 2, 0.0));
    let a = b + IVec3::new(1, 2, 0);
    let p0 = b + IVec3::Y;
    let p1 = b + IVec3::new(1, 1, 0);
    assert_eq!(reg().get(s.map.block(p0), "down"), Some("flange"), "{:?}", reg().state(s.map.block(p0)));
    assert_eq!(reg().get(s.map.block(p0), "east"), Some("flange"));
    assert_eq!(reg().get(s.map.block(p0), "up"), Some("none"));
    assert_eq!(reg().get(s.map.block(p1), "up"), Some("flange"));
    s.edit(|e| {
        let t = e.tech(a);
        t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::water(), amount: 5000 }];
    });
    s.tick(20);
    assert_eq!(tank_of(&s, b), 1000);
    assert_eq!(tank_of(&s, a), 4000);
    // 锤子点管子中间：点的那面关掉；点东边接头：东面断开
    assert!(s.hammer(p0, 0));
    assert_eq!(reg().get(s.map.block(p0), "east"), Some("none"));
    assert_eq!(reg().get(s.map.block(p1), "west"), Some("none"));
    s.tick(5);
    assert_eq!(tank_of(&s, b), 1000);
}

/// 泵：下面的金属桶（顶面改成出，红石锁住不自己推）抽上来，东面出到管道、再进旁边木桶；要红石信号。
#[test]
fn pump_moves_fluid() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let c = IVec3::new(0, 10, 0);
    assert!(put(&mut s, "metal_barrel", c - IVec3::Y, 2, 0.0));
    s.map.0.borrow_mut().insert(c - IVec3::X, reg().default_of("redstone_block").unwrap());
    assert!(s.hammer(c, 2));
    assert_eq!(reg().get(s.map.block(c), "up"), Some("out"));
    assert!(put(&mut s, "fluid_pump", c, 2, 0.0));
    let pump = c + IVec3::Y;
    assert!(reg().get(s.map.block(pump + IVec3::Y), "multiblockslave") == Some("true"));
    assert!(s.hammer(pump, 0));
    assert_eq!(reg().get(s.map.block(pump), "east"), Some("in"), "{:?}", reg().state(s.map.block(pump)));
    assert!(s.hammer(pump, 0));
    assert_eq!(reg().get(s.map.block(pump), "east"), Some("out"));
    let d = IVec3::new(1, 10, 0);
    assert!(put(&mut s, "wooden_barrel", d - IVec3::Y, 2, 0.0));
    assert!(put(&mut s, "fluid_pipe", d, 2, 0.0));
    s.edit(|e| {
        e.tech(c).tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::water(), amount: 5000 }];
    });
    s.tick(10);
    assert_eq!(tank_of(&s, d), 0, "没红石不动");
    s.map.0.borrow_mut().insert(pump - IVec3::X, reg().default_of("redstone_block").unwrap());
    s.edit(|e| e.lv.mark(pump));
    s.tick(10);
    assert!(tank_of(&s, d) >= 400, "{}", tank_of(&s, d));
}

/// 分拣器：北面过滤铁锭 → 铁全进北边箱子；煤没过滤认，分到东西两个没设过滤的箱子。漏斗从上面送。
#[test]
fn sorter_routes_items() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let c = IVec3::new(0, 10, 0);
    let chest = reg().default_of("chest").unwrap();
    let hop = reg().default_of("hopper").unwrap();
    let sorter = reg().default_of("sorter").unwrap();
    s.edit(|e| {
        e.set(c, sorter);
        e.set(c + IVec3::Y, hop);
        e.entity(c + IVec3::Y).items[0] = Stack::named("iron_ingot", 4);
        e.entity(c + IVec3::Y).items[1] = Stack::named("coal", 4);
        e.set(c - IVec3::Z, chest);
        e.set(c + IVec3::X, chest);
        e.set(c - IVec3::X, chest);
        // 原版面序 DOWN UP N S W E：北 = 2，过滤格 16..24
        e.entity(c).items[16] = Stack::named("iron_ingot", 1);
    });
    s.tick(200);
    let names = |s: &Sim, p: IVec3| s.lv.entities.get(&p).map_or(vec![], |b| b.items.iter().flatten().map(|x| (x.name(), x.count)).collect::<Vec<_>>());
    assert_eq!(names(&s, c - IVec3::Z), vec![("iron_ingot", 4)]);
    let coal = chest_count(&s, c + IVec3::X) + chest_count(&s, c - IVec3::X);
    assert_eq!(coal, 4, "{:?} {:?}", names(&s, c + IVec3::X), names(&s, c - IVec3::X));
    // 过滤格不能被漏斗当货抽走
    assert_eq!(s.lv.entities[&c].items[16].map(|x| x.count), Some(1));
}

/// 流体分拣器：上面木桶往下推水；下面那面过滤岩浆 → 不进下面的桶；改成水 → 进。
#[test]
fn fluid_sorter_filters() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let c = IVec3::new(0, 10, 0);
    let barrel = reg().default_of("wooden_barrel").unwrap();
    s.edit(|e| {
        e.set(c, reg().default_of("fluid_sorter").unwrap());
        e.set(c + IVec3::Y, barrel);
        e.set(c - IVec3::Y, barrel);
        e.tech(c + IVec3::Y).tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::water(), amount: 5000 }];
        e.fsorter_set(c, 0, 0, sim::tech::fluid::fluid("lava"));
    });
    s.tick(5);
    assert_eq!(tank_of(&s, c - IVec3::Y), 0);
    s.edit(|e| e.fsorter_set(c, 0, 0, sim::tech::fluid::water()));
    s.tick(5);
    assert!(tank_of(&s, c - IVec3::Y) > 0);
    assert_eq!(tank_of(&s, c - IVec3::Y) + tank_of(&s, c + IVec3::Y), 5000);
}

/// 计量分配器（全部模式）：过滤 4 铁锭 + 2 煤；背面漏斗送 8 铁 2 煤 → 正面箱子只拿到一批（4 铁 2 煤），缓冲里剩 4 铁。
#[test]
fn batcher_sends_batches() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let c = IVec3::new(0, 10, 0);
    let r = reg();
    s.edit(|e| {
        e.set(c, r.with(r.default_of("item_batcher").unwrap(), "facing", "east"));
        e.set(c - IVec3::X, r.with(r.default_of("hopper").unwrap(), "facing", "east"));
        e.entity(c - IVec3::X).items[0] = Stack::named("iron_ingot", 8);
        e.entity(c - IVec3::X).items[1] = Stack::named("coal", 2);
        e.set(c + IVec3::X, r.default_of("chest").unwrap());
        e.entity(c).items[0] = Stack::named("iron_ingot", 4);
        e.entity(c).items[1] = Stack::named("coal", 2);
    });
    s.tick(200);
    let names = |s: &Sim, p: IVec3| s.lv.entities.get(&p).map_or(vec![], |b| b.items.iter().flatten().map(|x| (x.name(), x.count)).collect::<Vec<_>>());
    let mut got = names(&s, c + IVec3::X);
    got.sort();
    assert_eq!(got, vec![("coal", 2), ("iron_ingot", 4)]);
    assert_eq!(s.lv.entities[&c].items[9].map(|x| x.count), Some(4));
    assert_eq!(s.lv.entities[&c].items[10], None);
}

/// 旋转台朝上：侧面来红石 → 上面的熔炉顺时针转 90°；潜行锤那面改成 180 后再来一次 → 转 180。
#[test]
fn turntable_rotates() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let c = IVec3::new(0, 10, 0);
    let r = reg();
    s.edit(|e| {
        e.set(c, r.with(r.default_of("turntable").unwrap(), "facing", "up"));
        e.set(c + IVec3::Y, r.with(r.default_of("furnace").unwrap(), "facing", "north"));
        e.set(c + IVec3::X, r.default_of("redstone_block").unwrap());
    });
    s.tick(2);
    assert_eq!(r.get(s.map.block(c + IVec3::Y), "facing"), Some("east"));
    s.edit(|e| {
        e.set(c + IVec3::X, world::AIR);
    });
    s.tick(2);
    // 潜行锤东面：东面改成 180
    s.edit(|e| assert!(e.turntable_rotation(c, 0) == 1));
    s.shift_hammer(c, 0);
    s.edit(|e| assert!(e.turntable_rotation(c, 0) == 2));
    s.edit(|e| e.set(c + IVec3::X, r.default_of("redstone_block").unwrap()));
    s.tick(2);
    assert_eq!(r.get(s.map.block(c + IVec3::Y), "facing"), Some("west"));
}

/// 笼灯：放在地上朝上；旁边有红石就亮，螺丝刀（潜行）反过来就灭。提灯放在地上朝上。
#[test]
fn cagelamp_and_lantern() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let g = IVec3::new(0, 9, 0);
    s.map.0.borrow_mut().insert(g, STONE);
    s.map.0.borrow_mut().insert(g + IVec3::new(2, 0, 0), STONE);
    assert!(put(&mut s, "ie_lantern", g + IVec3::new(2, 0, 0), 2, 0.0));
    assert_eq!(reg().get(s.map.block(g + IVec3::new(2, 1, 0)), "facing"), Some("up"));
    s.map.0.borrow_mut().insert(g + IVec3::new(1, 1, 0), reg().default_of("redstone_block").unwrap());
    assert!(put(&mut s, "cagelamp", g, 2, 0.0));
    let c = g + IVec3::Y;
    assert_eq!(reg().get(s.map.block(c), "facing"), Some("up"));
    assert_eq!(reg().get(s.map.block(c), "active"), Some("true"));
    s.edit(|e| e.light_screwdriver_pub(c, true));
    assert_eq!(reg().get(s.map.block(c), "active"), Some("false"));
}

/// 探照灯：有电、有红石就亮，沿光线放假光源；红石拿走就灭，假光源收掉。
#[test]
fn floodlight_places_fake_lights() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let g = IVec3::new(0, 9, 0);
    s.map.0.borrow_mut().insert(g, STONE);
    assert!(put(&mut s, "floodlight", g, 2, 0.0));
    let f = g + IVec3::Y;
    assert!(s.lv.entities.contains_key(&f));
    s.map.0.borrow_mut().insert(f + IVec3::X, reg().default_of("redstone_block").unwrap());
    let fakes = |s: &Sim| s.map.0.borrow().values().filter(|&&id| reg().block(id).name == "fake_light").count();
    for _ in 0..60 {
        s.edit(|e| e.tech(f).energy = 80);
        s.tick(1);
    }
    assert_eq!(reg().get(s.map.block(f), "active"), Some("true"));
    let n = fakes(&s);
    assert!(n > 5, "假光源只有 {n} 个");
    s.map.0.borrow_mut().insert(f + IVec3::X, world::AIR);
    s.edit(|e| e.lv.mark(f));
    for _ in 0..80 {
        s.tick(1);
    }
    assert_eq!(reg().get(s.map.block(f), "active"), Some("false"));
    assert_eq!(fakes(&s), 0);
}

/// 大麻：种子种在耕地上，骨粉催满后冒上半截；下半截挖掉上半截跟着掉。
#[test]
fn hemp_grows_two_tall() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let g = IVec3::new(0, 9, 0);
    s.map.0.borrow_mut().insert(g, reg().default_of("farmland").unwrap());
    assert!(put(&mut s, "seed", g, 2, 0.0));
    let h = g + IVec3::Y;
    assert_eq!(reg().block(s.map.block(h)).name, "hemp");
    for _ in 0..10 {
        s.edit(|e| e.bone_meal(h, 2));
    }
    assert_eq!(reg().get(s.map.block(h), "age"), Some("4"));
    let top = s.map.block(h + IVec3::Y);
    assert_eq!(reg().block(top).name, "hemp");
    assert_eq!(reg().get(top, "half"), Some("upper"));
    assert!(!s.edit(|e| e.bone_meal(h, 2)));
    s.edit(|e| e.set(h, AIR));
    s.tick(2);
    assert_eq!(s.map.block(h + IVec3::Y), AIR);
}

/// 大麻种子插花盆 → potted_hemp；空手拿出来还是种子。
#[test]
fn hemp_in_pot() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 10, 0);
    s.map.0.borrow_mut().insert(p, reg().default_of("flower_pot").unwrap());
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let mut held = Stack::named("seed", 1);
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h)
    });
    assert_eq!(reg().block(s.map.block(p)).name, "potted_hemp");
    let mut none = None;
    let give = s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut none, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h);
        h.give
    });
    assert_eq!(give.first().map(|g| g.name()), Some("seed"));
}

/// 杆子：放下长四格；顶格锤侧面伸横臂（垂直方向不能再伸），横臂下面有方块就往下接；拆掉任意一格整根没了。
#[test]
fn post_arms_and_removal() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let g = IVec3::new(0, 9, 0);
    assert!(put(&mut s, "treated_post", g, 2, 0.0));
    let p = g + IVec3::Y;
    for h in 0..4 {
        let id = s.map.block(p + IVec3::Y * h);
        assert_eq!(reg().block(id).name, "treated_post");
        assert_eq!(reg().get(id, "post_slave"), Some(["0", "1", "2", "3"][h as usize]));
    }
    let top = p + IVec3::Y * 3;
    // 东面（+x）伸臂
    assert!(s.hammer(top, 0));
    let arm = s.map.block(top + IVec3::X);
    assert_eq!(reg().get(arm, "horizontal_offset"), Some("east"));
    assert_eq!(reg().get(s.map.block(top), "east"), Some("up"));
    // 南面垂直，不行
    s.hammer(top, 4);
    assert_eq!(s.map.block(top + IVec3::Z), AIR);
    // 横臂下面放石头 → 往下接
    s.edit(|e| e.set(top + IVec3::X - IVec3::Y, STONE));
    assert_eq!(reg().get(s.map.block(top + IVec3::X), "east"), Some("down"));
    assert_eq!(reg().get(s.map.block(top), "east"), Some("down"));
    // 第 1 格西面放根横着的末地烛（贴着杆子那面、居中）→ 连上
    let rod = reg().with(reg().default_of("end_rod").unwrap(), "facing", "east");
    s.edit(|e| e.set(p + IVec3::Y - IVec3::X, rod));
    assert_eq!(reg().get(s.map.block(p + IVec3::Y), "west"), Some("up"));
    // 拆中间一格：整根带横臂都没了
    s.edit(|e| e.set(p + IVec3::Y * 2, AIR));
    for h in 0..4 {
        assert_eq!(s.map.block(p + IVec3::Y * h), AIR);
    }
    assert_eq!(s.map.block(top + IVec3::X), AIR);
}

/// 栈道：潜行锤子点北半边开北栏杆、再点关上；钢栈道拿红染料点一下变红。
#[test]
fn catwalk_railings_and_dye() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 10, 0);
    s.map.0.borrow_mut().insert(p, reg().default_of("steel_catwalk").unwrap());
    let click = |s: &mut Sim, at: DVec3| {
        let u = Use { pos: p, face: 2, point: at, inside: false, yaw: 0.0, pitch: 0.0, shift: true };
        let mut held = Stack::named("hammer", 1);
        s.edit(|e| {
            let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: true, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            e.use_item_on(&u, &mut h)
        });
    };
    click(&mut s, p.as_dvec3() + DVec3::new(0.5, 0.125, 0.1));
    assert_eq!(reg().get(s.map.block(p), "north"), Some("true"));
    assert!(reg().collision(s.map.block(p)).iter().any(|b| b[4] > 1.5));
    click(&mut s, p.as_dvec3() + DVec3::new(0.5, 0.125, 0.1));
    assert_eq!(reg().get(s.map.block(p), "north"), Some("false"));
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let mut held = Stack::named("red_dye", 1);
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h)
    });
    assert_eq!(reg().get(s.map.block(p), "dye"), Some("red"));
    assert!(held.is_some());
    // 楼梯朝玩家面朝的方向（yaw 0 = 朝南）
    let g = IVec3::new(5, 9, 0);
    s.map.0.borrow_mut().insert(g, STONE);
    assert!(put(&mut s, "steel_catwalk_stairs", g, 2, 0.0));
    assert_eq!(reg().get(s.map.block(g + IVec3::Y), "facing"), Some("south"));
}

/// 斜坡：朝北连放三块连成一条（3_0 / 3_1 / 3_2，碰撞箱越往北越高）；拆掉中间那块，两头各成一条。
#[test]
fn slopes_join_and_split() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    for z in -3..=1 {
        s.map.0.borrow_mut().insert(IVec3::new(0, 9, z), STONE);
    }
    for z in [0, -1, -2] {
        assert!(put(&mut s, "steel_slope", IVec3::new(0, 9, z), 2, 180.0));
        s.tick(1);
    }
    let at = |s: &Sim, z: i32| reg().get(s.map.block(IVec3::new(0, 10, z)), "slope").unwrap();
    assert_eq!((at(&s, 0), at(&s, -1), at(&s, -2)), ("3_0", "3_1", "3_2"));
    assert_eq!(reg().get(s.map.block(IVec3::new(0, 10, 0)), "facing"), Some("north"));
    let top = |s: &Sim, z: i32| reg().collision(s.map.block(IVec3::new(0, 10, z))).iter().map(|b| b[4]).fold(0.0f32, f32::max);
    assert!(top(&s, 0) < top(&s, -1) && top(&s, -1) < top(&s, -2));
    s.edit(|e| e.set(IVec3::new(0, 10, -1), AIR));
    s.tick(2);
    assert_eq!((at(&s, 0), at(&s, -2)), ("1_0", "1_0"));
}

/// 锯末：拿锯末点锯末顶面加一层，到 9 层为止；下面挖空就没了。
#[test]
fn sawdust_layers() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let g = IVec3::new(0, 9, 0);
    assert!(put(&mut s, "ie_sawdust", g, 2, 0.0));
    let p = g + IVec3::Y;
    for _ in 0..10 {
        put(&mut s, "ie_sawdust", p, 2, 0.0);
    }
    assert_eq!(reg().get(s.map.block(p), "layers"), Some("9"));
    assert_eq!(reg().block(s.map.block(p + IVec3::Y)).name, "ie_sawdust");
    assert_eq!(reg().block(reg().default_of("ie_sawdust").unwrap()).ignite, 60);
    s.edit(|e| e.set(g, AIR));
    s.tick(2);
    assert_eq!(s.map.block(p), AIR);
}

/// 机器接口：贴着榨汁机的红石口，物品输入（比较器）→ 橙、电满 → 红；捆绑网里白色那一路从背面给强信号。
#[test]
fn machine_interface_reads_squeezer() {
    use sim::tech::mif::Config;
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("squeezer"), false, 0);
    let m = find_master(&s, &cells);
    let mi = IVec3::new(2, 21, 3);
    let id = reg().with(reg().default_of("machine_interface").unwrap(), "facing", "north");
    s.edit(|e| {
        e.set(mi, id);
        e.tech(m).energy = 16000;
        let be = e.entity(m);
        be.items.resize(11, None);
        be.items[0] = Stack::named("dirt", 32);
        e.mif_config(mi, 0, Some(Config { check: 1, option: 0, color: 1 }));
        e.mif_config(mi, 1, Some(Config { check: 4, option: 5, color: 14 }));
        e.mif_config(mi, 2, Some(Config { check: 9, option: 0, color: 3 }));
    });
    s.tick(2);
    let t = s.lv.entities[&mi].tech.clone().unwrap();
    assert_eq!(t.v[4], 4, "认出榨汁机");
    assert_eq!(&t.ext[..16], &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0], "{:?}", t.ext);
    // 删掉第一条
    s.edit(|e| e.mif_config(mi, 0, None));
    s.tick(1);
    assert_eq!(s.lv.entities[&mi].tech.as_ref().unwrap().ext.len(), 18);
    // 白色那一路 → 从正面给机器红石口强信号 → 榨汁机停（RedstoneControl）
    let seeds = |s: &mut Sim, n: u8| s.lv.entities.get_mut(&m).unwrap().items[0] = Stack::named("beetroot_seeds", n);
    seeds(&mut s, 3);
    s.edit(|e| e.mif_change(mi, std::array::from_fn(|i| if i == 0 { 15 } else { 0 })));
    for _ in 0..100 {
        s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 16000;
        s.tick(1);
    }
    assert_eq!(s.lv.entities[&m].items[0].map(|x| x.count), Some(3), "有信号还在榨");
    s.edit(|e| e.mif_change(mi, [0; 16]));
    for _ in 0..100 {
        s.lv.entities.get_mut(&m).unwrap().tech.as_mut().unwrap().energy = 16000;
        s.tick(1);
    }
    assert_ne!(s.lv.entities[&m].items[0].map(|x| x.count), Some(3), "没信号也不榨");
    // 拆了机器：设置清空
    s.map.0.borrow_mut().insert(IVec3::new(2, 21, 2), STONE);
    s.tick(1);
    let t = s.lv.entities[&mi].tech.clone().unwrap();
    assert_eq!((t.v[4], t.ext.len()), (0, 16));
}

/// 园艺玻璃罩：放下占三格；土 + 小麦种子 + 水 + 电 → 640 刻出两个小麦（25% 多一颗种子）；后面上一格的箱子收走；拆一格整个没了。
#[test]
fn cloche_grows_wheat() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    s.map.0.borrow_mut().insert(p - IVec3::Y, STONE);
    assert!(put(&mut s, "cloche", p - IVec3::Y, 2, 0.0));
    for i in 0..3 {
        assert_eq!(reg().get(s.map.block(p + IVec3::Y * i), "part"), Some(&*i.to_string()), "第 {i} 格");
    }
    let f = sim::place::facing_of(s.map.block(p));
    // 后面上一格放个箱子
    let chest = p + IVec3::Y + sim::place::vec(world::blocks::opposite(f));
    s.map.0.borrow_mut().insert(chest, reg().default_of("chest").unwrap());
    s.edit(|e| {
        let be = e.entity(p);
        be.items = vec![Stack::named("dirt", 1), Stack::named("wheat_seeds", 1), Stack::named("bone_meal", 4), None, None, None, None];
        let t = e.tech(p);
        t.energy = 16000;
        t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::water(), amount: 4000 }];
    });
    for _ in 0..520 {
        s.lv.entities.get_mut(&p).unwrap().tech.as_mut().unwrap().energy = 16000;
        s.tick(1);
    }
    let t = s.lv.entities[&p].tech.clone().unwrap();
    // 骨粉 1.3：640 / 1.3 ≈ 493 刻长够
    assert_eq!(t.tanks[0].amount, 3750, "喝了一口水");
    assert_eq!(s.lv.entities[&p].items[2].map(|x| x.count), Some(3), "吃了一个骨粉");
    let got: u32 = s.lv.entities.get(&chest).map_or(0, |b| b.items.iter().flatten().filter(|x| x.name() == "wheat").map(|x| x.count as u32).sum());
    let inside: u32 = s.lv.entities[&p].items[3..].iter().flatten().filter(|x| x.name() == "wheat").map(|x| x.count as u32).sum();
    assert_eq!(got + inside, 2, "小麦 {:?}", s.lv.entities[&p].items);
    assert!(got > 0, "箱子没收到");
    // 有红石信号就停
    s.map.0.borrow_mut().insert(p + IVec3::X, reg().default_of("redstone_block").unwrap());
    let g0 = s.lv.entities[&p].tech.as_ref().unwrap().v[0];
    s.tick(10);
    assert_eq!(s.lv.entities[&p].tech.as_ref().unwrap().v[0], g0);
    // 拆中间那格
    s.edit(|e| e.set(p + IVec3::Y, world::AIR));
    assert_eq!(s.map.block(p), world::AIR);
    assert_eq!(s.map.block(p + IVec3::Y * 2), world::AIR);
}

/// 筒仓的比较器（LayeredComparatorOutput.makeForSiloLike）：每层一圈按这层装了多少，主方块按总量。
#[test]
fn silo_layered_comparator() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("silo"), false, 0);
    let m = find_master(&s, &cells);
    let id = s.map.block(m);
    // 贴着第 l 层那圈 (x,l,1) 的外面放一个比较器，输入对着它（两个放在两边，不叠在一起）
    let place_cmp = |s: &mut Sim, l: i32, x: i32| {
        let (ring, at) = s.edit(|e| (e.mb_abs(m, id, IVec3::new(x, l, 1)).unwrap(), e.mb_abs(m, id, IVec3::new(if x == 0 { -1 } else { 3 }, l, 1)).unwrap()));
        let d = ring - at;
        let f = match (d.x, d.z) {
            (1, _) => "east",
            (-1, _) => "west",
            (_, 1) => "south",
            _ => "north",
        };
        let c = reg().with(reg().default_of("comparator").unwrap(), "facing", f);
        s.edit(|e| {
            e.set(at - IVec3::Y, STONE);
            e.set(at, c);
        });
        at
    };
    let lo = place_cmp(&mut s, 2, 0);
    let hi = place_cmp(&mut s, 3, 2);
    s.edit(|e| {
        e.tech(m).v[0] = sim::tech::storage::SILO_MAX / 2;
    });
    s.tick(10);
    let powered = |s: &Sim, p: IVec3| reg().is(s.map.block(p), "powered", "true");
    assert!(powered(&s, lo), "第 2 层满了");
    assert!(!powered(&s, hi), "第 3 层还空");
    s.edit(|e| e.tech(m).v[0] = sim::tech::storage::SILO_MAX);
    s.tick(10);
    assert!(powered(&s, hi), "装满了第 3 层也有");
}

/// 多方块各格的形状（IE *Shapes.java）：朝向、镜像后跟模板坐标换算出来的一致。
#[test]
fn multiblock_part_shapes() {
    // (多方块, 模板里的格子, 那格的一个盒子（模板坐标、格内）)
    let cases: [(&str, IVec3, [f64; 6]); 4] = [
        ("metal_press", IVec3::new(0, 1, 0), [0.0, 0.0, 0.0, 1.0, 0.125, 1.0]),
        ("arc_furnace", IVec3::new(0, 1, 4), [0.0, 0.0, 0.5, 1.0, 1.0, 1.0]),
        ("auto_workbench", IVec3::new(2, 1, 0), [0.0, 0.0, 0.25, 0.875, 0.3125, 1.0]),
        ("ie_crusher", IVec3::new(0, 1, 2), [0.0, 0.0, 0.5, 1.0, 1.0, 1.0]),
    ];
    for (name, pos, b) in cases {
        for mirror in [false, true] {
            for q in 0..4 {
                let mut s = Sim { map: Map::default(), lv: Level::new(1) };
                let cells = build(&mut s, index(name), mirror, q);
                let m = find_master(&s, &cells);
                let id = s.map.block(m);
                let (cell, a, c) = s.edit(|e| {
                    let f = |v: [f64; 3]| e.mb_abs_f(m, id, DVec3::from(v) + pos.as_dvec3()).unwrap();
                    (e.mb_abs(m, id, pos).unwrap(), f([b[0], b[1], b[2]]), f([b[3], b[4], b[5]]))
                });
                let (lo, hi) = (a.min(c) - cell.as_dvec3(), a.max(c) - cell.as_dvec3());
                let want = [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].map(|v| v as f32);
                let got = reg().collision(s.map.block(cell));
                assert!(
                    got.iter().any(|g| g.iter().zip(want.iter()).all(|(x, y)| (x - y).abs() < 1e-4)),
                    "{name} {pos} 镜像={mirror} 转{q}：要 {want:?}，实际 {got:?}"
                );
            }
        }
    }
}

/// 沉浸原油：找一列底下有油藏的。
fn reservoir_column(lv: &mut Level) -> (i32, i32, usize) {
    for z in (-3000..3000).step_by(5) {
        for x in (-3000..3000).step_by(5) {
            if lv.res_value(x, z) > 0.4
                && let Some(i) = lv.reservoir_at(x, z)
            {
                return (x, z, i);
            }
        }
    }
    panic!("附近没有油藏");
}

/// 钻井架：先用混凝土打实体管段，再用水打到底；打完油藏有压力就喷（没东西接），储量变少。
#[test]
fn derrick_drills_well() {
    use sim::tech::fluid::{Fs, fluid};
    let mut s = Sim { map: Map::default(), lv: Level::new(12345) };
    let (x, z, r) = reservoir_column(&mut s.lv);
    let origin = IVec3::new(x - 2, 70, z - 2);
    let cells = build_at(&mut s, index("derrick"), false, 0, origin);
    let m = find_master(&s, &cells);
    assert_eq!((m.x, m.z), (x, z));
    s.map.0.borrow_mut().insert(IVec3::new(x, 0, z), world::BEDROCK);
    let full = s.lv.reservoirs[r].amount;
    s.tick(1);
    s.edit(|e| e.entity(m).items[0] = Stack::named("fluid_pipe", 64));
    let fin = IVec3::new(m.x, m.y, m.z) + IVec3::new(0, 0, 2);
    let concrete = fluid("immersiveengineering:concrete");
    let mut done = false;
    for _ in 0..6000 {
        let well = IVec3::new(x, 0, z);
        s.edit(|e| {
            e.tech(m).energy = 16000;
            // 入口灌：先混凝土，不收了就灌水
            let side = 2; // 南面（模板 +Z）
            let _ = fin;
            let _ = side;
            if e.derrick_fill(m, Fs::new(concrete, 1000), true) == 0 {
                e.derrick_fill(m, Fs::new(sim::tech::fluid::water(), 1000), true);
            }
            if e.entity(m).items[0].is_none() {
                e.entity(m).items[0] = Stack::named("fluid_pipe", 64);
            }
        });
        s.tick(1);
        if let Some(t) = s.lv.entities.get(&well).and_then(|b| b.tech.as_ref())
            && t.v[3] & 1 != 0
        {
            done = true;
            break;
        }
    }
    assert!(done, "没钻完");
    assert_eq!(reg().block(s.map.block(IVec3::new(x, 0, z))).name, "well");
    assert_eq!(reg().block(s.map.block(IVec3::new(x, 30, z))).name, "well_pipe");
    s.tick(20);
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    assert!(t.v[1] & 2 != 0, "没东西接就喷");
    assert!(s.lv.reservoirs[r].amount < full);
}

/// 抽油机：油藏没压力了，抽油机从井管下面的油井抽，往东边的桶里灌。
#[test]
fn pumpjack_pumps() {
    let mut s = Sim { map: Map::default(), lv: Level::new(12345) };
    let (x, z, r) = reservoir_column(&mut s.lv);
    let cap = s.lv.reservoirs[r].capacity;
    s.lv.reservoirs[r].amount = cap / 2 - 1000;
    let well = IVec3::new(x, 0, z);
    let origin = IVec3::new(x - 1, 70, z);
    s.edit(|e| {
        e.set(well, reg().default_of("well").unwrap());
        let t = e.tech(well);
        t.v[1] = 384;
        t.v[3] = 1 | 2;
        t.ext = vec![1, x, z];
        for y in 1..70 {
            e.set(IVec3::new(x, y, z), reg().default_of("well_pipe").unwrap());
        }
    });
    let cells = build_at(&mut s, index("pumpjack"), false, 0, origin);
    let m = find_master(&s, &cells);
    assert_eq!(m, IVec3::new(x, 70, z));
    // 东口外接一根管子，管子下面是桶（桶顶进）
    let pipe = origin + IVec3::new(3, 0, 2);
    let barrel = pipe - IVec3::Y;
    s.map.0.borrow_mut().insert(barrel - IVec3::Y, world::STONE);
    s.edit(|e| {
        e.set(barrel, reg().default_of("metal_barrel").unwrap());
        let pp = reg().default_of("fluid_pipe").unwrap();
        e.set(pipe, pp);
        e.ie_placed(pipe, pp);
    });
    let before = s.lv.reservoirs[r].amount;
    for _ in 0..40 {
        s.edit(|e| e.tech(m).energy = 16000);
        s.tick(1);
    }
    let got = s.lv.entities.get(&barrel).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.tanks.first().map_or(0, |k| k.amount));
    assert!(got > 0, "桶里没东西");
    assert_eq!(before - s.lv.reservoirs[r].amount, got as i64);
}

/// 地震勘测仪：装霰弹、空手开一枪，掉一张勘测结果，壳留在里面。
#[test]
fn seismic_survey_fires() {
    let mut s = Sim { map: Map::default(), lv: Level::new(12345) };
    let p = IVec3::new(0, 20, 0);
    let b = reg().default_of("seismic_survey").unwrap();
    s.edit(|e| {
        e.set(p, b);
        e.ie_placed(p, b);
    });
    assert_eq!(reg().get(s.map.block(p + IVec3::Y * 2), "slave"), Some("true"));
    let mut held = Stack::named("bullet_buckshot", 3);
    click_with(&mut s, p + IVec3::Y, &mut held, false);
    assert_eq!(held.map(|s| s.count), Some(2));
    let mut none = None;
    let u = Use { pos: p, face: 2, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let give = s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut none, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h);
        h.give
    });
    assert_eq!(give.len(), 1);
    assert_eq!(give[0].name(), "survey_result");
    assert!(matches!(sim::tech::item_data(give[0].tag), Some(sim::tech::ItemData::Survey(_))));
    assert_eq!(s.lv.entities[&p].items[0].map(|s| s.name()), Some("empty_shell"));
}

fn thrown(s: &Sim, name: &str) -> u32 {
    s.lv.events.iter().filter_map(|e| match e {
        sim::level::Event::Throw { stack, .. } if stack.name() == name => Some(stack.count as u32),
        _ => None,
    }).sum()
}

/// 蒸馏塔：原油每刻 60 → 石脑油 15、煤油 20、含硫柴油 30、润滑油 10；新的液体插在最前面，取的是最后一种。
#[test]
fn distillation_tower_splits_crude() {
    use sim::tech::fluid::{Tank, fluid, fluid_name};
    let mut s = Sim { map: Map::default(), lv: Level::new(3) };
    let cells = build(&mut s, index("distillation_tower"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|e| {
        e.tech(m).tanks = vec![Tank { fluid: fluid("immersivepetroleum:crudeoil"), amount: 600 }];
    });
    for _ in 0..12 {
        s.edit(|e| e.tech(m).energy = 16000);
        s.tick(1);
    }
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    assert_eq!(t.tanks[0].amount, 0, "{:?}", t.tanks);
    let got: Vec<(&str, i32)> = t.tanks[1..].iter().map(|k| (fluid_name(k.fluid), k.amount)).collect();
    assert_eq!(got, vec![("immersivepetroleum:lubricant", 100), ("immersivepetroleum:diesel_sulfur", 300), ("immersivepetroleum:kerosene", 200), ("immersivepetroleum:naphtha", 150)]);
    // 产物口抽的是最后一种
    let f = s.edit(|e| {
        let id = e.get(m);
        let q = e.mb_abs(m, id, IVec3::new(1, 0, 3)).unwrap();
        let side = e.mb_dir(m, id, IVec3::Z).unwrap();
        e.mb_fluid_drain(q, side, 1000, true)
    });
    assert_eq!((fluid_name(f.fluid), f.amount), ("immersivepetroleum:naphtha", 150));
}

/// 焦化装置：沥青 ×4 + 水 → 一个焦化室焦化两份，排残液 54 进产物罐，灌水，倒出石油焦 ×4。
#[test]
fn coker_cooks_bitumen() {
    use sim::tech::fluid::{Tank, fluid, fluid_name};
    let mut s = Sim { map: Map::default(), lv: Level::new(3) };
    let cells = build(&mut s, index("coker_unit"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|e| {
        e.mb_prepare(m, sim::tech::machine::Mb::Coker);
        e.entity(m).items[0] = Stack::named("bitumen", 4);
        e.tech(m).tanks[0] = Tank { fluid: fluid("minecraft:water"), amount: 4000 };
    });
    for _ in 0..300 {
        s.edit(|e| e.tech(m).energy = 24000);
        s.tick(1);
    }
    let be = &s.lv.entities[&m];
    let t = be.tech.as_ref().unwrap();
    assert_eq!(be.items[0], None);
    assert_eq!((fluid_name(t.tanks[1].fluid), t.tanks[1].amount), ("immersivepetroleum:diesel_sulfur", 54), "{:?}", t.tanks);
    assert_eq!(t.tanks[0].amount, 4000 - 250, "灌了两份水");
    assert_eq!(thrown(&s, "petcoke"), 4);
    assert_eq!(sim::tech::refining::Chamber::load(&t.ext, 0).stage, sim::tech::refining::Stage::Standby);
    assert!(t.tanks[2].is_empty());
}

/// 加氢处理器：含硫柴油 1000 + 水 500 → 柴油 1000 + 硫粉 ×5（走 100 刻）。
#[test]
fn hydrotreater_desulfurizes() {
    use sim::tech::fluid::{Tank, fluid, fluid_name};
    let mut s = Sim { map: Map::default(), lv: Level::new(3) };
    let cells = build(&mut s, index("hydrotreater"), false, 0);
    let m = find_master(&s, &cells);
    s.edit(|e| {
        e.tech(m).tanks = vec![Tank { fluid: fluid("immersivepetroleum:diesel_sulfur"), amount: 1000 }, Tank { fluid: fluid("minecraft:water"), amount: 500 }, Tank::default()];
    });
    for _ in 0..105 {
        s.edit(|e| e.tech(m).energy = 8000);
        s.tick(1);
    }
    let t = s.lv.entities[&m].tech.as_ref().unwrap();
    assert_eq!((fluid_name(t.tanks[2].fluid), t.tanks[2].amount), ("immersivepetroleum:diesel", 1000), "{:?}", t.tanks);
    assert!(t.tanks[0].is_empty() && t.tanks[1].is_empty());
    assert_eq!(thrown(&s, "ie_dust_sulfur"), 5);
}

/// 储油罐：桶倒进去；锤子敲可调口换进出；比较器按层。
#[test]
fn oil_tank_ports() {
    let mut s = Sim { map: Map::default(), lv: Level::new(3) };
    let cells = build(&mut s, index("oiltank"), false, 0);
    let m = find_master(&s, &cells);
    let (a, side_a) = s.edit(|e| {
        let id = e.get(m);
        (e.mb_abs(m, id, IVec3::new(0, 1, 2)).unwrap(), e.mb_dir(m, id, IVec3::NEG_X).unwrap())
    });
    let mut held = Stack::named("crudeoil_bucket", 1);
    click_with(&mut s, a, &mut held, false);
    assert_eq!(held.map(|x| x.name()), Some("bucket"));
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().tanks[0].amount, 1000);
    // A 默认是进口：能灌不能抽
    let oil = sim::tech::fluid::Fs::new(sim::tech::fluid::fluid("immersivepetroleum:crudeoil"), 500);
    assert_eq!(s.edit(|e| e.mb_fluid_fill(a, side_a, oil, false)), 500);
    assert_eq!(s.edit(|e| e.mb_fluid_drain(a, side_a, 500, false)).amount, 0);
    let mut hammer = Stack::named("hammer", 1);
    assert!(!s.hammer(a, side_a), "锤子不转成形的多方块");
    assert_eq!(click_with(&mut s, a, &mut hammer, false), sim::uses::Did::Done);
    assert_eq!(s.edit(|e| e.mb_fluid_fill(a, side_a, oil, false)), 0);
    assert_eq!(s.edit(|e| e.mb_fluid_drain(a, side_a, 500, false)).amount, 500);
    // 石油气不收
    let gas = sim::tech::fluid::Fs::new(sim::tech::fluid::fluid("immersivepetroleum:petroleum_gas"), 500);
    let top = s.edit(|e| { let id = e.get(m); e.mb_abs(m, id, IVec3::new(2, 2, 3)).unwrap() });
    assert_eq!(s.edit(|e| e.mb_fluid_fill(top, 2, gas, false)), 0);
    s.tick(1);
    let id = s.map.block(m);
    assert_eq!(s.edit(|e| e.mb_analog(m, id)), 0);
}

/// 焚油烟囱：两格高；底面灌能烧的油，有红石按信号强度烧，螺丝刀反过来。
#[test]
fn flarestack_burns() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let p = IVec3::new(0, 20, 0);
    s.map.0.borrow_mut().insert(p - IVec3::Y, STONE);
    assert!(put(&mut s, "flarestack", p - IVec3::Y, 2, 0.0));
    assert!(reg().is(s.map.block(p + IVec3::Y), "slave", "true"));
    let naphtha = sim::tech::fluid::fluid("immersivepetroleum:naphtha");
    let water = sim::tech::fluid::water();
    let got = s.edit(|e| (e.fluid_fill(p, 3, sim::tech::fluid::Fs::new(water, 100), true), e.fluid_fill(p, 3, sim::tech::fluid::Fs::new(naphtha, 1000), true)));
    assert_eq!(got, (0, 250));
    s.tick(5);
    assert_eq!(s.lv.entities[&p].tech.as_ref().unwrap().tanks[0].amount, 250, "没信号不烧");
    let mut sd = Stack::named("screwdriver", 1);
    let u = Use { pos: p, face: 4, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut sd, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        assert_eq!(e.use_item_on(&u, &mut h), sim::uses::Did::Done);
    });
    s.tick(1);
    let t = s.lv.entities[&p].tech.as_ref().unwrap();
    assert_eq!((t.tanks[0].amount, t.v[1], t.v[2]), (0, 1, 250), "反过来以后没信号 = 15，一刻烧光");
    // 拆上面那格：下面那格掉自己
    s.edit(|e| {
        e.set(p + IVec3::Y, AIR);
    });
    assert_eq!(s.map.block(p), AIR);
}

fn mk(held: &mut Option<Stack>) -> sim::uses::Hand<'_> {
    sim::uses::Hand { held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() }
}

/// 自动润滑器摆在粉碎机的润滑位上：粉碎机干活时每 4 刻用 3 mB 润滑剂；润滑剂罐从润滑器顶上舀油，抹到粉碎机上 600 刻。
#[test]
fn auto_lubricator_and_oil_can() {
    let mut s = Sim { map: Map::default(), lv: Level::new(1) };
    let cells = build(&mut s, index("ie_crusher"), false, 0);
    let m = find_master(&s, &cells);
    let (top, ghost) = s.edit(|e| {
        let id = e.get(m);
        e.tech(m).energy = 32000;
        (e.mb_abs(m, id, IVec3::new(2, 2, 1)).unwrap(), e.lube_ghost(m, id, sim::tech::machine::Mb::Crusher).unwrap())
    });
    let (lp, lf) = ghost;
    let lube_state = reg().with(reg().default_of("auto_lubricator").unwrap(), "facing", world::blocks::DIR_NAMES[lf]);
    let lubricant = sim::tech::fluid::fluid("immersivepetroleum:lubricant");
    s.edit(|e| {
        e.set(lp, lube_state);
        e.ie_placed(lp, lube_state);
    });
    assert!(reg().is(s.map.block(lp + IVec3::Y), "slave", "true"));
    assert_eq!(s.edit(|e| e.fluid_fill(lp + IVec3::Y, 2, sim::tech::fluid::Fs::new(lubricant, 8000), true)), 8000);
    let tid = s.map.block(top);
    s.edit(|e| e.mb_insert(top, tid, Stack::named("raw_iron", 32).unwrap(), false));
    s.tick(40);
    let left = s.lv.entities[&lp].tech.as_ref().unwrap().tanks[0].amount;
    assert!((8000 - 33..8000).contains(&left), "润滑器剩 {left}");
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().lubed, 1);
    // 润滑剂罐：从润滑器顶上舀
    let mut can = Stack::named("oil_can", 1);
    let u = Use { pos: lp + IVec3::Y, face: 2, point: (lp + IVec3::Y).as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    s.edit(|e| assert_eq!(e.use_item_on(&u, &mut mk(&mut can)), sim::uses::Did::Done));
    let had = match sim::tech::item_data(can.unwrap().tag) {
        Some(sim::tech::ItemData::Fluid(t)) => t.amount,
        o => panic!("{o:?}"),
    };
    assert!(had > 7900, "{had}");
    // 抹到粉碎机上：用 3 × 100
    let u = Use { pos: top, face: 2, point: top.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    s.edit(|e| assert_eq!(e.use_item_on(&u, &mut mk(&mut can)), sim::uses::Did::Done));
    match sim::tech::item_data(can.unwrap().tag) {
        Some(sim::tech::ItemData::Fluid(t)) => assert_eq!(t.amount, had - 300),
        o => panic!("{o:?}"),
    }
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().lube, 600);
    // 润滑器被舀空了，再灌上：两处一起上油
    s.edit(|e| e.fluid_fill(lp + IVec3::Y, 2, sim::tech::fluid::Fs::new(lubricant, 1000), true));
    s.tick(1);
    assert_eq!(s.lv.entities[&m].tech.as_ref().unwrap().lubed, 2);
}

/// 投影仪：投影模式点地面 → 记下放置点；创造模式潜行点 → 整台摆好，锤子敲触发方块能成形（四个朝向、镜像都试）。
#[test]
fn projector_places_multiblock() {
    use sim::tech::projector::Settings;
    for q in 0..4u8 {
        for mirror in [false, true] {
            let mut s = Sim { map: Map::default(), lv: Level::new(1) };
            let st = Settings { mb: Some("ie_crusher".into()), pos: None, mode: 1, rot: q, mirror };
            let click = IVec3::new(0, 9, 0);
            // 不潜行：记下位置（朝北看：往前挪半个结构）
            let mut held = Some(Stack { tag: st.tag(), ..Stack::named("projector", 1).unwrap() });
            let u = Use { pos: click, face: 2, point: click.as_dvec3() + 0.5, inside: false, yaw: 180.0, pitch: 0.0, shift: false };
            s.edit(|e| assert_eq!(e.use_item_on(&u, &mut mk(&mut held)), sim::uses::Did::Done));
            let placed = Settings::of(held.unwrap().tag).pos.expect("没记下位置");
            assert_eq!(placed[1], 10);
            // 创造模式潜行：摆好
            let mut held = Some(Stack { tag: st.tag(), ..Stack::named("projector", 1).unwrap() });
            let u = Use { shift: true, ..u };
            s.edit(|e| {
                let mut h = mk(&mut held);
                h.creative = true;
                h.shift = true;
                assert_eq!(e.use_item_on(&u, &mut h), sim::uses::Did::Done);
            });
            let cells: Vec<IVec3> = s.map.0.borrow().keys().copied().filter(|p| p.y >= 10).collect();
            assert_eq!(cells.len(), templates()[index("ie_crusher")].blocks.len());
            if q % 2 == 0 {
                // 朝北看：结构的南边就在点的那格
                assert_eq!(cells.iter().map(|p| p.z).max(), Some(0), "q={q} m={mirror}");
            }
            let facing = [5usize, 0, 4, 1][q as usize];
            let formed = cells.iter().any(|&p| s.hammer(p, facing ^ 1));
            assert!(formed, "q={q} mirror={mirror} 摆出来的锤不成");
        }
    }
}
