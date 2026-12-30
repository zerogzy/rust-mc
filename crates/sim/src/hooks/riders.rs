//! 模组那边自己记着每个玩家的（兼容桥：Java 的玩家对象、菜单、座位，openspec 变更 bridge-players）。
//! 引擎一次只办一个玩家的事，换人时告诉它现在是谁，它的回调里就知道该用谁的那一份。

use super::{Hooks, Registrar};
use glam::DVec3;
use std::sync::Arc;

pub trait Riders: Send + Sync {
    /// 接下来办的是 `who`（玩家的实体编号）的事，他现在在 `at`。同一个人会连着来几次。
    fn turn(&self, who: u32, name: &str, at: DVec3);
    /// `who` 现在的样子，办别人的事时读他用（openspec 变更 bridge-threading，design.md D5）。换下来的时候、世界走完一刻、
    /// 办每件任务之前各说一次，所以最多晚一刻。
    fn seen(&self, who: u32, now: &super::Actor);
    /// `who` 离开了，他的都不要了。编号会给后来的人用。
    fn left(&self, who: u32);
    /// 现在这个人坐着模组的哪个实体；玩家每刻事件之前调。
    fn set_riding(&self, entity: Option<i32>);
    /// 玩家每刻事件以后，现在这个人还坐着哪个。
    fn riding(&self) -> Option<i32>;
}

impl Registrar<'_> {
    /// 整个游戏只有一个，后登记的盖掉前面的。
    pub fn riders(&mut self, r: impl Riders + 'static) {
        self.hooks.riders = Some(Arc::new(r));
    }
}

impl Hooks {
    pub fn riders(&self) -> Option<&Arc<dyn Riders>> {
        self.riders.as_ref()
    }
}
