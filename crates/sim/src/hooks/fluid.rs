//! 模组登记流体（openspec 变更 mod-fluids，design.md D2）：`FluidType`、`BaseFlowingFluid`、`LiquidBlock`、`BucketItem`。
//!
//! 流体先登记，方块和桶登记时接到流体上（NeoForge 里是 `Supplier` 互相指）。出错时记下来由 `build` 报，返回的键不能用。

use super::{BlockKey, ItemKey, Registrar};
use world::blocks::{BlockProps, Builder, FluidKey, FluidProps, FluidTypeKey, FluidTypeProps, ItemProps};

impl Registrar<'_> {
    /// 登记流体类型 `<模组 id>:<path>`（`DeferredRegister<FluidType>`）。
    pub fn fluid_type(&mut self, path: &str, props: FluidTypeProps) -> FluidTypeKey {
        let Some(id) = self.own_id("流体类型", path) else { return FluidTypeKey::NONE };
        let r = self.content.get_or_insert_with(Builder::vanilla).fluid_type(id, props);
        self.or_report(r).unwrap_or(FluidTypeKey::NONE)
    }

    /// 登记一种流体：源 `<模组 id>:<source>` 和流动 `<模组 id>:<flowing>`（`BaseFlowingFluid.Source`、`Flowing`）。
    pub fn fluid(&mut self, source: &str, flowing: &str, ty: FluidTypeKey, props: FluidProps) -> FluidKey {
        let (Some(s), Some(f)) = (self.own_id("流体", source), self.own_id("流体", flowing)) else { return FluidKey::NONE };
        if ty == FluidTypeKey::NONE {
            return FluidKey::NONE; // 类型没登记成，错误已经记了
        }
        let r = self.content.get_or_insert_with(Builder::vanilla).fluid(s, f, ty, props);
        self.or_report(r).unwrap_or(FluidKey::NONE)
    }

    /// 登记流体方块（`LiquidBlock`）。一种流体最多一个。
    pub fn fluid_block(&mut self, path: &str, fluid: FluidKey, props: BlockProps) -> BlockKey {
        let Some(id) = self.own_id("方块", path) else { return BlockKey::NONE };
        if fluid == FluidKey::NONE {
            return BlockKey::NONE;
        }
        let b = self.content.get_or_insert_with(Builder::vanilla);
        let r = b.fluid_block(id, fluid, &props).map(|default| BlockKey { id, block: b.registry().state(default).block, default });
        self.or_report(r).unwrap_or(BlockKey::NONE)
    }

    /// 登记桶（`BucketItem`）：右键倒出来，空桶舀这种流体得到它。一种流体最多一个。
    pub fn bucket(&mut self, path: &str, fluid: FluidKey, props: ItemProps) -> ItemKey {
        let Some(id) = self.own_id("物品", path) else { return ItemKey::NONE };
        if fluid == FluidKey::NONE {
            return ItemKey::NONE;
        }
        let r = self.content.get_or_insert_with(Builder::vanilla).bucket(id, fluid, &props).map(|item| ItemKey { id, item });
        self.or_report(r).unwrap_or(ItemKey::NONE)
    }

    fn or_report<T>(&mut self, r: Result<T, String>) -> Option<T> {
        r.map_err(|e| self.errors.push(format!("模组 {}：{e}", self.mod_id))).ok()
    }
}
