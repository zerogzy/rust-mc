//! 各模组 dll（`mods/<id>/dll`）共用的 build.rs（openspec 变更 mod-dll，design.md D3）：算出本模组的编号 `RMC_MOD_BUILD`，
//! 和它直接连着的别的模组 dll 的编号 `RMC_MOD_LINKS`（`<id>:<编号>`，逗号分隔）。

use std::hash::{DefaultHasher, Hasher};
use std::path::Path;

include!("hash.rs");

fn build(dir: &Path) -> String {
    let mut h = DefaultHasher::new();
    for part in ["Cargo.toml", "src"] {
        add(&mut h, &dir.join(part));
    }
    format!("{:016x}", h.finish())
}

fn main() {
    println!("cargo::rerun-if-changed=Cargo.toml");
    let toml = std::fs::read_to_string("Cargo.toml").expect("读 Cargo.toml");
    // 连别的模组的那一行：<id>_dll = { path = "<到那个模组的目录>/dll" }
    let links = toml.lines().filter_map(|l| l.split_once("_dll = { path = \"")?.1.strip_suffix("/dll\" }"));
    let links: Vec<String> = links.map(|p| format!("{}:{}", p.rsplit('/').next().unwrap_or(p), build(Path::new(p)))).collect();
    println!("cargo::rustc-env=RMC_MOD_BUILD={}", build(Path::new("..")));
    println!("cargo::rustc-env=RMC_MOD_LINKS={}", links.join(","));
}
