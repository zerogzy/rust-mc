//! 开着的容器还能不能开着（openspec 变更 game-tick D4，`AbstractContainerMenu.stillValid`）：方块不对了、走远了，
//! 权威一侧这一刻就关掉，通知界面。原来由 `client` 的 `check_screen`、`check_menu` 每帧判断。

use crate::access::{EditWorld, edit};
use crate::menu::HERE;
use crate::{Game, Out};
use sim::level::{Kind, kind};
use sim::uses::Menu;

/// 离方块多远还能开着它的界面。
pub const REACH: f64 = 8.0;

impl Game {
    /// 开着的方块容器现在还开得住吗。自己的物品栏、指令开的随身界面一直算能，手上的工具箱要还在手上。
    pub fn menu_fits(&mut self, w: &mut impl EditWorld) -> bool {
        let Some(m) = self.menu.menu else { return true };
        if let Menu::Entity(id, _) = m {
            return self.mob_menu_fits(id);
        }
        let p = m.pos();
        if p == HERE {
            return true;
        }
        if sim::tech::toolbox::in_hand(p) {
            return self.toolbox_there();
        }
        let id = w.block(p.x, p.y, p.z);
        let k = kind(id);
        let ok = match m {
            Menu::Craft(_) => k == Kind::CraftingTable,
            Menu::Cutter(_) => k == Kind::Stonecutter,
            Menu::Anvil(_) => k == Kind::Anvil,
            Menu::Ender(_) => k == Kind::EnderChest,
            // 没有格子的多方块界面（无线电塔）
            _ if k == Kind::IeMultiblock => true,
            // 流体分拣器：没有格子
            _ if sim::tech::tk(id) == sim::tech::Tk::FluidSorter => true,
            // 大箱子两半都要在（`CompoundContainer.stillValid`）
            Menu::Chest(_, Some(b)) => sim::level::slot_count(id) > 0 && sim::level::slot_count(w.block(b.x, b.y, b.z)) > 0,
            _ => sim::level::slot_count(id) > 0,
        };
        // 规则现算的模组菜单另外问它自己（compat-bridge-3 design.md D5）
        ok && (p.as_dvec3() + 0.5).distance(self.player.pos) <= REACH && self.menu_still_valid(w)
    }

    /// 每刻的末尾：开不住了就关掉容器，通知界面；还开着的照世界重抄一份，服务端拿它比出这一刻变了什么
    /// （openspec 变更 net-inventory D1）。
    pub(crate) fn check_menu(&mut self, w: &mut impl EditWorld) {
        if !self.menu_fits(w) {
            self.close_container(w);
            self.out.push(Out::Close);
        } else if self.menu.menu.is_some() {
            let Self { menu, inv, lv, mobs, .. } = self;
            Self::look_at_mob(mobs, menu);
            edit(w, lv, |e| menu.refresh(e, inv));
        }
    }
}
