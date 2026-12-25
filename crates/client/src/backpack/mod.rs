//! 精妙背包（Sophisticated Backpacks）在客户端的部分：背包放在哪、怎么打开、界面。
//! 背包里的东西和升级卡的设置在 sim::backpack（Level::backpacks / Level::upgrades）。
//!
//! 模组作者 P3pp3rF1y，保留所有权利：只自己用，发布前必须拿到授权或换掉。

pub mod screen;
pub mod settings;
pub mod tabs;

pub use ::game::pack_work as work;
pub use ::game::pack_work::Where;

use crate::inventory::{Inventory, Slot};

/// 按 K 打开哪个（PlayerInventoryProvider 的顺序：饰品 → 盔甲 → 副手 → 物品栏）。
pub fn first(inv: &Inventory) -> Option<Where> {
    let is = |s: Slot| s.is_some_and(|s| sim::backpack::is_backpack(s.id));
    [Where::Back, Where::Chest, Where::Off].into_iter().find(|w| is(w.get(inv))).or_else(|| (0..36).map(Where::Main).find(|w| is(w.get(inv))))
}

/// 物品提示：通用的那些 + 背包 / 升级卡自己的说明（item.*.tooltip，灰色，可以多行）。
pub fn lines(g: &crate::gui::Gui, lv: &sim::level::Level, s: &crate::inventory::Stack) -> Vec<(String, u32)> {
    let mut l = crate::gui::screen::stack_lines(g, s);
    let id = s.id;
    if sim::backpack::is_backpack(id) || sim::backpack::upgrade_info(id).is_some() || s.name() == "upgrade_base" {
        let k = format!("item.minecraft.{}.tooltip", s.name());
        let t = g.tr(&k);
        if t != k {
            l.extend(t.split('\n').map(|x| (x.to_string(), 0xFFAA_AAAA)));
        }
    }
    let _ = lv;
    l
}

/// Alt + Z / X…：开关身上第一个背包第 k 个升级格里的卡（UpgradeTogglePayload）。返回提示的键和那张卡。
pub fn toggle(inv: &Inventory, lv: &mut sim::level::Level, k: usize) -> Option<(&'static str, crate::inventory::Stack)> {
    let s = first(inv)?.get(inv)?;
    let pack = sim::backpack::pack_index(s.tag).filter(|&i| i < lv.backpacks.len())?;
    let card = lv.backpacks[pack].upgrades.get(k).copied().flatten()?;
    let kind = sim::backpack::upgrade_info(card.id)?.kind;
    if !sim::backpack::Pack::can_disable(kind) {
        return None;
    }
    let u = sim::backpack::upgrade_index(card.tag).filter(|&u| u < lv.upgrades.len())?;
    let up = &mut lv.upgrades[u];
    up.off = !up.off;
    Some((if up.off { "gui.sophisticatedbackpacks.status.upgrade_switched_off" } else { "gui.sophisticatedbackpacks.status.upgrade_switched_on" }, card))
}
