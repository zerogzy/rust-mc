//! 移植 Horizon 833aa39ae 的 crates/horizon-items/src/item_data/stack.rs（has_foil）和
//! crates/horizon-items/src/properties.rs（item_foil、foil）。改用这里合并过默认值和删除标志的组件。
//! 对照 26.3 ItemStack.hasFoil、Item.isFoil、CompassItem.isFoil。

use crate::{commands::nbt::Tag, components, item::Stack};

impl Stack {
    /// 显式关也优先于附魔。附魔书靠默认组件发光，储存的附魔本身不参与。
    pub fn has_foil(&self) -> bool {
        const KEY: &str = "minecraft:enchantment_glint_override";
        let patch = components::patch(self.comps());
        match patch.get(KEY) {
            // 26.3 NbtOps.getBooleanValue 对所有数字按 doubleValue 非零判断。
            Some(Some(value)) => {
                if let Some(on) = value.as_f64() { return on != 0.0; }
            }
            None => {
                if let Some(Tag::Byte(on)) = components::default_of(self.id, KEY) {
                    return on != 0;
                }
            }
            _ => {}
        }
        // 26.3 组件表中指南针没有默认磁石，所有物品的默认附魔都是空。只借用补丁，避免每帧复制附魔表。
        if self.name() == "compass" && matches!(patch.get("minecraft:lodestone_tracker"), Some(Some(_))) {
            return true;
        }
        matches!(patch.get("minecraft:enchantments"), Some(Some(Tag::Compound(c))) if !c.is_empty())
    }
}
