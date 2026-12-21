//! 食物农业模组（农夫乐事、玉米乐事、森罗物语厨房 / 烧烤 / 酒馆、屠宰工艺）的方块和物品
//! （data/food.bin，由 tools\食物导出\导出.py 生成）：接在家具后面，编号不动。
//! 外观在 assets/data/food.bin；做什么在 sim 里。

use crate::blocks::{Block, Box6, In, State};
use crate::pack::Placed;
use std::collections::HashMap;
use std::sync::OnceLock;

static DATA: &[u8] = include_bytes!("../data/food.bin");

/// 创造栏从第几页起（前面是原版 0..9、枪械 10、家具 11）。
pub const FIRST_TAB: usize = 12;

/// 方块和物品的名字：(名字, 中文, 英文)。
static NAMES: OnceLock<Vec<(&'static str, &'static str, &'static str)>> = OnceLock::new();
/// 各页签：(标题的键, 中文, 英文, 图标物品)。
static TABS: OnceLock<Vec<(&'static str, &'static str, &'static str, &'static str)>> = OnceLock::new();

pub fn names() -> &'static [(&'static str, &'static str, &'static str)] {
    crate::blocks::reg();
    NAMES.get().unwrap()
}

pub fn tabs() -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
    crate::blocks::reg();
    TABS.get().unwrap()
}

/// 引擎里单独画的模型（汤锅的汤面、蘸了油的厨房铲……），接在 alts 最后。
pub fn models() -> impl Iterator<Item = String> {
    include_str!("../data/food_models.txt").lines().map(String::from)
}

/// 调料瓶模型 tintindex i 烘成的记号色（0xBBGGRR，i 加在红、蓝上，左右对称）：SPICE_MARK + i × 0x010001。
pub const SPICE_MARK: u32 = 0x10FE10;

/// 单独画的模型在 visuals().alts 里的下标。
pub fn model_alt(name: &str) -> Option<usize> {
    static AT: OnceLock<usize> = OnceLock::new();
    let start = *AT.get_or_init(|| crate::visual::alt_models().len() - models().count() - crate::tech::models().count());
    models().position(|m| m.ends_with(name)).map(|i| start + i)
}

/// 食物模组自己的页签数（文件头里写着，注册表建好之前也能问）。
pub fn own_tab_count() -> usize {
    In::new(DATA).u8() as usize
}

/// 模组页签总数：食物模组的，后面接科技模组的。
pub fn tab_count() -> usize {
    own_tab_count() + crate::tech::tab_count()
}

/// 第 i 个模组页签（从 FIRST_TAB 数起）：(标题的键, 中文, 英文, 图标物品)。
pub fn mod_tab(i: usize) -> (&'static str, &'static str, &'static str, &'static str) {
    let n = own_tab_count();
    if i < n { tabs()[i] } else { crate::tech::tabs()[i - n] }
}

pub(crate) fn append(blocks: &mut Vec<Block>, states: &mut Vec<State>, shapes: &mut Vec<Vec<Box6>>, tags: &mut HashMap<&'static str, u16>) -> Vec<Placed> {
    let mut r = In::new(DATA);
    let tabs = (0..r.u8()).map(|_| (r.str(), r.str(), r.str(), r.str())).collect();
    let _ = TABS.set(tabs);
    let rest = r.rest();
    let (names, items) = crate::pack::append(rest, true, blocks, states, shapes, tags);
    let _ = NAMES.set(names);
    items
}
