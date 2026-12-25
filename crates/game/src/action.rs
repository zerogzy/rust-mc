//! 玩家的动作：本地一侧交给权威一侧的东西。名字和字段照 26.3 `network/protocol/game` 的上行包（openspec 变更 game-crate D2）。
//!
//! 这一块只有交互；换快捷栏、容器和界面的以后再加。

use crate::interact::Look;
use glam::{DVec3, IVec3};
use sim::collide::BlockHit;

#[derive(Clone, Copy, Debug)]
pub enum Action {
    /// ServerboundPlayerActionPacket。放弃、松开时 `pos`、`direction` 不看。
    PlayerAction { action: PlayerAct, pos: IVec3, direction: IVec3 },
    /// ServerboundUseItemOnPacket：对着方块右键。一次右键一个动作，两只手都在里面处理。
    UseItemOn { hit: BlockHit },
    /// ServerboundUseItemPacket：什么也没指着时右键。
    UseItem,
    /// ServerboundInteractPacket：右键动物、展示框……，`location` = 指在哪一点。
    Interact { entity: Pointed, location: DVec3 },
    /// ServerboundAttackPacket
    Attack { entity: Pointed },
    /// ServerboundPunchPacket：左键挥空。
    Punch,
    /// ServerboundPickItemFromBlockPacket
    PickItemFromBlock { pos: IVec3 },
    /// ServerboundPickItemFromEntityPacket
    PickItemFromEntity { entity: Pointed },
    /// ServerboundPlayerInputPacket，变了才发。`carry` = 按着搬东西的键（Carry On 自己的包）；
    /// `look` = 镜头不在眼睛上时从哪看（Real Camera；舀水、遥控器这些从镜头射出去）。
    PlayerInput { shift: bool, carry: bool, look: Option<Look> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerAct {
    /// 按下左键：开始挖这一格。之后每刻接着挖，直到放弃。
    StartDestroyBlock,
    /// 按着没松，准星挪到了这一格（原版没有：它的客户端自己算进度，换格子时发放弃加开始）。
    MoveDestroyBlock,
    AbortDestroyBlock,
    /// 松开右键。
    ReleaseUseItem,
}

/// 准星指着的、不是方块的东西。展示框、盔甲架、绳结、奶桶在原版是实体，在引擎里不是，没有实体编号，各用各的。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointed {
    Mob(u32),
    Frame(usize),
    Stand(usize),
    Knot(IVec3),
    /// 牛肚子下面的桶。
    Pail(usize),
}

/// 动作处理完，本地一侧要知道的。以后走网络时由客户端预测或者等状态包。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// 隔几刻才能再右键；None = 没理这次右键（正挖着）。
    pub delay: Option<i32>,
    /// 左键一下就完事了，这一刻不接着挖。
    pub instant: bool,
    /// 挥空了，要等 10 刻才能再打（生存模式）。
    pub missed: bool,
    /// 指着的动物抱起来了、摞上去了，不在原地了。
    pub taken: bool,
}
