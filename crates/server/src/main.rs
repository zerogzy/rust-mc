//! 专用服务器程序。用法：`server [目录] [--mods <id,id,…>]`，不给目录就用当前目录；配置、名单、世界都在那个目录里。
//! `--mods` 和客户端的一样：只装列出的这些，不给就装默认的。

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use server::console::Console;
use server::world::save;
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::hooks::Hooks;

fn main() -> ExitCode {
    profile::init();
    let Some((dir, only)) = parse(std::env::args_os().skip(1)) else {
        eprintln!("用法：server [目录] [--mods <id,id,…>]");
        return ExitCode::from(2);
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

/// 目录、`--mods` 列出的。写错了是 None。
fn parse(mut args: impl Iterator<Item = OsString>) -> Option<(PathBuf, Option<Vec<String>>)> {
    let (mut dir, mut only) = (None, None);
    while let Some(a) = args.next() {
        if a == "--mods" && only.is_none() {
            let ids: Vec<String> = args.next()?.to_str()?.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
            only = Some(ids).filter(|v| !v.is_empty());
            only.as_ref()?;
        } else if dir.is_none() && !a.to_string_lossy().starts_with('-') {
            dir = Some(PathBuf::from(a));
        } else {
            return None;
        }
    }
    Some((dir.unwrap_or_else(|| PathBuf::from(".")), only))
}

/// `only` 是 None 时和客户端默认装的一样：两端的方块、物品要对得上。jar 在 `<目录>/mods`，规则在 `<目录>/rules`，配置在 `<目录>/config`，
/// Java 从 `<目录>/run/` 找。
fn mods(dir: &Path, only: Option<&[String]>) -> Result<Arc<Hooks>, String> {
    let java = modload::Java { java_dir: dir.join("run"), ..Default::default() };
    let only: Option<Vec<&str>> = only.map(|v| v.iter().map(String::as_str).collect());
    let hooks = Arc::new(modload::load(&dir.join("mods"), &dir.join("rules"), only.as_deref(), &java, &[])?);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn of(a: &[&str]) -> Option<(PathBuf, Option<Vec<String>>)> {
        parse(a.iter().map(OsString::from))
    }

    #[test]
    fn arguments() {
        assert_eq!(of(&[]), Some((".".into(), None)));
        assert_eq!(of(&["w"]), Some(("w".into(), None)));
        let two = Some(vec!["curios".to_string(), "pointblank".into()]);
        assert_eq!(of(&["w", "--mods", "curios, pointblank"]), Some(("w".into(), two.clone())));
        assert_eq!(of(&["--mods", "curios,pointblank", "w"]), Some(("w".into(), two)));
        for bad in [&["w", "x"][..], &["--what"], &["--mods"], &["--mods", ","], &["--mods", "a", "--mods", "b"]] {
            assert_eq!(of(bad), None, "{bad:?}");
        }
    }
}
