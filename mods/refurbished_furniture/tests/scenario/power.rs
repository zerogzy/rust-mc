//! 场景测试：供电、工作站（openspec 变更 refurbished-furniture-mod，`specs/refurbished-furniture/spec.md`）。

use crate::net::Ask;
use crate::testkit::{Rig, TOP, st};
use glam::IVec3;
use refurbished_furniture::home::{Home, House};
use refurbished_furniture::power::{self, Homes};
use refurbished_furniture::{bench, table};

fn wire(r: &mut Rig, a: IVec3, b: IVec3) -> bool {
    r.edit(|e| power::wire_up(e, a, b, false))
}

fn toggle(r: &mut Rig, p: IVec3) {
    r.edit(|e| power::toggle(e, p));
}

// refurbished-furniture / 供电：开关挡在中间、拆掉、烧完
#[test]
fn electricity() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [0, 64, 0]);
    let switch = r.put("light_lightswitch", [3, 64, 0]);
    let lamp = r.put("white_lamp", [6, 64, 0]);
    let other = r.put("white_lamp", [0, 64, 4]);
    assert!(wire(&mut r, source, switch) && wire(&mut r, switch, lamp) && wire(&mut r, source, other));
    assert!(!wire(&mut r, source, other), "同一根线接了两次");
    r.fill(source, 0, "charcoal", 1);
    toggle(&mut r, source);
    r.run(3);
    assert!(r.lit(source) && r.lit(switch) && r.lit(other) && !r.lit(lamp), "开关关着，后面的灯不该亮");
    r.click(switch, TOP, None, false);
    r.run(2);
    assert!(r.lit(lamp));
    // 拆掉开关：后面的灯灭，线也没了
    r.edit(|e| e.set(switch, world::AIR));
    r.run(2);
    assert!(!r.lit(lamp) && r.lit(other));
    assert_eq!(r.home(source).links.len(), 1);
    // 木炭 1600 刻 × 16
    r.run(1600 * 16);
    assert!(!r.lit(source) && !r.lit(other));
}

// refurbished-furniture / 供电：超过带得动的台数就跳闸
#[test]
fn overload() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [0, 64, 0]);
    r.fill(source, 0, "coal_block", 8);
    let mut last = source;
    for i in 0..66 {
        let p = r.put("white_lamp", [i % 33, 65 + i / 33, 3]);
        assert!(wire(&mut r, last, p));
        last = p;
    }
    toggle(&mut r, source);
    r.run(3);
    let h = r.home(source);
    assert!(h.overloaded && !h.enabled && h.nodes == 66, "{h:?}");
    assert!(!r.lit(last));
}

// refurbished-furniture / 供电 / 接上灯；拿着扳手才行，够不到的不行
#[test]
fn wrench_links_and_cuts() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [0, 64, 0]);
    let lamp = r.put("white_lamp", [3, 64, 0]);
    r.fill(source, 0, "coal", 1);
    toggle(&mut r, source);
    r.go(lamp);
    let link = || Ask::Link { from: source.to_array(), to: lamp.to_array(), chain: false };
    let cut = || Ask::Unlink { a: lamp.to_array(), b: source.to_array() };
    r.send(link());
    assert!(r.home(lamp).links.is_empty(), "手里没有扳手");
    r.g.inv.items[0] = st("wrench", 1);
    r.g.player.pos.x += 60.0;
    r.send(link());
    assert!(r.home(lamp).links.is_empty(), "离得太远");
    r.go(lamp);
    r.send(link());
    r.run(2);
    assert_eq!((r.home(lamp).links.len(), r.home(source).links.len()), (1, 1));
    assert!(r.lit(lamp));
    r.send(cut());
    r.run(2);
    assert!(r.home(lamp).links.is_empty() && r.home(source).links.is_empty());
    assert!(!r.lit(lamp));
}

// refurbished-furniture / 供电 / 存盘
#[test]
fn wires_survive_a_save() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [0, 64, 0]);
    let lamp = r.put("white_lamp", [3, 64, 0]);
    assert!(wire(&mut r, source, lamp));
    r.fill(source, 0, "coal", 1);
    toggle(&mut r, source);
    r.run(3);
    assert!(r.lit(lamp), "前提：亮着");
    let saved: Vec<_> = [source, lamp].map(|p| (p, r.at(p), r.entity(p).clone(), r.entity(p).extra.save().expect("有自己的数据"))).into();
    let mut b = r;
    b.g.lv.entities.clear();
    for (p, id, was, tag) in saved {
        let mut e = sim::block_entity::fresh_extra(id);
        e.load(&tag);
        assert_eq!(e.get::<Home>(), was.extra.get::<Home>(), "{p} 读回来一样");
        b.g.lv.entities.insert(p, sim::level::BlockEntity { extra: e, ..was });
    }
    b.edit(power::touch);
    b.run(3);
    assert_eq!(b.home(lamp).links, [source.to_array()]);
    assert!(b.lit(lamp) && b.lit(source));
}

/// 橡木椅子是第几条（从 1 数）。
fn chair() -> u16 {
    let all = &table::recipes().bench;
    all.iter().position(|w| w.out.name() == "refurbished_furniture:oak_chair").expect("有橡木椅子") as u16 + 1
}

// refurbished-furniture / 工作站：旁边箱子里的材料也算，先用它的
#[test]
fn bench_uses_the_chest_next_to_it() {
    let mut r = Rig::new();
    let b = r.put("workbench", [0, 64, 5]);
    let chest = r.put("chest", [1, 64, 5]);
    r.fill(chest, 0, "oak_planks", 3);
    r.edit(|e| (e.home(b).recipe, e.home(b).powered) = (chair(), true));
    let mut inv = vec![None, st("oak_planks", 2)];
    assert!(r.edit(|e| bench::result(e, b, &[])).is_none());
    assert_eq!(r.edit(|e| bench::make(e, b, &mut inv)).unwrap().name(), "refurbished_furniture:oak_chair");
    assert_eq!(inv[1].clone().unwrap().count, 1);
}

// refurbished-furniture / 工作站 / 做椅子
#[test]
fn make_a_chair() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [4, 64, 5]);
    let b = r.put("workbench", [0, 64, 5]);
    assert!(wire(&mut r, source, b));
    r.g.inv.items[3] = st("oak_planks", 4);
    r.go(b);
    let make = || Ask::Make { pos: b.to_array(), all: false };
    r.send(Ask::Pick { pos: b.to_array(), recipe: chair() });
    assert_eq!(r.home(b).recipe, chair());
    r.send(make());
    assert_eq!((r.g.inv.carried.clone(), r.g.inv.items[3].clone()), (None, st("oak_planks", 4)), "没有电");
    r.fill(source, 0, "coal", 1);
    toggle(&mut r, source);
    r.run(3);
    r.go(b);
    r.send(make());
    assert_eq!((r.g.inv.carried.clone(), r.g.inv.items[3].clone()), (st("oak_chair", 1), None));
    r.send(make());
    assert_eq!(r.g.inv.carried, st("oak_chair", 1), "没有材料了");
    // 没有这一条的编号不收
    r.send(Ask::Pick { pos: b.to_array(), recipe: u16::MAX });
    assert_eq!(r.home(b).recipe, chair());
    // 走远了不办
    r.g.inv.carried = None;
    r.g.inv.items[3] = st("oak_planks", 4);
    r.g.player.pos.x += 60.0;
    r.send(make());
    assert_eq!(r.g.inv.carried, None, "离得太远");
}

// refurbished-furniture / 供电：两头都记着对方，电网里认得出接着谁
#[test]
fn devices_in_the_net() {
    let mut r = Rig::new();
    let [a, b, c] = [0, 3, 6].map(|x| r.put("white_lamp", [x, 64, 0]));
    assert!(wire(&mut r, a, b));
    r.edit(|e| {
        assert!(e.wired(c).is_some(), "前提：接得上线");
        let net = e.devices(a);
        assert!(net.contains(&b) && !net.contains(&c), "{net:?}");
    });
}
