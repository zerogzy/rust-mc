//! 场景测试：资源包（openspec 变更 texture-packs-out，specs/resource-packs/spec.md）。
//!
//! 名字以 `jar_` 开头的要读本机的官方 26.3 jar（`assets::find_jar`），找不到就失败。

use std::io::Read;

/// 官方 jar 里的一个条目，不经过 `assets::Jar`。
fn official(name: &str) -> Vec<u8> {
    let path = assets::find_jar(None).expect("找不到本机的官方 26.3 客户端 jar，这个测试要用它");
    let file = std::fs::File::open(path).expect("打开官方 jar");
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).expect("官方 jar 是有效的 zip");
    let mut out = Vec::new();
    zip.by_name(name).unwrap_or_else(|e| panic!("官方 jar 里没有 {name}：{e}")).read_to_end(&mut out).expect("读条目");
    out
}

/// 能力 resource-packs / 需求「底层只用官方的外观」/ 场景「一个包也不选」
///
/// 挑的都是原来的三个材质包换掉过的文件：Saturated Grass 的草色，Fresh Ores 的矿物和锭，Wild Vanilla 的花草。
#[test]
fn jar_no_pack_means_official_files() {
    let path = assets::find_jar(None).expect("找不到本机的官方 26.3 客户端 jar，这个测试要用它");
    let mut jar = assets::Jar::open(&path).expect("打开官方 jar");
    for name in [
        "textures/colormap/grass.png",
        "textures/item/iron_ingot.png",
        "textures/item/diamond.png",
        "items/iron_ingot.json",
        "items/diamond.json",
        "blockstates/dandelion.json",
        "models/block/dandelion.json",
        "blockstates/short_grass.json",
        "blockstates/iron_ore.json",
        "textures/block/iron_ore.png",
    ] {
        let name = format!("assets/minecraft/{name}");
        let got = jar.read(&name).unwrap_or_else(|e| panic!("{e}"));
        assert!(got == official(&name), "{name} 和官方 jar 里的不一样");
    }
}
