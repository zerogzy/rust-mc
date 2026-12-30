//! 探险地图的 16 种物品（openspec 变更 vanilla-extra-maps）。
//!
//! 照抄原版 26.3 net/minecraft/world/item/Items.java 里 `filled_map` 后面的那几个 `MapItem`
//! 改动：写成本项目的登记。引擎按 `ItemProps::map` 认地图；指向哪里由战利品函数 `exploration_map` 写到物品上。
//! 原版不放进创造模式物品栏，这里也不放。

use modapi::{ItemKey, ItemProps, Registrar};

/// 次序照 `Items`。
const NAMES: [&str; 16] = [
    "ocean_monument_map",
    "woodland_mansion_map",
    "buried_trial_chambers_map",
    "jungle_pyramid_map",
    "swamp_hut_map",
    "desert_village_map",
    "plains_village_map",
    "savanna_village_map",
    "snowy_village_map",
    "taiga_village_map",
    "buried_treasure_map",
    "buried_ancient_city_map",
    "buried_mineshaft_map",
    "desert_pyramid_map",
    "abandoned_camp_map",
    "warm_ocean_ruins_map",
];

pub fn register(r: &mut Registrar) -> [ItemKey; 16] {
    NAMES.map(|n| r.item(n, ItemProps::of().map()))
}
