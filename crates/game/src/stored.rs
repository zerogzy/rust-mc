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

fn is_zero(v: &u32) -> bool {
    *v == 0
}
