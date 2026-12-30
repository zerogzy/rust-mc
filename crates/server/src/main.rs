//! 专用服务器程序。用法：`server [目录] [--mods <id,id,…>]`，不给目录就用当前目录；配置、名单、世界都在那个目录里。
//! 装哪些模组看 `<目录>/mods` 里的 jar 和开关文件，和客户端一样（`modload::pick`）；给了 `--mods` 就只装它列的。两边要装得一样。

// 连 engine.dll：和装进来的模组用同一份引擎（openspec 变更 mod-dll，design.md D1）
use engine as _;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use server::console::Console;
use server::world::save;
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::hooks::Hooks;

fn main() -> ExitCode {
    profile::init();
    let mut args = std::env::args_os().skip(1).peekable();
    let dir = args.next_if(|a| a != "--mods").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let only = args.next_if(|a| a == "--mods").map(|_| args.next().unwrap_or_default().to_string_lossy().into_owned());
    if args.next().is_some() || dir.to_string_lossy().starts_with('-') {
        eprintln!("用法：server [目录] [--mods <id,id,…>]");
        return ExitCode::from(2);
    }
    let only = match only.as_deref().map(modload::parse_mods).transpose() {
        Ok(only) => only,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if !dir.is_dir() {
        eprintln!("没有这个目录：{}", dir.display());
        return ExitCode::from(2);
    }
    // 第一件碰方块注册表的事，照客户端
    let hooks = match mods(&dir, only.as_deref()) {
        Ok(hooks) => hooks,
        Err(e) => {
            eprintln!("模组加载失败：{e}");
            return ExitCode::FAILURE;
        }
    };
    let topo = jobs::topology();
    jobs::pin_current_thread(&topo, &topo.performance);
    let jar = assets::find_jar(None);
    let setup = WorldSetup { words: words(jar.as_deref(), &hooks), hooks, jar, pools: Arc::new(jobs::build_pools(&topo)) };
    match DedicatedServer::start(&dir, Tuning::default(), setup) {
        Ok(mut server) => ExitCode::from(server.run(Some(Console::stdin())) as u8),
        Err(e) => {
            eprintln!("服务器起不来：{e}");
            ExitCode::FAILURE
        }
    }
}

/// 和客户端走同一个函数：两端的方块、物品要对得上。jar 和开关文件在 `<目录>/mods`，规则在 `<目录>/rules`，配置在 `<目录>/config`，
/// Java 从 `<目录>/run/` 找。
fn mods(dir: &Path, only: Option<&[&str]>) -> Result<Arc<Hooks>, String> {
    modjar::set_official(assets::find_jar(None));
    let java = modload::Java { java_dir: dir.join("run"), dedicated: true, ..Default::default() };
    let hooks = Arc::new(modload::load(&dir.join("mods"), &dir.join("rules"), only, &java, &[])?);
    // 模组附件里的物品、方块、生物和存档里的写法一样
    save::install_codecs(&hooks);
    hooks.load_configs(&dir.join("config"))?;
    Ok(hooks)
}

/// 英文垫底，盖上中文。本机没有官方文件时是空的。
fn words(jar: Option<&Path>, hooks: &Hooks) -> HashMap<String, String> {
    let parse = |bytes: Option<Vec<u8>>| -> HashMap<String, String> { bytes.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() };
    let english = jar.and_then(|j| assets::Jar::open(j).ok()?.read("assets/minecraft/lang/en_us.json").ok());
    let chinese = jar.and_then(|j| assets::AssetIndex::find(j)?.read("minecraft/lang/zh_cn.json"));
    let mut words = HashMap::new();
    for (code, file) in [("en_us", english), ("zh_cn", chinese)] {
        words.extend(parse(file));
        words.extend(hooks.language(code).map(|(k, v)| (k.to_string(), v.to_string())));
    }
    words
}
