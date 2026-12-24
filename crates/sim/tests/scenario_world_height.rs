//! 场景测试：命令按世界高度检查（openspec 变更 vanilla-terrain，specs/world-height/spec.md 的「命令按世界高度检查」）。
//!
//! 现有世界用 `modtest::commandhost::CommandGame`（世界没写 `height()`，是默认的 0 到 2047；y < 64 是石头，其余空气）。
//! 原版世界用 [`DeepGame`]：命令引擎、玩家这些还是 `CommandGame` 的，世界换成 [`Deep`]（最低 −64，高 384，全是空气）。
//! 别的几条需求在 crates/world/tests/scenario_world_height.rs。

use glam::{DVec3, IVec3};
use modtest::block;
use modtest::commandhost::{CommandGame, TestHost};
use sim::commands::{Host, Outcome, TitleCmd};
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::Player;
use std::collections::HashMap;
use world::{AIR, BEDROCK, BlockId, LevelHeight};

// ---------------- 原版高度的测试世界 ----------------

/// 最低 −64、高 384 的世界：里面全是空气，下面读到基岩，上面读到空气。
#[derive(Default)]
struct Deep {
    /// 写回来的每一格，超出范围的也照样记下，好看出命令有没有写到外面。
    written: HashMap<IVec3, BlockId>,
}

impl View for Deep {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            ..-64 => BEDROCK,
            320.. => AIR,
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
    fn message(&mut self, text: String, color: Option<u32>) {
        self.rest.message(text, color)
    }
    fn title(&mut self, t: TitleCmd) {
        self.rest.title(t)
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        self.rest.translate(key, args)
    }
    fn item_name(&self, id: BlockId) -> String {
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
