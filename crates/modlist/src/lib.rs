//! 游戏装载的模组列表，客户端和服务器共用这一份（design.md D3）。
//!
//! 列表的顺序就是初始化顺序，也是同一优先级里处理器的先后；加一个模组就是这里加一行。

use modapi::{Env, Hooks, ModDef};

pub static ALL: &[&ModDef] = &[&incontrol::MOD, &mcwwindows::MOD, &ls_spooky_foods::MOD, &mcwfurnitures::MOD, &appleskin::MOD, &mousetweaks::MOD, &waddles::MOD, &carryon::MOD, &trees::MOD, &real_earth::MOD, &passablefoliage::MOD, &betterdays::MOD, &ftbessentials::MOD, &polymorph::MOD, &realcamera::MOD, &parcool::MOD, &diorama::MOD];

/// 默认不装、写进 `--mods` 才装的模组：从底层搬出来的，不装时就是原版（`docs/总纲/计划.md`「原则」，用户 2026-12-26 定）。
pub static OPTIONAL: &[&str] = &["real_earth", "passablefoliage", "betterdays", "ftbessentials", "polymorph", "realcamera", "parcool", "diorama", "trees"];

/// 模组自带的资源（openspec 变更 polymorph-mod，design.md D1），装 jar 表时加进去（`modjar::Jars::add_bundled`）。没有的是 `None`。
pub fn resources(id: &str) -> Option<&'static [(&'static str, &'static [u8])]> {
    match id {
        "polymorph" => Some(polymorph::RESOURCES),
        "realcamera" => Some(realcamera::RESOURCES),
        "parcool" => Some(parcool::RESOURCES),
        "diorama" => Some(diorama::RESOURCES),
        _ => None,
    }
}

/// 启动：按 `--mods` 过滤模组列表（`only` 为 None 时装 [`OPTIONAL`] 以外的全部）→ 初始化、建事件总线和注册表 → 装上注册表（冻结）。
/// 必须是进程里第一件碰注册表的事（design.md D3）；之前有代码碰过时报错，报错里有那次取用的调用栈。
pub fn start(only: Option<&[&str]>, env: &Env) -> Result<Hooks, String> {
    start_with(only, &[], env)
}

/// 同 [`start`]，另外在选中的模组后面接上 `extra`（兼容桥装的 Java 模组，compat-bridge design.md D2）。
pub fn start_with(only: Option<&[&str]>, extra: &[&'static ModDef], env: &Env) -> Result<Hooks, String> {
    let mut mods = selected(only)?;
    mods.extend(extra);
    modapi::build_all(&mods, env)?.install()
}

/// `--mods` 选中的模组：`only` 为 None 时是 [`OPTIONAL`] 以外的全部；给了列表里没有的 id 时报错，报错里含有那个 id。顺序仍按 [`ALL`]。
pub fn selected(only: Option<&[&str]>) -> Result<Vec<&'static ModDef>, String> {
    let Some(ids) = only else { return Ok(ALL.iter().filter(|m| !OPTIONAL.contains(&m.id)).copied().collect()) };
    if let Some(bad) = ids.iter().find(|id| !ALL.iter().any(|m| m.id == **id)) {
        return Err(format!("--mods 里的模组 {bad} 不在游戏的模组列表里（有 {}）", ALL.iter().map(|m| m.id).collect::<Vec<_>>().join("、")));
    }
    Ok(ALL.iter().filter(|m| ids.contains(&m.id)).copied().collect())
}