//! 玩家的动作：本地一侧交给权威一侧的东西。名字和字段照 26.3 `network/protocol/game` 的上行包（openspec 变更 game-crate D2）。
//!
//! 容器和界面的（openspec 变更 menu-actions D2）：`ServerboundContainerClickPacket` 的 `stateId`、`changedSlots`、`carriedItem`
//! 是走网络以后对账用的，现在两半在一个进程里，不写。

use crate::interact::Look;
use crate::inventory::Slot;
use crate::menu::{ContainerInput, UiAct};
use glam::{DVec3, IVec3};
use sim::collide::BlockHit;
use sim::gamerules::{Difficulty, Rule};

#[derive(Clone, Debug)]
pub enum Action {
    /// ServerboundPlayerActionPacket。放弃、松开时 `pos`、`direction` 不看。
    PlayerAction { action: PlayerAct, pos: IVec3, direction: IVec3 },
    /// 联机的客户端自己算着进度挖，说到哪一步了（openspec 变更 prediction-blocks）。单人用上面那个。
    Dig { act: crate::interact::Dig, pos: IVec3, face: IVec3 },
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
    /// ServerboundPlayerInputPacket，变了才发。`keys` = 按住的键（原版 `Input` 的七个加 ParCool 的）；`aim` = 准星指着哪一格；
    /// `shift` = 算不算潜行（骑着、坐着时按潜行是下来，不算）；`carry` = 按着搬东西的键（Carry On 自己的包）；
    /// `look` = 镜头不在眼睛上时从哪看（Real Camera；舀水、遥控器这些从镜头射出去）。
    PlayerInput { keys: sim::player::Keys, aim: Option<IVec3>, shift: bool, carry: bool, look: Option<Look> },
    /// ServerboundContainerClickPacket。`slot_num` = 格子编号，-999 = 界面外面。编号和开着的对不上就不理，下面几个一样。
    ContainerClick { container_id: i32, slot_num: i16, button_num: u8, input: ContainerInput },
    /// ServerboundContainerClosePacket
    ContainerClose { container_id: i32 },
    /// ServerboundContainerButtonClickPacket：切石机选第几个配方、货架翻面。
    ContainerButtonClick { container_id: i32, button_id: i32 },
    /// ServerboundPlaceRecipePacket。`recipe` 见 [`crate::menu::recipe::by_id`]。
    PlaceRecipe { container_id: i32, recipe: u32, use_max_items: bool },
    /// ServerboundRenameItemPacket：铁砧起的名字（空的 = 不起名），木箱的名字也用它。
    RenameItem { name: String },
    /// ServerboundContainerSlotStateChangedPacket：合成器停用、启用一格。
    ContainerSlotStateChanged { slot_id: i32, container_id: i32, new_state: bool },
    /// ServerboundSetCreativeModeSlotPacket。`slot_num` 是自己物品栏的格子编号，负数 = 丢出去。
    SetCreativeModeSlot { slot_num: i16, item: Slot },
    /// ServerboundSetCarriedItemPacket：换到快捷栏第几格。
    SetCarriedItem { slot: i16 },
    /// ServerboundChangeDifficultyPacket：锁着时不理。
    ChangeDifficulty { difficulty: Difficulty },
    /// ServerboundLockDifficultyPacket
    LockDifficulty { locked: bool },
    /// ServerboundSetGameRulePacket：没有 2 级权限时不理。
    SetGameRules { entries: Vec<(Rule, i32)> },
    /// 枪（openspec 变更 game-mods D2）。原版没有，照 Point Blank 自己的包分。
    Gun(crate::guns::GunAct),
    /// 轻松建造点够了，做一批（Effortless 的 ServerboundPlayerBuildPacket，openspec 变更 game-mods D4）。结果在 [`crate::Game::built`]。
    Build(Box<crate::effortless::Build>),
    /// 撤销、重做一批；换掉方块的策略、工具留几点耐久按现在的设置。
    BuildHistory { redo: bool, strategy: crate::effortless::Strategy, reserved: u16, shift: bool },
    /// 还没有逐个设计包的老界面。
    Ui(UiAct),
}

impl Action {
    /// 容器和界面的动作（归 `menu` 管）。
    pub(crate) fn is_menu(&self) -> bool {
        use Action::*;
        matches!(self, ContainerClick { .. } | ContainerClose { .. } | ContainerButtonClick { .. } | PlaceRecipe { .. } | RenameItem { .. } | ContainerSlotStateChanged { .. } | SetCreativeModeSlot { .. } | SetCarriedItem { .. } | Ui(_))
            || matches!(self, PlayerAction { action: PlayerAct::DropItem | PlayerAct::DropAllItems | PlayerAct::SwapItemWithOffhand, .. })
    }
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
    /// 丢手上的：一个、一整组。
    DropItem,
    DropAllItems,
    /// 主副手交换。
    SwapItemWithOffhand,
}

/// 准星指着的、不是方块的东西。展示框、盔甲架、绳结、奶桶在原版是实体，在引擎里不是，没有实体编号，各用各的。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointed {
    Mob(u32),
    /// 别的玩家（实体编号）。
    Player(u32),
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
