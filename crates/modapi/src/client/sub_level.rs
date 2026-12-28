//! 会动的一块块方块（船、车这些方块搭的物体；openspec 变更 physics-structures-mod）。
//!
//! 原版和 NeoForge 没有对应的东西，名字照 Sable 的 `SubLevel`。模组管它们在哪、有哪些方块，引擎出网格、画、照明。

use crate::{BlockId, Registrar};
use glam::{DQuat, DVec3, IVec3, UVec3};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;
pub use world::Column;
pub use world::section::Section;

/// 一块的编号：下标（画的时候用，拆掉以后会给别的用）和第几代。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SubLevelId {
    pub index: u32,
    pub generation: u32,
}

/// 一块现在的样子。局部格子 p 在世界里是 `origin + rot·p`。
#[derive(Clone, Debug)]
pub struct SubLevel {
    pub id: SubLevelId,
    pub origin: DVec3,
    pub rot: DQuat,
    /// 局部格子的包围盒（含）。
    pub lo: IVec3,
    pub hi: IVec3,
    /// 方块、干格子改过几次；和上次取的不同时引擎重新 [`SubLevelSource::fetch`]。
    pub versions: (u32, u32),
    /// 旁边的水面（局部高度）；附近没有水是 −∞。
    pub water_level: f32,
}

/// 哪些格子里不画世界的水：0 = 有水，255 = 永远干，其余 = 水面低于 `base + code × scale` 时干。
#[derive(Clone)]
pub struct DryCells {
    pub lo: IVec3,
    pub dim: UVec3,
    pub base: f32,
    pub scale: f32,
    pub codes: Arc<Vec<u8>>,
}

/// 光照页：一个区段 20³ 格（外扩 2 格），两格一个 u32。
pub type LightPages = Vec<(IVec3, Vec<u32>)>;

/// 取来的方块。
pub struct SubLevelBlocks {
    pub id: SubLevelId,
    pub versions: (u32, u32),
    pub sections: Vec<(IVec3, Section)>,
    pub dry: Option<DryCells>,
}

/// 每帧给模组看的世界。
pub struct SubLevelFrame<'a> {
    /// 这一帧改过方块的区段。
    pub changed: &'a [[i32; 3]],
    /// 加载着的一列；没加载是 None。
    pub column: &'a dyn Fn(i32, i32) -> Option<Arc<Column>>,
    pub block: &'a dyn Fn(IVec3) -> Option<BlockId>,
    /// 视距（列）。
    pub view: i32,
    /// 最低、最高一层。
    pub ys: (i32, i32),
    /// 低于它就算掉出世界（`Entity.onBelowWorld`）。
    pub void: f64,
    /// 相机在哪一列。
    pub camera: (i32, i32),
    pub player: DVec3,
    /// 世界加载完了。
    pub loaded: bool,
}

pub trait SubLevelSource {
    /// 每帧一次。
    fn update(&mut self, level: &SubLevelFrame);
    /// 现在有哪些、`now` 时在哪。
    fn sub_levels(&self, now: Instant) -> Vec<SubLevel>;
    /// 取这几块的方块，可以在别的线程上取，取到了交给 `out`；已经没了的不用交。
    fn fetch(&mut self, want: Vec<(SubLevelId, (u32, u32))>, out: Sender<SubLevelBlocks>);
    /// 算光照，在后台线程上调。
    fn light(&self) -> fn(&[(IVec3, Section)]) -> LightPages;
    /// 每步花了多少毫秒（跑分用）。
    fn step_ms(&self) -> f32 {
        0.0
    }
    /// 可以开始跑分了：要摆的都摆好了。
    fn settled(&self) -> bool {
        true
    }
}

pub type SubLevelFactory = fn() -> Box<dyn SubLevelSource>;

/// 登记的来源，最多一个。进一个世界造一份，离开时丢掉。
#[derive(Default)]
pub struct SubLevelSources(pub Option<SubLevelFactory>);

pub trait SubLevelRegistrar {
    /// 登记来源；已经有了启动失败。
    fn register_sub_levels(&mut self, f: SubLevelFactory);
}

impl SubLevelRegistrar for Registrar<'_> {
    fn register_sub_levels(&mut self, f: SubLevelFactory) {
        if self.ext::<SubLevelSources>().0.is_some() {
            let m = self.mod_id();
            self.error(format!("模组 {m}：会动的方块已经有一个来源了"));
            return;
        }
        self.ext::<SubLevelSources>().0 = Some(f);
    }
}
