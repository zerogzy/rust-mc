//! 命令树和解析，照抄 brigadier 1.3.10 `CommandDispatcher.parseNodes`、`Commands.finishParsing`（design.md D1、D3）。
//! 移植 Horizon 833aa39ae 的 crates/horizon-command/src/args.rs 中的 matches_sub_str 和 resource_matches，仅用于维度候选。
//! 改动：节点写成表，参数类型是枚举（`args.rs`）；经过的字面量也记下来，一个执行函数能管一条命令的几种写法。

use super::args::{Arg, Named, Ty};
use super::exec::{Exec, Map, Modifier, Run};
use super::function::TagBook;
use super::loot::{Kind, Made};
use super::packs::Packs;
use crate::hooks::command::reader::Reader;
use crate::hooks::command::{CommandError, PermissionLevel};

/// 重定向到哪。
#[derive(Clone, Copy)]
pub(crate) enum To {
    Root,
    /// 某条命令的节点。
    Command(&'static str),
}

pub(crate) struct Node {
    pub name: &'static str,
    /// None = 字面量。
    pub ty: Option<Ty>,
    pub children: Vec<Node>,
    pub exec: Option<Exec>,
    pub to: Option<To>,
    pub modifier: Option<Modifier>,
    pub forks: bool,
    pub level: PermissionLevel,
}

fn node(name: &'static str, ty: Option<Ty>) -> Node {
    Node { name, ty, children: Vec::new(), exec: None, to: None, modifier: None, forks: false, level: PermissionLevel::All }
}

pub(crate) fn lit(name: &'static str) -> Node {
    node(name, None)
}

pub(crate) fn arg(name: &'static str, ty: Ty) -> Node {
    node(name, Some(ty))
}

impl Node {
    pub fn then(mut self, n: Node) -> Self {
        self.children.push(n);
        self
    }
    pub fn then_all(mut self, n: impl IntoIterator<Item = Node>) -> Self {
        self.children.extend(n);
        self
    }
    pub fn run(self, f: Run) -> Self {
        self.exec(Exec::Run(f))
    }
    pub fn exec(mut self, e: Exec) -> Self {
        self.exec = Some(e);
        self
    }
    /// 改执行者再回到 `execute`，一个换一个（`redirect(execute, …)`）。
    pub fn redirect(mut self, f: Map) -> Self {
        (self.to, self.modifier) = (Some(To::Command("execute")), Some(Modifier::Map(f)));
        self
    }
    /// 一个换几个（`fork(execute, …)`）。
    pub fn fork(mut self, f: Map) -> Self {
        self = self.redirect(f);
        self.forks = true;
        self
    }
    pub fn modifier(mut self, to: To, m: Modifier, forks: bool) -> Self {
        (self.to, self.modifier, self.forks) = (Some(to), Some(m), forks);
        self
    }
    pub fn to(mut self, to: To) -> Self {
        self.to = Some(to);
        self
    }
    pub fn level(mut self, l: PermissionLevel) -> Self {
        self.level = l;
        self
    }
}

/// 一个阶段（`CommandContext`）里读到的参数和经过的字面量。
#[derive(Clone, Debug, Default)]
pub(crate) struct Args {
    pub lits: Vec<&'static str>,
    pub args: Vec<(&'static str, Arg)>,
}

impl Args {
    pub fn has(&self, lit: &str) -> bool {
        self.lits.contains(&lit)
    }
    pub fn get(&self, name: &str) -> Option<&Arg> {
        self.args.iter().find(|a| a.0 == name).map(|a| &a.1)
    }
}

/// 解析好的一个阶段。
#[derive(Clone)]
pub(crate) struct Stage {
    pub args: Args,
    pub exec: Option<Exec>,
    pub modifier: Option<Modifier>,
    pub forks: bool,
    /// 用到了引擎没有的东西，执行到这里时报错。
    pub missing: Option<String>,
}

/// 解析好的一条命令（`ContextChain`）。
#[derive(Clone)]
pub struct Parsed {
    /// 原文，跟踪时要写。
    pub(crate) line: std::sync::Arc<str>,
    pub(crate) stages: Vec<Stage>,
    pub(crate) missing: Vec<String>,
}

impl Parsed {
    /// 用到了哪些引擎还没有的东西。
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    /// 里面有以玩家名义说的话，原版要签名（`SignableCommand.hasSignableArguments`）。
    pub fn signable(&self) -> bool {
        self.stages.iter().flat_map(|s| &s.args.args).any(|a| matches!(a.1, Arg::Message(_)))
    }
}

/// 参数类型读值时记下缺了什么。
#[derive(Clone, Debug, Default)]
pub(crate) struct Missing {
    /// 缺了就执行不了的。
    pub fatal: Vec<String>,
    /// 忽略掉照样能执行的。
    pub ignored: Vec<String>,
    /// 执行者不能用选择器（`EntitySelectorParser.allowSelectors`：不到 2 级）。
    pub plain: bool,
}

/// 一条命令最多接几段（`execute as … as … run …` 每个算一段）。解析是递归的，数据包里一行写几万段会撑爆栈；原版那时是接住 `StackOverflowError`。
const MAX_STAGES: usize = 256;

/// 命令树（`CommandDispatcher`）。
pub(crate) struct Tree {
    pub(super) root: Node,
}

struct Out {
    stages: Vec<Stage>,
    ignored: Vec<String>,
    /// 读到哪。
    end: usize,
    errors: Vec<CommandError>,
}

impl Tree {
    pub fn new(commands: Vec<Node>) -> Self {
        Self { root: lit("").then_all(commands) }
    }

    fn target(&self, to: To) -> &Node {
        match to {
            To::Root => &self.root,
            To::Command(n) => self.root.children.iter().find(|c| c.name == n).unwrap_or(&self.root),
        }
    }

    /// 解析一整行（不带斜杠）；没读完、缺后半截都是错（`Commands.validateParseResults`、`ContextChain.tryFlatten`）。
    pub fn parse(&self, line: &str, level: PermissionLevel, tags: &TagBook) -> Result<Parsed, CommandError> {
        let text: Vec<char> = line.chars().collect();
        let mut r = Reader { text: &text, cursor: 0 };
        let stage = Stage { args: Args::default(), exec: None, modifier: None, forks: false, missing: None };
        let mut out = self.nodes(&self.root, &mut r, vec![stage], Vec::new(), level, tags);
        r.cursor = out.end;
        if r.can_read(1) {
            if out.errors.len() == 1 {
                return Err(out.errors.remove(0));
            }
            let nothing = out.stages.len() == 1 && out.stages[0].args.lits.is_empty();
            return Err(r.error(if nothing { "command.unknown.command" } else { "command.unknown.argument" }, &[]));
        }
        if out.stages.last().is_none_or(|s| s.exec.is_none()) {
            return Err(r.error("command.unknown.command", &[]));
        }
        let mut missing: Vec<String> = out.stages.iter().filter_map(|s| s.missing.clone()).chain(out.ignored).collect();
        let mut seen = std::collections::HashSet::new();
        missing.retain(|m| seen.insert(m.clone()));
        Ok(Parsed { line: line.into(), stages: out.stages, missing })
    }

    /// `parseNodes`
    fn nodes(&self, at: &Node, r: &mut Reader, stages: Vec<Stage>, ignored: Vec<String>, level: PermissionLevel, tags: &TagBook) -> Out {
        let start = r.cursor;
        let word: String = r.text[start..].iter().take_while(|c| **c != ' ').collect();
        // getRelevantNodes：下一个词是某个字面量时只看它，否则看全部参数
        let literal = at.children.iter().find(|c| c.ty.is_none() && c.name == word);
        let relevant = at.children.iter().filter(|c| literal.map_or(c.ty.is_some(), |l| std::ptr::eq(l, *c)));
        let mut errors = Vec::new();
        let mut best: Option<Out> = None;
        for c in relevant.filter(|c| level >= c.level) {
            r.cursor = start;
            let (mut stages, mut ignored) = (stages.clone(), ignored.clone());
            let full = stages.len() >= MAX_STAGES;
            let Some(stage) = stages.last_mut() else { continue };
            let mut missing = Missing { plain: level < PermissionLevel::Gamemasters, ..Missing::default() };
            let read = match &c.ty {
                None => {
                    r.cursor += word.chars().count();
                    stage.args.lits.push(c.name);
                    Ok(())
                }
                Some(ty) => ty.read(r, tags, &mut missing).map(|v| stage.args.args.push((c.name, v))),
            };
            if let Err(e) = read {
                errors.push(e);
                continue;
            }
            if r.peek().is_some_and(|c| c != ' ') {
                errors.push(r.error("command.expected.separator", &[]));
                continue;
            }
            if stage.missing.is_none() {
                stage.missing = missing.fatal.first().cloned();
            } else {
                ignored.extend(missing.fatal.first().cloned());
            }
            ignored.extend(missing.fatal.into_iter().skip(1).chain(missing.ignored));
            stage.exec = c.exec;
            // 重定向的节点后面只要有一个空格就接着读，别的要有空格再加至少一个字
            let out = if r.can_read(if c.to.is_none() { 2 } else { 1 }) {
                r.cursor += 1;
                if let Some(to) = c.to {
                    if full {
                        errors.push(r.error("command.unknown.argument", &[]));
                        return Out { stages, ignored, end: start, errors };
                    }
                    (stage.modifier, stage.forks) = (c.modifier, c.forks);
                    stages.push(Stage { args: Args::default(), exec: None, modifier: None, forks: false, missing: None });
                    // brigadier 遇到重定向就只走这一条
                    return self.nodes(self.target(to), r, stages, ignored, level, tags);
                }
                self.nodes(c, r, stages, ignored, level, tags)
            } else {
                Out { stages, ignored, end: r.cursor, errors: Vec::new() }
            };
            // 读完的优先，其次没报错的；一样时先来的
            let rank = |o: &Out| (o.end < r.text.len(), !o.errors.is_empty());
            if best.as_ref().is_none_or(|b| rank(&out) < rank(b)) {
                best = Some(out);
            }
        }
        best.unwrap_or(Out { stages, ignored, end: start, errors })
    }

    /// 全部命令的名字。
    pub fn commands(&self, level: PermissionLevel) -> Vec<&'static str> {
        self.root.children.iter().filter(|c| level >= c.level).map(|c| c.name).collect()
    }

    /// 补全：最后一个空格后面那个词能是什么（只列字面量和少数有固定写法的参数）。
    /// `named`：现有的血条、秒表这些各叫什么。
    #[allow(clippy::too_many_arguments)]
    pub fn suggest(&self, input: &str, level: PermissionLevel, tags: &TagBook, packs: &Packs, me: &str, named: &dyn Fn(Named) -> Vec<String>) -> Vec<String> {
        let (done, word) = input.rsplit_once(' ').unwrap_or(("", input));
        let text: Vec<char> = done.chars().collect();
        let mut at = Vec::new();
        self.walk(&self.root, &text, 0, level, tags, &mut at);
        let mut out: Vec<String> = Vec::new();
        let mut dimensions = false;
        for n in at {
            for c in n.children.iter().filter(|c| level >= c.level) {
                match &c.ty {
                    None => out.push(c.name.to_string()),
                    Some(Ty::Provider(k)) => out.extend(tags.numbers.names(*k).into_iter().map(str::to_string)),
                    Some(Ty::Named(n)) => out.extend(named(*n)),
                    Some(Ty::Dimension) => dimensions = true,
                    Some(Ty::Dialog) => out.extend(tags.dialogs.names().cloned()),
                    Some(Ty::Pack { enabled: true }) => out.extend(packs.enabled().iter().map(|id| quoted(id))),
                    Some(Ty::Pack { enabled: false }) => out.extend(packs.unselected().map(quoted)),
                    Some(Ty::Advancement) => out.extend(tags.loot.ids(Kind::Advancement).into_iter().map(str::to_string)),
                    Some(Ty::DamageType) => out.extend(tags.loot.damage_types().into_iter().map(str::to_string)),
                    Some(Ty::Enchantment) => out.extend(tags.enchantments.iter().map(|e| e.id.clone())),
                    Some(Ty::Attribute) => out.extend(crate::attribute::TABLE.iter().map(|r| r.0.to_string())),
                    // 前一个词是哪个进度
                    Some(Ty::Criterion) => {
                        let id = super::full_id(done.rsplit(' ').next().unwrap_or(""));
                        if let Some(Made::Advancement(a)) = tags.loot.get(Kind::Advancement, &id, tags) {
                            out.extend(a.criteria.keys().cloned());
                        }
                    }
                    Some(ty) => {
                        out.extend(ty.examples().iter().map(|s| s.to_string()));
                        if matches!(ty, Ty::Target { .. } | Ty::Holder { .. } | Ty::Profiles) {
                            out.push(me.to_string());
                        }
                    }
                }
            }
        }
        out.retain(|s| s.starts_with(word));
        if dimensions {
            let contents = word.to_ascii_lowercase();
            out.extend(named(Named::Dimension).into_iter().filter(|id| resource_matches(&contents, id)));
        }
        out.sort();
        out.dedup();
        out
    }

    /// 从 `at` 起把 `text` 正好读完能停在哪些节点。
    fn walk<'t>(&'t self, at: &'t Node, text: &[char], from: usize, level: PermissionLevel, tags: &TagBook, out: &mut Vec<&'t Node>) {
        if from >= text.len() {
            out.push(at);
            return;
        }
        let word: String = text[from..].iter().take_while(|c| **c != ' ').collect();
        for c in at.children.iter().filter(|c| level >= c.level) {
            let mut r = Reader { text, cursor: from };
            match &c.ty {
                None if c.name == word => r.cursor += word.chars().count(),
                Some(ty) if ty.read(&mut r, tags, &mut Missing::default()).is_ok() => {}
                _ => continue,
            }
            if r.peek().is_some_and(|c| c != ' ') {
                continue;
            }
            self.walk(c.to.map_or(c, |t| self.target(t)), text, r.cursor + 1, level, tags, out);
        }
    }
}

fn matches_sub_str(input: &str, candidate: &str) -> bool {
    let mut index = 0;
    loop {
        if candidate[index..].starts_with(input) {
            return true;
        }
        match candidate[index..].find(['.', '_', '/']) {
            Some(i) => index += i + 1,
            None => return false,
        }
    }
}

fn resource_matches(contents: &str, id: &str) -> bool {
    if contents.contains(':') {
        matches_sub_str(contents, id)
    } else {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        matches_sub_str(contents, ns) || matches_sub_str(contents, path)
    }
}

/// `StringArgumentType.escapeIfRequired`
fn quoted(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')) {
        return s.to_string();
    }
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::super::snbt;
    use super::*;

    /// 数据包里写得再长、套得再深都只报错，不会撑爆栈。客户端主线程有 8 MiB（`crates/client/build.rs`），这里只给 2 MiB。
    #[test]
    fn long_and_deep_input_is_an_error() {
        let work = || {
            let parse = |line: String| super::super::tree(false).parse(&line, PermissionLevel::Gamemasters, &TagBook::default());
            let line = |n: usize| format!("execute {}run say a", "as @s ".repeat(n));
            assert!(parse(line(100)).is_ok());
            assert!(parse(line(50_000)).is_err());
            let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
            let t = snbt::parse(&deep(500)).expect("500 层能读");
            assert_eq!(t.to_string().len(), 1000);
            assert!(snbt::parse(&deep(50_000)).is_err());
        };
        std::thread::Builder::new().stack_size(2 << 20).spawn(work).expect("开不了线程").join().expect("撑爆栈或者断言失败");
    }
}
