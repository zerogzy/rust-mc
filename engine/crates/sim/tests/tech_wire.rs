//! 沉浸工程接线、传电：线圈连两个接线器，创造电容的电经铜线送进低压电容；损耗、限速、剪线、拆接线器掉线圈。

use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::{Event, Level, View};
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
        self.map.0.borrow_mut().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        r
    }
    fn put(&mut self, p: IVec3, s: &str) {
        let id = state(s);
        self.edit(|e| e.set(p, id));
    }
    fn get(&self, p: IVec3) -> BlockId {
        self.map.block(p)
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
            self.map.0.borrow_mut().extend(ch.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        }
    }
    fn energy(&self, p: IVec3) -> i64 {
        self.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.energy)
    }
}

const E: usize = 0;
const W: usize = 1;
const UP: usize = 2;

/// 低压电容 (0,10,0)（东面进）← 接线器 (1,10,0) ～铜线～ 接线器 (x,10,0) ← 创造电容 (x+1,10,0)。
/// 方块实体按 (y, x, z) 的顺序走：收电那头先走，每刻都能送满（反过来是一刻满一刻空，原版按加载顺序也一样）。
fn setup(x: i32) -> Sim {
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "capacitor_lv[east=in,up=none]");
    s.put(IVec3::new(1, 10, 0), "connector_lv[facing=west]");
    s.put(IVec3::new(x, 10, 0), "connector_lv[facing=east]");
    s.put(IVec3::new(x + 1, 10, 0), "capacitor_creative");
    let mut coil = Stack::named("wirecoil_copper", 4);
    let (ok, say) = s.click(&mut coil, IVec3::new(1, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    assert_ne!(coil.unwrap().tag, 0, "线圈记住了第一头");
    let (ok, say) = s.click(&mut coil, IVec3::new(x, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    assert_eq!(coil.unwrap().count, 3, "用掉一卷");
    assert_eq!(coil.unwrap().tag, 0);
    assert_eq!(s.lv.wirenet.iter().count(), 1);
    s
}

#[test]
fn copper_wire_carries_power() {
    let mut s = setup(9);
    s.tick(40);
    let got = s.energy(IVec3::new(0, 10, 0));
    // 低压接线器 256/刻；8 格铜线损 0.0125×8/16 = 0.625%：每刻到 254 左右
    assert!(got > 30 * 250 && got <= 40 * 256, "收到 {got}");
    // 每刻量差不多
    let a = s.energy(IVec3::new(0, 10, 0));
    s.tick(10);
    let per = (s.energy(IVec3::new(0, 10, 0)) - a) / 10;
    assert!((252..=256).contains(&per), "每刻 {per}");
}

#[test]
fn too_far_and_wrong_cable() {
    let mut s = Sim::new();
    s.put(IVec3::new(1, 10, 0), "connector_lv[facing=down]");
    s.put(IVec3::new(20, 10, 0), "connector_lv[facing=down]");
    s.put(IVec3::new(5, 10, 0), "connector_mv[facing=down]");
    let mut coil = Stack::named("wirecoil_copper", 4);
    s.click(&mut coil, IVec3::new(1, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    let (_, say) = s.click(&mut coil, IVec3::new(20, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert_eq!(say, Some("chat.immersiveengineering.warning.tooFar"));
    let (ok, say) = s.click(&mut coil, IVec3::new(5, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(!ok);
    assert_eq!(say, Some("chat.immersiveengineering.warning.wrongCable"));
    assert_eq!(s.lv.wirenet.iter().count(), 0);
}

#[test]
fn block_in_the_way_and_removal_drops_coil() {
    let mut s = setup(9);
    // 在线中间放个石头：线断、掉一卷
    s.lv.events.clear();
    let mid = IVec3::new(5, 10, 0);
    // 线在两头的高度附近下垂：找线穿过的格子
    let cell = (0..3).map(|dy| mid - IVec3::Y * dy).find(|c| !s.lv.wirenet.through(*c).is_empty()).expect("线穿过中间");
    s.put(cell, "stone");
    assert_eq!(s.lv.wirenet.iter().count(), 0, "挡住就断");
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "wirecoil_copper")));

    let mut s = setup(9);
    s.lv.events.clear();
    s.put(IVec3::new(9, 10, 0), "air");
    s.put(IVec3::new(10, 10, 0), "air");
    assert_eq!(s.lv.wirenet.iter().count(), 0);
    let drop = s.lv.events.iter().find_map(|e| match e {
        Event::Throw { pos, stack, .. } if stack.name() == "wirecoil_copper" => Some(*pos),
        _ => None,
    });
    // 掉在拆掉的那格往线那头一格（signum）
    assert_eq!(drop, Some(DVec3::new(8.5, 10.5, 0.5)));
}

#[test]
fn transformer_links_voltages() {
    let mut s = Sim::new();
    s.put(IVec3::new(14, 10, 0), "capacitor_creative");
    s.put(IVec3::new(13, 10, 0), "connector_mv[facing=east]");
    // 变压器朝北放（三格高）
    let u = Use { pos: IVec3::new(6, 9, 0), face: UP, point: DVec3::new(6.5, 10.0, 0.5), inside: false, yaw: 180.0, pitch: 0.0, shift: false };
    let placed = s.edit(|e| e.place(reg().default_of("transformer").unwrap(), u, &sim::collide::Aabb::new(DVec3::new(0.0, 30.0, 0.0), DVec3::new(0.5, 31.0, 0.5))));
    assert!(placed.is_some());
    for i in 0..3 {
        assert_eq!(reg().block(s.get(IVec3::new(6, 10 + i, 0))).name, "transformer");
    }
    s.put(IVec3::new(1, 10, 0), "connector_lv[facing=west]");
    s.put(IVec3::new(0, 10, 0), "capacitor_lv[east=in,up=none]");
    // 中压线：接线器 → 变压器一头
    let mut mv = Stack::named("wirecoil_electrum", 4);
    assert_eq!(s.click(&mut mv, IVec3::new(13, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5)), (true, None));
    let (ok, say) = s.click(&mut mv, IVec3::new(6, 12, 0), UP, DVec3::new(0.8, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    // 低压线：另一头
    let mut lv = Stack::named("wirecoil_copper", 4);
    let (ok, say) = s.click(&mut lv, IVec3::new(6, 12, 0), UP, DVec3::new(0.2, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    let (ok, say) = s.click(&mut lv, IVec3::new(1, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    // 两根线 + 内部连接
    assert_eq!(s.lv.wirenet.iter().count(), 3);
    s.tick(30);
    let got = s.energy(IVec3::new(0, 10, 0));
    assert!(got > 20 * 250, "经变压器收到 {got}");
    // 中压头接在 x 大的那边：北朝向时那是右头（RIGHT_INDEX），高压在右 → mirrored（updateMirrorState），三格都改
    for i in 0..3 {
        assert_eq!(reg().get(s.get(IVec3::new(6, 10 + i, 0)), "mirrored"), Some("true"));
    }
    let _ = (E, W);
}

/// 碰到带电的铜线（WireDamageHandler）：伤害 = 2 × 拿到的电 / 2048 × 8，电从电源扣掉。
#[test]
fn bare_wire_shocks() {
    let mut s = setup(9);
    s.tick(5);
    // 原版的 pendingToNet 只收网里要的量，一刻传完就空；这里直接给电源那头排 256 等着送
    s.lv.entities.get_mut(&IVec3::new(9, 10, 0)).unwrap().tech.as_mut().unwrap().v[0] = 256;
    let c = s.lv.wirenet.iter().next().unwrap().1.clone();
    let mid = c.catenary().point(0.5) + c.a.pos.as_dvec3();
    let body = |o: DVec3| sim::collide::Aabb::new(mid + o - DVec3::new(0.3, 0.9, 0.3), mid + o + DVec3::new(0.3, 0.9, 0.3));
    let hits = s.edit(|e| e.ie_shock(body(DVec3::ZERO)));
    assert!(!hits.is_empty(), "没电到");
    // 低压接线器一刻最多 256：2 × 256 / 2048 × 8 = 2
    assert!(hits.iter().all(|&d| d > 1.9 && d <= 2.0 + 1e-4), "{hits:?}");
    // 电被拿走了
    assert_eq!(s.lv.entities[&IVec3::new(9, 10, 0)].tech.as_ref().unwrap().v[0], 0);
    // 离线远的不电
    assert!(s.edit(|e| e.ie_shock(body(DVec3::new(0.0, 3.0, 0.0)))).is_empty());
}

/// 红石线：拉杆 → 红石接线器（输入）～红石线～ 红石接线器（输出）→ 贴着的红石灯。
#[test]
fn redstone_wire_carries_signal() {
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "connector_redstone[facing=down]");
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=false]");
    s.put(IVec3::new(5, 9, 0), "redstone_lamp");
    s.put(IVec3::new(5, 10, 0), "connector_redstone[facing=down,io=out]");
    let mut coil = Stack::named("wirecoil_redstone", 4);
    let (ok, say) = s.click(&mut coil, IVec3::new(0, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    let (ok, say) = s.click(&mut coil, IVec3::new(5, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    s.tick(3);
    assert!(!reg().is(s.get(IVec3::new(5, 9, 0)), "lit", "true"));
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=true]");
    s.tick(3);
    assert!(reg().is(s.get(IVec3::new(5, 9, 0)), "lit", "true"), "灯没亮");
    // 换个频道就收不到
    let red = state("connector_redstone[facing=down,io=out,channel=red]");
    s.edit(|e| e.ie_configure_rs(IVec3::new(5, 10, 0), red, None));
    s.tick(10);
    assert!(!reg().is(s.get(IVec3::new(5, 9, 0)), "lit", "true"), "灯没灭");
}

/// 电灯直接挂铜线：创造电容 → 接线器 ～铜线～ 电灯；有电就亮。
#[test]
fn electric_lantern_on_wire() {
    let mut s = Sim::new();
    s.put(IVec3::new(5, 10, 0), "connector_lv[facing=east]");
    s.put(IVec3::new(6, 10, 0), "capacitor_creative");
    s.put(IVec3::new(0, 11, 0), "stone");
    s.put(IVec3::new(0, 10, 0), "electric_lantern[facing=down]");
    let mut coil = Stack::named("wirecoil_copper", 4);
    let (ok, say) = s.click(&mut coil, IVec3::new(5, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    let (ok, say) = s.click(&mut coil, IVec3::new(0, 10, 0), E, DVec3::new(1.0, 0.5, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    s.tick(10);
    let v = s.lv.entities.get(&IVec3::new(0, 10, 0)).and_then(|b| b.tech.as_ref()).map(|t| t.v);
    assert_eq!(world::blocks::reg().get(s.get(IVec3::new(0, 10, 0)), "active"), Some("true"), "{v:?} {} {:?}", s.lv.wirenet.iter().count(), world::blocks::reg().state(s.get(IVec3::new(0, 10, 0))));
}

/// 状态单元（置位 = 复位 = 白）：拉杆一开一关算一下，翻转橙色频道的输出 → 橙色输出接线器 → 灯。
#[test]
fn state_cell_toggles() {
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "connector_redstone[facing=down]");
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=false]");
    s.put(IVec3::new(3, 10, 0), "redstone_state_cell[facing=down,channel=orange]");
    s.put(IVec3::new(6, 9, 0), "redstone_lamp");
    s.put(IVec3::new(6, 10, 0), "connector_redstone[facing=down,io=out,channel=orange]");
    let mut coil = Stack::named("wirecoil_redstone", 8);
    for (a, b) in [(0, 3), (3, 6)] {
        for x in [a, b] {
            let (ok, say) = s.click(&mut coil, IVec3::new(x, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
            assert!(ok && say.is_none(), "{x} {say:?}");
        }
    }
    let lit = |s: &Sim| reg().is(s.get(IVec3::new(6, 9, 0)), "lit", "true");
    let lever = |s: &mut Sim, on: bool| s.put(IVec3::new(1, 10, 0), if on { "lever[face=floor,powered=true]" } else { "lever[face=floor,powered=false]" });
    s.tick(5);
    assert!(!lit(&s));
    lever(&mut s, true);
    s.tick(5);
    assert!(lit(&s), "第一下没亮");
    lever(&mut s, false);
    s.tick(10);
    assert!(lit(&s), "松开就灭了");
    lever(&mut s, true);
    s.tick(10);
    assert!(!lit(&s), "第二下没灭");
}

/// 计时器：每 timerSetting 刻发一次 15（原版归零后那一刻 currentTimer 还是 0，所以亮两刻）；要控制信号时没信号就不发。
#[test]
fn timer_pulses() {
    let mut s = Sim::new();
    let p = IVec3::new(3, 10, 0);
    s.put(p, "redstone_timer[facing=down]");
    let id = s.get(p);
    s.edit(|e| e.ie_configure_rs(p, id, Some((2, 20))));
    let mut pulses = Vec::new();
    for t in 0..60 {
        s.tick(1);
        if s.lv.entities[&p].tech.as_ref().unwrap().v[0] == 15 {
            pulses.push(t);
        }
    }
    assert_eq!(pulses, [19, 20, 39, 40, 59]);
    // 要控制信号（白色频道没人发）→ 不发
    s.edit(|e| e.ie_configure_rs(p, id, Some((4, 1))));
    // 刚发的那次还要再亮一刻才落
    s.tick(2);
    for _ in 0..60 {
        s.tick(1);
        assert_eq!(s.lv.entities[&p].tech.as_ref().unwrap().v[0], 0);
    }
}

/// 配线盘：左边（输入网）白色 → 右边（输出网）橙色；反相后反过来。警报器听橙色。
#[test]
fn switchboard_routes_and_siren() {
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "connector_redstone[facing=down]");
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=false]");
    let b = IVec3::new(3, 10, 0);
    s.put(b, "redstone_switchboard[facing=north]");
    s.put(IVec3::new(6, 9, 0), "redstone_lamp");
    s.put(IVec3::new(6, 10, 0), "connector_redstone[facing=down,io=out,channel=orange]");
    s.put(IVec3::new(8, 10, 0), "siren[facing=up]");
    let siren_id = s.get(IVec3::new(8, 10, 0));
    s.edit(|e| e.ie_configure_rs(IVec3::new(8, 10, 0), siren_id, Some((2, 1))));
    let mut coil = Stack::named("wirecoil_redstone", 8);
    for (a, ha, c, hc) in [(0, 0.5, 3, 0.2), (3, 0.8, 6, 0.5), (6, 0.5, 8, 0.5)] {
        for (x, h) in [(a, ha), (c, hc)] {
            let (ok, say) = s.click(&mut coil, IVec3::new(x, 10, 0), UP, DVec3::new(h, 1.0, 0.5));
            assert!(ok && say.is_none(), "{x} {say:?}");
        }
    }
    s.edit(|e| e.ie_switchboard(b, 1, Some((0, false))));
    let lit = |s: &Sim| reg().is(s.get(IVec3::new(6, 9, 0)), "lit", "true");
    let siren = |s: &Sim| s.lv.entities[&IVec3::new(8, 10, 0)].tech.as_ref().unwrap().v[0];
    s.tick(5);
    assert!(!lit(&s));
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=true]");
    s.tick(5);
    assert!(lit(&s), "没传过去");
    assert_eq!(siren(&s), 1, "警报器没响");
    // 反相：15 → 0
    s.edit(|e| e.ie_switchboard(b, 1, Some((0, true))));
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=false]");
    s.tick(10);
    assert!(lit(&s), "反相：没信号该亮");
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=true]");
    s.tick(10);
    assert!(!lit(&s), "反相：有信号该灭");
    assert_eq!(siren(&s), 0);
}

/// 逻辑单元：白色进 → R0 = 白，橙 = NOT R0；捆绑接线器贴着单元。拉杆关时灯亮，开时灭。
#[test]
fn logic_unit_inverts() {
    use sim::tech::logic::{Instr, circuit_board};
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "connector_redstone[facing=down]");
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=false]");
    s.put(IVec3::new(3, 9, 0), "logic_unit");
    s.put(IVec3::new(3, 10, 0), "connector_bundled[facing=down]");
    s.put(IVec3::new(6, 9, 0), "redstone_lamp");
    s.put(IVec3::new(6, 10, 0), "connector_redstone[facing=down,io=out,channel=orange]");
    let boards = [Instr::new(0, 16, &[0]).unwrap(), Instr::new(1, 1, &[16]).unwrap()];
    s.edit(|e| {
        let be = e.lv.entities.entry(IVec3::new(3, 9, 0)).or_default();
        be.items = vec![None; sim::tech::logic::UNIT_SLOTS];
        for (k, i) in boards.iter().enumerate() {
            be.items[k] = circuit_board(i, "");
        }
        e.logic_changed(IVec3::new(3, 9, 0));
    });
    let mut coil = Stack::named("wirecoil_redstone", 8);
    for (a, b) in [(0, 3), (3, 6)] {
        for x in [a, b] {
            let (ok, say) = s.click(&mut coil, IVec3::new(x, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
            assert!(ok && say.is_none(), "{x} {say:?}");
        }
    }
    let lit = |s: &Sim| reg().is(s.get(IVec3::new(6, 9, 0)), "lit", "true");
    s.tick(5);
    assert!(lit(&s), "没输入时 NOT 应该亮");
    s.put(IVec3::new(1, 10, 0), "lever[face=floor,powered=true]");
    s.tick(5);
    assert!(!lit(&s), "白色进来了还亮");
    // 拆掉单元：指令记在物品上
    let id = s.get(IVec3::new(3, 9, 0));
    let drops = s.edit(|e| e.drops(IVec3::new(3, 9, 0), id, None));
    let unit = drops.iter().find(|d| d.name() == "logic_unit").expect("掉逻辑单元");
    assert!(matches!(sim::tech::item_data(unit.tag), Some(sim::tech::ItemData::Circuits(l)) if l.len() == 2));
}

/// 电路台：有电、料够才出板；拿走扣电扣料，名字写在板上。
#[test]
fn circuit_table_assembles() {
    use sim::tech::logic::{ASSEMBLY_ENERGY, Instr, TABLE_OUT};
    let mut s = Sim::new();
    let m = IVec3::new(0, 10, 0);
    s.put(m, "circuit_table[facing=north]");
    let i = Instr::new(3, 1, &[0, 2]).unwrap();
    s.edit(|e| {
        let be = e.lv.entities.entry(m).or_default();
        be.items = vec![Stack::named("circuit_board", 4), Stack::named("electron_tube", 8), Stack::named("wire_copper", 8), None, None];
        e.table_set(m, Some(i.clone()), "门");
    });
    let out = |s: &Sim| s.lv.entities.get(&m).and_then(|b| b.items.get(TABLE_OUT).copied().flatten());
    assert!(out(&s).is_none(), "没电不该出");
    s.edit(|e| {
        e.tech(m).energy = 2 * ASSEMBLY_ENERGY;
        e.table_set(m, Some(i.clone()), "门");
    });
    let o = out(&s).expect("有电该出板");
    assert_eq!(sim::item::title_text(o.title), "门");
    let got = s.edit(|e| e.table_take(m)).unwrap();
    assert_eq!(sim::tech::logic::instr_of(&got), Some(&i));
    let be = s.lv.entities.get(&m).unwrap();
    let n = |k: usize| be.items[k].map_or(0, |s| s.count as i32);
    assert_eq!((n(0), n(1), n(2)), (3, 8 - i.cost(1), 8 - i.cost(2)));
    assert_eq!(be.tech.as_ref().unwrap().energy, ASSEMBLY_ENERGY);
}

/// 电路台改写：放进一块板就按板上的指令和名字；打开界面清空选的指令。
#[test]
fn circuit_table_edits() {
    use sim::tech::logic::{Instr, TABLE_OUT, circuit_board, instr_of};
    let mut s = Sim::new();
    let m = IVec3::new(0, 10, 0);
    s.put(m, "circuit_table[facing=north]");
    let i = Instr::new(4, 3, &[1, 17]).unwrap();
    s.edit(|e| {
        e.tech(m).energy = 10000;
        let be = e.lv.entities.entry(m).or_default();
        be.items = vec![None, None, None, circuit_board(&i, "旧"), None];
        e.table_set(m, None, "");
    });
    let o = s.lv.entities.get(&m).and_then(|b| b.items[TABLE_OUT]).expect("改写不要料");
    assert_eq!(instr_of(&o), Some(&i));
    assert_eq!(sim::item::title_text(o.title), "旧");
    let got = s.edit(|e| e.table_take(m)).unwrap();
    assert_eq!(instr_of(&got), Some(&i));
    assert!(s.lv.entities.get(&m).unwrap().items[3].is_none(), "旧板用掉");
}

/// 气球：两只用麻绳连上（线头在朝对方那侧）；染料按点的位置染两块；锤子换花样；潜行空手收回；物品高度 0..4 循环。
#[test]
fn balloon_dyes_ropes_and_pickup() {
    let mut s = Sim::new();
    let (a, b) = (IVec3::new(0, 15, 0), IVec3::new(6, 15, 0));
    s.put(a, "balloon");
    s.put(b, "balloon");
    let mut rope = Stack::named("wirecoil_structure_rope", 4);
    assert!(s.click(&mut rope, a, UP, DVec3::new(0.5, 0.9, 0.5)).0);
    let (ok, say) = s.click(&mut rope, b, UP, DVec3::new(0.5, 0.9, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    assert_eq!(s.lv.wirenet.iter().count(), 1);
    let (_, c) = s.lv.wirenet.iter().next().unwrap();
    let off = if c.a.pos == a { c.off_a } else { c.off_b };
    assert_eq!(off, DVec3::new(0.78125, 0.09375, 0.5));
    // 铜线接不上
    let mut copper = Stack::named("wirecoil_copper", 4);
    assert!(!s.click(&mut copper, a, UP, DVec3::new(0.5, 0.9, 0.5)).0);
    // 北面中间 = 第一块，靠边 = 第二块
    let mut red = Stack::named("red_dye", 4);
    let mut blue = Stack::named("blue_dye", 4);
    assert!(s.click(&mut red, a, 5, DVec3::new(0.5, 0.5, 0.0)).0);
    assert!(s.click(&mut blue, a, 5, DVec3::new(0.1, 0.5, 0.0)).0);
    let v = |s: &Sim| s.lv.entities.get(&a).and_then(|e| e.tech.as_ref()).map_or([0; 8], |t| t.v);
    assert_eq!((v(&s)[1], v(&s)[2]), (15, 12));
    // 同样的颜色再点不算
    assert!(!s.click(&mut red, a, 5, DVec3::new(0.5, 0.5, 0.0)).0);
    let mut hammer = Stack::named("hammer", 1);
    s.click(&mut hammer, a, 5, DVec3::new(0.5, 0.5, 0.0));
    assert_eq!(v(&s)[0], 1);
    // 潜行空手：没了，线断、掉一个气球
    let u = Use { pos: a, face: 5, point: a.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: true };
    let thrown = s.edit(|e| {
        let mut held = None;
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::new(0.5, 11.62, 3.5), give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: true, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h);
        e.lv.events.iter().filter_map(|ev| if let Event::Throw { stack, .. } = ev { Some(stack.name()) } else { None }).collect::<Vec<_>>()
    });
    assert_eq!(s.get(a), AIR);
    assert!(thrown.contains(&"balloon"), "{thrown:?}");
    assert_eq!(s.lv.wirenet.iter().count(), 0);
    // 高度
    let mut it = Stack::named("balloon", 1).unwrap();
    for k in [1, 2, 3, 4, 0] {
        it = sim::tech::balloon::next_offset(it);
        assert_eq!(sim::tech::balloon::offset(&it), k);
    }
}

/// 刀片刺网：单独放在地上两边有墙（碰撞箱两块）；旁边再放一个，挨着那边没墙；叠上去的算 stacked；
/// 接低压线通电，每刻往两边连着的刺网那一片放电。
#[test]
fn razor_wire_walls_and_shock() {
    let mut s = Sim::new();
    let place = |s: &mut Sim, p: IVec3, f: &str| {
        let id = state(&format!("razor_wire[facing={f}]"));
        s.edit(|e| e.put_placed(p, id));
    };
    let a = IVec3::new(0, 10, 0);
    place(&mut s, a, "north");
    let r = reg();
    let id = s.get(a);
    assert!(r.is(id, "on_ground", "true") && r.is(id, "wall_l", "true") && r.is(id, "wall_r", "true") && r.is(id, "stacked", "false"), "{}", r.full_name(id));
    assert_eq!(r.collision(id).len(), 2);
    // 朝北：右边 = 东边（+x）
    place(&mut s, a + IVec3::X, "north");
    let id = s.get(a);
    assert!(r.is(id, "wall_l", "true") && r.is(id, "wall_r", "false"), "{}", r.full_name(id));
    assert_eq!(r.collision(id).len(), 1);
    place(&mut s, a + IVec3::Y, "north");
    assert!(r.is(s.get(a + IVec3::Y), "stacked", "true"));
    // 悬空的：没墙也没碰撞
    place(&mut s, IVec3::new(5, 14, 0), "north");
    let id = s.get(IVec3::new(5, 14, 0));
    assert!(r.is(id, "on_ground", "false") && r.collision(id).is_empty(), "{}", r.full_name(id));
    // 通电：创造电容 → 接线器 ～铜线～ 刺网
    s.put(IVec3::new(0, 10, 6), "capacitor_creative");
    s.put(IVec3::new(0, 10, 5), "connector_lv[facing=south]");
    let mut coil = Stack::named("wirecoil_copper", 4);
    assert!(s.click(&mut coil, IVec3::new(0, 10, 5), UP, DVec3::new(0.5, 1.0, 0.5)).0);
    let (ok, say) = s.click(&mut coil, a, UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    s.lv.razor_shocks.clear();
    s.tick(3);
    let zone = s.lv.razor_shocks.last().copied().expect("没放电");
    // 64 / 8 = 8 格，往东连着一个：x 0..2
    assert_eq!((zone.min.x, zone.max.x, zone.min.z, zone.max.z), (0.0, 2.0, 0.0, 1.0));
}

/// 火药桶：红石点着生成桶状的点燃实体，80 刻后炸。埋在石头里 = 定向打洞（坑半径约 4，6 格外不动）。
#[test]
fn gunpowder_barrel_mining_blast() {
    let mut s = Sim::new();
    let p = IVec3::new(0, 5, 0);
    s.put(p, "gunpowder_barrel");
    s.put(p + IVec3::new(0, 0, 1), "redstone_block");
    assert_eq!(s.get(p), AIR, "通红石就点着");
    assert!(s.lv.tnt.len() == 1 && s.lv.tnt[0].barrel);
    s.tick(80);
    assert_eq!(s.lv.tnt.len(), 1, "80 刻还没炸（fuse < 0 才炸）");
    s.lv.events.clear();
    s.tick(2);
    assert!(s.lv.tnt.is_empty());
    let mine = s.lv.events.iter().find_map(|e| if let Event::Mine { intensity, .. } = e { Some(*intensity) } else { None });
    assert_eq!(mine, Some(0.4));
    assert_eq!(s.get(p + IVec3::new(2, 0, 0)), AIR);
    assert_eq!(s.get(p + IVec3::new(0, -2, 0)), AIR);
    assert_eq!(s.get(p + IVec3::new(6, 0, 0)), STONE);
}

/// 条帘：点天花板底面挂天花板；染色（RGBColourationRecipe）；有东西碰到给 15，走了归 0；螺丝刀切强信号。
#[test]
fn strip_curtain_signal_and_colour() {
    use sim::collide::Aabb;
    use sim::tech::curtain::{colour_of, craft};
    let mut s = Sim::new();
    let top = IVec3::new(0, 13, 0);
    s.put(top, "stone");
    let p = IVec3::new(0, 12, 0);
    let dyed = craft(&[Stack::named("strip_curtain", 1).unwrap(), Stack::named("red_dye", 1).unwrap()]).unwrap();
    assert_eq!(colour_of(dyed.tag), 0xD79692);
    assert!(craft(&[Stack::named("strip_curtain", 1).unwrap(), Stack::named("stick", 1).unwrap()]).is_none());
    let u = Use { pos: top, face: 3, point: DVec3::new(0.5, 13.0, 0.5), inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let far = Aabb::new(DVec3::splat(100.0), DVec3::splat(101.0));
    s.edit(|e| {
        let (q, _) = e.place(state("strip_curtain"), u, &far).expect("放不下");
        e.unpack(q, dyed);
    });
    assert!(reg().is(s.get(p), "ceiling_attached", "true"), "{}", reg().full_name(s.get(p)));
    assert_eq!(sim::tech::curtain::colour(s.lv.entities.get(&p).and_then(|b| b.tech.as_deref())), 0xD79692);
    s.put(p + IVec3::X, "redstone_lamp");
    let lit = |s: &Sim| reg().is(s.get(p + IVec3::X), "lit", "true");
    s.tick(2);
    assert!(!lit(&s));
    let body = sim::level::Body { bbox: Aabb::new(p.as_dvec3() + DVec3::new(0.2, -1.0, 0.2), p.as_dvec3() + DVec3::new(0.8, 0.8, 0.8)), living: true, shift: false, on_ground: true, hen: false };
    s.lv.bodies = vec![body];
    s.tick(1);
    assert!(lit(&s), "碰到就亮");
    s.lv.bodies.clear();
    s.tick(12);
    assert!(!lit(&s), "走了就灭");
    let mut sd = Stack::named("screwdriver", 1);
    let (ok, say) = s.click(&mut sd, p, 4, DVec3::new(0.5, 0.5, 1.0));
    assert!(ok && say == Some("chat.immersiveengineering.info.rsControl.strongSignal.true"), "{say:?}");
}

/// 电磁铁：有电、没红石就每刻吸（扣 32）；通红石停；潜行螺丝刀反过来。
#[test]
fn electromagnet_pulls_when_powered() {
    let mut s = Sim::new();
    let p = IVec3::new(0, 12, 0);
    s.put(p, "electromagnet[facing=north]");
    assert_eq!(s.edit(|e| e.fe_receive(p, 5, 1000, false)), 0, "正面不进电");
    assert_eq!(s.edit(|e| e.fe_receive(p, 4, 1000, false)), 1000);
    s.lv.magnets.clear();
    s.tick(1);
    assert_eq!(s.lv.magnets.len(), 1);
    assert_eq!(s.energy(p), 1000 - 32);
    let m = s.lv.magnets[0];
    assert!(sim::tech::magnet::pull(&m, m.source + DVec3::new(3.0, 0.0, 0.0)).is_some_and(|v| v.abs_diff_eq(DVec3::new(-0.6, 0.0, 0.0), 1e-9)));
    assert_eq!(sim::tech::magnet::pull(&m, m.source + DVec3::new(0.5, 0.0, 0.0)), None);
    s.put(p + IVec3::new(0, 0, 1), "redstone_block");
    s.lv.magnets.clear();
    s.tick(1);
    assert!(s.lv.magnets.is_empty(), "通红石就停");
    let mut sd = Stack::named("screwdriver", 1);
    let u = Use { pos: p, face: UP, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: true };
    let say = s.edit(|e| {
        let mut h = sim::uses::Hand { held: &mut sd, creative: false, hungry: true, ate: None, eye: DVec3::new(0.5, 13.62, 3.5), give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: true, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_item_on(&u, &mut h);
        h.say.map(|x| x.0)
    });
    assert_eq!(say, Some("chat.immersiveengineering.info.rsControl.invertedOn"));
    s.tick(1);
    assert_eq!(s.lv.magnets.len(), 1, "反过来：有红石才吸");
}

/// 工具箱：潜行放成方块（东西带进去、朝着玩家），右键开界面，潜行空手收回成带东西的物品。
#[test]
fn toolbox_place_open_pickup() {
    let mut s = Sim::new();
    let ground = IVec3::new(0, 9, 0);
    let bread = Stack::named("bread", 4).unwrap();
    let mut items = vec![None; sim::tech::toolbox::SLOTS];
    items[0] = Some(bread);
    let tag = s.lv.pack(items);
    let tb = Stack { tag, ..Stack::named("toolbox", 1).unwrap() };
    let u = Use { pos: ground, face: UP, point: DVec3::new(0.5, 10.0, 0.5), inside: false, yaw: 0.0, pitch: 30.0, shift: true };
    let p = s.edit(|e| e.toolbox_place(tb, u)).expect("放不下");
    assert_eq!(p, IVec3::new(0, 10, 0));
    // yaw 0 = 面朝南，镜像 = 朝北
    assert!(reg().is(s.get(p), "facing", "north"), "{}", reg().full_name(s.get(p)));
    assert_eq!(s.lv.entities.get(&p).and_then(|b| b.items[0]), Some(bread));
    let mut none = None;
    let (ok, _) = s.click(&mut none, p, UP, DVec3::new(0.5, 0.6, 0.5));
    assert!(!ok || s.get(p) != AIR);
    let u = Use { pos: p, face: UP, point: p.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: true };
    let thrown = s.edit(|e| {
        let mut held = None;
        let mut h = sim::uses::Hand { held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::new(0.5, 11.62, 3.5), give: vec![], hotbar: None, seated: false, meal: None, bag: None, shift: true, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        e.use_block(&u, &mut h);
        e.lv.events.iter().find_map(|ev| if let Event::Throw { stack, .. } = ev { Some(*stack) } else { None })
    });
    assert_eq!(s.get(p), AIR);
    let t = thrown.expect("没扔出来");
    assert_eq!(t.name(), "toolbox");
    assert_eq!(sim::tech::toolbox::contents(&s.lv.packs, &t)[0], Some(bread));
}

/// 沉浸工程工作台：合成格留在方块里，拿走产物才扣料；打掉撒合成格和存的东西，不撒产物。
#[test]
fn ie_crafting_table() {
    use sim::tech::craftingtable::{GRID0, OUT};
    let mut s = Sim::new();
    let p = IVec3::new(0, 10, 0);
    s.put(p, "craftingtable");
    s.edit(|e| {
        let be = e.entity(p);
        be.items = vec![None; sim::tech::craftingtable::SLOTS];
        be.items[GRID0] = Stack::named("oak_log", 2);
        e.inventory_changed(p);
    });
    let out = s.lv.entities.get(&p).and_then(|b| b.items[OUT]);
    assert_eq!(out.map(|o| (o.name(), o.count)), Some(("oak_planks", 4)));
    let (o, spill) = s.edit(|e| e.craft_table_take(p)).unwrap();
    assert_eq!((o.name(), spill.len()), ("oak_planks", 0));
    assert_eq!(s.lv.entities.get(&p).and_then(|b| b.items[GRID0]).map(|x| x.count), Some(1));
    let drops = s.edit(|e| e.drops(p, e.get(p), None));
    assert!(drops.iter().all(|d| d.name() != "oak_planks"), "{drops:?}");
}

/// 穿墙接线器：锤子敲对着墙的接线器 → 三格成形、线挪到中间，电照常过墙；打掉中间 → 两头变回接线器、线接回去。
#[test]
fn feedthrough_forms_and_carries() {
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "capacitor_lv[east=in,up=none]");
    s.put(IVec3::new(1, 10, 0), "connector_lv[facing=west]");
    s.put(IVec3::new(5, 10, 0), "connector_lv[facing=east]");
    s.put(IVec3::new(6, 10, 0), "stone_bricks");
    s.put(IVec3::new(7, 10, 0), "connector_lv[facing=west]");
    s.put(IVec3::new(10, 10, 0), "connector_lv[facing=east]");
    s.put(IVec3::new(11, 10, 0), "capacitor_creative");
    for (a, b) in [(1, 5), (7, 10)] {
        let mut coil = Stack::named("wirecoil_copper", 4);
        for x in [a, b] {
            let (ok, say) = s.click(&mut coil, IVec3::new(x, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
            assert!(ok && say.is_none(), "{say:?}");
        }
    }
    assert_eq!(s.lv.wirenet.iter().count(), 2);
    let mut hammer = Stack::named("hammer", 1);
    let (ok, _) = s.click(&mut hammer, IVec3::new(5, 10, 0), E, DVec3::new(1.0, 0.5, 0.5));
    assert!(ok, "成形");
    let mid = IVec3::new(6, 10, 0);
    for (x, o) in [(5, "-1"), (6, "0"), (7, "1")] {
        let id = s.get(IVec3::new(x, 10, 0));
        assert_eq!(reg().block(id).name, "feedthrough");
        assert!(reg().is(id, "offset", o) && reg().is(id, "facing", "east") && reg().is(id, "wire", "copper"));
    }
    let t = s.lv.entities.get(&mid).and_then(|b| b.tech.as_ref()).unwrap();
    assert_eq!(t.names[0], "stone_bricks");
    // 两根线 + 内部连接；正方向（东）那头是接头 0
    let conns: Vec<_> = s.lv.wirenet.iter().map(|(_, c)| c.clone()).collect();
    assert_eq!(conns.len(), 3);
    assert!(conns.iter().any(|c| !c.internal_kind() && (c.a == sim::tech::wire::Cp::new(mid, 0) || c.b == sim::tech::wire::Cp::new(mid, 0)) && (c.a.pos.x == 10 || c.b.pos.x == 10)));
    assert!(conns.iter().any(|c| !c.internal_kind() && (c.a == sim::tech::wire::Cp::new(mid, 1) || c.b == sim::tech::wire::Cp::new(mid, 1)) && (c.a.pos.x == 1 || c.b.pos.x == 1)));
    s.tick(40);
    assert!(s.energy(IVec3::new(0, 10, 0)) > 30 * 240, "电过墙：{}", s.energy(IVec3::new(0, 10, 0)));
    // 打掉中间：中间掉石砖，两头变回接线器，线接回去（没有过墙的线了）
    let drops = s.edit(|e| {
        let d = e.drops(mid, e.get(mid), None);
        e.set(mid, AIR);
        d
    });
    assert_eq!(drops.iter().map(|d| d.name()).collect::<Vec<_>>(), vec!["stone_bricks"]);
    assert!(reg().is(s.get(IVec3::new(5, 10, 0)), "facing", "east") && reg().block(s.get(IVec3::new(5, 10, 0))).name == "connector_lv");
    assert!(reg().is(s.get(IVec3::new(7, 10, 0)), "facing", "west") && reg().block(s.get(IVec3::new(7, 10, 0))).name == "connector_lv");
    let conns: Vec<_> = s.lv.wirenet.iter().map(|(_, c)| c.clone()).collect();
    assert_eq!(conns.len(), 2, "{conns:?}");
    assert!(conns.iter().all(|c| !c.internal_kind() && [1, 5, 7, 10].contains(&c.a.pos.x) && [1, 5, 7, 10].contains(&c.b.pos.x)));
    // 打掉一头：另一头变回接线器、中间变回石砖；这头的线掉线圈
    let mut hammer = Stack::named("hammer", 1);
    s.put(mid, "stone_bricks");
    s.click(&mut hammer, IVec3::new(5, 10, 0), E, DVec3::new(1.0, 0.5, 0.5));
    assert_eq!(reg().block(s.get(mid)).name, "feedthrough");
    s.lv.events.clear();
    s.put(IVec3::new(5, 10, 0), "air");
    assert_eq!(reg().block(s.get(mid)).name, "stone_bricks");
    assert_eq!(reg().block(s.get(IVec3::new(7, 10, 0))).name, "connector_lv");
    assert_eq!(s.lv.wirenet.iter().count(), 1);
    assert!(s.lv.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "wirecoil_copper")));
}

/// 蓝图架：点哪格放哪格（属性跟着），空手拿回；打掉连蓝图带走，放下装回来。
#[test]
fn blueprint_shelf_slots() {
    let mut s = Sim::new();
    let p = IVec3::new(0, 10, 0);
    s.put(p, "blueprint_shelf[facing=north]");
    let mut bp = Stack::named("blueprint", 2);
    // 北面左上角（x 大）= 格 0
    let (ok, _) = s.click(&mut bp, p, 5, DVec3::new(0.9, 0.9, 0.0));
    assert!(ok);
    assert!(reg().is(s.get(p), "blueprint_0", "true"));
    assert_eq!(bp.unwrap().count, 1);
    let (ok, _) = s.click(&mut bp, p, 5, DVec3::new(0.1, 0.1, 0.0));
    assert!(ok && reg().is(s.get(p), "blueprint_8", "true") && bp.is_none());
    // 拿着别的东西点空格：交给物品
    let mut stone = Stack::named("stone", 1);
    let (_, _) = s.click(&mut stone, p, 5, DVec3::new(0.5, 0.5, 0.0));
    assert!(reg().is(s.get(p), "blueprint_4", "false"));
    let mut hand = None;
    let (ok, _) = s.click(&mut hand, p, 5, DVec3::new(0.9, 0.9, 0.0));
    assert!(ok && hand.is_some_and(|h: Stack| h.name() == "blueprint") && reg().is(s.get(p), "blueprint_0", "false"));
    let drops = s.edit(|e| e.drops(p, e.get(p), None));
    assert_eq!(drops.len(), 1);
    assert_ne!(drops[0].tag, 0);
    s.edit(|e| {
        e.set(p, AIR);
        let id = reg().default_of("blueprint_shelf").unwrap();
        e.set(p, id);
        e.ie_unpack(p, drops[0]);
    });
    assert!(reg().is(s.get(p), "blueprint_8", "true") && reg().is(s.get(p), "blueprint_0", "false"));
}

/// 沉浸原油便携式发电机：烧汽油发电，接一根低压线当电源送给电容；不能再接第二根。
#[test]
fn gas_generator_feeds_wire() {
    let mut s = Sim::new();
    s.put(IVec3::new(0, 10, 0), "capacitor_lv[east=in,up=none]");
    s.put(IVec3::new(1, 10, 0), "connector_lv[facing=west]");
    let g = IVec3::new(8, 10, 0);
    s.put(g, "gas_generator[facing=north]");
    s.edit(|e| {
        let t = e.tech(g);
        t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("immersivepetroleum:gasoline"), amount: 1000 }];
    });
    let mut coil = Stack::named("wirecoil_copper", 4);
    let (ok, say) = s.click(&mut coil, IVec3::new(1, 10, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    let (ok, say) = s.click(&mut coil, g, UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(ok && say.is_none(), "{say:?}");
    assert_eq!(s.lv.wirenet.iter().count(), 1);
    // 第二根接不上
    s.put(IVec3::new(8, 10, 5), "connector_lv[facing=down]");
    s.click(&mut coil, IVec3::new(8, 10, 5), UP, DVec3::new(0.5, 1.0, 0.5));
    let (ok, _) = s.click(&mut coil, g, UP, DVec3::new(0.5, 1.0, 0.5));
    assert!(!ok);
    s.tick(40);
    let tank = s.lv.entities[&g].tech.as_ref().unwrap().tanks[0].amount;
    // 每 20 刻 6 mB
    assert!((1000 - 18..=1000 - 12).contains(&tank), "汽油剩 {tank}");
    let got = s.energy(IVec3::new(0, 10, 0));
    assert!(got > 30 * 250 && got <= 40 * 256, "收到 {got}");
    // 有红石信号就停
    s.put(g + IVec3::Y, "redstone_block");
    s.tick(25);
    let a = s.energy(IVec3::new(0, 10, 0));
    s.tick(10);
    assert_eq!(s.energy(IVec3::new(0, 10, 0)), a);
}
