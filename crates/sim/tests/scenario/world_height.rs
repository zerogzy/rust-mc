//! 场景测试：命令按世界高度检查（openspec 变更 vanilla-terrain，specs/world-height/spec.md 的「命令按世界高度检查」）。
//!
//! 现有世界用 `modtest::commandhost::CommandGame`（世界没写 `height()`，是默认的 0 到 2047；y < 64 是石头，其余空气）。
//! 原版世界用 [`DeepGame`]：命令引擎、玩家这些还是 `CommandGame` 的，世界换成 [`Deep`]（最低 −64，高 384，全是空气）。
//!
//! 「最低高度以下是虚空」的「挖穿以后掉下去」和「掉出世界」里玩家、生物的场景出自 openspec 变更 vanilla-parity-2
//! （specs/world-height/spec.md）：超平坦世界用 [`Slab`]（0 到 2047，只有 y = 0 一层基岩）。要停在某个高度的，每刻先把位置放回去，
//! 再走一刻 `Player::live`（玩家）或 `Mobs::tick`（生物）。
//! 别的几条需求在 crates/world/tests/scenario/world_height.rs，掉落物的场景在 crates/game/tests/scenario/world_void.rs。

use glam::{DVec3, IVec3};
use modtest::block;
use modtest::commandhost::{CommandGame, TestHost};
use sim::commands::{Host, Outcome, Titled};
use sim::hooks::command::{PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::{Env, Kind, Land, Mobs};
use sim::place::Edits;
use sim::player::{GameMode, Keys, Options, Player};
use std::collections::HashMap;
use world::{AIR, BEDROCK, BlockId, LevelHeight};

// ---------------- 原版高度的测试世界 ----------------

/// 最低 −64、高 384 的世界：里面全是空气，下面和上面也读到空气。
#[derive(Default)]
struct Deep {
    /// 写回来的每一格，超出范围的也照样记下，好看出命令有没有写到外面。
    written: HashMap<IVec3, BlockId>,
}

impl View for Deep {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            ..-64 | 320.. => AIR,
            _ => self.written.get(&p).copied().unwrap_or(AIR),
        }
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).expect("−64、384 是对的高度")
    }
}

/// 命令看到的一局：世界是 [`Deep`]，别的交给 [`TestHost`]。
struct DeepHost<'a> {
    rest: &'a mut TestHost,
    world: &'a mut Deep,
}

impl Host for DeepHost<'_> {
    fn view(&self) -> &dyn View {
        &*self.world
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(&mut self.rest.game.mobs, &*self.world)
    }
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits)) {
        let mut e = Edits::new(&*self.world, &mut self.rest.game.lv);
        f(&mut e);
        e.flush();
        let changed = e.finish();
        drop(e);
        self.world.written.extend(changed.into_iter().map(|(p, b)| (IVec3::from(p), b)));
    }

    // 下面的和世界高度无关，原样转给 TestHost
    fn level(&self) -> &Level {
        self.rest.level()
    }
    fn level_mut(&mut self) -> &mut Level {
        self.rest.level_mut()
    }
    fn player(&self) -> &Player {
        self.rest.player()
    }
    fn player_mut(&mut self) -> &mut Player {
        self.rest.player_mut()
    }
    fn mobs(&self) -> &Mobs {
        self.rest.mobs()
    }
    fn clock(&self) -> i64 {
        self.rest.clock()
    }
    fn set_clock(&mut self, t: i64) {
        self.rest.set_clock(t)
    }
    fn slot(&self, i: usize) -> Slot {
        self.rest.slot(i)
    }
    fn set_slot(&mut self, i: usize, s: Slot) {
        self.rest.set_slot(i, s)
    }
    fn selected(&self) -> usize {
        self.rest.selected()
    }
    fn give(&mut self, s: Stack) -> u8 {
        self.rest.give(s)
    }
    fn message(&mut self, text: Text) {
        self.rest.message(text)
    }
    fn title(&mut self, t: Titled) {
        self.rest.title(t)
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        self.rest.translate(key, args)
    }
    fn item_name(&self, id: BlockId) -> Text {
        self.rest.item_name(id)
    }
    fn spawn_point(&self) -> DVec3 {
        self.rest.spawn_point()
    }
}

/// 原版高度的一局。
struct DeepGame {
    game: CommandGame,
    world: Deep,
}

impl DeepGame {
    fn new() -> Self {
        Self { game: CommandGame::new(), world: Deep::default() }
    }

    /// 玩家以 2 级权限执行一行（不带斜杠）。
    fn run(&mut self, line: &str) -> Outcome {
        let mut host = DeepHost { rest: &mut self.game.host, world: &mut self.world };
        self.game.commands.execute(&mut host, line, PermissionLevel::Gamemasters)
    }
}

// ---------------- 辅助 ----------------

/// 这一行成功了，返回 `value`。
fn assert_ok(o: &Outcome, value: i32, line: &str) {
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results, [(true, value)], "{line} 的结果");
}

/// 这一行因为位置在世界外面失败（26.3 `BlockPosArgument.ERROR_OUT_OF_WORLD`）。
fn assert_out_of_world(o: &Outcome, line: &str) {
    let e = o.error.as_ref().unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    assert_eq!(e.key(), Some("argument.pos.outofworld"), "{line} 的报错");
    assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
}

// ---------------- 命令按世界高度检查 ----------------

/// world-height / 命令按世界高度检查 / 原版世界的边界
#[test]
fn overworld_bounds() {
    let mut g = DeepGame::new();
    let stone = block("stone");
    let lowest = IVec3::new(0, -64, 0);
    assert_eq!(g.world.block(lowest), AIR, "执行之前要是空气");

    let line = "setblock 0 -64 0 stone";
    assert_ok(&g.run(line), 1, line);
    assert_eq!(g.world.block(lowest), stone, "y = −64 的方块要变成石头");
    let before = g.world.written.clone();

    let line = "setblock 0 -65 0 stone";
    let outside = g.run(line);
    assert_out_of_world(&outside, line);
    assert_eq!(g.world.written, before, "失败的那条不能动方块");

    // 和现有世界里越界时的一样
    let existing = CommandGame::new().run("setblock 0 -1 0 stone");
    assert_eq!(outside.error, existing.error, "两种世界越界的报错");
    assert_eq!(outside.feedback, existing.feedback, "两种世界越界时聊天栏里的话");
}

/// world-height / 命令按世界高度检查 / 原版世界的边界（需求里的另外两处：`fill` 和执行条件；还有最高一格）
#[test]
fn overworld_bounds_for_fill_and_conditions() {
    let mut g = DeepGame::new();
    let stone = block("stone");

    let line = "fill 0 -64 0 0 -63 0 stone";
    assert_ok(&g.run(line), 2, line);
    let line = "setblock 0 319 0 stone";
    assert_ok(&g.run(line), 1, line);
    for y in [-64, -63, 319] {
        assert_eq!(g.world.block(IVec3::new(0, y, 0)), stone, "y = {y} 要是石头");
    }
    let line = "execute if block 0 -64 0 stone";
    assert_ok(&g.run(line), 1, line);

    let before = g.world.written.clone();
    for line in ["fill 0 -65 0 0 -63 0 dirt", "fill 0 319 0 0 320 0 dirt", "setblock 0 320 0 stone", "execute if block 0 -65 0 bedrock", "execute if block 0 320 0 air"] {
        assert_out_of_world(&g.run(line), line);
        assert_eq!(g.world.written, before, "{line} 失败了不能动方块");
    }
}

/// world-height / 命令按世界高度检查 / 现有世界的边界
#[test]
fn existing_world_bounds() {
    let mut g = CommandGame::new();
    assert_eq!(View::height(&g.host.game.world), LevelHeight::TALL, "测试世界要是默认高度");

    let below = g.block(0, -1, 0);
    // 换一种方块再试一次：测试世界的 y = −1 本来就读到石头，放石头看不出变没变
    for line in ["setblock 0 -1 0 stone", "setblock 0 -1 0 gold_block"] {
        assert_out_of_world(&g.run(line), line);
        assert_eq!(g.block(0, -1, 0), below, "{line} 失败了不能动方块");
    }

    assert!(g.is(0, 2047, 0, "air"), "执行之前要是空气");
    let line = "setblock 0 2047 0 stone";
    assert_ok(&g.run(line), 1, line);
    assert!(g.is(0, 2047, 0, "stone"), "y = 2047 的方块要变成石头");
}

// ---------------- 虚空 ----------------

/// 超平坦世界最底下那一段：0 到 2047，y = 0 是一层基岩，其余（包括最低高度以下）是空气。
#[derive(Default)]
struct Slab {
    /// 挖掉的那一格。
    dug: Option<IVec3>,
}

impl View for Slab {
    fn block(&self, p: IVec3) -> BlockId {
        if p.y == 0 && self.dug != Some(p) { BEDROCK } else { AIR }
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::TALL
    }
}

/// 站在 (0.5, `y`, 0.5)、没在飞、满血的玩家。
fn player(y: f64, mode: GameMode) -> Player {
    modtest::install_test_mods();
    let p = Player::new(DVec3::new(0.5, y, 0.5), mode);
    assert!(!p.flying, "前提：没在飞");
    assert_eq!((p.vitals.health, p.vitals.cooldown), (20.0, 0), "前提：20 点血，没有无敌时间");
    p
}

/// 玩家不按键走 `n` 刻，返回每一刻之后的 y。
fn fall(p: &mut Player, w: &Slab, n: usize) -> Vec<f64> {
    (0..n)
        .map(|_| {
            p.tick(&Land(w), Keys::default(), &Options::default());
            p.pos.y
        })
        .collect()
}

/// 玩家停在高度 `y` 过一刻。
fn live_at(p: &mut Player, w: &impl View, y: f64) {
    p.pos = DVec3::new(0.5, y, 0.5);
    p.old_pos = p.pos;
    p.delta = DVec3::ZERO;
    p.live(&Land(w));
}

/// world-height / 最低高度以下是虚空 / 挖穿以后掉下去
#[test]
fn falls_through_the_dug_bottom() {
    let mut w = Slab::default();
    let mut p = player(1.0, GameMode::Creative);

    // 对照：不挖就一直站在基岩上
    let ys = fall(&mut p, &w, 40);
    assert!(ys.iter().all(|&y| y == 1.0), "没挖时要站在 y = 1，实际 {ys:?}");
    assert!(p.on_ground, "没挖时要踩着地");

    w.dug = Some(IVec3::ZERO);
    assert_eq!(w.block(IVec3::ZERO), AIR, "前提：脚下那格挖掉了");
    let ys = fall(&mut p, &w, 40);
    let mut last = 1.0;
    for (i, &y) in ys.iter().enumerate() {
        assert!(y < last, "挖掉以后第 {} 刻没有往下掉：{ys:?}", i + 1);
        last = y;
    }
    assert!(last < -20.0, "40 刻要掉到 −20 以下，实际 {last}");
    assert!(!p.on_ground, "下面没有东西接住");
}

// ---------------- 掉出世界 ----------------

/// world-height / 掉出世界 / 创造模式的玩家
#[test]
fn void_kills_creative_player() {
    let w = Slab::default();
    let mut p = player(-70.0, GameMode::Creative);
    for _ in 0..60 {
        live_at(&mut p, &w, -70.0);
    }
    assert_eq!(p.vitals.dead.as_deref(), Some("death.attack.outOfWorld"), "60 刻以后要死于掉出世界，血量 {}", p.vitals.health);
}

/// world-height / 掉出世界 / 刚好在线上
#[test]
fn void_starts_below_the_line() {
    let w = Deep::default();
    let mut p = player(-128.0, GameMode::Survival);
    live_at(&mut p, &w, -128.0);
    assert_eq!(p.vitals.health, 20.0, "y = −128 刚好在线上，不受伤");
    live_at(&mut p, &w, -128.5);
    assert_eq!(p.vitals.health, 16.0, "y = −128.5 要少 4 点血");
}

/// world-height / 掉出世界 / 生物
#[test]
fn void_hurts_then_kills_pig() {
    modtest::install_test_mods();
    let w = Slab::default();
    let at = DVec3::new(0.5, -70.0, 0.5);
    let mut mobs = Mobs::new(1);
    let id = mobs.spawn(Kind::Pig, at, false, false);
    assert_eq!(mobs.get(id).map(|m| m.health), Some(10.0), "前提：猪 10 点血");

    // 玩家在猪旁边 3 格，猪不会因为离得远被清掉；这个世界没有草地，又是白天，不会自然生成动物。
    // 就算生成了也不影响：下面只按编号看这头猪。
    let near = at + DVec3::X * 3.0;
    let env = Env {
        who: sim::mob::PLAYER,
        pos: near,
        eye: near + DVec3::new(0.0, 1.62, 0.0),
        bbox: sim::Aabb::at_feet(near, 0.6, 1.8),
        seen: true,
        prey: false,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        look: DVec3::Z,
        aim: None,
        day: 6000.0,
        radius: 4,
        rain: false,
        thunder: false,
        clock: 6000,
        time: 0,
    };
    // 把猪放回 y = −70 再走一刻；死了以后可能已经从表里拿掉
    let mut step = || {
        if let Some(i) = mobs.find(id) {
            let m = &mut mobs.list[i];
            (m.pos, m.old, m.vel) = (at, at, DVec3::ZERO);
        }
        mobs.tick(&w, &env);
        mobs.get(id).map(|m| (m.alive(), m.health))
    };

    assert_eq!(step(), Some((true, 6.0)), "过一刻猪还在，血是 6");
    let mut now = None;
    for _ in 0..30 {
        now = step();
    }
    assert!(now.is_none_or(|(alive, _)| !alive), "再过 30 刻猪要死了，实际（活着, 血量）是 {now:?}");
}
