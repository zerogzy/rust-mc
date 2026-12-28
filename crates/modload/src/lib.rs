//! 启动时装模组：内置的，加上模组目录里的 jar。客户端和专用服务器走同一条路，两端的方块表、物品表才对得上
//! （openspec 变更 server-mods）。装哪些由模组目录里有什么定（openspec 变更 mods-folder-toggle）。

pub use jvmbridge::Options as Java;
use modjar::Jars;
pub use modlist::{PORTS, parse_mods, selected};
use sim::hooks::{Env, Hooks, ModDef};
use std::path::Path;

/// 开关文件的后缀：模组目录里有 `<id>.rmcmod` 就装 `<id>`，内容不看。给没有原 jar 的模组用。
pub const MARKER: &str = "rmcmod";

/// 扫 `dir` 里的 jar 并装进全局，建好事件总线和注册表（冻结）。必须是进程里第一件碰注册表的事。
///
/// 装哪些移植版见 [`pick`]。没有装移植版的 jar 交给兼容桥跑（compat-bridge design.md D2、compat-bridge-2 design.md D10），
/// 所以给了 `only` 时，没写进去的移植模组就换成跑它的 jar；桥跑不了的拿掉并写日志。`extra` 接在最后。
pub fn load(dir: &Path, rules: &Path, only: Option<&[&str]>, java: &Java, extra: &[&'static ModDef]) -> Result<Hooks, String> {
    let (mut jars, ported) = pick(dir, only)?;
    let mut mods = jvmbridge::load(&mut jars, &ported, java);
    let ids: Vec<&str> = ported.iter().copied().chain(mods.iter().map(|m| m.id)).collect();
    jars.check(&ids, &[]);
    for id in &ported {
        if let Some(files) = modlist::resources(id) {
            jars.add_bundled(id, files);
        }
    }
    // 建注册表时要合并 jar 里的标签
    modjar::install(jars)?;
    mods.extend_from_slice(extra);
    let hooks = modlist::start_with(Some(&ported), &mods, &Env { rules_dir: rules.to_path_buf() })?;
    modjar::get().warn_wanted(hooks.jar_resources());
    Ok(hooks)
}

/// 扫模组目录 `dir`，定这次装哪些移植版（id，照 [`modlist::ALL`] 的顺序），不碰注册表。
///
/// - 给了 `only`（`--mods`）就只装它列的，不看目录里有什么；
/// - 没给就看目录：有原 jar 的（按 jar 里的 modId 认，见 [`modlist::port_of`]），和有开关文件（[`MARKER`]）的。
///
/// 要装的模组少了依赖时返回错误，写明补什么。
pub fn pick(dir: &Path, only: Option<&[&str]>) -> Result<(Jars, Vec<&'static str>), String> {
    // 先查命令行写得对不对，再去扫目录
    let listed = only.map(|ids| modlist::selected(Some(ids))).transpose()?;
    let mut jars = Jars::scan(dir)?;
    let mods = match listed {
        Some(mods) => mods,
        None => {
            let mut on = markers(dir);
            on.extend(jars.jars.iter().flat_map(|j| j.all_mod_ids()).filter_map(|id| modlist::port_of(&id)));
            modlist::selected(Some(&on))?
        }
    };
    let ids: Vec<&'static str> = mods.iter().map(|m| m.id).collect();
    for m in &mods {
        if let Some(dep) = m.deps.iter().find(|d| !ids.contains(d)) {
            return Err(missing(m.id, dep, only.is_none().then_some(dir)));
        }
    }
    // modId 和移植版的 id 不同的 jar，换成移植版的 id：后面挑走桥的、读资源都按 id 找
    for j in &mut jars.jars {
        if let Some(id) = modlist::port_of(&j.mod_id).filter(|id| *id != j.mod_id && ids.contains(id)) {
            j.rename(id);
        }
    }
    Ok((jars, ids))
}

/// 目录里的开关文件写的 id。不认识的写警告、不算。
fn markers(dir: &Path) -> Vec<&'static str> {
    let Ok(files) = std::fs::read_dir(dir) else { return Vec::new() };
    let marker = |p: &Path| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(MARKER));
    files
        .flatten()
        .map(|e| e.path())
        .filter(|p| marker(p))
        .filter_map(|p| {
            let id = p.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            let known = modlist::ALL.iter().find(|m| m.id == id).map(|m| m.id);
            if known.is_none() {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                world::log::warn(format!("开关文件 {name} 写的模组 {id} 不在游戏的模组列表里，跳过"));
            }
            known
        })
        .collect()
}

/// 模组 `id` 少了依赖 `dep` 的报错。`dir` = 按目录装的，写往哪里放什么；None = 按 `--mods` 装的。
fn missing(id: &str, dep: &str, dir: Option<&Path>) -> String {
    let Some(dir) = dir else { return format!("模组 {id} 要和 {dep} 一起装：在 --mods 里加上 {dep}") };
    let dir = dir.display();
    if modlist::NO_JAR.contains(&dep) {
        format!("模组 {id} 要和 {dep} 一起装：在 {dir} 里放一个空文件 {dep}.{MARKER}")
    } else {
        format!("模组 {id} 要和 {dep} 一起装：把 {dep} 的 jar 放进 {dir}，没有 jar 就放一个空文件 {dep}.{MARKER}")
    }
}
