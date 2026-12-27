//! 场景测试：「世界选项」在权威一侧（`game::Game`）生效的部分（openspec 变更 world-options，`specs/world-options/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格只写了一句、没有单独场景的，注明是需求正文或 design.md D1。
//! 按钮、弹窗、输入框的表现由界面那一侧的测试管，这里只测动作和 `Game` 的几个入口。

use game::access::EditWorld;
use game::command::{Lines, RED};
use game::{Action, Game};
use glam::DVec3;
use sim::Blocks;
use sim::gamerules::{DEFS, Difficulty, GameRules, Kind, Rule, is_default, restore, save};
use sim::level::Level;
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 默认模式是生存、难度普通、没锁的世界，生存玩家站在平地上；`commands` = 允不允许命令。
fn game(commands: bool) -> Game {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.on_ground = true;
    g.spawned = true;
    g.allow_commands = commands;
    g.cmd.words = Arc::new(HashMap::from([("commands.gamerule.set".to_string(), "Game rule %s is now set to %s".to_string())]));
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Normal, false), "前提：新世界是普通、没锁");
    assert_eq!((g.lv.default_mode, g.player.mode), (GameMode::Survival, GameMode::Survival), "前提：都是生存");
    g
}

fn act(g: &mut Game, a: Action) {
    let _ = g.act(a, &mut Flat::default());
}

fn difficulty(g: &mut Game, difficulty: Difficulty) {
    act(g, Action::ChangeDifficulty { difficulty });
}

fn lock(g: &mut Game, locked: bool) {
    act(g, Action::LockDifficulty { locked });
}

fn rules(g: &mut Game, entries: &[(Rule, i32)]) {
    act(g, Action::SetGameRules { entries: entries.to_vec() });
}

/// 发一行命令；假翻译，语言键原样返回。
fn run(g: &mut Game, line: &str) -> Lines {
    g.command(line, &mut Flat::default(), &|key: &str, _: &[String]| key.to_string())
}

/// 这一行命令报的是不是「未知命令」。
fn unknown(lines: &Lines) -> bool {
    lines.first() == Some(&("command.unknown.command".to_string(), RED))
}

/// 和默认值不一样的规则。
fn changed(r: &GameRules) -> Vec<(&'static str, i32)> {
    Rule::all().filter(|x| r.get(*x) != x.def().default).map(|x| (x.def().id, r.get(x))).collect()
}

// ---------------- 难度和锁 ----------------

// world-options / 世界选项页 / 应用（权威一侧：改难度的请求）
#[test]
fn 改难度() {
    let mut g = game(true);
    for d in [Difficulty::Hard, Difficulty::Peaceful, Difficulty::Easy, Difficulty::Normal] {
        difficulty(&mut g, d);
        assert_eq!(g.lv.difficulty, d);
    }
    assert!(!g.lv.difficulty_locked, "改难度不该锁上");
}

// world-options / 难度锁 / 锁上（锁上以后改难度的请求不理）
#[test]
fn 锁上以后改难度的请求不理() {
    let mut g = game(true);
    difficulty(&mut g, Difficulty::Hard);
    lock(&mut g, true);
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Hard, true));
    difficulty(&mut g, Difficulty::Easy);
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Hard, true), "锁着时不理");
    // 对照：锁打开以后同样的请求会改
    lock(&mut g, false);
    difficulty(&mut g, Difficulty::Easy);
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Easy, false));
}

// world-options / 难度锁 / 锁了以后用命令改
#[test]
fn 锁了以后用命令改() {
    let mut g = game(true);
    lock(&mut g, true);
    let lines = run(&mut g, "/difficulty peaceful");
    assert!(!unknown(&lines), "前提：命令执行了，实际 {lines:?}");
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Peaceful, true), "命令不看锁，也不开锁");
}

// world-options / 难度锁（design.md D1：难度和锁对单人房主不看权限）
#[test]
fn 不允许命令时照样改难度和锁() {
    let mut g = game(false);
    assert!(unknown(&run(&mut g, "/difficulty peaceful")), "对照：没有权限，命令用不了");
    assert_eq!(g.lv.difficulty, Difficulty::Normal);
    difficulty(&mut g, Difficulty::Hard);
    lock(&mut g, true);
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Hard, true));
}

// ---------------- 游戏规则 ----------------

// world-options / 游戏规则页 / 改两条
#[test]
fn 改两条规则() {
    let mut g = game(true);
    rules(&mut g, &[(Rule::KEEP_INVENTORY, 1), (Rule::RANDOM_TICK_SPEED, 7)]);
    assert_eq!(changed(&g.lv.game_rules), [("keep_inventory", 1), ("random_tick_speed", 7)], "只有这两条变了");
    let tr = |key: &str, args: &[String]| game::command::fill(g.cmd.words[key].clone(), args);
    let said: Vec<_> = g.cmd.chat.iter().map(|t| (t.render(&tr), t.outer_color())).collect();
    let line = |s: &str| (s.to_string(), None);
    assert_eq!(said, [line("Game rule keep_inventory is now set to true"), line("Game rule random_tick_speed is now set to 7")]);
}

// world-options / 游戏规则页（需求正文：玩家有 2 级权限才能改；design.md D1：没有就不理）
#[test]
fn 不允许命令时改不了规则() {
    let entries = [(Rule::KEEP_INVENTORY, 1), (Rule::RANDOM_TICK_SPEED, 7)];
    let mut g = game(false);
    rules(&mut g, &entries);
    assert_eq!(changed(&g.lv.game_rules), []);
    assert!(g.cmd.chat.is_empty(), "不该有新的行：{:?}", g.cmd.chat);
    // 对照：同一局里打开「允许命令」，同样的请求会改
    g.set_world_allow_commands(true);
    rules(&mut g, &entries);
    assert_eq!((changed(&g.lv.game_rules).len(), g.cmd.chat.len()), (2, 2));
}

// world-options / 游戏规则页（design.md D1：值不合规则范围的那一条跳过）
#[test]
fn 超范围的那条跳过() {
    let mut g = game(true);
    // 不合的夹在中间：后面的还要照改
    rules(&mut g, &[(Rule::KEEP_INVENTORY, 1), (Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 9), (Rule::PVP, 2), (Rule::RANDOM_TICK_SPEED, 7)]);
    assert_eq!(changed(&g.lv.game_rules), [("keep_inventory", 1), ("random_tick_speed", 7)]);
    assert_eq!(g.cmd.chat.len(), 2, "跳过的不写：{:?}", g.cmd.chat);
    // 对照：同两条规则，值在范围里就改
    rules(&mut g, &[(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 8), (Rule::PVP, 0)]);
    assert_eq!((g.lv.game_rules.get(Rule::MAX_SNOW_ACCUMULATION_HEIGHT), g.lv.game_rules.on(Rule::PVP)), (8, false));
    assert_eq!(g.cmd.chat.len(), 4);
}

// ---------------- 允许命令的开关 ----------------

// world-options / 允许命令的开关 / 打开
#[test]
fn 打开允许命令() {
    let mut g = game(false);
    g.lv.clock = 5000;
    assert!(unknown(&run(&mut g, "/time set day")), "对照：打开以前用不了");
    assert_eq!(g.lv.clock, 5000);
    g.set_world_allow_commands(true);
    let lines = run(&mut g, "/time set day");
    assert!(!unknown(&lines), "实际 {lines:?}");
    assert_eq!(g.lv.clock.rem_euclid(24000), 1000);
}

// world-options / 允许命令的开关 / 关掉时换回默认模式
#[test]
fn 关掉时换回默认模式() {
    let mut g = game(true);
    g.set_personal_game_type(GameMode::Creative);
    // 对照：应用"开"不换模式
    g.set_world_allow_commands(true);
    assert_eq!((g.player.mode, g.lv.default_mode), (GameMode::Creative, GameMode::Survival));
    g.lv.clock = 5000;
    g.set_world_allow_commands(false);
    assert_eq!((g.player.mode, g.lv.default_mode), (GameMode::Survival, GameMode::Survival));
    let lines = run(&mut g, "/time set day");
    assert!(unknown(&lines), "实际 {lines:?}");
    assert_eq!(g.lv.clock, 5000, "命令不该执行");
}

// world-options / 允许命令的开关（需求正文：换成的是默认游戏模式，不是一律生存）
#[test]
fn 关掉时换成的是默认模式() {
    let mut g = game(true);
    g.set_world_game_type(GameMode::Creative);
    assert_eq!(g.player.mode, GameMode::Survival, "前提：玩家还是生存");
    g.set_world_allow_commands(false);
    assert_eq!(g.player.mode, GameMode::Creative);
}

// ---------------- 游戏模式 ----------------

// world-options / 游戏模式的按钮 / 改默认模式
#[test]
fn 改默认模式不动有权限的玩家() {
    let mut g = game(true);
    g.set_personal_game_type(GameMode::Creative);
    g.set_world_game_type(GameMode::Spectator);
    assert_eq!((g.lv.default_mode, g.player.mode), (GameMode::Spectator, GameMode::Creative));
}

// world-options / 游戏模式的按钮（design.md D1：没有 2 级权限的玩家跟着换；上一条的对照）
#[test]
fn 改默认模式时没有权限的玩家跟着换() {
    let mut g = game(false);
    g.set_world_game_type(GameMode::Spectator);
    assert_eq!((g.lv.default_mode, g.player.mode), (GameMode::Spectator, GameMode::Spectator));
}

// world-options / 游戏模式的按钮 / 改个人模式
#[test]
fn 改个人模式不动默认模式() {
    let mut g = game(true);
    for m in [GameMode::Creative, GameMode::Spectator, GameMode::Survival] {
        g.set_personal_game_type(m);
        assert_eq!((g.player.mode, g.lv.default_mode), (m, GameMode::Survival));
    }
}

// world-options / 游戏模式的按钮 / 一起改（照 design.md D2 的应用次序：允许命令、默认模式、个人模式）
#[test]
fn 一起改() {
    let mut g = game(false);
    g.set_world_allow_commands(true);
    g.set_world_game_type(GameMode::Survival);
    g.set_personal_game_type(GameMode::Creative);
    assert_eq!((g.allow_commands, g.player.mode, g.lv.default_mode), (true, GameMode::Creative, GameMode::Survival));
}

// world-options / 世界选项页（需求正文：前五项显示现在的值；design.md D1 的 `world_options`）
#[test]
fn 现值跟着世界变() {
    let mut g = game(false);
    let mut want = g.world_options();
    assert_eq!((want.difficulty, want.difficulty_locked), (Difficulty::Normal, false));
    assert_eq!((want.default_mode, want.personal_mode), (GameMode::Survival, GameMode::Survival));
    assert_eq!((want.allow_commands, want.gamemaster), (false, false));
    assert_eq!(want.rules, GameRules::default());

    // 一次改一项，整份比：该变的变，别的不变
    g.lv.difficulty = Difficulty::Hard;
    want.difficulty = Difficulty::Hard;
    assert_eq!(g.world_options(), want, "难度");
    g.lv.difficulty_locked = true;
    want.difficulty_locked = true;
    assert_eq!(g.world_options(), want, "锁");
    g.lv.default_mode = GameMode::Spectator;
    want.default_mode = GameMode::Spectator;
    assert_eq!(g.world_options(), want, "默认模式");
    g.player.set_mode(GameMode::Creative);
    want.personal_mode = GameMode::Creative;
    assert_eq!(g.world_options(), want, "个人模式");
    g.allow_commands = true;
    (want.allow_commands, want.gamemaster) = (true, true);
    assert_eq!(g.world_options(), want, "允许命令，权限跟着算");
    assert!(g.lv.game_rules.set(Rule::KEEP_INVENTORY, 1) && want.rules.set(Rule::KEEP_INVENTORY, 1));
    assert_eq!(g.world_options(), want, "规则");
}

// ---------------- 难度锁随存档 ----------------

// world-options / 难度锁 / 随存档
#[test]
fn 难度锁随存档() {
    let mut lv = Level::new(1);
    (lv.difficulty, lv.difficulty_locked) = (Difficulty::Hard, true);
    let v = save(&lv);
    assert_eq!(v["difficulty_locked"], true);
    let mut back = Level::new(1);
    assert!(!back.difficulty_locked, "前提：新的世界没锁");
    restore(&mut back, &v);
    assert_eq!((back.difficulty, back.difficulty_locked), (Difficulty::Hard, true));
}

// world-options / 难度锁（需求正文：没有这一项的存档是没锁；design.md D1：没锁时不写）
#[test]
fn 没有这一项的存档是没锁() {
    let mut lv = Level::new(1);
    lv.difficulty = Difficulty::Hard;
    let v = save(&lv);
    assert!(v.get("difficulty_locked").is_none(), "没锁时不写：{v}");
    // 读到一个原来锁着的世界上，也要变回没锁
    let mut back = Level::new(1);
    back.difficulty_locked = true;
    restore(&mut back, &v);
    assert_eq!((back.difficulty, back.difficulty_locked), (Difficulty::Hard, false));
}

// world-options / 难度锁 / 随存档（只锁了难度时这一份也要写进存档）
#[test]
fn 只锁了难度不算默认() {
    let mut lv = Level::new(1);
    assert!(is_default(&lv, GameMode::Survival), "对照：什么都没改是默认");
    lv.difficulty_locked = true;
    assert!(!is_default(&lv, GameMode::Survival));
}

// ---------------- 规则的类别和写法 ----------------

// world-options / 游戏规则页（需求正文：按类别列出；design.md D3：类别和导出的第 6 列一致）
#[test]
fn 规则的类别和导出一致() {
    let export: HashMap<&str, &str> = include_str!("../../../sim/data/gamerules.txt")
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(f.len(), 6, "{l}");
            (f[0], f[5])
        })
        .collect();
    assert_eq!(export.len(), DEFS.len(), "导出的和表里的条数不一样");
    for r in Rule::all() {
        assert_eq!(Some(&r.category()), export.get(r.def().id), "{}", r.def().id);
    }
}

// world-options / 游戏规则页 / 写错（布尔只认 true、false）
#[test]
fn 布尔规则的写法() {
    let r = Rule::KEEP_INVENTORY;
    assert_eq!(r.def().kind, Kind::Bool, "前提");
    assert_eq!((r.parse("true"), r.parse("false")), (Some(1), Some(0)));
    for bad in ["", "1", "0", "True", "TRUE", "yes", " true", "true "] {
        assert_eq!(r.parse(bad), None, "{bad:?}");
    }
}

// world-options / 游戏规则页 / 写错（整数写错或超出范围）
#[test]
fn 整数规则的写法() {
    let r = Rule::RANDOM_TICK_SPEED;
    assert_eq!((r.parse("7"), r.parse("0"), r.parse("2147483647")), (Some(7), Some(0), Some(i32::MAX)));
    for bad in ["", "abc", "1.5", "+3", " 3", "3 ", "-", "-1", "2147483648", "true"] {
        assert_eq!(r.parse(bad), None, "{bad:?}");
    }
    let snow = Rule::MAX_SNOW_ACCUMULATION_HEIGHT;
    assert_eq!((snow.parse("8"), snow.parse("9")), (Some(8), None));
    let fire = Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER;
    assert_eq!((fire.parse("-1"), fire.parse("-2")), (Some(-1), None), "负数看范围");
}
