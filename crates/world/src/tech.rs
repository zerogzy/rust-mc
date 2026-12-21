//! 科技模组（沉浸工程、沉浸原油、通用机械 + 发电机、ComputerCraft）的方块和物品
//! （data/tech.bin，由 tools\科技导出\导出.py 生成）：接在背包后面。页签接在食物模组的页签后面。
//! 外观在 assets/data/tech.bin；做什么在 sim 里。
//! 多方块机器多一个 part 属性（零件序号，data/tech_split.txt 里是各零件相对主方块的格子）。

use crate::blocks::{Block, Box6, In, State};
use crate::pack::Placed;
use std::collections::HashMap;
use std::sync::OnceLock;

static DATA: &[u8] = include_bytes!("../data/tech.bin");

static NAMES: OnceLock<Vec<(&'static str, &'static str, &'static str)>> = OnceLock::new();
static TABS: OnceLock<Vec<(&'static str, &'static str, &'static str, &'static str)>> = OnceLock::new();

pub fn names() -> &'static [(&'static str, &'static str, &'static str)] {
    crate::blocks::reg();
    NAMES.get().unwrap()
}

pub fn tabs() -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
    crate::blocks::reg();
    TABS.get().unwrap()
}

/// 页签数（文件头里写着，注册表建好之前也能问）。
pub fn tab_count() -> usize {
    In::new(DATA).u8() as usize
}

/// 第一个科技页签在总页签里的下标。
pub fn first_tab() -> usize {
    crate::food::FIRST_TAB + crate::food::own_tab_count()
}

/// 多方块的零件表：方块名 → 各零件相对主方块的格子（模型坐标，朝北）；镜像模型的零件表叫“方块名@m”。
pub fn split() -> &'static HashMap<&'static str, Vec<[i32; 3]>> {
    static S: OnceLock<HashMap<&'static str, Vec<[i32; 3]>>> = OnceLock::new();
    S.get_or_init(|| {
        include_str!("../data/tech_split.txt")
            .lines()
            .filter_map(|l| {
                let mut it = l.split(' ');
                let name = it.next()?;
                let parts = it.map(|p| {
                    let mut c = p.split(',').map(|v| v.parse().unwrap());
                    [c.next().unwrap(), c.next().unwrap(), c.next().unwrap()]
                });
                Some((name, parts.collect()))
            })
            .collect()
    })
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

/// 引擎里单独画的模型（货架上的箱子……），接在 alts 最后（食物模组的后面）。
pub fn models() -> impl Iterator<Item = &'static str> {
    include_str!("../data/tech_models.txt").lines()
}

/// 单独画的模型在 visuals().alts 里的下标（按全名找）。
pub fn model_alt(name: &str) -> Option<usize> {
    static AT: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    AT.get_or_init(|| {
        let start = crate::visual::alt_models().len() - models().count();
        models().enumerate().map(|(i, m)| (m, start + i)).collect()
    })
    .get(name)
    .copied()
}
