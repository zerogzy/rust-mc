//! 场景测试：资源包怎么认、怎么叠（openspec 变更 texture-packs-out，specs/resource-packs/spec.md）。
//!
//! 约定：
//! - 不读本机的 jar 和资源库：官方 jar 用临时目录里现做的小 zip 顶替，资源包也现做，zip 和文件夹都有。
//! - 选中的包用 `Jar::with_packs` 给，不碰全局的 `packs::set_active`，测试能并行跑。
//! - 警告用 `world::log::Capture` 收。它看得到别的测试的警告，所以只按本测试独有的文件名查。

use assets::packs::{Compat, Pack, Selection, VANILLA, discover};
use assets::{Jar, resource};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::log::Capture;

const DIRT: &str = "assets/minecraft/textures/block/dirt.png";
const STONE: &str = "assets/minecraft/textures/block/stone.png";
const SAND: &str = "assets/minecraft/textures/block/sand.png";
const WATER: &str = "assets/minecraft/textures/block/water_still.png";
const WATER_META: &str = "assets/minecraft/textures/block/water_still.png.mcmeta";
const ZH_CN: &str = "assets/minecraft/lang/zh_cn.json";
const EN_US: &str = "assets/minecraft/lang/en_us.json";

// ---------------- 辅助 ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<测试名>`，丢掉时（包括断言失败时）连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 包或 jar 里的文件：(从根目录算的路径, 内容)。
type Files<'a> = &'a [(&'a str, Vec<u8>)];

fn write_zip(path: &Path, files: Files) {
    let f = std::fs::File::create(path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

fn write_dir(root: &Path, files: Files) {
    std::fs::create_dir_all(root).expect("建包的文件夹");
    for (name, bytes) in files {
        let p = root.join(name);
        std::fs::create_dir_all(p.parent().expect("有上级目录")).expect("建包里的文件夹");
        std::fs::write(&p, bytes).unwrap_or_else(|e| panic!("写 {} 失败：{e}", p.display()));
    }
}

/// `pack.mcmeta`，`pack` 段是给的这些字段。
fn mcmeta(pack: Value) -> (&'static str, Vec<u8>) {
    ("pack.mcmeta", json!({ "pack": pack }).to_string().into_bytes())
}

/// 和 26.3 兼容的 `pack.mcmeta`。
fn good_mcmeta() -> (&'static str, Vec<u8>) {
    mcmeta(json!({ "description": "测试包", "min_format": 97, "max_format": 97 }))
}

/// 一张 w×h 的纯色 png。
fn png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut wr = e.write_header().expect("写 png 头");
    wr.write_image_data(&color.repeat((w * h) as usize)).expect("写 png 数据");
    wr.finish().expect("写完 png");
    out
}

/// 16×16 的方块贴图，用红色分量区分是哪个包的。
fn block(red: u8) -> Vec<u8> {
    png(16, 16, [red, 20, 30, 255])
}

/// 打开一个包，它必须是好的。
fn open(path: &Path) -> Arc<Pack> {
    match Pack::open(path) {
        Ok(Some(p)) => Arc::new(p),
        Ok(None) => panic!("{} 应认成资源包，结果当成不是资源包", path.display()),
        Err(why) => panic!("{} 应认成资源包，结果说它坏了：{why}", path.display()),
    }
}

/// 顶替官方 jar 的 zip，配上选中的包（从上到下）。
fn jar(official: &Path, order: &[&Arc<Pack>]) -> Jar {
    let found: Vec<Arc<Pack>> = order.iter().map(|p| Arc::clone(p)).collect();
    let mut ids: Vec<String> = order.iter().map(|p| p.id.clone()).collect();
    ids.push(VANILLA.to_string());
    let picked = Selection::pick(&ids, &found);
    assert_eq!(picked.above.len(), order.len(), "测试的前提：{ids:?} 应全部选上");
    Jar::open(official).unwrap_or_else(|e| panic!("{e}")).with_packs(Arc::new(picked))
}

/// 断言读 `name` 得到的是 `want`。
fn assert_file(jar: &mut Jar, name: &str, want: &[u8], what: &str) {
    let got = jar.read(name).unwrap_or_else(|e| panic!("{what}：{name} 读不到：{e}"));
    assert!(got == want, "{what}：{name} 的内容不对，用了别的层的");
}

// ---------------- 认资源包 ----------------

/// 能力 resource-packs / 需求「认资源包」/ 场景「文件夹里的几种东西」
#[test]
fn folder_lists_only_good_packs() {
    let dir = Temp::new("folder_lists_only_good_packs");
    write_zip(&dir.join("rmc好的.zip"), &[good_mcmeta()]);
    write_dir(&dir.join("rmc文件夹包"), &[good_mcmeta()]);
    write_zip(&dir.join("rmc没有说明.zip"), &[(DIRT, block(1))]);
    write_zip(&dir.join("rmc坏说明.zip"), &[("pack.mcmeta", b"this is not json".to_vec())]);
    std::fs::write(dir.join("rmc笔记.txt"), "不是资源包").expect("写文本文件");

    let log = Capture::start();
    let found = discover(&dir.0);

    let mut ids: Vec<&str> = found.iter().map(|p| p.id.as_str()).collect();
    ids.sort();
    let mut want = vec!["file/rmc好的.zip", "file/rmc文件夹包"];
    want.sort();
    assert_eq!(ids, want, "应只列出好的 zip 和好的文件夹包");

    let lines = log.lines();
    let bad = lines.iter().filter(|l| l.contains("rmc坏说明.zip")).count();
    assert_eq!(bad, 1, "pack.mcmeta 不是 JSON 的 rmc坏说明.zip 应有一条写着文件名的警告，收到的：{lines:#?}");
}

/// 能力 resource-packs / 需求「认资源包」/ 场景「格式范围」
#[test]
fn format_range_decides_compatibility() {
    let dir = Temp::new("format_range_decides_compatibility");
    let cases = [
        ("只写46.zip", json!({ "description": "x", "pack_format": 46 }), Compat::TooOld),
        (
            "46到128.zip",
            json!({ "description": "x", "pack_format": 46, "supported_formats": [46, 128], "min_format": 46, "max_format": 128 }),
            Compat::Compatible,
        ),
        ("都是97.zip", json!({ "description": "x", "min_format": 97, "max_format": 97 }), Compat::Compatible),
        ("都是98.zip", json!({ "description": "x", "min_format": 98, "max_format": 98 }), Compat::TooNew),
        ("只写97.zip", json!({ "description": "x", "pack_format": 97 }), Compat::Unknown),
    ];
    for (name, pack, _) in &cases {
        write_zip(&dir.join(name), &[mcmeta(pack.clone())]);
    }
    // 走 discover：不兼容的也要列出来，才能选
    let found = discover(&dir.0);
    for (name, pack, want) in &cases {
        let id = format!("file/{name}");
        let p = found.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("{name}（{pack}）应列出来，列出的：{found:?}"));
        assert_eq!(p.compat, *want, "{name}（{pack}）的兼容判断不对");
    }
}

// ---------------- 叠放的先后 ----------------

/// 能力 resource-packs / 需求「叠放的先后」/ 场景「换掉有动画的贴图」
#[test]
fn replaced_texture_drops_lower_animation() {
    let dir = Temp::new("replaced_texture_drops_lower_animation");
    let official = dir.join("official.jar");
    let official_water = png(16, 32, [1, 2, 3, 255]);
    let official_meta = br#"{"animation":{"frametime":2}}"#.to_vec();
    let zh = json!({ "block.minecraft.dirt": "泥土", "block.minecraft.stone": "石头" });
    let en = json!({ "block.minecraft.dirt": "Dirt", "block.minecraft.stone": "Stone" });
    write_zip(
        &official,
        &[
            (WATER, official_water.clone()),
            (WATER_META, official_meta.clone()),
            (ZH_CN, zh.to_string().into_bytes()),
            (EN_US, en.to_string().into_bytes()),
        ],
    );

    // 测试的前提：没选包时水有动画，泥土是原来的名字
    let mut plain = jar(&official, &[]);
    assert_file(&mut plain, WATER_META, &official_meta, "没选包");
    assert_eq!(resource::lang(&plain, "zh_cn").get("block.minecraft.dirt").map(String::as_str), Some("泥土"), "没选包：{ZH_CN} 里泥土的名字");

    let still = block(100);
    write_zip(&dir.join("静水.zip"), &[good_mcmeta(), (WATER, still.clone())]);
    write_dir(&dir.join("改名"), &[good_mcmeta(), (ZH_CN, json!({ "block.minecraft.dirt": "新泥土" }).to_string().into_bytes())]);
    let (water, names) = (open(&dir.join("静水.zip")), open(&dir.join("改名")));

    let mut j = jar(&official, &[&water, &names]);
    assert_file(&mut j, WATER, &still, "选了 静水.zip 和 改名");
    assert!(j.read(WATER_META).is_err(), "静水.zip 换掉了 {WATER}、自己没有 .mcmeta，不应再读到官方的 {WATER_META}");

    let lang = resource::lang(&j, "zh_cn");
    let name = |k: &str| lang.get(k).map(String::as_str);
    assert_eq!(name("block.minecraft.dirt"), Some("新泥土"), "泥土应用 改名 包里 {ZH_CN} 的名字");
    assert_eq!(name("block.minecraft.stone"), Some("石头"), "改名 包的 {ZH_CN} 没写石头，应还是官方的名字");

    // 包里自己带了 .mcmeta 的用包的
    let own_meta = br#"{"animation":{"frametime":7}}"#.to_vec();
    let moving = png(16, 32, [101, 20, 30, 255]);
    write_zip(&dir.join("动水.zip"), &[good_mcmeta(), (WATER, moving.clone()), (WATER_META, own_meta.clone())]);
    let own = open(&dir.join("动水.zip"));
    let mut j = jar(&official, &[&own]);
    assert_file(&mut j, WATER, &moving, "选了 动水.zip");
    assert_file(&mut j, WATER_META, &own_meta, "选了 动水.zip（自己带 .mcmeta）");

    // 比贴图更靠上的层里的 .mcmeta 也认
    write_zip(&dir.join("只有动画.zip"), &[good_mcmeta(), (WATER_META, own_meta.clone())]);
    let only_meta = open(&dir.join("只有动画.zip"));
    let mut j = jar(&official, &[&only_meta]);
    assert_file(&mut j, WATER, &official_water, "选了 只有动画.zip");
    assert_file(&mut j, WATER_META, &own_meta, "选了 只有动画.zip（.mcmeta 在贴图上面的层）");
}

/// 能力 resource-packs / 需求「叠放的先后」/ 场景「两个包有同一张贴图」
#[test]
fn upper_pack_wins() {
    let dir = Temp::new("upper_pack_wins");
    let official = dir.join("official.jar");
    write_zip(&official, &[(DIRT, block(1)), (STONE, block(2)), (SAND, block(3))]);
    write_zip(&dir.join("甲.zip"), &[good_mcmeta(), (DIRT, block(11))]);
    write_dir(&dir.join("乙"), &[good_mcmeta(), (DIRT, block(21)), (STONE, block(22))]);
    let (a, b) = (open(&dir.join("甲.zip")), open(&dir.join("乙")));

    let mut j = jar(&official, &[&a, &b]);
    assert_file(&mut j, DIRT, &block(11), "从上到下是 甲.zip、乙，泥土应用 甲.zip 的");
    assert_file(&mut j, STONE, &block(22), "从上到下是 甲.zip、乙，石头应用 乙 的");
    assert_file(&mut j, SAND, &block(3), "从上到下是 甲.zip、乙，沙子应用官方的");

    let mut j = jar(&official, &[&b, &a]);
    assert_file(&mut j, DIRT, &block(21), "把 乙 移到最上面，泥土应用 乙 的");
}

/// 能力 resource-packs / 需求「叠放的先后」/ 场景「叠加层」
#[test]
fn last_matching_overlay_wins() {
    let dir = Temp::new("last_matching_overlay_wins");
    let official = dir.join("official.jar");
    write_zip(&official, &[(DIRT, block(1)), (STONE, block(2)), (SAND, block(3))]);

    // 最低格式不大于 64，照原版 PackFormat 的校验每条都要写 formats，并和 min_format、max_format 一致
    let entry = |name: &str, min: u32, max: u32| json!({ "directory": name, "formats": [min, max], "min_format": min, "max_format": max });
    let meta = json!({
        "pack": { "description": "叠加层", "pack_format": 46, "supported_formats": [46, 128], "min_format": 46, "max_format": 128 },
        "overlays": { "entries": [entry("o1", 46, 55), entry("o2", 76, 128), entry("o3", 90, 128)] },
    });
    let (o1, o2, o3) = (format!("o1/{DIRT}"), format!("o2/{DIRT}"), format!("o3/{DIRT}"));
    let (o1_sand, o2_stone) = (format!("o1/{SAND}"), format!("o2/{STONE}"));
    let files = [
        ("pack.mcmeta", meta.to_string().into_bytes()),
        (DIRT, block(10)),
        (o1.as_str(), block(11)),
        (o2.as_str(), block(12)),
        (o3.as_str(), block(13)),
        // 泥土只看得出第三条赢了；这两张看第二条也用上了、第一条没用上
        (STONE, block(20)),
        (o2_stone.as_str(), block(22)),
        (SAND, block(30)),
        (o1_sand.as_str(), block(31)),
    ];
    write_zip(&dir.join("叠加.zip"), &files);
    write_dir(&dir.join("叠加文件夹"), &files);

    for name in ["叠加.zip", "叠加文件夹"] {
        let p = open(&dir.join(name));
        assert_eq!(p.compat, Compat::Compatible, "测试的前提：{name} 的格式字段应合乎校验");
        let mut j = jar(&official, &[&p]);
        assert_file(&mut j, DIRT, &block(13), &format!("{name}：泥土应用第三条叠加层 o3 的"));
        assert_file(&mut j, STONE, &block(22), &format!("{name}：o3 没有石头，应用第二条 o2 的"));
        assert_file(&mut j, SAND, &block(30), &format!("{name}：o1 的范围 46 到 55 不含 97.1，沙子应用包根目录的"));
    }
}
