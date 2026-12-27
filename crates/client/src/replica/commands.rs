//! 收到的命令树和补全（openspec 变更 net-commands，design.md D5）。照 `ClientSuggestionProvider`、`CommandSuggestions`。

use protocol::Received;
use protocol::game::commands::{ClientboundCommandSuggestions, ClientboundCommands, ServerboundCommandSuggestion};
use sim::commands::share::ClientTree;
use std::cell::RefCell;

/// 正在补全哪个词，要问服务端的那部分到哪一步了。
struct Asking {
    /// 这个词前面的几个词。
    before: String,
    state: State,
}

enum State {
    Wanted,
    /// 发出去的编号。
    Sent(i32),
    Done(Vec<String>),
}

#[derive(Default)]
pub struct Commands {
    /// None = 还没收到。
    tree: Option<ClientTree>,
    /// 输入框算候选时只借得到不可变的，所以放在里面。
    asking: RefCell<Option<Asking>>,
    next_id: i32,
    /// 回答到了，候选要重算。
    answered: bool,
}

impl Commands {
    /// 是这一类的包就收下。
    pub fn packet(&mut self, p: &Received) -> bool {
        if let Some(p) = p.get::<ClientboundCommands>() {
            self.tree = Some(ClientTree::new(server::chat::command_tree(p)));
            // 能用的变了，问过的不算数
            self.answered |= self.asking.take().is_some();
        } else if let Some(p) = p.get::<ClientboundCommandSuggestions>() {
            // 编号对不上的是早先问的（`completeCustomSuggestions`）
            if let Some(a) = self.asking.get_mut().as_mut().filter(|a| matches!(a.state, State::Sent(id) if id == p.id)) {
                a.state = State::Done(p.suggestions.iter().map(|s| s.text.clone()).collect());
                self.answered = true;
            }
        } else {
            return false;
        }
        true
    }

    /// 打完了 `before` 这几个词（不带 `/`），下一个词的全部候选。要问服务端的先记下，回答到了再叫一次就有了。
    pub fn hints(&self, before: &str, names: &[String]) -> Vec<String> {
        let Some(tree) = &self.tree else { return Vec::new() };
        let found = tree.suggest(before, names);
        let mut list = found.list;
        let mut asking = self.asking.borrow_mut();
        match asking.as_ref().filter(|a| found.ask && a.before == before) {
            Some(Asking { state: State::Done(more), .. }) => {
                list.extend(more.iter().cloned());
                list.sort();
                list.dedup();
            }
            Some(_) => {}
            None => *asking = found.ask.then(|| Asking { before: before.to_string(), state: State::Wanted }),
        }
        list
    }

    /// 要发给服务端的问题，一个词只问一次。
    pub fn ask(&mut self) -> Option<ServerboundCommandSuggestion> {
        let a = self.asking.get_mut().as_mut().filter(|a| matches!(a.state, State::Wanted))?;
        self.next_id = self.next_id.wrapping_add(1);
        a.state = State::Sent(self.next_id);
        let command = if a.before.is_empty() { "/".to_string() } else { format!("/{} ", a.before) };
        Some(ServerboundCommandSuggestion { id: self.next_id, command })
    }

    /// 上次叫过以后有没有新的回答。
    pub fn take_answered(&mut self) -> bool {
        std::mem::take(&mut self.answered)
    }
}
