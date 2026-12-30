//! 举着东西挡伤害：组件 `minecraft:blocks_attacks`，照 26.3 `BlocksAttacks`。

use crate::item::Stack;

/// 组件名。
pub const KEY: &str = "minecraft:blocks_attacks";

/// 最多举多少刻（`Item.getUseDuration`）。
pub const USE_DURATION: u32 = 72000;

/// 按住右键是举起来挡（`Item.getUseAnimation` 是 `BLOCK`）。能吃的先吃，右键能穿的先穿（`Item.use` 的次序：`consumable`、
/// `equippable.swappable`、`blocks_attacks`）。
pub fn raises(s: &Stack) -> bool {
    crate::components::get(s, KEY).is_some() && crate::vitals::food(s.name()).is_none() && crate::components::get(s, "minecraft:consumable").is_none() && !crate::armor::swappable(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_carries_the_component() {
        let (plain, food) = (Stack::named("stick", 1).unwrap(), Stack::named("bread", 1).unwrap());
        let with = |s: Stack| Stack { comps: crate::components::load(r#"{"minecraft:blocks_attacks":{}}"#), ..s };
        assert!(!raises(&plain) && raises(&with(plain)));
        assert!(!raises(&food) && !raises(&with(food)), "能吃的还是吃");
        let also = |more: &str| Stack { comps: crate::components::load(&format!(r#"{{"minecraft:blocks_attacks":{{}},{more}}}"#)), ..plain };
        assert!(!raises(&also(r#""minecraft:consumable":{}"#)), "带 consumable 的也是吃");
        assert!(!raises(&also(r#""minecraft:equippable":{"slot":"head"}"#)), "能穿的先穿");
        assert!(raises(&also(r#""minecraft:equippable":{"slot":"offhand","swappable":false}"#)), "右键不能换的照样举");
    }
}
