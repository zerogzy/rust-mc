//! 启动时装模组：内置的，加上模组目录里的 jar。客户端和专用服务器走同一条路，两端的方块表、物品表才对得上
//! （openspec 变更 server-mods）。

pub use jvmbridge::Options as Java;
pub use modlist::{PORTS, parse_mods, selected};
use sim::hooks::{Env, Hooks, ModDef};
use std::path::Path;

/// 扫 `dir` 里的 jar 并装进全局，建好事件总线和注册表（冻结）。必须是进程里第一件碰注册表的事。
///
/// `only` 同 [`modlist::selected`]。这次没有装 Rust 移植版的 jar 交给兼容桥跑（compat-bridge design.md D2、compat-bridge-2
/// design.md D10），所以有移植版的模组不写进 `only` 就换成跑它的 jar；桥跑不了的拿掉并写日志。`extra` 接在最后。
pub fn load(dir: &Path, rules: &Path, only: Option<&[&str]>, java: &Java, extra: &[&'static ModDef]) -> Result<Hooks, String> {
    let ported: Vec<&str> = modlist::selected(only)?.iter().map(|m| m.id).collect();
    let mut jars = modjar::Jars::scan(dir)?;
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
    let hooks = modlist::start_with(only, &mods, &Env { rules_dir: rules.to_path_buf() })?;
    modjar::get().warn_wanted(hooks.jar_resources());
    Ok(hooks)
}
