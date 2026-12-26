//! 场景测试：mod-resources 的「按命名空间读资源」「方块状态和模型的写法」「物品模型」「语言」，以及「jar 缺了或者版本不对」的
//! "没放窗户的 jar" 里方块、物品名、模型三条（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/specs/mod-resources/spec.md`，design.md D9、D13）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 原版 jar 用 `assets::find_jar(None)` 找本机的；找不到时测试失败（这些场景都要原版的父模型、贴图），不静默跳过。
//! - 窗户 jar 从 `modtest::windows_jar()` 拿（本机 `run/mods/`，只读）；模组 jar 表用 `modjar::Jars::scan` 自己建，
//!   `Jar::with_mods(Box::leak(..))` 交给读取器，不装全局的 `modjar::install`。
//! - 方块状态编号要窗户的方块：这个测试二进制里用 `modtest::install_mods(&[&mcwwindows::MOD])` 装一次全局注册表
//!   （[`setup`]，每个测试最先调，免得别的代码先碰 `reg()` 自动装了不带模组的表）。
//! - 假模组 jar（`rmc_test_a` 命名空间）在系统临时目录下的 `rmc-test-*` 里用 `zip` 现场拼，[`Temp`] 在测试结束时删掉。
//! - 警告用 `world::log::Capture` 收，按"有一条含某个字符串"断言。

use assets::Jar;
use assets::resource::{self, Face, MISSING, StateModel};
use modjar::Jars;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use world::BlockId;
use world::log::Capture;

// ---------------- 辅助 ----------------

/// 装上带窗户模组的全局注册表（一个测试二进制只装一次）。装不上时 panic，写明原因。
fn setup() {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&modtest::mcwwindows::MOD])) {
        panic!("装不上带窗户模组的注册表：{e}");
    }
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
        let p = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），这些场景要原版的父模型和贴图");
        Mutex::new(Jar::open(&p).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")))
    });
    base.lock().unwrap_or_else(|e| e.into_inner()).another()
}

/// 只有窗户 jar 的模组 jar 表（扫 `run/mods/`，只留 mcwwindows），建一次。
fn windows_jars() -> &'static Jars {
    static J: OnceLock<&'static Jars> = OnceLock::new();
    J.get_or_init(|| {
        let jar = modtest::windows_jar();
        let dir = jar.parent().expect("窗户 jar 应在 run/mods 目录里");
        let mut j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
        j.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
        assert!(j.by_mod("mcwwindows").is_some(), "run/mods 里应认出窗户模组");
        Box::leak(Box::new(j))
    })
}

/// 原版 jar + 窗户 jar 的读取器。
fn with_windows() -> Jar {
    vanilla().with_mods(windows_jars())
}

/// 原版 jar + 空的模组 jar 表（"模组目录是空的"）。
fn without_mods() -> Jar {
    static EMPTY: OnceLock<&'static Jars> = OnceLock::new();
    vanilla().with_mods(EMPTY.get_or_init(|| Box::leak(Box::new(Jars::empty()))))
}

/// 按完整名字取方块状态（`mcwwindows:oak_window[facing=north,part=base]`），每个属性都要真的设上。
fn state(name: &str) -> BlockId {
    setup();
    let r = world::reg();
    let id = r.parse(name).unwrap_or_else(|| panic!("注册表里查不到 {name}"));
    let props = name.split_once('[').map_or("", |(_, p)| p.trim_end_matches(']'));
    for kv in props.split(',').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        assert_eq!(r.get(id, k), Some(v), "{name} 的属性 {k}");
    }
    id
}

/// 方块状态选中的唯一一个模型。
fn only_model(jar: &Jar, name: &str) -> StateModel {
    let m = resource::state_models(jar, state(name));
    assert_eq!(m.len(), 1, "{name} 应只选中一个模型，实际 {m:?}");
    m[0].clone()
}

/// 方向编号（E W UP DOWN S N）绕 x 轴转 180° 以后的方向。
const ROT_X180: [usize; 6] = [0, 1, 3, 2, 5, 4];

/// 一个面比较用的样子：方向、贴图、层、四个角（取到 1e-4，排好序，跟顶点顺序无关）。
type FaceKey = (usize, String, bool, bool, Vec<[i64; 3]>);

fn key(f: &Face) -> FaceKey {
    let mut c: Vec<[i64; 3]> = f.pos.iter().map(|p| p.map(|v| (v * 10000.0).round() as i64)).collect();
    c.sort();
    (f.dir, f.texture.clone(), f.translucent, f.cutout, c)
}

fn keys(faces: &[Face]) -> Vec<FaceKey> {
    let mut k: Vec<FaceKey> = faces.iter().map(key).collect();
    k.sort();
    k
}

// ---------------- 按命名空间读资源 ----------------

// mod-resources / 按命名空间读资源 / 模组模型的父模型在原版
#[test]
fn mod_model_parent_and_textures_cross_namespace() {
    let jar = with_windows();
    let m = only_model(&jar, "mcwwindows:oak_window[facing=north,part=base]");
    assert_eq!(m, StateModel { model: "mcwwindows:block/resizeable/oak_single".into(), x: 0, y: 0, uvlock: false });
    let log = Capture::start();
    let faces = resource::bake_model(&jar, &m.model, m.x, m.y, m.uvlock);
    assert!(!faces.is_empty(), "烘焙 {} 应有面", m.model);
    for f in &faces {
        assert_ne!(f.texture, MISSING, "{} 不应有缺失贴图的面：{f:?}", m.model);
        assert!(f.texture.starts_with("mcwwindows:") || f.texture.starts_with("minecraft:"), "贴图应在 mcwwindows 或 minecraft 命名空间下：{}", f.texture);
    }
    // 这个模型用到了两个命名空间的贴图（框是原版的橡木原木，玻璃是窗户的）
    assert!(faces.iter().any(|f| f.texture == "minecraft:block/oak_log"), "应有面用 minecraft:block/oak_log");
    assert!(faces.iter().any(|f| f.texture == "mcwwindows:block/glass"), "应有面用 mcwwindows:block/glass");
    assert!(!log.has("oak_single"), "烘焙 oak_single 不应有关于它的警告：{:#?}", log.lines());
}

// mod-resources / 按命名空间读资源 / 模组模型的父模型在原版（父模型直接是原版的 `minecraft:block/cube_all`：单向玻璃）
#[test]
fn mod_model_with_vanilla_parent() {
    let jar = with_windows();
    let m = only_model(&jar, "mcwwindows:one_way_glass[facing=east]");
    assert_eq!(m.model, "mcwwindows:block/window/one_way_glass");
    let faces = resource::bake_model(&jar, &m.model, m.x, m.y, m.uvlock);
    // 元素来自原版的 block/cube（cube_all 的父模型）：六个整面
    assert_eq!(faces.len(), 6, "父模型 minecraft:block/cube_all 应给出 6 个面：{faces:?}");
    let mut dirs: Vec<usize> = faces.iter().map(|f| f.dir).collect();
    dirs.sort();
    assert_eq!(dirs, [0, 1, 2, 3, 4, 5]);
    for f in &faces {
        assert_ne!(f.texture, MISSING, "不应有缺失贴图的面：{f:?}");
        assert!(f.texture.starts_with("mcwwindows:block/"), "贴图应是窗户的：{}", f.texture);
    }
}

// mod-resources / 按命名空间读资源 / 引用了不存在的贴图
#[test]
fn missing_texture_uses_missingno() {
    let dir = Temp::new("rmc-test-a-jar");
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    // 底面引用 rmc_test_a:block/nothing（jar 里没有这张图），其余面用原版的石头；父模型是原版的 block/cube
    let model = br#"{
        "parent": "minecraft:block/cube",
        "textures": {
            "particle": "minecraft:block/stone",
            "down": "rmc_test_a:block/nothing",
            "up": "minecraft:block/stone",
            "north": "minecraft:block/stone",
            "south": "minecraft:block/stone",
            "west": "minecraft:block/stone",
            "east": "minecraft:block/stone"
        }
    }"#;
    write_jar(&dir.path().join("rmc-test-a.jar"), &[("META-INF/neoforge.mods.toml", toml.as_bytes()), ("assets/rmc_test_a/models/block/broken.json", model)]);
    let jars = Jars::scan(dir.path()).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_a").is_some(), "应认出假模组 rmc_test_a");
    let jar = vanilla().with_mods(Box::leak(Box::new(jars)));
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/broken", 0, 0, false);
    assert_eq!(faces.len(), 6, "父模型 minecraft:block/cube 应给出 6 个面：{faces:?}");
    for f in &faces {
        if f.dir == 3 {
            assert_eq!(f.texture, MISSING, "引用了不存在的贴图的面（底面）应用缺失贴图");
        } else {
            assert_eq!(f.texture, "minecraft:block/stone", "其余的面照常：{f:?}");
        }
    }
    assert!(log.has("rmc_test_a:block/nothing"), "日志里应有一条含 rmc_test_a:block/nothing 的警告，收到的：{:#?}", log.lines());
}

// ---------------- 方块状态和模型的写法 ----------------

/// 16×16 的 RGBA PNG，像素 (x, y) 的透明度是 `alpha(x, y)`（颜色固定灰色）。
fn png_16(alpha: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut data = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            data.extend_from_slice(&[180, 180, 180, alpha(x, y)]);
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 16, 16);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().expect("写 PNG 头");
        w.write_image_data(&data).expect("写 PNG 数据");
    }
    out
}

/// 在 `dir` 里拼一个假模组 `rmc_test_a` 的 jar（`entries` 是 `assets/rmc_test_a/` 下的条目），返回原版 + 这个 jar 的读取器。
fn rmc_test_a(dir: &Temp, entries: &[(&str, &[u8])]) -> Jar {
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    let names: Vec<String> = entries.iter().map(|(n, _)| format!("assets/rmc_test_a/{n}")).collect();
    let mut all: Vec<(&str, &[u8])> = vec![("META-INF/neoforge.mods.toml", toml.as_bytes())];
    all.extend(names.iter().zip(entries).map(|(n, (_, b))| (n.as_str(), *b)));
    write_jar(&dir.path().join("rmc-test-a.jar"), &all);
    let jars = Jars::scan(dir.path()).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_a").is_some(), "应认出假模组 rmc_test_a");
    vanilla().with_mods(Box::leak(Box::new(jars)))
}

/// 面在哪一层：实心、镂空、半透明三选一，标志位不对（两个都设）时 panic。
#[derive(Debug, PartialEq)]
enum Layer {
    Solid,
    Cutout,
    Translucent,
}

fn layer(f: &Face) -> Layer {
    match (f.cutout, f.translucent) {
        (false, false) => Layer::Solid,
        (true, false) => Layer::Cutout,
        (false, true) => Layer::Translucent,
        (true, true) => panic!("面不应同时在镂空层和半透明层：{f:?}"),
    }
}

/// 父模型是原版 `minecraft:block/cube_all`、贴图 `all` 是 `tex` 的模型 JSON，`extra` 是额外的顶层字段（以逗号开头或空）。
fn cube_all(tex: &str, extra: &str) -> Vec<u8> {
    format!(r#"{{"parent": "minecraft:block/cube_all", "textures": {{"all": "{tex}", "particle": "{tex}"}}{extra}}}"#).into_bytes()
}

// mod-resources / 方块状态和模型的写法 / 半透明的模型画在半透明层
#[test]
fn translucent_model_goes_to_translucent_layer() {
    let dir = Temp::new("translucent");
    // 模型没写 render_type，贴图每个像素的透明度都是 128
    let tex = png_16(|_, _| 128);
    let model = cube_all("rmc_test_a:block/glass", "");
    let jar = rmc_test_a(&dir, &[("textures/block/glass.png", &tex), ("models/block/glass.json", &model)]);
    let faces = resource::bake_model(&jar, "rmc_test_a:block/glass", 0, 0, false);
    assert_eq!(faces.len(), 6, "父模型 minecraft:block/cube_all 应给出 6 个面：{faces:?}");
    for f in &faces {
        assert_eq!(f.texture, "rmc_test_a:block/glass", "面应用测试模组的贴图：{f:?}");
        assert_eq!(layer(f), Layer::Translucent, "贴图全是半透明像素的面应在半透明层：{f:?}");
    }
}

// mod-resources / 方块状态和模型的写法 / 写了 render_type 也按贴图分层
#[test]
fn render_type_is_ignored() {
    let dir = Temp::new("render-type");
    // 模型写着 "render_type": "minecraft:translucent"，贴图每个像素的透明度都是 255
    let tex = png_16(|_, _| 255);
    let model = cube_all("rmc_test_a:block/opaque", r#", "render_type": "minecraft:translucent""#);
    let jar = rmc_test_a(&dir, &[("textures/block/opaque.png", &tex), ("models/block/opaque.json", &model)]);
    let log = Capture::start();
    let faces = resource::bake_model(&jar, "rmc_test_a:block/opaque", 0, 0, false);
    assert_eq!(faces.len(), 6, "父模型 minecraft:block/cube_all 应给出 6 个面：{faces:?}");
    for f in &faces {
        assert_eq!(f.texture, "rmc_test_a:block/opaque", "面应用测试模组的贴图：{f:?}");
        assert_eq!(layer(f), Layer::Solid, "贴图全不透明的面应在实心层，不管模型写的 render_type：{f:?}");
    }
    assert!(!log.has("render_type"), "日志里不应有关于 render_type 的警告：{:#?}", log.lines());
}

// mod-resources / 方块状态和模型的写法 / 一个模型里的面各算各的
#[test]
fn faces_layered_independently() {
    let dir = Temp::new("per-face");
    // 左半（x 0～7）255；右上（x 8～15，y 0～7）0；右下（x 8～15，y 8～15）128
    let tex = png_16(|x, y| if x < 8 { 255 } else if y < 8 { 0 } else { 128 });
    // 四个面都用这张贴图，uv 依次 [0,0,8,16]（北）、[8,0,16,8]（东）、[8,8,16,16]（南）、[0,0,16,16]（西）
    let model = br##"{
        "textures": {"t": "rmc_test_a:block/mixed", "particle": "rmc_test_a:block/mixed"},
        "elements": [{
            "from": [0, 0, 0], "to": [16, 16, 16],
            "faces": {
                "north": {"uv": [0, 0, 8, 16], "texture": "#t"},
                "east": {"uv": [8, 0, 16, 8], "texture": "#t"},
                "south": {"uv": [8, 8, 16, 16], "texture": "#t"},
                "west": {"uv": [0, 0, 16, 16], "texture": "#t"}
            }
        }]
    }"##;
    let jar = rmc_test_a(&dir, &[("textures/block/mixed.png", &tex), ("models/block/mixed.json", model)]);
    let faces = resource::bake_model(&jar, "rmc_test_a:block/mixed", 0, 0, false);
    assert_eq!(faces.len(), 4, "模型有四个面：{faces:?}");
    // 方向编号 E W UP DOWN S N
    let of = |dir: usize| {
        let f: Vec<&Face> = faces.iter().filter(|f| f.dir == dir).collect();
        assert_eq!(f.len(), 1, "方向 {dir} 应正好一个面：{faces:?}");
        assert_eq!(f[0].texture, "rmc_test_a:block/mixed", "面应用测试模组的贴图：{:?}", f[0]);
        layer(f[0])
    };
    assert_eq!(of(5), Layer::Solid, "uv [0,0,8,16] 只盖住透明度 255 的像素，应在实心层");
    assert_eq!(of(0), Layer::Cutout, "uv [8,0,16,8] 只盖住透明度 0 的像素，应在镂空层");
    assert_eq!(of(4), Layer::Translucent, "uv [8,8,16,16] 盖住透明度 128 的像素，应在半透明层");
    assert_eq!(of(1), Layer::Translucent, "uv [0,0,16,16] 盖住了透明度 128 的像素，应在半透明层");
}

// mod-resources / 方块状态和模型的写法 / force_translucent
#[test]
fn force_translucent_goes_to_translucent_layer() {
    let dir = Temp::new("force");
    let tex = png_16(|_, _| 255);
    // 北面的贴图引用写了 force_translucent；对照：南面用同一张贴图的普通引用
    let model = br##"{
        "textures": {
            "f": {"sprite": "rmc_test_a:block/solid", "force_translucent": true},
            "p": "rmc_test_a:block/solid",
            "particle": "rmc_test_a:block/solid"
        },
        "elements": [{
            "from": [0, 0, 0], "to": [16, 16, 16],
            "faces": {
                "north": {"texture": "#f"},
                "south": {"texture": "#p"}
            }
        }]
    }"##;
    let jar = rmc_test_a(&dir, &[("textures/block/solid.png", &tex), ("models/block/force.json", model)]);
    let faces = resource::bake_model(&jar, "rmc_test_a:block/force", 0, 0, false);
    assert_eq!(faces.len(), 2, "模型有两个面：{faces:?}");
    let north = faces.iter().find(|f| f.dir == 5).expect("应有北面");
    let south = faces.iter().find(|f| f.dir == 4).expect("应有南面");
    assert_eq!(north.texture, "rmc_test_a:block/solid", "北面应用测试模组的贴图：{north:?}");
    assert_eq!(layer(north), Layer::Translucent, "贴图引用写了 force_translucent 的面应在半透明层：{north:?}");
    assert_eq!(south.texture, "rmc_test_a:block/solid", "南面应用测试模组的贴图：{south:?}");
    assert_eq!(layer(south), Layer::Solid, "对照：同一张不透明贴图的普通引用应在实心层：{south:?}");
}

// mod-resources / 方块状态和模型的写法 / 变体旋转
#[test]
fn variant_x_rotation() {
    let jar = with_windows();
    let m = only_model(&jar, "mcwwindows:oak_window[facing=north,part=bottom]");
    assert_eq!(m, StateModel { model: "mcwwindows:block/resizeable/oak_top".into(), x: 180, y: 0, uvlock: false });
    let got = resource::bake_model(&jar, &m.model, m.x, m.y, m.uvlock);
    // 期望：不转的 oak_top，每个面的四个角绕 x 轴（过方块中心）转 180°：(x, y, z) → (x, 1 − y, 1 − z)，朝向跟着转
    let flat = resource::bake_model(&jar, "mcwwindows:block/resizeable/oak_top", 0, 0, false);
    assert!(!flat.is_empty());
    let want: Vec<Face> = flat
        .iter()
        .map(|f| Face { pos: f.pos.map(|p| [p[0], 1.0 - p[1], 1.0 - p[2]]), dir: ROT_X180[f.dir], ..f.clone() })
        .collect();
    assert_eq!(keys(&got), keys(&want), "x: 180 的变体应等于把 oak_top 绕 x 轴转 180°");
    // 确实转了（oak_top 不是上下、前后对称的）
    assert_ne!(keys(&got), keys(&flat), "oak_top 转 180° 以后应和不转的不一样");
}

// ---------------- 物品模型 ----------------

// mod-resources / 物品模型 / 窗户物品
#[test]
fn window_item_model() {
    let jar = with_windows();
    assert_eq!(resource::item_model(&jar, "mcwwindows:oak_window").as_deref(), Some("mcwwindows:block/resizeable/oak_single"));
}

// ---------------- 语言 ----------------

// mod-resources / 语言 / 没有简体中文时用英文
#[test]
fn falls_back_to_en_us() {
    let jar = with_windows();
    let zh = resource::lang(&jar, "zh_cn");
    assert_eq!(zh.get("item.mcwwindows.oak_window").map(String::as_str), Some("Resizeable Oak Window"));
    assert_eq!(zh.get("item.mcwwindows.hammer").map(String::as_str), Some("Window Hammer"));
}

// ---------------- jar 缺了或者版本不对 ----------------

// mod-resources / jar 缺了或者版本不对 / 没放窗户的 jar（能查到方块）
#[test]
fn missing_jar_block_still_registered() {
    // 模组列表里有 mcwwindows：建注册表（不装全局）
    let rules = modtest::RulesDir::new();
    let built = modtest::sim::hooks::build_all(&[&modtest::mcwwindows::MOD], &modtest::sim::hooks::Env { rules_dir: rules.path().to_path_buf() })
        .unwrap_or_else(|e| panic!("没放窗户的 jar 时应照常启动，结果报错：{e}"));
    let r = &built.registry;
    let b = r.find("mcwwindows:oak_window").expect("应能查到方块 mcwwindows:oak_window");
    assert_eq!(b.ident.as_str(), "mcwwindows:oak_window");
    assert!(r.item("mcwwindows:oak_window").is_some(), "物品 mcwwindows:oak_window 也照样注册");
}

// mod-resources / jar 缺了或者版本不对 / 没放窗户的 jar（物品名显示翻译键）
#[test]
fn missing_jar_item_name_is_translation_key() {
    let jar = without_mods();
    let key = "item.mcwwindows.oak_window";
    for code in ["en_us", "zh_cn"] {
        let table = resource::lang(&jar, code);
        assert!(!table.is_empty(), "原版的翻译（{code}）应照样有");
        assert_eq!(table.get(key), None, "模组目录是空的时 {code} 里不应有 {key}");
        // 查不到就显示翻译键本身（照原版）
        let shown = table.get(key).map_or(key, String::as_str);
        assert_eq!(shown, key);
    }
}

// mod-resources / jar 缺了或者版本不对 / 没放窗户的 jar（模型是缺失贴图的模型）
#[test]
fn missing_jar_model_is_missingno() {
    let jar = without_mods();
    // 缺失贴图的模型的名字（接口约定：找不到方块状态或物品模型定义时给的就是它）
    const MISSING_MODEL: &str = "minecraft:builtin/missing";
    let name = "mcwwindows:oak_window[facing=north,part=base]";
    let id = state(name);

    // 方块：方块状态文件在 jar 里，jar 没放就找不到 → 选中的是缺失贴图的模型，日志写一条含方块 id 的警告
    let log = Capture::start();
    let models = resource::state_models(&jar, id);
    assert_eq!(models, vec![StateModel { model: MISSING_MODEL.into(), x: 0, y: 0, uvlock: false }], "{name} 应只选中缺失贴图的模型");
    assert!(log.has("mcwwindows:oak_window"), "日志里应有一条含 mcwwindows:oak_window 的警告，收到的：{:#?}", log.lines());
    drop(log);

    // 照真实路径把选中的模型烘焙出来：有面，面都是缺失贴图；缺失贴图的模型本身不算"找不到"，不再写警告
    let m = &models[0];
    let log = Capture::start();
    let faces = resource::bake_model(&jar, &m.model, m.x, m.y, m.uvlock);
    assert!(!faces.is_empty(), "找不到方块状态的方块应画成缺失贴图的模型（有面），不是什么也没有");
    for f in &faces {
        assert_eq!(f.texture, MISSING, "缺失贴图的模型的面都应是缺失贴图：{f:?}");
    }
    assert!(!log.has(MISSING_MODEL), "烘焙缺失贴图的模型不应写「找不到」的警告：{:#?}", log.lines());
    drop(log);

    // 物品：物品模型定义在 jar 里，jar 没放就找不到 → 物品模型是缺失贴图的模型，日志写一条含物品 id 的警告
    let log = Capture::start();
    let item = resource::item_model(&jar, "mcwwindows:oak_window");
    assert_eq!(item.as_deref(), Some(MISSING_MODEL), "没放 jar 时物品 mcwwindows:oak_window 的模型应是缺失贴图的模型");
    assert!(log.has("mcwwindows:oak_window"), "日志里应有一条含物品 id mcwwindows:oak_window 的警告，收到的：{:#?}", log.lines());
    drop(log);

    // 同样把物品给的模型名烘焙出来：有面，面都是缺失贴图
    let item = item.unwrap();
    let faces = resource::bake_model(&jar, &item, 0, 0, false);
    assert!(!faces.is_empty(), "找不到模型定义的物品应画成缺失贴图的模型（有面）");
    for f in &faces {
        assert_eq!(f.texture, MISSING, "物品的缺失贴图模型的面都应是缺失贴图：{f:?}");
    }
}
