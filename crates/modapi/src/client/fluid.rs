//! 流体的画面（openspec 变更 mod-fluids，design.md D6）。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`FluidModel`] | 26.3 `FluidModel.Unbaked(stillMaterial, flowingMaterial, overlayMaterial, tintSource)` |
//! | [`FluidModelsRegistrar::register_fluid_model`] | NeoForge `RegisterFluidModelsEvent.register` |
//!
//! 登记的东西放在事件总线的扩展槽里（[`FluidModels`]），客户端烘焙贴图时用 [`FluidModels::of`] 取。

use crate::{FluidKey, Hooks, Registrar};

/// 一种流体（源和流动共用）的贴图和颜色。贴图写完整 id（`mymod:block/oil_still` 对应 `assets/mymod/textures/block/oil_still.png`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FluidModel {
    /// 静止的，16×16。
    pub still: String,
    /// 流动的，32×32。
    pub flowing: String,
    /// 隔着玻璃、树叶看到的侧面；没有时和流动的一样。
    pub overlay: Option<String>,
    /// 乘在贴图上的颜色 0xRRGGBB；没有时不染。
    pub tint: Option<u32>,
}

impl FluidModel {
    pub fn new(still: &str, flowing: &str) -> Self {
        Self { still: still.to_owned(), flowing: flowing.to_owned(), overlay: None, tint: None }
    }

    pub fn overlay(mut self, texture: &str) -> Self {
        self.overlay = Some(texture.to_owned());
        self
    }

    pub fn tint(mut self, rgb: u32) -> Self {
        self.tint = Some(rgb & 0xFF_FFFF);
        self
    }
}

/// 登记的全部画面。
#[derive(Default)]
pub struct FluidModels(Vec<(FluidKey, FluidModel)>);

impl FluidModels {
    pub fn of(hooks: &Hooks) -> &FluidModels {
        static EMPTY: FluidModels = FluidModels(Vec::new());
        hooks.ext::<FluidModels>().unwrap_or(&EMPTY)
    }

    /// 编号 `kind` 的流体的画面；没登记是 None。
    pub fn get(&self, kind: u8) -> Option<&FluidModel> {
        self.0.iter().find(|(k, _)| k.kind == kind).map(|(_, m)| m)
    }
}

/// 给 [`Registrar`] 加上登记流体画面的方法（`use modapi::client::fluid::FluidModelsRegistrar;`）。
pub trait FluidModelsRegistrar {
    /// 同一种流体登记两次时启动失败，报错里含有流体的 id。
    fn register_fluid_model(&mut self, fluid: FluidKey, model: FluidModel);
}

impl FluidModelsRegistrar for Registrar<'_> {
    fn register_fluid_model(&mut self, fluid: FluidKey, model: FluidModel) {
        if fluid == FluidKey::NONE {
            return; // 流体没登记成，错误已经记了
        }
        let list = &mut self.ext::<FluidModels>().0;
        if list.iter().any(|(k, _)| k.kind == fluid.kind) {
            let m = self.mod_id();
            self.error(format!("模组 {m}：流体 {} 的画面已经登记过了", fluid.id));
        } else {
            list.push((fluid, model));
        }
    }
}
