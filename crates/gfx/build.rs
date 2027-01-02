//! 构建时把 shaders/*.wgsl 用 naga 编译成 SPIR-V，放进 OUT_DIR。

use std::path::Path;

fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-changed=shaders");
    for entry in std::fs::read_dir("shaders").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("wgsl") {
            continue;
        }
        let mut src = std::fs::read_to_string(&path).unwrap();
        if src.contains("//!glint") {
            src.push_str(include_str!("shaders/glint.inc"));
        }
        // 第一行写着要接哪个公共片段
        if src.starts_with("//!foliage") {
            src.insert_str(0, include_str!("shaders/foliage.inc"));
        }
        if src.contains("//!cover") {
            src.push_str(include_str!("shaders/cover.inc"));
        }
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{}: {}", path.display(), e.emit_to_string(&src)));
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}: {}", path.display(), e.emit_to_string(&src)));
        let options = naga::back::spv::Options { lang_version: (1, 3), ..Default::default() };
        let words = naga::back::spv::write_vec(&module, &info, &options, None)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let name = path.file_stem().unwrap().to_str().unwrap();
        std::fs::write(Path::new(&out).join(format!("{name}.spv")), bytes).unwrap();
    }
}
