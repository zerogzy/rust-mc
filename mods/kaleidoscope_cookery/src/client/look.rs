//! 物品自己的样子跟着内容变：油壶、锅铲、菜谱、便当袋、蒸笼、面团、锅盖；茶壶图标下面的一条。

use modapi::client::GuiGraphics;
use modapi::client::item_decoration::ItemDecorationRegistrar;
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::{ItemKey, Registrar, Stack};

use crate::hand::packed;
use crate::table::NS;
use crate::{recipe_item, stove, teapot};

/// 几个模型里挑一个：平常的，和按住用着的。
struct Pick {
    models: &'static [&'static str],
    now: fn(&Stack) -> usize,
    using: Option<fn(u32) -> usize>,
}

fn only(model: usize) -> ItemLook {
    ItemLook { parts: vec![ModelPart::new(model, [0xFF_FFFF; 2])], ..ItemLook::default() }
}

impl ItemModel for Pick {
    fn models(&self) -> Vec<String> {
        self.models.iter().map(|m| format!("{NS}item/{m}")).collect()
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        only((self.now)(s))
    }

    fn look_using(&self, _: &Stack, ticks: u32) -> Option<ItemLook> {
        self.using.map(|f| only(f(ticks)))
    }
}

/// RawDoughItem 的 `pull`：用了几刻 / 10，过了 0.1、1、2、3 各换一张。
fn pulled(ticks: u32) -> usize {
    match ticks {
        0 => 0,
        1..10 => 1,
        10..20 => 2,
        20..30 => 3,
        _ => 4,
    }
}

const PICKS: [(&str, Pick); 7] = [
    ("oil_pot", Pick { models: &["pot_no_oil", "pot_has_oil"], now: |s| usize::from(stove::oil_of(s).0 > 0), using: None }),
    ("kitchen_shovel", Pick { models: &["kitchen_shovel_no_oil", "kitchen_shovel_has_oil"], now: |s| usize::from(stove::oily(s)), using: None }),
    ("recipe_item", Pick { models: &["recipe_item_no_recipe", "recipe_item_has_recipe"], now: |s| usize::from(recipe_item::record(s).is_some()), using: None }),
    ("transmutation_lunch_bag", Pick { models: &["transmutation_lunch_bag_no_items", "transmutation_lunch_bag_has_items"], now: |s| usize::from(packed(s)), using: None }),
    ("steamer", Pick { models: &["steamer_no_items", "steamer_has_items"], now: |s| usize::from(packed(s)), using: None }),
    ("raw_dough", Pick { models: &["raw_dough_0", "raw_dough_1", "raw_dough_2", "raw_dough_3", "raw_dough_4"], now: |_| 0, using: Some(pulled) }),
    ("stockpot_lid", Pick { models: &["stockpot_lid_normal", "stockpot_lid_using"], now: |_| 0, using: Some(|_| 1) }),
];

/// TeapotItem 的那一条：装着水是满的，装着茶按还剩几杯。
fn bar(s: &Stack) -> Option<(i32, u32)> {
    let f = teapot::filled(s);
    match f.tea {
        Some((_, n)) => Some(((13.0 * n as f32 / 12.0).round() as i32, 0x9D_F7FF)),
        None => match f.fluid {
            0 => None,
            1 => Some((13, 0x3F_76E4)),
            teapot::LAVA => Some((13, 0xFB_A800)),
            _ => Some((13, 0xFF_FFFF)),
        },
    }
}

pub fn register(r: &mut Registrar, items: &[(&'static str, ItemKey)]) {
    for (name, pick) in PICKS {
        let key = items.iter().find(|i| i.0 == name).unwrap_or_else(|| panic!("没有物品 {name}")).1;
        r.register_item_model(key, pick);
    }
    if let Some(key) = items.iter().find(|i| i.0 == "teapot") {
        r.register_item_decoration(key.1.item, |g: &mut dyn GuiGraphics, s, x, y| {
            if let Some((w, color)) = bar(s) {
                g.fill(x + 2, y + 13, x + 15, y + 15, 0xFF00_0000);
                g.fill(x + 2, y + 13, x + 2 + w, y + 14, 0xFF00_0000 | color);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用到的模型都在自带的资源里。
    #[test]
    fn 换的样子都有模型() {
        for (name, pick) in PICKS {
            for m in pick.models {
                assert!(crate::RESOURCES.iter().any(|f| f.0 == format!("assets/kaleidoscope_cookery/models/item/{m}.json")), "{name} 的模型 {m} 没有");
            }
        }
        assert_eq!([0, 1, 9, 10, 25, 30, 500].map(pulled), [0, 1, 1, 2, 3, 4, 4]);
    }
}
