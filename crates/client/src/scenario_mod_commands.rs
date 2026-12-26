//! 场景测试：聊天栏里的模组指令（openspec 变更 mod-config-commands，规格 `mod-commands`「聊天栏里的模组指令」）。
//!
//! 整个应用（`App`）在测试里建不出来，所以从聊天栏发出一行时第一个经过的 `commands::say` 开始测：它返回的
//! `Reply::Lines` 原样加进聊天栏，断言的就是这几行的文字和颜色。补全走真实的 `Chat`（打开、逐键输入、按 Tab），
//! 候选由 `commands::hints` 给，和应用里一样。
//!
//! 约定：
//! - 测试模组在本文件里用 `ModDef` 现写，`sim::hooks::build` 建事件总线，装进 `Controller` 的 `lv`；
//! - 翻译用假的 [`tr`]：返回 `<键>` 或 `<键:参数,参数>`，断言"是这个键的文字"时比的就是它，不依赖本机的语言文件；
//! - 执行函数调没调记在 `thread_local!` 里：执行函数在测试自己的线程里同步调用，并行跑时互不干扰；
//! - 断言"没有调"的测试先证明这个执行函数接上了，不让它白过。
//!
//! 前 6 条需求在 `crates/sim/tests/scenario/mod_commands.rs`，「Carry On 的指令」在 `scenario_carryon_command.rs`。

use crate::camera::Controller;
use crate::commands::{Reply, hints, say};
use crate::gui::chat::{Chat, RED, WHITE};
use crate::testkit::Flat;
use glam::DVec3;
use sim::hooks::command::{ArgumentType, Text, argument, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::player::GameMode;
use std::cell::RefCell;
use std::sync::Arc;
use winit::keyboard::KeyCode;

// ---------------- 记录 ----------------

thread_local! {
    /// 调过的执行函数，按先后。
    static CALLS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn called(name: &'static str) {
    CALLS.with(|c| c.borrow_mut().push(name));
}

fn take_calls() -> Vec<&'static str> {
    CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

// ---------------- 测试模组 ----------------

/// `/rmctest ping`（反馈成功文字 `pong`）、`/rmctest add <a> <b>`（两个整数）。
fn init_base(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(
            literal("rmctest")
                .then(literal("ping").executes(|c| {
                    called("ping");
                    c.send_success(Text::literal("pong"));
                    Ok(1)
                }))
                .then(literal("add").then(argument("a", ArgumentType::INTEGER).then(argument("b", ArgumentType::INTEGER).executes(|c| {
                    called("add");
                    Ok(c.get_integer("a") + c.get_integer("b"))
                })))),
        );
    });
}

static BASE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_base };

/// 和原版 `/time` 重名的指令。
fn init_time(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("time").executes(|_| {
            called("time");
            Ok(1)
        }));
    });
}

static TIME: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_time };

// ---------------- 辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 清空记录，建一个装着这些模组的玩家控制器（生存模式，活着）。
fn controller(mods: &[&ModDef]) -> Controller {
    take_calls();
    let hooks = build(mods, &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = true;
    c.game.lv.set_hooks(Arc::new(hooks));
    // 补全要先收到命令树
    c.news();
    c
}

/// 发一行，返回聊天栏多出来的几行。
fn lines(c: &mut Controller, line: &str) -> Vec<(String, u32)> {
    match say(line, c, &mut Flat::default(), &tr) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{line}` 应当直接给出聊天栏的行，实际交回给了 App"),
    }
}

/// 输入框里现在的字。
fn typed(chat: &Chat) -> String {
    chat.open.as_ref().expect("输入框应开着").edit.text()
}

/// 在输入框里按一个键。
fn press(chat: &mut Chat, c: &Controller, code: KeyCode, text: Option<&str>) {
    chat.key(code, text, false, false, &mut || None, &|before| hints(before, c));
}

// ---------------- 聊天栏执行指令 ----------------

// mod-commands / 聊天栏里的模组指令 /执行和反馈
#[test]
fn runs_and_shows_feedback() {
    let mut c = controller(&[&BASE]);
    let out = lines(&mut c, "/rmctest ping");
    assert_eq!(out, vec![("pong".to_string(), WHITE)], "聊天栏应只多一行白色的 pong");
    assert_eq!(take_calls(), vec!["ping"], "执行函数应调 1 次");
}

// mod-commands / 聊天栏里的模组指令 /出错时的两行
#[test]
fn parse_error_shows_two_red_lines() {
    let mut c = controller(&[&BASE]);
    let out = lines(&mut c, "/rmctest add x 3");
    let want = vec![(tr("parsing.int.expected", &[]), RED), (format!("...ctest add x 3{}", tr("command.context.here", &[])), RED)];
    assert_eq!(out, want);
    assert!(take_calls().is_empty(), "解析不成功时不应调执行函数");
}

// mod-commands / 聊天栏里的模组指令 / 和原版重名
#[test]
fn mod_command_wins_over_vanilla() {
    // 对照：没有模组时 `/time set 1000` 改世界时间
    let mut plain = controller(&[]);
    say("/time set 1000", &mut plain, &mut Flat::default(), &tr);
    assert_eq!(plain.game.time.now(), 1000.0, "前提：原版的 /time 能改时间");

    let mut c = controller(&[&TIME]);
    let before = c.game.time.now();
    say("/time", &mut c, &mut Flat::default(), &tr);
    assert_eq!(take_calls(), vec!["time"], "应调模组的执行函数");
    let out = lines(&mut c, "/time set 1000");
    assert!(!out.is_empty() && out.iter().all(|l| l.1 == RED), "模组的 /time 没有 set，不应落到原版的：{out:?}");
    assert_eq!(c.game.time.now(), before, "世界时间不变");
}

// mod-commands / 聊天栏里的模组指令 / 都不认识的指令
#[test]
fn unknown_command_same_as_without_mods() {
    let mut plain = controller(&[]);
    assert!(plain.game.lv.hooks.commands().is_none(), "前提：对照的一份没有模组指令");
    let before = lines(&mut plain, "/nosuchcommand");

    let mut c = controller(&[&BASE]);
    assert!(c.game.lv.hooks.commands().is_some(), "前提：这一份有模组指令");
    let out = lines(&mut c, "/nosuchcommand");
    let want = tr("command.unknown.command", &[]);
    assert!(out.iter().any(|(s, _)| *s == want), "应显示 {want}，实际是 {out:?}");
    assert_eq!(out, before, "应和没有模组指令时一样");
}

// mod-commands / 聊天栏里的模组指令 /help 里有
#[test]
fn help_lists_mod_commands_last() {
    let mut c = controller(&[&BASE]);
    let text = lines(&mut c, "/help").into_iter().map(|(s, _)| s).collect::<Vec<_>>().join("\n");
    let time = text.find("/time").unwrap_or_else(|| panic!("/help 里应有 /time，实际是 {text}"));
    let ours = text.find("/rmctest").unwrap_or_else(|| panic!("/help 里应有 /rmctest，实际是 {text}"));
    assert!(time < ours, "/rmctest 应在 /time 后面，实际是 {text}");
}

// mod-commands / 聊天栏里的模组指令 /输入框补全
#[test]
fn tab_completes_mod_commands() {
    let c = controller(&[&BASE]);
    let mut chat = Chat::default();
    chat.start("/rmct", &|before| hints(before, &c));
    assert_eq!(typed(&chat), "/rmct");
    press(&mut chat, &c, KeyCode::Tab, None);
    assert_eq!(typed(&chat), "/rmctest");

    press(&mut chat, &c, KeyCode::Space, Some(" "));
    press(&mut chat, &c, KeyCode::KeyP, Some("p"));
    press(&mut chat, &c, KeyCode::KeyI, Some("i"));
    assert_eq!(typed(&chat), "/rmctest pi");
    press(&mut chat, &c, KeyCode::Tab, None);
    assert_eq!(typed(&chat), "/rmctest ping");
}

// mod-commands / 聊天栏里的模组指令 /死着时照常执行
#[test]
fn dead_player_still_runs() {
    let mut c = controller(&[&BASE]);
    c.game.player.vitals.health = 0.0;
    c.game.player.vitals.dead = Some("death.attack.generic".to_string());
    assert!(!c.game.player.alive(), "前提：玩家死着");
    say("/rmctest ping", &mut c, &mut Flat::default(), &tr);
    assert_eq!(take_calls(), vec!["ping"], "执行函数应调 1 次");
}
