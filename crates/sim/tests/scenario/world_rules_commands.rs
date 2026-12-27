//! 场景测试：改世界规则的 7 条命令（openspec 变更 commands-rules，specs/commands-world-rules/spec.md）。
//!
//! 管 8 条需求：「gamerule 命令」「difficulty 命令」「默认游戏模式」（只管命令）「世界出生点的命令」「玩家重生点的命令」
//! （只管命令这一层：返回值、反馈、宿主记下的值）「seed 命令」「tick 命令」「关于命令的规则起作用」。规则、难度、刻速
//! 怎样起作用，存档，重生，在别的文件。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气，玩家在 (0.5, 64, 0.5)，生存模式，朝向 0。文字不翻译，
//! 反馈是 `键(参数…)`。语言键、返回值、权限照 26.3 的 `GameRuleCommand`、`DifficultyCommand`、`DefaultGameModeCommands`、
//! `SeedCommand`、`TickCommand`、`SetWorldSpawnCommand`、`SetSpawnCommand`。出错的位置是第几个字，从 0 数，整行不带斜杠。

use glam::{DVec3, IVec3};
use modtest::commandhost::{CommandGame, text};
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::command::{CommandError, PLAYER_NAME, PermissionLevel};
use sim::mob::Kind;
use sim::player::GameMode;

// ---------------- 辅助 ----------------

const ALL: PermissionLevel = PermissionLevel::All;
const MODS: PermissionLevel = PermissionLevel::Moderators;
const GM: PermissionLevel = PermissionLevel::Gamemasters;
const ADMIN: PermissionLevel = PermissionLevel::Admins;

/// 执行一行，要成功：没有错误，正好一个成功的结果。得到返回值和反馈的字。
fn go(c: &mut CommandGame, level: PermissionLevel, line: &str) -> (i32, Vec<String>) {
    let o = c.run_as(level, line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results.len(), 1, "{line} 的结果不是正好一个：{:?}", o.results);
    assert!(o.results[0].0, "{line} 没有成功：{:?}", o.results);
    (o.results[0].1, o.feedback.iter().map(text).collect())
}

/// 执行一行，要报错，得到那个错误；不能同时有成功的结果。
fn bad(c: &mut CommandGame, level: PermissionLevel, line: &str) -> CommandError {
    let o = c.run_as(level, line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
    e
}

/// 执行一行，要报错，得到语言键。
fn key(c: &mut CommandGame, level: PermissionLevel, line: &str) -> String {
    bad(c, level, line).key().unwrap_or("").to_string()
}

/// 执行一行，要报错，得到语言键和位置。
fn fail_at(c: &mut CommandGame, level: PermissionLevel, line: &str) -> (String, Option<usize>) {
    let e = bad(c, level, line);
    (e.key().unwrap_or("").to_string(), e.cursor())
}

/// 权限不够：和不认识的命令一样，位置在行首（照 commands_core.rs 的 `no_permission`）。
fn denied(c: &mut CommandGame, level: PermissionLevel, line: &str) {
    assert_eq!(fail_at(c, level, line), ("command.unknown.command".to_string(), Some(0)), "{level:?} 级执行 {line}");
}

fn rule_value(c: &CommandGame, r: Rule) -> i32 {
    c.host.game.lv.game_rules.get(r)
}

/// 从原版导出的规则清单里的一行：名字、是不是布尔、默认值、最小值、最大值。
struct Exported {
    id: &'static str,
    boolean: bool,
    default: i32,
    min: i32,
    max: i32,
}

/// `crates/sim/data/gamerules.txt`（从原版 26.3 导出）。
fn exported() -> Vec<Exported> {
    let list: Vec<Exported> = include_str!("../../data/gamerules.txt")
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split(' ').collect();
            assert_eq!(f.len(), 6, "清单这一行不是 6 栏：{line}");
            match f[1] {
                "bool" => Exported { id: f[0], boolean: true, default: (f[2] == "true") as i32, min: 0, max: 1 },
                "int" => {
                    let n = |s: &str| s.parse::<i32>().unwrap_or_else(|_| panic!("清单里的数读不懂：{line}"));
                    Exported { id: f[0], boolean: false, default: n(f[2]), min: n(f[3]), max: n(f[4]) }
                }
                _ => panic!("清单里的类型不认识：{line}"),
            }
        })
        .collect();
    assert_eq!(list.len(), 58, "原版 26.3 的规则是 58 条");
    list
}

/// 规则的值在命令里的写法。
fn written(e: &Exported, v: i32) -> String {
    if e.boolean { (v != 0).to_string() } else { v.to_string() }
}

/// 有分数的名字有几个。
fn scored(c: &CommandGame, objective: &str) -> usize {
    c.commands.scoreboard.holders().filter(|n| c.score(n, objective).is_some()).count()
}

// ---------------- gamerule 命令 ----------------

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：查一条规则
#[test]
fn gamerule_query() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "gamerule random_tick_speed"), (3, vec!["commands.gamerule.query(random_tick_speed, 3)".to_string()]));
    // 布尔规则：返回 0 或 1，反馈里写 true、false
    assert_eq!(go(&mut c, GM, "gamerule keep_inventory"), (0, vec!["commands.gamerule.query(keep_inventory, false)".to_string()]));
    assert_eq!(go(&mut c, GM, "gamerule fall_damage"), (1, vec!["commands.gamerule.query(fall_damage, true)".to_string()]));
    // 查询不改值
    assert_eq!(rule_value(&c, Rule::RANDOM_TICK_SPEED), 3);
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：查一条规则（清单里的 58 条逐条查，带和不带 `minecraft:`）
#[test]
fn gamerule_query_every_rule_both_spellings() {
    let mut c = CommandGame::new();
    for e in exported() {
        let expect = (e.default, vec![format!("commands.gamerule.query({}, {})", e.id, written(&e, e.default))]);
        // 反馈里的名字是 `GameRule.id()`：两种写法都是不带命名空间的
        assert_eq!(go(&mut c, GM, &format!("gamerule {}", e.id)), expect, "{}", e.id);
        assert_eq!(go(&mut c, GM, &format!("gamerule minecraft:{}", e.id)), expect, "minecraft:{}", e.id);
    }
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：改一条布尔规则
#[test]
fn gamerule_set_bool() {
    let mut c = CommandGame::new();
    assert_eq!(rule_value(&c, Rule::KEEP_INVENTORY), 0);
    assert_eq!(go(&mut c, GM, "gamerule keep_inventory true"), (1, vec!["commands.gamerule.set(keep_inventory, true)".to_string()]));
    assert!(c.host.game.lv.game_rules.on(Rule::KEEP_INVENTORY));
    assert_eq!(go(&mut c, GM, "gamerule keep_inventory"), (1, vec!["commands.gamerule.query(keep_inventory, true)".to_string()]));
    // 改回去：返回 0
    assert_eq!(go(&mut c, GM, "gamerule keep_inventory false"), (0, vec!["commands.gamerule.set(keep_inventory, false)".to_string()]));
    assert_eq!(rule_value(&c, Rule::KEEP_INVENTORY), 0);
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：带命名空间的写法
#[test]
fn gamerule_namespaced() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "gamerule minecraft:random_tick_speed 10"), (10, vec!["commands.gamerule.set(random_tick_speed, 10)".to_string()]));
    assert_eq!(go(&mut c, GM, "gamerule random_tick_speed").0, 10);
    assert_eq!(go(&mut c, GM, "gamerule minecraft:random_tick_speed").0, 10);
    assert_eq!(rule_value(&c, Rule::RANDOM_TICK_SPEED), 10);
    // 别的命名空间不认
    assert_eq!(key(&mut c, GM, "gamerule other:random_tick_speed 5"), "command.unknown.argument");
    assert_eq!(rule_value(&c, Rule::RANDOM_TICK_SPEED), 10);
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：和原来相同
#[test]
fn gamerule_not_set() {
    let mut c = CommandGame::new();
    let e = bad(&mut c, GM, "gamerule keep_inventory false");
    assert_eq!(e.key(), Some("commands.gamerule.not_set"));
    assert_eq!(e.args(), ["keep_inventory", "false"]);
    assert_eq!(rule_value(&c, Rule::KEEP_INVENTORY), 0);

    let e = bad(&mut c, GM, "gamerule minecraft:random_tick_speed 3");
    assert_eq!(e.key(), Some("commands.gamerule.not_set"));
    assert_eq!(e.args(), ["random_tick_speed", "3"]);
    assert_eq!(rule_value(&c, Rule::RANDOM_TICK_SPEED), 3);

    // 对照：换一个值就成功
    assert_eq!(go(&mut c, GM, "gamerule random_tick_speed 4").0, 4);
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：值超出范围或类型不对
#[test]
fn gamerule_bad_values() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, GM, "gamerule random_tick_speed -1"), "argument.integer.low");
    assert_eq!(key(&mut c, GM, "gamerule max_snow_accumulation_height 9"), "argument.integer.big");
    assert_eq!(key(&mut c, GM, "gamerule keep_inventory 1"), "parsing.bool.invalid");
    // 整数规则写布尔、写小数也不行
    assert_eq!(key(&mut c, GM, "gamerule random_tick_speed true"), "parsing.int.expected");
    assert!(c.run("gamerule random_tick_speed 2.5").error.is_some(), "整数规则写了小数没有报错");
    assert_eq!(rule_value(&c, Rule::RANDOM_TICK_SPEED), 3);
    assert_eq!(rule_value(&c, Rule::MAX_SNOW_ACCUMULATION_HEIGHT), 1);
    assert_eq!(rule_value(&c, Rule::KEEP_INVENTORY), 0);
    // 对照：范围的两头是能设的
    assert_eq!(go(&mut c, GM, "gamerule max_snow_accumulation_height 8").0, 8);
    assert_eq!(go(&mut c, GM, "gamerule max_snow_accumulation_height 0").0, 0);
    assert_eq!(go(&mut c, GM, "gamerule fire_spread_radius_around_player -1").0, -1);
    assert_eq!(key(&mut c, GM, "gamerule fire_spread_radius_around_player -2"), "argument.integer.low");
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：改一条布尔规则、和原来相同、值超出范围或类型不对
/// （清单里的每条规则：设成别的值、再设一次报 not_set、超出范围或类型不对解析失败）
#[test]
fn gamerule_set_every_rule() {
    let mut c = CommandGame::new();
    for e in exported() {
        let r = Rule::find(e.id).unwrap_or_else(|| panic!("规则表里没有 {}", e.id));
        assert_eq!(rule_value(&c, r), e.default, "{} 的默认值", e.id);
        let to = if e.boolean { 1 - e.default } else { e.default + 1 };
        assert!((e.min..=e.max).contains(&to), "{} 的新值 {to} 不在范围里", e.id);
        let (old, new) = (written(&e, e.default), written(&e, to));

        // 设成原值
        let err = bad(&mut c, GM, &format!("gamerule {} {old}", e.id));
        assert_eq!(err.key(), Some("commands.gamerule.not_set"), "{}", e.id);
        assert_eq!(err.args(), [e.id.to_string(), old.clone()], "{}", e.id);
        assert_eq!(rule_value(&c, r), e.default, "{} 设成原值以后变了", e.id);

        // 设成别的值
        let (ret, feedback) = go(&mut c, GM, &format!("gamerule {} {new}", e.id));
        assert_eq!(ret, to, "{} 的返回值", e.id);
        if e.id == "send_command_feedback" {
            // 原版先改规则再 `sendSuccess`：关掉它的那一条自己就没有反馈
            assert!(feedback.is_empty(), "关掉 send_command_feedback 的那一条还有反馈：{feedback:?}");
        } else {
            assert_eq!(feedback, [format!("commands.gamerule.set({}, {new})", e.id)], "{}", e.id);
        }
        assert_eq!(rule_value(&c, r), to, "{} 没有改成", e.id);

        // 再设一次同样的值
        let err = bad(&mut c, GM, &format!("gamerule minecraft:{} {new}", e.id));
        assert_eq!(err.key(), Some("commands.gamerule.not_set"), "{}", e.id);
        assert_eq!(err.args(), [e.id.to_string(), new.clone()], "{}", e.id);

        // 超出范围、类型不对
        if e.boolean {
            for v in ["1", "0", "yes"] {
                assert_eq!(key(&mut c, GM, &format!("gamerule {} {v}", e.id)), "parsing.bool.invalid", "{} {v}", e.id);
            }
        } else {
            let low = (e.min as i64 - 1).to_string();
            assert_eq!(key(&mut c, GM, &format!("gamerule {} {low}", e.id)), "argument.integer.low", "{} {low}", e.id);
            let big = (e.max as i64 + 1).to_string();
            // 超出 32 位整数的照原版在读数时就报错
            let expect = if e.max == i32::MAX { "parsing.int.invalid" } else { "argument.integer.big" };
            assert_eq!(key(&mut c, GM, &format!("gamerule {} {big}", e.id)), expect, "{} {big}", e.id);
            assert_eq!(key(&mut c, GM, &format!("gamerule {} true", e.id)), "parsing.int.expected", "{} true", e.id);
        }
        assert_eq!(rule_value(&c, r), to, "{} 被报错的命令改了", e.id);

        // 用带命名空间的写法改回默认值，后面的规则不受影响
        let (ret, feedback) = go(&mut c, GM, &format!("gamerule minecraft:{} {old}", e.id));
        assert_eq!(ret, e.default, "{} 改回去的返回值", e.id);
        assert_eq!(feedback, [format!("commands.gamerule.set({}, {old})", e.id)], "{}", e.id);
        assert_eq!(rule_value(&c, r), e.default, "{} 没有改回去", e.id);
    }
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：没有这条规则
#[test]
fn gamerule_unknown_rule() {
    let mut c = CommandGame::new();
    let before = c.host.game.lv.game_rules.clone();
    // 位置在 `gamerule ` 之后
    assert_eq!(fail_at(&mut c, GM, "gamerule no_such_rule true"), ("command.unknown.argument".to_string(), Some(9)));
    assert_eq!(fail_at(&mut c, GM, "gamerule max_minecart_speed 8"), ("command.unknown.argument".to_string(), Some(9)));
    assert_eq!(key(&mut c, GM, "gamerule no_such_rule"), "command.unknown.argument");
    // 只写 gamerule：没有可执行的
    assert_eq!(key(&mut c, GM, "gamerule"), "command.unknown.command");
    assert_eq!(c.host.game.lv.game_rules, before);
}

/// 能力 commands-world-rules / 需求：gamerule 命令 / 场景：权限不够
#[test]
fn gamerule_needs_level_2() {
    let mut c = CommandGame::new();
    for level in [ALL, MODS] {
        denied(&mut c, level, "gamerule keep_inventory true");
        denied(&mut c, level, "gamerule keep_inventory");
    }
    assert_eq!(rule_value(&c, Rule::KEEP_INVENTORY), 0, "权限不够还是改了规则");
    // 同一行，2 级就行
    assert_eq!(go(&mut c, GM, "gamerule keep_inventory true").0, 1);
    assert_eq!(rule_value(&c, Rule::KEEP_INVENTORY), 1);
}

// ---------------- difficulty 命令 ----------------

/// 能力 commands-world-rules / 需求：difficulty 命令 / 场景：查难度
#[test]
fn difficulty_query() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "difficulty"), (2, vec!["commands.difficulty.query(options.difficulty.normal)".to_string()]));
    assert_eq!(c.host.game.lv.difficulty, Difficulty::Normal, "查询不改难度");
}

/// 能力 commands-world-rules / 需求：difficulty 命令 / 场景：改难度
#[test]
fn difficulty_set() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "difficulty hard"), (0, vec!["commands.difficulty.success(options.difficulty.hard)".to_string()]));
    assert_eq!(c.host.game.lv.difficulty, Difficulty::Hard);
    assert_eq!(go(&mut c, GM, "difficulty"), (3, vec!["commands.difficulty.query(options.difficulty.hard)".to_string()]));

    // 四种难度各改一次：返回都是 0，查到的编号是 0～3
    for (name, d, id) in [("peaceful", Difficulty::Peaceful, 0), ("easy", Difficulty::Easy, 1), ("normal", Difficulty::Normal, 2), ("hard", Difficulty::Hard, 3)] {
        assert_eq!(go(&mut c, GM, &format!("difficulty {name}")), (0, vec![format!("commands.difficulty.success(options.difficulty.{name})")]), "{name}");
        assert_eq!(c.host.game.lv.difficulty, d, "{name}");
        assert_eq!(go(&mut c, GM, "difficulty"), (id, vec![format!("commands.difficulty.query(options.difficulty.{name})")]), "{name}");
    }
}

/// 能力 commands-world-rules / 需求：difficulty 命令 / 场景：和现在相同
#[test]
fn difficulty_same() {
    let mut c = CommandGame::new();
    let e = bad(&mut c, GM, "difficulty normal");
    assert_eq!(e.key(), Some("commands.difficulty.failure"));
    assert_eq!(modtest::commandhost::error_args(&e), ["options.difficulty.normal"]);
    assert_eq!(c.host.game.lv.difficulty, Difficulty::Normal);
    // 改过以后，同一条成功，再来一次又报错
    go(&mut c, GM, "difficulty easy");
    assert_eq!(go(&mut c, GM, "difficulty normal").0, 0);
    assert_eq!(key(&mut c, GM, "difficulty normal"), "commands.difficulty.failure");
}

/// 能力 commands-world-rules / 需求：difficulty 命令（不认识的难度、权限 2 级）
#[test]
fn difficulty_unknown_name_and_permission() {
    let mut c = CommandGame::new();
    assert_eq!(fail_at(&mut c, GM, "difficulty nightmare"), ("command.unknown.argument".to_string(), Some(11)));
    assert_eq!(key(&mut c, GM, "difficulty 3"), "command.unknown.argument");
    for level in [ALL, MODS] {
        denied(&mut c, level, "difficulty hard");
        denied(&mut c, level, "difficulty");
    }
    assert_eq!(c.host.game.lv.difficulty, Difficulty::Normal, "报错的命令改了难度");
}

// ---------------- 默认游戏模式 ----------------

/// 能力 commands-world-rules / 需求：默认游戏模式 / 场景：改默认模式
#[test]
fn defaultgamemode_set() {
    let mut c = CommandGame::new();
    assert_eq!(c.host.game.lv.default_mode, GameMode::Survival);
    assert_eq!(c.host.game.player.mode, GameMode::Survival);
    assert_eq!(go(&mut c, GM, "defaultgamemode creative"), (0, vec!["commands.defaultgamemode.success(gameMode.creative)".to_string()]));
    assert_eq!(c.host.game.lv.default_mode, GameMode::Creative);
    assert_eq!(c.host.game.player.mode, GameMode::Survival, "单人时在世界里的玩家模式不变");

    assert_eq!(go(&mut c, GM, "defaultgamemode spectator"), (0, vec!["commands.defaultgamemode.success(gameMode.spectator)".to_string()]));
    assert_eq!(c.host.game.lv.default_mode, GameMode::Spectator);
    // 和现在相同也成功（原版没有这个检查）
    assert_eq!(go(&mut c, GM, "defaultgamemode spectator"), (0, vec!["commands.defaultgamemode.success(gameMode.spectator)".to_string()]));
    assert_eq!(go(&mut c, GM, "defaultgamemode survival"), (0, vec!["commands.defaultgamemode.success(gameMode.survival)".to_string()]));
    assert_eq!(c.host.game.lv.default_mode, GameMode::Survival);
    assert_eq!(c.host.game.player.mode, GameMode::Survival);
}

/// 能力 commands-world-rules / 需求：默认游戏模式 / 场景：不认识的模式
#[test]
fn defaultgamemode_unknown_mode() {
    let mut c = CommandGame::new();
    go(&mut c, GM, "defaultgamemode creative");
    assert_eq!(key(&mut c, GM, "defaultgamemode hardcore"), "argument.gamemode.invalid");
    // 不写模式：没有可执行的
    assert_eq!(key(&mut c, GM, "defaultgamemode"), "command.unknown.command");
    assert_eq!(c.host.game.lv.default_mode, GameMode::Creative, "报错的命令改了默认模式");
}

/// 能力 commands-world-rules / 需求：默认游戏模式（权限 2 级）
#[test]
fn defaultgamemode_needs_level_2() {
    let mut c = CommandGame::new();
    for level in [ALL, MODS] {
        denied(&mut c, level, "defaultgamemode creative");
    }
    assert_eq!(c.host.game.lv.default_mode, GameMode::Survival, "权限不够还是改了默认模式");
}

// ---------------- 世界出生点的命令 ----------------

/// 能力 commands-world-rules / 需求：世界出生点的命令 / 场景：设在脚下
#[test]
fn setworldspawn_at_feet() {
    let mut c = CommandGame::new();
    assert_eq!(c.host.world_spawn, None);
    c.host.game.player.pos = DVec3::new(100.5, 70.0, -20.5);
    // 玩家朝别处：不写朝向时是 0、0，不是玩家的朝向
    c.host.game.player.y_rot = 135.0;
    c.host.game.player.x_rot = 30.0;
    assert_eq!(go(&mut c, GM, "setworldspawn"), (1, vec!["commands.setworldspawn.success(100, 70, -21, 0.0, 0.0, minecraft:overworld)".to_string()]));
    assert_eq!(c.host.world_spawn, Some((IVec3::new(100, 70, -21), 0.0, 0.0)));
}

/// 能力 commands-world-rules / 需求：世界出生点的命令 / 场景：带位置和朝向（存档再读回在别的文件）
#[test]
fn setworldspawn_position_and_rotation() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "setworldspawn 8 65 8 90 10"), (1, vec!["commands.setworldspawn.success(8, 65, 8, 90.0, 10.0, minecraft:overworld)".to_string()]));
    assert_eq!(c.host.world_spawn, Some((IVec3::new(8, 65, 8), 90.0, 10.0)));
    // 只写位置：朝向是 0、0
    assert_eq!(go(&mut c, GM, "setworldspawn -3 70 12"), (1, vec!["commands.setworldspawn.success(-3, 70, 12, 0.0, 0.0, minecraft:overworld)".to_string()]));
    assert_eq!(c.host.world_spawn, Some((IVec3::new(-3, 70, 12), 0.0, 0.0)));
    // 相对坐标从执行处算
    c.host.game.player.pos = DVec3::new(10.5, 64.0, 10.5);
    assert_eq!(go(&mut c, GM, "setworldspawn ~1 ~2 ~-3").0, 1);
    assert_eq!(c.host.world_spawn, Some((IVec3::new(11, 66, 7), 0.0, 0.0)));
}

/// 能力 commands-world-rules / 需求：世界出生点的命令 / 场景：位置超出范围
#[test]
fn setworldspawn_out_of_bounds() {
    let mut c = CommandGame::new();
    go(&mut c, GM, "setworldspawn 8 65 8 90 10");
    let before = c.host.world_spawn;
    for line in ["setworldspawn 30000000 64 0", "setworldspawn 0 64 30000000", "setworldspawn 0 64 -30000001", "setworldspawn 0 20000000 0", "setworldspawn 30000000 64 0 90 10"] {
        assert_eq!(key(&mut c, GM, line), "argument.pos.outofbounds", "{line}");
        assert_eq!(c.host.world_spawn, before, "{line} 改了世界出生点");
    }
    // 对照：差一格就在范围里
    assert_eq!(go(&mut c, GM, "setworldspawn 29999999 64 -29999999").0, 1);
    assert_eq!(c.host.world_spawn, Some((IVec3::new(29999999, 64, -29999999), 0.0, 0.0)));
}

/// 能力 commands-world-rules / 需求：世界出生点的命令（参数写错、权限 2 级）
#[test]
fn setworldspawn_bad_arguments_and_permission() {
    let mut c = CommandGame::new();
    // 位置没写全、朝向只写一个数
    assert!(c.run("setworldspawn 8 65").error.is_some(), "位置只写两个数没有报错");
    assert_eq!(key(&mut c, GM, "setworldspawn 8 65 8 90"), "argument.rotation.incomplete");
    for level in [ALL, MODS] {
        denied(&mut c, level, "setworldspawn");
        denied(&mut c, level, "setworldspawn 8 65 8");
    }
    assert_eq!(c.host.world_spawn, None, "报错的命令改了世界出生点");
}

/// 能力 commands-world-rules / 需求：世界出生点的命令（之后每刻函数的执行位置用新的世界出生点）
#[test]
fn setworldspawn_moves_tick_functions() {
    let mut c = CommandGame::new();
    c.write_function("t:mark", "setblock ~ ~10 ~ gold_block\n");
    c.write("data/minecraft/tags/function/tick.json", r#"{"values":["t:mark"]}"#);
    c.reload();
    go(&mut c, GM, "setworldspawn 20 64 -7");
    assert!(c.is(20, 74, -7, "air"));
    c.tick(1);
    assert!(c.is(20, 74, -7, "gold_block"), "每刻函数没有在新的世界出生点执行");
}

// ---------------- 玩家重生点的命令 ----------------

/// 能力 commands-world-rules / 需求：玩家重生点的命令 / 场景：设在空地上（只到命令这一层；重生在别的文件）
#[test]
fn spawnpoint_with_position_and_rotation() {
    let mut c = CommandGame::new();
    assert_eq!(c.host.respawn, None);
    let expect = format!("commands.spawnpoint.success.single(50, 64, 50, 90.0, 0.0, minecraft:overworld, {PLAYER_NAME})");
    assert_eq!(go(&mut c, GM, "spawnpoint @s 50 64 50 90 0"), (1, vec![expect]));
    assert_eq!(c.host.respawn, Some((IVec3::new(50, 64, 50), 90.0, 0.0)));

    // 场景「强制的重生点存档」用的那一条：偏航 90、俯仰 20
    let expect = format!("commands.spawnpoint.success.single(50, 64, 50, 90.0, 20.0, minecraft:overworld, {PLAYER_NAME})");
    assert_eq!(go(&mut c, GM, "spawnpoint @s 50 64 50 90 20"), (1, vec![expect]));
    assert_eq!(c.host.respawn, Some((IVec3::new(50, 64, 50), 90.0, 20.0)));

    // 只写位置：朝向是 0、0；@a、@p 选到的也是这个玩家
    assert_eq!(go(&mut c, GM, "spawnpoint @a 7 70 -8").0, 1);
    assert_eq!(c.host.respawn, Some((IVec3::new(7, 70, -8), 0.0, 0.0)));
    assert_eq!(go(&mut c, GM, "spawnpoint @p 1 65 2").0, 1);
    assert_eq!(c.host.respawn, Some((IVec3::new(1, 65, 2), 0.0, 0.0)));
}

/// 能力 commands-world-rules / 需求：玩家重生点的命令（偏航折到 ±180、俯仰夹到 ±90）
#[test]
fn spawnpoint_wraps_yaw_and_clamps_pitch() {
    let mut c = CommandGame::new();
    let expect = format!("commands.spawnpoint.success.single(1, 64, 1, -90.0, 90.0, minecraft:overworld, {PLAYER_NAME})");
    assert_eq!(go(&mut c, GM, "spawnpoint @s 1 64 1 270 100"), (1, vec![expect]));
    assert_eq!(c.host.respawn, Some((IVec3::new(1, 64, 1), -90.0, 90.0)));
    go(&mut c, GM, "spawnpoint @s 1 64 1 -270 -100");
    assert_eq!(c.host.respawn, Some((IVec3::new(1, 64, 1), 90.0, -90.0)));
    // 180 折成 −180（`Mth.wrapDegrees`）
    go(&mut c, GM, "spawnpoint @s 1 64 1 180 45");
    assert_eq!(c.host.respawn, Some((IVec3::new(1, 64, 1), -180.0, 45.0)));
}

/// 能力 commands-world-rules / 需求：玩家重生点的命令 / 场景：不写参数
#[test]
fn spawnpoint_without_arguments() {
    let mut c = CommandGame::new();
    c.host.game.player.pos = DVec3::new(10.5, 64.0, 10.5);
    c.host.game.player.y_rot = 135.0;
    c.host.game.player.x_rot = 30.0;
    let expect = format!("commands.spawnpoint.success.single(10, 64, 10, 0.0, 0.0, minecraft:overworld, {PLAYER_NAME})");
    assert_eq!(go(&mut c, GM, "spawnpoint"), (1, vec![expect]));
    // 宿主的 `respawn` 只由 `set_respawn` 写，那就是强制的重生点
    assert_eq!(c.host.respawn, Some((IVec3::new(10, 64, 10), 0.0, 0.0)));

    // 只写玩家：位置还是执行处所在的方块
    c.host.game.player.pos = DVec3::new(-2.5, 70.0, 3.5);
    assert_eq!(go(&mut c, GM, "spawnpoint @s").0, 1);
    assert_eq!(c.host.respawn, Some((IVec3::new(-3, 70, 3), 0.0, 0.0)));
}

/// 能力 commands-world-rules / 需求：玩家重生点的命令 / 场景：位置超出范围
#[test]
fn spawnpoint_out_of_bounds() {
    let mut c = CommandGame::new();
    go(&mut c, GM, "spawnpoint @s 50 64 50 90 0");
    let before = c.host.respawn;
    for line in ["spawnpoint @s 0 64 30000000", "spawnpoint @s 30000000 64 0", "spawnpoint @s 0 -20000001 0", "spawnpoint @s 0 64 30000000 90 0"] {
        assert_eq!(key(&mut c, GM, line), "argument.pos.outofbounds", "{line}");
        assert_eq!(c.host.respawn, before, "{line} 改了重生点");
    }
}

/// 能力 commands-world-rules / 需求：玩家重生点的命令 / 场景：执行者不是玩家
#[test]
fn spawnpoint_from_tick_function() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    // 先给别的数：0 要是写进去的
    c.commands.scoreboard.set("done", "t", 9);
    c.write_function(
        "t:sp",
        "scoreboard players add ran t 1\n\
         execute store success score done t run spawnpoint\n\
         spawnpoint\n\
         scoreboard players add after t 1\n",
    );
    c.write("data/minecraft/tags/function/tick.json", r#"{"values":["t:sp"]}"#);
    c.reload();
    c.tick(1);
    assert_eq!(c.score("ran", "t"), Some(1), "每刻函数没有跑");
    assert_eq!(c.score("done", "t"), Some(0), "每刻函数里不带参数的 spawnpoint 应该失败");
    assert_eq!(c.host.respawn, None, "执行者不是玩家还是设了重生点");
    assert_eq!(c.score("after", "t"), Some(1), "失败的那一行之后函数要接着跑");

    // 对照：玩家自己执行同一条就成功；函数里点名玩家也成功
    assert_eq!(go(&mut c, GM, "spawnpoint").0, 1);
    assert_eq!(c.host.respawn, Some((IVec3::new(0, 64, 0), 0.0, 0.0)));
}

/// 能力 commands-world-rules / 需求：玩家重生点的命令（一个玩家都没选到、权限 2 级）
#[test]
fn spawnpoint_nobody_and_permission() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, GM, "spawnpoint @a[gamemode=creative]"), "argument.entity.notfound.player");
    assert_eq!(key(&mut c, GM, "spawnpoint @a[gamemode=creative] 1 64 1"), "argument.entity.notfound.player");
    assert_eq!(key(&mut c, GM, "spawnpoint @s 1 64 1 90"), "argument.rotation.incomplete");
    for level in [ALL, MODS] {
        denied(&mut c, level, "spawnpoint");
        denied(&mut c, level, "spawnpoint @s 1 64 1");
    }
    assert_eq!(c.host.respawn, None, "报错的命令改了重生点");
}

// ---------------- seed 命令 ----------------

/// 能力 commands-world-rules / 需求：seed 命令 / 场景：小种子
#[test]
fn seed_small() {
    let mut c = CommandGame::new();
    c.host.game.lv.seed = 12345;
    assert_eq!(go(&mut c, GM, "seed"), (12345, vec!["commands.seed.success(12345)".to_string()]));
    assert_eq!(c.host.game.lv.seed, 12345, "查种子不改种子");
}

/// 能力 commands-world-rules / 需求：seed 命令 / 场景：大种子和负种子
#[test]
fn seed_large_and_negative() {
    let mut c = CommandGame::new();
    let seed: i64 = -4172144997902289642;
    c.host.game.lv.seed = seed as u64;
    // 低 32 位当成有符号整数（Java 的 `(int)seed`）
    let low = (seed as u64 & 0xFFFF_FFFF) as u32 as i32;
    assert_ne!(low as i64, seed, "这个种子截短以后要和原来不一样，才测得出截短");
    assert_eq!(go(&mut c, GM, "seed"), (low, vec!["commands.seed.success(-4172144997902289642)".to_string()]));

    // 正的大种子：超过 32 位，高位是 1 时返回负数
    c.host.game.lv.seed = 0x1_8000_0001;
    assert_eq!(go(&mut c, GM, "seed"), (-2147483647, vec!["commands.seed.success(6442450945)".to_string()]));
    // −1：反馈是 −1，不是无符号的写法
    c.host.game.lv.seed = u64::MAX;
    assert_eq!(go(&mut c, GM, "seed"), (-1, vec!["commands.seed.success(-1)".to_string()]));
}

/// 能力 commands-world-rules / 需求：seed 命令 / 场景：0 级权限也能用
#[test]
fn seed_at_level_0() {
    let mut c = CommandGame::new();
    c.host.game.lv.seed = 77;
    assert_eq!(go(&mut c, ALL, "seed"), (77, vec!["commands.seed.success(77)".to_string()]));
    // seed 不带参数
    assert_eq!(key(&mut c, ALL, "seed 5"), "command.unknown.argument");
}

// ---------------- tick 命令 ----------------

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：改刻速
#[test]
fn tick_rate() {
    let mut c = CommandGame::new();
    assert_eq!(c.host.game.lv.tick.rate(), 20.0);
    assert_eq!(go(&mut c, ADMIN, "tick rate 40"), (40, vec!["commands.tick.rate.success(40.0)".to_string()]));
    assert_eq!(c.host.game.lv.tick.rate(), 40.0);
    // 小数：反馈留一位小数，返回值截成整数
    assert_eq!(go(&mut c, ADMIN, "tick rate 12.5"), (12, vec!["commands.tick.rate.success(12.5)".to_string()]));
    assert_eq!(c.host.game.lv.tick.rate(), 12.5);
    // 范围的两头
    assert_eq!(go(&mut c, ADMIN, "tick rate 1"), (1, vec!["commands.tick.rate.success(1.0)".to_string()]));
    assert_eq!(go(&mut c, ADMIN, "tick rate 10000"), (10000, vec!["commands.tick.rate.success(10000.0)".to_string()]));
    assert_eq!(c.host.game.lv.tick.rate(), 10000.0);
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：刻速超出范围
#[test]
fn tick_rate_out_of_range() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ADMIN, "tick rate 0.5"), "argument.float.low");
    assert_eq!(key(&mut c, ADMIN, "tick rate 10001"), "argument.float.big");
    assert_eq!(key(&mut c, ADMIN, "tick rate 0"), "argument.float.low");
    assert_eq!(key(&mut c, ADMIN, "tick rate fast"), "parsing.float.expected");
    // 不写数：没有可执行的
    assert_eq!(key(&mut c, ADMIN, "tick rate"), "command.unknown.command");
    assert_eq!(c.host.game.lv.tick.rate(), 20.0, "报错的命令改了刻速");
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：冻结和解冻
#[test]
fn tick_freeze_and_unfreeze() {
    let mut c = CommandGame::new();
    assert!(!c.host.game.lv.tick.is_frozen());
    assert_eq!(go(&mut c, ADMIN, "tick freeze"), (1, vec!["commands.tick.status.frozen".to_string()]));
    assert!(c.host.game.lv.tick.is_frozen());
    // 再冻结一次照样成功（原版不检查）
    assert_eq!(go(&mut c, ADMIN, "tick freeze"), (1, vec!["commands.tick.status.frozen".to_string()]));
    assert_eq!(go(&mut c, ADMIN, "tick unfreeze"), (0, vec!["commands.tick.status.running".to_string()]));
    assert!(!c.host.game.lv.tick.is_frozen());
}

/// 能力 commands-world-rules / 需求：tick 命令（`freeze` 先停掉走刻）
#[test]
fn tick_freeze_stops_stepping() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "tick freeze");
    go(&mut c, ADMIN, "tick step 50");
    assert!(c.host.game.lv.tick.is_stepping());
    go(&mut c, ADMIN, "tick freeze");
    assert!(!c.host.game.lv.tick.is_stepping(), "再冻结一次要停掉走刻");
    assert!(c.host.game.lv.tick.is_frozen());
    assert_eq!(key(&mut c, ADMIN, "tick step stop"), "commands.tick.step.stop.fail");
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：没冻结时走刻
#[test]
fn tick_step_when_running() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ADMIN, "tick step 5"), "commands.tick.step.fail");
    assert_eq!(key(&mut c, ADMIN, "tick step"), "commands.tick.step.fail");
    assert!(!c.host.game.lv.tick.is_stepping());
    assert!(!c.host.game.lv.tick.is_frozen());
    // 没在走刻时停止走刻
    assert_eq!(key(&mut c, ADMIN, "tick step stop"), "commands.tick.step.stop.fail");
    // 时间至少 1 刻
    assert_eq!(key(&mut c, ADMIN, "tick step 0"), "argument.time.tick_count_too_low");
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：冻结时走刻和停止走刻
#[test]
fn tick_step_and_stop_when_frozen() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "tick freeze");
    assert_eq!(go(&mut c, ADMIN, "tick step 3s"), (1, vec!["commands.tick.step.success(60)".to_string()]));
    assert_eq!(c.host.game.lv.tick.steps(), 60);
    assert_eq!(go(&mut c, ADMIN, "tick step stop"), (1, vec!["commands.tick.step.stop.success".to_string()]));
    assert!(!c.host.game.lv.tick.is_stepping());
    assert_eq!(key(&mut c, ADMIN, "tick step stop"), "commands.tick.step.stop.fail");
    assert!(c.host.game.lv.tick.is_frozen(), "停止走刻以后还是冻结的");

    // 不写时间是 1 刻；写刻数、写 t 都行
    assert_eq!(go(&mut c, ADMIN, "tick step"), (1, vec!["commands.tick.step.success(1)".to_string()]));
    assert_eq!(c.host.game.lv.tick.steps(), 1);
    assert_eq!(go(&mut c, ADMIN, "tick step 5"), (1, vec!["commands.tick.step.success(5)".to_string()]));
    assert_eq!(go(&mut c, ADMIN, "tick step 7t"), (1, vec!["commands.tick.step.success(7)".to_string()]));
    assert_eq!(c.host.game.lv.tick.steps(), 7);

    // 走的刻数真的是这么多：冻结着过 30 刻，游戏刻只多 7
    let before = c.host.game.lv.time;
    c.tick(30);
    assert_eq!(c.host.game.lv.time - before, 7);
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：冲刺和停止冲刺
#[test]
fn tick_sprint_and_stop() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ADMIN, "tick sprint 1d"), (1, vec!["commands.tick.status.sprinting".to_string()]));
    assert!(c.host.game.lv.tick.is_sprinting());
    assert!(c.host.game.lv.tick.report.is_none(), "冲刺还没结束就有了报告");

    assert_eq!(go(&mut c, ADMIN, "tick sprint stop"), (1, vec!["commands.tick.sprint.stop.success".to_string()]));
    assert!(!c.host.game.lv.tick.is_sprinting());
    // 测试宿主不显示报告：`commands.tick.sprint.report` 的参数留在 `TickRate::report` 里等持有的一方取走
    assert!(c.host.game.lv.tick.report.is_some(), "停止冲刺以后没有 commands.tick.sprint.report");

    assert_eq!(key(&mut c, ADMIN, "tick sprint stop"), "commands.tick.sprint.stop.fail");
    // 时间至少 1 刻；不写时间没有可执行的
    assert_eq!(key(&mut c, ADMIN, "tick sprint 0"), "argument.time.tick_count_too_low");
    assert_eq!(key(&mut c, ADMIN, "tick sprint"), "command.unknown.command");
    assert!(!c.host.game.lv.tick.is_sprinting());
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：打断上一次冲刺
#[test]
fn tick_sprint_interrupts_previous() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "tick sprint 1d");
    assert_eq!(go(&mut c, ADMIN, "tick sprint 100"), (1, vec!["commands.tick.sprint.stop.success".to_string(), "commands.tick.status.sprinting".to_string()]));
    assert!(c.host.game.lv.tick.is_sprinting());
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：冻结时停掉冲刺
#[test]
fn tick_freeze_stops_sprint() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "tick sprint 1d");
    assert!(c.host.game.lv.tick.is_sprinting());
    assert_eq!(go(&mut c, ADMIN, "tick freeze"), (1, vec!["commands.tick.status.frozen".to_string()]));
    assert!(!c.host.game.lv.tick.is_sprinting(), "冻结以后冲刺要结束");
    assert!(c.host.game.lv.tick.is_frozen());
    assert_eq!(key(&mut c, ADMIN, "tick sprint stop"), "commands.tick.sprint.stop.fail");
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：查询
#[test]
fn tick_query() {
    let mut c = CommandGame::new();
    // 一刻都没走过：平均耗时和百分位都是 0.0，样本是 100 个
    let percentiles = "commands.tick.query.percentiles(0.0, 0.0, 0.0, 100)".to_string();
    let running = "commands.tick.query.rate.running(20.0, 0.0, 50.0)".to_string();

    assert_eq!(go(&mut c, ADMIN, "tick query"), (20, vec!["commands.tick.status.running".to_string(), running.clone(), percentiles.clone()]));

    go(&mut c, ADMIN, "tick freeze");
    assert_eq!(go(&mut c, ADMIN, "tick query"), (20, vec!["commands.tick.status.frozen".to_string(), running, percentiles.clone()]));

    go(&mut c, ADMIN, "tick unfreeze");
    go(&mut c, ADMIN, "tick sprint 1d");
    let sprinting = "commands.tick.query.rate.sprinting(20.0, 0.0)".to_string();
    assert_eq!(go(&mut c, ADMIN, "tick query"), (20, vec!["commands.tick.status.sprinting".to_string(), sprinting, percentiles.clone()]));
    go(&mut c, ADMIN, "tick sprint stop");

    // 返回值是刻速取整
    go(&mut c, ADMIN, "tick rate 12.5");
    let (ret, feedback) = go(&mut c, ADMIN, "tick query");
    assert_eq!(ret, 12);
    assert_eq!(feedback, ["commands.tick.status.running".to_string(), "commands.tick.query.rate.running(12.5, 0.0, 80.0)".to_string(), percentiles]);
    // 查询不改状态
    assert_eq!(c.host.game.lv.tick.rate(), 12.5);
    assert!(!c.host.game.lv.tick.is_frozen() && !c.host.game.lv.tick.is_sprinting());
}

/// 能力 commands-world-rules / 需求：tick 命令 / 场景：权限不够
#[test]
fn tick_needs_level_3() {
    let mut c = CommandGame::new();
    for level in [ALL, GM] {
        for line in ["tick freeze", "tick query", "tick rate 40", "tick step", "tick sprint 100", "tick unfreeze"] {
            denied(&mut c, level, line);
        }
    }
    assert!(!c.host.game.lv.tick.is_frozen(), "权限不够还是冻结了");
    assert!(!c.host.game.lv.tick.is_sprinting());
    assert_eq!(c.host.game.lv.tick.rate(), 20.0);
    // 同一行，3 级就行
    assert_eq!(go(&mut c, ADMIN, "tick freeze").0, 1);
    assert!(c.host.game.lv.tick.is_frozen());
}

/// 能力 commands-world-rules / 需求：tick 命令（不认识的子命令）
#[test]
fn tick_unknown_subcommand() {
    let mut c = CommandGame::new();
    assert_eq!(fail_at(&mut c, ADMIN, "tick pause"), ("command.unknown.argument".to_string(), Some(5)));
    assert_eq!(key(&mut c, ADMIN, "tick"), "command.unknown.command");
}

// ---------------- 关于命令的规则起作用 ----------------

/// 能力 commands-world-rules / 需求：关于命令的规则起作用 / 场景：不显示成功的反馈
#[test]
fn send_command_feedback_off() {
    let mut c = CommandGame::new();
    // 对照：规则开着时这两条都有反馈
    assert!(!c.feedback("time set day").is_empty(), "规则开着时 time set day 没有反馈");
    c.host.game.lv.clock = 6000;

    go(&mut c, GM, "gamerule send_command_feedback false");
    let o = c.run("time set day");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, o.results.first().map_or(0, |r| r.1))], "time set day 要照常成功");
    assert!(o.feedback.is_empty(), "规则关着还有成功的反馈：{:?}", o.feedback.iter().map(text).collect::<Vec<_>>());
    assert_ne!(c.host.game.lv.clock, 6000, "时间没有改");
    assert_eq!(c.host.game.lv.clock.rem_euclid(24000), 1000, "time set day 之后是一天里的 1000");

    // 失败的报错照旧
    let o = c.run("difficulty normal");
    assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some("commands.difficulty.failure"));
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), ["commands.difficulty.failure(options.difficulty.normal)"]);
    // 语法错误也照旧
    assert!(!c.feedback("nosuch 1").is_empty(), "规则关着时语法错误没有报错");

    // 查询的反馈也是成功的反馈：不显示，返回值照旧
    assert_eq!(go(&mut c, GM, "gamerule random_tick_speed"), (3, vec![]));

    // 开回来：又有反馈了
    assert_eq!(go(&mut c, GM, "gamerule send_command_feedback true"), (1, vec!["commands.gamerule.set(send_command_feedback, true)".to_string()]));
    assert_eq!(go(&mut c, GM, "gamerule random_tick_speed"), (3, vec!["commands.gamerule.query(random_tick_speed, 3)".to_string()]));
}

/// 能力 commands-world-rules / 需求：关于命令的规则起作用 / 场景：命令条数的上限
#[test]
fn max_command_sequence_length() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    c.write_function("t:many", &"scoreboard players add n t 1\n".repeat(50));
    c.reload();

    // 对照：默认的上限下 50 行都执行
    c.run("function t:many");
    assert_eq!(c.score("n", "t"), Some(50));
    c.ok("scoreboard players set n t 0");

    go(&mut c, GM, "gamerule max_command_sequence_length 10");
    c.run("function t:many");
    let n = c.score("n", "t").expect("分数没了");
    assert!(n > 0, "上限是 10 时前面的命令要执行，分数是 {n}");
    assert!(n < 50, "上限是 10 时 50 行不能都执行，分数是 {n}");
    assert!(n <= 10, "上限是 10，执行了 {n} 条");

    // 上限调大以后又能跑完
    go(&mut c, GM, "gamerule max_command_sequence_length 1000");
    c.ok("scoreboard players set n t 0");
    c.run("function t:many");
    assert_eq!(c.score("n", "t"), Some(50));
}

/// 能力 commands-world-rules / 需求：关于命令的规则起作用（`max_command_forks` 是分叉数的上限）
#[test]
fn max_command_forks() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    for x in [3.5, 5.5, 7.5] {
        c.mob(Kind::Pig, DVec3::new(x, 64.0, 0.5));
    }
    let line = "execute as @e[type=pig] run scoreboard players add @s t 1";

    go(&mut c, GM, "gamerule max_command_forks 2");
    let o = c.run(line);
    assert!(o.results.iter().all(|r| !r.0), "分叉 3 个超过上限 2，不该有成功的结果：{:?}", o.results);
    assert_eq!(scored(&c, "t"), 0, "超过分叉上限还是执行了");

    // 对照：上限够大时 3 只猪各执行一次
    go(&mut c, GM, "gamerule max_command_forks 100");
    let o = c.run(line);
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 1); 3]);
    assert_eq!(scored(&c, "t"), 3);
}

/// 能力 commands-world-rules / 需求：关于命令的规则起作用 / 场景：改方块数的上限
#[test]
fn max_block_modifications() {
    let mut c = CommandGame::new();
    go(&mut c, GM, "gamerule max_block_modifications 8");
    let e = bad(&mut c, GM, "fill 0 70 0 2 72 2 stone");
    assert_eq!(e.key(), Some("commands.fill.toobig"));
    assert_eq!(e.args(), ["8", "27"]);
    for i in 0..27 {
        let (x, y, z) = (i % 3, 70 + i / 3 % 3, i / 9);
        assert!(c.is(x, y, z, "air"), "超过上限还是改了 ({x}, {y}, {z})");
    }

    // 对照：正好 8 格不算超；9 格超
    assert_eq!(go(&mut c, GM, "fill 0 70 0 1 71 1 stone").0, 8);
    assert!(c.is(0, 70, 0, "stone") && c.is(1, 71, 1, "stone"));
    let e = bad(&mut c, GM, "fill 0 80 0 2 80 2 stone");
    assert_eq!(e.key(), Some("commands.fill.toobig"));
    assert_eq!(e.args(), ["8", "9"]);

    // 上限调回默认，同一条 27 格的就能做
    go(&mut c, GM, "gamerule max_block_modifications 32768");
    assert_eq!(go(&mut c, GM, "fill 0 90 0 2 92 2 stone").0, 27);
}
