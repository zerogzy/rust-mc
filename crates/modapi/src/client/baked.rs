//! 单独烘焙的模型和贴图（openspec 变更 refurbished-furniture-mod，规格 mod-block-entity-render）。
//!
//! 照 NeoForge `ModelEvent.RegisterStandalone`：不属于哪个方块、物品的模型先登记，画的时候拿句柄要。原版的贴图随时能按路径取，
//! 这里世界里用的贴图要一起进贴图数组，所以也先登记。

use super::item_model::ItemModels;
use crate::Registrar;
use glam::Vec3;

/// 登记过的单独的模型（照 `StandaloneModelKey`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StandaloneModel(#[doc(hidden)] pub usize);

/// 登记过的世界里用的贴图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldTexture(#[doc(hidden)] pub &'static str);

/// 登记的贴图，去了重。
#[derive(Default)]
pub struct WorldTextures(Vec<&'static str>);

impl WorldTextures {
    pub fn names(&self) -> &[&'static str] {
        &self.0
    }
}

/// 世界里的一个四边形，四个角依次给。
#[derive(Clone, Copy, Debug)]
pub struct WorldQuad {
    pub corners: [Vec3; 4],
    /// 贴图坐标，一张图是 0 到 1，超出的重复；没有贴图时不看。
    pub uv: [[f32; 2]; 4],
    /// 没有的是单色。
    pub texture: Option<WorldTexture>,
    /// 乘到贴图上的红、绿、蓝、不透明度。
    pub color: [f32; 4],
    /// 没有的全亮，也不分明暗。
    pub light: Option<super::render::Light>,
    /// 进半透明那一遍。
    pub translucent: bool,
}

pub trait BakedRegistrar {
    /// 登记一个单独的模型，`model` 是完整 id（`ns:block/…`）。
    fn register_standalone_model(&mut self, model: &str) -> StandaloneModel;
    /// 登记一张世界里用的贴图，`texture` 是 `textures/` 后面那段，不带 `.png`（`ns:block/…`；原版的不带命名空间）。
    fn register_world_texture(&mut self, texture: &str) -> WorldTexture;
}

impl BakedRegistrar for Registrar<'_> {
    fn register_standalone_model(&mut self, model: &str) -> StandaloneModel {
        StandaloneModel(self.ext::<ItemModels>().add_name(model))
    }

    fn register_world_texture(&mut self, texture: &str) -> WorldTexture {
        let t = self.ext::<WorldTextures>();
        if let Some(n) = t.0.iter().find(|n| **n == texture) {
            return WorldTexture(n);
        }
        // 只在启动时登记，留到程序结束
        let n: &'static str = Box::leak(texture.to_owned().into_boxed_str());
        t.0.push(n);
        WorldTexture(n)
    }
}
