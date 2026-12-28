// 两个 build.rs（crates/modapi、crates/engine/shell.rs）共用，用 include! 带进去。

/// 把文件或目录（按名字排好序，一层层往下）的名字和内容算进 `h`，它变了就重跑 build.rs。没有的跳过。
fn add(h: &mut DefaultHasher, p: &Path) {
    if p.is_dir() {
        let mut inside: Vec<_> = std::fs::read_dir(p).expect("读目录").map(|e| e.expect("读目录").path()).collect();
        inside.sort();
        println!("cargo::rerun-if-changed={}", p.display());
        inside.iter().for_each(|f| add(h, f));
    } else if p.is_file() {
        println!("cargo::rerun-if-changed={}", p.display());
        h.write(p.file_name().unwrap_or_default().as_encoded_bytes());
        h.write(&std::fs::read(p).expect("读文件"));
    }
}
