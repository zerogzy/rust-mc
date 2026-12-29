//! 场景测试：刻速接进客户端每帧的循环（openspec 变更 commands-rules，`specs/commands-world-rules/spec.md` 的需求「刻速」，
//! 和「tick 命令」里要真实循环才看得出来的部分）。刻速的纯状态在 `crates/sim/src/tickrate.rs` 自己的测试里，
//! `tick` 各子命令的反馈和返回值在 sim 的命令场景里，这里不重复。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 走刻用游戏每帧的入口 `Controller::frame`，不开声卡；世界是 `testkit::Flat`（y < 64 是石头）；
//! - 命令走 `vanilla_commands::execute`，4 级权限，在两帧之间执行；
//! - 「游戏刻」看 `lv.time`（世界每走一刻加 1），「玩家的刻数」看 `game.ticks`，「一天里的时刻」看 `game.time.now()`；
//! - 按秒推进时每帧 1/60 秒，最后多给 1 微秒，免得浮点误差让最后一刻差一点点没走；
//! - 刻速超过 20 和冲刺时，补跑世界受真实时间的预算限制（一帧 15 毫秒），所以只看若干帧以后的总数，不看某一帧跑了几刻；
//! - 存档在系统临时目录的 `rmc-test-` 目录里真的建世界、关掉、重新打开，测完删掉。

use crate::camera::Controller;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::player::GameMode;

// ---------------- 辅助 ----------------

/// 玩家站的地方。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 每帧多少秒。
const FRAME: f64 = 1.0 / 60.0;
/// 冲刺结束时聊天栏里的那句（测试里没有语言文件，显示的就是语言键）。
const REPORT: &str = "commands.tick.sprint.report";

/// 一局游戏：生存玩家站在平地上，世界时间 1000，倍速 1。
struct Play {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

/// 一个时刻的读数。
#[derive(Clone, Copy, Debug, PartialEq)]
struct At {
    /// 游戏刻（`lv.time`）。
    world: i64,
    /// 玩家的刻数（`game.ticks`）。
    player: i64,
    /// 一天里的时刻（世界时间）。
    day: f64,
}

impl Play {
    fn new() -> Self {
        Self::build(None)
    }

    /// 带着一个数据包：载入时建记分项 `t`、`n` 记成 0，每刻给 `n` 加 1。
    fn with_counter() -> Self {
        let mut p = Self::build(Some(counter_engine()));
        assert_eq!(p.score(), 1, "前提：载入时记成 0，头一刻加了 1");
        p.frame(0.05);
        assert_eq!(p.score(), 2, "前提：每刻加 1");
        p
    }

    /// `engine` = 换上这个命令引擎（要在走头一刻之前换）。
    fn build(engine: Option<sim::commands::Commands>) -> Self {
        let mut c = Controller::new(FEET, GameMode::Survival);
        c.game.place(FEET, 0.0, 0.0);
        c.game.player.flying = false;
        c.game.allow_commands = true;
        c.game.time.set(1000.0);
        c.game.time.speed = 1.0;
        c.game.time.paused = false;
        if let Some(e) = engine {
            c.game.cmd.engine = e;
        }
        let mut p = Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        assert_eq!(p.c.game.lv.tick.rate(), 20.0, "前提：刻速默认 20");
        assert!(!p.c.game.lv.tick.is_frozen() && !p.c.game.lv.tick.is_sprinting(), "前提：没冻结、没在冲刺");
        // 先走一刻，后面的读数都从整刻开始
        let was = p.at();
        p.frame(0.05);
        let now = p.at();
        assert_eq!((now.world, now.player), (was.world + 1, was.player + 1), "前提：0.05 秒的一帧正好一刻");
        assert!((now.day - was.day - 1.0).abs() < 1e-6, "前提：一刻世界时间走 1，实际从 {} 到 {}", was.day, now.day);
        p
    }

    fn frame(&mut self, dt: f64) {
        self.c.frame(dt, &mut self.w, &mut self.fx);
    }

    /// 过 `secs` 秒：每帧 [`FRAME`] 秒，最后多给 1 微秒。
    fn run(&mut self, secs: f64) {
        let n = (secs / FRAME).round() as u32;
        assert!((n as f64 * FRAME - secs).abs() < 1e-9, "前提：{secs} 秒是整数帧");
        for _ in 0..n {
            self.frame(FRAME);
        }
        self.frame(1e-6);
    }

    /// 玩家执行一行（不带斜杠），不许报错。
    fn ok(&mut self, line: &str) {
        let out = crate::vanilla_commands::execute(line, PermissionLevel::Owners, &mut self.c, &mut self.w);
        assert!(out.error.is_none(), "`{line}` 报错：{:?}", out.error);
    }

    fn at(&self) -> At {
        At { world: self.c.game.lv.time as i64, player: self.c.game.ticks as i64, day: self.c.game.time.now() }
    }

    /// 每刻函数加出来的分数。
    fn score(&self) -> i32 {
        self.c.game.cmd.engine.scoreboard.get("n", "t").expect("n 应有分数")
    }

    /// 在 `pos` 放一个掉落物（石头，捡不起来），返回它在列表里的下标。
    fn item(&mut self, pos: DVec3) -> usize {
        let stone = Stack::named("stone", 1).expect("应有石头");
        self.c.game.drops.spawn_item(pos, DVec3::ZERO, stone, 30000);
        self.c.game.drops.list.len() - 1
    }

    /// 聊天栏里有几条冲刺结束的那句。
    fn reports(&mut self) -> usize {
        self.c.news();
        self.c.replica.chat.lines.iter().filter(|l| l.to_string().contains(REPORT)).count()
    }

    fn clear_chat(&mut self) {
        self.c.news();
        self.c.replica.chat.lines.clear();
    }
}

/// 装着计数数据包的命令引擎（数据包写在 `rmc-test-` 临时目录里，读完就删）。
fn counter_engine() -> sim::commands::Commands {
    let hooks = sim::hooks::build(&[], &sim::hooks::Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let root = crate::save::testkit::temp_root("tick-rate-pack");
    for (path, text) in [
        ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#),
        ("data/minecraft/tags/function/load.json", r#"{"values":["t:init"]}"#),
        ("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#),
        ("data/t/function/init.mcfunction", "scoreboard objectives add t dummy\nscoreboard players set n t 0\n"),
        ("data/t/function/tick.mcfunction", "scoreboard players add n t 1\n"),
    ] {
        let f = root.join("rmc-test-pack").join(path);
        std::fs::create_dir_all(f.parent().expect("应有上级目录")).expect("建数据包目录");
        std::fs::write(f, text).expect("写数据包文件");
    }
    let engine = sim::commands::Commands::new(Some(root.clone()), &hooks);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(engine.functions(), ["t:init", "t:tick"], "前提：数据包的两个函数载入了");
    engine
}

// ---------------- 一刻多长 ----------------

// commands-world-rules / 刻速 / （需求正文：一刻的长度是 max(50 ms, 1000/刻速 ms)，默认 20）
#[test]
fn 默认每_50_毫秒一刻() {
    let mut p = Play::new();
    let was = p.at();
    p.frame(0.049);
    assert_eq!(p.at(), was, "49 毫秒还不到一刻，什么都不该走");
    p.frame(0.002);
    let now = p.at();
    assert_eq!((now.world, now.player), (was.world + 1, was.player + 1), "过了 50 毫秒应正好走一刻");

    let was = p.at();
    p.run(1.0);
    let now = p.at();
    assert_eq!(now.player - was.player, 20, "1 秒玩家应走 20 刻");
    assert_eq!(now.world - was.world, 20, "1 秒游戏刻应多 20");
    assert!((now.day - was.day - 20.0).abs() < 1e-6, "1 秒世界时间应走 20，实际走了 {}", now.day - was.day);
}

// commands-world-rules / 刻速 / 刻速低于 20
#[test]
fn 刻速_10_时一刻_100_毫秒() {
    let mut p = Play::new();
    p.ok("tick rate 10");
    assert_eq!(p.c.game.lv.tick.rate(), 10.0, "前提：刻速改成了 10");

    // 一刻 100 毫秒
    let was = p.at();
    p.frame(0.099);
    assert_eq!(p.at(), was, "99 毫秒还不到一刻，什么都不该走");
    p.frame(0.002);
    let now = p.at();
    assert_eq!((now.world, now.player), (was.world + 1, was.player + 1), "过了 100 毫秒应正好走一刻");

    let was = p.at();
    p.run(2.0);
    let now = p.at();
    let (world, player) = (now.world - was.world, now.player - was.player);
    assert!((18..=22).contains(&world), "刻速 10 过 2 秒，游戏刻应多 20 左右（18～22），实际多了 {world}");
    assert_eq!(player, world, "玩家的刻数应和游戏刻一样多");
    assert!((now.day - was.day - world as f64).abs() < 1e-6, "世界时间应跟着游戏刻走 {world}，实际走了 {}", now.day - was.day);

    // 同样的帧时间，刻速 20 时多一倍
    p.ok("tick rate 20");
    let was = p.at();
    p.run(2.0);
    let fast = p.at().world - was.world;
    assert!((38..=42).contains(&fast), "对照：刻速 20 过 2 秒，游戏刻应多 40 左右，实际多了 {fast}");
}

// commands-world-rules / 刻速 / 刻速高于 20
#[test]
fn 刻速_100_时世界每秒_100_刻_玩家还是_20() {
    let mut p = Play::with_counter();
    // 远处地上放一个掉落物：它的年龄每个世界刻加 1
    let i = p.item(DVec3::new(8.5, 64.0, 0.5));
    p.frame(0.05);
    p.ok("tick rate 100");
    assert_eq!(p.c.game.lv.tick.rate(), 100.0, "前提：刻速改成了 100");

    let (was, score, age) = (p.at(), p.score(), p.c.game.drops.list[i].age);
    p.run(1.0);
    let now = p.at();
    let (world, player) = (now.world - was.world, now.player - was.player);
    assert!((90..=110).contains(&world), "刻速 100 过 1 秒，游戏刻应多 100 左右（90～110），实际多了 {world}");
    assert!((19..=21).contains(&player), "玩家的刻数应是 20 左右，实际是 {player}");
    // 世界的各部分都跟着游戏刻走
    assert!((now.day - was.day - world as f64).abs() < 1e-6, "世界时间应走 {world}，实际走了 {}", now.day - was.day);
    assert_eq!((p.score() - score) as i64, world, "每刻函数应跑 {world} 次");
    assert_eq!((p.c.game.drops.list[i].age - age) as i64, world, "掉落物应走 {world} 刻");
}

// ---------------- 冻结 ----------------

// commands-world-rules / 刻速 / 冻结时世界不动
#[test]
fn 冻结时世界不动_玩家照动() {
    let mut p = Play::new();
    // 半空中的一头猪和一个掉落物：世界在走时它们往下掉
    let pig = sim::mob::Kind::named("pig").expect("应有猪");
    let id = p.c.game.mobs.spawn(pig, DVec3::new(3.5, 200.0, 0.5), false, false);
    let i = p.item(DVec3::new(-3.5, 200.0, 0.5));
    let mob = |p: &Play| p.c.game.mobs.find(id).map(|k| p.c.game.mobs.list[k].pos).expect("猪应还在");
    for _ in 0..3 {
        p.frame(0.05);
    }
    assert!(mob(&p).y < 200.0, "前提：没冻结时猪在往下掉，实际在 {}", mob(&p));
    assert!(p.c.game.drops.list[i].pos.y < 200.0, "前提：没冻结时掉落物在往下掉，实际在 {}", p.c.game.drops.list[i].pos);
    // 排一个 10 刻以后的计划刻
    let spot = IVec3::new(3, 63, 3);
    p.c.game.lv.schedule(spot, 10, 0, false);
    let waits = |p: &Play| p.c.game.lv.waiting().iter().find(|t| t.2 == spot).map(|t| t.0);
    assert_eq!(waits(&p), Some(10), "前提：计划刻排上了，还差 10 刻");

    p.ok("tick freeze");
    assert!(p.c.game.lv.tick.is_frozen(), "前提：冻结了");
    let (was, pig_at, item_at, age, feet) = (p.at(), mob(&p), p.c.game.drops.list[i].pos, p.c.game.drops.list[i].age, p.c.game.player.pos);
    assert!(pig_at.y > 100.0 && item_at.y > 100.0, "前提：冻结时猪和掉落物还在半空：{pig_at}、{item_at}");

    // 过 100 刻的时间，其间玩家往前走
    p.c.keys.forward = true;
    p.run(5.0);
    p.c.keys.forward = false;
    let now = p.at();
    assert_eq!(now.player - was.player, 100, "前提：玩家走了 100 刻");
    assert_eq!(now.world, was.world, "冻结时游戏刻不该走");
    assert_eq!(now.day, was.day, "冻结时一天里的时刻不该走");
    assert_eq!(mob(&p), pig_at, "冻结时生物不该动");
    assert_eq!(p.c.game.drops.list[i].pos, item_at, "冻结时掉落物不该动");
    assert_eq!(p.c.game.drops.list[i].age, age, "冻结时掉落物的年龄不该涨");
    assert_eq!(waits(&p), Some(10), "冻结时排着的计划刻不该执行，也不该更近");
    let moved = (p.c.game.player.pos - feet).with_y(0.0).length();
    assert!(moved > 10.0, "玩家按着前进走了 100 刻，位置应变了十几格，实际只挪了 {moved}");

    // 对照：解冻以后世界接着走，计划刻到点执行
    p.c.game.place(FEET, 0.0, 0.0);
    p.ok("tick unfreeze");
    for _ in 0..12 {
        p.frame(0.05);
    }
    assert_eq!(p.at().world, was.world + 12, "对照：解冻以后 12 刻，游戏刻多 12");
    assert_eq!(waits(&p), None, "对照：解冻以后计划刻到点执行了");
    assert!(p.c.game.drops.list[i].pos.y < item_at.y, "对照：解冻以后掉落物接着往下掉");
}

// commands-world-rules / 刻速 / 冻结时走几刻
#[test]
fn 冻结时走_5_刻就停() {
    let mut p = Play::new();
    let i = p.item(DVec3::new(8.5, 64.0, 0.5));
    p.frame(0.05);
    p.ok("tick freeze");
    p.frame(0.05);
    let (was, age) = (p.at(), p.c.game.drops.list[i].age);
    p.frame(0.05);
    assert_eq!(p.at().world, was.world, "前提：冻结着，游戏刻不走");

    let was = p.at();
    p.ok("tick step 5");
    p.run(5.0);
    let now = p.at();
    assert_eq!(now.player - was.player, 100, "前提：过了 100 刻的时间");
    assert_eq!(now.world - was.world, 5, "要求走 5 刻，游戏刻应正好多 5");
    assert!((now.day - was.day - 5.0).abs() < 1e-6, "世界时间应正好走 5，实际走了 {}", now.day - was.day);
    assert_eq!(p.c.game.drops.list[i].age - age, 5, "掉落物应正好走 5 刻");
    assert!(p.c.game.lv.tick.is_frozen() && !p.c.game.lv.tick.is_stepping(), "走完以后还是冻结的，不再走刻");
}

// commands-world-rules / 刻速 / 冻结时函数照跑
#[test]
fn 冻结时每刻函数照跑() {
    let mut p = Play::with_counter();
    p.ok("tick freeze");
    let (was, score) = (p.at(), p.score());
    p.run(1.0);
    let now = p.at();
    assert_eq!(now.player - was.player, 20, "前提：过了 20 刻的时间");
    assert_eq!(now.world, was.world, "前提：冻结着，游戏刻没走");
    assert_eq!(p.score() - score, 20, "冻结时每刻函数照跑，分数应多 20");
}

// ---------------- 冲刺 ----------------

// commands-world-rules / 刻速 / 冲刺
//
// 每帧 1/60 秒：冲刺开始后的头一帧里没有玩家的刻。
#[test]
fn 冻结着冲刺_200_刻() {
    sprint_frozen(FRAME);
}

// commands-world-rules / 刻速 / 冲刺
//
// 每帧 0.05 秒：冲刺当中每帧都有一个玩家的刻，它不该让世界多走。
#[test]
fn 冻结着冲刺_200_刻_每帧都有玩家的刻() {
    sprint_frozen(0.05);
}

/// 冻结着的世界冲刺 200 刻，每帧 `dt` 秒，等它结束。
fn sprint_frozen(dt: f64) {
    let mut p = Play::new();
    p.ok("tick freeze");
    p.frame(0.05);
    let was = p.at();
    p.frame(0.05);
    assert_eq!(p.at().world, was.world, "前提：冻结着，游戏刻不走");

    let was = p.at();
    p.ok("tick sprint 200");
    assert!(p.c.game.lv.tick.is_sprinting(), "前提：开始冲刺了");
    p.clear_chat();
    // 等它结束：补跑受真实时间的预算限制，要几帧说不准
    let mut frames = 0;
    while p.c.game.lv.tick.is_sprinting() {
        assert!(frames < 1200, "1200 帧了冲刺还没结束，游戏刻多了 {}", p.at().world - was.world);
        p.frame(dt);
        frames += 1;
    }
    let done = p.at();
    // 原版 `MinecraftServer.runServer` 先问 `checkShouldSprintThisTick`（看上一刻的 `runGameElements`，冻结时是 false，不计数），
    // 再 `tickServer`（这时已经解冻，世界照走）：头一刻不算在冲刺里，所以是 201
    assert_eq!(done.world - was.world, 201, "每帧 {dt} 秒：冲刺 200 刻，加上解冻的那一刻，游戏刻应正好多 201（用了 {frames} 帧，其间玩家走了 {} 刻）", done.player - was.player);
    assert!((done.day - was.day - 201.0).abs() < 1e-6, "世界时间应正好走 201，实际走了 {}", done.day - was.day);
    assert!(p.c.game.lv.tick.is_frozen(), "冲刺结束后世界应还是冻结的");
    assert_eq!(p.reports(), 1, "聊天栏应有一条 {REPORT}：{:?}", p.c.replica.chat.lines);
    // 冲刺时玩家还是每秒 20 刻
    let most = (frames as f64 * dt / 0.05).ceil() as i64;
    assert!(done.player - was.player <= most, "冲刺的 {frames} 帧里玩家最多走 {most} 刻，实际走了 {}", done.player - was.player);

    // 结束以后接着冻结：再过 1 秒，世界不动，也不再报一次
    p.run(1.0);
    let now = p.at();
    assert_eq!(now.player - done.player, 20, "前提：又过了 20 刻的时间");
    assert_eq!(now.world, done.world, "冲刺结束后世界冻结着，游戏刻不该再走");
    assert_eq!(p.reports(), 1, "冲刺结束的那句只该有一条");
}

// commands-world-rules / tick 命令 / 冲刺和停止冲刺（要真实循环的部分：停下来以后不再补跑，那句出现在聊天栏）
#[test]
fn 停止冲刺以后恢复平常的速度() {
    let mut p = Play::new();
    p.ok("tick sprint 1d");
    assert!(p.c.game.lv.tick.is_sprinting(), "前提：开始冲刺了");
    p.clear_chat();
    let was = p.at();
    for _ in 0..6 {
        p.frame(FRAME);
    }
    let mid = p.at();
    assert!(p.c.game.lv.tick.is_sprinting(), "前提：一天的冲刺 6 帧跑不完");
    assert!(mid.world - was.world > 2, "冲刺时 0.1 秒里世界应走得比平常的 2 刻多，实际走了 {}", mid.world - was.world);
    assert!(mid.player - was.player <= 2, "冲刺时玩家还是每秒 20 刻：0.1 秒最多 2 刻，实际 {}", mid.player - was.player);

    p.ok("tick sprint stop");
    assert!(!p.c.game.lv.tick.is_sprinting() && !p.c.game.lv.tick.is_frozen(), "停止冲刺以后不在冲刺，也没冻结");
    // 把停下来那一帧的零头走掉，再量 1 秒
    p.frame(FRAME);
    assert_eq!(p.reports(), 1, "停止冲刺以后聊天栏应有一条 {REPORT}：{:?}", p.c.replica.chat.lines);
    let was = p.at();
    p.run(1.0);
    let now = p.at();
    assert_eq!(now.player - was.player, 20, "前提：过了 20 刻的时间");
    assert_eq!(now.world - was.world, 20, "停止冲刺以后世界应回到每秒 20 刻");
    assert_eq!(p.reports(), 1, "冲刺结束的那句只该有一条");
}

// ---------------- 存档 ----------------

mod saved {
    use super::*;
    use crate::gui::menu::NewWorld;
    use crate::options::Options;
    use crate::save::{self, testkit::temp_root};
    use crate::session::{self, Config, Info, Opened};
    use sim::hooks::{Env, build};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// 存档根目录下的世界目录名。
    const NAME: &str = "rmc-test-world";

    /// 临时目录里的一个超平坦世界，没有模组（照 `scenario_vanilla_commands.rs` 的测试台）。
    struct Game {
        o: Option<Opened>,
        hooks: Arc<sim::hooks::Hooks>,
        pools: Arc<jobs::Pools>,
        options: Options,
        root: PathBuf,
    }

    impl Game {
        fn new(tag: &str) -> Self {
            let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
            Self {
                o: None,
                hooks: Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")),
                pools: Arc::new(jobs::build_pools(&topo)),
                options: Options::default(),
                root: temp_root(tag),
            }
        }

        fn open(&mut self, new: Option<&NewWorld>) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("打不开存档：{e}"));
            assert_eq!(l.world.is_none(), new.is_some(), "前提：新世界还没有 world.json，读档时已经有了");
            let root: &Path = &self.root;
            let cfg = Config { root, view: 2, lod_levels: 1, pools: self.pools.clone(), options: &self.options, seed: 7, preset: "minecraft:flat", settings: None, bench: false, eye: 0.0, start: None, time: None, hooks: self.hooks.clone() };
            self.o = Some(session::open(&cfg, Some(l), new, NAME).expect("打开世界"));
        }

        /// 保存并关闭，等写完。
        fn close(&mut self) {
            let mut o = self.o.take().expect("世界没打开");
            session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
        }

        fn opened(&mut self) -> &mut Opened {
            self.o.as_mut().expect("世界没打开")
        }

        /// 玩家执行一行，不许报错。
        fn ok(&mut self, line: &str) {
            let o = self.opened();
            let out = crate::vanilla_commands::execute(line, PermissionLevel::Owners, &mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod));
            assert!(out.error.is_none(), "`{line}` 报错：{:?}", out.error);
        }

        /// (刻速, 冻结着)。
        fn rate(&mut self) -> (f32, bool) {
            let t = &self.opened().camera.game.lv.tick;
            (t.rate(), t.is_frozen())
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            if let Some(mut o) = self.o.take()
                && let Some(mut s) = o.save.take()
            {
                s.finish();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    // commands-world-rules / 刻速 / 刻速不存档
    #[test]
    fn 刻速不存档() {
        let mut g = Game::new("tick-rate-save");
        g.open(Some(&NewWorld { name: NAME.into(), seed: 7, creative: false, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None }));
        assert_eq!(g.rate(), (20.0, false), "前提：新世界刻速 20，没有冻结");
        g.ok("tick rate 40");
        g.ok("tick freeze");
        assert_eq!(g.rate(), (40.0, true), "前提：刻速改成了 40，冻结了");

        g.close();
        g.open(None);
        assert_eq!(g.rate(), (20.0, false), "读回来刻速应是 20，没有冻结");
    }
}
