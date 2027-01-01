//! 模组登记的数据种类：配方序列化器、战利品修改器（openspec 变更 mod-recipes-loot，design.md D1、D8）。
//! 存在事件总线的扩展槽里，`Built::install` 装进全局，建规则表时用。

use super::Hooks;
use std::sync::OnceLock;
use world::Identifier;

/// 模组登记的配方类型、序列化器和战利品修改器的种类。
#[derive(Clone, Default)]
pub struct DataTypes {
    pub(crate) types: Vec<Identifier>,
    pub(crate) serializers: Vec<(Identifier, crate::recipes::Parser)>,
    pub(crate) modifiers: Vec<(Identifier, crate::loot::ModifierParser)>,
    /// 官方 jar 里整个目录都当配方加载的（`data/minecraft/recipe/` 下的目录名）。
    pub(crate) official_recipes: Vec<String>,
    /// 打开了官方 jar 里的附魔（`Registrar::vanilla_enchantments`）：原有的方块要多读一份官方的战利品表。
    pub(crate) enchantments: bool,
}

static GLOBAL: OnceLock<DataTypes> = OnceLock::new();

impl Hooks {
    /// 这组模组登记的数据种类（`rules::build_with` 用）。
    pub fn data_types(&self) -> DataTypes {
        self.ext::<DataTypes>().cloned().unwrap_or_default()
    }
}

/// 装进全局，只能一次；`Built::install` 调。
pub(super) fn install(d: DataTypes) -> Result<(), String> {
    GLOBAL.set(d).map_err(|_| "配方和战利品的种类已经装过一次，冻结了".to_string())
}

/// 全局的；没装过时是空的。
pub(crate) fn installed() -> DataTypes {
    GLOBAL.get().cloned().unwrap_or_default()
}
