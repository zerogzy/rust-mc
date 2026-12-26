//! 导出脚本用：把现有的方块名、物品名写到 DUMP_NAMES 指的文件（每行 "b 名字" 或 "i 名字"）。
//! cargo test --release -p world --test integration -- dump_names:: --ignored

#[test]
#[ignore]
fn dump_names() {
    let r = world::reg();
    let mut out = String::new();
    for b in &r.blocks {
        out += &format!("b {}\n", b.name);
    }
    for i in &r.items {
        out += &format!("i {}\n", i.name);
    }
    std::fs::write(std::env::var("DUMP_NAMES").expect("要 DUMP_NAMES"), out).unwrap();
}
