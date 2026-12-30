//! 模组在权威一侧连着生物一起改的一步，和世界每刻的末尾（openspec 变更 pointblank-mod）。
//!
//! [`Cmd::Edit`](super::Cmd::Edit) 里拿不到生物；要自己算命中、让生物掉血的交出 [`Cmd::EditMobs`]。

use super::{Cmd, PlayerItems, Registrar};
use crate::Aabb;
use crate::mob::Mobs;
use crate::place::Edits;
use crate::player::Player;
use glam::DVec3;
use std::sync::Arc;

/// 能中弹的玩家：在场、活着、不旁观的。编号是实体编号，和生物的不重（`sim::mob::is_player`）。
pub trait Players {
    /// 一个个过一遍。
    fn each<'s>(&'s self, f: &mut dyn FnMut(u32, &'s Player));
    /// 玩家 `by` 打中 `id`：不看刚才有没有挨过打，挨完无敌时间照旧（`ServerPlayer.hurtServer`）。`from` = 从哪打来的。
    /// 返回伤到没有：规则 `pvp` 关着、对方创造时伤不到。
    fn shoot(&mut self, by: u32, id: u32, edits: &Edits, mobs: &mut Mobs, from: DVec3, damage: f32) -> bool;
}

impl dyn Players + '_ {
    pub fn get(&self, id: u32) -> Option<&Player> {
        let mut found = None;
        self.each(&mut |i, p| {
            if i == id {
                found = Some(p);
            }
        });
        found
    }
}

/// 执行 [`Cmd::EditMobs`] 时给模组的东西。
pub struct MobsCx<'e, 'a> {
    /// 能写的世界，做完一次写回；读方块、照光也从这里读。
    pub edits: &'e mut Edits<'a>,
    pub mobs: &'e mut Mobs,
    /// 这个玩家的实体编号。
    pub id: u32,
    pub player: &'e Player,
    /// 别的玩家。
    pub others: &'e mut dyn Players,
    /// 做完写回物品栏。
    pub items: &'e mut PlayerItems,
    /// 骑着哪只生物。
    pub vehicle: Option<u32>,
    /// 这个玩家的视距（区块）。
    pub view_distance: i32,
    /// 某只生物在玩家画面上那一刻（`Mobs::tick_count`，带小数）的碰撞箱，见 [`Self::bbox_seen`]。
    pub past: &'e dyn Fn(u32, f64) -> Option<Aabb>,
    /// 做完接着执行的命令。
    pub cmds: Vec<Cmd>,
}

impl MobsCx<'_, '_> {
    /// 延迟补偿：联机的玩家说画面上是第 `seen` 刻时生物 `id` 在哪（最多倒回去的刻数由引擎定）。None = 按现在的算。
    pub fn bbox_seen(&self, id: u32, seen: f64) -> Option<Aabb> {
        (self.past)(id, seen)
    }
}

/// [`Cmd::EditMobs`] 里的那一步。按指针比。
#[derive(Clone)]
pub struct MobStep(Arc<dyn Fn(&mut MobsCx) + Send + Sync>);

impl MobStep {
    pub fn run(&self, cx: &mut MobsCx) {
        (self.0)(cx);
    }
}

impl std::fmt::Debug for MobStep {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("MobStep")
    }
}

impl PartialEq for MobStep {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Cmd {
    /// [`Cmd::EditMobs`]：执行时调 `f`。
    pub fn edit_mobs(f: impl Fn(&mut MobsCx) + Send + Sync + 'static) -> Cmd {
        Cmd::EditMobs(MobStep(Arc::new(f)))
    }
}

/// 世界每刻末尾给模组的东西（照 NeoForge `LevelTickEvent.Post`，只在服务端）。
pub struct LevelTick<'e, 'a> {
    pub edits: &'e mut Edits<'a>,
    pub mobs: &'e mut Mobs,
    /// 所有玩家。
    pub players: &'e mut dyn Players,
    /// 做完接着执行的命令，只能是动世界的。
    pub cmds: Vec<Cmd>,
}

impl LevelTick<'_, '_> {
    /// 走的是哪个维度（`Level.dimension()`）。
    pub fn dimension(&self) -> world::Identifier {
        self.edits.lv.dimension
    }
}

pub type LevelTickHandler = Box<dyn Fn(&mut LevelTick) + Send + Sync>;

impl Registrar<'_> {
    /// 世界走完一刻（方块、生物都走过了）以后调。世界停着（`tick freeze`）时不调。
    pub fn on_level_tick(&mut self, f: impl Fn(&mut LevelTick) + Send + Sync + 'static) {
        self.hooks.level_ticks.push(Box::new(f));
    }
}

impl super::Hooks {
    pub fn has_level_ticks(&self) -> bool {
        !self.level_ticks.is_empty()
    }

    /// 按登记的先后调一遍。
    pub fn fire_level_tick(&self, ev: &mut LevelTick) {
        for f in &self.level_ticks {
            f(ev);
        }
    }
}
