//! 物品写在存档里的样子。读写存档、物品和存档里的样子互相换在 `client` 的 `save`。

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub count: u8,
    /// 工具磨损、潜影盒装着的东西（packs 里的编号）。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub damage: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// 烟花的配方（编号每次开游戏都重排，所以存内容）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firework: Option<FireworkData>,
    /// 枪和配件的样子（装了什么、几发子弹）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gun: String,
    /// 门垫上的画（每格一位十六进制）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mat: String,
    /// 染过色的背包：(主色, 边色)（tag 只留背包内容的编号）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<[u32; 2]>,
    /// 线圈拿着的那一头、电容带的电（sim::tech::ItemData 的 JSON）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tech: String,
    /// 别的组件（`sim::components::save`；编号每次开游戏都重排，所以存内容）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub components: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FireworkData {
    pub flight: u8,
    /// (形状, 颜色, 渐变成, 拖尾, 闪烁)
    pub bursts: Vec<(u8, Vec<u32>, Vec<u32>, bool, bool)>,
}

/// 物品的 `tag` 指着哪张表。那些表的编号每次开游戏都重排，两个进程的也不一样，
/// 所以存档和网络都写内容；以后多一种，两边都照这里加（openspec 变更 net-id-tables，design.md D1）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    /// 烟花、火药星的配方（`sim::item::firework`）。
    Firework,
    /// 枪和配件的样子（`crate::guns::stack`）。
    Gun,
    /// 门垫上的画（`sim::furniture::mat_image`）。
    Mat,
    /// 科技物品带的数据（`sim::tech::item_data`）。
    Tech,
    /// 精妙背包：低 20 位是第几个背包，高 12 位是颜色的编号。
    Backpack,
    /// 数值本身，或者世界里的第几份。
    Number,
}

pub fn kind(s: &sim::item::Stack) -> TagKind {
    let name = s.name();
    match name {
        "firework_rocket" | "firework_star" => TagKind::Firework,
        _ if crate::guns::data::def(s.id).is_some() => TagKind::Gun,
        _ if name.ends_with("door_mat") => TagKind::Mat,
        _ if sim::backpack::is_backpack(s.id) => TagKind::Backpack,
        _ if sim::tech::has_data(name) => TagKind::Tech,
        _ => TagKind::Number,
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}
