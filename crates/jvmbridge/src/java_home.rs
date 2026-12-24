//! 找 Java 25（design.md D3）。`build.rs` 也用这个文件（`#[path]` 引进去），所以只用标准库。

use std::path::{Path, PathBuf};

/// 26.3 的类文件是 69 版，要 Java 25。
pub const NEED: u32 = 25;

/// 一个可能有 Java 的位置：说明（报错里写）和目录。
pub struct Place {
    pub what: String,
    pub dir: PathBuf,
}

/// 按顺序找的位置：`RMC_JAVA_HOME` → `run/java-home.txt` 里写的 → `run/jre/` → `JAVA_HOME`。`root` 是仓库根目录。
pub fn places(root: &Path) -> Vec<Place> {
    let mut v = Vec::new();
    let mut add = |what: &str, dir: PathBuf| v.push(Place { what: what.to_string(), dir });
    if let Some(d) = std::env::var_os("RMC_JAVA_HOME").filter(|d| !d.is_empty()) {
        add("环境变量 RMC_JAVA_HOME", d.into());
    }
    if let Some(d) = std::fs::read_to_string(root.join("run/java-home.txt")).ok().and_then(|s| {
        let s = s.trim_start_matches('\u{feff}').lines().next().unwrap_or("").trim().trim_matches('"').to_string();
        (!s.is_empty()).then_some(s)
    }) {
        add("run/java-home.txt", d.into());
    }
    add("run/jre", root.join("run").join("jre"));
    if let Some(d) = std::env::var_os("JAVA_HOME").filter(|d| !d.is_empty()) {
        add("环境变量 JAVA_HOME", d.into());
    }
    v
}

/// `release` 文件里 `JAVA_VERSION="25.0.5.1"` 的大版本；`1.8.0_1` 这种老写法是 8。
pub fn major(release: &str) -> Option<u32> {
    let v = release.lines().find_map(|l| l.trim().strip_prefix("JAVA_VERSION="))?.trim().trim_matches('"');
    let mut parts = v.split(|c: char| !c.is_ascii_digit());
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 { parts.next()?.parse().ok() } else { Some(first) }
}

/// 第一个大版本够、而且有 `file`（相对 Java 目录）的位置。一个都没有时返回找过的每一处和为什么不行。
pub fn find(places: &[Place], file: &str) -> Result<PathBuf, String> {
    let mut seen = Vec::new();
    for p in places {
        let why = match std::fs::read_to_string(p.dir.join("release")).ok().as_deref().map(major) {
            None => "没有 release 文件，不是 Java 目录".to_string(),
            Some(None) => "release 文件里看不出版本".to_string(),
            Some(Some(v)) if v < NEED => format!("是 Java {v}"),
            Some(Some(_)) if !p.dir.join(file).is_file() => format!("里面没有 {file}"),
            Some(Some(_)) => return Ok(p.dir.clone()),
        };
        seen.push(format!("{}（{}）{why}", p.what, p.dir.display()));
    }
    Err(if seen.is_empty() { "没有可找的位置".into() } else { seen.join("；") })
}
