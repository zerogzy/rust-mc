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

// ---------------- HUD 层的调用、客户端每刻事件的辅助 ----------------

use crate::inventory::Inventory;
use modapi::client::{ClientContent, LayerCtx};
use sim::player::{GameMode, Player};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// 用测试模组建事件总线（测试模组不注册方块）。
fn hooks_of(m: &'static modapi::ModDef) -> std::sync::Arc<modapi::Hooks> {
    std::sync::Arc::new(modapi::build(&[m], &modapi::Env::default()).expect("测试模组应通过启动检查"))
}

/// 站在 (0.5, 64, 0.5) 的玩家，血量上限 20、满血、没有伤害吸收。
fn player(mode: GameMode) -> Player {
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), mode);
    p.mode = mode;
    p.vitals.health = 20.0;
    p.vitals.absorption = 0.0;
    p
}

/// 假的原版 jar 里放饥饿条和心的四张 9×9 精灵（各一种颜色），界面 320×240。
fn hud_gui(tmp: &Temp) -> Gui {
    let solid = |c: [u8; 4]| png_rgba(9, 9, move |_, _| c);
    let (fe, ff, hc, hf) = (solid([40, 20, 0, 255]), solid([200, 120, 0, 255]), solid([30, 30, 30, 255]), solid([220, 0, 0, 255]));
    let jar = fake_vanilla(
        tmp.path(),
        &[
            ("assets/minecraft/textures/gui/sprites/hud/food_empty.png", &fe),
            ("assets/minecraft/textures/gui/sprites/hud/food_full.png", &ff),
            ("assets/minecraft/textures/gui/sprites/hud/heart/container.png", &hc),
            ("assets/minecraft/textures/gui/sprites/hud/heart/full.png", &hf),
        ],
    );
    let mut gui = Gui::new(Some(jar), None, "en_us");
    gui.size = (320.0, 240.0);
    gui
}

/// 画一帧 HUD（部分刻 0.5），返回画布。
fn draw_frame(gui: &mut Gui, p: &Player, content: &ClientContent, hidden: bool) -> Canvas {
    let inv = Inventory::default();
    let mut cv = Canvas::new(1.0, gui.atlas.white);
    gui.draw_hud_layers(&mut cv, p, &inv, content, 0.5, hidden);
    cv
}

/// 层画的色块：从 (2, 3) 到 (12, 13)。
const MARK: (i32, i32, i32, i32) = (2, 3, 12, 13);

/// 四边形是不是层画的色块：uv 全是图集里白色的那个纹素，位置是 [`MARK`]。
fn is_mark(q: &[GuiVertex], white: Rect) -> bool {
    let (p0, p1, uv0, uv1) = bounds(q);
    let (u, v) = (white.x as f32 + 0.5, white.y as f32 + 0.5);
    uv0 == [u, v] && uv1 == [u, v] && [p0[0], p0[1], p1[0], p1[1]] == [MARK.0 as f32, MARK.1 as f32, MARK.2 as f32, MARK.3 as f32]
}

/// 四边形的 uv 是不是整个落在图集里 `r` 这一块里。
fn uv_in(q: &[GuiVertex], r: Rect) -> bool {
    let (_, _, uv0, uv1) = bounds(q);
    let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32);
    uv0[0] >= x0 && uv0[1] >= y0 && uv1[0] <= x1 && uv1[1] <= y1
}

/// 画布里各四边形（6 个顶点一组）的下标：满足 `f` 的那些。
fn quads_where(cv: &Canvas, f: impl Fn(&[GuiVertex]) -> bool) -> Vec<usize> {
    assert_eq!(cv.verts.len() % 6, 0, "画布的顶点数应是 6 的倍数");
    cv.verts.chunks(6).enumerate().filter(|(_, q)| f(q)).map(|(i, _)| i).collect()
}

fn mark(g: &mut dyn GuiGraphics) {
    g.fill(MARK.0, MARK.1, MARK.2, MARK.3, 0xFF12_3456);
}

// ---------------- HUD 层的调用 ----------------

static ABOVE_FOOD_CALLS: AtomicU32 = AtomicU32::new(0);

fn init_above_food(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_test_a:above_food", |g, _ctx| {
        ABOVE_FOOD_CALLS.fetch_add(1, Ordering::SeqCst);
        mark(g);
    });
}
static ABOVE_FOOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_above_food };

/// client-extensions / HUD 层的调用 / 画在饥饿条上面
#[test]
fn layer_above_food_level() {
    let tmp = Temp::new("layer_above_food_level");
    let mut gui = hud_gui(&tmp);
    let hooks = hooks_of(&ABOVE_FOOD);
    let p = player(GameMode::Survival);
    let cv = draw_frame(&mut gui, &p, ClientContent::of(&hooks), false);
    let white = gui.atlas.white;
    let empty = gui.sprite("hud/food_empty").expect("假的原版 jar 里有 hud/food_empty");
    let marks = quads_where(&cv, |q| is_mark(q, white));
    assert_eq!(marks.len(), 1, "层画的色块应有且只有 1 个");
    let food = quads_where(&cv, |q| uv_in(q, empty));
    assert_eq!(food.len(), 10, "生存模式应画 10 个饥饿条底图");
    assert!(marks[0] > *food.last().unwrap(), "色块（第 {} 个四边形）应排在 10 个饥饿条底图（{food:?}）之后", marks[0]);
}

static BELOW_HEALTH_CALLS: AtomicU32 = AtomicU32::new(0);

fn init_below_health(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_below(modapi::client::PLAYER_HEALTH, "rmc_test_a:below_health", |g, _ctx| {
        BELOW_HEALTH_CALLS.fetch_add(1, Ordering::SeqCst);
        mark(g);
    });
}
static BELOW_HEALTH: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_below_health };

/// client-extensions / HUD 层的调用 / 画在血条下面
#[test]
fn layer_below_player_health() {
    let tmp = Temp::new("layer_below_player_health");
    let mut gui = hud_gui(&tmp);
    let hooks = hooks_of(&BELOW_HEALTH);
    let p = player(GameMode::Survival);
    let cv = draw_frame(&mut gui, &p, ClientContent::of(&hooks), false);
    let white = gui.atlas.white;
    let container = gui.sprite("hud/heart/container").expect("假的原版 jar 里有 hud/heart/container");
    let marks = quads_where(&cv, |q| is_mark(q, white));
    assert_eq!(marks.len(), 1, "层画的色块应有且只有 1 个");
    let hearts = quads_where(&cv, |q| uv_in(q, container));
    assert_eq!(hearts.len(), 10, "血量上限 20 应画 10 个心形底图");
    assert!(marks[0] < hearts[0], "色块（第 {} 个四边形）应排在第一个心形底图（第 {} 个）之前", marks[0], hearts[0]);
}

static HIDDEN_CALLS: AtomicU32 = AtomicU32::new(0);

fn init_hidden(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_test_a:hidden", |g, _ctx| {
        HIDDEN_CALLS.fetch_add(1, Ordering::SeqCst);
        mark(g);
    });
}
static HIDDEN: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_hidden };

/// client-extensions / HUD 层的调用 / 隐藏界面时不调用
#[test]
fn layer_not_called_when_hidden() {
    let tmp = Temp::new("layer_not_called_when_hidden");
    let mut gui = hud_gui(&tmp);
    let hooks = hooks_of(&HIDDEN);
    let p = player(GameMode::Survival);
    let cv = draw_frame(&mut gui, &p, ClientContent::of(&hooks), true);
    assert_eq!(HIDDEN_CALLS.load(Ordering::SeqCst), 0, "隐藏界面（F1）时层应被调用 0 次");
    let white = gui.atlas.white;
    assert!(quads_where(&cv, |q| is_mark(q, white)).is_empty(), "隐藏界面时不应画出层的色块");
}

static CREATIVE_CALLS: AtomicU32 = AtomicU32::new(0);

fn init_creative(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_test_a:creative", |g, _ctx| {
        CREATIVE_CALLS.fetch_add(1, Ordering::SeqCst);
        mark(g);
    });
}
static CREATIVE: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_creative };

/// client-extensions / HUD 层的调用 / 创造模式照样调用
#[test]
fn layer_called_in_creative() {
    let tmp = Temp::new("layer_called_in_creative");
    let mut gui = hud_gui(&tmp);
    let hooks = hooks_of(&CREATIVE);
    let p = player(GameMode::Creative);
    let cv = draw_frame(&mut gui, &p, ClientContent::of(&hooks), false);
    assert_eq!(CREATIVE_CALLS.load(Ordering::SeqCst), 1, "创造模式画一帧，层应被调用 1 次");
    let white = gui.atlas.white;
    assert_eq!(quads_where(&cv, |q| is_mark(q, white)).len(), 1, "层的色块应画出来");
    let empty = gui.sprite("hud/food_empty").expect("假的原版 jar 里有 hud/food_empty");
    let full = gui.sprite("hud/food_full").expect("假的原版 jar 里有 hud/food_full");
    let food = quads_where(&cv, |q| uv_in(q, empty) || uv_in(q, full));
    assert!(food.is_empty(), "创造模式不应画饥饿条的图，画了第 {food:?} 个四边形");
}

static HEIGHTS: Mutex<Vec<(&'static str, i32, i32)>> = Mutex::new(Vec::new());

fn record_height(name: &'static str, ctx: &LayerCtx) {
    HEIGHTS.lock().unwrap().push((name, ctx.left_height, ctx.right_height));
}

fn init_heights(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_below(modapi::client::PLAYER_HEALTH, "rmc_test_a:below_health", |_g, ctx| record_height("血条下面", ctx));
    r.register_layer_below(modapi::client::FOOD_LEVEL, "rmc_test_a:below_food", |_g, ctx| record_height("饥饿条下面", ctx));
    r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_test_a:above_food", |_g, ctx| record_height("饥饿条上面", ctx));
}
static HEIGHTS_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_heights };

/// client-extensions / HUD 层的调用 / 层拿到的高度
#[test]
fn layer_heights() {
    let tmp = Temp::new("layer_heights");
    let mut gui = hud_gui(&tmp);
    let hooks = hooks_of(&HEIGHTS_MOD);
    let p = player(GameMode::Survival);
    assert_eq!((p.vitals.max_health(), p.vitals.absorption), (20.0, 0.0), "前提：血量上限 20、没有伤害吸收");
    draw_frame(&mut gui, &p, ClientContent::of(&hooks), false);
    assert_eq!(*HEIGHTS.lock().unwrap(), [("血条下面", 39, 39), ("饥饿条下面", 49, 39), ("饥饿条上面", 49, 49)], "（层, 左, 右）");
}

static CREATIVE_HEIGHTS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

fn init_creative_heights(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_test_a:above_food", |_g, ctx| {
        CREATIVE_HEIGHTS.lock().unwrap().push((ctx.left_height, ctx.right_height));
    });
}
static CREATIVE_HEIGHTS_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_creative_heights };

/// client-extensions / HUD 层的调用 / 创造模式高度不加
#[test]
fn creative_heights_unchanged() {
    let tmp = Temp::new("creative_heights_unchanged");
    let mut gui = hud_gui(&tmp);
    let hooks = hooks_of(&CREATIVE_HEIGHTS_MOD);
    let p = player(GameMode::Creative);
    draw_frame(&mut gui, &p, ClientContent::of(&hooks), false);
    assert_eq!(*CREATIVE_HEIGHTS.lock().unwrap(), [(39, 39)], "创造模式饥饿条上面的层拿到的（左, 右）");
}

// ---------------- 客户端每刻事件 ----------------

/// 生存模式玩家、物品栏、测试世界和装了 `m` 的 Level；`n` 是起始游戏刻。走 `k` 刻 `after_tick`。
struct TickRig {
    p: Player,
    inv: Inventory,
    w: crate::testkit::Flat,
    lv: sim::level::Level,
    note: Option<String>,
}

impl TickRig {
    fn new(m: &'static modapi::ModDef) -> Self {
        let mut lv = sim::level::Level::new(1);
        lv.set_hooks(hooks_of(m));
        Self { p: player(GameMode::Survival), inv: Inventory::default(), w: crate::testkit::Flat::default(), lv, note: None }
    }

    fn run(&mut self, k: u64) {
        for n in 1000..1000 + k {
            crate::modclient::after_tick(n, &mut self.p, &mut self.inv, &mut self.w, &mut self.lv, &mut self.note);
        }
    }
}

static TICK_COUNT: AtomicU32 = AtomicU32::new(0);

fn init_tick_count(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_client_tick(|_ev| {
        TICK_COUNT.fetch_add(1, Ordering::SeqCst);
    });
}
static TICK_COUNT_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_tick_count };

/// client-extensions / 客户端每刻事件 / 每刻一次
#[test]
fn client_tick_every_tick() {
    let mut g = TickRig::new(&TICK_COUNT_MOD);
    g.run(5);
    assert_eq!(TICK_COUNT.load(Ordering::SeqCst), 5, "世界推进 5 刻，客户端每刻事件应触发 5 次");
}

/// 客户端每刻处理器读到的：(饥饿值, 饱和度, 消耗度, 血量, 主手物品名)。
static SEEN: Mutex<Vec<(i32, f32, f32, f32, Option<&'static str>)>> = Mutex::new(Vec::new());

fn init_seen(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_client_tick(|ev| {
        let p = ev.player;
        SEEN.lock().unwrap().push((p.food_level(), p.saturation(), p.exhaustion(), p.health(), p.main_hand().map(|s| s.name())));
    });
}
static SEEN_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_seen };

/// client-extensions / 客户端每刻事件 / 读到玩家数据
#[test]
fn client_tick_reads_player() {
    let mut g = TickRig::new(&SEEN_MOD);
    g.p.vitals.food = 17;
    g.p.vitals.saturation = 5.0;
    g.p.vitals.exhaustion = 1.5;
    g.p.vitals.health = 12.0;
    g.inv.items[g.inv.selected] = sim::item::Stack::named("bread", 1);
    assert!(g.inv.items[g.inv.selected].is_some(), "前提：有面包这种物品");
    g.run(1);
    assert_eq!(*SEEN.lock().unwrap(), [(17, 5.0, 1.5, 12.0, Some("bread"))], "（饥饿值, 饱和度, 消耗度, 血量, 主手物品）");
}

static ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn init_order(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on::<modapi::PlayerTick>(modapi::Prio::Normal, |_ev, _ctx| ORDER.lock().unwrap().push("玩家每刻"));
    r.on_client_tick(|_ev| ORDER.lock().unwrap().push("客户端每刻"));
}
static ORDER_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_order };

/// client-extensions / 客户端每刻事件 / 在玩家每刻事件之后
#[test]
fn client_tick_after_player_tick() {
    let mut g = TickRig::new(&ORDER_MOD);
    assert!(g.p.alive(), "前提：玩家活着");
    g.run(1);
    assert_eq!(*ORDER.lock().unwrap(), ["玩家每刻", "客户端每刻"]);
}

// ---------------- 提示框组件 ----------------

use crate::gui::screen::{item_tooltip, tooltip};
use modapi::client::ClientTooltipComponent;

/// 界面 320×240、缩放 1，事件总线是 `m` 的；鼠标放在屏幕中间（提示框不会因越界挪动）。
const TIP_MOUSE: (f32, f32) = (160.0, 120.0);

fn tooltip_gui(m: &'static modapi::ModDef) -> Gui {
    let mut gui = Gui::new(None, None, "en_us");
    gui.size = (320.0, 240.0);
    gui.mod_hooks = Some(hooks_of(m));
    gui
}

/// 一行短名字（宽度小于 40）。
fn stick_lines() -> Vec<(String, u32)> {
    vec![("Stick".into(), 0xFFFF_FFFF)]
}

/// 测试用的组件：报给定的宽高，画的时候把 (名字, x, y) 记进 `log`。
struct Comp {
    name: &'static str,
    w: i32,
    h: i32,
    log: &'static Mutex<Vec<(&'static str, i32, i32)>>,
}

impl ClientTooltipComponent for Comp {
    fn height(&self) -> i32 {
        self.h
    }
    fn width(&self, _g: &mut dyn GuiGraphics) -> i32 {
        self.w
    }
    fn render(&self, _g: &mut dyn GuiGraphics, x: i32, y: i32) {
        self.log.lock().unwrap().push((self.name, x, y));
    }
}

static ONE_COMP_LOG: Mutex<Vec<(&'static str, i32, i32)>> = Mutex::new(Vec::new());

fn init_one_comp(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_gather_tooltip(|ev| ev.add(Box::new(Comp { name: "组件", w: 40, h: 9, log: &ONE_COMP_LOG })));
}
static ONE_COMP: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_one_comp };

/// client-extensions / 提示框组件 / 追加一个组件
#[test]
fn tooltip_one_component() {
    let mut gui = tooltip_gui(&ONE_COMP);
    let lines = stick_lines();
    assert!(gui.text_width(&lines[0].0) < 40.0, "前提：名字宽度小于 40，实际 {}", gui.text_width(&lines[0].0));
    let stack = sim::item::Stack::named("stick", 1).expect("前提：有木棍这种物品");
    let mut cv = Canvas::new(1.0, gui.atlas.white);
    let r = item_tooltip(&mut gui, &mut cv, &stack, &lines, TIP_MOUSE.0, TIP_MOUSE.1).expect("有文字行，应画出提示框");
    assert_eq!([r[2], r[3]], [40.0, 19.0], "内容区宽 40、高 19（名字一行 10 加组件 9）");
    assert_eq!(*ONE_COMP_LOG.lock().unwrap(), [("组件", r[0] as i32, r[1] as i32 + 12)], "组件画 1 次，左上角在内容区左边、顶部往下 12");
}

static TWO_COMP_LOG: Mutex<Vec<(&'static str, i32, i32)>> = Mutex::new(Vec::new());

fn init_two_comp(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_gather_tooltip(|ev| ev.add(Box::new(Comp { name: "A", w: 20, h: 9, log: &TWO_COMP_LOG })));
    r.on_gather_tooltip(|ev| ev.add(Box::new(Comp { name: "B", w: 20, h: 7, log: &TWO_COMP_LOG })));
}
static TWO_COMP: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_two_comp };

/// client-extensions / 提示框组件 / 组件的先后
#[test]
fn tooltip_component_order() {
    let mut gui = tooltip_gui(&TWO_COMP);
    let lines = stick_lines();
    let stack = sim::item::Stack::named("stick", 1).expect("前提：有木棍这种物品");
    let mut cv = Canvas::new(1.0, gui.atlas.white);
    let r = item_tooltip(&mut gui, &mut cv, &stack, &lines, TIP_MOUSE.0, TIP_MOUSE.1).expect("有文字行，应画出提示框");
    assert_eq!(r[3], 26.0, "内容区高 26（10 + 9 + 7）");
    let (x, y) = (r[0] as i32, r[1] as i32);
    assert_eq!(*TWO_COMP_LOG.lock().unwrap(), [("A", x, y + 12), ("B", x, y + 21)], "A 的顶在内容区顶部往下 12，B 在往下 21");
}

static NO_COMP_CALLS: AtomicU32 = AtomicU32::new(0);

fn init_no_comp(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    // 订阅了收集事件但不追加组件
    r.on_gather_tooltip(|_ev| {
        NO_COMP_CALLS.fetch_add(1, Ordering::SeqCst);
    });
}
static NO_COMP: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_no_comp };

/// client-extensions / 提示框组件 / 没有追加时不变
#[test]
fn tooltip_unchanged_without_components() {
    let mut gui = tooltip_gui(&NO_COMP);
    let lines = stick_lines();
    let stack = sim::item::Stack::named("stick", 1).expect("前提：有木棍这种物品");
    let mut old = Canvas::new(1.0, gui.atlas.white);
    tooltip(&mut gui, &mut old, &lines, TIP_MOUSE.0, TIP_MOUSE.1, true);
    let mut new = Canvas::new(1.0, gui.atlas.white);
    let r = item_tooltip(&mut gui, &mut new, &stack, &lines, TIP_MOUSE.0, TIP_MOUSE.1).expect("有文字行，应画出提示框");
    assert_eq!(NO_COMP_CALLS.load(Ordering::SeqCst), 1, "收集事件应触发 1 次");
    let w = gui.text_width(&lines[0].0);
    assert_eq!([r[2], r[3]], [w, 8.0], "内容区的宽高和只画文字行时一样（文字宽、一行高 8）");
    assert!(!old.verts.is_empty(), "前提：只画文字行时画出了东西");
    let key = |v: &GuiVertex| (v.pos, v.uv, v.color, v.layer);
    let (a, b): (Vec<_>, Vec<_>) = (old.verts.iter().map(key).collect(), new.verts.iter().map(key).collect());
    assert_eq!(a, b, "画出的顶点应和只画文字行时一样");
}

static SEEN_TIP: Mutex<Vec<(&'static str, bool)>> = Mutex::new(Vec::new());

fn init_seen_tip(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_gather_tooltip(|ev| SEEN_TIP.lock().unwrap().push((ev.stack.name(), ev.shift)));
}
static SEEN_TIP_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_seen_tip };

/// client-extensions / 提示框组件 / 处理器看得到物品和 Shift
#[test]
fn tooltip_sees_stack_and_shift() {
    let mut gui = tooltip_gui(&SEEN_TIP_MOD);
    gui.shift = true;
    let stack = sim::item::Stack::named("bread", 1).expect("前提：有面包这种物品");
    let lines = vec![("Bread".to_string(), 0xFFFF_FFFF)];
    let mut cv = Canvas::new(1.0, gui.atlas.white);
    item_tooltip(&mut gui, &mut cv, &stack, &lines, TIP_MOUSE.0, TIP_MOUSE.1);
    assert_eq!(*SEEN_TIP.lock().unwrap(), [("bread", true)], "（物品, Shift）");
}
