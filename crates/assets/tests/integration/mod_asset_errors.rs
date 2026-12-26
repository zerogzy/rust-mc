//! 模组资源出错时的回归测试（openspec 变更 mod-registry，design.md D9）。
//!
//! 这些不是规格场景测试，是统一审查第 2 轮 A10、A17 要求的回归测试：模组 jar 里的资源坏了时，
//! 走真实的调用路径（`bake_model`、`item_model`）确认照 26.3 的做法处理——不崩，画成缺失贴图
//! （`minecraft:missingno`）或缺失贴图的模型，日志写一条含那个引用的警告。
//! A10 对应规格 mod-resources「按命名空间读资源」里"找不到的模型 SHALL 用缺失贴图代替，日志写一条含有那个引用的警告"那半句。
//!
//! 约定（照 `../scenario/mod_resources.rs`）：
//! - 原版 jar 用 `assets::find_jar(None)` 找本机的；找不到时测试失败，不静默跳过。
//! - 假模组 jar（`rmc_test_a` 命名空间）在系统临时目录下的 `rmc-test-*` 里用 `zip` 现场拼，[`Temp`] 在测试结束时删掉；
//!   用 `modjar::Jars::scan` 建模组 jar 表，`Jar::with_mods(Box::leak(..))` 交给读取器。
//! - 警告用 `world::log::Capture` 收（它看得到所有线程的警告）。这里的测试都用同一个命名空间、同样的贴图名，
//!   为了不让并行的测试互相看到对方的警告，每个测试先拿 [`serial`] 的锁，一个一个跑。

use assets::Jar;
use assets::resource::{self, Face, MISSING};
use modjar::Jars;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use world::log::Capture;

/// 缺失贴图的模型的名字。
const MISSING_MODEL: &str = "minecraft:builtin/missing";

// ---------------- 辅助 ----------------

/// 本文件的测试一个一个跑（见文件头）。前一个测试失败把锁弄坏了也照样往下跑。
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-<名字>`，丢掉时连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 用这些条目拼一个 jar（zip，不压缩）。
fn write_jar(path: &Path, entries: &[(&str, &[u8])]) {
    let f = std::fs::File::create(path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 原版 jar 的读取器（第一次打开，之后都是 `another()`）。
fn vanilla() -> Jar {
    static BASE: OnceLock<Mutex<Jar>> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let p = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），这些测试要原版的父模型");
        Mutex::new(Jar::open(&p).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")))
    });
    base.lock().unwrap_or_else(|e| e.into_inner()).another()
}

/// 假模组 `rmc_test_a` 的 jar：`META-INF/neoforge.mods.toml` 加上给的 `assets/rmc_test_a/...` 条目。
/// 返回原版 + 这个 jar 的读取器；`Temp` 要留到测试结束（丢掉时删 jar）。
fn fake_mod(tag: &str, entries: &[(&str, &[u8])]) -> (Jar, Temp) {
    let dir = Temp::new(tag);
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    let mut all: Vec<(&str, &[u8])> = vec![("META-INF/neoforge.mods.toml", toml.as_bytes())];
    all.extend_from_slice(entries);
    write_jar(&dir.path().join("rmc-test-a.jar"), &all);
    let jars = Jars::scan(dir.path()).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_a").is_some(), "应认出假模组 rmc_test_a");
    (vanilla().with_mods(Box::leak(Box::new(jars))), dir)
}

/// 编一张 w×h 的 RGBA png（每个像素同一种颜色）。
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().expect("写 png 头");
        let data: Vec<u8> = (0..w * h).flat_map(|_| [200u8, 100, 50, 255]).collect();
        wr.write_image_data(&data).expect("写 png 数据");
    }
    out
}

/// 断言烘焙出来有面，且每个面都是缺失贴图。
fn assert_all_missing(faces: &[Face], what: &str) {
    assert!(!faces.is_empty(), "{what}：应画成缺失贴图的模型（有面），不是什么也没有");
    for f in faces {
        assert_eq!(f.texture, MISSING, "{what}：面都应是缺失贴图：{f:?}");
    }
}

/// 父模型是原版 `minecraft:block/cube_all`、`all` 用给的贴图的模型 json。
fn cube_all(texture: &str) -> Vec<u8> {
    format!(r#"{{"parent": "minecraft:block/cube_all", "textures": {{"all": "{texture}"}}}}"#).into_bytes()
}

// ---------------- 模型 ----------------

// A10：模型找不到 → 缺失贴图的模型，警告含模型引用
#[test]
fn missing_model_is_missingno() {
    let _g = serial();
    let (jar, _dir) = fake_mod("no-model", &[]);
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/nothing_here", 0, 0, false);
    assert_all_missing(&faces, "找不到的模型 rmc_test_a:block/nothing_here");
    assert!(log.has("rmc_test_a:block/nothing_here"), "日志里应有一条含 rmc_test_a:block/nothing_here 的警告，收到的：{:#?}", log.lines());
}

// 模型 json 坏了 → 缺失贴图的模型，警告含模型名
#[test]
fn broken_model_json_is_missingno() {
    let _g = serial();
    let (jar, _dir) = fake_mod("bad-json", &[("assets/rmc_test_a/models/block/bad.json", b"{ \"parent\": \"minecraft:block/cube_all\", ")]);
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/bad", 0, 0, false);
    assert_all_missing(&faces, "json 坏了的模型 rmc_test_a:block/bad");
    assert!(log.has("rmc_test_a:block/bad"), "日志里应有一条含 rmc_test_a:block/bad 的警告，收到的：{:#?}", log.lines());
}

// 模型引用的贴图名不合法 → 缺失贴图，警告含模型名
#[test]
fn invalid_texture_name_is_missingno() {
    let _g = serial();
    let model = cube_all("rmc_test_a:block/x|9");
    let (jar, _dir) = fake_mod("bad-tex-name", &[("assets/rmc_test_a/models/block/bad_tex.json", &model)]);
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/bad_tex", 0, 0, false);
    assert_all_missing(&faces, "贴图名不合法的模型 rmc_test_a:block/bad_tex");
    assert!(log.has("rmc_test_a:block/bad_tex"), "日志里应有一条含 rmc_test_a:block/bad_tex 的警告，收到的：{:#?}", log.lines());
}

// 父模型链成环 → 缺失贴图的模型，警告含模型名
#[test]
fn parent_cycle_is_missingno() {
    let _g = serial();
    let (jar, _dir) = fake_mod(
        "parent-cycle",
        &[
            ("assets/rmc_test_a/models/block/a.json", br#"{"parent": "rmc_test_a:block/b", "textures": {"all": "minecraft:block/stone"}}"#),
            ("assets/rmc_test_a/models/block/b.json", br#"{"parent": "rmc_test_a:block/a"}"#),
        ],
    );
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/a", 0, 0, false);
    assert_all_missing(&faces, "父模型链成环的模型 rmc_test_a:block/a");
    assert!(log.has("rmc_test_a:block/a"), "日志里应有一条含 rmc_test_a:block/a 的警告，收到的：{:#?}", log.lines());
}

// 父模型在原版里不存在 → 缺失贴图的模型，警告同时含模型名和父模型名
#[test]
fn missing_parent_is_missingno() {
    let _g = serial();
    let (jar, _dir) = fake_mod(
        "no-parent",
        &[("assets/rmc_test_a/models/block/orphan.json", br#"{"parent": "minecraft:block/no_such_parent", "textures": {"all": "minecraft:block/stone"}}"#)],
    );
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/orphan", 0, 0, false);
    assert_all_missing(&faces, "父模型不存在的模型 rmc_test_a:block/orphan");
    assert!(
        log.lines().iter().any(|l| l.contains("rmc_test_a:block/orphan") && l.contains("minecraft:block/no_such_parent")),
        "日志里应有一条同时含 rmc_test_a:block/orphan 和 minecraft:block/no_such_parent 的警告，收到的：{:#?}",
        log.lines()
    );
}

// ---------------- 动画贴图 ----------------

/// 用 `rmc_test_a:block/anim` 这张贴图（给的 png 和 .mcmeta）烘焙一个 cube_all 模型，返回面和这期间的警告。
fn bake_anim(tag: &str, image: &[u8], mcmeta: &[u8]) -> (Vec<Face>, Vec<String>) {
    let model = cube_all("rmc_test_a:block/anim");
    let (jar, _dir) = fake_mod(
        tag,
        &[
            ("assets/rmc_test_a/models/block/anim_cube.json", &model),
            ("assets/rmc_test_a/textures/block/anim.png", image),
            ("assets/rmc_test_a/textures/block/anim.png.mcmeta", mcmeta),
        ],
    );
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/anim_cube", 0, 0, false);
    (faces, log.lines())
}

// 动画贴图坏了（帧时长 0、某帧时长 0、mcmeta 坏 json 或顶层不是对象、texture 段坏了、高度不是宽度的整数倍）→ 不崩，面是缺失贴图，警告含贴图名
#[test]
fn broken_animation_is_missingno() {
    let _g = serial();
    let tall = png(16, 32);
    let odd = png(16, 24);
    let cases: [(&str, &[u8], &[u8]); 6] = [
        ("frametime-0", &tall, br#"{"animation":{"frametime":0}}"#),
        ("frame-time-0", &tall, br#"{"animation":{"frames":[{"index":0,"time":0}]}}"#),
        ("bad-mcmeta", &tall, b"{\"animation\": {"),
        ("16x24", &odd, br#"{"animation":{}}"#),
        // 统一审查第 3 轮 A21：顶层不是对象、texture 段坏了（26.3 SpriteResourceLoader 一样记错误、用缺失贴图）
        ("top-array", &tall, b"[]"),
        ("bad-texture-section", &tall, br#"{"texture":{"mipmap_strategy":"bogus"}}"#),
    ];
    for (tag, image, mcmeta) in cases {
        let (faces, lines) = bake_anim(tag, image, mcmeta);
        assert_all_missing(&faces, &format!("动画贴图坏了（{tag}）"));
        assert!(
            lines.iter().any(|l| l.contains("rmc_test_a:block/anim")),
            "动画贴图坏了（{tag}）：日志里应有一条含 rmc_test_a:block/anim 的警告，收到的：{lines:#?}"
        );
    }
}

// 对照：正常的横排动画贴图（32×16，宽度是高度的整数倍）照常用，不写警告
#[test]
fn horizontal_animation_is_ok() {
    let _g = serial();
    let (faces, lines) = bake_anim("horizontal", &png(32, 16), br#"{"animation":{}}"#);
    assert!(!faces.is_empty(), "正常的动画贴图应有面");
    for f in &faces {
        assert_eq!(f.texture, "rmc_test_a:block/anim", "正常的横排动画贴图不应换成缺失贴图：{f:?}");
    }
    assert!(!lines.iter().any(|l| l.contains("rmc_test_a:block/anim")), "正常的动画贴图不应有关于它的警告：{lines:#?}");
}

// ---------------- 物品模型定义 ----------------

// 物品模型定义坏了（坏 json、认不得的模型类型）→ 缺失贴图的模型，警告含物品 id
#[test]
fn broken_item_definition_is_missing_model() {
    let _g = serial();
    let cases: [(&str, &[u8]); 2] = [("item-bad-json", b"{ \"model\": "), ("item-unknown-type", br#"{"model":{"type":"rmc_test_a:unknown"}}"#)];
    for (tag, def) in cases {
        let (jar, _dir) = fake_mod(tag, &[("assets/rmc_test_a/items/x.json", def)]);
        let log = Capture::start();
        let item = resource::item_model(&jar, "rmc_test_a:x");
        assert_eq!(item.as_deref(), Some(MISSING_MODEL), "物品模型定义坏了（{tag}）：模型应是缺失贴图的模型");
        assert!(log.has("rmc_test_a:x"), "物品模型定义坏了（{tag}）：日志里应有一条含 rmc_test_a:x 的警告，收到的：{:#?}", log.lines());
    }
}
