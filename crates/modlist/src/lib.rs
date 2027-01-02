//! 全部模组静态连在一起的列表，只给测试用（openspec 变更 mod-dll，design.md D5）。游戏从模组目录装 dll（`modload`），不依赖这个 crate。
//!
//! 顺序要和 [`modload::KNOWN`] 一样；加一个模组，两边各加一行。

use modapi::plugin::Plugin;
use modapi::{Env, Hooks, ModDef};
pub use modload::{PORTS, parse_mods, port_of};
use std::sync::LazyLock;

/// `old::` 开头的是还写在引擎里的（[`old`]）。
pub use modload::old;

pub static ALL: &[&ModDef] = &[
    &curios::MOD,
    &old::IMMERSIVEENGINEERING, &old::IMMERSIVEPETROLEUM, &old::MEKANISM, &old::MEKANISMGENERATORS,
    &incontrol::MOD, &mcwwindows::MOD, &ls_spooky_foods::MOD, &mcwfurnitures::MOD, &appleskin::MOD, &mousetweaks::MOD, &waddles::MOD, &carryon::MOD, &trees::MOD, &real_earth::MOD, &passablefoliage::MOD, &betterdays::MOD, &ftbessentials::MOD, &polymorph::MOD, &realcamera::MOD, &parcool::MOD, &diorama::MOD,
    &betteranimalmodels::MOD, &jei::MOD, &betteranimalsplus::MOD, &effortless::MOD, &farmers_dislikes::MOD, &sophisticatedbackpacks::MOD, &warbornrenewed::MOD, &pointblank::MOD, &refurbished_furniture::MOD, &butchercraft::MOD, &kaleidoscope_tavern::MOD, &kaleidoscope_cookery::MOD, &kaleidoscope_grilling::MOD, &farmersdelight::MOD, &corn_delight::MOD, &physics_structures::MOD, &cc_system_devices::MOD, &vanilla_extra::MOD,
    &create::MOD,
];

/// 从底层搬出来的模组，和 [`PORTS`] 一样默认不装；不装时就是原版（`docs/总纲/计划.md`「原则」，用户 2026-12-26 定）。
/// 还写在引擎里的（`world::old::ALL`）也一样，见 [`optional`]。
pub static OPTIONAL: &[&str] = &["real_earth", "passablefoliage", "betterdays", "ftbessentials", "polymorph", "realcamera", "parcool", "diorama", "trees", "betteranimalmodels", "jei", "curios", "betteranimalsplus", "effortless", "farmers_dislikes", "sophisticatedbackpacks", "warbornrenewed", "pointblank", "refurbished_furniture", "butchercraft", "kaleidoscope_tavern", "kaleidoscope_cookery", "kaleidoscope_grilling", "farmersdelight", "corn_delight", "physics_structures", "cc_system_devices", "vanilla_extra", "create"];

/// `id` 是不是默认不装的。
pub fn optional(id: &str) -> bool {
    PORTS.contains(&id) || OPTIONAL.contains(&id) || world::old::ALL.contains(&id)
}

/// 模组自带的资源（openspec 变更 polymorph-mod，design.md D1），装 jar 表时加进去（`modjar::Jars::add_bundled`）。没有的是 `None`。
pub fn resources(id: &str) -> Option<&'static [(&'static str, &'static [u8])]> {
    match id {
        "polymorph" => Some(polymorph::RESOURCES),
        "realcamera" => Some(realcamera::RESOURCES),
        "parcool" => Some(parcool::RESOURCES),
        "diorama" => Some(diorama::RESOURCES),
        "betteranimalmodels" => Some(betteranimalmodels::RESOURCES),
        "jei" => Some(jei::RESOURCES),
        "curios" => Some(curios::RESOURCES),
        "betteranimalsplus" => Some(betteranimalsplus::RESOURCES),
        "effortless" => Some(effortless::RESOURCES),
        "warbornrenewed" => Some(warbornrenewed::RESOURCES),
        "pointblank" => Some(pointblank::RESOURCES),
        "refurbished_furniture" => Some(refurbished_furniture::RESOURCES),
        "butchercraft" => Some(butchercraft::RESOURCES),
        "kaleidoscope_tavern" => Some(kaleidoscope_tavern::RESOURCES),
        "kaleidoscope_cookery" => Some(kaleidoscope_cookery::RESOURCES),
        "kaleidoscope_grilling" => Some(kaleidoscope_grilling::RESOURCES),
        "farmersdelight" => Some(farmersdelight::RESOURCES),
        "corn_delight" => Some(corn_delight::RESOURCES),
        "cc_system_devices" => Some(cc_system_devices::RESOURCES),
        "farmers_dislikes" => Some(farmers_dislikes::RESOURCES),
        "sophisticatedbackpacks" => Some(sophisticatedbackpacks::RESOURCES),
        _ => None,
    }
}

/// 这个测试程序里的 `modload::load` 从这份列表里拿模组。要在装模组之前调，调几次都行。
pub fn link() {
    static MODS: LazyLock<Vec<Plugin>> = LazyLock::new(|| {
        let own = ALL.iter().filter(|m| !world::old::ALL.contains(&m.id));
        own.map(|def| Plugin { def, resources: resources(def.id).unwrap_or(&[]) }).collect()
    });
    modload::link(&MODS);
}

/// 启动：装 `only` 里的（为 None 时一个也不装，就是原版）→ 初始化、建事件总线和注册表 → 装上注册表（冻结）。
/// 必须是进程里第一件碰注册表的事（design.md D3）；之前有代码碰过时报错，报错里有那次取用的调用栈。
pub fn start(only: Option<&[&str]>, env: &Env) -> Result<Hooks, String> {
    start_with(only, &[], env)
}

/// 同 [`start`]，另外在选中的模组后面接上 `extra`（兼容桥装的 Java 模组，compat-bridge design.md D2）。
pub fn start_with(only: Option<&[&str]>, extra: &[&'static ModDef], env: &Env) -> Result<Hooks, String> {
    let mut mods = selected(only)?;
    mods.extend(extra);
    modload::start(&mods, env)
}

/// `only` 选中的模组：为 None 时是不算 [`optional`] 的那些（现在一个也没有）；给了列表里没有的 id 时报错，报错里含有那个 id。顺序仍按 [`ALL`]。
pub fn selected(only: Option<&[&str]>) -> Result<Vec<&'static ModDef>, String> {
    let Some(ids) = only else { return Ok(ALL.iter().filter(|m| !optional(m.id)).copied().collect()) };
    if let Some(bad) = ids.iter().find(|id| !ALL.iter().any(|m| m.id == **id)) {
        return Err(format!("--mods 里的模组 {bad} 不在游戏的模组列表里（有 {}）", ALL.iter().map(|m| m.id).collect::<Vec<_>>().join("、")));
    }
    Ok(ALL.iter().filter(|m| ids.contains(&m.id)).copied().collect())
}
