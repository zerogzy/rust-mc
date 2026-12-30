//! 药水瓶和药箭的颜色。
//!
//! 照抄原版 26.3 net/minecraft/client/color/item/Potion.java；模型照官方 jar 的 assets/minecraft/items/{potion,splash_potion,lingering_potion,tipped_arrow}.json：
//! 第 0 层（瓶里、箭头）染药水的颜色，第 1 层（瓶身、箭杆）不染

use crate::potions::Items;
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::{PotionContents, Registrar, Stack, alchemy};

struct Tinted(&'static str);

impl ItemModel for Tinted {
    fn models(&self) -> Vec<String> {
        vec![format!("minecraft:item/{}", self.0)]
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        let color = PotionContents::of(s).map_or(alchemy::BASE_POTION_COLOR, PotionContents::color);
        ItemLook { parts: vec![ModelPart::new(0, [color, 0xFF_FFFF])], ..ItemLook::default() }
    }
}

pub fn register(r: &mut Registrar, items: &Items) {
    for (name, item) in items.named() {
        r.register_item_model(item, Tinted(name));
    }
}
