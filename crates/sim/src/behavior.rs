//! 模组方块的行为（openspec 变更 mod-registry，design.md D6）。
//!
//! 照 26.3 `BlockBehaviour` / `Block` 的同名方法（snake_case）。模组注册方块时给一个实现了 [`BlockBehaviour`] 的值，
//! 它的形状方法在建注册表时对每个状态调一次，结果写进形状表；冻结以后网格化、物理、光照只查表，不调模组代码。

use std::sync::OnceLock;
pub use world::blocks::{Box6, Shapes, StateView};

/// 方块行为。现在只有建表时用的三个形状方法（26.3 `getShape`、`getCollisionShape`、`getOcclusionShape`）。
pub trait BlockBehaviour: Send + Sync + 'static {
    /// 轮廓（选中框）。默认是整格。
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let _ = s;
        vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    }

    /// 碰撞形状，默认和轮廓一样（26.3 `getCollisionShape` 默认取 `getShape`；`noCollision` 的方块注册时另算成空）。
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape(s)
    }

    /// 遮挡形状，默认和轮廓一样（26.3 `getOcclusionShape` 默认取 `getShape`）。
    fn occlusion_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape(s)
    }
}

/// 什么也不做的行为：整格方块。
pub struct Plain;

impl BlockBehaviour for Plain {}

/// 把行为的三个形状方法合成一个状态的 [`Shapes`]。
pub fn shapes_of(b: &dyn BlockBehaviour, s: &StateView) -> Shapes {
    Shapes { outline: b.shape(s), collision: b.collision_shape(s), occlusion: b.occlusion_shape(s) }
}

/// 按方块下标的行为表，随注册表一起装（design.md D6）。原版和老模块的是 None。
static BEHAVIORS: OnceLock<Vec<Option<Box<dyn BlockBehaviour>>>> = OnceLock::new();

/// 装行为表，只能一次；`hooks::Built::install` 装好注册表以后调。
pub(crate) fn install(list: Vec<Option<Box<dyn BlockBehaviour>>>) -> Result<(), String> {
    BEHAVIORS.set(list).map_err(|_| "方块行为表已经冻结：已经装过一次，不能再装".to_string())
}

/// 方块下标 `block` 的行为；不是模组方块、或者还没装时是 None。
pub fn of(block: u16) -> Option<&'static dyn BlockBehaviour> {
    BEHAVIORS.get()?.get(block as usize)?.as_deref()
}
