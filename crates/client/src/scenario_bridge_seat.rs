//! 场景测试：坐在模组自己管的实体上，怎么起来（openspec 变更 compat-bridge-3，
//! `specs/compat-bridge-seats/spec.md`「起来」，design.md D7、D10）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格正文里有、没有单独成场景的，场景名写"正文：……"。
//!
//! 约定：
//! - 不需要 JVM：实体在假的实体表 [`Table`] 里。它照 `Vehicles` 的说明做：每刻告诉它的那个和上一刻不一样，
//!   原来那个（还在的话）就收到一次"乘客走了"；
//! - 每刻的先后照 `camera.rs`：交互（换座位、骑、上床）→ `vehicle_before` → 玩家每刻事件（实体在这里走一刻，
//!   可能移除自己）→ `vehicle_after` → `sit_tick` → 身体。交互由测试直接改 `Game`，改法和 `camera.rs` 收到
//!   `Event::Sit`、`Event::Ride`、`Event::Bed` 时一样；
//! - 站的位置在 `sit_tick` 之后、身体走之前看，不然已经往下落了一点；
//! - "只告诉一次"：起来以后再走几刻，次数不变。

use crate::interact::{EditWorld, Seat};
use crate::testkit::Flat;
use ::game::Game;
use ::game::vehicle::Vehicles;
use glam::{DVec3, IVec3};
use sim::player::{GameMode, Keys, Options};
use sim::vitals::Cause;
use world::blocks::reg;

// ---------------- 假的实体表 ----------------

#[derive(Default)]
struct Table {
    /// 还在的实体。
    alive: Vec<i32>,
    /// 下一次走实体时移除自己的。
    dying: Vec<i32>,
    /// 玩家坐着哪个。
    riding: Option<i32>,
    /// 每次 `set_riding` 收到的。
    told: Vec<Option<i32>>,
    /// 依次收到"乘客走了"的实体。
    left: Vec<i32>,
}

impl Table {
    /// 实体各走一刻。
    fn tick(&mut self) {
        for e in std::mem::take(&mut self.dying) {
            self.alive.retain(|&a| a != e);
        }
        self.riding = self.riding.filter(|e| self.alive.contains(e));
    }
}

impl Vehicles for Table {
    fn set_riding(&mut self, entity: Option<i32>) {
        self.told.push(entity);
        if let Some(old) = self.riding.filter(|_| self.riding != entity) {
            self.left.push(old);
        }
        self.riding = entity.filter(|e| self.alive.contains(e));
    }

    fn riding(&self) -> Option<i32> {
        self.riding
    }
}

// ---------------- 测试台 ----------------

/// 实体 1 的位置（规格「潜行起来」）。
const ONE: DVec3 = DVec3::new(0.5, 64.7, 0.5);
/// 实体 2 的位置。
const TWO: DVec3 = DVec3::new(3.5, 64.7, 0.5);

struct Rig {
    g: Game,
    w: Flat,
    v: Table,
    shift: bool,
}

impl Rig {
    /// 生存玩家坐在实体 1 上过了 3 刻；实体 2 空着。
    fn seated() -> Self {
        let g = Game::new(DVec3::new(0.5, 64.0, 1.5), GameMode::Survival);
        let mut r = Self { g, w: Flat::default(), v: Table { alive: vec![1, 2], ..Default::default() }, shift: false };
        r.sit(1, ONE);
        r.ticks(3);
        assert_eq!(r.on(), Some(1), "前提：坐在实体 1 上");
        assert_near(r.g.player.pos, ONE - DVec3::Y * 0.6, "前提：坐着时脚在实体位置下面 0.6 格");
        assert_eq!(r.v.riding, Some(1), "前提：实体表知道玩家坐在实体 1 上");
        assert!(r.v.left.is_empty(), "前提：一直坐着，没有实体收到「乘客走了」");
        r
    }

    /// 坐到实体上（`camera.rs` 收到 `Event::Sit`）。
    fn sit(&mut self, entity: i32, at: DVec3) {
        let s = Seat { pos: at.floor().as_ivec3(), at, yaw: None, entity: Some(entity) };
        (self.g.seat, self.g.ride) = (Some(s), None);
    }

    /// 坐着哪个实体。
    fn on(&self) -> Option<i32> {
        self.g.seat.and_then(|s| s.entity)
    }

    /// 一刻的前半：玩家每刻事件，前后各通一次气。
    fn event(&mut self) {
        self.g.vehicle_before(&mut self.v);
        self.v.tick();
        self.g.vehicle_after(&self.v);
    }

    fn sit_tick(&mut self) {
        self.g.sit_tick(&self.w, self.shift);
    }

    fn body(&mut self) {
        let keys = Keys { shift: self.shift, ..Default::default() };
        let alive = self.g.player.alive();
        self.g.body_tick(&mut self.w, keys, &Options::default(), alive, None);
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.event();
            self.sit_tick();
            self.body();
        }
    }

    /// 离开实体 1 以后走几刻：从头到尾只有实体 1 收到"乘客走了"，只一次。
    fn only_one_left(&mut self) {
        // 第 1 刻里可能才起来，第 2 刻一定告诉到了
        self.ticks(2);
        assert_eq!(self.v.left, [1], "实体 1 应收到一次「乘客走了」，别的没有收到");
        self.ticks(5);
        assert_eq!(self.v.left, [1], "之后不应再告诉");
    }
}

fn assert_near(a: DVec3, b: DVec3, what: &str) {
    assert!((a - b).length() < 1e-9, "{what}：是 {a}，应是 {b}");
}

// ---------------- 场景 ----------------

// compat-bridge-seats / 起来 / 潜行起来
#[test]
fn 潜行起来站在实体的位置上_告诉一次() {
    let mut r = Rig::seated();
    r.shift = true;
    r.event();
    r.sit_tick();
    assert!(r.g.seat.is_none(), "按潜行应起来");
    assert_near(r.g.player.pos, ONE, "起来以后脚的位置");
    r.body();
    // 一直按着不放，也只告诉一次
    r.only_one_left();
    assert!(r.g.seat.is_none(), "起来以后不再坐着");
}

// compat-bridge-seats / 起来 / 换了座位
#[test]
fn 换到另一个实体_只有原来的收到() {
    let mut r = Rig::seated();
    r.sit(2, TWO);
    r.only_one_left();
    assert_eq!(r.on(), Some(2), "应坐在实体 2 上");
    assert_eq!(r.v.riding, Some(2), "实体表应知道玩家坐在实体 2 上");
    assert_near(r.g.player.pos, TWO - DVec3::Y * 0.6, "应坐到实体 2 的位置");
}

// compat-bridge-seats / 起来 / 正文：实体不在了也起来
#[test]
fn 实体没了就起来() {
    let mut r = Rig::seated();
    r.v.dying.push(1);
    r.event();
    assert!(r.g.seat.is_none(), "实体没了，这一刻就应起来");
    assert_near(r.g.player.pos, ONE, "起来以后脚的位置");
    r.sit_tick();
    r.body();
    r.ticks(3);
    assert!(r.g.seat.is_none(), "不应又坐回去");
    assert_eq!(r.v.told.last(), Some(&None), "应告诉实体表玩家没有坐着");
}

// compat-bridge-seats / 起来 / 正文：实体不在了也起来（没的是别的实体，照样坐着）
#[test]
fn 别的实体没了照样坐着() {
    let mut r = Rig::seated();
    r.v.dying.push(2);
    r.ticks(3);
    assert_eq!(r.v.alive, [1], "前提：实体 2 没了");
    assert_eq!(r.on(), Some(1), "应还坐在实体 1 上");
    assert!(r.v.left.is_empty(), "没有人起来，不应告诉谁");
}

/// 坐得住的方块 `rmc_test_seat:stool`。
struct Stool;
impl sim::behavior::BlockBehaviour for Stool {
    fn is_seat(&self, _: world::BlockId) -> bool {
        true
    }
}

static SEAT_MOD: sim::hooks::ModDef = sim::hooks::ModDef {
    id: "rmc_test_seat",
    deps: &[],
    init: |r| drop(r.block("stool", world::blocks::BlockProps::of(), Stool)),
};

// player-movement / 服务端转头 / 坐在实体上转头不起来
#[test]
fn 坐着也转头() {
    let mut r = Rig::seated();
    r.g.walks = Some(Default::default());
    r.ticks(1);
    r.g.walks.as_mut().unwrap().out.clear();
    let out = r.g.execute("rotate @s 45 20", sim::hooks::command::PermissionLevel::Gamemasters, &mut r.w);
    assert!(out.error.is_none(), "{:?}", out.error);
    r.ticks(1);
    assert_eq!(r.on(), Some(1));
    let walk = r.g.walks.as_ref().unwrap();
    assert!(walk.out.is_empty());
    assert!(matches!(walk.rotations[..], [(0, sim::commands::Rotation::Angles(t))] if t == sim::commands::Turn::to([45.0, 20.0])));
}

// compat-bridge-seats / 起来 / 正文：换到别的座位（模组的凳子）告诉原来的实体
#[test]
fn 换到凳子上_告诉一次() {
    crate::testkit::with_mods(concat!(module_path!(), "::换到凳子上_告诉一次"), &[&SEAT_MOD], to_a_stool);
}

fn to_a_stool() {
    let mut r = Rig::seated();
    let pos = IVec3::new(2, 64, 0);
    let stool = reg().default_of("rmc_test_seat:stool").expect("应有测试用的凳子");
    r.w.apply(&[(pos.to_array(), stool)]);
    let at = pos.as_dvec3() + 0.5;
    (r.g.seat, r.g.ride) = (Some(Seat { pos, at, yaw: None, entity: None }), None);
    r.only_one_left();
    let s = r.g.seat.expect("应还坐在凳子上");
    assert_eq!((s.pos, s.entity), (pos, None), "坐的应是凳子");
}

// compat-bridge-seats / 起来 / 正文：骑别的告诉原来的实体
#[test]
fn 骑上动物_告诉一次() {
    let mut r = Rig::seated();
    let pig = r.g.mobs.spawn(sim::mob::Kind::Pig, DVec3::new(2.5, 64.0, 0.5), false, false);
    (r.g.ride, r.g.seat) = (Some(pig), None);
    r.only_one_left();
    assert_eq!(r.g.ride, Some(pig), "应骑在猪上");
    assert!(r.g.seat.is_none(), "不应还坐着");
}

// compat-bridge-seats / 起来 / 正文：睡觉告诉原来的实体
#[test]
fn 上床睡觉_告诉一次() {
    let mut r = Rig::seated();
    let head = IVec3::new(2, 64, 0);
    let b = reg();
    let up = b.with(b.with(b.default_of("red_bed").expect("应有红床"), "facing", "north"), "part", "head");
    r.w.apply(&[(head.to_array(), up), ([2, 64, 1], b.with(up, "part", "foot"))]);
    r.g.lv.day = 18000.0;
    (r.g.ride, r.g.seat) = (None, None);
    r.g.lie_down(head, &r.w);
    assert!(r.g.sleep.is_some(), "前提：夜里点床睡下了");
    r.only_one_left();
    assert!(r.g.sleep.is_some(), "应还睡着");
    assert!(r.g.seat.is_none(), "不应还坐着");
}

// compat-bridge-seats / 起来 / 正文：死亡告诉原来的实体
#[test]
fn 死了起来_告诉一次_重生不再告诉() {
    let mut r = Rig::seated();
    r.g.player.hurt(Cause::Magic, f32::MAX);
    assert!(!r.g.player.alive(), "前提：玩家死了");
    r.ticks(1);
    assert!(r.g.seat.is_none(), "死了应起来");
    r.only_one_left();
    r.g.respawn();
    r.ticks(3);
    assert!(r.g.player.alive() && r.g.seat.is_none(), "重生以后活着、没有坐着");
    assert_eq!(r.v.left, [1], "重生不应再告诉");
}

// compat-bridge-seats / 起来 / 正文：死亡告诉原来的实体（死了还没走一刻就重生）
#[test]
fn 死了马上重生_告诉一次() {
    let mut r = Rig::seated();
    r.g.player.hurt(Cause::Magic, f32::MAX);
    r.g.respawn();
    r.only_one_left();
    assert!(r.g.seat.is_none(), "重生以后不应还坐着");
}

// compat-bridge-seats / 起来 / 正文：传送告诉原来的实体（design.md D7）
#[test]
fn 传送走_告诉一次() {
    let mut r = Rig::seated();
    r.g.teleport(100.5, Some(64.0), 100.5);
    r.only_one_left();
    assert!(r.g.seat.is_none(), "传送以后不应还坐着");
    assert_near(r.g.player.pos, DVec3::new(100.5, 64.0, 100.5), "应留在传送到的地方");
}

// compat-bridge-seats / 起来 / 正文：传送告诉原来的实体（命令改好位置再调 `Game::moved`，design.md D7）
#[test]
fn 被命令传送走_告诉一次() {
    let mut r = Rig::seated();
    let to = DVec3::new(100.5, 64.0, 100.5);
    (r.g.player.pos, r.g.player.old_pos, r.g.player.delta) = (to, to, DVec3::ZERO);
    r.g.moved(sim::commands::Turn::KEEP);
    r.only_one_left();
    assert!(r.g.seat.is_none(), "传送以后不应还坐着");
    assert_near(r.g.player.pos, to, "应留在传送到的地方");
}
