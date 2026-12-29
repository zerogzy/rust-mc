//! 两刻之间在服务端线程上办的事（openspec 变更 bridge-threading，design.md D2、D3）：兼容桥里模组交给 `MinecraftServer` 的任务。

use super::{Cmd, Players, Registrar};
use crate::behavior::{BlockCtx, BlockView};
use crate::mob::Mobs;
use crate::place::Edits;
use std::sync::Arc;
use std::time::Instant;

/// 办一件事时给模组的世界：能当场读写，看得到所有玩家。
pub struct TaskCx<'e, 'a> {
    pub edits: &'e mut Edits<'a>,
    pub mobs: &'e mut Mobs,
    pub players: &'e mut dyn Players,
    /// 对玩家做的事：(谁的实体编号, 命令)，这一件办完马上执行。
    pub cmds: Vec<(u32, Cmd)>,
}

impl<'a> TaskCx<'_, 'a> {
    /// 当 `Level` 用（同方块行为拿到的那个）。
    pub fn level(&mut self) -> BlockCtx<'_, 'a> {
        BlockCtx { e: self.edits }
    }

    pub fn view(&self) -> BlockView<'_> {
        BlockView { v: &*self.edits }
    }
}

pub trait Tasks: Send + Sync {
    /// 有没有排着的。每次醒来都问，没有时要便宜。
    fn pending(&self) -> bool;
    /// 办排在最前面的一件，返回办了没有：没有了、`deadline` 过了又还能再等的不办。
    fn run_one(&self, cx: &mut TaskCx, deadline: Instant) -> bool;
    /// 排进来一件时调 `f` 叫醒服务端线程，在交任务的那条线程上调。换世界时换成新的。
    fn on_wake(&self, f: Box<dyn Fn() + Send + Sync>);
}

impl Registrar<'_> {
    /// 整个游戏只有一个，后登记的盖掉前面的。
    pub fn tasks(&mut self, t: impl Tasks + 'static) {
        self.hooks.tasks = Some(Arc::new(t));
    }
}

impl super::Hooks {
    pub fn tasks(&self) -> Option<&Arc<dyn Tasks>> {
        self.tasks.as_ref()
    }
}
