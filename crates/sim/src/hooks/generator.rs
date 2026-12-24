//! 模组登记区块生成器和世界预设（openspec 变更 vanilla-terrain，design.md D4）。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`Registrar::chunk_generator`] | `DeferredRegister.create(Registries.CHUNK_GENERATOR, …)` |
//! | [`Registrar::world_preset`] | 26.3 数据包的 `worldgen/world_preset/*.json`（这里在代码里登记，数据包的写法还不读） |

use super::Registrar;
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
        let Some(id) = self.own_id("世界预设", path) else { return };
        if let Err(e) = self.generators.add_preset(WorldPreset { id, name: name.into(), overworld }) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }
}
