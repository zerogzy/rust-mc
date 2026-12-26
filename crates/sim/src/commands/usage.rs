//! `/help` 要的用法（openspec 变更 commands-chat，design.md D2）；算法在 `hooks::command::usage`。
//! 改动：引擎还没有的部分（`Node::missing`）不列。

use super::function::TagBook;
use super::tree::{Missing, Node, To, Tree};
use crate::hooks::command::PermissionLevel;
use crate::hooks::command::reader::Reader;
use crate::hooks::command::usage::{Usage, below};

impl Usage for Node {
    fn name(&self) -> &str {
        self.name
    }
    fn is_literal(&self) -> bool {
        self.ty.is_none()
    }
    fn children(&self) -> &[Self] {
        &self.children
    }
    fn runs(&self) -> bool {
        self.exec.is_some()
    }
    fn redirect(&self) -> Option<String> {
        self.to.map(|to| match to {
            To::Root => "...".to_string(),
            To::Command(c) => format!("-> {c}"),
        })
    }
}

fn shown(n: &Node, level: PermissionLevel) -> bool {
    level >= n.level && n.missing.is_none()
}

impl Tree {
    /// 每条有权限的命令一行，按注册的次序。
    pub fn usage(&self, level: PermissionLevel) -> Vec<String> {
        below(&self.root, &|n| shown(n, level))
    }

    /// 从 `line` 能走到的最后一个节点往下的用法；第一个词就不认识是 None。
    pub fn usage_of(&self, line: &str, level: PermissionLevel, tags: &TagBook) -> Option<Vec<String>> {
        let text: Vec<char> = line.chars().collect();
        let (_, last) = last(&self.root, &text, 0, level, tags)?;
        Some(below(last, &|n| shown(n, level)))
    }
}

/// `parse(…).getContext().getNodes()` 的最后一个：遇到重定向就停（后面的在另一个 context 里）。返回读到哪和那个节点。
fn last<'t>(at: &'t Node, text: &[char], from: usize, level: PermissionLevel, tags: &TagBook) -> Option<(usize, &'t Node)> {
    let word: String = text.get(from..)?.iter().take_while(|c| **c != ' ').collect();
    let literal = at.children.iter().find(|c| c.ty.is_none() && c.name == word);
    let mut best: Option<(usize, &Node)> = None;
    for c in at.children.iter().filter(|c| literal.map_or(c.ty.is_some(), |l| std::ptr::eq(l, *c)) && shown(c, level)) {
        let mut r = Reader { text, cursor: from };
        match &c.ty {
            None => r.cursor += word.chars().count(),
            Some(ty) if ty.read(&mut r, tags, &mut Missing::default()).is_ok() => {}
            Some(_) => continue,
        }
        if r.peek().is_some_and(|c| c != ' ') {
            continue;
        }
        let deeper = if c.to.is_none() && r.can_read(2) { last(c, text, r.cursor + 1, level, tags) } else { None };
        let found = deeper.unwrap_or((r.cursor, c));
        if best.is_none_or(|b| found.0 > b.0) {
            best = Some(found);
        }
    }
    best
}
