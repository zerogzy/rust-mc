//! 按优先级和标志挑 Goal，照原版 26.3 `world/entity/ai/goal/GoalSelector.java`、`WrappedGoal.java`。

use super::{Act, Flags, GoalBehaviour, GoalCtx};

struct Wrapped {
    priority: i32,
    name: &'static str,
    goal: Box<dyn GoalBehaviour>,
    running: bool,
}

impl Wrapped {
    fn start(&mut self, c: &mut GoalCtx) {
        if !self.running {
            self.running = true;
            self.goal.start(c);
        }
    }

    fn stop(&mut self, c: &mut GoalCtx) {
        if self.running {
            self.running = false;
            self.goal.stop(c);
        }
    }

    /// `canBeReplacedBy`
    fn can_be_replaced_by(&self, priority: i32) -> bool {
        self.goal.is_interruptable() && priority < self.priority
    }
}

/// 选择器里的一条 Goal 现在的样子（看得见，改不了）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunningGoal {
    pub priority: i32,
    /// 原版的类名；自己写的是登记时给的名字。
    pub name: &'static str,
    pub running: bool,
}

/// `GoalSelector`。
#[derive(Default)]
pub struct GoalSelector {
    goals: Vec<Wrapped>,
    /// 每个标志被第几条占着（`lockedFlags`），下标同 `Flags::EACH`。
    locked: [Option<usize>; 4],
}

impl GoalSelector {
    /// 按登记的先后放进去（`addGoal`）。
    pub(super) fn new(goals: Vec<(i32, &'static str, Box<dyn GoalBehaviour>)>) -> Self {
        Self { goals: goals.into_iter().map(|(priority, name, goal)| Wrapped { priority, name, goal, running: false }).collect(), locked: [None; 4] }
    }

    pub(super) fn available(&self) -> Vec<RunningGoal> {
        self.goals.iter().map(|g| RunningGoal { priority: g.priority, name: g.name, running: g.running }).collect()
    }

    /// 在跑的里面优先级最高、说得上在做什么的那条在做什么。
    pub(super) fn act(&self) -> Act {
        self.goals.iter().filter(|g| g.running && g.goal.act() != Act::Idle).min_by_key(|g| g.priority).map_or(Act::Idle, |g| g.goal.act())
    }

    /// `tick`：停掉不能继续的，换上能开始的，再走在跑的。
    pub(super) fn tick(&mut self, c: &mut GoalCtx) {
        for g in &mut self.goals {
            if g.running && (g.goal.flags().intersects(c.disabled) || !g.goal.can_continue_to_use(c)) {
                g.stop(c);
            }
        }
        for l in &mut self.locked {
            *l = l.filter(|&i| self.goals[i].running);
        }
        for i in 0..self.goals.len() {
            let (flags, priority) = (self.goals[i].goal.flags(), self.goals[i].priority);
            let held = |k: &usize| flags.intersects(Flags::EACH[*k]);
            if self.goals[i].running
                || flags.intersects(c.disabled)
                || !(0..4).filter(held).all(|k| self.locked[k].is_none_or(|o| self.goals[o].can_be_replaced_by(priority)))
                || !self.goals[i].goal.can_use(c)
            {
                continue;
            }
            for k in (0..4).filter(held) {
                if let Some(o) = self.locked[k].replace(i) {
                    self.goals[o].stop(c);
                }
            }
            self.goals[i].start(c);
        }
        self.tick_running_goals(c, true);
    }

    /// 在跑的都停下，还想做的下次重新开始。
    pub(super) fn stop_all(&mut self, c: &mut GoalCtx) {
        for g in self.goals.iter_mut().filter(|g| g.running) {
            g.stop(c);
        }
        self.locked = [None; 4];
    }

    /// `tickRunningGoals`：`all` 为假时只走标了每刻更新的。
    pub(super) fn tick_running_goals(&mut self, c: &mut GoalCtx, all: bool) {
        for g in &mut self.goals {
            if g.running && (all || g.goal.requires_update_every_tick()) {
                g.goal.tick(c);
            }
        }
    }
}
