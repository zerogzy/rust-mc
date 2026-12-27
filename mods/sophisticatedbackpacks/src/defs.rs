//! 背包、升级卡有哪些，模型叫什么，方块的外形。

use modapi::{BlockId, Box6, reg};

/// 本模组物品名的前缀。
pub const NS: &str = "sophisticatedbackpacks:";

/// 去掉 [`NS`] 的物品名。
pub fn short(id: BlockId) -> &'static str {
    let n = modapi::building::sim::item::name(id);
    n.strip_prefix(NS).unwrap_or(n)
}

/// 五档背包：(名字, 格子数, 升级格数)。下界合金背包不要。
pub const TIERS: [(&str, u16, u8); 5] = [("backpack", 27, 1), ("copper_backpack", 45, 1), ("iron_backpack", 54, 2), ("gold_backpack", 81, 3), ("diamond_backpack", 108, 5)];

/// 模型里扣子贴图的名字（和 TIERS 一一对应）。
pub const CLIPS: [&str; 5] = ["leather", "copper", "iron", "gold", "diamond"];

/// 升级卡（名字, 一格最多几个）。
pub const UPGRADES: &[(&str, u8)] = &[
    ("upgrade_base", 16),
    ("pickup_upgrade", 1),
    ("advanced_pickup_upgrade", 1),
    ("filter_upgrade", 1),
    ("advanced_filter_upgrade", 1),
    ("magnet_upgrade", 1),
    ("advanced_magnet_upgrade", 1),
    ("feeding_upgrade", 1),
    ("advanced_feeding_upgrade", 1),
    ("compacting_upgrade", 1),
    ("advanced_compacting_upgrade", 1),
    ("void_upgrade", 1),
    ("advanced_void_upgrade", 1),
    ("restock_upgrade", 1),
    ("advanced_restock_upgrade", 1),
    ("deposit_upgrade", 1),
    ("advanced_deposit_upgrade", 1),
    ("refill_upgrade", 1),
    ("advanced_refill_upgrade", 1),
    ("inception_upgrade", 1),
    ("everlasting_upgrade", 1),
    ("smelting_upgrade", 1),
    ("auto_smelting_upgrade", 1),
    ("crafting_upgrade", 1),
    ("stonecutter_upgrade", 1),
    ("anvil_upgrade", 1),
    ("stack_upgrade_starter_tier", 1),
    ("stack_upgrade_tier_1", 1),
    ("stack_upgrade_tier_2", 1),
    ("stack_upgrade_tier_3", 1),
    ("stack_upgrade_tier_4", 1),
    ("stack_upgrade_omega_tier", 1),
    ("stack_downgrade_tier_1", 1),
    ("stack_downgrade_tier_2", 1),
    ("stack_downgrade_tier_3", 1),
    ("stack_upgrade_starter_tier_to_tier_1_conversion", 1),
    ("stack_upgrade_starter_tier_to_tier_2_conversion", 1),
    ("stack_upgrade_starter_tier_to_tier_3_conversion", 1),
    ("stack_upgrade_starter_tier_to_tier_4_conversion", 1),
    ("stack_upgrade_tier_1_to_tier_2_conversion", 1),
    ("stack_upgrade_tier_1_to_tier_3_conversion", 1),
    ("stack_upgrade_tier_1_to_tier_4_conversion", 1),
    ("stack_upgrade_tier_2_to_tier_3_conversion", 1),
    ("stack_upgrade_tier_2_to_tier_4_conversion", 1),
    ("stack_upgrade_tier_3_to_tier_4_conversion", 1),
    ("tool_swapper_upgrade", 1),
    ("advanced_tool_swapper_upgrade", 1),
    ("tank_upgrade", 1),
];

/// 默认颜色（BackpackItem.DEFAULT_MAIN_COLOR / DEFAULT_ACCENT_COLOR）。
pub const MAIN: u32 = 0xCC613A;
pub const ACCENT: u32 = 0x622E1A;

/// 背包是第几档（不是背包 = None）。
pub fn tier(name: &str) -> Option<usize> {
    let name = name.strip_prefix(NS)?;
    TIERS.iter().position(|t| t.0 == name)
}

/// 拼好的模型名：档次、左边是储罐、右边是储罐、带不带背带（背在身上不画背带）。
pub fn model(tier: usize, left_tank: bool, right_tank: bool, straps: bool) -> String {
    let s = |t: bool| if t { 't' } else { 'p' };
    format!("sophisticatedbackpacks:block/{}_{}{}{}", CLIPS[tier], s(left_tank), s(right_tank), straps as u8)
}

/// 要额外烘的模型：5 档 × 左右 × 背带 = 40，外加两边储罐里的液体。
pub fn models() -> Vec<String> {
    let mut v = Vec::new();
    for t in 0..5 {
        for l in [false, true] {
            for r in [false, true] {
                for s in [true, false] {
                    v.push(model(t, l, r, s));
                }
            }
        }
    }
    for f in FLUIDS {
        v.push(f.into());
    }
    v
}

/// 储罐里液体的模型：左水、右水、左岩浆、右岩浆（接在 40 个背包模型后面）。
pub const FLUIDS: [&str; 4] = ["sophisticatedbackpacks:block/left_fluid", "sophisticatedbackpacks:block/right_fluid", "sophisticatedbackpacks:block/left_fluid_lava", "sophisticatedbackpacks:block/right_fluid_lava"];

/// 拼好的模型在 models() 里第几个。
pub fn model_index(tier: usize, left_tank: bool, right_tank: bool, straps: bool) -> usize {
    tier * 8 + (left_tank as usize) * 4 + (right_tank as usize) * 2 + (!straps) as usize
}

/// 朝北时的外形（BackpackShapeHelper：主体 + 前袋 + 两边侧袋，像素）。
const SHAPE: [[f32; 6]; 4] = [[3.0, 0.0, 4.5, 13.0, 14.5, 11.25], [4.0, 0.0, 2.75, 12.0, 6.0, 5.0], [12.0, 0.0, 5.5, 15.25, 11.0, 10.5], [0.75, 0.0, 5.5, 4.0, 11.0, 10.5]];

/// 绕方块中心转：朝北 = 模型原样，东 90、南 180、西 270（方块状态 y 旋转，顺时针看下去）。
fn turn(b: [f32; 6], facing: &str) -> Box6 {
    let k = match facing {
        "east" => 1,
        "south" => 2,
        "west" => 3,
        _ => 0,
    };
    let (mut x0, mut z0, mut x1, mut z1) = (b[0], b[2], b[3], b[5]);
    for _ in 0..k {
        // 绕 y 转 90°（模型 y 旋转）：(x, z) → (16 − z, x)
        (x0, z0, x1, z1) = (16.0 - z1, x0, 16.0 - z0, x1);
    }
    [x0, b[1], z0, x1, b[4], z1].map(|v| v / 16.0)
}

/// 朝着 `facing` 的外形。
pub fn shape(facing: &str) -> Vec<Box6> {
    SHAPE.iter().map(|&b| turn(b, facing)).collect()
}

/// 放在地上的朝哪边。
pub fn facing(state: BlockId) -> &'static str {
    reg().get(state, "facing").unwrap_or("north")
}

#[cfg(test)]
mod tests {
    #[test]
    fn turn_matches_model_rotation() {
        // 前袋在北边（z 小）；朝南时到了南边（z 大）
        let b = super::turn([4.0, 0.0, 2.75, 12.0, 6.0, 5.0], "south");
        assert!(b[2] > 0.5, "{b:?}");
        let e = super::turn([4.0, 0.0, 2.75, 12.0, 6.0, 5.0], "east");
        assert!(e[0] > 0.5, "朝东时前袋在东边：{e:?}");
    }
}
