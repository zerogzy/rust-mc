//! 把 rom/ 下的文件（CC 的 bios.lua 和 rom/，加上系统设备的 uterm）编进程序。

use std::fmt::Write;
use std::path::Path;

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) {
    let mut es: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    es.sort_by_key(|e| e.file_name());
    for e in es {
        let p = e.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, p.canonicalize().unwrap().to_string_lossy().into_owned()));
        }
    }
}

fn main() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("rom");
    println!("cargo:rerun-if-changed={}", base.display());
    let mut files = Vec::new();
    walk(&base, &base, &mut files);
    let mut s = String::from("pub static ROM: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &files {
        let abs = abs.strip_prefix(r"\\?\").unwrap_or(abs);
        writeln!(s, "    ({rel:?}, include_bytes!({abs:?})),").unwrap();
    }
    s.push_str("];\n");
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("rom.rs"), s).unwrap();
}
