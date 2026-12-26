//! 写在存档里的几样东西的样子：物品、FTB Essentials 的数据。读写存档、物品和存档里的样子互相换在 `client` 的 `save`。

use serde::{Deserialize, Serialize};
use std::time::Instant;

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

/// 一个能回去的地方。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Spot {
    pub name: String,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Kit {
    pub name: String,
    pub items: Vec<Item>,
    /// 秒；-1 = 只能领一次。
    pub cooldown: i64,
    pub auto: bool,
}

/// 存在世界里的：家、路径点、/back 的记录、开关、套件。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Ess {
    pub homes: Vec<Spot>,
    pub warps: Vec<Spot>,
    pub back: Vec<Spot>,
    pub god: bool,
    pub fly: bool,
    /// /speed 的百分比。
    pub speed: i32,
    pub kits: Vec<Kit>,
    /// 套件上次领的时间（Unix 秒，FTB 也是按现实时间算）。
    pub taken: Vec<(String, u64)>,
    /// 各种传送上次用的时候（back、home、spawn、rtp、warp）。不存。
    #[serde(skip)]
    pub last: [Option<Instant>; 5],
}

impl Ess {
    pub fn is_empty(&self) -> bool {
        let mut a = self.clone();
        a.last = Default::default();
        a == Ess::default()
    }
}

/// 物品和存档里的写法互换：（存、取）。
pub type Codec = (fn(sim::item::Slot) -> Option<Item>, fn(&Option<Item>) -> sim::item::Slot);

/// 只认名字、个数、磨损、tag、组件的换法；烟花、枪、染色这些带内容的由本地一侧的换法管（在 `client` 的 `save.rs`）。
pub const PLAIN: Codec = (
    |s| s.map(|s| Item { id: s.name().to_string(), count: s.count, damage: s.damage as u32, tag: s.tag, title: String::new(), firework: None, gun: String::new(), mat: String::new(), colors: None, tech: String::new(), components: sim::components::save(s.comps) }),
    |i| {
        let i = i.as_ref().filter(|i| i.count > 0)?;
        let mut s = sim::item::Stack::named(&i.id, i.count)?;
        (s.damage, s.tag, s.comps) = (i.damage as u16, i.tag, sim::components::load(&i.components));
        Some(s)
    },
);
