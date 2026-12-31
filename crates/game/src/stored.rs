//! 物品写在存档里的样子。读写存档、物品和存档里的样子互相换在 `client` 的 `save`。

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub count: u8,
    /// 工具磨损。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub damage: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// 烟花的配方（编号每次开游戏都重排，所以存内容）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firework: Option<FireworkData>,
    /// 线圈拿着的那一头、电容带的电（sim::tech::ItemData 的 JSON）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tech: String,
    /// 别的组件（`sim::components::save`；编号每次开游戏都重排，所以存内容）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub components: String,
    /// 装着东西的（潜影盒……）：这一件用到的每份内容，第一份是它自己的。一样的只写一次；不一层套一层地写，
    /// `serde_json` 读到 128 层就报错（openspec 变更 item-data-ownership，design.md D4）。只有最外面的物品有。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inside: Vec<Vec<Option<Item>>>,
    /// `inside` 里面的物品又装着东西的：装着其中第几份，从 1 数起，只许是自己所在那份后面的。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub holds: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FireworkData {
    pub flight: u8,
    /// (形状, 颜色, 渐变成, 拖尾, 闪烁)
    pub bursts: Vec<(u8, Vec<u32>, Vec<u32>, bool, bool)>,
}

/// 除了名字和组件，这种物品还能带什么。网络上不是这种的带了就是坏包（openspec 变更 net-id-tables，design.md D1）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    /// 烟花、火药星的配方（`Stack::firework`）。
    Firework,
    /// 科技物品带的数据（`Stack::tech`）。
    Tech,
    /// 数值本身，或者世界里的第几份。
    Number,
}

pub fn kind(s: &sim::item::Stack) -> TagKind {
    let name = s.name();
    match name {
        "firework_rocket" | "firework_star" => TagKind::Firework,
        _ if sim::tech::has_data(name) => TagKind::Tech,
        _ => TagKind::Number,
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}
