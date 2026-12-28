//! 食物模组的方块里除了物品以外存的东西：灶上每格烤了几刻、厨锅要装在什么里……科技的机器不用它（`tech::Tech`）。

use crate::level::{BlockEntity, Kind};
use crate::place::*;
use glam::IVec3;
use serde::{Deserialize, Serialize};
use world::BlockId;

fn zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 大多数方块只用其中几项。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// 石磨转到几度（`f32::to_bits`）。
    #[serde(skip_serializing_if = "zero")]
    pub energy: u32,
    #[serde(skip_serializing_if = "zero")]
    pub timer: u16,
    /// 正在做的那一份：几刻了、一共几刻；这一刻在不在干活。
    #[serde(skip_serializing_if = "zero")]
    pub time: u16,
    #[serde(skip_serializing_if = "zero")]
    pub need: u16,
    #[serde(skip_serializing_if = "zero")]
    pub working: bool,
    /// 选中的配方 + 1，或者几个小开关。
    #[serde(skip_serializing_if = "zero")]
    pub recipe: u16,
    /// 炉灶每格烤了几刻、要几刻；厨锅这锅饭要装在什么里；砧板上插着的是刻木头的工具。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cooks: Vec<[u16; 2]>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vessel: String,
    #[serde(skip_serializing_if = "zero")]
    pub carved: bool,
}

/// 新放下的方块。
pub(crate) fn fresh(k: Kind) -> Option<Box<Home>> {
    (super::slots(k) > 0).then(Box::default)
}

/// 朝着这个方向的 yaw。
pub fn yaw(d: usize) -> f32 {
    match d {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    }
}

impl BlockEntity {
    pub fn home(&mut self) -> &mut Home {
        self.home.get_or_insert_with(Default::default)
    }
}

impl crate::level::Level {
    /// 这一格存的东西（没有就是空的）。
    pub fn home_at(&self, p: IVec3) -> &Home {
        static NONE: std::sync::LazyLock<Home> = std::sync::LazyLock::new(Home::default);
        self.entities.get(&p).and_then(|b| b.home.as_deref()).unwrap_or(&NONE)
    }
}

impl Edits<'_> {
    /// 柜门打开、关上。
    pub(crate) fn home_door(&mut self, p: IVec3, id: BlockId, open: bool) {
        self.set(p, withb(id, "open", open));
    }
}
