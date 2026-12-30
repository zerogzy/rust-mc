//! 模组在权威一侧自己做一批改动（openspec 变更 effortless-mod，design.md D4）：处理器交出 [`Cmd::Edit`]，执行到它时才拿得到
//! 能写的世界，处理器里的世界一直是只读的。

use super::Cmd;
use crate::item::{Slot, Stack};
use crate::place::Edits;
use crate::player::Player;
use std::sync::Arc;

/// 玩家身上的东西：0..36 是主栏，36 是副手（照 `Inventory` 的主栏加 `OFFHAND`）；盔甲、鼠标拿着的、模组格子另放
/// （sophisticatedbackpacks-mod design.md D4）。
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerItems {
    pub slots: [Slot; Self::LEN],
    /// 快捷栏选中第几格。
    pub selected: usize,
    /// 脚、腿、胸、头。
    pub armor: [Slot; 4],
    /// 界面里鼠标拿着的（`containerMenu.getCarried`）。
    pub carried: Slot,
    /// 模组给玩家加的格子。
    pub extra: super::ExtraSlots,
    /// 手被模组占着（[`super::Hands::busy`]），只读。
    pub hands_busy: bool,
}

impl PlayerItems {
    pub const LEN: usize = 37;
    pub const OFFHAND: usize = 36;

    pub fn new(main: &[Slot; 36], offhand: Slot, selected: usize) -> Self {
        let mut slots = [const { None }; Self::LEN];
        slots[..36].clone_from_slice(main);
        slots[Self::OFFHAND] = offhand;
        Self { slots, selected, armor: [const { None }; 4], carried: None, extra: Default::default(), hands_busy: false }
    }

    /// `Player.getProjectile`：先副手，再主手，再从第一格往后，第一叠 `supported` 的在哪一格。
    pub fn projectile(&self, supported: impl Fn(&Stack) -> bool) -> Option<usize> {
        [Self::OFFHAND, self.selected].into_iter().chain(0..36).find(|&i| self.slots.get(i).cloned().flatten().is_some_and(|s| supported(&s)))
    }

    /// 主手那一叠（`getSelectedItem`）。
    pub fn selected_stack(&self) -> Option<Stack> {
        self.slots[self.selected].clone()
    }
}

/// 执行 [`Cmd::Edit`] 时给模组的东西。
pub struct EditCx<'e, 'a> {
    /// 能写的世界，和引擎自己放、挖走同一条路；做完一次写回。
    pub edits: &'e mut Edits<'a>,
    pub player: &'e Player,
    /// 做完写回物品栏。
    pub items: &'e mut PlayerItems,
    /// 做完接着执行的命令。
    pub cmds: Vec<Cmd>,
}

/// [`Cmd::Edit`] 里的那一步。不能比较内容，照 [`super::MobSnap`] 按指针比。
#[derive(Clone)]
pub struct EditStep(Arc<dyn Fn(&mut EditCx) + Send + Sync>);

impl EditStep {
    pub fn run(&self, cx: &mut EditCx) {
        (self.0)(cx);
    }
}

impl std::fmt::Debug for EditStep {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("EditStep")
    }
}

impl<'a> EditCx<'_, 'a> {
    /// 当 `Level` 用（同方块行为拿到的那个）。
    pub fn level(&mut self) -> crate::behavior::BlockCtx<'_, 'a> {
        crate::behavior::BlockCtx { e: self.edits }
    }

    /// 在哪个维度（`Level.dimension()`）。
    pub fn dimension(&self) -> world::Identifier {
        self.edits.lv.dimension
    }
}

impl PartialEq for EditStep {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Cmd {
    /// [`Cmd::Edit`]：执行时调 `f`。
    pub fn edit(f: impl Fn(&mut EditCx) + Send + Sync + 'static) -> Cmd {
        Cmd::Edit(EditStep(Arc::new(f)))
    }
}
