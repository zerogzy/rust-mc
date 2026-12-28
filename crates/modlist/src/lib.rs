//! 游戏装载的模组列表，客户端和服务器共用这一份（design.md D3）。
//!
//! 列表的顺序就是初始化顺序，也是同一优先级里处理器的先后；加一个模组就是这里加一行。

use modapi::{Env, Hooks, ModDef};

pub mod old;

/// `old::` 开头的是还写在引擎里的（[`old`]）。
pub static ALL: &[&ModDef] = &[
    &curios::MOD,
    &old::IMMERSIVEENGINEERING, &old::IMMERSIVEPETROLEUM, &old::MEKANISM, &old::MEKANISMGENERATORS,
    &incontrol::MOD, &mcwwindows::MOD, &ls_spooky_foods::MOD, &mcwfurnitures::MOD, &appleskin::MOD, &mousetweaks::MOD, &waddles::MOD, &carryon::MOD, &trees::MOD, &real_earth::MOD, &passablefoliage::MOD, &betterdays::MOD, &ftbessentials::MOD, &polymorph::MOD, &realcamera::MOD, &parcool::MOD, &diorama::MOD,
    &betteranimalmodels::MOD, &jei::MOD, &betteranimalsplus::MOD, &effortless::MOD, &farmers_dislikes::MOD, &sophisticatedbackpacks::MOD, &warbornrenewed::MOD, &pointblank::MOD, &refurbished_furniture::MOD, &butchercraft::MOD, &kaleidoscope_tavern::MOD, &kaleidoscope_cookery::MOD, &kaleidoscope_grilling::MOD, &farmersdelight::MOD, &corn_delight::MOD, &physics_structures::MOD, &cc_system_devices::MOD, &vanilla_extra::MOD,
];

/// 原 jar 的 modId 和移植版的 id 不同的：(jar 的 modId, 移植版的 id)。别的都相同（2026-12-29 逐个读过本机的 jar）。
pub static JAR_IDS: &[(&str, &str)] = &[("cc_sable_control", "cc_system_devices")];

/// 本项目自己的模组，没有原 jar，只能用开关文件装（`modload::MARKER`）。
pub static NO_JAR: &[&str] = &["trees", "real_earth", "diorama", "physics_structures", "vanilla_extra"];

/// modId 是 `jar_id` 的 jar 有没有移植版，有就是它的 id。
pub fn port_of(jar_id: &str) -> Option<&'static str> {
    let id = JAR_IDS.iter().find(|p| p.0 == jar_id).map_or(jar_id, |p| p.1);
    ALL.iter().find(|m| m.id == id).map(|m| m.id)
}

/// 照 jar 移植的模组。和 [`OPTIONAL`] 一样默认不装：模组目录里没有它的 jar、开关文件，也没写进 `--mods`，就是原版
/// （用户 2026-12-28、12-29 定，怎么挑见 `modload::pick`）。
pub static PORTS: &[&str] = &["incontrol", "mcwwindows", "ls_spooky_foods", "mcwfurnitures", "appleskin", "mousetweaks", "waddles", "carryon"];

/// 从底层搬出来的模组，同样默认不装；不装时就是原版（`docs/总纲/计划.md`「原则」，用户 2026-12-26 定）。
/// 还写在引擎里的（`world::old::ALL`）也一样，见 [`optional`]。
pub static OPTIONAL: &[&str] = &["real_earth", "passablefoliage", "betterdays", "ftbessentials", "polymorph", "realcamera", "parcool", "diorama", "trees", "betteranimalmodels", "jei", "curios", "betteranimalsplus", "effortless", "farmers_dislikes", "sophisticatedbackpacks", "warbornrenewed", "pointblank", "refurbished_furniture", "butchercraft", "kaleidoscope_tavern", "kaleidoscope_cookery", "kaleidoscope_grilling", "farmersdelight", "corn_delight", "physics_structures", "cc_system_devices", "vanilla_extra"];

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

/// 启动：按 `--mods` 过滤模组列表（`only` 为 None 时只装不是 [`optional`] 的，现在一个也没有，就是原版）→ 初始化、建事件总线和注册表 → 装上注册表（冻结）。
/// 必须是进程里第一件碰注册表的事（design.md D3）；之前有代码碰过时报错，报错里有那次取用的调用栈。
pub fn start(only: Option<&[&str]>, env: &Env) -> Result<Hooks, String> {
    start_with(only, &[], env)
}

/// 同 [`start`]，另外在选中的模组后面接上 `extra`（兼容桥装的 Java 模组，compat-bridge design.md D2）。
pub fn start_with(only: Option<&[&str]>, extra: &[&'static ModDef], env: &Env) -> Result<Hooks, String> {
    let mut mods = selected(only)?;
    // 还写在引擎里的老模组：没选中的不进注册表，所以要在建表之前定
    world::old::choose(&mods.iter().map(|m| m.id).collect::<Vec<_>>())?;
    mods.extend(extra);
    modapi::build_all(&mods, env)?.install()
}

/// `--mods` 后面的模组 id 列表（逗号分隔）。一个 id 都没有（参数在命令行末尾、写成 `--mods ""`）时报错：
/// 什么都不装又不提示，跑分对照时容易测错对象。
pub fn parse_mods(s: &str) -> Result<Vec<&str>, String> {
    let v: Vec<&str> = s.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if v.is_empty() {
        return Err("--mods 后面要跟模组 id，用逗号分隔（例如 --mods incontrol）".into());
    }
    Ok(v)
}

/// `--mods` 选中的模组：`only` 为 None 时是不算 [`optional`] 的那些（现在一个也没有）；给了列表里没有的 id 时报错，报错里含有那个 id。顺序仍按 [`ALL`]。
pub fn selected(only: Option<&[&str]>) -> Result<Vec<&'static ModDef>, String> {
    let Some(ids) = only else { return Ok(ALL.iter().filter(|m| !optional(m.id)).copied().collect()) };
    if let Some(bad) = ids.iter().find(|id| !ALL.iter().any(|m| m.id == **id)) {
        return Err(format!("--mods 里的模组 {bad} 不在游戏的模组列表里（有 {}）", ALL.iter().map(|m| m.id).collect::<Vec<_>>().join("、")));
    }
    Ok(ALL.iter().filter(|m| ids.contains(&m.id)).copied().collect())
}
