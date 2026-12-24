//! 聊天栏里 `/` 开头的一行归谁执行，模组指令的执行、补全（openspec 变更 mod-config-commands，design.md D8）。
//! 只用玩家控制器和世界，不碰窗口，测试直接调。写死的指令在 `essentials.rs`。

use crate::camera::Controller;
use crate::essentials;
use crate::gui::chat::{RED, WHITE, YELLOW};
use crate::interact::{EditWorld, Sight};
use sim::hooks::command::{CommandSource, Feedback, PLAYER_NAME, PermissionLevel};
use sim::hooks::{Ctx, Hooks};

/// 单人游戏里玩家的权限：最高一级（写死的 `/god`、`/heal` 也不问权限）。
const LEVEL: PermissionLevel = PermissionLevel::Owners;

/// 一行指令发出去的结果。
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// 办完了，往聊天栏加这几行（文字、颜色）。
    Lines(Vec<(String, u32)>),
    /// 写死的指令，由 `App::say_line` 接着办。
    Builtin,
}

/// 发出一行指令。`line` 是带 `/` 的原文，`tr` 给语言键和参数、返回翻译好的字。
/// 写死的指令优先；玩家死着时除了 `/help` 都不执行。
pub fn say(line: &str, c: &mut Controller, w: &mut impl EditWorld, tr: &dyn Fn(&str, &[String]) -> String) -> Reply {
    let cmd = line.strip_prefix('/').unwrap_or(line).trim_start();
    let Some(name) = cmd.split_whitespace().next() else { return Reply::Lines(Vec::new()) };
    if name == "help" {
        return Reply::Lines(vec![(help(&c.lv.hooks), YELLOW)]);
    }
    if !c.player.alive() {
        return Reply::Lines(Vec::new());
    }
    if name == "heal" {
        essentials::heal(&mut c.player);
        return Reply::Lines(Vec::new());
    }
    if essentials::COMMANDS.contains(&name) {
        return Reply::Builtin;
    }
    if !c.lv.hooks.commands().is_some_and(|d| d.roots().contains(&name)) {
        return Reply::Lines(vec![(tr("command.unknown.command", &[]), RED), (format!("{line}<--[HERE]"), RED)]);
    }
    let lines = run(cmd, c, w);
    let lines = lines.iter().map(|f| match f {
        Feedback::Success(t) => (t.render(tr), WHITE),
        Feedback::Failure(t) => (t.render(tr), RED),
    });
    Reply::Lines(lines.collect())
}

/// 执行一行模组指令（不带 `/`），交出的命令当场执行。返回反馈。
fn run(cmd: &str, c: &mut Controller, w: &mut impl EditWorld) -> Vec<Feedback> {
    let hooks = c.lv.hooks.clone();
    let Some(d) = hooks.commands() else { return Vec::new() };
    let (out, cmds) = {
        let actor = crate::hooks::actor(&c.player, &c.inv);
        let source = CommandSource { actor: &actor, name: PLAYER_NAME, level: LEVEL };
        c.lv.with_ctx(&Sight(&*w), &actor, |ctx: &mut Ctx| d.execute(cmd, &source, ctx, c.inv.carry.as_deref()))
    };
    crate::hooks::apply(cmds, &mut c.player, &mut c.inv, w, &mut c.lv, &mut c.interact.note);
    out.feedback
}

/// 输入框的补全候选：`before` = 已经打完的前几个词（不带 `/`）。
pub fn hints(before: &str, c: &Controller) -> Vec<String> {
    let mut v = essentials::hints(before, &c.ess);
    let first = before.split_whitespace().next();
    if first.is_some_and(|n| essentials::COMMANDS.contains(&n)) {
        return v;
    }
    let Some(d) = c.lv.hooks.commands() else { return v };
    let actor = crate::hooks::actor(&c.player, &c.inv);
    let source = CommandSource { actor: &actor, name: PLAYER_NAME, level: LEVEL };
    let input = if first.is_some() { format!("{before} ") } else { String::new() };
    for s in d.suggest(&input, &source) {
        if !v.contains(&s) {
            v.push(s);
        }
    }
    v
}

/// `/help` 那一行：写死的，再是模组的。
fn help(hooks: &Hooks) -> String {
    let mods = hooks.commands().map(|d| d.roots()).unwrap_or_default();
    let mods = mods.into_iter().filter(|r| !essentials::COMMANDS.contains(r));
    essentials::COMMANDS.iter().copied().chain(mods).map(|c| format!("/{c}")).collect::<Vec<_>>().join("  ")
}

/// 启动时：模组指令和写死的重名就写一条警告（执行的是写死的）。
pub fn warn_shadowed(hooks: &Hooks) {
    for r in hooks.commands().map(|d| d.roots()).unwrap_or_default() {
        if essentials::COMMANDS.contains(&r) {
            world::log::warn(format!("模组指令 /{r} 和游戏自带的重名，用自带的"));
        }
    }
}

/// 把 `%s` 依次换成参数，`%%` 换成 `%`。
pub fn fill(mut s: String, args: &[impl AsRef<str>]) -> String {
    for a in args {
        s = s.replacen("%s", &a.as_ref().replace('%', "\u{1}"), 1);
    }
    s.replace("%%", "%").replace('\u{1}', "%")
}
