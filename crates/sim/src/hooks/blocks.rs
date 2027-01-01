//! 模组给底层的方块、物品登记的两种回调（openspec 变更 vanilla-extra-iron-golem，design.md D3、D4）。
//!
//! 照 26.3 `BlockBehaviour.onPlace`、`DispenserBlock.registerBehavior`；NeoForge 26.3 没有对应的登记。

use super::Registrar;
use crate::behavior::BlockCtx;
use crate::item::{Slot, Stack};
use glam::IVec3;
use world::BlockId;
use world::blocks::Registry;

/// 参数是新状态、位置、这一格原来的状态。
pub type OnPlaceFn = fn(&mut BlockCtx, BlockId, IVec3, BlockId);

/// 哪个发射器（`BlockSource`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockSource {
    pub pos: IVec3,
    /// 朝哪边（`sim::place` 的方向编号）。
    pub facing: usize,
}

impl BlockSource {
    /// 前面那一格。
    pub fn target(self) -> IVec3 {
        self.pos + crate::place::vec(self.facing)
    }
}

/// 给的是取出来的一个；返回换成什么（None = 用掉了），`Err` 是没用成，留在里面。
pub type DispenseFn = fn(&mut BlockCtx, BlockSource, Stack) -> Result<Slot, ()>;

/// 登记的，按名字；[`Pending::resolve`] 换成编号。
#[derive(Default)]
pub(super) struct Pending {
    placed: Vec<(&'static str, String, OnPlaceFn)>,
    dispense: Vec<(&'static str, String, DispenseFn)>,
}

/// 建好以后只读的。没有人登记时两个都是空的。
#[derive(Default)]
pub(crate) struct Table {
    /// 按方块下标。
    placed: Vec<Option<OnPlaceFn>>,
    dispense: Vec<(BlockId, DispenseFn)>,
}

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.placed.is_empty() && self.dispense.is_empty()
    }

    pub fn resolve(self, r: &Registry) -> Result<Table, String> {
        let mut t = Table::default();
        for (id, name, f) in self.placed {
            let state = r.default_of(&name).ok_or_else(|| format!("模组 {id} 登记方块被放上时的回调：没有方块 {name}"))?;
            t.placed.resize(r.blocks.len(), None);
            t.placed[r.state(state).block as usize] = Some(f);
        }
        for (id, name, f) in self.dispense {
            let item = r.item(&name).ok_or_else(|| format!("模组 {id} 登记发射器的用法：没有物品 {name}"))?;
            t.dispense.retain(|d| d.0 != item);
            t.dispense.push((item, f));
        }
        Ok(t)
    }
}

impl Table {
    pub fn has_placed(&self) -> bool {
        !self.placed.is_empty()
    }

    /// 方块下标是 `block` 的。
    pub fn placed(&self, block: u16) -> Option<OnPlaceFn> {
        self.placed.get(block as usize).copied().flatten()
    }

    pub fn dispense(&self, item: BlockId) -> Option<DispenseFn> {
        self.dispense.iter().find(|d| d.0 == item).map(|d| d.1)
    }
}

impl Registrar<'_> {
    /// 服务端这一格换成方块 `name`（完整 id，底层的方块）以后调 `f`，不管谁放的：写进格子以后、通知邻居之前。
    /// 只换了同一种方块的状态时不调。没有这种方块时启动失败；同一种方块后登记的说了算。
    pub fn on_place_block(&mut self, name: &str, f: OnPlaceFn) {
        self.block_calls.placed.push((self.mod_id, name.to_owned(), f));
    }

    /// 发射器怎么用物品 `name`（完整 id），盖过引擎自己的；投掷器不受影响。没有这种物品时启动失败。
    pub fn dispense_behavior(&mut self, name: &str, f: DispenseFn) {
        self.block_calls.dispense.push((self.mod_id, name.to_owned(), f));
    }
}
