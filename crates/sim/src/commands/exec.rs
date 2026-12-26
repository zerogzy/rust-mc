//! 执行队列，照抄原版 26.3 `commands/execution/{ExecutionContext,Frame,ChainModifiers}`、`tasks/{BuildContexts,ExecuteCommand,
//! CallFunction,FallthroughTask,IsolatedCall}`、`server/commands/{FunctionCommand,ReturnCommand}`、
//! `ExecuteCommand.ExecuteIfFunctionCustomModifier`（design.md D4）。
//! 改动：回调写成枚举（`source::Callback`）；函数的各行、一条命令的各个执行者不一次全排进队，一个做完再排下一个，次序一样。

use super::args::Holder;
use super::entity::{self, EntityId};
use super::function::Function;
use super::selector::Selector;
use super::source::{Callback, Source};
use super::tree::{Args, Parsed, Stage};
use super::{Commands, Host, err};
use crate::gamerules::Rule;
use crate::hooks::command::{CommandError, Feedback, PermissionLevel, Text};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

type Res<T> = Result<T, CommandError>;

/// 执行函数（brigadier `Command.run`）。
pub(crate) type Run = fn(&mut Ctx, &Source, &Args) -> Res<i32>;
/// 换执行者（`RedirectModifier`）。
pub(crate) type Map = fn(&mut Ctx, &Source, &Args) -> Res<Vec<Source>>;

#[derive(Clone, Copy)]
pub(crate) enum Exec {
    Run(Run),
    /// `function`
    Function,
    /// `return <数>`
    Return,
    /// `return fail`
    ReturnFail,
}

#[derive(Clone, Copy)]
pub(crate) enum Modifier {
    Map(Map),
    /// `execute if|unless function`
    IfFunction { expected: bool },
    /// `return run`
    ReturnRun,
}


/// 一次执行的环境。
pub(crate) struct Ctx<'a> {
    pub cmds: &'a mut Commands,
    pub host: &'a mut dyn Host,
    pub feedback: Vec<Feedback>,
    pub results: Vec<(bool, i32)>,
    pub error: Option<CommandError>,
}

/// `ChainModifiers`
#[derive(Clone, Copy, Default)]
struct Mods {
    forked: bool,
    ret: bool,
}

/// `Frame`
struct Frame {
    depth: usize,
    /// 这一帧的返回值给谁。
    result: Vec<Callback>,
    /// `discard`：丢掉队里这么深和更深的。
    discard: usize,
}

type Sources = Rc<RefCell<Vec<Source>>>;

#[derive(Clone)]
enum Task {
    /// 从某个阶段接着做（`BuildContexts`）。
    Stage { cmd: Arc<Parsed>, at: usize, mods: Mods, original: Rc<Source>, sources: Sources },
    /// 执行最后那个阶段，对第 `next` 个执行者（`ExecuteCommand` 加 `ContinuationTask`）。
    Execute { cmd: Arc<Parsed>, at: usize, mods: Mods, sources: Rc<Vec<Source>>, next: usize },
    /// 函数从第 `next` 行起（`CallFunction` 排进去的各行）。
    Lines { lines: Arc<Vec<Arc<Parsed>>>, next: usize, source: Rc<Source> },
    Call { lines: Arc<Vec<Arc<Parsed>>>, source: Rc<Source>, result: Vec<Callback>, from_parent: bool },
    Fallthrough,
    /// `IsolatedCall`：在自己的一帧里跑这几样。
    Isolated { tasks: Vec<Task>, result: Vec<Callback> },
    /// 几个函数都跑完了，把加起来的结果交出去。
    Total { sum: Rc<Cell<Option<i32>>>, result: Vec<Callback> },
}

struct Queue {
    tasks: VecDeque<(Rc<Frame>, Task)>,
    /// 这一步新排的，做完这一步按原来的次序插到队头。
    fresh: Vec<(Rc<Frame>, Task)>,
    quota: u32,
    /// 规则 `max_command_forks`，开始执行时读一次（`ExecutionContext.forkLimit`）。
    forks: usize,
}

impl Queue {
    fn push(&mut self, f: &Rc<Frame>, t: Task) {
        self.fresh.push((f.clone(), t));
    }
    fn discard(&mut self, f: &Frame) {
        while self.tasks.front().is_some_and(|t| t.0.depth >= f.discard) {
            self.tasks.pop_front();
        }
    }
    fn cost(&mut self) {
        self.quota = self.quota.saturating_sub(1);
    }
}

impl<'a> Ctx<'a> {
    pub fn new(cmds: &'a mut Commands, host: &'a mut dyn Host) -> Self {
        Self { cmds, host, feedback: Vec::new(), results: Vec::new(), error: None }
    }

    // ---------------- 反馈 ----------------

    /// `sendSuccess`：规则 `send_command_feedback` 关着时玩家看不到（`ServerPlayer` 的 `acceptsSuccess`）。
    pub fn success(&mut self, s: &Source, key: &'static str, args: &[&str]) {
        if !s.silent && self.host.level().game_rules.on(Rule::SEND_COMMAND_FEEDBACK) {
            self.feedback.push(Feedback::Success(Text::translatable(key, args)));
        }
    }

    pub fn name(&self, e: EntityId) -> String {
        entity::display_name(self.cmds, self.host, e)
    }

    /// 现在是第几刻：到点的排期在这一刻的时间推进之后跑。
    pub fn time(&self) -> u64 {
        self.host.level().time
    }

    // ---------------- 目标 ----------------

    /// `getOptionalEntities`
    pub fn find(&mut self, s: &Source, t: &Selector) -> Res<Vec<EntityId>> {
        t.find(self.cmds, self.host, s, false)
    }

    /// `getEntities`：一个也没有是错。
    pub fn entities(&mut self, s: &Source, t: &Selector) -> Res<Vec<EntityId>> {
        let v = self.find(s, t)?;
        if v.is_empty() { Err(err("argument.entity.notfound.entity", &[])) } else { Ok(v) }
    }

    /// `getEntity`
    pub fn entity(&mut self, s: &Source, t: &Selector) -> Res<EntityId> {
        match self.entities(s, t)?.as_slice() {
            [one] => Ok(*one),
            _ => Err(err("argument.entity.toomany", &[])),
        }
    }

    /// `getPlayers`：只有一个玩家，选到了就行。
    pub fn players(&mut self, s: &Source, t: &Selector) -> Res<()> {
        if t.find(self.cmds, self.host, s, true)?.is_empty() { Err(err("argument.entity.notfound.player", &[])) } else { Ok(()) }
    }

    /// 参数 `name` 选到的；没写时是执行者自己（`getEntityOrException`）。
    pub fn entities_or_self(&mut self, s: &Source, a: &Args, name: &str) -> Res<Vec<EntityId>> {
        match a.opt_target(name) {
            Some(t) => self.entities(s, t),
            None => s.entity.map(|e| vec![e]).ok_or_else(|| err("permissions.requires.entity", &[])),
        }
    }

    /// 参数 `name` 选到玩家；没写时执行者要是玩家（`getPlayerOrException`）。
    pub fn player_or_self(&mut self, s: &Source, a: &Args, name: &str) -> Res<()> {
        match a.opt_target(name) {
            Some(t) => self.players(s, t),
            None if s.entity == Some(EntityId::Player) => Ok(()),
            None => Err(err("permissions.requires.player", &[])),
        }
    }

    /// 记分板里的名字（`ScoreHolderArgument.getNames`）；`all` 为真时 `*` 是全部有分数的。
    pub fn holders(&mut self, s: &Source, h: &Holder, all: bool) -> Res<Vec<String>> {
        let v = match h {
            Holder::All => {
                let v: Vec<String> = if all { self.cmds.scoreboard.holders().cloned().collect() } else { Vec::new() };
                if v.is_empty() {
                    return Err(err("argument.scoreHolder.empty", &[]));
                }
                v
            }
            h => self.holder_optional(s, h)?,
        };
        if v.is_empty() { Err(err("argument.entity.notfound.entity", &[])) } else { Ok(v) }
    }

    pub fn holder_optional(&mut self, s: &Source, h: &Holder) -> Res<Vec<String>> {
        Ok(match h {
            Holder::Target(t) => self.find(s, t)?.into_iter().map(|e| self.cmds.scoreboard_name(self.host, e)).collect(),
            Holder::Name(n) if n.eq_ignore_ascii_case(crate::hooks::command::PLAYER_NAME) => vec![crate::hooks::command::PLAYER_NAME.to_string()],
            Holder::Name(n) => vec![n.clone()],
            Holder::All => vec!["*".into()],
        })
    }

    /// 一个名字。
    pub fn holder(&mut self, s: &Source, h: &Holder) -> Res<String> {
        let mut v = self.holders(s, h, false)?;
        if v.len() > 1 {
            return Err(err("argument.entity.toomany", &[]));
        }
        Ok(v.remove(0))
    }

    // ---------------- 执行 ----------------

    /// 执行一条命令（`Commands.performCommand`）。
    pub fn run_command(&mut self, cmd: Parsed, source: Source) {
        let frame = Rc::new(Frame { depth: 0, result: Vec::new(), discard: 0 });
        let source = Rc::new(source);
        let first = Task::Stage { cmd: Arc::new(cmd), at: 0, mods: Mods::default(), original: source.clone(), sources: Rc::new(RefCell::new(vec![(*source).clone()])) };
        self.run_queue(frame, first);
    }

    /// 执行一个函数（`ServerFunctionManager.execute`）；没有参数，宏函数跑不了。
    pub fn run_function(&mut self, f: &Function, source: Source) {
        let Ok(lines) = f.instantiate(None, self.cmds) else { return };
        let frame = Rc::new(Frame { depth: 0, result: Vec::new(), discard: 0 });
        self.run_queue(frame, Task::Call { lines, source: Rc::new(source), result: Vec::new(), from_parent: false });
    }

    /// `runCommandQueue`
    fn run_queue(&mut self, frame: Rc<Frame>, first: Task) {
        // 规则 `max_command_sequence_length`、`max_command_forks`（`Commands.executeCommandInContext`）
        let rules = &self.host.level().game_rules;
        let (limit, forks) = (rules.get(Rule::MAX_COMMAND_SEQUENCE_LENGTH).max(0) as u32, rules.get(Rule::MAX_COMMAND_FORKS).max(0) as usize);
        let mut q = Queue { tasks: VecDeque::from([(frame, first)]), fresh: Vec::new(), quota: limit, forks };
        while let Some((frame, task)) = q.tasks.pop_front() {
            if q.quota == 0 {
                world::log::warn(format!("一次执行的命令到了上限 {limit} 条，停下"));
                break;
            }
            self.step(&mut q, &frame, task);
            for t in std::mem::take(&mut q.fresh).into_iter().rev() {
                q.tasks.push_front(t);
            }
        }
    }

    fn step(&mut self, q: &mut Queue, frame: &Rc<Frame>, task: Task) {
        match task {
            Task::Stage { cmd, at, mods, original, sources } => self.stage(q, frame, cmd, at, mods, original, sources),
            Task::Execute { cmd, at, mods, sources, next } => {
                q.cost();
                let s = &sources[next];
                if let Some(stage) = cmd.stages.get(at) {
                    self.execute(q, frame, stage, mods, s);
                }
                if next + 1 < sources.len() {
                    q.push(frame, Task::Execute { cmd, at, mods, sources, next: next + 1 });
                }
            }
            Task::Lines { lines, next, source } => {
                let Some(line) = lines.get(next) else { return };
                let sources = Rc::new(RefCell::new(vec![(*source).clone()]));
                q.push(frame, Task::Stage { cmd: line.clone(), at: 0, mods: Mods::default(), original: source.clone(), sources });
                if next + 1 < lines.len() {
                    q.push(frame, Task::Lines { lines, next: next + 1, source });
                }
            }
            Task::Call { lines, source, result, from_parent } => {
                q.cost();
                let depth = frame.depth + 1;
                let f = Rc::new(Frame { depth, result, discard: if from_parent { frame.discard } else { depth } });
                q.push(&f, Task::Lines { lines, next: 0, source });
            }
            Task::Fallthrough => {
                self.call(&frame.result, false, 0);
                q.discard(frame);
            }
            Task::Isolated { tasks, result } => {
                let depth = frame.depth + 1;
                let f = Rc::new(Frame { depth, result, discard: depth });
                for mut t in tasks {
                    // 里面的函数的返回值就是这一帧的返回值
                    if let Task::Call { result, .. } = &mut t {
                        *result = f.result.clone();
                    }
                    q.push(&f, t);
                }
            }
            Task::Total { sum, result } => {
                if let Some(v) = sum.get() {
                    self.call(&result, true, v);
                }
            }
        }
    }

    /// `BuildContexts.execute`
    #[allow(clippy::too_many_arguments)]
    fn stage(&mut self, q: &mut Queue, frame: &Rc<Frame>, cmd: Arc<Parsed>, mut at: usize, mut mods: Mods, original: Rc<Source>, sources: Sources) {
        let mut now: Vec<Source> = sources.take();
        while let Some(stage) = cmd.stages.get(at).filter(|_| at + 1 < cmd.stages.len()) {
            if let Some(m) = &stage.missing {
                self.fail(&original, not_yet(m), mods.forked);
                return;
            }
            mods.forked |= stage.forks;
            match stage.modifier {
                None => {}
                Some(Modifier::Map(f)) => {
                    q.cost();
                    let mut next = Vec::new();
                    for s in &now {
                        match f(self, s, &stage.args) {
                            Ok(v) => {
                                if next.len() + v.len() >= q.forks {
                                    self.fail(&original, err("command.forkLimit", &[&q.forks.to_string()]), mods.forked);
                                    return;
                                }
                                next.extend(v);
                            }
                            Err(e) => {
                                self.fail(s, e, mods.forked);
                                if !mods.forked {
                                    return;
                                }
                            }
                        }
                    }
                    now = next;
                }
                Some(Modifier::ReturnRun) => {
                    if now.is_empty() {
                        if mods.ret {
                            q.push(frame, Task::Fallthrough);
                        }
                    } else {
                        q.discard(frame);
                        mods.ret = true;
                        q.push(frame, Task::Stage { cmd, at: at + 1, mods, original, sources: Rc::new(RefCell::new(now)) });
                    }
                    return;
                }
                Some(Modifier::IfFunction { expected }) => {
                    if let Err(e) = self.if_function(q, frame, &cmd, at, mods, &original, &now, expected) {
                        self.fail(&original, e, mods.forked);
                    }
                    return;
                }
            }
            if now.is_empty() {
                if mods.ret {
                    q.push(frame, Task::Fallthrough);
                }
                return;
            }
            at += 1;
        }
        let Some(stage) = cmd.stages.get(at) else { return };
        if now.is_empty() {
            if mods.ret {
                q.push(frame, Task::Fallthrough);
            }
            return;
        }
        // 自己安排的命令（function、return）当场对每个执行者做，不花配额
        if stage.missing.is_none() && !matches!(stage.exec, Some(Exec::Run(_)) | None) {
            for s in &now {
                self.custom(q, frame, stage, mods, s);
            }
            return;
        }
        if mods.ret {
            now.truncate(1);
            now[0].callbacks.extend(frame.result.iter().cloned());
        }
        q.push(frame, Task::Execute { cmd, at, mods, sources: Rc::new(now), next: 0 });
    }

    /// `ExecuteCommand.execute`
    fn execute(&mut self, _q: &mut Queue, _frame: &Rc<Frame>, stage: &Stage, mods: Mods, s: &Source) {
        let r = match (&stage.missing, stage.exec) {
            (Some(m), _) => Err(not_yet(m)),
            (None, Some(Exec::Run(f))) => f(self, s, &stage.args),
            _ => return,
        };
        match r {
            Ok(v) => self.call(&s.callbacks, true, v),
            Err(e) => self.fail(s, e, mods.forked),
        }
    }

    fn custom(&mut self, q: &mut Queue, frame: &Rc<Frame>, stage: &Stage, mods: Mods, s: &Source) {
        match stage.exec {
            Some(Exec::Function) => {
                if let Err(e) = self.function(q, frame, stage, mods, s) {
                    self.fail(s, e, mods.forked);
                }
            }
            Some(Exec::Return) => {
                let v = stage.args.opt_int("value").unwrap_or(0);
                self.call(&s.callbacks, true, v);
                self.call(&frame.result, true, v);
                q.discard(frame);
            }
            Some(Exec::ReturnFail) => {
                self.call(&s.callbacks, false, 0);
                self.call(&frame.result, false, 0);
                q.discard(frame);
            }
            _ => {}
        }
    }

    /// `FunctionCommand.FunctionCustomExecutor.runGuarded`、`queueFunctions`
    fn function(&mut self, q: &mut Queue, frame: &Rc<Frame>, stage: &Stage, mods: Mods, s: &Source) -> Res<()> {
        let a = &stage.args;
        let (tag, id) = a.function("name")?;
        let list = self.cmds.lib.find(tag, id)?;
        let Some(first) = list.first() else { return Err(err("commands.function.scheduled.no_functions", &[id])) };
        let given = super::cmd::data::function_arguments(self, s, a)?;
        if let [_] = list.as_slice() {
            self.success(s, "commands.function.scheduled.single", &[&first.id]);
        } else {
            let names: Vec<&str> = list.iter().map(|f| f.id.as_str()).collect();
            self.success(s, "commands.function.scheduled.multiple", &[&names.join(", ")]);
        }
        let inner = Rc::new(s.with(|x| {
            (x.silent, x.level) = (true, x.level.max(PermissionLevel::Gamemasters));
            x.callbacks.clear();
        }));
        let sum = Rc::new(Cell::new(None));
        let many = list.len() > 1 && !s.callbacks.is_empty() && !mods.ret;
        let mut result = if many { vec![Callback::Sum(sum.clone())] } else { s.callbacks.clone() };
        if mods.ret {
            result.extend(frame.result.iter().cloned());
        }
        for f in &list {
            let lines = f.instantiate(given.as_ref(), self.cmds).map_err(|why| {
                let why = why.render(&|k, a| self.host.translate(k, a));
                err("commands.function.instantiationFailure", &[&f.id, &why])
            })?;
            let mut result = result.clone();
            if !s.silent {
                result.insert(0, Callback::FunctionResult(f.id.as_str().into()));
            }
            q.push(frame, Task::Call { lines, source: inner.clone(), result, from_parent: mods.ret });
        }
        if mods.ret {
            q.push(frame, Task::Fallthrough);
        } else if many {
            q.push(frame, Task::Total { sum, result: s.callbacks.clone() });
        }
        Ok(())
    }

    /// `ExecuteCommand.scheduleFunctionConditionsAndTest`
    #[allow(clippy::too_many_arguments)]
    fn if_function(&mut self, q: &mut Queue, frame: &Rc<Frame>, cmd: &Arc<Parsed>, at: usize, mods: Mods, original: &Rc<Source>, now: &[Source], expected: bool) -> Res<()> {
        let (tag, id) = cmd.stages[at].args.function("name")?;
        let list = self.cmds.lib.find(tag, id)?;
        if list.is_empty() {
            return Ok(());
        }
        let mut bodies = Vec::new();
        for f in &list {
            bodies.push(f.instantiate(None, self.cmds).map_err(|why| {
                let why = why.render(&|k, a| self.host.translate(k, a));
                err("commands.execute.function.instantiationFailure", &[&f.id, &why])
            })?);
        }
        let passed: Sources = Rc::default();
        for s in now {
            let inner = Rc::new(s.with(|x| {
                (x.silent, x.level) = (true, x.level.max(PermissionLevel::Gamemasters));
                x.callbacks.clear();
            }));
            let mut tasks: Vec<Task> = bodies.iter().map(|b| Task::Call { lines: b.clone(), source: inner.clone(), result: Vec::new(), from_parent: true }).collect();
            tasks.push(Task::Fallthrough);
            let result = vec![Callback::Cond { expected, source: Rc::new(s.clone()), out: passed.clone() }];
            q.push(frame, Task::Isolated { tasks, result });
        }
        q.push(frame, Task::Stage { cmd: cmd.clone(), at: at + 1, mods, original: original.clone(), sources: passed });
        Ok(())
    }

    /// 结果交给回调（`CommandResultCallback.onResult`）。
    fn call(&mut self, list: &[Callback], ok: bool, v: i32) {
        for c in list {
            let stored = |result: bool| if result { v } else { ok as i32 };
            match c {
                Callback::Score { names, objective, result } => {
                    for n in names.iter() {
                        self.cmds.set_score(self.host, n, objective, stored(*result));
                    }
                }
                Callback::Data { place, path, num, scale, result } => {
                    // 原版把读不到、写不进去的错吞掉
                    if let Ok(mut root) = place.load(self) {
                        let _ = path.set(&mut root, &num.tag(stored(*result) as f64 * scale));
                        let _ = place.store(self, root);
                    }
                }
                Callback::Top => self.results.push((ok, v)),
                Callback::Sum(sum) => sum.set(Some(sum.get().unwrap_or(0).wrapping_add(v))),
                Callback::Cond { expected, source, out } => {
                    if (v != 0) == *expected {
                        out.borrow_mut().push((**source).clone());
                    }
                }
                Callback::FunctionResult(id) => {
                    if self.host.level().game_rules.on(Rule::SEND_COMMAND_FEEDBACK) {
                        self.feedback.push(Feedback::Success(Text::translatable("commands.function.result", &[&**id, &v.to_string()])));
                    }
                }
            }
        }
    }

    /// `ExecutionCommandSource.handleError`：分叉过的不报。
    fn fail(&mut self, s: &Source, e: CommandError, forked: bool) {
        self.call(&s.callbacks, false, 0);
        if s.silent || forked {
            return;
        }
        self.feedback.push(Feedback::Failure(e.message.clone()));
        self.error.get_or_insert(e);
    }
}

fn not_yet(what: &str) -> CommandError {
    err("command.exception", &[&format!("还没有：{what}")])
}

/// 数每个目标的结果，再选单数还是复数的反馈（`CommandResponseTracker`）。
#[derive(Default)]
pub(crate) struct Tally {
    pub total: i32,
    any: (usize, Option<Who>),
    some: (usize, Option<Who>),
}

/// 反馈里的一个目标，要显示时才取名字。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Who {
    Entity(EntityId),
    Name(String),
    /// 已经取好的名字：要显示时实体可能已经没了（`kill`）。
    Shown(String),
}

impl Tally {
    pub fn add(&mut self, who: Who, value: i32) {
        self.total = self.total.wrapping_add(value);
        if value != 0 {
            self.some = (self.some.0 + 1, Some(who.clone()));
        }
        self.any = (self.any.0 + 1, Some(who));
    }

    /// 没有一个目标的结果不是 0。
    pub fn none(&self) -> bool {
        self.some.0 == 0
    }

    /// 反馈是不是写成一个目标的那种。
    pub fn only(&self) -> bool {
        self.some.0 == 1
    }

    /// `sendFeedback(NON_ZERO)`：一个有用的都没有时报 `zero`。
    pub fn send(self, c: &mut Ctx, s: &Source, zero: Option<&'static str>, keys: [&'static str; 2], args: impl Fn(&str, i32) -> Vec<String>) -> Res<i32> {
        let (n, who) = &self.some;
        if let (0, Some(key)) = (n, zero) {
            return Err(err(key, &[]));
        }
        Ok(self.show(c, s, *n, who, keys, args))
    }

    /// `sendFeedback(ANY)`
    pub fn send_any(self, c: &mut Ctx, s: &Source, keys: [&'static str; 2], args: impl Fn(&str, i32) -> Vec<String>) -> i32 {
        self.show(c, s, self.any.0, &self.any.1, keys, args)
    }

    fn show(&self, c: &mut Ctx, s: &Source, n: usize, who: &Option<Who>, keys: [&'static str; 2], args: impl Fn(&str, i32) -> Vec<String>) -> i32 {
        if !s.silent {
            let one = who.as_ref().filter(|_| n == 1);
            let shown = match one {
                Some(Who::Entity(e)) => c.name(*e),
                Some(Who::Name(n)) => super::entity_nbt::holder_name(c.cmds, c.host, n),
                Some(Who::Shown(n)) => n.clone(),
                None => n.to_string(),
            };
            let args = args(&shown, self.total);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            c.success(s, keys[one.is_none() as usize], &args);
        }
        self.total
    }
}
