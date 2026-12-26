//! 聊天栏发出去的一行和输入框的补全：都走包（openspec 变更 net-commands，design.md D1、D5），执行在服务端
//! （`server::Server::requests`、`game::command`）。只用玩家控制器和世界，不碰窗口，测试直接调。

use crate::camera::Controller;
use crate::interact::EditWorld;
pub use ::game::command::fill;
use protocol::game::chat::{ServerboundChat, ServerboundChatCommand};

/// 一行指令发出去的结果。
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// 办完了，往聊天栏加这几行（文字、颜色）。
    Lines(Vec<(String, u32)>),
    /// 不再出现：指令都在 `game` 里办（game-tick D3）。
    #[allow(dead_code)]
    Builtin,
}

/// 发出一行，返回这时收到的几行。`line` 是输入框里的原文，`tr` 给语言键和参数、返回翻译好的字。
/// 单人时服务端当场就办，这里拿得到回话；连着别的服务器时回话以后才到，由每帧的 [`Controller::news`] 取。
pub fn say(line: &str, c: &mut Controller, w: &mut impl EditWorld, tr: &dyn Fn(&str, &[String]) -> String) -> Reply {
    c.send_line(line);
    c.pump(w);
    Reply::Lines(c.take_lines(tr))
}

/// 输入框的补全候选：`before` = 已经打完的前几个词（不带 `/`）。
pub fn hints(before: &str, c: &Controller) -> Vec<String> {
    c.replica.commands.hints(before, &c.replica.chat.names())
}

impl Controller {
    /// 照 `ChatScreen.handleChatInput`。原版的输入框打不进不允许的字符，这里发之前去掉，不然服务端会断开。
    pub(crate) fn send_line(&mut self, line: &str) {
        let line: String = line.chars().filter(|c| server::chat::is_allowed_chat_character(*c)).collect();
        let to = &self.local.connection;
        // 发不出去的已经断了，断开的原因从连接上收
        let _ = match line.strip_prefix('/') {
            Some(command) => to.send(ServerboundChatCommand { command: command.to_string() }),
            None if line.is_empty() => return,
            None => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                to.send(ServerboundChat { message: line, time_stamp: now.as_millis() as i64 })
            }
        };
    }

    /// 两刻之间收发一次：发出去的当场就办（`MinecraftServer.waitUntilNextTick`）。
    pub(crate) fn pump(&mut self, w: &mut impl EditWorld) {
        self.local.receive(&mut self.game, w);
        self.news();
    }

    /// 服务端两刻之间攒着的发过来。
    pub(crate) fn news(&mut self) {
        self.local.sync(&mut self.game, &mut self.replica);
    }

    /// 收到还没显示的几行。
    pub(crate) fn take_lines(&mut self, tr: &dyn Fn(&str, &[String]) -> String) -> Vec<(String, u32)> {
        self.replica.chat.lines.drain(..).map(|c| crate::component::line(&c, tr)).collect()
    }

    /// 每帧一次，输入框开着时：有要问的就问服务端。返回 true = 有新的回答，候选要重算。
    pub(crate) fn ask(&mut self, w: &mut impl EditWorld) -> bool {
        if let Some(p) = self.replica.commands.ask() {
            let _ = self.local.connection.send(p);
            self.pump(w);
        }
        self.replica.commands.take_answered()
    }
}
