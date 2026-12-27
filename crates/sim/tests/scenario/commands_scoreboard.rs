//! 场景测试：commands-scoreboard（openspec 变更 commands-scoreboard，specs/commands-scoreboard/spec.md）。
//!
//! 管 6 条需求：侧边栏、数字格式和显示名、自己会变的准则、队伍、队伍消息、触发器。规格里每个场景至少一个测试，
//! 另外 `team` 的每条子命令、`team modify` 的每个选项各测一次成功、一次失败（没有失败分支的在测试里写明）。
//! 侧边栏画在屏幕上的样子在客户端，这里看的是引擎交给界面的 `Commands::sidebar()`。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气，玩家 `Player` 在 (0.5, 64, 0.5)，生存模式。
//! `CommandGame::tick` 不走生物更新，要生物动的地方另外用 `Game::mob_ticks`。文字不翻译，反馈是 `键(参数1, 参数2)`。
//! 语言键、参数的次序照原版 26.3 `server/commands/{TeamCommand,TeamMsgCommand,TriggerCommand,ScoreboardCommand}`、
//! `world/scores/{Scoreboard,PlayerTeam}`、`client/gui/Hud.displayScoreboardSidebar`、`server/level/ServerPlayer`。

use glam::DVec3;
use modtest::commandhost::{CommandGame, text};
use sim::commands::Line;
use sim::hooks::command::{PLAYER_NAME, PermissionLevel, Text};
use sim::mob::{Kind, PLAYER};
use sim::vitals::Cause;

// ---------------- 辅助 ----------------

const RED: u32 = 0xFF5555;
const GOLD: u32 = 0xFFAA00;
const AQUA: u32 = 0x55FFFF;

const IF_FAIL: &str = "commands.execute.conditional.fail";
const NO_TEAM: &str = "team.notFound";
const READ_ONLY: &str = "arguments.objective.readonly";

fn run_all(g: &mut CommandGame, lines: &[&str]) {
    for l in lines {
        g.ok(l);
    }
}

/// 看到的侧边栏：各段字和颜色。
#[derive(Debug, PartialEq)]
struct Seen {
    title: Line,
    lines: Vec<(Line, Line)>,
}

fn line(t: &Text) -> Line {
    Line(t.runs(&|key, args| if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }).into_iter().map(|(s, style)| (s, style.color)).collect())
}

/// 有侧边栏时的那一份。
fn sidebar(g: &CommandGame) -> Seen {
    let s = g.commands.sidebar().expect("应该有侧边栏");
    Seen { title: line(&s.title), lines: s.lines.iter().map(|(n, v)| (line(n), line(v))).collect() }
}

/// 侧边栏各行的字：(名字, 分数)。
fn rows(g: &CommandGame) -> Vec<(String, String)> {
    sidebar(g).lines.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
}

fn row(name: &str, score: &str) -> (String, String) {
    (name.to_string(), score.to_string())
}

/// 执行一行，要成功：(返回值, 反馈)。
fn done(g: &mut CommandGame, line: &str) -> (i32, Vec<String>) {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results.len(), 1, "{line} 该正好执行一次：{:?}", o.results);
    assert!(o.results[0].0, "{line} 没有成功");
    (o.results[0].1, o.feedback.iter().map(text).collect())
}

/// 队伍里的成员，按名字排。
fn members(g: &CommandGame, team: &str) -> Vec<String> {
    g.commands.scoreboard.team(team).unwrap_or_else(|| panic!("没有队伍 {team}")).members.iter().cloned().collect()
}

fn pig(g: &mut CommandGame, x: f64, z: f64) -> u32 {
    g.mob(Kind::Pig, DVec3::new(x, 64.0, z))
}

fn pos(g: &CommandGame, id: u32) -> DVec3 {
    g.host.game.mobs.get(id).unwrap_or_else(|| panic!("没有生物 {id}")).pos
}

/// 让这只生物有 `tag` 标签，命令里好指着它。
fn tag(g: &mut CommandGame, id: u32, tag: &str) {
    assert!(g.commands.add_tag(sim::commands::EntityId::Mob(id), tag));
}

/// 把玩家弄死。
fn kill_player(g: &mut CommandGame) {
    g.host.game.player.hurt(Cause::Void, 99.0);
    assert!(!g.host.game.player.alive(), "前提：玩家死了");
}

// ---------------- 侧边栏 ----------------

/// 能力 commands-scoreboard / 侧边栏 / 次序和隐藏的名字
#[test]
fn sidebar_order_and_hidden() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add t dummy");
    for (name, v) in [("b", 3), ("a", 3), ("c", 9), ("#hidden", 5)] {
        g.ok(&format!("scoreboard players set {name} t {v}"));
    }
    g.ok("scoreboard objectives setdisplay sidebar t");
    assert_eq!(rows(&g), [row("c", "9"), row("a", "3"), row("b", "3")]);
    assert_eq!(sidebar(&g).title.to_string(), "t");

    // 标题是显示名，改了跟着变
    g.ok(r#"scoreboard objectives modify t displayname {text:"得分",color:"gold"}"#);
    assert_eq!(sidebar(&g).title, Line(vec![("得分".into(), Some(GOLD))]));
}

/// 能力 commands-scoreboard / 侧边栏 / 次序和隐藏的名字（同分按名字，`String.CASE_INSENSITIVE_ORDER`；别的记分项的名字不画）
#[test]
fn sidebar_ties_ignore_case() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["scoreboard objectives add t dummy", "scoreboard objectives add u dummy", "scoreboard objectives setdisplay sidebar t"]);
    for name in ["B", "a", "C", "d"] {
        g.ok(&format!("scoreboard players set {name} t 1"));
    }
    g.ok("scoreboard players set other u 7");
    g.ok("scoreboard players set low t -4");
    assert_eq!(rows(&g), [row("a", "1"), row("B", "1"), row("C", "1"), row("d", "1"), row("low", "-4")]);
}

/// 能力 commands-scoreboard / 侧边栏 / 最多 15 行
#[test]
fn sidebar_at_most_15_lines() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["scoreboard objectives add t dummy", "scoreboard objectives setdisplay sidebar t"]);
    for v in 1..=20 {
        g.ok(&format!("scoreboard players set n{v} t {v}"));
    }
    let want: Vec<_> = (6..=20).rev().map(|v| row(&format!("n{v}"), &v.to_string())).collect();
    assert_eq!(want.len(), 15);
    assert_eq!(rows(&g), want, "从 20 分到 6 分");
    // 不画的名字不占行数（先去掉 `#` 开头的，再数 15 行）
    g.ok("scoreboard players set #top t 100");
    assert_eq!(rows(&g), want);
}

/// 能力 commands-scoreboard / 侧边栏 / 队伍的侧边栏
#[test]
fn sidebar_of_team_color() {
    let mut g = CommandGame::new();
    run_all(&mut g, &[
        "scoreboard objectives add t dummy",
        "scoreboard objectives add u dummy",
        "scoreboard objectives setdisplay sidebar t",
        "scoreboard objectives setdisplay sidebar.team.red u",
        "team add r",
        "team modify r color red",
        "team add b",
        "team modify b color blue",
        "team add plain",
    ]);
    let title = |g: &CommandGame| sidebar(g).title.to_string();
    assert_eq!(title(&g), "t", "不在队里");
    g.ok("team join r");
    assert_eq!(title(&g), "u");
    g.ok("team leave @s");
    assert_eq!(title(&g), "t");
    // 别的颜色没有设、队伍没有颜色：画 sidebar 的
    g.ok("team join b");
    assert_eq!(title(&g), "t", "蓝队没有自己的侧边栏");
    g.ok("team join plain");
    assert_eq!(title(&g), "t", "没有颜色的队");
    // 只设了队伍的，别的人什么都看不到
    g.ok("scoreboard objectives setdisplay sidebar");
    assert_eq!(g.commands.sidebar(), None);
    g.ok("team join r");
    assert_eq!(title(&g), "u");
}

/// 能力 commands-scoreboard / 侧边栏 / 没有设
#[test]
fn sidebar_cleared() {
    let mut g = CommandGame::new();
    assert_eq!(g.commands.sidebar(), None, "一开始没有");
    run_all(&mut g, &["scoreboard objectives add t dummy", "scoreboard players set a t 1", "scoreboard objectives setdisplay sidebar t"]);
    assert_eq!(rows(&g).len(), 1);
    assert_eq!(g.fail("scoreboard objectives setdisplay sidebar t"), "commands.scoreboard.objectives.display.alreadySet");
    g.ok("scoreboard objectives setdisplay sidebar");
    assert_eq!(g.commands.sidebar(), None);
    assert_eq!(g.fail("scoreboard objectives setdisplay sidebar"), "commands.scoreboard.objectives.display.alreadyEmpty");
    // 记分项删了，位置也空出来
    g.ok("scoreboard objectives setdisplay sidebar t");
    g.ok("scoreboard objectives remove t");
    assert_eq!(g.commands.sidebar(), None);
}

// ---------------- 数字格式和显示名 ----------------

/// 能力 commands-scoreboard / 数字格式和显示名 / 记分项的格式
#[test]
fn objective_number_format() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["scoreboard objectives add t dummy", "scoreboard players set a t 7", "scoreboard objectives setdisplay sidebar t"]);
    let score = |g: &CommandGame| sidebar(g).lines[0].1.clone();
    let red = Line(vec![("7".into(), Some(RED))]);
    assert_eq!(score(&g), red, "默认是红色");

    let key = |k: &str| vec![format!("commands.scoreboard.objectives.modify.objectiveFormat.{k}(t)")];
    assert_eq!(done(&mut g, r#"scoreboard objectives modify t numberformat fixed "x""#), (0, key("set")));
    assert_eq!(score(&g).to_string(), "x");
    assert_eq!(done(&mut g, "scoreboard objectives modify t numberformat blank"), (0, key("set")));
    assert_eq!(score(&g).to_string(), "");
    assert_eq!(done(&mut g, r#"scoreboard objectives modify t numberformat styled {color:"gold"}"#), (0, key("set")));
    assert_eq!(score(&g), Line(vec![("7".into(), Some(GOLD))]));
    assert_eq!(done(&mut g, "scoreboard objectives modify t numberformat"), (0, key("clear")));
    assert_eq!(score(&g), red);

    assert_eq!(g.fail("scoreboard objectives modify nope numberformat blank"), "arguments.objective.notFound");
}

/// 能力 commands-scoreboard / 数字格式和显示名 / 分数自己的
#[test]
fn score_own_display_and_format() {
    let mut g = CommandGame::new();
    run_all(&mut g, &[
        "scoreboard objectives add t dummy",
        "scoreboard players set a t 5",
        "scoreboard players set b t 3",
        "scoreboard objectives setdisplay sidebar t",
        "scoreboard objectives modify t numberformat blank",
    ]);
    let set = |what: &str, args: &str| vec![format!("commands.scoreboard.players.display.{what}.success.single({args})")];
    assert_eq!(done(&mut g, r#"scoreboard players display numberformat a t fixed "y""#), (1, set("numberFormat.set", "a, [t]")));
    assert_eq!(done(&mut g, r#"scoreboard players display name a t {"text":"甲","color":"aqua"}"#), (1, set("name.set", "甲, a, [t]")));
    let s = sidebar(&g);
    assert_eq!(s.lines[0].0, Line(vec![("甲".into(), Some(AQUA))]));
    assert_eq!(rows(&g), [row("甲", "y"), row("b", "")]);

    // 存档带着走
    g.save_and_load();
    assert_eq!(sidebar(&g), s);

    // 不写就是清掉
    assert_eq!(done(&mut g, "scoreboard players display numberformat a t"), (1, set("numberFormat.clear", "a, [t]")));
    assert_eq!(done(&mut g, "scoreboard players display name a t"), (1, set("name.clear", "a, [t]")));
    assert_eq!(rows(&g), [row("a", ""), row("b", "")]);
    assert_eq!(g.score("a", "t"), Some(5), "只改样子，不改分数");
    assert_eq!(g.fail("scoreboard players display name a nope"), "arguments.objective.notFound");
}

/// 能力 commands-scoreboard / 数字格式和显示名（`displayautoupdate`：`ScoreAccess.set` 时显示名换成实体这会儿的显示名）
#[test]
fn display_auto_update() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["scoreboard objectives add t dummy", "scoreboard objectives setdisplay sidebar t"]);
    let p = pig(&mut g, 3.5, 0.5);
    let uuid = g.mob_name(p);
    run_all(&mut g, &["scoreboard players set @e[type=pig] t 3", r#"data merge entity @e[type=pig,limit=1] {CustomName:"阿猪"}"#, "scoreboard players set @e[type=pig] t 4"]);
    assert_eq!(rows(&g), [row(&uuid, "4")], "默认关着：显示记分板里的名字");

    g.ok("scoreboard objectives modify t displayautoupdate true");
    assert_eq!(rows(&g), [row(&uuid, "4")], "分数没有再写，名字不变");
    // 数没变也算写了一次
    g.ok("scoreboard players set @e[type=pig] t 4");
    assert_eq!(rows(&g), [row("阿猪", "4")]);
    g.ok(r#"data merge entity @e[type=pig,limit=1] {CustomName:"二猪"}"#);
    g.ok("scoreboard players add @e[type=pig] t 1");
    assert_eq!(rows(&g), [row("二猪", "5")]);

    // 进了队：显示名自己带一层前后缀，画侧边栏时照队伍又套一层（Entity.getDisplayName、Hud.displayScoreboardSidebar 各一次）
    run_all(&mut g, &["team add r", r#"team modify r prefix "[红]""#, r#"team modify r suffix "!""#, "team join r @e[type=pig]"]);
    assert_eq!(rows(&g), [row("[红]二猪!", "5")]);
    g.ok("scoreboard players set @e[type=pig] t 6");
    assert_eq!(rows(&g), [row("[红][红]二猪!!", "6")]);

    // 只是一个名字的没有显示名；关掉以后不再跟着变
    g.ok("scoreboard players set nobody t 1");
    assert_eq!(rows(&g)[1], row("nobody", "1"));
    g.ok("team leave @e[type=pig]");
    g.ok("scoreboard objectives modify t displayautoupdate false");
    g.ok("scoreboard players set @e[type=pig] t 7");
    assert_eq!(rows(&g)[0], row("[红]二猪!", "7"));
}

/// 能力 commands-scoreboard / 数字格式和显示名（`displayautoupdate`：自己会变的准则也走 `ScoreAccess.set`，显示名一样跟着换）
#[test]
fn display_auto_update_with_own_criteria() {
    let mut g = CommandGame::new();
    g.tick(1);
    run_all(&mut g, &[
        "scoreboard objectives add h health",
        "scoreboard objectives setdisplay sidebar h",
        "scoreboard objectives modify h displayautoupdate true",
        "team add r",
        r#"team modify r prefix "[红]""#,
        "team join r",
    ]);
    g.host.game.player.vitals.health = 7.0;
    g.tick(1);
    // 显示名是 `[红]Player`，侧边栏再套一层
    assert_eq!(rows(&g), [row("[红][红]Player", "7")]);
}

/// 能力 commands-scoreboard / 数字格式和显示名（design.md Migration Plan：旧存档里显示名是一个字符串，读得回来）
#[test]
fn old_save_plain_display_name() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["scoreboard objectives add t dummy", "scoreboard players set a t 2", "scoreboard objectives setdisplay sidebar t"]);
    let mut saved = g.commands.save(&[], &[], 0);
    let display = &mut saved["scoreboard"]["objectives"]["t"]["display"];
    assert!(!display.is_null(), "前提：存档里有显示名");
    *display = "旧名".into();
    g.commands.restore(&saved, &[], &[], 0);
    assert_eq!(sidebar(&g).title, Line(vec![("旧名".into(), None)]));
    assert_eq!(rows(&g), [row("a", "2")]);
}

// ---------------- 自己会变的准则 ----------------

/// 能力 commands-scoreboard / 自己会变的准则 / 血
#[test]
fn criteria_health() {
    let mut g = CommandGame::new();
    g.tick(1);
    g.ok("scoreboard objectives add h health");
    g.tick(2);
    assert_eq!(g.score(PLAYER_NAME, "h"), None, "血没有变过，还没有分数");
    g.host.game.player.vitals.health = 13.5;
    g.tick(1);
    assert_eq!(g.score(PLAYER_NAME, "h"), Some(14), "往上取整");

    g.ok("scoreboard objectives add t dummy");
    g.ok("scoreboard players set a t 1");
    for line in [
        "scoreboard players set Player h 1",
        "scoreboard players set @s h 1",
        "scoreboard players add @s h 1",
        "scoreboard players remove @s h 1",
        "scoreboard players operation @s h = a t",
    ] {
        assert_eq!(g.fail(line), READ_ONLY, "{line}");
    }
    assert_eq!(g.score(PLAYER_NAME, "h"), Some(14), "报错的不能改分数");
    // 当来源可以
    g.ok("scoreboard players operation a t = @s h");
    assert_eq!(g.score("a", "t"), Some(14));

    // 伤害吸收也算
    g.host.game.player.vitals.absorption = 4.0;
    g.tick(1);
    assert_eq!(g.score(PLAYER_NAME, "h"), Some(18));
}

/// 能力 commands-scoreboard / 自己会变的准则（需求正文：`food`、`air`、`armor`，值变了的那一刻更新，命令改不了）
#[test]
fn criteria_food_air_armor() {
    let mut g = CommandGame::new();
    g.tick(1);
    run_all(&mut g, &["scoreboard objectives add food food", "scoreboard objectives add air air", "scoreboard objectives add armor armor"]);
    let now = |g: &CommandGame| ["food", "air", "armor"].map(|o| g.score(PLAYER_NAME, o));
    g.tick(1);
    assert_eq!(now(&g), [None; 3], "都没有变过");
    g.host.game.player.vitals.food = 12;
    g.tick(1);
    assert_eq!(now(&g), [Some(12), None, None], "只有变了的那个有分数");
    g.host.game.player.vitals.air = 200;
    g.host.game.player.vitals.guard.armor = 15.0;
    g.tick(1);
    assert_eq!(now(&g), [Some(12), Some(200), Some(15)]);
    for o in ["food", "air", "armor"] {
        assert_eq!(g.fail(&format!("scoreboard players set @s {o} 1")), READ_ONLY, "{o}");
    }
    // `xp`、`level` 引擎里没有经验，分数不会变；一样改不了
    for o in ["xp", "level"] {
        g.ok(&format!("scoreboard objectives add {o} {o}"));
        assert_eq!(g.fail(&format!("scoreboard players set @s {o} 1")), READ_ONLY, "{o}");
    }
}

/// 能力 commands-scoreboard / 自己会变的准则 / 击杀和死亡
#[test]
fn criteria_kills_and_deaths() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["scoreboard objectives add k totalKillCount", "scoreboard objectives add d deathCount", "scoreboard objectives add p playerKillCount"]);
    let pigs = [pig(&mut g, 3.5, 0.5), pig(&mut g, 6.5, 0.5)];
    for p in pigs {
        g.host.game.kill(p, true);
        g.tick(1);
    }
    assert_eq!(g.score(PLAYER_NAME, "k"), Some(2));

    // 自己摔死的
    let fallen = g.mob(Kind::Pig, DVec3::new(9.5, 100.0, 0.5));
    let mut n = 0;
    while g.host.game.mobs.get(fallen).is_some_and(|m| m.alive()) && n < 200 {
        g.host.game.mob_ticks(1);
        n += 1;
    }
    assert!(n < 200, "前提：从 36 格高处掉下来该摔死");
    g.tick(1);
    assert_eq!(g.score(PLAYER_NAME, "k"), Some(2), "自己摔死的不算玩家的");
    assert_eq!(g.score(PLAYER_NAME, "d"), None, "玩家还没死过");

    kill_player(&mut g);
    g.tick(5);
    assert_eq!(g.score(PLAYER_NAME, "d"), Some(1), "躺着的时候不重复算");
    g.host.game.respawn();
    g.tick(2);
    assert_eq!((g.score(PLAYER_NAME, "k"), g.score(PLAYER_NAME, "d")), (Some(2), Some(1)));
    assert_eq!(g.score(PLAYER_NAME, "p"), None, "没有杀过玩家");

    // 这几个不是只读的，命令能改；再死一次在改过的数上加
    g.ok("scoreboard players set @s d 10");
    kill_player(&mut g);
    g.tick(1);
    assert_eq!(g.score(PLAYER_NAME, "d"), Some(11));
}

/// 能力 commands-scoreboard / 自己会变的准则（需求正文：`teamkill.<颜色>` 加给杀的人，看的是死的那个的队）
#[test]
fn criteria_teamkill() {
    let mut g = CommandGame::new();
    run_all(&mut g, &[
        "scoreboard objectives add red teamkill.red",
        "scoreboard objectives add blue teamkill.blue",
        "team add r",
        "team modify r color red",
        "team add plain",
    ]);
    let (in_red, no_color, alone) = (pig(&mut g, 3.5, 0.5), pig(&mut g, 6.5, 0.5), pig(&mut g, 9.5, 0.5));
    tag(&mut g, in_red, "a");
    tag(&mut g, no_color, "b");
    g.ok("team join r @e[tag=a]");
    g.ok("team join plain @e[tag=b]");
    let now = |g: &CommandGame| (g.score(PLAYER_NAME, "red"), g.score(PLAYER_NAME, "blue"));
    for p in [no_color, alone] {
        g.host.game.kill(p, true);
        g.tick(1);
        assert_eq!(now(&g), (None, None), "没有颜色的队、没有队的都不算");
    }
    g.host.game.kill(in_red, true);
    g.tick(1);
    assert_eq!(now(&g), (Some(1), None));
    g.tick(3);
    assert_eq!(now(&g), (Some(1), None), "只算一次");
    assert_eq!(g.fail("scoreboard objectives add bad teamkill.pink"), "argument.criteria.invalid");
}

/// 能力 commands-scoreboard / 自己会变的准则（需求正文：`killedByTeam.<颜色>` 加给死的那个，看的是杀的人的队）
#[test]
fn criteria_killed_by_team() {
    let mut g = CommandGame::new();
    run_all(&mut g, &[
        "scoreboard objectives add red killedByTeam.red",
        "scoreboard objectives add blue killedByTeam.blue",
        "team add r",
        "team modify r color red",
    ]);
    let (first, second, third) = (pig(&mut g, 3.5, 0.5), pig(&mut g, 6.5, 0.5), pig(&mut g, 9.5, 0.5));
    let names = [first, second, third].map(|p| g.mob_name(p));
    g.host.game.kill(first, true);
    g.tick(1);
    assert_eq!(g.score(&names[0], "red"), None, "玩家不在队里");
    g.ok("team join r");
    g.host.game.kill(second, true);
    // 不是玩家打死的
    g.host.game.kill(third, false);
    g.tick(1);
    assert_eq!((g.score(&names[1], "red"), g.score(&names[1], "blue")), (Some(1), None));
    assert_eq!(g.score(&names[2], "red"), None);
    assert_eq!(g.score(PLAYER_NAME, "red"), None, "不加给玩家");
}

// ---------------- 队伍 ----------------

/// 能力 commands-scoreboard / 队伍 / 建、加入、列
#[test]
fn team_add_join_list() {
    let mut g = CommandGame::new();
    assert_eq!(done(&mut g, "team list"), (0, vec!["commands.team.list.teams.empty".into()]));
    assert_eq!(done(&mut g, "team add r"), (1, vec!["commands.team.add.success([r])".into()]));
    assert_eq!(done(&mut g, "team list r"), (0, vec!["commands.team.list.members.empty([r])".into()]));
    assert_eq!(done(&mut g, "team join r"), (1, vec!["commands.team.join.success.single(Player, [r])".into()]));
    assert_eq!(done(&mut g, "team join r a"), (1, vec!["commands.team.join.success.single(a, [r])".into()]));
    let (n, fb) = done(&mut g, "team list r");
    assert_eq!(n, 2);
    // 成员的次序原版不保证
    let either = ["Player, a", "a, Player"].map(|m| vec![format!("commands.team.list.members.success([r], 2, {m})")]);
    assert!(either.contains(&fb), "{fb:?}");
    assert_eq!(g.fail("team add r"), "commands.team.add.duplicate");
    assert_eq!(members(&g, "r").len(), 2, "报错的 add 不能清空队伍");

    // 带显示名的
    assert_eq!(done(&mut g, r#"team add b "蓝队""#), (2, vec!["commands.team.add.success([蓝队])".into()]));
    assert_eq!(done(&mut g, "team list").0, 2);
    // `team list` 没有失败的分支，`team list <队>` 只有没有这个队
    assert_eq!(g.fail("team list nope"), NO_TEAM);
    assert_eq!(g.fail("team join nope a"), NO_TEAM);
}

/// 能力 commands-scoreboard / 队伍 / 建、加入、列（一次加几个：反馈是个数）
#[test]
fn team_join_many() {
    let mut g = CommandGame::new();
    pig(&mut g, 3.5, 0.5);
    pig(&mut g, 6.5, 0.5);
    g.ok("team add r");
    assert_eq!(done(&mut g, "team join r @e[type=pig]"), (2, vec!["commands.team.join.success.multiple(2, [r])".into()]));
    assert_eq!(members(&g, "r").len(), 2);
}

/// 能力 commands-scoreboard / 队伍（需求正文：`remove`、`empty`）
#[test]
fn team_remove_and_empty() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["team add r", "team add b", "team join r a", "team join r c"]);
    assert_eq!(done(&mut g, "team empty r"), (2, vec!["commands.team.empty.success(2, [r])".into()]));
    assert!(members(&g, "r").is_empty());
    assert_eq!(g.fail("team empty r"), "commands.team.empty.unchanged");
    assert_eq!(g.fail("team empty nope"), NO_TEAM);

    // 返回剩下几个队
    g.ok("team join r");
    assert_eq!(done(&mut g, "team remove r"), (1, vec!["commands.team.remove.success([r])".into()]));
    assert_eq!(g.fail("team remove r"), NO_TEAM);
    assert_eq!(g.ok("execute if entity @a[team=]"), 1, "队没了，成员就没有队");
}

/// 能力 commands-scoreboard / 队伍 / 换队和离开
#[test]
fn team_switch_and_leave() {
    let mut g = CommandGame::new();
    let p = pig(&mut g, 3.5, 0.5);
    let name = g.mob_name(p);
    run_all(&mut g, &["team add r", "team add b", "team join r @e[type=pig]"]);
    assert_eq!(members(&g, "r"), [name.clone()]);
    g.ok("team join b @e[type=pig]");
    assert_eq!((members(&g, "r"), members(&g, "b")), (vec![], vec![name]), "一个名字只在一个队里");

    assert_eq!(done(&mut g, "team leave @e[type=pig]").0, 1);
    assert!(members(&g, "b").is_empty());
    assert_eq!(done(&mut g, "team leave @e[type=pig]"), (0, vec!["commands.team.leave.success.multiple(0)".into()]));
    // 能失败的只有一个都没选到
    assert_eq!(g.fail("team leave @e[type=cow]"), "argument.entity.notfound.entity");
    g.ok("team join b a");
    assert_eq!(done(&mut g, "team leave a"), (1, vec!["commands.team.leave.success.single(a)".into()]));
}

/// 能力 commands-scoreboard / 队伍 / 选项
#[test]
fn team_options() {
    let mut g = CommandGame::new();
    g.ok("team add r");
    assert_eq!(done(&mut g, "team modify r color red").0, 0);
    assert_eq!(g.fail("team modify r color red"), "commands.team.option.color.unchanged");
    assert_eq!(g.fail("team modify r friendlyFire true"), "commands.team.option.friendlyfire.alreadyEnabled");
    assert_eq!(done(&mut g, "team modify r collisionRule never").0, 0);
}

/// 能力 commands-scoreboard / 队伍 / 选项（每个选项：成功的反馈，再来一次报的错）
#[test]
fn team_every_option() {
    let mut g = CommandGame::new();
    g.ok("team add r");
    // 刚建好的队就是这些值，设成一样的报错
    for (line, key) in [
        ("color reset", "color.unchanged"),
        ("friendlyFire true", "friendlyfire.alreadyEnabled"),
        ("seeFriendlyInvisibles true", "seeFriendlyInvisibles.alreadyEnabled"),
        ("nametagVisibility always", "nametagVisibility.unchanged"),
        ("deathMessageVisibility always", "deathMessageVisibility.unchanged"),
        ("collisionRule always", "collisionRule.unchanged"),
        (r#"displayName "r""#, "name.unchanged"),
    ] {
        assert_eq!(g.fail(&format!("team modify r {line}")), format!("commands.team.option.{key}"), "{line}");
    }
    for (line, success, again) in [
        ("color red", "color.success([r], red)", "color.unchanged"),
        ("color reset", "color.clear.success([r])", "color.unchanged"),
        ("friendlyFire false", "friendlyfire.disabled([r])", "friendlyfire.alreadyDisabled"),
        ("friendlyFire true", "friendlyfire.enabled([r])", "friendlyfire.alreadyEnabled"),
        ("seeFriendlyInvisibles false", "seeFriendlyInvisibles.disabled([r])", "seeFriendlyInvisibles.alreadyDisabled"),
        ("seeFriendlyInvisibles true", "seeFriendlyInvisibles.enabled([r])", "seeFriendlyInvisibles.alreadyEnabled"),
        ("nametagVisibility never", "nametagVisibility.success([r], team.visibility.never)", "nametagVisibility.unchanged"),
        ("nametagVisibility hideForOtherTeams", "nametagVisibility.success([r], team.visibility.hideForOtherTeams)", "nametagVisibility.unchanged"),
        ("nametagVisibility hideForOwnTeam", "nametagVisibility.success([r], team.visibility.hideForOwnTeam)", "nametagVisibility.unchanged"),
        ("nametagVisibility always", "nametagVisibility.success([r], team.visibility.always)", "nametagVisibility.unchanged"),
        ("deathMessageVisibility never", "deathMessageVisibility.success([r], team.visibility.never)", "deathMessageVisibility.unchanged"),
        ("deathMessageVisibility hideForOtherTeams", "deathMessageVisibility.success([r], team.visibility.hideForOtherTeams)", "deathMessageVisibility.unchanged"),
        ("deathMessageVisibility hideForOwnTeam", "deathMessageVisibility.success([r], team.visibility.hideForOwnTeam)", "deathMessageVisibility.unchanged"),
        ("deathMessageVisibility always", "deathMessageVisibility.success([r], team.visibility.always)", "deathMessageVisibility.unchanged"),
        ("collisionRule never", "collisionRule.success([r], team.collision.never)", "collisionRule.unchanged"),
        ("collisionRule pushOwnTeam", "collisionRule.success([r], team.collision.pushOwnTeam)", "collisionRule.unchanged"),
        ("collisionRule pushOtherTeams", "collisionRule.success([r], team.collision.pushOtherTeams)", "collisionRule.unchanged"),
        ("collisionRule always", "collisionRule.success([r], team.collision.always)", "collisionRule.unchanged"),
        (r#"displayName "红队""#, "name.success([红队])", "name.unchanged"),
    ] {
        let line = format!("team modify r {line}");
        assert_eq!(done(&mut g, &line), (0, vec![format!("commands.team.option.{success}")]), "{line}");
        assert_eq!(g.fail(&line), format!("commands.team.option.{again}"), "再来一次 {line}");
    }
    // 前缀、后缀和原来一样也算成功，返回 1；能失败的只有没有这个队
    for (which, value) in [("prefix", "<"), ("suffix", ">")] {
        let line = format!(r#"team modify r {which} "{value}""#);
        for _ in 0..2 {
            assert_eq!(done(&mut g, &line), (1, vec![format!("commands.team.option.{which}.success({value})")]), "{line}");
        }
        assert_eq!(g.fail(&format!(r#"team modify nope {which} "x""#)), NO_TEAM);
    }
    assert_eq!(g.fail("team modify nope color red"), NO_TEAM);
    assert_eq!(g.fail("team modify r color pink"), "argument.color.invalid");
}

/// 能力 commands-scoreboard / 队伍（要 2 级权限）
#[test]
fn team_needs_permission() {
    let mut g = CommandGame::new();
    let o = g.run_as(PermissionLevel::All, "team add r");
    assert!(o.error.is_some() && o.results.is_empty(), "{o:?}");
    assert!(g.commands.scoreboard.team("r").is_none());
}

/// 能力 commands-scoreboard / 队伍 / 名字的前后缀
#[test]
fn team_prefix_and_suffix() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["team add r", r#"team modify r prefix "[红]""#, r#"team modify r suffix "!""#, "team join r"]);
    g.ok("say hi");
    assert_eq!(g.host.chat.len(), 1);
    assert_eq!(g.host.chat[0].0, "chat.type.announcement([红]Player!, hi)");
    assert_eq!(g.ok("execute if entity @a[name=Player]"), 1);
    assert_eq!(g.fail("execute if entity @a[name=\"[红]Player!\"]"), IF_FAIL);

    // 别的反馈、选择器组件里也带；记分板里的名字不带
    g.ok("scoreboard objectives add t dummy");
    assert_eq!(done(&mut g, "scoreboard players set @s t 1").1, ["commands.scoreboard.players.set.success.single([t], [红]Player!, 1)"]);
    assert_eq!(g.score(PLAYER_NAME, "t"), Some(1));
    g.ok(r#"tellraw @s {selector:"@s"}"#);
    assert_eq!(g.host.chat[1].0, "[红]Player!");
    // 离开以后没有了
    g.ok("team leave @s");
    g.ok("say hi");
    assert_eq!(g.host.chat[2].0, "chat.type.announcement(Player, hi)");
}

/// 能力 commands-scoreboard / 队伍 / 名字的前后缀（侧边栏上的名字也带，没有颜色的字用队伍的颜色）
#[test]
fn team_name_on_sidebar() {
    let mut g = CommandGame::new();
    run_all(&mut g, &[
        "scoreboard objectives add t dummy",
        "scoreboard players set a t 1",
        "scoreboard objectives setdisplay sidebar t",
        "team add r",
        r#"team modify r prefix {text:"<",color:"gold"}"#,
        r#"team modify r suffix ">""#,
        "team join r a",
    ]);
    assert_eq!(sidebar(&g).lines[0].0, Line(vec![("<".into(), Some(GOLD)), ("a>".into(), None)]));
    g.ok("team modify r color aqua");
    assert_eq!(rows(&g), [row("<a>", "1")]);
    let name = sidebar(&g).lines[0].0.clone();
    let colors: Vec<_> = name.0.iter().flat_map(|(s, c)| s.chars().map(move |ch| (ch, *c))).collect();
    assert_eq!(colors, [('<', Some(GOLD)), ('a', Some(AQUA)), ('>', Some(AQUA))]);
}

/// 能力 commands-scoreboard / 队伍 / 选择器
#[test]
fn team_selector() {
    let mut g = CommandGame::new();
    let (mine, other) = (pig(&mut g, 3.5, 0.5), pig(&mut g, 6.5, 0.5));
    g.ok("team add r");
    tag(&mut g, mine, "m");
    g.ok("team join r @e[tag=m]");
    for (n, (cond, want)) in [("r", mine), ("", other), ("!r", other), ("!", mine)].into_iter().enumerate() {
        assert_eq!(g.ok(&format!("execute if entity @e[type=pig,team={cond}]")), 1, "team={cond}");
        let mark = format!("got{n}");
        g.ok(&format!("tag @e[type=pig,team={cond}] add {mark}"));
        let got: Vec<u32> = [mine, other].into_iter().filter(|id| g.commands.tags(sim::commands::EntityId::Mob(*id)).is_some_and(|t| t.contains(&mark))).collect();
        assert_eq!(got, [want], "team={cond}");
    }
}

/// 两头挨着的猪各自执行 `setup`（标签 `a`、`b`）以后过 20 刻：(原来的距离, 现在的距离)。
fn after_20_ticks(setup: &[&str]) -> (f64, f64) {
    let mut g = CommandGame::new();
    let (a, b) = (pig(&mut g, 8.4, 8.5), pig(&mut g, 8.6, 8.5));
    tag(&mut g, a, "a");
    tag(&mut g, b, "b");
    run_all(&mut g, setup);
    let before = pos(&g, a).distance(pos(&g, b));
    for _ in 0..20 {
        g.tick(1);
        g.host.game.mob_ticks(1);
    }
    (before, pos(&g, a).distance(pos(&g, b)))
}

/// 推开了没有：猪宽 0.9，推开以后离得比原来远得多。
fn pushed((before, after): (f64, f64)) -> bool {
    assert!((before - 0.2).abs() < 1e-6, "前提：站在同一格，相距 0.2");
    if after > 0.6 {
        return true;
    }
    assert!((after - before).abs() < 0.05, "既不算推开也不算没动：{after}");
    false
}

/// 能力 commands-scoreboard / 队伍 / 碰撞
#[test]
fn team_collision_never() {
    let never = ["team add r", "team modify r collisionRule never", "team join r @e[tag=a]", "team join r @e[tag=b]"];
    assert!(!pushed(after_20_ticks(&never)), "never 的队里推开了");
    assert!(pushed(after_20_ticks(&[])), "没有队的没有推开");
}

/// 能力 commands-scoreboard / 队伍 / 碰撞（四种规则，同队和不同队；照 `EntitySelector.pushableBy`）
#[test]
fn team_collision_rules() {
    // 原版的枚举名和意思是反的：pushOwnTeam 挡的是同队的，pushOtherTeams 挡的是别人
    for (rule, own, others) in [("always", true, true), ("never", false, false), ("pushOwnTeam", false, true), ("pushOtherTeams", true, false)] {
        let modify = format!("team modify r collisionRule {rule}");
        let mut setup = vec!["team add r", "team add o"];
        if rule != "always" {
            setup.push(&modify);
        }
        setup.push("team join r @e[tag=a]");
        let same: Vec<&str> = setup.iter().copied().chain(["team join r @e[tag=b]"]).collect();
        assert_eq!(pushed(after_20_ticks(&same)), own, "{rule}，同队");
        let differ: Vec<&str> = setup.iter().copied().chain(["team join o @e[tag=b]"]).collect();
        assert_eq!(pushed(after_20_ticks(&differ)), others, "{rule}，另一个队");
        assert_eq!(pushed(after_20_ticks(&setup)), others, "{rule}，对方没有队");
    }
}

/// 能力 commands-scoreboard / 队伍 / 碰撞（玩家和生物）
#[test]
fn team_collision_with_player() {
    let push = |setup: &[&str]| {
        let mut g = CommandGame::new();
        pig(&mut g, 0.8, 0.5);
        run_all(&mut g, setup);
        g.tick(1);
        g.host.game.mob_ticks(1);
        g.host.game.mobs.out.push.iter().map(|p| p.1).sum::<DVec3>()
    };
    assert_ne!(push(&[]), DVec3::ZERO, "没有队：猪把玩家往外挤");
    assert_eq!(push(&["team add r", "team modify r collisionRule never", "team join r"]), DVec3::ZERO);
}

/// 能力 commands-scoreboard / 队伍（design.md D3：同队的生物不互相当目标，照 `TargetingConditions.test`）
#[test]
fn teammates_are_not_targets() {
    // 狼饿了会去打羊
    let hunted = |setup: &[&str]| {
        let mut g = CommandGame::new();
        let wolf = g.mob(Kind::Wolf, DVec3::new(8.5, 64.0, 8.5));
        let sheep = g.mob(Kind::Sheep, DVec3::new(11.5, 64.0, 8.5));
        run_all(&mut g, setup);
        g.tick(1);
        // 刚生出来的狼不饿，最多 6000 刻以后才打猎；这段时间里每刻把两只放回原处，免得走散了找不到
        for _ in 0..7000 {
            for m in &mut g.host.game.mobs.list {
                m.pos = DVec3::new(if m.id == wolf { 8.5 } else { 11.5 }, 64.0, 8.5);
            }
            g.host.game.mob_ticks(1);
            if g.host.game.mobs.get(wolf).is_some_and(|m| m.target == sheep) {
                return true;
            }
        }
        assert!([wolf, sheep].iter().all(|id| g.host.game.mobs.get(*id).is_some_and(|m| m.alive())), "前提：两只都还活着");
        false
    };
    let join = "team join r @e[type=!player]";
    assert!(hunted(&[]), "前提：没有队时狼会盯上羊");
    assert!(!hunted(&["team add r", join]), "同队的盯上了");
    assert!(hunted(&["team add r", "team add b", join, "team join b @e[type=sheep]"]), "不同队的照样打");
}

/// 能力 commands-scoreboard / 队伍（design.md D3：正在打的变成了自己人就不打了，照 `TargetGoal.canContinueToUse`）
#[test]
fn joining_ends_the_fight() {
    let mut g = CommandGame::new();
    let wolf = g.mob(Kind::Wolf, DVec3::new(8.5, 64.0, 8.5));
    let sheep = g.mob(Kind::Sheep, DVec3::new(18.5, 64.0, 8.5));
    let target = |g: &CommandGame| g.host.game.mobs.get(wolf).map(|m| m.target);
    // 狼被羊打了一下，要还手
    let game = &mut g.host.game;
    let i = game.mobs.find(wolf).unwrap();
    assert!(game.mobs.hurt(&game.world, i, 1.0, sheep, None, 0.0), "前提：打中了");
    g.tick(1);
    g.host.game.mob_ticks(5);
    assert_eq!(target(&g), Some(sheep), "前提：没有队时盯上了羊，接着打");
    assert!(g.host.game.mobs.get(sheep).is_some_and(|m| m.alive()), "前提：羊还活着");
    run_all(&mut g, &["team add r", "team join r @e[type=!player]"]);
    g.tick(1);
    g.host.game.mob_ticks(5);
    assert_eq!(target(&g), Some(0));
}

/// 能力 commands-scoreboard / 队伍 / 存档
#[test]
fn team_save_and_load() {
    let mut g = CommandGame::new();
    pig(&mut g, 3.5, 0.5);
    pig(&mut g, 6.5, 0.5);
    run_all(&mut g, &[
        "tag @e[type=pig,sort=nearest,limit=1] add mine",
        "team add r",
        "team add b",
        "team join r",
        "team join r @e[tag=mine]",
        "team modify r color red",
        r#"team modify r prefix {text:"[红]",color:"gold"}"#,
        r#"team modify r suffix "!""#,
        r#"team modify r displayName "红队""#,
        "team modify r friendlyFire false",
        "team modify r seeFriendlyInvisibles false",
        "team modify r nametagVisibility hideForOtherTeams",
        "team modify r deathMessageVisibility hideForOwnTeam",
        "team modify r collisionRule pushOwnTeam",
    ]);
    let before = ["r", "b"].map(|t| g.commands.scoreboard.team(t).cloned().expect("前提：有这个队"));
    assert_eq!(before[0].members.len(), 2);
    g.save_and_load();
    assert_eq!(["r", "b"].map(|t| g.commands.scoreboard.team(t).cloned().expect("读回来没有这个队")), before);
    // 认的还是原来那头猪，玩家也还在
    assert_eq!(g.ok("execute if entity @e[type=pig,team=r]"), 1);
    assert_eq!(g.ok("execute if entity @e[type=pig,team=r,tag=mine]"), 1);
    assert_eq!(g.ok("execute if entity @a[team=r]"), 1);
}

/// 能力 commands-scoreboard / 队伍 / 存档（读回来以后碰撞规则照样起作用：生物的编号换过了）
#[test]
fn team_collision_after_load() {
    let mut g = CommandGame::new();
    pig(&mut g, 8.4, 8.5);
    pig(&mut g, 8.6, 8.5);
    run_all(&mut g, &["team add r", "team modify r collisionRule never", "team join r @e[type=pig]"]);
    g.save_and_load();
    let ids: Vec<u32> = g.host.game.mobs.list.iter().map(|m| m.id).collect();
    for _ in 0..20 {
        g.tick(1);
        g.host.game.mob_ticks(1);
    }
    assert!(!pushed((0.2, pos(&g, ids[0]).distance(pos(&g, ids[1])))), "读档以后推开了");
}

/// 能力 commands-scoreboard / 队伍（死了的生物离队，玩家不离：`Scoreboard.entityRemoved`）
#[test]
fn dead_mob_leaves_team() {
    let mut g = CommandGame::new();
    let (dead, alive) = (pig(&mut g, 3.5, 0.5), pig(&mut g, 6.5, 0.5));
    let left = g.mob_name(alive);
    run_all(&mut g, &["team add r", "team join r @e[type=pig]", "team join r"]);
    assert_eq!(members(&g, "r").len(), 3);
    g.host.game.kill(dead, false);
    kill_player(&mut g);
    // 倒下的动画走完，实体没了
    g.host.game.mob_ticks(30);
    assert!(g.host.game.mobs.get(dead).is_none(), "前提：死猪已经没了");
    g.tick(1);
    let mut want = vec![PLAYER_NAME.to_string(), left];
    want.sort();
    assert_eq!(members(&g, "r"), want);
}

/// 能力 commands-scoreboard / 队伍（召唤时 NBT 里的 `Team`：`LivingEntity.readAdditionalSaveData`）
#[test]
fn summon_with_team() {
    let mut g = CommandGame::new();
    g.ok("team add r");
    g.ok(r#"summon pig 3 64 3 {Team:"r"}"#);
    assert_eq!(g.ok("execute if entity @e[type=pig,team=r]"), 1);
    assert_eq!(members(&g, "r").len(), 1);
    // 没有这个队：照样召唤，只是没有队
    g.ok(r#"summon cow 3 64 6 {Team:"nope"}"#);
    assert_eq!(g.ok("execute if entity @e[type=cow,team=]"), 1);
    assert!(g.commands.scoreboard.team("nope").is_none());
}

// ---------------- 队伍消息 ----------------

/// 能力 commands-scoreboard / 队伍消息 / 发
#[test]
fn team_message() {
    let mut g = CommandGame::new();
    run_all(&mut g, &["team add r", r#"team modify r displayName "红队""#, r#"team modify r prefix "[红]""#, "team join r"]);
    // 任何人能用：0 级权限
    let o = g.run_as(PermissionLevel::All, "tm hi");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 1)]);
    let sent = "chat.type.team.sent([红队], [红]Player, hi)";
    assert_eq!(g.host.chat.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), [sent]);
    assert_eq!(g.ok("teammsg hi"), 1, "全名一样");
    assert_eq!(g.host.chat[1].0, sent);

    g.ok("team leave @s");
    for line in ["tm hi", "teammsg hi"] {
        assert_eq!(g.fail(line), "commands.teammsg.failed.noteam", "{line}");
    }
    assert_eq!(g.host.chat.len(), 2, "报错的不发");
}

/// 能力 commands-scoreboard / 队伍消息 / 发（生物发的：同队的玩家收到 `chat.type.team.text`，不同队的收不到）
#[test]
fn team_message_from_mob() {
    let mut g = CommandGame::new();
    pig(&mut g, 3.5, 0.5);
    run_all(&mut g, &["team add r", "team add b", "team join r @e[type=pig]", "team join b"]);
    let line = "execute as @e[type=pig] run tm oink";
    assert_eq!(done(&mut g, line).0, 0, "没有收得到的玩家，返回 0");
    assert!(g.host.chat.is_empty(), "{:?}", g.host.chat);
    g.ok("team join r");
    assert_eq!(done(&mut g, line).0, 1);
    assert_eq!(g.host.chat[0].0, "chat.type.team.text([r], entity.minecraft.pig, oink)");
}

// ---------------- 触发器 ----------------

/// 以 0 级权限执行 `trigger …`：返回值或错误的语言键。
fn trigger(g: &mut CommandGame, args: &str) -> Result<i32, String> {
    let o = g.run_as(PermissionLevel::All, &format!("trigger {args}"));
    match o.error {
        Some(e) => Err(e.key().unwrap_or("").to_string()),
        None => {
            assert_eq!(o.results.len(), 1, "trigger {args}：{:?}", o.results);
            assert!(o.results[0].0, "trigger {args} 没有成功");
            Ok(o.results[0].1)
        }
    }
}

/// 能力 commands-scoreboard / 触发器 / 用一次
#[test]
fn trigger_once() {
    let unprimed = || Err("commands.trigger.failed.unprimed".to_string());
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add g trigger");
    assert_eq!(trigger(&mut g, "g"), unprimed(), "还没有开");
    g.ok("scoreboard players enable @s g");
    assert_eq!(trigger(&mut g, "g"), Ok(1));
    assert_eq!(trigger(&mut g, "g"), unprimed(), "用一次就锁上");
    assert_eq!(g.score(PLAYER_NAME, "g"), Some(1), "报错的不加分");
    g.ok("scoreboard players enable @s g");
    assert_eq!(trigger(&mut g, "g set 7"), Ok(7));
    assert_eq!(g.score(PLAYER_NAME, "g"), Some(7));
    assert_eq!(trigger(&mut g, "g set 8"), unprimed(), "set 也锁上");

    g.ok("scoreboard players enable @s g");
    assert_eq!(trigger(&mut g, "g add -3"), Ok(4));
    assert_eq!(trigger(&mut g, "g add 1"), unprimed(), "add 也锁上");
    assert_eq!(g.score(PLAYER_NAME, "g"), Some(4));
}

/// 能力 commands-scoreboard / 触发器 / 用一次（反馈；开着的锁随存档；开过了再开报错）
#[test]
fn trigger_feedback_and_save() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add g trigger");
    for (line, want) in [("trigger g", "simple.success([g])"), ("trigger g add 2", "add.success([g], 2)"), ("trigger g set 9", "set.success([g], 9)")] {
        g.ok("scoreboard players enable @s g");
        assert_eq!(g.fail("scoreboard players enable @s g"), "commands.scoreboard.players.enable.failed");
        assert_eq!(done(&mut g, line).1, [format!("commands.trigger.{want}")]);
    }
    g.ok("scoreboard players enable @s g");
    g.save_and_load();
    assert_eq!(trigger(&mut g, "g"), Ok(10), "读档以后还开着");
    g.save_and_load();
    assert_eq!(trigger(&mut g, "g"), Err("commands.trigger.failed.unprimed".into()), "读档以后还锁着");
}

/// 能力 commands-scoreboard / 触发器 / 准则不对
#[test]
fn trigger_wrong_criteria() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add t dummy");
    g.ok("scoreboard players set @s t 3");
    for args in ["t", "t add 1", "t set 1"] {
        assert_eq!(trigger(&mut g, args), Err("commands.trigger.failed.invalid".into()), "trigger {args}");
    }
    assert_eq!(g.score(PLAYER_NAME, "t"), Some(3));
    assert_eq!(g.fail("scoreboard players enable @s t"), "commands.scoreboard.players.enable.invalid");
    assert_eq!(trigger(&mut g, "nope"), Err("arguments.objective.notFound".into()));
    // 只有玩家能用
    g.ok("scoreboard objectives add g trigger");
    pig(&mut g, 3.5, 0.5);
    g.ok("scoreboard players enable @e[type=pig] g");
    let o = g.run("execute as @e[type=pig] run trigger g");
    assert!(o.results.iter().all(|r| !r.0), "猪用了触发器：{:?}", o.results);
    let p = g.host.game.mobs.list[0].id;
    let name = g.mob_name(p);
    assert_eq!(g.score(&name, "g"), Some(0));
    assert_ne!(p, PLAYER);
}
