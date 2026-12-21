//! 精妙背包（Sophisticated Backpacks）的方块和物品：方块接在家具后面（老编号不动）。
//! 外观在 assets/data/backpack.bin（tools\背包导出\导出.py）；背包里装的、升级做什么在 sim/src/backpack.rs 和 client/src/backpack。
//! 模组作者 P3pp3rF1y，保留所有权利：只自己用，发布前必须拿到授权或换掉。

use crate::BlockId;
use crate::blocks::{Block, Box6, Prop, Push, State, WATERLOGGED, flag};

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

/// 背包和升级卡在创造物品栏里放哪页（工具）。
pub const TAB: usize = 5;

/// 物品模型烘焙时 tintindex 0 / 1 用的记号色（烘好的四边形里存成 0xBBGGRR，这两个左右对称），画的时候换成背包的主色 / 边色。
pub const MAIN_MARK: u32 = 0x01FE01;
pub const ACCENT_MARK: u32 = 0x02FE02;

/// 默认颜色（BackpackItem.DEFAULT_MAIN_COLOR / DEFAULT_ACCENT_COLOR）。
pub const MAIN: u32 = 0xCC613A;
pub const ACCENT: u32 = 0x622E1A;

/// 背包是第几档（不是背包 = None）。
pub fn tier(name: &str) -> Option<usize> {
    TIERS.iter().position(|t| t.0 == name)
}

/// 拼好的模型名：档次、左边是储罐、右边是储罐、带不带背带（背在身上不画背带）。
pub fn model(tier: usize, left_tank: bool, right_tank: bool, straps: bool) -> String {
    let s = |t: bool| if t { 't' } else { 'p' };
    format!("block/sophisticated/{}_{}{}{}", CLIPS[tier], s(left_tank), s(right_tank), straps as u8)
}

/// 要额外烘的模型（visual::alt_models 接在后面）：5 档 × 左右 × 背带 = 40，外加两边储罐里的液体。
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
pub const FLUIDS: [&str; 4] = ["block/sophisticated/left_fluid", "block/sophisticated/right_fluid", "block/sophisticated/left_fluid_lava", "block/sophisticated/right_fluid_lava"];

/// 拼好的模型在 models() 里第几个。
pub fn model_index(tier: usize, left_tank: bool, right_tank: bool, straps: bool) -> usize {
    tier * 8 + (left_tank as usize) * 4 + (right_tank as usize) * 2 + (!straps) as usize
}

const FACING: &[&str] = &["north", "south", "west", "east"];
const BOOL: &[&str] = &["false", "true"];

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

pub(crate) fn append(blocks: &mut Vec<Block>, states: &mut Vec<State>, shapes: &mut Vec<Vec<Box6>>) {
    let like = blocks.iter().find(|b| b.name == "white_wool").expect("没有白色羊毛").clone();
    for (name, ..) in TIERS {
        let (at, base) = (blocks.len() as u16, states.len() as BlockId);
        // facing × waterlogged
        let props = vec![Prop { name: "facing", values: FACING.to_vec(), stride: 2 }, Prop { name: "waterlogged", values: BOOL.to_vec(), stride: 1 }];
        for k in 0..8u16 {
            let facing = FACING[(k / 2) as usize];
            let wet = k % 2 == 1;
            let boxes: Vec<Box6> = SHAPE.iter().map(|&b| turn(b, facing)).collect();
            let shape = shapes.iter().position(|s| *s == boxes).unwrap_or_else(|| {
                shapes.push(boxes);
                shapes.len() - 1
            }) as u16;
            states.push(State {
                block: at,
                collision: shape,
                outline: shape,
                light: 0,
                dampen: wet as u8,
                flags: flag::SKY_DOWN,
                fluid: if wet { WATERLOGGED } else { 0 },
                occ: [0; 6],
                sturdy: 0,
                special: 0,
            });
        }
        blocks.push(Block {
            name,
            class: "BackpackBlock>Block>BlockBehaviour",
            props,
            base,
            count: 8,
            hardness: 0.8,
            needs_tool: false,
            offset: 0,
            max_h: 0.0,
            max_v: 0.0,
            tags: Vec::new(),
            push: Push::Pop,
            ignite: 0,
            burn: 0,
            resistance: 0.8,
            ..like
        });
    }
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
