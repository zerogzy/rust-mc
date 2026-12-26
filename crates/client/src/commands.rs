//! 聊天栏里 `/` 开头的一行：交给权威一侧执行（`game::command`，openspec 变更 game-tick D3），这里只剩入口和补全。
//! 次序：写死的、模组的、原版的。只用玩家控制器和世界，不碰窗口，测试直接调。

use crate::camera::Controller;
use crate::essentials;
use crate::interact::EditWorld;
pub use ::game::command::fill;
use sim::hooks::Hooks;
use sim::hooks::command::{CommandSource, PLAYER_NAME};

/// 一行指令发出去的结果。
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// 办完了，往聊天栏加这几行（文字、颜色）。
    Lines(Vec<(String, u32)>),
    /// 不再出现：写死的指令也在 `game` 里办完了（game-tick D3）。
    #[allow(dead_code)]
    Builtin,
}

/// 发出一行指令。`line` 是带 `/` 的原文，`tr` 给语言键和参数、返回翻译好的字。见 `Game::command`。
pub fn say(line: &str, c: &mut Controller, w: &mut impl EditWorld, tr: &dyn Fn(&str, &[String]) -> String) -> Reply {
    Reply::Lines(c.game.command(line, w, tr))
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

/// 启动时：模组指令和写死的重名就写一条警告（执行的是写死的）。
pub fn warn_shadowed(hooks: &Hooks) {
    for r in hooks.commands().map(|d| d.roots()).unwrap_or_default() {
        if essentials::COMMANDS.contains(&r) {
            world::log::warn(format!("模组指令 /{r} 和游戏自带的重名，用自带的"));
        }
    }
}

