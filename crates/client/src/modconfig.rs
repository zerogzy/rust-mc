//! 模组配置的目录（openspec 变更 mod-config-commands，design.md D10）。

use std::path::PathBuf;

/// 命令行参数 `--config <目录>` 给的配置目录；没有这个参数时是 `run\config`。后面没有给目录时返回错误。
/// 要在装模组之前读，所以不放进 `parse_args`。`args` 不含程序名。
pub fn dir(args: &[String]) -> Result<PathBuf, String> {
    let Some(i) = args.iter().position(|a| a == "--config") else { return Ok(crate::paths::config()) };
    // 后面跟的是别的参数，多半是漏写了目录
    match args.get(i + 1).filter(|d| !d.is_empty() && !d.starts_with("--")) {
        Some(d) => Ok(d.into()),
        None => Err("--config 后面要跟目录（例如 --config D:\\配置）".into()),
    }
}

/// 启动时，装好模组以后调一次：找到配置目录，加载全部模组的配置。
pub fn load() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hooks = crate::hooks::shared();
    crate::commands::warn_shadowed(&hooks);
    // 模组附件里的物品和存档里的写法一样（烟花、枪、染色都留着，ftb-essentials-mod design.md D1）
    sim::hooks::server::set_stack_codec((
        |s| crate::save::pack(Some(s)).and_then(|i| serde_json::to_value(i).ok()),
        |v| crate::save::unpack(&serde_json::from_value(v.clone()).ok()),
    ));
    hooks.load_configs(&dir(&args)?)
}
