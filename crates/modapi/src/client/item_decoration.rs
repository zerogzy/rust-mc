//! 物品图标上另外画的（openspec 变更 pointblank-mod，规格 mod-client-ui），照 NeoForge `RegisterItemDecorationsEvent`、`IItemDecorator`。

use super::GuiGraphics;
use crate::{BlockId, Hooks, Registrar, Stack};
use std::collections::HashMap;

/// 画在图标上面、耐久条下面；图标左上角在 (x, y)。
pub type ItemDecorator = Box<dyn Fn(&mut dyn GuiGraphics, &Stack, i32, i32) + Send + Sync>;

#[derive(Default)]
pub struct ItemDecorations(HashMap<BlockId, Vec<ItemDecorator>>);

impl ItemDecorations {
    pub fn of(hooks: &Hooks, id: BlockId) -> &[ItemDecorator] {
        hooks.ext::<Self>().and_then(|d| d.0.get(&id)).map_or(&[], |v| v)
    }
}

pub trait ItemDecorationRegistrar {
    /// 给物品 `item`（[`Stack::id`]）的图标加一层。
    fn register_item_decoration(&mut self, item: BlockId, f: impl Fn(&mut dyn GuiGraphics, &Stack, i32, i32) + Send + Sync + 'static);
}

impl ItemDecorationRegistrar for Registrar<'_> {
    fn register_item_decoration(&mut self, item: BlockId, f: impl Fn(&mut dyn GuiGraphics, &Stack, i32, i32) + Send + Sync + 'static) {
        self.ext::<ItemDecorations>().0.entry(item).or_default().push(Box::new(f));
    }
}
