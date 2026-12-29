//! 通用机械（只留终极线缆 / 管道 / 物流管道、终极能量立方、终极流体储罐、太阳能发电机）。

use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::{Level, View};
use sim::place::{Edits, Use};
use std::sync::RwLock;
use std::collections::HashMap;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

#[derive(Default)]
struct Map(RwLock<HashMap<IVec3, BlockId>>);

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.read().unwrap().get(&p).copied().unwrap_or(if p.y < 10 { STONE } else { AIR })
    }
    fn growing(&self, _: i32, _: i32) -> u128 {
        0
    }
}

struct Sim {
    map: Map,
    lv: Level,
}

fn state(s: &str) -> BlockId {
    let (name, props) = s.split_once('[').map_or((s, ""), |(a, b)| (a, b.trim_end_matches(']')));
    let mut id = reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"));
    for kv in props.split(',').filter(|x| !x.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        id = reg().with(id, k, v);
    }
    id
}

impl Sim {
    fn new() -> Self {
        Sim { map: Map::default(), lv: Level::new(1) }
    }
    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
        let mut e = Edits::new(&self.map, &mut self.lv);
        let r = f(&mut e);
        e.flush();
        let l = e.finish();
        self.map.0.write().unwrap().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        r
    }
    fn put(&mut self, p: IVec3, s: &str) {
        let id = state(s);
        self.edit(|e| e.set(p, id));
    }
    /// 拿着 item 右键 p 的 face 面中心（hit 偏一点可选）。
    fn click(&mut self, held: &mut Option<Stack>, p: IVec3, face: usize, hit: DVec3) -> (bool, Option<&'static str>) {
        let u = Use { pos: p, face, point: p.as_dvec3() + hit, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        self.edit(|e| {
            let mut h = sim::uses::Hand { held, creative: false, hungry: true, ate: None, eye: DVec3::new(0.5, 11.62, 3.5), give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
            let did = e.use_block(&u, &mut h) == sim::uses::Did::Done || e.use_item_on(&u, &mut h) == sim::uses::Did::Done;
            (did, h.say.map(|s| s.0))
        })
    }
    fn tick(&mut self, n: usize) {
        for _ in 0..n {
            let ch = self.lv.tick(&self.map, IVec3::new(0, 10, 0), 2);
            self.map.0.write().unwrap().extend(ch.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        }
    }
    fn lv_block(&self, p: IVec3) -> BlockId {
        self.map.block(p)
    }
    fn energy(&self, p: IVec3) -> i64 {
        self.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.energy)
    }
}


const W: usize = 1;
const UP: usize = 2;

impl Sim {
    fn place(&mut self, p: IVec3, s: &str) {
        self.put(p, s);
        let name = s.split('[').next().unwrap().to_string();
        self.edit(|e| e.ie_unpack(p, Stack::named(&name, 1).unwrap()));
    }
}

#[test]
fn cable_moves_energy_between_cubes() {
    let mut s = Sim::new();
    let a = IVec3::new(0, 11, 0);
    let b = IVec3::new(5, 11, 0);
    // 正面出电、背面进电：两个都朝东，左边的正面、右边的背面对着线缆
    s.place(a, "ultimate_energy_cube[facing=east]");
    for x in 1..5 {
        s.place(IVec3::new(x, 11, 0), "ultimate_universal_cable");
    }
    s.place(b, "ultimate_energy_cube[facing=east]");
    s.tick(1);
    s.edit(|e| e.mek(a).energy = 100_000_000);
    s.tick(40);
    let (ea, eb) = (s.edit(|e| e.mek(a).energy), s.edit(|e| e.mek(b).energy));
    assert!(eb > 0, "右边收到电");
    // 线缆里还缓着一点，总量不会变多
    assert!(ea + eb <= 100_000_000 && ea < 100_000_000, "a {ea} b {eb}");
}

#[test]
fn fluid_tank_overflows_upward() {
    let mut s = Sim::new();
    let a = IVec3::new(0, 11, 0);
    let b = IVec3::new(0, 12, 0);
    s.place(a, "ultimate_fluid_tank");
    s.place(b, "ultimate_fluid_tank");
    let water = sim::tech::fluid::water();
    let n = s.edit(|e| e.fluid_fill(a, W, sim::tech::fluid::Fs { fluid: water, amount: 300_000, press: false }, true));
    assert_eq!(n, 300_000);
    let amt = |s: &Sim, p: IVec3| s.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()).map_or(0, |t| t.amount);
    assert_eq!(amt(&s, a), 256_000);
    assert_eq!(amt(&s, b), 44_000);
}

#[test]
fn pipe_moves_water_between_tanks() {
    let mut s = Sim::new();
    let a = IVec3::new(0, 11, 0);
    let b = IVec3::new(4, 11, 0);
    s.place(a, "ultimate_fluid_tank");
    for x in 1..4 {
        s.place(IVec3::new(x, 11, 0), "ultimate_mechanical_pipe");
    }
    s.place(b, "ultimate_fluid_tank");
    let water = sim::tech::fluid::water();
    s.edit(|e| e.fluid_fill(a, W, sim::tech::fluid::Fs { fluid: water, amount: 10_000, press: false }, true));
    // 储罐往下面 / 旁边不主动推；管子靠第一段对着储罐的那面“拉”
    s.edit(|e| e.mek(IVec3::new(1, 11, 0)).set_n(W, 2));
    s.tick(100);
    let amt = |s: &Sim, p: IVec3| s.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()).map_or(0, |t| t.amount);
    assert!(amt(&s, b) > 0, "水流到另一头：a {} b {}", amt(&s, a), amt(&s, b));
}

#[test]
fn side_config_buttons() {
    use sim::tech::mek::io::GuiAct;
    use sim::tech::mek::{Trans, dt, rel};
    let mut s = Sim::new();
    let p = IVec3::new(0, 11, 0);
    s.place(p, "ultimate_energy_cube[facing=north]");
    let side = |s: &mut Sim, r: usize| s.edit(|e| e.mek(p).cfg(Trans::Energy).unwrap().sides[r]);
    assert_eq!(side(&mut s, rel::FRONT), dt::OUTPUT);
    assert_eq!(side(&mut s, rel::BACK), dt::INPUT);
    // 左键 INPUT → OUTPUT → INPUT_OUTPUT → NONE；右键往回；Shift = NONE
    s.edit(|e| e.mek_gui(p, GuiAct::Side(Trans::Energy, rel::BACK, 0)));
    assert_eq!(side(&mut s, rel::BACK), dt::OUTPUT);
    s.edit(|e| e.mek_gui(p, GuiAct::Side(Trans::Energy, rel::BACK, 1)));
    assert_eq!(side(&mut s, rel::BACK), dt::INPUT);
    s.edit(|e| e.mek_gui(p, GuiAct::Side(Trans::Energy, rel::BACK, 2)));
    assert_eq!(side(&mut s, rel::BACK), dt::NONE);
    // 全部改成 INPUT_OUTPUT；物品那种不支持就不动
    s.edit(|e| e.mek_gui(p, GuiAct::Batch(None, dt::INPUT_OUTPUT)));
    assert!((0..6).all(|r| side(&mut s, r) == dt::INPUT_OUTPUT));
    let eject = |s: &mut Sim| s.edit(|e| e.mek(p).cfg(Trans::Energy).unwrap().eject);
    let before = eject(&mut s);
    s.edit(|e| e.mek_gui(p, GuiAct::Eject(Trans::Energy)));
    assert_ne!(eject(&mut s), before);
    s.edit(|e| e.mek_gui(p, GuiAct::Redstone(false)));
    assert_eq!(s.edit(|e| e.mek(p).rs), 2, "DISABLED 往回是 LOW");
}

fn items(s: &Sim, p: IVec3) -> Vec<Option<Stack>> {
    s.lv.entities.get(&p).map(|b| b.items.clone()).unwrap_or_default()
}

#[test]
fn solar_generates_by_day_and_feeds_cube_below() {
    use sim::tech::mek::generator as gn;
    let mut s = Sim::new();
    let p = IVec3::new(0, 12, 0);
    let q = IVec3::new(0, 11, 0);
    s.place(p, "solar_generator[facing=north]");
    // 立方朝下：背面（进电）朝上对着发电机的底面
    s.place(q, "ultimate_energy_cube[facing=down]");
    s.lv.day = 6000.0;
    s.tick(100);
    let m = s.edit(|e| e.mek(p).clone());
    assert_eq!(m.n(gn::N_SEE), 1, "正午看得见天");
    assert!(m.n(gn::N_USED_ENERGY) > 0 && m.n(gn::N_USED_ENERGY) <= 2 * gn::SOLAR_GEN, "发电 {}", m.n(gn::N_USED_ENERGY));
    assert!(s.edit(|e| e.mek(q).energy) > 0, "从底面送进立方");
    // 头顶盖一块石头：看不见天就不发电
    s.put(IVec3::new(0, 13, 0), "stone");
    s.tick(2);
    assert_eq!(s.edit(|e| e.mek(p).n(gn::N_SEE)), 0);
    assert_eq!(s.edit(|e| e.mek(p).n(gn::N_USED_ENERGY)), 0);
}

fn count(s: &Sim, p: IVec3, name: &str) -> u32 {
    items(s, p).iter().flatten().filter(|x| x.name() == name).map(|x| x.count as u32).sum()
}

#[test]
fn transporter_pulls_chest_to_chest() {
    let mut s = Sim::new();
    let a = IVec3::new(0, 11, 0);
    let b = IVec3::new(4, 11, 0);
    s.put(a, "chest");
    s.put(b, "chest");
    for x in 1..4 {
        s.place(IVec3::new(x, 11, 0), "ultimate_logistical_transporter");
    }
    s.edit(|e| e.put_into(a, UP, Stack::named("cobblestone", 20).unwrap()));
    // 第一段朝箱子那面改成“拉”
    s.edit(|e| e.mek(IVec3::new(1, 11, 0)).set_n(W, 2));
    s.tick(400);
    assert_eq!(count(&s, a, "cobblestone"), 0, "全拉走了");
    assert_eq!(count(&s, b, "cobblestone"), 20, "送到另一头的箱子");
}

#[test]
fn removed_blocks_are_gone() {
    for n in ["basic_energy_cube", "creative_energy_cube", "basic_bin", "enrichment_chamber", "heat_generator", "logistical_sorter", "restrictive_transporter", "basic_chemical_tank", "digital_miner"] {
        assert!(reg().default_of(n).is_none(), "{n} 应该删了");
    }
    for n in ["ultimate_energy_cube", "ultimate_fluid_tank", "ultimate_universal_cable", "ultimate_mechanical_pipe", "ultimate_logistical_transporter", "solar_generator", "osmium_ore"] {
        assert!(reg().default_of(n).is_some(), "{n} 应该在");
    }
    for n in ["hazmat_mask", "hazmat_gown", "hazmat_pants", "hazmat_boots", "alloy_atomic", "ingot_osmium"] {
        assert!(Stack::named(n, 1).is_some(), "{n} 应该在");
    }
}
