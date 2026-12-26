//! 聊天栏里 `/` 开头的一行：交给权威一侧执行（`game::command`，openspec 变更 game-tick D3），这里只剩入口和补全。
//! 次序：模组的、原版的。只用玩家控制器和世界，不碰窗口，测试直接调。

use crate::camera::Controller;
use crate::interact::EditWorld;
pub use ::game::command::fill;

/// 一行指令发出去的结果。
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// 办完了，往聊天栏加这几行（文字、颜色）。
    Lines(Vec<(String, u32)>),
    /// 不再出现：指令都在 `game` 里办（game-tick D3）。
    #[allow(dead_code)]
    Builtin,
}

/// 发出一行指令。`line` 是带 `/` 的原文，`tr` 给语言键和参数、返回翻译好的字。见 `Game::command`。
pub fn say(line: &str, c: &mut Controller, w: &mut impl EditWorld, tr: &dyn Fn(&str, &[String]) -> String) -> Reply {
    Reply::Lines(c.game.command(line, w, tr))
}

/// 输入框的补全候选：`before` = 已经打完的前几个词（不带 `/`）。
pub fn hints(before: &str, c: &Controller) -> Vec<String> {
    let first = before.split_whitespace().next();
    let input = if first.is_some() { format!("{before} ") } else { String::new() };
    let mods = c.game.lv.hooks.commands();
    let mut v = c.game.suggest_mod(&input);
    // 和模组指令重名的归模组
    if !first.is_some_and(|n| mods.is_some_and(|d| d.roots().contains(&n))) {
        for s in c.game.cmd.engine.suggest(&input, c.game.command_level()) {
            if !v.contains(&s) {
                v.push(s);
            }
        }
    }
    v
}
