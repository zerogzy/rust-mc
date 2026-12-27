//! 肉、皮毛、鹿角、蛋。

use modapi::{AIR, CreativeTab, FoodProps, ItemProps, Registrar};

/// (名字, 一格最多几个, 食物：营养、饱和系数、吃几秒)。
pub const ITEMS: &[(&str, u8, Option<(i32, f32, f32)>)] = &[
    ("venison_raw", 64, Some((4, 0.0, 1.6))),
    ("venison_cooked", 64, Some((8, 1.2, 1.6))),
    ("pheasant_raw", 64, Some((3, 0.0, 1.6))),
    ("pheasant_cooked", 64, Some((7, 1.2, 1.6))),
    ("turkey_leg_raw", 64, Some((2, 0.0, 0.8))),
    ("turkey_leg_cooked", 64, Some((4, 1.2, 0.8))),
    // 原件里整只火鸡是能切的方块，这里直接吃
    ("turkey_raw", 64, Some((3, 0.0, 1.6))),
    ("turkey_cooked", 64, Some((12, 1.2, 1.6))),
    ("antler", 64, None),
    // 扔出去能孵的蛋（`animals` 里的 `egg`）
    ("pheasant_egg", 16, None),
    ("turkey_egg", 16, None),
    ("bear_skin_brown", 64, None),
    ("bear_skin_black", 64, None),
    ("bear_skin_kermode", 64, None),
    ("wolf_pelt_snowy", 64, None),
    ("wolf_pelt_timber", 64, None),
    ("wolf_pelt_black", 64, None),
    ("wolf_pelt_arctic", 64, None),
    ("wolf_pelt_brown", 64, None),
    ("wolf_pelt_red", 64, None),
];

/// 注册物品和自己的创造模式物品页（引擎还不能往原版的食物、材料页里加，刷怪蛋在原版的刷怪蛋页）。
pub fn register(r: &mut Registrar) {
    let mut all = Vec::new();
    for &(name, stack, food) in ITEMS {
        let mut p = ItemProps::of().stacks_to(stack);
        if let Some((nutrition, saturation, seconds)) = food {
            p = p.food(FoodProps::of(nutrition, saturation)).consume_seconds(seconds);
        }
        all.push(r.item(name, p).item);
    }
    let icon = ITEMS.iter().position(|i| i.0 == "antler").map_or(AIR, |i| all[i]);
    r.creative_tab("betteranimalsplus", CreativeTab { title: "itemGroup.betteranimalsplus".into(), icon, items: all });
}
