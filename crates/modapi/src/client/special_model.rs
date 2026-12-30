//! 按内容现拼的物品模型和叠了好几层颜色的贴图（openspec 变更 vanilla-extra-banners，design.md D3）。
//!
//! 照 26.3 `SpecialModelRenderer`：物品定义里 `minecraft:special` 的模型不是烘好的，画的时候由代码给。

use super::baked::WorldTexture;
use crate::{Hooks, ItemKey, Registrar, Stack};

/// 叠在底图上的一层：贴图（64×64）乘上颜色（0xRRGGBB）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TintedLayer {
    pub texture: WorldTexture,
    pub color: u32,
}

/// 一个四边形，坐标是模型的（一个角在原点，占 0 到 1），从外面看四个角逆时针。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpecialFace {
    pub corners: [[f32; 3]; 4],
    /// 一张图是 0 到 1。
    pub uv: [[f32; 2]; 4],
    /// 贴叠好的图；不然只贴底图。
    pub layered: bool,
}

/// 一叠物品画成什么。
#[derive(Clone, Debug, PartialEq)]
pub struct SpecialModel {
    pub faces: Vec<SpecialFace>,
    /// 底图，64×64。
    pub base: WorldTexture,
    pub layers: Vec<TintedLayer>,
}

type SubmitFn = Box<dyn Fn(&Stack) -> Option<SpecialModel> + Send + Sync>;

/// 登记的全部。
#[derive(Default)]
pub struct SpecialModels(Vec<(ItemKey, SubmitFn)>);

impl SpecialModels {
    pub fn of(hooks: &Hooks) -> Option<&Self> {
        hooks.ext::<Self>()
    }

    /// 这一叠登记过的样子；没登记、或者函数说照平常画时是 None。
    pub fn get(&self, s: &Stack) -> Option<SpecialModel> {
        self.0.iter().rev().find(|e| e.0.item == s.id).and_then(|e| e.1(s))
    }
}

/// 给 [`Registrar`] 加上登记的方法。
pub trait SpecialModelRegistrar {
    /// 物品 `item` 的四边形由 `f` 给，怎么摆照它原来的模型；返回 None 时照原来的画。同一种物品登记几次用最后一次的。
    fn register_special_model(&mut self, item: ItemKey, f: impl Fn(&Stack) -> Option<SpecialModel> + Send + Sync + 'static);
}

impl SpecialModelRegistrar for Registrar<'_> {
    fn register_special_model(&mut self, item: ItemKey, f: impl Fn(&Stack) -> Option<SpecialModel> + Send + Sync + 'static) {
        self.ext::<SpecialModels>().0.push((item, Box::new(f)));
    }
}
