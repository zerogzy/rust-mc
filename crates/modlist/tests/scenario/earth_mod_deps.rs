//! 场景测试：底层不依赖真实地球（openspec 变更 earth-mod，specs/earth-mod/spec.md「底层不依赖真实地球」）。
//!
//! 直接读仓库里的 `Cargo.toml`，按行认依赖（本仓库的写法都是一行一个依赖）。`[dev-dependencies]` 不算。
//! 场景「不装也能玩」在 crates/client/src/scenario_earth_mod.rs。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// 引号外面的第一个 `ch` 在哪。
fn find(s: &str, ch: char) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == ch => return Some(i),
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
    }
    None
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches(['"', '\''])
}

/// 带点的键拆开：`target.'cfg(windows)'.dependencies` 是三段。
fn segments(mut s: &str) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(i) = find(s, '.') {
        out.push(unquote(&s[..i]).to_string());
        s = &s[i + 1..];
    }
    out.push(unquote(s).to_string());
    out
}

/// 一份 `Cargo.toml` 的普通依赖、构建依赖（按平台分的、工作区共用的也算）的名字；改过名的，原名也在里面。
fn deps(toml: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut table = Vec::new();
    for line in toml.lines() {
        let line = line[..find(line, '#').unwrap_or(line.len())].trim();
        let (path, value) = if line.starts_with('[') && line.ends_with(']') {
            table = segments(line.trim_matches(['[', ']']));
            (table.clone(), "")
        } else if let Some(i) = find(line, '=') {
            (table.iter().cloned().chain(segments(&line[..i])).collect(), line[i + 1..].trim())
        } else {
            continue;
        };
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        let path = match path[..] {
            ["target", _, ref rest @ ..] | ["workspace", ref rest @ ..] => rest,
            ref all => all,
        };
        let ["dependencies" | "build-dependencies", name, rest @ ..] = path else {
            // 整张表写成一行的认不出来，不能当作没有
            assert!(!matches!(path, ["dependencies" | "build-dependencies"]) || value.is_empty(), "认不得这种写法：{line}");
            continue;
        };
        out.insert(name.to_string());
        // `[dependencies.名字]` 底下的 package = "…"，或者 名字 = { package = "…" }
        if rest == ["package"] {
            out.insert(unquote(value).to_string());
        } else if rest.is_empty() {
            let parts = value.trim_matches(['{', '}']).split(',').filter_map(|p| p.split_once('='));
            out.extend(parts.filter(|(k, _)| unquote(k) == "package").map(|(_, v)| unquote(v).to_string()));
        }
    }
    out
}

/// earth-mod / 底层不依赖真实地球 / 依赖里没有
#[test]
fn only_modlist_depends_on_real_earth() {
    // 前提：几种写法都认得出来，dev-dependencies 不算
    let sample = r#"
        [package]
        name = "no"
        [dependencies]
        a.workspace = true # b = "1"
        c = { package = "d", path = "../d" }
        [dependencies.e]
        package = "f"
        [build-dependencies]
        g = "1"
        [target.'cfg(target_os = "windows")'.dependencies]
        h = "1"
        [target.x86_64-pc-windows-msvc.build-dependencies]
        i = "1"
        [dev-dependencies]
        no2 = "1"
        [target.'cfg(windows)'.dev-dependencies]
        no3 = "1"
        [workspace.dependencies]
        j = "1"
    "#;
    assert_eq!(deps(sample).into_iter().collect::<Vec<_>>().join(" "), "a c d e f g h i j", "前提：依赖认得全");

    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut all = BTreeMap::new();
    for e in fs::read_dir(&crates).expect("读 crates/") {
        let e = e.expect("读 crates/ 里的一项");
        let file = e.path().join("Cargo.toml");
        if file.exists() {
            let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("读 {}：{e}", file.display()));
            all.insert(e.file_name().to_string_lossy().to_string(), deps(&text));
        }
    }
    for name in ["world", "sim", "client", "modapi", "modlist"] {
        assert!(all.contains_key(name), "前提：应读到 {name} 的 Cargo.toml，读到的有 {:?}", all.keys());
    }
    // windows-sys 写在按平台分的那一段里
    for (name, dep) in [("client", "world"), ("server", "windows-sys")] {
        assert!(all[name].contains(dep), "前提：{name} 的依赖应认得出来：{:?}", all[name]);
    }
    assert!(modlist::ALL.iter().any(|m| m.id == "real_earth"), "前提：游戏的模组列表里应有 real_earth");

    let with = |dep: &str| all.iter().filter(|(_, d)| d.contains(dep)).map(|(n, _)| n.as_str()).collect::<Vec<_>>();
    assert_eq!(with("real_earth"), ["modlist"], "依赖里写了 real_earth 的 crate");
    assert_eq!(with("earth"), [""; 0], "依赖里写了 earth 的 crate");

    // 工作区共用的依赖里也没有，不然写 xx.workspace = true 就绕过去了
    let root = deps(&fs::read_to_string(crates.join("../Cargo.toml")).expect("读工作区的 Cargo.toml"));
    assert!(root.contains("world"), "前提：工作区共用的依赖应认得出来：{root:?}");
    for dep in ["earth", "real_earth"] {
        assert!(!root.contains(dep), "工作区共用的依赖里不该有 {dep}");
    }
}
