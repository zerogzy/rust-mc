//! 收到的物品堆，和跟着它们来的内容（openspec 变更 net-id-tables，design.md D2）。编码在 `server::stack`。
//! 哪一类包里带物品，就在那一类里调 [`Items::read`]，不自己解。

use protocol::CodecError;
use protocol::game::types::ItemStack;
use sim::backpack;
use sim::item::Slot;

/// 服务器的内容编号最大到多少。编号是服务器说的，不设上限会照着它要多少内存就分多少。
const MAX_PACKS: u32 = 1 << 20;

#[derive(Default)]
pub struct Items {
    /// 潜影盒这类里面的东西，照服务器的编号放（`Stack::tag` 减一是下标），没收到过的是空的。
    pub packs: Vec<Vec<Slot>>,
    /// 精妙背包的外观，照服务器的编号放。
    pub looks: Vec<backpack::Look>,
    /// 上次 [`Self::show`] 之后又收到了新的。
    fresh: bool,
}

impl Items {
    /// 读一个物品堆，跟着来的内容记下来。
    pub fn read(&mut self, i: &ItemStack) -> Result<Slot, CodecError> {
        let r = server::stack::read(i)?;
        if let Some((n, _)) = r.inside.iter().find(|(n, _)| *n > MAX_PACKS) {
            return Err(CodecError::new(format!("内容的编号 {n} 太大")));
        }
        for (n, items) in r.inside {
            let at = n as usize - 1;
            if self.packs.len() <= at {
                self.packs.resize(at + 1, Vec::new());
            }
            // 服务器的内容只增不改，同一个编号再来还是一样的
            if self.packs[at] != items {
                self.packs[at] = items;
                self.fresh = true;
            }
        }
        // 编号只有 20 位（`backpack::PACK_MASK`），不会照着它要太多内存
        if let Some(i) = r.stack.filter(|s| backpack::is_backpack(s.id)).and_then(|s| backpack::pack_index(s.tag)) {
            self.fresh |= backpack::set_look(&mut self.looks, i, r.look.unwrap_or_default());
        }
        Ok(r.stack)
    }

    /// 交给提示框和物品模型。只有联机时调：单人的界面直接照 `Level::packs` 抄。
    pub fn show(&mut self) {
        if std::mem::take(&mut self.fresh) {
            crate::gui::PACKS.write().unwrap().clone_from(&self.packs);
            crate::gui::show_looks(&self.looks);
        }
    }
}
