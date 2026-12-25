//! 聊天栏里 `/` 开头的一行归谁执行，模组指令的执行、补全（openspec 变更 mod-config-commands，design.md D8）。
//! 次序：写死的、模组的、原版的（openspec 变更 vanilla-commands，引擎在 `sim::commands`）。
//! 只用玩家控制器和世界，不碰窗口，测试直接调。写死的指令在 `essentials.rs`。

use crate::camera::Controller;
use crate::essentials;
use crate::gui::chat::{RED, WHITE, YELLOW};
use crate::interact::{EditWorld, Sight};
use sim::hooks::command::{CommandSource, Feedback, PLAYER_NAME};
use sim::hooks::{Ctx, Hooks};

/// 一行指令发出去的结果。
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// 办完了，往聊天栏加这几行（文字、颜色）。
    Lines(Vec<(String, u32)>),
    /// 写死的指令，由 `App::say_line` 接着办。
    Builtin,
}

/// 发出一行指令。`line` 是带 `/` 的原文，`tr` 给语言键和参数、返回翻译好的字。
/// 写死的指令优先，不问权限；别的看世界允不允许作弊（`Game::command_level`）。玩家死着时除了 `/help` 都不执行。
pub fn say(line: &str, c: &mut Controller, w: &mut impl EditWorld, tr: &dyn Fn(&str, &[String]) -> String) -> Reply {
    let cmd = line.strip_prefix('/').unwrap_or(line).trim_start();
    let Some(name) = cmd.split_whitespace().next() else { return Reply::Lines(Vec::new()) };
    if name == "help" {
        return Reply::Lines(vec![(help(&c.game.lv.hooks), YELLOW)]);
    }
    if !c.game.player.alive() {
        return Reply::Lines(Vec::new());
    }
    if name == "heal" {
        essentials::heal(&mut c.game.player);
        return Reply::Lines(Vec::new());
    }
    if essentials::COMMANDS.contains(&name) {
        return Reply::Builtin;
    }
    let level = c.game.command_level();
    let feedback = if c.game.lv.hooks.commands().is_some_and(|d| d.roots().contains(&name)) {
        run(cmd, c, w)
    } else if c.game.cmd.engine.has_command(name, level) {
        crate::vanilla_commands::execute(cmd, level, c, w).feedback
    } else {
        return Reply::Lines(vec![(tr("command.unknown.command", &[]), RED), (format!("{cmd}{}", tr("command.context.here", &[])), RED)]);
    };
    // 命令自己说的话（say、tellraw）在反馈前面
    let mut lines = std::mem::take(&mut c.game.cmd.chat);
    lines.extend(feedback.iter().map(|f| match f {
        Feedback::Success(t) => (t.render(tr), WHITE),
        Feedback::Failure(t) => (t.render(tr), RED),
    }));
    Reply::Lines(lines)
}

/// 执行一行模组指令（不带 `/`），交出的命令当场执行。返回反馈。
fn run(cmd: &str, c: &mut Controller, w: &mut impl EditWorld) -> Vec<Feedback> {
    let hooks = c.game.lv.hooks.clone();
    let Some(d) = hooks.commands() else { return Vec::new() };
    let (out, cmds) = {
        let actor = crate::hooks::actor(&c.game.player, &c.game.inv);
        let source = CommandSource { actor: &actor, name: PLAYER_NAME, level: c.game.command_level() };
        c.game.lv.with_ctx(&Sight(&*w), &actor, |ctx: &mut Ctx| d.execute(cmd, &source, ctx, c.game.inv.carry.as_deref()))
    };
    crate::hooks::apply(cmds, &mut c.game.player, &mut c.game.inv, w, &mut c.game.lv, &mut c.game.hands_on.note);
    out.feedback
}

/// 输入框的补全候选：`before` = 已经打完的前几个词（不带 `/`）。
pub fn hints(before: &str, c: &Controller) -> Vec<String> {
    let mut v = essentials::hints(before, &c.game.ess);
    let first = before.split_whitespace().next();
    if first.is_some_and(|n| essentials::COMMANDS.contains(&n)) {
        return v;
    }
    let input = if first.is_some() { format!("{before} ") } else { String::new() };
    let mods = c.game.lv.hooks.commands();
    let mut more = Vec::new();
    if let Some(d) = mods {
        let actor = crate::hooks::actor(&c.game.player, &c.game.inv);
        let source = CommandSource { actor: &actor, name: PLAYER_NAME, level: c.game.command_level() };
        more = d.suggest(&input, &source);
    }
    // 和模组指令重名的归模组
    if !first.is_some_and(|n| mods.is_some_and(|d| d.roots().contains(&n))) {
        more.extend(c.game.cmd.engine.suggest(&input, c.game.command_level()));
    }
    for s in more {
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

/// 填参数：`%s` 依次换，`%1$s` 换第几个，`%%` 是 `%`；没有那个参数时原样留着（`TranslatableContents.decomposeTemplate`）。
pub fn fill(s: String, args: &[impl AsRef<str>]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut next = 0;
    let mut rest = s.as_str();
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let nth = rest[..digits].parse::<usize>().ok().filter(|_| rest[digits..].starts_with("$s"));
        let (arg, len) = if rest.starts_with('%') {
            (Some("%"), 1)
        } else if rest.starts_with('s') {
            next += 1;
            (args.get(next - 1).map(AsRef::as_ref), 1)
        } else if let Some(n) = nth {
            (n.checked_sub(1).and_then(|n| args.get(n)).map(AsRef::as_ref), digits + 2)
        } else {
            (None, 0)
        };
        out.push_str(arg.unwrap_or("%"));
        rest = &rest[if arg.is_some() { len } else { 0 }..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    #[test]
    fn fills_in_order_and_by_number() {
        let f = |s: &str, a: &[&str]| super::fill(s.into(), a);
        assert_eq!(f("把 %s 给了 %s", &["石头", "100%s"]), "把 石头 给了 100%s");
        assert_eq!(f("%2$s 返回 %1$s", &["7", "t:f"]), "t:f 返回 7");
        assert_eq!(f("50%% %s %d 5%", &[]), "50% %s %d 5%");
    }
}
