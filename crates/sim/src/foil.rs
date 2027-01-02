//! 移植 Horizon 833aa39ae 的 crates/horizon-items/src/item_data/stack.rs（has_foil）和
//! crates/horizon-items/src/properties.rs（item_foil、foil）。改用这里合并过默认值和删除标志的组件。
//! 对照 26.3 ItemStack.hasFoil、Item.isFoil、CompassItem.isFoil。

use crate::{commands::nbt::Tag, components, item::Stack};

impl Stack {
    /// 显式关也优先于附魔。附魔书靠默认组件发光，储存的附魔本身不参与。
    pub fn has_foil(&self) -> bool {
        if let Some(Tag::Byte(on)) = components::get(self, "minecraft:enchantment_glint_override") {
            return on != 0;
        }
        if self.name() == "compass" && components::get(self, "minecraft:lodestone_tracker").is_some() {
            return true;
        }
        matches!(components::get(self, "minecraft:enchantments"), Some(Tag::Compound(c)) if !c.is_empty())
    }
}
