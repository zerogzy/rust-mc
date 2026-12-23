//! 场景测试：能力 `client-extensions` 里要客户端真实状态的场景（openspec 变更 mod-client-ui，design.md D12）。
//! 纯逻辑的场景（注册、层的顺序、报错）在 `crates/modapi/tests/scenario_client_extensions.rs`。

use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::gui::modgfx::ModGfx;
use gfx::GuiVertex;
use modapi::client::GuiGraphics;
use std::io::Write;
use std::path::{Path, PathBuf};

// ---------------- 画图接口的辅助：临时目录、现场拼的 jar ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<测试名>`，丢掉时删除（测试失败 panic 时也删）。
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{test}", std::process::id()));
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
        // 模组 jar 表被 Box::leak 了，文件句柄还开着；Rust 打开文件带 FILE_SHARE_DELETE，删不掉也不影响结果
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 用这些条目拼一个 jar（zip，不压缩）。
fn write_jar(path: &Path, entries: &[(&str, &[u8])]) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).expect("建 jar 所在目录");
    }
    let f = std::fs::File::create(path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 编一张 w×h 的 RGBA png，像素由 `px(x, y)` 给。
fn png_rgba(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            data.extend_from_slice(&px(x, y));
        }
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().expect("写 png 头");
        wr.write_image_data(&data).expect("写 png 像素");
    }
    out
}

/// 测试模组 `rmc_test_a` 的 jar 放进 `dir`，扫出模组 jar 表（leak 成 `&'static`，给 `Gui::mod_jars` 用）。
/// jar 里有 256×256 的 `assets/rmc_test_a/textures/gui/icons.png`。
fn test_mod_jars(dir: &Path) -> &'static modjar::Jars {
    let toml = b"modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0.0\"\ndisplayName=\"rmc test a\"\n";
    let icons = png_rgba(256, 256, |x, y| [x as u8, y as u8, 128, 255]);
    write_jar(&dir.join("rmc_test_a-1.0.0.jar"), &[("META-INF/neoforge.mods.toml", toml), ("assets/rmc_test_a/textures/gui/icons.png", &icons)]);
    let jars = modjar::Jars::scan(dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    assert!(jars.by_mod("rmc_test_a").is_some(), "测试 jar 应被认成模组 rmc_test_a");
    Box::leak(Box::new(jars))
}

/// 假的原版 jar（放在 `dir` 的子目录里，不让 `Jars::scan` 扫到），只有 `entries` 这几个条目。
fn fake_vanilla(dir: &Path, entries: &[(&str, &[u8])]) -> assets::Jar {
    let p = dir.join("vanilla").join("client.jar");
    write_jar(&p, entries);
    assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0))
}

/// `verts` 里一段顶点的 (位置最小, 位置最大, uv 最小, uv 最大)。
fn bounds(v: &[GuiVertex]) -> ([f32; 2], [f32; 2], [f32; 2], [f32; 2]) {
    let mut r = ([f32::MAX; 2], [f32::MIN; 2], [f32::MAX; 2], [f32::MIN; 2]);
    for p in v {
        for i in 0..2 {
            r.0[i] = r.0[i].min(p.pos[i]);
            r.1[i] = r.1[i].max(p.pos[i]);
            r.2[i] = r.2[i].min(p.uv[i]);
            r.3[i] = r.3[i].max(p.uv[i]);
        }
    }
    r
}

/// 界面缩放 2：屏幕像素 = GUI 坐标 × 2，顺带查实现有没有按缩放换算。
const SCALE: f32 = 2.0;

/// client-extensions / 画图接口 / 模组贴图的一块
#[test]
fn draw_mod_texture_region() {
    let tmp = Temp::new("draw_mod_texture_region");
    let mut gui = Gui::new(None, None, "en_us");
    gui.mod_jars = Some(test_mod_jars(tmp.path()));
    let mut cv = Canvas::new(SCALE, gui.atlas.white);
    let before = cv.verts.len();
    ModGfx::new(&mut gui, &mut cv).blit("rmc_test_a:textures/gui/icons.png", 10, 20, 9.0, 0.0, 9, 9, 256, 256, 0xFFFF_FFFF);
    assert_eq!(cv.verts.len(), before + 6, "应多画一个四边形（6 个顶点）");
    let r: Rect = gui.mod_texture("rmc_test_a:textures/gui/icons.png").expect("测试 jar 里的 icons.png 应能放进图集");
    assert_eq!((r.w, r.h), (256, 256), "整张 256×256 的图在图集里");
    let (p0, p1, uv0, uv1) = bounds(&cv.verts[before..]);
    assert_eq!([p0[0] / SCALE, p0[1] / SCALE, p1[0] / SCALE, p1[1] / SCALE], [10.0, 20.0, 19.0, 29.0], "四边形从 (10, 20) 到 (19, 29)（GUI 像素）");
    let (x, y) = (r.x as f32, r.y as f32);
    assert_eq!([uv0[0], uv0[1], uv1[0], uv1[1]], [x + 9.0, y, x + 18.0, y + 9.0], "取的是这张图 x 在 9 到 18、y 在 0 到 9 的那一块");
}

/// client-extensions / 画图接口 / 原版精灵
#[test]
fn draw_vanilla_sprite() {
    let tmp = Temp::new("draw_vanilla_sprite");
    let food = png_rgba(9, 9, |x, y| [200, (x * 20) as u8, (y * 20) as u8, 255]);
    let jar = fake_vanilla(tmp.path(), &[("assets/minecraft/textures/gui/sprites/hud/food_full.png", &food)]);
    let mut gui = Gui::new(Some(jar), None, "en_us");
    let mut cv = Canvas::new(SCALE, gui.atlas.white);
    let before = cv.verts.len();
    ModGfx::new(&mut gui, &mut cv).blit_sprite("minecraft:hud/food_full", 5, 5, 9, 9, 0xFFFF_FFFF);
    assert_eq!(cv.verts.len(), before + 6, "应多画一个四边形（6 个顶点）");
    let r = gui.sprite("hud/food_full").expect("假的原版 jar 里有 hud/food_full");
    assert_eq!((r.w, r.h), (9, 9));
    let (p0, p1, uv0, uv1) = bounds(&cv.verts[before..]);
    assert_eq!([p0[0] / SCALE, p0[1] / SCALE, p1[0] / SCALE, p1[1] / SCALE], [5.0, 5.0, 14.0, 14.0], "四边形从 (5, 5) 到 (14, 14)（GUI 像素）");
    let (x, y) = (r.x as f32, r.y as f32);
    assert_eq!([uv0[0], uv0[1], uv1[0], uv1[1]], [x, y, x + r.w as f32, y + r.h as f32], "用的是原版 hud/food_full 精灵在图集里的那一块");
}

/// client-extensions / 画图接口 / 找不到的贴图
#[test]
fn missing_texture_warns_once() {
    let tmp = Temp::new("missing_texture_warns_once");
    let mut gui = Gui::new(None, None, "en_us");
    gui.mod_jars = Some(test_mod_jars(tmp.path()));
    let mut cv = Canvas::new(SCALE, gui.atlas.white);
    let log = world::log::Capture::start();
    let before = cv.verts.len();
    let name = "rmc_test_a:textures/gui/none.png";
    {
        let mut g = ModGfx::new(&mut gui, &mut cv);
        g.blit(name, 10, 20, 0.0, 0.0, 9, 9, 256, 256, 0xFFFF_FFFF);
        g.blit(name, 10, 20, 0.0, 0.0, 9, 9, 256, 256, 0xFFFF_FFFF);
    }
    assert_eq!(cv.verts.len(), before, "找不到的贴图不画");
    // 并行的测试会看到别人的警告：按"含这个名字的有几条"查
    let n = log.lines().iter().filter(|l| l.contains(name)).count();
    assert_eq!(n, 1, "同一个名字只警告一次，收到的警告：{:?}", log.lines());
}

/// client-extensions / 画图接口 / 文字宽度
///
/// 字体用假的原版 jar 里的位图字体（`font/include/default.json`）：`x`、`1`、`0` 三个字，每格 6×8、左边 5 列有像素，
/// 所以每个字的步进（`Font.width` 加的）是 6、字形四边形也是 6 宽，三个字形首尾相接，总宽就是 18。
/// 没有字体时 `Font::load_empty` 每个字画 5 宽的缺字框、步进 6，四边形的总宽（17）本来就和宽度（18）不等，不拿它测。
#[test]
fn text_width_matches_drawn() {
    let tmp = Temp::new("text_width_matches_drawn");
    let font_json = br#"{"providers":[{"type":"bitmap","file":"minecraft:font/rmc_test.png","ascent":7,"chars":["x10"]}]}"#;
    let font_png = png_rgba(18, 8, |x, _| if x % 6 < 5 { [255, 255, 255, 255] } else { [0, 0, 0, 0] });
    let jar = fake_vanilla(tmp.path(), &[("assets/minecraft/font/include/default.json", font_json), ("assets/minecraft/textures/font/rmc_test.png", &font_png)]);
    let mut gui = Gui::new(Some(jar), None, "en_us");
    let mut cv = Canvas::new(SCALE, gui.atlas.white);
    let before = cv.verts.len();
    let w = {
        let mut g = ModGfx::new(&mut gui, &mut cv);
        let w = g.text_width("x10");
        g.text("x10", 0, 0, 0xFFFF_FFFF, false);
        w
    };
    let quads = &cv.verts[before..];
    assert_eq!(quads.len(), 3 * 6, "不带阴影：三个字各一个四边形");
    // 先确认字体真的从假 jar 读出来了：每个字形 6 宽（缺字框是 5 宽）
    for q in quads.chunks(6) {
        let (p0, p1, _, _) = bounds(q);
        assert_eq!((p1[0] - p0[0]) / SCALE, 6.0, "字形应来自假 jar 的位图字体（6 宽）");
    }
    let (p0, p1, _, _) = bounds(quads);
    assert_eq!(p0[0], 0.0, "文字从 x = 0 画起");
    assert_eq!(w as f32, (p1[0] - p0[0]) / SCALE, "查到的宽度等于画出来的字形四边形的总宽（GUI 像素）");
}
