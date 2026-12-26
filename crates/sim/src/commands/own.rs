//! 命令引擎里一人一份的东西（openspec 变更 multi-player）。引擎只认一个玩家；几个人在场时，换谁上来就把谁的换进来。

use super::entity::EntityId;
use super::{Commands, Host, Watching, advancement, criteria};
use std::collections::BTreeSet;
use std::mem::swap;
use std::sync::Arc;

/// 一个没轮到的人的那一份。
#[derive(Default)]
pub struct Own {
    watching: Option<Watching>,
    /// 命令让他骑着谁。
    rides: Option<EntityId>,
    recipes: Arc<BTreeSet<String>>,
    seen: criteria::Seen,
    progress: advancement::Progress,
    watch: advancement::Watch,
    /// 他的进度是照第几次读的数据包听的。
    listening: u32,
}

impl Commands {
    /// 和 `o` 对换。`Own` 在这里穷举拆开：加了字段不换就编译不过。
    pub fn trade(&mut self, o: &mut Own) {
        let Own { watching, rides, recipes, seen, progress, watch, listening } = o;
        swap(&mut self.watching, watching);
        let mine = self.rides(EntityId::Player);
        self.unseat();
        self.riding.extend(rides.take().map(|v| (EntityId::Player, v)));
        *rides = mine;
        swap(&mut self.recipes, recipes);
        swap(&mut self.seen, seen);
        swap(&mut self.progress, progress);
        swap(&mut self.watch, watch);
        swap(&mut self.listening, listening);
    }

    /// 正换在上面的人刚做完一段：这一段里的击杀、进度算他的。
    pub fn settle_own(&mut self, host: &mut dyn Host) {
        self.track(host);
        self.settle(host);
    }

    /// 每刻一次，给 0 号位以外的人（0 号位的在 [`Commands::tick`] 里）。
    pub fn own_tick(&mut self, host: &mut dyn Host) {
        if self.listening != self.loads {
            self.relisten();
        }
        self.track(host);
        // 有谁在听就得记
        let on = host.level().notes.on;
        self.notice(host);
        host.level_mut().notes.on |= on;
    }
}
