//! 农夫琐事2 的方块（后面两个是枪械模组的工作台、打印机，模型由 client/src/guns 画）：接在枝干后面（编号从后往前都不动，老存档照用）。
//! 外观在 assets/data/farm.bin；做什么在 sim 的 farm.rs、ranch.rs、mob/farm.rs。

use crate::BlockId;
use crate::blocks::{Block, Box6, Prop, Push, State, WATERLOGGED, flag};
use std::collections::HashMap;

struct New {
    name: &'static str,
    class: &'static str,
    /// 声音、音色、踩上去的手感抄谁的。
    like: &'static str,
    props: &'static [(&'static str, &'static [&'static str])],
    hardness: f32,
    push: Push,
    /// 随机偏移：0 没有 1 XZ 2 XYZ。
    offset: u8,
    tags: &'static [&'static str],
    flags: u32,
    /// 有碰撞。
    solid: bool,
    /// 整格，六面都能贴东西。
    full: bool,
    /// 按属性给外形。
    shape: fn(&dyn Fn(&str) -> &'static str) -> Vec<[u8; 6]>,
}

const BOOL: &[&str] = &["false", "true"];
const FACING: &[&str] = &["north", "south", "west", "east"];
const FACING_SOUTH: &[&str] = &["south", "north", "west", "east"];

const ALL: [New; 10] = [
    New {
        name: "short_weeds", class: "WeedBlock>VegetationBlock>Block>BlockBehaviour", like: "short_grass", props: &[], hardness: 0.0, push: Push::Pop, offset: 2, tags: &["replaceable", "mineable/axe"],
        flags: flag::REPLACEABLE | flag::SKY_DOWN | flag::LIGHT_PERMEABLE | flag::LAVA_IGNITES, solid: false, full: false, shape: |_| vec![[0, 0, 0, 12, 13, 12]],
    },
    New {
        name: "fern_weeds", class: "WeedBlock>VegetationBlock>Block>BlockBehaviour", like: "short_grass", props: &[], hardness: 0.0, push: Push::Pop, offset: 2, tags: &["replaceable", "mineable/axe"],
        flags: flag::REPLACEABLE | flag::SKY_DOWN | flag::LIGHT_PERMEABLE | flag::LAVA_IGNITES, solid: false, full: false, shape: |_| vec![[0, 0, 0, 12, 13, 12]],
    },
    New {
        name: "dung_block", class: "DungBlock>VegetationBlock>Block>BlockBehaviour", like: "gravel", props: &[("waterlogged", BOOL), ("natural", BOOL)], hardness: 0.1, push: Push::Pop, offset: 2,
        tags: &["mineable/shovel"], flags: flag::SKY_DOWN, solid: false, full: false, shape: |_| vec![[3, 0, 3, 13, 5, 13]],
    },
    New {
        name: "trough", class: "TroughBlock>Block>BlockBehaviour", like: "oak_planks",
        props: &[("facing", FACING), ("level", &["0", "1", "2", "3", "4"]), ("feed_type", &["empty", "hay", "pig", "chicken"]), ("connection", &["single", "left", "right"])],
        hardness: 1.5, push: Push::Normal, offset: 0, tags: &["mineable/axe"], flags: flag::SKY_DOWN | flag::LAVA_IGNITES, solid: true, full: false,
        shape: |p| vec![if matches!(p("facing"), "north" | "south") { [1, 0, 4, 15, 4, 12] } else { [4, 0, 1, 12, 4, 15] }],
    },
    New {
        name: "chicken_cage", class: "ChickenCageBlock>BaseEntityBlock>Block>BlockBehaviour", like: "oak_planks", props: &[("occupied", BOOL), ("facing", FACING_SOUTH)], hardness: 0.0, push: Push::Block,
        offset: 0, tags: &["mineable/axe"], flags: flag::BLOCKS_MOTION | flag::COLLISION_FULL, solid: true, full: true, shape: |_| vec![[0, 0, 0, 16, 16, 16]],
    },
    New {
        name: "laid_chicken_egg", class: "LaidEggBlock>Block>BlockBehaviour", like: "white_wool", props: &[("hatch", &["0", "1", "2"]), ("eggs", &["1", "2", "3", "4"])], hardness: 0.1, push: Push::Pop, offset: 1,
        tags: &[], flags: flag::SKY_DOWN, solid: true, full: false, shape: |p| vec![if p("eggs") == "1" { [3, 0, 3, 12, 7, 12] } else { [0, 0, 0, 14, 7, 14] }],
    },
    New {
        name: "bee_feeder", class: "BeeFeederBlock>Block>BlockBehaviour", like: "oak_planks", props: &[("fill", &["0", "1", "2", "3"])], hardness: 0.5, push: Push::Normal, offset: 0,
        tags: &["mineable/axe"], flags: flag::BLOCKS_MOTION | flag::LAVA_IGNITES, solid: true, full: false, shape: |_| vec![[1, 0, 2, 15, 10, 14]],
    },
    New {
        name: "placed_bucket", class: "PlacedBucketBlock>Block>BlockBehaviour", like: "iron_block",
        props: &[("content", &["empty", "milk", "water", "lava", "powder_snow"]), ("level", &["0", "1", "2", "3"])],
        hardness: 0.3, push: Push::Block, offset: 0, tags: &[], flags: flag::SKY_DOWN, solid: false, full: false, shape: |_| vec![[5, 0, 5, 11, 4, 11], [4, 4, 4, 12, 8, 12]],
    },
    New {
        name: "workstation", class: "WorkstationBlock>BaseEntityBlock>Block>BlockBehaviour", like: "stone", props: &[("facing", FACING)], hardness: 2.0, push: Push::Block,
        offset: 0, tags: &["mineable/pickaxe"], flags: flag::BLOCKS_MOTION | flag::COLLISION_FULL, solid: true, full: true, shape: |_| vec![[0, 0, 0, 16, 16, 16]],
    },
    New {
        name: "printer", class: "PrinterBlock>BaseEntityBlock>Block>BlockBehaviour", like: "iron_block", props: &[("facing", FACING)], hardness: 1.0, push: Push::Block,
        offset: 0, tags: &["mineable/pickaxe"], flags: flag::BLOCKS_MOTION | flag::COLLISION_FULL, solid: true, full: true, shape: |_| vec![[0, 0, 0, 16, 16, 16]],
    },
];

/// 放下去是方块的物品：(方块名 = 物品名, 最大堆叠, 创造栏第几页)。
pub const PLACED: [(&str, u8, usize); 6] = [("dung_block", 64, 2), ("trough", 64, 3), ("chicken_cage", 1, 3), ("bee_feeder", 64, 3), ("workstation", 64, 10), ("printer", 64, 10)];

/// 新方块的名字：(方块, 中文, 英文)。
pub const NAMES: [(&str, &str, &str); 10] = [
    ("short_weeds", "矮生杂草", "Short Weeds"),
    ("fern_weeds", "蕨类杂草", "Fern Weeds"),
    ("dung_block", "动物粪便", "Dung"),
    ("trough", "饲料槽", "Trough"),
    ("chicken_cage", "鸡笼", "Chicken Cage"),
    ("laid_chicken_egg", "鸡蛋", "Chicken Egg"),
    ("bee_feeder", "蜂箱喂食器", "Bee Feeder"),
    ("placed_bucket", "桶", "Bucket"),
    ("workstation", "军火商工作台", "Arms Dealer Workstation"),
    ("printer", "武器打印机", "Weapon Printer"),
];

pub(crate) fn append(blocks: &mut Vec<Block>, states: &mut Vec<State>, shapes: &mut Vec<Vec<Box6>>, tags: &HashMap<&'static str, u16>) {
    // 枪械的两个工作台跟着枪械走，其余跟着农夫琐事2
    for n in ALL.into_iter().filter(|n| crate::old::on(if matches!(n.name, "workstation" | "printer") { "pointblank" } else { "farmers_dislikes" })) {
        let like = blocks.iter().find(|b| b.name == n.like).unwrap_or_else(|| panic!("没有 {}", n.like)).clone();
        let (at, base) = (blocks.len() as u16, states.len() as BlockId);
        let mut count: BlockId = 1;
        let mut props: Vec<Prop> = Vec::new();
        for (name, values) in n.props.iter().rev() {
            props.push(Prop { name, values: values.to_vec(), stride: count });
            count *= values.len() as BlockId;
        }
        props.reverse();
        for k in 0..count {
            let get = |name: &str| props.iter().find(|p| p.name == name).map_or("", |p| p.values[(k / p.stride) as usize % p.values.len()]);
            let boxes: Vec<Box6> = (n.shape)(&get).iter().map(|b| b.map(|v| v as f32 / 16.0)).collect();
            let mut find = |b: Vec<Box6>| {
                shapes.iter().position(|s| *s == b).unwrap_or_else(|| {
                    shapes.push(b);
                    shapes.len() - 1
                }) as u16
            };
            let outline = find(boxes.clone());
            let collision = if n.solid { outline } else { find(Vec::new()) };
            let wet = get("waterlogged") == "true";
            states.push(State {
                block: at,
                collision,
                outline,
                light: 0,
                dampen: (n.full || wet) as u8,
                flags: n.flags,
                fluid: if wet { WATERLOGGED } else { 0 },
                liquid: 0,
                occ: [0; 6],
                sturdy: if n.full { 0x3ffff } else { 0 },
                special: 0,
            });
        }
        let own = n.tags.iter().filter_map(|t| tags.get(t).copied()).collect();
        let grass = n.like == "short_grass";
        blocks.push(Block {
            ident: crate::id::Identifier::AIR,
            name: n.name,
            class: n.class,
            props,
            base,
            count,
            hardness: n.hardness,
            needs_tool: false,
            offset: n.offset,
            max_h: if n.offset > 0 { 0.25 } else { 0.0 },
            max_v: if n.offset == 2 { 0.2 } else { 0.0 },
            tags: own,
            push: n.push,
            ignite: if grass { like.ignite } else { 0 },
            burn: if grass { like.burn } else { 0 },
            resistance: n.hardness,
            ..like
        });
    }
}
