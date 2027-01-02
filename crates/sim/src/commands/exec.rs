//! 执行队列，照抄原版 26.3 `commands/execution/{ExecutionContext,Frame,ChainModifiers}`、`tasks/{BuildContexts,ExecuteCommand,
//! CallFunction,FallthroughTask,IsolatedCall}`、`server/commands/{FunctionCommand,ReturnCommand}`、
//! `ExecuteCommand.ExecuteIfFunctionCustomModifier`（design.md D4）。
//! 改动：回调写成枚举（`source::Callback`）；函数的各行、一条命令的各个执行者不一次全排进队，一个做完再排下一个，次序一样。
//! 移植 Horizon 833aa39ae 的 crates/horizon-client/src/game/administration/commands/execute.rs 中的 with_source。
//! 命令源随队列传递，进入和恢复维度交给宿主的 Game::in_level。

use super::args::{Holder, Message};
use super::entity::{self, EntityId};
use super::function::Function;
use super::selector::Selector;
use super::source::{Callback, Source};
use super::trace::Tracer;
use super::tree::{Args, Parsed, Stage};
use super::{Commands, Host, err, err_with};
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
    /// `debug function`
    Trace,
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
    /// `debug function` 正在写的跟踪文件（`ExecutionContext.tracer`）。
    pub trace: Option<Box<Tracer>>,
    /// 开始执行时换在上面的人：说给发命令的人的话给他（commands-online design.md D5）。
    origin: EntityId,
    /// 正在算给谁看的文字（`ResolutionContext.withEntityOverride`）：分数的名字写 `*` 时是他。
    pub(super) reader: Option<EntityId>,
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
    /// `id` 只在跟踪时有。
    Call { id: Option<String>, lines: Arc<Vec<Arc<Parsed>>>, source: Rc<Source>, result: Vec<Callback>, from_parent: bool },
    /// 跟踪的函数，先写它的名字再调。
    Traced { id: String, lines: Arc<Vec<Arc<Parsed>>>, source: Rc<Source> },
    /// 跟踪的函数都跑完了：给反馈。
    TraceDone { source: Rc<Source>, tally: Tally, file: String },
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
        let origin = cmds.myself();
        Self { cmds, host, feedback: Vec::new(), results: Vec::new(), error: None, trace: None, origin, reader: None }
    }

    /// 让 `e` 换到上面来跑 `f`，见 [`entity::on`]。
    pub fn on<R>(&mut self, e: EntityId, f: impl FnOnce(&mut Ctx) -> R) -> Res<R> {
        self.beside(e, |c| Ok(c.on_here(e, f)))
    }

    /// 已在目标世界。换人期间发生异常也要先恢复原来的玩家。
    pub fn on_here<R>(&mut self, e: EntityId, f: impl FnOnce(&mut Self) -> R) -> R {
        let Some(back) = entity::turn(self.cmds, self.host, e) else { return f(self) };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        entity::turn(self.cmds, self.host, back);
        match result {
            Ok(r) => r,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// DimensionArgument.getDimension。不能把未打开的世界当成条件为假。
    pub fn dimension(&self, name: &str) -> Res<(world::Identifier, &world::dimension::DimensionType)> {
        world::Identifier::get(name).zip(self.host.dimension_kind(name))
            .ok_or_else(|| err("argument.dimension.invalid", &[name]))
    }

    /// 队列和执行结果属于这一次命令。只把执行期间借用的世界临时换掉。
    pub fn in_dimension<R>(&mut self, dimension: world::Identifier, f: impl FnOnce(&mut Ctx) -> Res<R>) -> Res<R> {
        if self.host.level().dimension == dimension {
            return f(self);
        }
        let mut result = None;
        let mut action = Some(f);
        self.host.visit_dimension(dimension, self.cmds, &mut |cmds, host| {
            let Some(f) = action.take() else { return };
            let mut inner = Ctx {
                cmds, host, origin: self.origin, reader: self.reader,
                feedback: std::mem::take(&mut self.feedback),
                results: std::mem::take(&mut self.results),
                error: self.error.take(), trace: self.trace.take(),
            };
            result = Some(f(&mut inner));
            self.feedback = inner.feedback;
            self.results = inner.results;
            self.error = inner.error;
            self.trace = inner.trace;
        });
        result.unwrap_or_else(|| Err(err("argument.dimension.invalid", &[dimension.as_str()])))
    }

    /// Horizon execute.rs 的 beside：只在访问目标期间换到它的世界。
    pub fn beside<R>(&mut self, id: EntityId, f: impl FnOnce(&mut Ctx) -> Res<R>) -> Res<R> {
        self.in_dimension(entity::resident(self.cmds, self.host, id), f)
    }

    /// 实体还不能换世界（entity-travel 之前）：`ids` 里有不在 `dimension` 的就报错。传送类命令在改任何东西之前查。
    pub fn all_in(&self, dimension: world::Identifier, ids: &[EntityId]) -> Res<()> {
        if ids.iter().all(|&e| entity::resident(self.cmds, self.host, e) == dimension) {
            Ok(())
        } else {
            Err(CommandError::new(Text::literal("暂不支持跨维度传送".to_string())))
        }
    }

    fn on_source<R>(&mut self, s: &Source, f: impl FnOnce(&mut Ctx) -> Res<R>) -> Res<R> {
        self.in_dimension(s.dimension, |c| match s.entity {
            Some(e) if e.is_player() && c.host.parked_dimension(e).is_none() => c.on_settled(e, f),
            _ => f(c),
        })
    }

    /// 同 [`Self::on`]，`f` 里记下的事（受伤、合成、物品栏变了）算换上来的那个人的：换之前、换回去之前各结算一次。
    pub fn on_settled<R>(&mut self, e: EntityId, f: impl FnOnce(&mut Ctx) -> R) -> R {
        if !e.is_player() || e == self.cmds.myself() {
            return f(self);
        }
        self.cmds.settle(self.host);
        self.on_here(e, |c| {
            let r = f(c);
            c.cmds.settle(c.host);
            r
        })
    }

    /// 让这几个玩家依次换到上面来跑 `f`，数各人的结果。前面的人做完了，后面的报错也不退回去，同原版。
    pub fn each(&mut self, who: &[EntityId], mut f: impl FnMut(&mut Ctx) -> Res<i32>) -> Res<Tally> {
        let mut tally = Tally::default();
        for &e in who {
            let n = self.beside(e, |c| c.on_settled(e, &mut f))?;
            tally.add(Who::Entity(e), n);
        }
        Ok(tally)
    }

    /// 发命令的人的 UUID。
    pub(super) fn sender(&self) -> Option<u128> {
        match self.origin {
            EntityId::Player(n) => self.cmds.person(n).map(|m| m.id()),
            _ => None,
        }
    }

    // ---------------- 反馈 ----------------

    /// `sendSuccess`：规则 `send_command_feedback` 关着时玩家看不到（`ServerPlayer` 的 `acceptsSuccess`）。
    pub fn success(&mut self, s: &Source, key: &'static str, args: &[&str]) {
        self.tell_success(s, Text::translatable(key, args));
    }

    /// 同 [`Self::success`]，参数是文字。
    pub fn success_with(&mut self, s: &Source, key: &'static str, args: Vec<Text>) {
        self.tell_success(s, Text::with(key, args));
    }

    /// 同 [`Self::success`]，不翻译的字。
    pub fn literal(&mut self, s: &Source, text: String) {
        self.tell_success(s, Text::Literal(text));
    }

    pub(super) fn tell_success(&mut self, s: &Source, t: Text) {
        if s.silent || self.traced(s, &t) {
            return;
        }
        if s.console || self.host.level().game_rules.on(Rule::SEND_COMMAND_FEEDBACK) {
            self.feedback.push(Feedback::Success(t));
        }
    }

    /// 执行者是跟踪器时，给它的话写进文件；返回写了没有。
    fn traced(&mut self, s: &Source, t: &Text) -> bool {
        match self.trace.as_mut().filter(|_| s.traced) {
            Some(trace) => {
                trace.message(&t.render(&|k, a| self.host.translate(k, a)));
                true
            }
            None => false,
        }
    }

    /// `sendSystemMessage`、`sendChatMessage`：不看规则。执行者是玩家就说给他，不是才说给发命令的人。
    pub fn system(&mut self, s: &Source, text: Text) {
        match s.entity.filter(|e| e.is_player() && !s.silent && !(s.traced && self.trace.is_some())) {
            Some(e) => { let _ = self.on(e, |c| c.host.message(text)); }
            None => self.tell_sender(s, text),
        }
    }

    /// 说给发命令的人，不管执行者换成了谁（`sendFailure` 用的 `CommandSource`）。
    pub fn tell_sender(&mut self, s: &Source, text: Text) {
        if s.silent || self.traced(s, &text) {
            return;
        }
        if s.console {
            // 控制台没有聊天栏
            self.feedback.push(Feedback::Success(text));
        } else {
            let _ = self.on(self.origin, |c| c.host.message(text));
        }
    }

    /// 消息参数，里面的选择器换成名字（`MessageArgument.Message.toComponent`）。
    pub fn message_text(&mut self, s: &Source, m: &Message) -> Res<Text> {
        let mut parts = Vec::new();
        let mut from = 0;
        for (start, end, sel) in &m.parts {
            parts.push(Text::Literal(m.text[from..*start].iter().collect()));
            parts.push(Text::list(self.find(s, sel)?.into_iter().map(|e| self.name(e))));
            from = *end;
        }
        parts.push(Text::Literal(m.text[from..].iter().collect()));
        Ok(Text::joined(parts))
    }

    pub fn name(&self, e: EntityId) -> Text {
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

    /// `getPlayers`：一个也没有是错。
    pub fn players(&mut self, s: &Source, t: &Selector) -> Res<Vec<EntityId>> {
        let v = t.find(self.cmds, self.host, s, true)?;
        if v.is_empty() { Err(err("argument.entity.notfound.player", &[])) } else { Ok(v) }
    }

    /// `getPlayer`
    pub fn player(&mut self, s: &Source, t: &Selector) -> Res<EntityId> {
        match self.players(s, t)?.as_slice() {
            [one] => Ok(*one),
            _ => Err(err("argument.player.toomany", &[])),
        }
    }

    /// 参数 `name` 选到的；没写时是执行者自己（`getEntityOrException`）。
    pub fn entities_or_self(&mut self, s: &Source, a: &Args, name: &str) -> Res<Vec<EntityId>> {
        match a.opt_target(name) {
            Some(t) => self.entities(s, t),
            None => s.entity.map(|e| vec![e]).ok_or_else(|| err("permissions.requires.entity", &[])),
        }
    }

    /// 参数 `name` 选到的玩家；没写时是执行者，他要是玩家（`getPlayerOrException`）。
    pub fn players_or_self(&mut self, s: &Source, a: &Args, name: &str) -> Res<Vec<EntityId>> {
        match (a.opt_target(name), s.entity) {
            (Some(t), _) => self.players(s, t),
            (None, Some(e)) if e.is_player() => Ok(vec![e]),
            _ => Err(err("permissions.requires.player", &[])),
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
            Holder::Name(n) => vec![self.cmds.known().find(|p| p.1.name.eq_ignore_ascii_case(n)).map_or_else(|| n.clone(), |p| p.1.name.clone())],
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
        self.run_queue(frame, Task::Call { id: None, lines, source: Rc::new(source), result: Vec::new(), from_parent: false });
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
                    self.execute(frame, &cmd, stage, mods, s);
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
            Task::Traced { id, lines, source } => {
                if let Some(t) = &mut self.trace {
                    t.title(&id);
                }
                self.step(q, frame, Task::Call { id: Some(id), lines, source, result: Vec::new(), from_parent: false });
            }
            Task::TraceDone { source, tally, file } => {
                let keys = ["commands.debug.function.success.single", "commands.debug.function.success.multiple"];
                tally.send_any(self, &source, keys, |who, total| texts![total, who, &file]);
            }
            Task::Call { id, lines, source, result, from_parent } => {
                q.cost();
                if let (Some(t), Some(id)) = (&mut self.trace, &id) {
                    t.call(frame.depth, id, lines.len());
                }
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
        // 从头开始的才是一条新命令（`BuildContexts.traceCommandStart`）
        if let Some(t) = self.trace.as_mut().filter(|_| at == 0) {
            t.command(frame.depth, &cmd.line);
        }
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
                        match self.on_source(s, |c| f(c, s, &stage.args)) {
                            Ok(v) => {
                                if next.len() + v.len() >= q.forks {
                                    self.fail(&original, err("command.forkLimit", &[&q.forks.to_string()]), mods.forked);
                                    return;
                                }
                                next.extend(v);
                            }
                            Err(e) => {
                                // BuildContexts 给重定向传空回调。只记本地 Outcome，不执行 store。
                                let failed = s.with(|s| s.callbacks.retain(|cb| matches!(cb, Callback::Top)));
                                self.fail(&failed, e, mods.forked);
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
    fn execute(&mut self, frame: &Rc<Frame>, cmd: &Parsed, stage: &Stage, mods: Mods, s: &Source) {
        let r = match (&stage.missing, stage.exec) {
            (Some(m), _) => Err(not_yet(m)),
            (None, Some(Exec::Run(f))) => self.on_source(s, |c| f(c, s, &stage.args)),
            _ => return,
        };
        match r {
            Ok(v) => {
                self.call(&s.callbacks, true, v);
                if let Some(t) = &mut self.trace {
                    t.ret(frame.depth, &cmd.line, v);
                }
            }
            Err(e) => self.fail(s, e, mods.forked),
        }
    }

    fn custom(&mut self, q: &mut Queue, frame: &Rc<Frame>, stage: &Stage, mods: Mods, s: &Source) {
        match stage.exec {
            Some(Exec::Function) => {
                if let Err(e) = self.on_source(s, |c| c.function(q, frame, stage, mods, s)) {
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
            Some(Exec::Trace) => {
                if let Err(e) = self.on_source(s, |c| c.trace_function(q, frame, stage, mods, s)) {
                    self.fail(s, e, mods.forked);
                }
            }
            _ => {}
        }
    }

    /// `DebugCommand.TraceCustomExecutor.runGuarded`
    fn trace_function(&mut self, q: &mut Queue, frame: &Rc<Frame>, stage: &Stage, mods: Mods, s: &Source) -> Res<()> {
        if mods.ret {
            return Err(err("commands.debug.function.noReturnRun", &[]));
        }
        if self.trace.is_some() {
            return Err(err("commands.debug.function.noRecursion", &[]));
        }
        let (tag, id) = stage.args.function("name")?;
        let list = self.cmds.lib.find(tag, id)?;
        let file = format!("debug-trace-{}.txt", super::cmd::debug::file_time(self.host));
        let open = self.host.debug_dir().ok_or_else(|| "没有放跟踪文件的目录".to_string()).and_then(|d| {
            std::fs::create_dir_all(&d).and_then(|()| Tracer::create(&d.join(&file))).map_err(|e| e.to_string())
        });
        let mut tally = Tally::default();
        match open {
            Ok(t) => {
                self.trace = Some(Box::new(t));
                let source = Rc::new(s.with(|x| {
                    (x.traced, x.level) = (true, x.level.max(PermissionLevel::Gamemasters));
                    // 各行的结果不算这条命令的
                    x.callbacks.retain(|c| !matches!(c, Callback::Top));
                }));
                for f in &list {
                    match f.instantiate(None, self.cmds) {
                        Ok(lines) => {
                            tally.add(Who::Name(f.id.clone()), lines.len() as i32);
                            q.push(frame, Task::Traced { id: f.id.clone(), lines, source: source.clone() });
                        }
                        Err(why) => self.complain(s, why),
                    }
                }
            }
            Err(e) => {
                world::log::warn(format!("跟踪函数失败：{e}"));
                self.complain(s, Text::translatable("commands.debug.function.traceFailed", &[]));
            }
        }
        q.push(frame, Task::TraceDone { source: Rc::new(s.clone()), tally, file });
        Ok(())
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
        let inner = in_function(s);
        let original = Rc::new(s.clone());
        let sum = Rc::new(Cell::new(None));
        let many = list.len() > 1 && !s.callbacks.is_empty() && !mods.ret;
        let mut result = if many { vec![Callback::Sum(sum.clone())] } else { s.callbacks.clone() };
        if mods.ret {
            result.extend(frame.result.iter().cloned());
        }
        for f in &list {
            let lines = f.instantiate(given.as_ref(), self.cmds).map_err(|why| err_with("commands.function.instantiationFailure", texts![&f.id, why]))?;
            let mut result = result.clone();
            if !s.silent {
                result.insert(0, Callback::FunctionResult(f.id.as_str().into(), original.clone()));
            }
            let id = self.trace.as_ref().map(|_| f.id.clone());
            q.push(frame, Task::Call { id, lines, source: inner.clone(), result, from_parent: mods.ret });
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
            bodies.push(f.instantiate(None, self.cmds).map_err(|why| err_with("commands.execute.function.instantiationFailure", texts![&f.id, why]))?);
        }
        let passed: Sources = Rc::default();
        for s in now {
            let inner = in_function(s);
            let id = |i: usize| self.trace.as_ref().map(|_| list[i].id.clone());
            let mut tasks: Vec<Task> =
                bodies.iter().enumerate().map(|(i, b)| Task::Call { id: id(i), lines: b.clone(), source: inner.clone(), result: Vec::new(), from_parent: true }).collect();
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
                Callback::Data { dimension, place, path, num, scale, result } => {
                    // 原版把读不到、写不进去的错吞掉
                    let _ = self.in_dimension(*dimension, |c| {
                        let mut root = place.load(c)?;
                        let _ = path.set(&mut root, &num.tag(stored(*result) as f64 * scale));
                        place.store(c, root)
                    });
                }
                // 中途删掉了的血条，原版改的是那个已经没人用的对象
                Callback::Bar { id, max, result } => {
                    if let Some(b) = self.cmds.display.bars.iter_mut().find(|b| b.id == **id) {
                        *(if *max { &mut b.max } else { &mut b.value }) = stored(*result);
                    }
                }
                Callback::Top => self.results.push((ok, v)),
                Callback::Sum(sum) => sum.set(Some(sum.get().unwrap_or(0).wrapping_add(v))),
                Callback::Cond { expected, source, out } => {
                    if (v != 0) == *expected {
                        out.borrow_mut().push((**source).clone());
                    }
                }
                Callback::FunctionResult(id, s) => self.success(s, "commands.function.result", &[id, &v.to_string()]),
            }
        }
    }

    /// `ExecutionCommandSource.handleError`：分叉过的不报。
    fn fail(&mut self, s: &Source, e: CommandError, forked: bool) {
        self.call(&s.callbacks, false, 0);
        if let Some(t) = &mut self.trace {
            t.error(&e.message.render(&|k, a| self.host.translate(k, a)));
        }
        if s.silent || forked || self.traced(s, &e.message) {
            return;
        }
        self.feedback.push(Feedback::Failure(e.message.clone()));
        self.error.get_or_insert(e);
    }

    /// `sendFailure`，不算命令出错。
    pub fn complain(&mut self, s: &Source, t: Text) {
        if !s.silent && !self.traced(s, &t) {
            self.feedback.push(Feedback::Failure(t));
        }
    }
}

/// `FunctionCommand.modifySenderForExecution`：函数里不显示反馈；给跟踪器的照样给（`alwaysAccepts`）。
fn in_function(s: &Source) -> Rc<Source> {
    Rc::new(s.with(|x| {
        x.silent |= !x.traced;
        x.level = x.level.max(PermissionLevel::Gamemasters);
        x.callbacks.clear();
    }))
}

pub(super) fn not_yet(what: &str) -> CommandError {
    err("command.exception", &[&format!("还没有：{what}")])
}

/// 数每个目标的结果，再选单数还是复数的反馈（`CommandResponseTracker`）。
#[derive(Clone, Default)]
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
    Shown(Text),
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
    pub fn send(self, c: &mut Ctx, s: &Source, zero: Option<&'static str>, keys: [&'static str; 2], args: impl Fn(&Text, i32) -> Vec<Text>) -> Res<i32> {
        let (n, who) = &self.some;
        if let (0, Some(key)) = (n, zero) {
            return Err(err(key, &[]));
        }
        Ok(self.show(c, s, *n, who, keys, args))
    }

    /// `sendFeedback(ANY)`
    pub fn send_any(self, c: &mut Ctx, s: &Source, keys: [&'static str; 2], args: impl Fn(&Text, i32) -> Vec<Text>) -> i32 {
        self.show(c, s, self.any.0, &self.any.1, keys, args)
    }

    fn show(&self, c: &mut Ctx, s: &Source, n: usize, who: &Option<Who>, keys: [&'static str; 2], args: impl Fn(&Text, i32) -> Vec<Text>) -> i32 {
        if !s.silent {
            let one = who.as_ref().filter(|_| n == 1);
            let shown = match one {
                Some(Who::Entity(e)) => c.name(*e),
                Some(Who::Name(n)) => super::entity_nbt::holder_name(c.cmds, c.host, n),
                Some(Who::Shown(n)) => n.clone(),
                None => n.into(),
            };
            c.success_with(s, keys[one.is_none() as usize], args(&shown, self.total));
        }
        self.total
    }
}
