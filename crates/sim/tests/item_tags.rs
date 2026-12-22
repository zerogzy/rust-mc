//! 模组 jar 的物品标签照 26.3 `TagLoader` 合并（统一审查第 1 轮 S3）。不是场景测试。

use modtest::modjar::Jars;
use sim::rules::{Rules, build};
use std::io::Write;
use std::path::PathBuf;
use world::reg;

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-item-tags`，丢掉时删掉。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rules_with(entries: &[(&str, &str)]) -> Rules {
    modtest::install_test_mods();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = Temp(std::env::temp_dir().join(format!("rmc-test-{}-{n}-item-tags", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).expect("建临时目录");
    let f = std::fs::File::create(dir.0.join("rmc-test-a.jar")).expect("建 jar");
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    for (name, text) in std::iter::once(&("META-INF/neoforge.mods.toml", toml)).chain(entries) {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(text.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let jars = Jars::scan(&dir.0).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    build(&jars)
}

fn names(rules: &Rules, tag: &str) -> Vec<String> {
    rules.tag(tag).iter().map(|&i| reg().item_ident(i).expect("标签成员不是物品").as_str().to_string()).collect()
}

#[test]
fn item_tags_like_tag_loader() {
    let log = world::log::Capture::start();
    let rules = rules_with(&[
        // 引用排在后面的文件里才定义的标签
        ("data/rmc_test_a/tags/item/a.json", r##"{"values": ["#rmc_test_a:z", "minecraft:stick"]}"##),
        ("data/rmc_test_a/tags/item/z.json", r##"{"values": ["minecraft:apple"]}"##),
        // 引用原版 planks（下面又给它加了木棍）
        ("data/rmc_test_a/tags/item/b.json", r##"{"values": ["#minecraft:planks"]}"##),
        ("data/minecraft/tags/item/planks.json", r##"{"values": ["minecraft:stick"]}"##),
        // 缺了必需的条目：整个不加载
        ("data/rmc_test_a/tags/item/broken.json", r##"{"values": ["minecraft:stick", "rmc_test_a:nothing_here"]}"##),
        // 坏文件：只丢自己，logs 照旧
        ("data/minecraft/tags/item/logs.json", r##"{"replace": true, "values": ["Bad Id"]}"##),
    ]);
    assert_eq!(names(&rules, "rmc_test_a:a"), ["minecraft:apple", "minecraft:stick"]);
    let planks = names(&rules, "planks");
    assert!(planks.contains(&"minecraft:oak_planks".to_string()) && planks.contains(&"minecraft:stick".to_string()), "planks：{planks:?}");
    let b = names(&rules, "rmc_test_a:b");
    assert!(b.contains(&"minecraft:oak_planks".to_string()) && b.contains(&"minecraft:stick".to_string()), "b 应展开成加过木棍的 planks：{b:?}");
    assert!(rules.tag("rmc_test_a:broken").is_empty(), "缺必需条目的标签不加载");
    assert!(names(&rules, "logs").contains(&"minecraft:oak_log".to_string()), "坏文件不该清掉 logs");
    let lines = log.lines();
    assert!(lines.iter().any(|l| l.contains("rmc_test_a:broken") && l.contains("rmc_test_a:nothing_here")), "{lines:#?}");
    assert!(lines.iter().any(|l| l.contains("minecraft:logs") && l.contains("rmc-test-a.jar")), "{lines:#?}");
}

/// 只有一个格式不对的文件的新物品标签照样存在、是空的，必需地引用它的标签照样加载（26.3 `TagLoader.load`，统一审查第 2 轮 W6）。
#[test]
fn bad_only_file_still_makes_empty_tag() {
    let rules = rules_with(&[
        ("data/rmc_test_a/tags/item/only_bad.json", r##"{"values": ["Bad Id"]}"##),
        ("data/rmc_test_a/tags/item/user.json", r##"{"values": ["#rmc_test_a:only_bad", "minecraft:stick"]}"##),
    ]);
    assert_eq!(names(&rules, "rmc_test_a:user"), ["minecraft:stick"]);
}
