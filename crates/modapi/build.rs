//! 引擎的编号 `RMC_ENGINE_BUILD`（openspec 变更 mod-dll，design.md D3）：装进 engine.dll 的那些 crate 的源码、Cargo.lock、
//! 工具链和编译配置的哈希。模组 dll 里写着它，游戏装之前先比：不是同一次编译的，结构体的布局对不上，装了会崩。

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hasher};
use std::path::Path;

include!("../engine/hash.rs");

/// `name` 和它在 `crates/` 里的依赖，一层层找下去。
fn closure(crates: &Path, name: &str, out: &mut BTreeSet<String>) {
    if !out.insert(name.to_owned()) {
        return;
    }
    let toml = std::fs::read_to_string(crates.join(name).join("Cargo.toml")).expect("读 Cargo.toml");
    let deps = toml.lines().skip_while(|l| l.trim() != "[dependencies]").skip(1).take_while(|l| !l.starts_with('['));
    for l in deps {
        let dep = l.split(['=', '.']).next().unwrap_or_default().trim();
        if !dep.is_empty() && !dep.starts_with('#') && crates.join(dep).join("Cargo.toml").is_file() {
            closure(crates, dep, out);
        }
    }
}

fn main() {
    let crates = Path::new("..");
    let mut names = BTreeSet::new();
    closure(crates, "modapi", &mut names);
    let mut h = DefaultHasher::new();
    for n in &names {
        for part in ["Cargo.toml", "build.rs", "src"] {
            add(&mut h, &crates.join(n).join(part));
        }
    }
    add(&mut h, Path::new("../../Cargo.lock"));
    add(&mut h, Path::new("../../Cargo.toml"));
    add(&mut h, Path::new("../../rust-toolchain.toml"));
    for var in ["TARGET", "PROFILE", "OPT_LEVEL", "DEBUG"] {
        h.write(std::env::var(var).unwrap_or_default().as_bytes());
    }
    println!("cargo::rustc-env=RMC_ENGINE_BUILD={:016x}", h.finish());
}
