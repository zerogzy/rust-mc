//! 对着一格方块打开的合成菜单（openspec 变更 vanilla-extra-cartography，design.md D1）。
//!
//! 照 26.3 `CartographyTableMenu`、`LoomMenu`、`GrindstoneMenu`（`ContainerLevelAccess` 的那几种）：原料放在菜单自己的格子里，
//! 出一个结果，关掉时原料还给玩家，方块不用带方块实体。和对着生物的菜单（[`crate::entity_menu`]）用同一套格子。
//!
//! 登记：[`crate::menu::MenuType::block_rule`]，右键里照旧调 [`BlockCtx::open_menu`]。规则只在权威一侧有，每个打开它的玩家一份。

use crate::behavior::BlockCtx;
use crate::entity_menu::MenuItems;
use crate::item::{Slot, Stack};
use crate::level::Level;
use crate::text::Text;
use glam::IVec3;

/// 一种菜单的规则。
pub trait BlockMenu: Send + Sync {
    /// 看一眼世界，把算结果要用的抄下来（比如地图格里那张地图放大到几级）：打开时、每刻末尾、每次点的前后都会叫，
    /// 多叫几次结果要一样。`inputs` 是原料格现在的东西。
    fn refresh(&mut self, _inputs: &[Slot], _lv: &Level) {}
    /// 原料格第 `input` 格收不收。`stack` 的数量总是 1，编号、附魔都在。
    fn may_place(&self, _input: usize, _stack: &Stack) -> bool {
        true
    }
    /// 现在的原料能出什么。
    fn result(&mut self, inputs: &[Slot]) -> Slot;
    /// 拿走了一份结果：用掉原料（结果格的 `onTake`）。一定要用掉点什么：Shift 点、Ctrl 加丢弃键会一直拿到出不来为止。
    fn take(&mut self, inputs: &mut [Slot]);
    /// 界面发来的按钮。`id` 是网络上来的，什么数都可能，用它当下标前先查。
    fn button(&mut self, _id: i32, _items: &mut MenuItems) {}
    /// 点完、按完以后，要对世界做的事（放声音）。`pos` 是对着的那一格。
    fn commit(&mut self, _c: &mut BlockCtx, _pos: IVec3) {}
    /// 界面的标题，打开时问一次；没有的照菜单类型的翻译键 `container.<命名空间>.<路径>`。
    fn title(&self) -> Option<Text> {
        None
    }
    /// 多发给开着它的客户端的数据；变了才发。
    fn extra(&self) -> Vec<u8> {
        Vec::new()
    }
}

impl std::fmt::Debug for dyn BlockMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockMenu")
    }
}

/// 怎么造一份规则。
pub type BlockMenuFn = fn() -> Box<dyn BlockMenu>;
