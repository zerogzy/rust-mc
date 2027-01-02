//! 盾牌：物品、名字、用旗帜装饰。举起来挡伤害是引擎照组件 `blocks_attacks` 做的，不归这里。
//!
//! 照抄原版 26.3 net/minecraft/world/item/ShieldItem.java、Items.java 的 `SHIELD`、
//! world/item/crafting/ShieldDecorationRecipe.java
//! 改动：默认组件（`blocks_attacks`、`equippable`）引擎从原版导出的表里读，这里不重复写。

use crate::banner;
use modapi::components::{self, Patch, Tag};
use modapi::{HoverText, ItemBehaviour, ItemKey, ItemProps, Registrar, Slot, Stack};

/// 组件名。
pub const BASE_COLOR: &str = "minecraft:base_color";

struct ShieldItem;

impl ItemBehaviour for ShieldItem {
    fn name(&self, stack: &Stack) -> Option<String> {
        Some(format!("item.minecraft.shield.{}", banner::COLORS[base_color(stack)? as usize]))
    }

    fn append_hover_text(&self, stack: &Stack, t: &mut HoverText) {
        banner::hover_text(stack, t);
    }

    fn craft_special(&self, grid: &[Slot], _: usize) -> Slot {
        decorate(grid)
    }
}

/// 盾牌的底色，[`banner::COLORS`] 里第几个；没装饰过的没有。
pub fn base_color(s: &Stack) -> Option<u8> {
    banner::color_named(components::get(s, BASE_COLOR)?.as_str()?)
}

/// `ShieldDecorationRecipe`：一面旗帜加一面没有图案的盾牌，别的都不成。
fn decorate(grid: &[Slot]) -> Slot {
    let (mut target, mut flag) = (None, None);
    for s in grid.iter().flatten() {
        let seat = if banner::base_color(s).is_some() {
            &mut flag
        } else if s.name() == "shield" && banner::layers(s).is_empty() {
            &mut target
        } else {
            return None;
        };
        if seat.replace(s.clone()).is_some() {
            return None;
        }
    }
    let (target, flag): (Stack, Stack) = (target?, flag?);
    let mut out = target.with(1)?;
    banner::set_layers(&mut out, &banner::layers(&flag));
    let color = banner::COLORS[banner::base_color(&flag)? as usize];
    components::apply(&mut out, &Patch::from([(BASE_COLOR.to_string(), Some(Tag::String(color.into())))]));
    Some(out)
}

pub fn register(r: &mut Registrar) -> ItemKey {
    let shield = r.item("shield", ItemProps::of().durability(336));
    r.behave(shield, ShieldItem);
    // CreativeModeTabs：武器后面是盾牌和盔甲，再后面才是 TNT
    r.vanilla_tab_insert_before("combat", "minecraft:tnt", shield);
    shield
}
