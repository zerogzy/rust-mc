//! 种田的事件（openspec 变更 farmers-dislikes-mod，design.md D4）。

use super::Cancel;
use crate::item::Stack;
use glam::IVec3;
use world::BlockId;

/// 对着方块用骨粉之前（NeoForge `BonemealEvent`）：玩家、发射器用的都算，肥沃土壤自己催的不算。
/// 取消 = 引擎不催；默认也不算用掉，[`Self::set_successful`] 之后算用掉（处理器自己用命令改方块）。
pub struct BonemealEvent {
    pub pos: IVec3,
    pub state: BlockId,
    pub cancel: bool,
    successful: bool,
}

impl BonemealEvent {
    pub(crate) fn new(pos: IVec3, state: BlockId) -> Self {
        Self { pos, state, cancel: false, successful: false }
    }

    /// `setSuccessful`：取消，并说算不算用掉。
    pub fn set_successful(&mut self, success: bool) {
        (self.cancel, self.successful) = (true, success);
    }

    /// `isSuccessful`：取消了的才有意义。
    pub fn is_successful(&self) -> bool {
        self.successful
    }
}

/// 耕地随机刻，干湿变化之前。NeoForge 没有这个事件（原模组用 mixin）。不能取消。
pub struct FarmlandRandomTick {
    /// 耕地在哪。
    pub pos: IVec3,
    pub state: BlockId,
}

/// 从堆满的堆肥桶里拿东西（右键、漏斗）时，出来的是什么。NeoForge 没有这个事件（原模组用 mixin）。不能取消。
pub struct ComposterExtract {
    pub pos: IVec3,
    /// 一开始是一个骨粉。
    pub result: Stack,
}

/// 钟响了：玩家右键敲的、红石敲的都发，在 [`crate::level::Event::Ring`] 之后（openspec 变更 vanilla-extra-workstations，
/// design.md D4）。NeoForge 没有这个事件（原版写在 `BellBlock.attemptToRing`、`BellBlockEntity.onHit` 里）。不能取消。
/// 只在服务端发，客户端预测时不发。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BellRing {
    /// 钟在哪。
    pub pos: IVec3,
    /// 往哪边晃（`sim::place` 的方向编号）。
    pub dir: usize,
    /// 玩家右键敲的；红石敲的是 false。
    pub by_player: bool,
}

impl Cancel for BonemealEvent {
    fn cancelled(&self) -> bool {
        self.cancel
    }
}
impl Cancel for FarmlandRandomTick {}
impl Cancel for ComposterExtract {}
impl Cancel for BellRing {}
