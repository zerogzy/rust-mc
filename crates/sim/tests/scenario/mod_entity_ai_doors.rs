//! mod-entity-ai 能力里「会开门的寻路」的场景测试（openspec 变更 vanilla-extra-villagers，规格 `specs/mod-entity-ai/spec.md`）。
//! 这个能力的别的需求在 `crates/sim/tests/scenario_mod_entity_ai.rs`。
//!
//! 约定（辅助在 `mod_entity_brain.rs`）：
//! - `thinker` 会开门、路最长 48；`plodder` 不会开门、路最长照默认（`modtest::testbrain`）；
//! - 生物关在一间四面石墙的屋子里，东墙上有一扇门，这是唯一的出口，目标在门外：没有绕过去的路；
//! - 门每一刻都看；
//! - 目标离门 10 格：关门是走过去以后边走边做的，留够路。

use crate::mod_entity_brain::{brain, far_from, game, land, mob, put_mob, step, walk_to};
use glam::{DVec3, IVec3};
use modtest::testbrain::{PLODDER, THINKER};
use modtest::{Game, block};
use sim::level::View;
use sim::mob::Kind;
use sim::mob::brain_ai::NavPath;
use sim::mob::brain_ai::memory::{CANT_REACH_WALK_TARGET_SINCE, PATH, WALK_TARGET};
use world::{AIR, STONE};

// ---------------- 辅助 ----------------

/// 门的下半格，在屋子的东墙（x = 0）上。
const DOOR: IVec3 = IVec3::new(0, 64, 0);
/// 门外的目标。
const OUT: IVec3 = IVec3::new(10, 64, 0);
/// 屋子里正对着门的位置。
const IN: DVec3 = DVec3::new(-2.5, 64.0, 0.5);

/// 从 `a` 到 `b`（含）全部填成石头。
fn fill(g: &Game, a: IVec3, b: IVec3) {
    for x in a.x..=b.x {
        for y in a.y..=b.y {
            for z in a.z..=b.z {
                g.world.set(IVec3::new(x, y, z), STONE);
            }
        }
    }
}

/// 砌屋子：x 从 -6 到 0、z 从 -3 到 3 的一圈石墙，高 4 格。[`DOOR`] 处装一扇关着的 `door`，None 时空着。
fn room(g: &Game, door: Option<&str>) {
    let (lo, hi) = (64, 67);
    fill(g, IVec3::new(-6, lo, -3), IVec3::new(0, hi, -3));
    fill(g, IVec3::new(-6, lo, 3), IVec3::new(0, hi, 3));
    fill(g, IVec3::new(-6, lo, -3), IVec3::new(-6, hi, 3));
    fill(g, IVec3::new(0, lo, -3), IVec3::new(0, hi, 3));
    for (p, half) in [(DOOR, "lower"), (DOOR + IVec3::Y, "upper")] {
        let state = door.map_or(AIR, |name| {
            let r = world::blocks::reg();
            let s = r.with(r.with(block(name), "facing", "east"), "half", half);
            assert!(r.is(s, "half", half) && r.is(s, "facing", "east"), "前提：{name} 应有 half、facing 两个属性");
            s
        });
        g.world.set(p, state);
    }
    if door.is_some() {
        assert!(!door_open(g), "前提：门一开始是关着的");
    }
}

/// 门现在开着没有；两半应一样。
fn door_open(g: &Game) -> bool {
    let [lower, upper] = [DOOR, DOOR + IVec3::Y].map(|p| world::blocks::reg().get(g.world.block(p), "open").unwrap_or_else(|| panic!("{p} 应还是门")) == "true");
    assert_eq!(lower, upper, "门的上下两半应一起开关");
    lower
}

/// 让关在屋里的 `kind` 一直试着去 [`OUT`]，走 300 刻：每一刻门都关着，它都没出屋子。
fn stays_in(kind: &str, door: &str) {
    let (mut g, _r) = game();
    room(&g, Some(door));
    let id = put_mob(&mut g, kind, IN);
    land(&mut g);
    let mut tried = 0;
    for t in 1..=300 {
        // 走到头以后记忆会清掉：再记一次，接着试
        if !brain(&g, id).has_memory(&WALK_TARGET) {
            walk_to(&mut g, id, OUT, 1);
            tried += 1;
        }
        step(&mut g);
        assert!(!door_open(&g), "第 {t} 刻：门应一直关着");
        assert!(mob(&g, id).pos.x < DOOR.x as f64, "第 {t} 刻：应还在屋里，实际在 {}", mob(&g, id).pos);
    }
    assert!(tried > 0 && brain(&g, id).has_memory(&CANT_REACH_WALK_TARGET_SINCE), "前提：应试过去目标，发现够不着");
    assert!(far_from(&g, id, OUT) > 1, "不应走到目标");
}

/// 走到离 `to` 不超过 1 格为止，每走一刻调一次 `each`。`max` 刻里走不到就失败。
fn arrive(g: &mut Game, id: u32, to: IVec3, max: u32, mut each: impl FnMut(&Game)) {
    let mut left = max;
    while far_from(g, id, to) > 1 {
        assert!(left > 0, "{max} 刻里应走到 {to}，现在在 {}", mob(g, id).pos);
        left -= 1;
        step(g);
        each(g);
    }
}

// ---------------- 会开门的寻路 ----------------

/// 能力 mod-entity-ai / 需求「会开门的寻路」 / 场景「穿过关着的木门」
#[test]
fn 穿过关着的木门() {
    let (mut g, _r) = game();
    room(&g, Some("oak_door"));
    let id = put_mob(&mut g, THINKER, IN);
    land(&mut g);
    walk_to(&mut g, id, OUT, 1);
    let mut opened = false;
    arrive(&mut g, id, OUT, 400, |g| opened |= door_open(g));
    assert!(opened, "路上门应开过");
    assert!(!door_open(&g), "走到以后门应是关着的");
}

/// 能力 mod-entity-ai / 需求「会开门的寻路」 / 场景「铁门过不去」
#[test]
fn 铁门过不去() {
    // 同样的墙换成橡木门过得去，见「穿过关着的木门」
    stays_in(THINKER, "iron_door");
}

/// 能力 mod-entity-ai / 需求「会开门的寻路」 / 场景「不会开门的」
#[test]
fn 不会开门的() {
    // 前提：同样的墙，门那里空着时它走得到，过不去只因为门
    let (mut g, _r) = game();
    room(&g, None);
    let id = put_mob(&mut g, PLODDER, IN);
    land(&mut g);
    walk_to(&mut g, id, OUT, 1);
    arrive(&mut g, id, OUT, 400, |_| {});

    stays_in(PLODDER, "oak_door");
}

/// 能力 mod-entity-ai / 需求「会开门的寻路」 / 场景「后面还有同伴」
#[test]
fn 后面还有同伴() {
    let (mut g, _r) = game();
    room(&g, Some("oak_door"));
    // 一前一后跟着；目标错开，到了以后不互相挤。前一只要在门前站一秒等门开，后一只不能这时候就追上来：
    // 会把它挤到边上，让开着的门板挡住，变成后一只先过门
    let front = put_mob(&mut g, THINKER, DVec3::new(-1.5, 64.0, 0.5));
    let back = put_mob(&mut g, THINKER, DVec3::new(-4.0, 64.0, 0.5));
    let goals = [(front, OUT - IVec3::Z * 2), (back, OUT + IVec3::Z * 2)];
    land(&mut g);
    for (id, to) in goals {
        walk_to(&mut g, id, to, 1);
    }
    // 走出门那一格算过了门
    let past = |g: &Game, id: u32| mob(g, id).pos.x >= DOOR.x as f64 + 1.0;
    let (mut opened, mut back_past, mut arrived) = (false, false, [false; 2]);
    for t in 1..=600 {
        step(&mut g);
        let open = door_open(&g);
        opened |= open;
        if opened && !back_past {
            assert!(open, "第 {t} 刻：后一只还没过门，门不应关上（前 {}，后 {}）", mob(&g, front).pos, mob(&g, back).pos);
            back_past = past(&g, back);
            assert!(!back_past || past(&g, front), "前提：应是前一只先过门");
        }
        for (a, (id, to)) in arrived.iter_mut().zip(goals) {
            *a |= far_from(&g, id, to) <= 1;
        }
        if arrived == [true; 2] {
            break;
        }
    }
    assert_eq!(arrived, [true; 2], "两只都应走到目标，现在在 {} 和 {}", mob(&g, front).pos, mob(&g, back).pos);
    assert!(opened && back_past, "前提：门开过，后一只从门过去了");
}

/// 能力 mod-entity-ai / 需求「会开门的寻路」 / 场景「找得够远」
#[test]
fn 找得够远() {
    // 里面 x 从 -3 到 3、z 从 -3 到 22，中间一堵墙（x = 0）从 z = -3 到 20，只有 z = 21、22 过得去。
    // 从 (-1, 0) 走到墙头 (-1, 21) 是 21 格，过去 2 格，再走回 (1, -1) 是 22 格：路长 45 格。
    let (from, to) = (DVec3::new(-0.5, 64.0, 0.5), IVec3::new(1, 64, -1));
    let maze = |g: &Game| {
        fill(g, IVec3::new(-4, 64, -4), IVec3::new(4, 67, -4));
        fill(g, IVec3::new(-4, 64, 23), IVec3::new(4, 67, 23));
        fill(g, IVec3::new(-4, 64, -4), IVec3::new(-4, 67, 23));
        fill(g, IVec3::new(4, 64, -4), IVec3::new(4, 67, 23));
        fill(g, IVec3::new(0, 64, -3), IVec3::new(0, 67, 20));
    };

    let (mut g, _r) = game();
    maze(&g);
    // 玩家本来的位置在这几堵墙里面，挪到外面
    g.player.pos = DVec3::new(12.5, 64.0, 12.5);
    g.player.old_pos = g.player.pos;
    let id = put_mob(&mut g, THINKER, from);
    land(&mut g);
    walk_to(&mut g, id, to, 0);
    let mut left = 40;
    while !brain(&g, id).has_memory(&PATH) {
        assert!(left > 0, "40 刻里应找出一条路");
        left -= 1;
        step(&mut g);
    }
    let path = brain(&g, id).memory(&PATH).expect("刚查过有").clone();
    assert!(path.can_reach(), "登记了 48 格的，找到的路应到得了目标，实际走到 {}", path.end());
    let d = (path.end() - to).abs();
    assert!(d.x + d.y + d.z <= 1, "路的尽头应在目标跟前，实际是 {}", path.end());
    assert!(path.nodes().len() >= 45, "前提：路应是绕过墙的，不是从墙里穿过去，实际 {} 格", path.nodes().len());

    // 前提：没登记的（16 格）在同一个地方找不到，路长真的超过了默认的
    let (mut g, _r) = game();
    maze(&g);
    g.player.pos = DVec3::new(12.5, 64.0, 12.5);
    g.player.old_pos = g.player.pos;
    let id = put_mob(&mut g, PLODDER, from);
    land(&mut g);
    walk_to(&mut g, id, to, 0);
    let mut left = 40;
    while !brain(&g, id).has_memory(&CANT_REACH_WALK_TARGET_SINCE) {
        assert!(brain(&g, id).memory(&PATH).is_none_or(|p| !p.can_reach()), "前提：默认的 16 格应找不到这条路");
        assert!(left > 0, "前提：默认的 16 格应发现够不着");
        left -= 1;
        step(&mut g);
    }
}

// ---------------- 有 Brain 的生物哪里走得 ----------------

/// 让 `id` 去 `to`，返回它头一次记下的路。
fn first_path(g: &mut Game, id: u32, to: IVec3) -> NavPath {
    land(g);
    walk_to(g, id, to, 0);
    for _ in 0..40 {
        step(g);
        if let Some(p) = brain(g, id).memory(&PATH) {
            return p.clone();
        }
    }
    panic!("40 刻里应记下一条路");
}

/// 能力 mod-entity-ai / 需求「有 Brain 的生物哪里走得」 / 场景「不走上铁轨」
#[test]
fn 不走上铁轨() {
    let reach = |rail: bool| {
        let (mut g, _r) = game();
        room(&g, None);
        if rail {
            g.world.set(DOOR, block("rail"));
        }
        let id = put_mob(&mut g, THINKER, IN);
        first_path(&mut g, id, OUT).can_reach()
    };
    assert!(reach(false), "前提：没有铁轨时到得了");
    assert!(!reach(true), "出口铺着铁轨应到不了");
}

/// 能力 mod-entity-ai / 需求「有 Brain 的生物哪里走得」 / 场景「绕开仙人掌」
#[test]
fn 绕开仙人掌() {
    let (mut g, _r) = game();
    let id = put_mob(&mut g, THINKER, DVec3::new(0.5, 64.0, 0.5));
    let cactus = IVec3::new(5, 64, 0);
    g.world.set(cactus, block("cactus"));
    let p = first_path(&mut g, id, IVec3::new(10, 64, 0));
    assert!(p.can_reach(), "应到得了，实际走到 {}", p.end());
    let beside = |n: &IVec3| (*n - cactus).abs().max_element() <= 1;
    assert!(!p.nodes().iter().any(beside), "不应贴着仙人掌走：{:?}", p.nodes());
}

/// 能力 mod-entity-ai / 需求「有 Brain 的生物哪里走得」 / 场景「小的钻矮洞」
#[test]
fn 小的钻矮洞() {
    let reach = |baby: bool| {
        let (mut g, _r) = game();
        room(&g, None);
        g.world.set(DOOR + IVec3::Y, STONE);
        let kind = Kind::named(THINKER).expect("前提：应有这种生物");
        let id = g.mobs.spawn(kind, IN, baby, false);
        assert_eq!(mob(&g, id).baby(), baby, "前提：大小应照要的");
        first_path(&mut g, id, OUT).can_reach()
    };
    assert!(reach(true), "幼体应到得了");
    assert!(!reach(false), "成体应到不了");
}
