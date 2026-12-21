//! 重制版家具模组的方块和物品（data/furniture.bin，由 tools\家具导出\导出.py 生成）：接在农夫琐事的方块后面，编号不动。
//! 外观在 assets/data/furniture.bin；做什么在 sim 的 furniture 目录。

use crate::blocks::{Block, Box6, Item, State};
use crate::pack::Placed;
use std::collections::HashMap;
use std::sync::OnceLock;

static DATA: &[u8] = include_bytes!("../data/furniture.bin");

/// 创造栏第几页。
pub const TAB: usize = 11;

/// 方块和物品的名字：(名字, 中文, 英文)。
static NAMES: OnceLock<Vec<(&'static str, &'static str, &'static str)>> = OnceLock::new();

pub fn names() -> &'static [(&'static str, &'static str, &'static str)] {
    crate::blocks::reg();
    NAMES.get().unwrap()
}

/// 木头的种类（吊扇叶片按这个顺序）。
pub const WOODS: [&str; 9] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak"];

/// 单独画的模型：每种木头浅色、深色吊扇的叶片。
pub fn models() -> impl Iterator<Item = String> {
    WOODS.iter().flat_map(|w| ["light", "dark"].map(|c| format!("furniture/extra/{w}_{c}_ceiling_fan_blade")))
}

pub(crate) fn append(blocks: &mut Vec<Block>, states: &mut Vec<State>, shapes: &mut Vec<Vec<Box6>>, tags: &mut HashMap<&'static str, u16>) -> Vec<Placed> {
    let (names, items) = crate::pack::append(DATA, false, blocks, states, shapes, tags);
    let _ = NAMES.set(names);
    items
}

/// 冰柜挖下来、中键拿到的都是冰箱。
pub(crate) fn item_of(block: &str, items: &[Item]) -> Option<usize> {
    let n = block.replace("_fridge", "_freezer");
    (n != block).then(|| items.iter().position(|i| i.name == block)).flatten()
}
