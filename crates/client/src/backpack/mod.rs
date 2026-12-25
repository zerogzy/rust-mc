//! 精妙背包（Sophisticated Backpacks）在客户端的部分：背包放在哪、怎么打开、界面。
//! 背包里的东西和升级卡的设置在 sim::backpack（Level::backpacks / Level::upgrades）。
//!
//! 模组作者 P3pp3rF1y，保留所有权利：只自己用，发布前必须拿到授权或换掉。

pub mod screen;
pub mod settings;
pub mod tabs;

pub use ::game::pack_work as work;
pub use ::game::pack_work::{Where, first};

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
