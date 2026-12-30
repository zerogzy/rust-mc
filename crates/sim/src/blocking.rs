//! 举着东西挡伤害：组件 `minecraft:blocks_attacks`，照 26.3 `BlocksAttacks`。

use crate::item::Stack;

/// 组件名。
pub const KEY: &str = "minecraft:blocks_attacks";

/// 最多举多少刻（`Item.getUseDuration`）。
pub const USE_DURATION: u32 = 72000;

/// 按住右键是举起来挡（`Item.getUseAnimation` 是 `BLOCK`）。能吃的先当吃的（`Item.use` 先看 `consumable`）。
pub fn raises(s: &Stack) -> bool {
    crate::vitals::food(s.name()).is_none() && crate::components::get(s, KEY).is_some()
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
    }
}
