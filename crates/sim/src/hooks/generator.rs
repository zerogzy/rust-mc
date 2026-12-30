//! 模组登记区块生成器和世界预设（openspec 变更 vanilla-terrain，design.md D4）。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`Registrar::chunk_generator`] | `DeferredRegister.create(Registries.CHUNK_GENERATOR, …)` |
//! | [`Registrar::world_preset`] | 26.3 数据包的 `worldgen/world_preset/*.json`（这里在代码里登记，数据包的写法还不读） |
//! | [`Registrar::chunk_generator_alias`]、[`Registrar::world_preset_alias`] | NeoForge `DeferredRegister.addAlias` |

use super::Registrar;
use world::Identifier;
use world::generator::{GeneratorFactory, LevelStem, WorldPreset};

impl Registrar<'_> {
    /// 登记生成器类型 `<模组 id>:<path>`。同一个 id 登记两次由 `build` 报错，报错里含有这个 id。
    pub fn chunk_generator(&mut self, path: &str, factory: GeneratorFactory) {
        let Some(id) = self.own_id("生成器类型", path) else { return };
        if let Err(e) = self.generators.add_generator(id, factory) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }

    /// 登记世界预设 `<模组 id>:<path>`：新建世界时能选。`name` 是名字的翻译键，没有翻译的直接显示。
    /// 用的生成器可以是别的模组登记的；全部模组登记完还没有，由 `build` 报错。
    pub fn world_preset(&mut self, path: &str, name: &str, overworld: LevelStem) {
        self.world_preset_with(path, name, overworld, Vec::new());
    }

    /// 同 [`Self::world_preset`]，另带主世界以外的维度（[`WorldPreset::dimensions`]）。这些写错了，用它新建世界时才报错。
    pub fn world_preset_with(&mut self, path: &str, name: &str, overworld: LevelStem, dimensions: Vec<(Identifier, serde_json::Value)>) {
        let Some(id) = self.own_id("世界预设", path) else { return };
        if let Err(e) = self.generators.add_preset(WorldPreset { id, name: name.into(), overworld, dimensions }) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }

    /// 在 `minecraft:normal` 的世界里启用官方 jar 里的结构集，名字写全（`minecraft:villages`）。
    /// 引擎自己一个官方的都不启用；NeoForge 里它们一直开着，没有对应的登记（openspec 变更 vanilla-extra-villages，design.md D1）。
    /// 名字不合法由 `build` 报错；官方 jar 里没有的，建世界时写一条警告。
    pub fn enable_structure_sets(&mut self, ids: &[&str]) {
        for id in ids {
            match Identifier::parse(id) {
                Ok(id) => self.generators.enable_structure_set(id),
                Err(e) => self.errors.push(format!("模组 {}：结构集的名字 {id} 不对：{e}", self.mod_id)),
            }
        }
    }

    /// 给生成器类型登记别名（NeoForge `DeferredRegister.addAlias`）：以前叫 `from` 的现在叫 `to`，老世界照样打得开。
    /// 同一个 `from` 指向两个名字、绕成圈由 `build` 报错。
    pub fn chunk_generator_alias(&mut self, from: Identifier, to: Identifier) {
        if let Err(e) = self.generators.add_generator_alias(from, to) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }

    /// 给世界预设登记别名，同 [`Self::chunk_generator_alias`]。
    pub fn world_preset_alias(&mut self, from: Identifier, to: Identifier) {
        if let Err(e) = self.generators.add_preset_alias(from, to) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }
}
