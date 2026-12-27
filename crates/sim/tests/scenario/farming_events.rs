//! 场景测试：骨粉、耕地随机刻、堆肥桶的事件（openspec 变更 farmers-dislikes-mod，specs/mod-events/spec.md）。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block, stack};
use sim::hooks::{BonemealEvent, ComposterExtract, FarmlandRandomTick, ModDef, Prio, Registrar};
use sim::place::{Edits, UP};
use std::cell::RefCell;

thread_local! {
    static SEEN: RefCell<Vec<IVec3>> = const { RefCell::new(Vec::new()) };
}

const CROP: IVec3 = IVec3::new(2, 64, 0);

fn with(id: world::BlockId, p: &str, v: &str) -> world::BlockId {
    world::blocks::reg().with(id, p, v)
}

fn game(init: fn(&mut Registrar)) -> Game {
    SEEN.with(|s| s.borrow_mut().clear());
    let m = ModDef { id: "rmc_test_farming", deps: &[], init };
    Game::new(&[&m], RulesDir::new().path()).expect("应通过启动检查")
}

/// 对着 `age=3` 的小麦用骨粉，返回（小麦的 age，剩几个骨粉）。
fn boost(init: fn(&mut Registrar)) -> (String, u8) {
    let mut g = game(init);
    g.world.set(CROP - IVec3::Y, block("farmland"));
    g.world.set(CROP, with(block("wheat"), "age", "3"));
    g.held = Some(stack("bone_meal", 4));
    g.right_click(CROP, UP, CROP.as_dvec3() + DVec3::splat(0.5));
    let id = sim::level::View::block(&g.world, CROP);
    (world::blocks::reg().get(id, "age").unwrap().to_string(), g.held.map_or(0, |s| s.count))
}

#[test]
fn 取消骨粉() {
    let r = boost(|r| r.on::<BonemealEvent>(Prio::Normal, |e, _| e.cancel = true));
    assert_eq!(r, ("3".into(), 4));
}

#[test]
fn 处理器自己办了() {
    let r = boost(|r| r.on::<BonemealEvent>(Prio::Normal, |e, _| e.set_successful(true)));
    assert_eq!(r, ("3".into(), 3));
}

#[test]
fn 没人管骨粉照旧() {
    let (age, left) = boost(|_| {});
    assert!(age.parse::<u32>().unwrap() > 3, "应催长了，实际 age={age}");
    assert_eq!(left, 3);
}

#[test]
fn 耕地随机刻() {
    let mut g = game(|r| r.on::<FarmlandRandomTick>(Prio::Normal, |e, _| SEEN.with(|s| s.borrow_mut().push(e.pos))));
    let p = CROP - IVec3::Y;
    g.world.set(p, block("farmland"));
    for _ in 0..10 {
        // 每次从写好的世界重新看：改动不写回，耕地一直是耕地
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.random_tick(p, block("farmland"));
    }
    assert_eq!(SEEN.with(|s| s.borrow().clone()), [p; 10]);
}

#[test]
fn 换掉堆肥桶出的东西() {
    let empty = |init| {
        let mut g = game(init);
        g.world.set(CROP, with(block("composter"), "level", "8"));
        g.right_click(CROP, UP, CROP.as_dvec3() + DVec3::splat(0.5));
        let id = sim::level::View::block(&g.world, CROP);
        assert_eq!(world::blocks::reg().get(id, "level"), Some("0"), "拿走以后桶空了");
        g.drops().iter().map(|s| s.name()).collect::<Vec<_>>()
    };
    assert_eq!(empty(|r| r.on::<ComposterExtract>(Prio::Normal, |e, _| e.result = stack("dirt", 1))), ["dirt"]);
    assert_eq!(empty(|_| {}), ["bone_meal"]);
}
