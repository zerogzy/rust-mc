//! 模组方块文件的读法（家具、食物模组共用）：方块、状态、外形、物品、名字。

use crate::BlockId;
use crate::blocks::{Block, Box6, In, Prop, Push, State, WATERLOGGED};
use std::collections::HashMap;

pub(crate) struct Placed {
    pub name: &'static str,
    pub block: &'static str,
    pub max_stack: u8,
    pub durability: u16,
    /// 创造栏第几页（家具的文件里没有，0）。
    pub tab: u8,
}

/// 读一份模组方块文件（tools\家具导出、tools\食物导出 写的），接在已有方块后面。返回 (名字表, 物品)。
/// `more`：食物模组的文件，方块多随机偏移、引燃 / 烧毁几率，物品多创造栏页号。没装的老模组（[`crate::old`]）的跳过。
pub(crate) fn append(
    data: &'static [u8],
    more: bool,
    ids: &crate::legacy::Legacy,
    blocks: &mut Vec<Block>,
    states: &mut Vec<State>,
    shapes: &mut Vec<Vec<Box6>>,
    tags: &mut HashMap<&'static str, u16>,
) -> (Vec<(&'static str, &'static str, &'static str)>, Vec<Placed>) {
    let mut r = In::new(data);
    let mut names = Vec::new();
    let first = states.len();
    // 没装的：后面的方块可能照着它抄声音、手感，读完留着，不进表
    let mut gone: Vec<Block> = Vec::new();
    for _ in 0..r.u16() {
        let name = r.str();
        let keep = crate::old::keeps(crate::legacy::ident(&ids.blocks, name));
        let words = (name, r.str(), r.str());
        if keep {
            names.push(words);
        }
        let class = r.str();
        let like = r.str();
        let mut props: Vec<Prop> = (0..r.u8())
            .map(|_| {
                let name = r.str();
                // 个数写 0 = 后面跟 u16 个数（多方块零件多的超过 255）
                let n = match r.u8() {
                    0 => r.u16() as usize,
                    n => n as usize,
                };
                Prop { name, values: (0..n).map(|_| r.str()).collect(), stride: 1 }
            })
            .collect();
        let mut count: BlockId = 1;
        for p in props.iter_mut().rev() {
            p.stride = count;
            count *= p.values.len() as BlockId;
        }
        let like = blocks.iter().chain(&gone).find(|b| b.name == like).unwrap_or_else(|| panic!("没有 {like}")).clone();
        let (hardness, needs_tool, friction, speed, jump) = (r.f32(), r.u8() != 0, r.f32(), r.f32(), r.f32());
        let own = (0..r.u16())
            .map(|_| {
                let t = r.str();
                let n = tags.len() as u16;
                *tags.entry(t).or_insert(n)
            })
            .collect();
        let push = [Push::Normal, Push::PushOnly, Push::Pop, Push::Block, Push::Ignore][r.u8() as usize];
        let (instrument, resistance) = (r.str(), r.f32());
        let (offset, ignite, burn) = if more { (r.u8(), r.u8(), r.u8()) } else { (0, 0, 0) };
        let (at, base) = (blocks.len() as u16, states.len() as BlockId);
        for _ in 0..count {
            states.push(State {
                block: at,
                collision: r.u16(),
                outline: r.u16(),
                light: r.u8(),
                dampen: r.u8(),
                flags: r.u32(),
                fluid: if r.u8() != 0 { WATERLOGGED } else { 0 },
                liquid: 0,
                occ: std::array::from_fn(|_| r.u8()),
                sturdy: r.u32(),
                special: 0,
            });
        }
        let sounds = match name {
            "frying_pan" => ["furniture.block.frying_pan.break", "furniture.block.frying_pan.step", "furniture.block.frying_pan.place", "furniture.block.frying_pan.hit"],
            "plate" => ["block.decorated_pot.break", "block.decorated_pot.step", "block.decorated_pot.place", "block.decorated_pot.hit"],
            "television" | "computer" => ["block.lodestone.break", "block.lodestone.step", "block.lodestone.place", "block.lodestone.hit"],
            _ => like.sounds,
        };
        let (volume, pitch) = if name == "frying_pan" { (1.0, 1.0) } else { (like.volume, like.pitch) };
        if !keep {
            states.truncate(base as usize);
        }
        let to = if keep { &mut *blocks } else { &mut gone };
        to.push(Block {
            ident: crate::id::Identifier::AIR,
            name,
            class,
            props,
            base,
            count,
            hardness,
            needs_tool,
            friction,
            speed,
            jump,
            volume,
            pitch,
            sounds,
            offset,
            max_h: if offset > 0 { 0.25 } else { 0.0 },
            max_v: if offset == 2 { 0.2 } else { 0.0 },
            tags: own,
            push,
            instrument,
            ignite,
            burn,
            resistance,
        });
    }
    // 外形并进总表
    let map: Vec<u16> = (0..r.u16())
        .map(|_| {
            let s: Vec<Box6> = (0..r.u8()).map(|_| std::array::from_fn(|_| r.f32())).collect();
            shapes.iter().position(|o| *o == s).unwrap_or_else(|| {
                shapes.push(s);
                shapes.len() - 1
            }) as u16
        })
        .collect();
    for s in &mut states[first..] {
        (s.collision, s.outline) = (map[s.collision as usize], map[s.outline as usize]);
    }
    let items = (0..r.u16())
        .filter_map(|_| {
            let name = r.str();
            let n = (name, r.str(), r.str());
            let p = Placed { name, block: r.str(), max_stack: r.u8(), durability: r.u16(), tab: if more { r.u8() } else { 0 } };
            if !crate::old::keeps(crate::legacy::ident(&ids.items, name)) || gone.iter().any(|b| b.name == p.block) {
                return None;
            }
            if !names.iter().any(|o| o.0 == name) {
                names.push(n);
            }
            Some(p)
        })
        .collect();
    (names, items)
}

