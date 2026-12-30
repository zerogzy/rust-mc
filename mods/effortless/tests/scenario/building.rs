//! 场景测试：能力 effortless「成片放置由权威一侧结算」（openspec 变更 effortless-mod，specs/effortless/spec.md）。
//! 消息直接发给权威一侧，走真实的 `Cmd::Edit`。原来在 `crates/game/tests/scenario/game_mods.rs`。

use crate::rig::Rig;
use effortless::net::{BuildAct, Order};
use effortless::work::pattern::{Axis, Pattern, Transformer};
use effortless::work::shape::{Hit, Mode};
use effortless::work::{Build, Built, Done, Plan, Res, Reverted, Snapshot, State, Strategy, Transform, build};
use modapi::building::sim::place::Edits;
use modapi::building::sim::player::GameMode;
use modapi::{AIR, BlockId, DVec3, IVec3, reg};

const FROM: IVec3 = IVec3::new(-2, 64, 4);

/// 从 a 到 b 放一条线。
fn line(a: IVec3, b: IVec3) -> Build {
    let hit = |pos: IVec3| Hit { pos, face: IVec3::Y, point: pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), inside: false };
    Build {
        state: State::Place,
        mode: Mode::Line,
        features: Default::default(),
        hits: vec![hit(a), hit(b)],
        pattern: Pattern::default(),
        snapshot: Snapshot::default(),
        seed: 1,
        strategy: Strategy::Disabled,
        reserved: 1,
        shift: false,
    }
}

fn stones(n: u8) -> Rig {
    let mut r = Rig::server(GameMode::Survival);
    r.give(0, "stone", n);
    r
}

fn put(r: &mut Rig, b: Build) -> Option<Built> {
    r.order(BuildAct::Build(Box::new(b)))
}

fn row(r: &Rig) -> Vec<BlockId> {
    (0..5).map(|i| r.at(FROM + IVec3::X * i)).collect()
}

// effortless / 成片放置由权威一侧结算 / 放一条线再撤销
#[test]
fn 放一条线再撤销() {
    let mut r = stones(10);
    let stone = modtest::block("stone");
    // 生存模式拆石头要带着镐子
    r.give(1, "iron_pickaxe", 1);
    let done = put(&mut r, line(FROM, FROM + IVec3::X * 4));
    assert_eq!((row(&r), r.count("stone")), (vec![stone; 5], 5));
    assert_eq!(done.map(|b| b.batch.affected()), Some(5));
    let back = |redo| BuildAct::History { redo, strategy: Strategy::Disabled, reserved: 1, shift: false };
    let undone = r.order(back(false));
    assert_eq!(row(&r), vec![AIR; 5]);
    assert_eq!(undone.map(|b| b.batch.affected()), Some(5));
    assert!(r.order(back(false)).is_none(), "没有可撤的了");
}

// effortless / 成片放置由权威一侧结算 / 撤销的结果发回来
#[test]
fn 撤销的结果发回来() {
    let mut r = stones(10);
    r.give(1, "iron_pickaxe", 1);
    let msg = |act| Order { y_rot: 0.0, x_rot: 0.0, act };
    let back = || msg(BuildAct::History { redo: false, strategy: Strategy::Disabled, reserved: 1, shift: false });
    // 放的不用说，方块和物品栏引擎会同步
    assert!(r.send(msg(BuildAct::Build(Box::new(line(FROM, FROM + IVec3::X * 4))))).is_empty());
    assert_eq!(row(&r), vec![modtest::block("stone"); 5]);
    let said = r.send(back());
    assert_eq!(said.iter().map(|x| (x.redo, x.what.as_ref().map(|w| (w.state, w.affected)))).collect::<Vec<_>>(), [(false, Some((State::Place, 5)))]);
    assert_eq!(r.send(back()), [Reverted { redo: false, what: None }], "没有可撤的也要说一声");
}

// effortless / 成片放置由权威一侧结算 / 太大的不做
#[test]
fn 太大的不做() {
    let mut r = stones(10);
    let mut wall = line(FROM, FROM + IVec3::new(120, 120, 0));
    wall.mode = Mode::Wall;
    // 下数不对、点得太远、坐标不是数
    let mut one = line(FROM, FROM + IVec3::X * 4);
    one.hits.pop();
    let far = line(FROM + IVec3::X * 1000, FROM + IVec3::X * 1004);
    let mut nan = line(FROM, FROM + IVec3::X * 4);
    nan.hits[0].point.x = f64::NAN;
    // 次数写 0 的阵列不起作用，也不能把别的阵列的倍数乘没
    let array = |count| Transformer::Array { name: String::new(), offset: [0, 1, 0], count };
    let mut hidden = line(FROM, FROM + IVec3::X * 4);
    hidden.pattern = Pattern { enabled: true, transformers: vec![array(30000), array(0)] };
    for (what, b) in [("太大", wall), ("下数不对", one), ("太远", far), ("不是数", nan), ("藏着的倍数", hidden)] {
        assert!(put(&mut r, b).is_none(), "{what}");
        assert_eq!(r.count("stone"), 10, "{what}");
        assert_eq!(row(&r), vec![AIR; 5], "{what}");
    }
    assert!(put(&mut r, line(FROM, FROM + IVec3::X * 4)).is_some(), "对照：平常的一条做得成");
}

// effortless / 成片放置由权威一侧结算 / 预览和真做一样
#[test]
fn 预览和真做一样() {
    // 石头不够 5 格，中间还挡着一块木板：有成有不成
    let mut r = stones(3);
    r.g.world.set(FROM + IVec3::X, modtest::block("oak_planks"));
    let b = line(FROM, FROM + IVec3::X * 4);
    let who = build::Who::of(&r.g.player, b.strategy, b.reserved, b.shift);
    let seen = {
        let mut e = Edits::new(&r.g.world, &mut r.g.lv);
        let p = Plan { state: b.state, mode: b.mode, features: b.features, hits: &b.hits, pattern: &b.pattern, snapshot: &b.snapshot, seed: b.seed };
        let ops = p.ops(&r.items, &who, &mut e);
        build::run(&ops, &who, &mut r.items.clone(), &mut e, false).0
    };
    assert_eq!(r.count("stone"), 3, "预览不花东西");
    let done = put(&mut r, b).expect("应做了").batch.done.clone();
    // 成了的，预览记 Consume、真做记 Success
    let res = |r: Res| if r.ok() { Res::Success } else { r };
    let cells = |l: &[Done]| l.iter().map(|d| (d.op.pos, d.op.what, res(d.res))).collect::<Vec<_>>();
    assert_eq!(cells(&seen), cells(&done));
    assert!(done.iter().any(|d| d.res.ok()) && done.iter().any(|d| !d.res.ok()), "前提：有成有不成：{:?}", cells(&done));
}

/// 真做时每挖一块照工具自己的点数掉耐久（原模组调 `ItemStack.mineBlock`），硬度是 0 的不掉。
#[test]
fn 挖一片时工具照自己的掉耐久() {
    let cell = |i| FROM + IVec3::X * i;
    for (comps, each) in [("", 1), (r#"{"minecraft:tool":{rules:[],damage_per_block:5}}"#, 5)] {
        let mut r = Rig::server(GameMode::Survival);
        r.items.slots[0] = Some(modapi::Stack { comps: modtest::sim::components::load(comps), ..modtest::stack("iron_pickaxe", 1) });
        for (i, b) in ["stone", "stone", "torch"].into_iter().enumerate() {
            r.g.world.set(cell(i as i32), modtest::block(b));
        }
        put(&mut r, Build { state: State::Break, ..line(cell(0), cell(2)) }).expect("应做了");
        assert_eq!([0, 1, 2].map(|i| r.at(cell(i))), [AIR; 3], "前提：三格都挖掉了");
        assert_eq!(r.items.slots[0].clone().map(|s| s.damage), Some(2 * each), "一块 {each} 点");
    }
}

/// 藤蔓这样能直接盖掉的不挑工具，掉的是手上拿着的那件的耐久。
#[test]
fn 挖能盖掉的用手上的() {
    let mut r = Rig::server(GameMode::Survival);
    r.give(0, "iron_pickaxe", 1);
    r.give(1, "iron_sword", 1);
    r.items.selected = 1;
    r.g.world.set(FROM, modtest::block("vine"));
    assert!(reg().block(r.at(FROM)).hardness > 0.0, "前提：藤蔓的硬度不是 0");
    put(&mut r, Build { state: State::Break, ..line(FROM, FROM) }).expect("应做了");
    assert_eq!(r.at(FROM), AIR, "前提：挖掉了");
    assert_eq!([0, 1].map(|i| r.items.slots[i].clone().map(|s| s.damage)), [Some(0), Some(2)]);
}

// mod-item-actions / 模组方块的旋转和镜像 / 轻松建造镜像时用行为
#[test]
fn mirror_asks_block_behaviour() {
    modtest::install_test_mods();
    let names = ["rmc_test_a:facing", "rmc_test_a:turner"];
    let east = names.map(|n| reg().with(modtest::block(n), "facing", "east"));
    let mut s = Snapshot::new("test".into(), 0, vec![(IVec3::ZERO, east[0]), (IVec3::X, east[1])]);
    // 东西镜像：沿 X 轴翻
    s.transform(Transform::Mirror(Axis::X));
    assert_eq!(s.ids.len(), 2);
    let facing = |n: &str| {
        let id = s.ids.iter().map(|x| x.1).find(|id| std::ptr::eq(reg().block(*id), reg().block(modtest::block(n)))).unwrap_or_else(|| panic!("快照里应有 {n}"));
        reg().get(id, "facing").unwrap()
    };
    assert_eq!(facing(names[0]), "east", "没定义 mirror 的应不变");
    assert_eq!(facing(names[1]), "west", "定义了 mirror 的应翻过来");
}
