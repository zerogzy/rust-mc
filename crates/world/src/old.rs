//! 还写在引擎里的老模组装了哪些（openspec 变更 old-mods-off）。
//!
//! 用户 2026-12-26 定：搬出底层的东西默认不装。老模组的代码要一个个搬，搬完以前先由模组列表说了算：没装的，方块、物品、
//! 配方、创造栏页签、按键、界面都没有，引擎里那些代码碰不到自己的方块和物品，就不起作用。
//!
//! 启动时由 `modlist` 在碰注册表之前 [`choose`] 一次；没选过（单元测试、工具）时当作全装。

use crate::id::Identifier;
use std::collections::HashSet;
use std::sync::OnceLock;

/// 能选的老模组。搬走一个就从这里和 `modlist::old` 去掉一个。
///
/// `farmers_dislikes`（农夫琐事2）改的是原版的动物、庄稼、桶：没装时那些地方走原版的写法（openspec 变更 vanilla-livestock）。
///
/// `betteranimalmodels` 只换牛猪羊鸡狼狐猫的模型和贴图：没装时照原版画（openspec 变更 vanilla-animal-models）。
pub const ALL: &[&str] = &[
    "betteranimalmodels",
    "betteranimalsplus",
    "farmers_dislikes",
    "curios",
    "jei",
    "effortless",
    "pointblank",
    "refurbished_furniture",
    "farmersdelight",
    "corn_delight",
    "kaleidoscope_cookery",
    "kaleidoscope_grilling",
    "kaleidoscope_tavern",
    "butchercraft",
    "sophisticatedbackpacks",
    "warbornrenewed",
    "immersiveengineering",
    "immersivepetroleum",
    "mekanism",
    "mekanismgenerators",
    "cc_system_devices",
];

/// 几个食物模组共用一份数据和代码。
pub const FOOD: &[&str] = &["farmersdelight", "corn_delight", "kaleidoscope_cookery", "kaleidoscope_grilling", "kaleidoscope_tavern", "butchercraft"];
/// 几个科技模组也是。
pub const TECH: &[&str] = &["immersiveengineering", "immersivepetroleum", "mekanism", "mekanismgenerators", "cc_system_devices"];

static ON: OnceLock<HashSet<&'static str>> = OnceLock::new();

/// 只装 `ids` 里的老模组。只能选一次，要在碰注册表之前；选过而且不一样时报错。
pub fn choose(ids: &[&str]) -> Result<(), String> {
    let want: HashSet<&'static str> = ALL.iter().copied().filter(|m| ids.contains(m)).collect();
    if *ON.get_or_init(|| want.clone()) == want { Ok(()) } else { Err("装哪些老模组已经定了，不能再改".into()) }
}

/// 装没装 `id`。不归这里管的（原版的、已经搬成模组的）都算装了。
pub fn on(id: &str) -> bool {
    ON.get().is_none_or(|on| on.contains(id) || !ALL.contains(&id))
}

/// 这几个里装没装任何一个。
pub fn any(ids: &[&str]) -> bool {
    ids.iter().any(|id| on(id))
}

/// 是不是全装着。
pub fn all_on() -> bool {
    ALL.iter().all(|m| on(m))
}

/// 有这个完整 id 的方块、物品进不进注册表。
pub(crate) fn keeps(id: Identifier) -> bool {
    on(id.namespace())
}
