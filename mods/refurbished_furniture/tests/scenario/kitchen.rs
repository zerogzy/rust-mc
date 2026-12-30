//! 场景测试：厨房、水（openspec 变更 refurbished-furniture-mod，`specs/refurbished-furniture/spec.md`）。

use crate::testkit::{Rig, TOP, short, st};
use glam::{DVec3, IVec3};
use refurbished_furniture::home::class;
use refurbished_furniture::{kitchen, power, table};
use sim::place::{DOWN, S, UP, Use, vec};

/// 刀和锅铲照剑：打一下 1 点，挖一块 2 点；别的不掉。
#[test]
fn wear_of_the_tools() {
    st("knife", 1);
    assert_eq!(modtest::wearing("refurbished_furniture"), [("knife", 1, 2), ("spatula", 1, 2)]);
}

// refurbished-furniture / 厨房：炉灶、平底锅、冷冻室、烤面包机一起干活；厨房 / 烤面包片
#[test]
fn cooking() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [0, 64, 0]);
    let (stove, cold, toaster) = (r.put("light_stove", [2, 64, 0]), r.put("light_freezer", [4, 64, 0]), r.put("light_toaster", [6, 64, 0]));
    let pan = r.put("frying_pan", [2, 65, 0]);
    for p in [stove, cold, toaster] {
        assert!(r.edit(|e| power::wire_up(e, source, p, false)));
    }
    r.fill(source, 0, "coal_block", 8);
    for p in [source, stove, cold] {
        r.edit(|e| power::toggle(e, p));
    }
    r.fill(stove, 1, "potato", 2);
    r.fill(cold, 0, "water_bucket", 1);
    r.run(3);
    assert!(r.click(pan, [0.5, 0.1, 0.5], st("beef", 1), false).is_none());
    let bread = r.click(toaster, TOP, st("bread_slice", 2), false);
    assert!(r.click(toaster, TOP, bread, false).is_none());
    r.click(toaster, TOP, None, true);
    assert!(r.lit(toaster));
    r.run(310);
    assert!(r.home(pan).turn, "该翻面了");
    assert!(!r.lit(toaster) && r.slot(toaster, 0).is_none(), "烤好了要弹出来");
    let toast = short(&Some(table::bake(&table::recipes().toast, st("bread_slice", 1).unwrap().id).expect("面包片能烤").0)).unwrap().0;
    assert_eq!(r.loose(toast), 2, "两片 {toast}");
    r.click(pan, [0.5, 0.1, 0.5], st("spatula", 1), false);
    r.run(310);
    assert_eq!(r.slot(pan, 0), Some(("cooked_beef", 1)));
    assert_eq!(r.slot(stove, 4), Some(("baked_potato", 2)));
    assert_eq!([0, 1].map(|i| r.slot(cold, i).map(|s| s.0)), [Some("bucket"), Some("ice")]);
}

// refurbished-furniture / 厨房 / 切菜板；叠三明治、烤架
#[test]
fn board_and_grill() {
    let mut r = Rig::new();
    const FLAT: [f64; 3] = [0.5, 0.05, 0.5];
    let board = r.put("oak_cutting_board", [0, 64, 0]);
    r.click(board, FLAT, st("bread", 1), false);
    let knife = r.click(board, FLAT, st("knife", 1), false).expect("刀还在");
    assert_eq!(knife.damage, 1, "刀掉一点耐久");
    r.tick();
    assert_eq!(r.loose("bread_slice"), 6);
    for n in ["bread_slice", "cheese", "bread_slice"] {
        r.click(board, FLAT, st(n, 1), false);
    }
    r.tick();
    assert_eq!(r.loose("cheese_sandwich"), 1);

    let grill = r.put("white_grill", [4, 64, 0]);
    r.click(grill, [0.2, 1.0, 0.2], st("charcoal", 1), false);
    r.click(grill, [0.8, 1.0, 0.2], st("beef", 1), false);
    r.run(310);
    r.click(grill, [0.8, 1.0, 0.2], st("spatula", 1), false);
    r.run(310);
    assert_eq!(r.slot(grill, kitchen::COALS + 1), Some(("cooked_beef", 1)));
}

// refurbished-furniture / 厨房：浴缸两格共用一缸水；冰箱上下两截拆哪半都只掉一个，创造不掉
#[test]
fn water_and_halves() {
    let mut r = Rig::new();
    let at = IVec3::new(0, 64, 0);
    let u = Use { pos: at + vec(DOWN), face: UP, point: DVec3::new(0.5, 64.0, 0.5), inside: false, yaw: 0.0, pitch: 60.0, shift: false };
    let far = sim::collide::Aabb::at_feet(DVec3::new(0.5, 64.0, -3.0), 0.6, 1.8);
    let place = |r: &mut Rig, name: &str| {
        let id = crate::testkit::block(name);
        r.edit(|e| e.place(id, u, &far)).unwrap_or_else(|| panic!("{name} 放不下"))
    };
    place(&mut r, "white_bath");
    let head = at + vec(S);
    assert!(r.is(head, "type", "head"));
    r.click(at, [0.5, 0.5, 0.5], None, false);
    assert_eq!(r.home(head).amount, 1000);
    let bucket = r.click(head, [0.5, 0.5, 0.5], st("bucket", 1), false);
    assert_eq!(short(&bucket), Some(("water_bucket", 1)));
    r.sweep();
    r.edit(|e| e.dig_quiet(head, None, false));
    assert_eq!(r.at(at), world::AIR);
    r.tick();
    assert_eq!(r.loose("white_bath"), 1);
    for (creative, half) in [(false, at), (false, at + vec(UP)), (true, at + vec(UP)), (true, at)] {
        place(&mut r, "light_freezer");
        assert!(class(r.at(at + vec(UP)), "FridgeBlock"));
        r.sweep();
        r.edit(|e| e.dig_quiet(half, st("iron_pickaxe", 1), creative));
        assert!(r.at(at) == world::AIR && r.at(at + vec(UP)) == world::AIR);
        r.tick();
        let n = r.g.drops.list.len() + r.g.inv.items.iter().flatten().count();
        assert_eq!(n, !creative as usize, "{creative} {half}");
    }
}
