//! 场景测试：mod-commands 在 sim 这一层的部分（openspec 变更 mod-config-commands，specs/mod-commands/spec.md）。
//!
//! 照 design.md D6、D7：用 `modtest::Game`，测试模组是本文件里的 `ModDef`，在 `init` 里用 `Registrar::register_commands`
//! 注册指令；测试从 `Hooks::commands()` 拿分发器，直接 `execute`、`suggest`。交出的命令只看 `Ctx::cmds`，不执行。
//!
//! 管前 6 条需求（注册指令、参数类型、解析错误、权限等级、执行函数能做的事、补全）。「聊天栏接入」和「Carry On 的指令」
//! 不在本文件。
//!
//! 出错的位置是第几个字，从 0 数，整行不带斜杠。
//!
//! cargo 的测试多线程并行跑：执行函数的记录放进 `thread_local!`，每个测试开头清空；执行函数在测试自己的线程里同步调用，
//! 所以每个测试看到的只是自己的。

use modtest::{Game, RulesDir, stack};
use sim::hooks::command::{
    ArgumentType, CommandContext, CommandDispatcher, CommandError, CommandOutcome, CommandSource, Feedback, PLAYER_NAME, PermissionLevel, Text, argument, literal,
};
use sim::hooks::{Cmd, Ctx, ModDef, Registrar};
use sim::item::Stack;
use std::cell::RefCell;

// ---------------- 记录 ----------------

/// 执行函数按调用顺序记下来的一条。
#[derive(Clone, Debug, PartialEq)]
enum Rec {
    Ping,
    Add(i32, i32),
    Bool(bool),
    Long(i64),
    Double(f64),
    Str(String),
    /// 多个玩家参数读到的名字。
    Players(Vec<String>),
    /// 带范围的整数。
    Limit(i32),
    Admin,
    /// 执行者主手的物品名。
    Held(Option<&'static str>),
}

thread_local! {
    static LOG: RefCell<Vec<Rec>> = const { RefCell::new(Vec::new()) };
}

fn log(r: Rec) {
    LOG.with(|l| l.borrow_mut().push(r));
}

fn take_log() -> Vec<Rec> {
    LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

// ---------------- 测试模组 ----------------

/// `/rmctest ping`、`/rmctest add <a> <b>`（返回两数之和）。`rmctest` 自己没有执行函数。
fn init_base(r: &mut Registrar) {
    r.register_commands(|d: &mut CommandDispatcher| {
        d.register(
            literal("rmctest")
                .then(literal("ping").executes(|_| {
                    log(Rec::Ping);
                    Ok(1)
                }))
                .then(literal("add").then(argument("a", ArgumentType::INTEGER).then(argument("b", ArgumentType::INTEGER).executes(|c| {
                    let (a, b) = (c.get_integer("a"), c.get_integer("b"));
                    log(Rec::Add(a, b));
                    Ok(a + b)
                })))),
        );
    });
}

static BASE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_base };

/// 分两次注册 `/rmctest one`、`/rmctest two`。
fn init_merge(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmctest").then(literal("one").executes(|_| Ok(1))));
        d.register(literal("rmctest").then(literal("two").executes(|_| Ok(2))));
    });
}

static MERGE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_merge };

/// `/rmctest one` 注册两次，先返回 1，后返回 2。
fn init_override(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmctest").then(literal("one").executes(|_| Ok(1))));
        d.register(literal("rmctest").then(literal("one").executes(|_| Ok(2))));
    });
}

static OVERRIDE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_override };

/// 每种参数一条子指令，参数都叫 `v`。
fn init_types(r: &mut Registrar) {
    fn string(c: &mut CommandContext) -> Result<i32, CommandError> {
        log(Rec::Str(c.get_string("v").to_string()));
        Ok(1)
    }
    r.register_commands(|d| {
        d.register(
            literal("rmctest")
                .then(literal("bool").then(argument("v", ArgumentType::Bool).executes(|c| {
                    log(Rec::Bool(c.get_bool("v")));
                    Ok(1)
                })))
                .then(literal("long").then(argument("v", ArgumentType::LONG).executes(|c| {
                    log(Rec::Long(c.get_long("v")));
                    Ok(1)
                })))
                .then(literal("double").then(argument("v", ArgumentType::DOUBLE).executes(|c| {
                    log(Rec::Double(c.get_double("v")));
                    Ok(1)
                })))
                .then(literal("word").then(argument("v", ArgumentType::Word).executes(string)))
                .then(literal("phrase").then(argument("v", ArgumentType::Phrase).executes(string)))
                .then(literal("greedy").then(argument("v", ArgumentType::Greedy).executes(string)))
                .then(literal("limit").then(argument("v", ArgumentType::Integer { min: 0, max: 10 }).executes(|c| {
                    log(Rec::Limit(c.get_integer("v")));
                    Ok(1)
                }))),
        );
    });
}

static TYPES: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_types };

/// `/rmctest who <targets>`：多个玩家，返回人数。取到玩家以后才记。
fn init_players(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmctest").then(literal("who").then(argument("targets", ArgumentType::Players).executes(|c| {
            let players = c.get_players("targets")?;
            log(Rec::Players(players.iter().map(|p| p.name.clone()).collect()));
            Ok(players.len() as i32)
        }))));
    });
}

static PLAYERS: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_players };

/// `/rmctest ping`、`/rmctest add <a>`、要求 2 级的 `/rmctest admin`。
fn init_admin(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(
            literal("rmctest")
                .then(literal("ping").executes(|_| {
                    log(Rec::Ping);
                    Ok(1)
                }))
                .then(literal("add").then(argument("a", ArgumentType::INTEGER).executes(|_| Ok(1))))
                .then(literal("admin").requires(|s| s.has_permission(PermissionLevel::Gamemasters)).executes(|_| {
                    log(Rec::Admin);
                    Ok(1)
                })),
        );
    });
}

static ADMIN: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_admin };

/// `/rmctest give`：记下主手的物品，交出"给玩家 1 个圆石"，发一条成功反馈。`/rmctest fail`：返回自己写的错误。
fn init_effects(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(
            literal("rmctest")
                .then(literal("give").executes(|c| {
                    log(Rec::Held(c.source.actor.held.map(|s| s.name())));
                    c.ctx.cmd(Cmd::Give(Stack::named("cobblestone", 1).expect("有圆石")));
                    c.send_success(Text::literal("given"));
                    Ok(1)
                }))
                .then(literal("fail").executes(|_| Err(CommandError::new(Text::literal("my own error"))))),
        );
    });
}

static EFFECTS: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_effects };

/// 补全用的三种参数：布尔、多个玩家、自己给候选的字符串（故意不按字母顺序给）。
fn init_suggest(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(
            literal("rmctest")
                .then(literal("flag").then(argument("v", ArgumentType::Bool).executes(|_| Ok(1))))
                .then(literal("who").then(argument("v", ArgumentType::Players).executes(|_| Ok(1))))
                .then(literal("color").then(argument("v", ArgumentType::Word).suggests(|_| vec!["red".to_string(), "blue".to_string()]).executes(|_| Ok(1)))),
        );
    });
}

static SUGGEST: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_suggest };

// ---------------- 辅助 ----------------

/// 清空记录，用一个测试模组建一局。
fn game(m: &ModDef) -> Game {
    take_log();
    let rules = RulesDir::new();
    Game::new(&[m], rules.path()).expect("建得起来")
}

fn dispatcher(g: &Game) -> &CommandDispatcher {
    g.hooks.commands().expect("注册过指令，应有分发器")
}

/// 以 `level` 级的玩家执行一行，返回结果和交出的命令。
fn run_as(g: &Game, level: PermissionLevel, line: &str) -> (CommandOutcome, Vec<Cmd>) {
    let actor = g.actor();
    let source = CommandSource { actor: &actor, name: PLAYER_NAME, level };
    let mut ctx = Ctx::new(&g.world, g.lv.world_info(), &g.lv.census, 1, 1);
    let out = dispatcher(g).execute(line, &source, &mut ctx, None);
    (out, ctx.finish().1)
}

/// 单人游戏里的玩家（4 级）执行一行。
fn run(g: &Game, line: &str) -> CommandOutcome {
    run_as(g, PermissionLevel::Owners, line).0
}

/// 执行一行，应当失败，返回错误。
fn run_err(g: &Game, line: &str) -> CommandError {
    match run(g, line).result {
        Ok(n) => panic!("`{line}` 应当失败，实际返回 {n}"),
        Err(e) => e,
    }
}

fn suggest_as(g: &Game, level: PermissionLevel, input: &str) -> Vec<String> {
    let actor = g.actor();
    dispatcher(g).suggest(input, &CommandSource { actor: &actor, name: PLAYER_NAME, level })
}

// ---------------- 注册指令 ----------------

// mod-commands / 注册指令 / 执行到对应的函数
#[test]
fn runs_matching_function() {
    let g = game(&BASE);
    let out = run(&g, "rmctest add 2 3");
    assert_eq!(take_log(), vec![Rec::Add(2, 3)], "只应调 1 次 add，读到 2 和 3");
    assert_eq!(out.result, Ok(5), "结果应是执行函数返回的数");
}

// mod-commands / 注册指令 / 分两次注册合并
#[test]
fn separate_registrations_merge() {
    let g = game(&MERGE);
    assert_eq!(run(&g, "rmctest one").result, Ok(1), "先注册的应还能执行");
    assert_eq!(run(&g, "rmctest two").result, Ok(2), "后注册的应能执行");
}

// mod-commands / 注册指令 / 后注册的执行函数盖掉先前的
#[test]
fn later_function_replaces_earlier() {
    let g = game(&OVERRIDE);
    assert_eq!(run(&g, "rmctest one").result, Ok(2));
}

// ---------------- 参数类型 ----------------

// mod-commands / 参数类型 / 各种参数读出来的值
#[test]
fn argument_values() {
    let g = game(&TYPES);
    let cases = [
        ("rmctest bool true", Rec::Bool(true)),
        ("rmctest long 5000000000", Rec::Long(5_000_000_000)),
        ("rmctest double -1.5", Rec::Double(-1.5)),
        ("rmctest word abc", Rec::Str("abc".into())),
        (r#"rmctest phrase "a \"b\" c""#, Rec::Str(r#"a "b" c"#.into())),
        ("rmctest greedy hello big world", Rec::Str("hello big world".into())),
    ];
    for (line, want) in cases {
        let out = run(&g, line);
        assert_eq!(out.result, Ok(1), "`{line}` 应执行成功");
        assert_eq!(take_log(), vec![want], "`{line}` 读到的值");
    }
}

// mod-commands / 参数类型 / 玩家选择器
#[test]
fn player_selectors() {
    let g = game(&PLAYERS);
    for who in ["@s", "@p", "@a", "@r", "Player"] {
        let out = run(&g, &format!("rmctest who {who}"));
        assert_eq!(out.result, Ok(1), "`{who}` 应选到 1 个玩家");
        assert_eq!(take_log(), vec![Rec::Players(vec!["Player".into()])], "`{who}` 应选到执行者");
    }
}

// mod-commands / 参数类型 / 没有这个玩家
#[test]
fn unknown_player() {
    let g = game(&PLAYERS);
    let e = run_err(&g, "rmctest who Nobody");
    assert_eq!(e.key(), Some("argument.entity.notfound.player"));
    assert_eq!(take_log(), vec![], "不应读到玩家");
}

// mod-commands / 参数类型 / 选到了非玩家
#[test]
fn selector_with_non_players() {
    let g = game(&PLAYERS);
    let e = run_err(&g, "rmctest who @e");
    assert_eq!(e.key(), Some("argument.player.entities"));
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// ---------------- 解析错误 ----------------

// mod-commands / 解析错误 / 不认识的子指令
#[test]
fn unknown_subcommand() {
    let g = game(&BASE);
    let e = run_err(&g, "rmctest nothing");
    assert_eq!(e.key(), Some("command.unknown.argument"));
    assert_eq!(e.cursor(), Some(8));
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// mod-commands / 解析错误 / 指令没写完
#[test]
fn incomplete_command() {
    let g = game(&BASE);
    let e = run_err(&g, "rmctest");
    assert_eq!(e.key(), Some("command.unknown.command"));
    assert_eq!(e.cursor(), Some(7));
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// mod-commands / 解析错误 / 不是整数
#[test]
fn not_an_integer() {
    let g = game(&BASE);
    let e = run_err(&g, "rmctest add x 3");
    assert_eq!(e.key(), Some("parsing.int.expected"));
    assert_eq!(e.cursor(), Some(12));
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// mod-commands / 解析错误 / 超出范围
#[test]
fn integer_out_of_range() {
    let g = game(&TYPES);
    let e = run_err(&g, "rmctest limit 11");
    assert_eq!(e.key(), Some("argument.integer.big"));
    assert_eq!(e.args(), ["10", "11"], "参数依次是最大值和写的数");
    assert_eq!(e.cursor(), Some("rmctest limit ".len()), "位置应在这个参数开头");
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// mod-commands / 解析错误 / 参数后面多了字
#[test]
fn trailing_characters_after_argument() {
    let g = game(&BASE);
    let e = run_err(&g, "rmctest add 2 3x");
    assert_eq!(e.key(), Some("command.expected.separator"));
    assert_eq!(e.cursor(), Some(15));
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// ---------------- 权限等级 ----------------

// mod-commands / 权限等级 / 等级不够
#[test]
fn insufficient_level() {
    let g = game(&ADMIN);
    let (out, _) = run_as(&g, PermissionLevel::Moderators, "rmctest admin");
    let e = out.result.expect_err("1 级不应能执行");
    assert_eq!(e.key(), Some("command.unknown.argument"));
    assert_eq!(take_log(), vec![], "执行函数不应调");
}

// mod-commands / 权限等级 / 等级够
#[test]
fn sufficient_level() {
    let g = game(&ADMIN);
    let (out, _) = run_as(&g, PermissionLevel::Gamemasters, "rmctest admin");
    assert_eq!(out.result, Ok(1));
    assert_eq!(take_log(), vec![Rec::Admin], "执行函数应调 1 次");
}

// ---------------- 执行函数能做的事 ----------------

// mod-commands / 执行函数能做的事 / 交命令和发反馈
#[test]
fn function_issues_commands_and_feedback() {
    let mut g = game(&EFFECTS);
    g.held = Some(stack("apple", 1));
    let (out, cmds) = run_as(&g, PermissionLevel::Owners, "rmctest give");
    assert_eq!(out.result, Ok(1));
    assert_eq!(take_log(), vec![Rec::Held(Some("apple"))], "应读到主手的苹果");
    assert_eq!(cmds, vec![Cmd::Give(stack("cobblestone", 1))], "交出的命令应是给 1 个圆石");
    assert_eq!(out.feedback, vec![Feedback::Success(Text::Literal("given".into()))], "应有 1 条成功的反馈");
}

// mod-commands / 执行函数能做的事 / 返回错误
#[test]
fn function_returns_error() {
    let g = game(&EFFECTS);
    let out = run(&g, "rmctest fail");
    let text = Text::Literal("my own error".into());
    let e = out.result.expect_err("执行函数返回了错误，结果应是失败");
    assert_eq!(e.message, text);
    assert_eq!(out.feedback, vec![Feedback::Failure(text)], "反馈里应有这条错误");
}

// ---------------- 补全 ----------------

// mod-commands / 补全 / 子指令的候选
#[test]
fn suggests_subcommands() {
    let g = game(&ADMIN);
    assert_eq!(suggest_as(&g, PermissionLevel::Moderators, "rmctest "), ["add", "ping"], "1 级看不到 admin");
    // 对照：admin 确实注册了，少了它是因为等级
    assert_eq!(suggest_as(&g, PermissionLevel::Gamemasters, "rmctest "), ["add", "admin", "ping"], "2 级看得到 admin");
    // 需求正文「按已经输入的部分」
    assert_eq!(suggest_as(&g, PermissionLevel::Moderators, "rmctest p"), ["ping"], "打了一部分时按开头筛");
}

// mod-commands / 补全 / 参数的候选
#[test]
fn suggests_arguments() {
    let g = game(&SUGGEST);
    let s = |input: &str| suggest_as(&g, PermissionLevel::Owners, input);
    assert_eq!(s("rmctest flag "), ["false", "true"], "布尔参数");
    assert_eq!(s("rmctest who "), ["@a", "@e", "@n", "@p", "@r", "@s", "Player"], "玩家参数");
    assert_eq!(s("rmctest color "), ["blue", "red"], "自己给了候选的字符串参数");
}
