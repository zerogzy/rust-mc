//! 枪械模组的两个方块：工作台、打印机，模型由 client/src/guns 画。接在枝干后面。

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

const FACING: &[&str] = &["north", "south", "west", "east"];

const ALL: [New; 2] = [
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
pub const PLACED: [(&str, u8, usize); 2] = [("workstation", 64, 10), ("printer", 64, 10)];

/// 新方块的名字：(方块, 中文, 英文)。
pub const NAMES: [(&str, &str, &str); 2] = [
    ("workstation", "军火商工作台", "Arms Dealer Workstation"),
    ("printer", "武器打印机", "Weapon Printer"),
];

pub(crate) fn append(blocks: &mut Vec<Block>, states: &mut Vec<State>, shapes: &mut Vec<Vec<Box6>>, tags: &HashMap<&'static str, u16>) {
    for n in ALL.into_iter().filter(|_| crate::old::on("pointblank")) {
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
