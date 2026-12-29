//! 场景测试：能力 `client-extensions` 里要客户端真实状态的场景（openspec 变更 mod-client-ui，design.md D12）。
//! 纯逻辑的场景（注册、层的顺序、报错）在 `crates/modapi/tests/scenario/client_extensions.rs`。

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
    let (af, ah, ae) = (solid([200, 200, 200, 255]), solid([120, 120, 200, 255]), solid([60, 60, 60, 255]));
    let jar = fake_vanilla(
        tmp.path(),
        &[
            ("assets/minecraft/textures/gui/sprites/hud/food_empty.png", &fe),
            ("assets/minecraft/textures/gui/sprites/hud/food_full.png", &ff),
            ("assets/minecraft/textures/gui/sprites/hud/heart/container.png", &hc),
            ("assets/minecraft/textures/gui/sprites/hud/heart/full.png", &hf),
            ("assets/minecraft/textures/gui/sprites/hud/armor_full.png", &af),
            ("assets/minecraft/textures/gui/sprites/hud/armor_half.png", &ah),
            ("assets/minecraft/textures/gui/sprites/hud/armor_empty.png", &ae),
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
    gui.draw_hud_layers(&mut cv, &crate::modclient::ClientPlayer::new(p, &inv),content, 0.5, hidden);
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

static ARMOR_HEIGHTS: Mutex<Vec<(&'static str, i32, i32)>> = Mutex::new(Vec::new());

fn init_armor_heights(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_layer_above(modapi::client::PLAYER_HEALTH, "rmc_test_a:above_health", |_g, c| ARMOR_HEIGHTS.lock().unwrap().push(("血条上面", c.left_height, c.right_height)));
    r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_test_a:above_food", |_g, c| ARMOR_HEIGHTS.lock().unwrap().push(("饥饿条上面", c.left_height, c.right_height)));
}
static ARMOR_HEIGHTS_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_armor_heights };

fn init_new_layer(r: &mut modapi::Registrar) {
    use modapi::client::gui_layer::{GuiLayers, LayerAt};
    r.add_gui_layer(LayerAt::AboveAll, "rmc_test_a:top", |_, _| {});
}
static NEW_LAYER_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_new_layer };

/// client-extensions / 护甲条 / 四件盔甲、没有护甲、两行心
///
/// 三条画法（没有模组层、旧方法的层、照完整的层顺序）画出来的一样。
#[test]
fn armor_bar() {
    // 盔甲的护甲值在 vanilla_extra 里登记，在子进程里装上它
    let armor = modlist::ALL.iter().copied().find(|m| m.id == "vanilla_extra").expect("模组列表里应有它");
    crate::testkit::with_mods(concat!(module_path!(), "::armor_bar"), &[armor], || {
        use crate::gui::hudwalk::{HudState, Sleep};
        let tmp = Temp::new("armor_bar");
        let mut gui = hud_gui(&tmp);
        let (none, old, new) = (modapi::Hooks::empty(), hooks_of(&ARMOR_HEIGHTS_MOD), hooks_of(&NEW_LAYER_MOD));
        // 从左到右每一格：(x, y, 哪张图)
        let mut bars = |p: &Player, inv: &Inventory| {
            let mut out = Vec::new();
            for k in 0..3 {
                let mut cv = Canvas::new(1.0, gui.atlas.white);
                if k < 2 {
                    let content = ClientContent::of(if k == 0 { &none } else { &old });
                    gui.draw_hud_layers(&mut cv, &crate::modclient::ClientPlayer::new(p, inv), content, 0.5, false);
                } else {
                    let s = HudState { player: p, inv, level: None, partial_tick: 0.5, hidden: false, first_person: true, no_chat: true, ticks: 0, sleep: Sleep::default() };
                    gui.walk_hud(&mut cv, ClientContent::of(&new), modapi::client::event::ClientBus::of(&new), &s);
                }
                let kinds = ["full", "half", "empty"].map(|n| (n, gui.sprite(&format!("hud/armor_{n}")).expect("假的原版 jar 里有护甲条的图")));
                let bar: Vec<(i32, i32, &str)> = (cv.verts.chunks(6))
                    .filter_map(|q| kinds.iter().find(|(_, r)| uv_in(q, *r)).map(|(n, _)| (bounds(q).0[0] as i32, bounds(q).0[1] as i32, *n)))
                    .collect();
                out.push(bar);
            }
            assert_eq!(out[0], out[1], "旧方法插了层");
            assert_eq!(out[0], out[2], "照完整的层顺序");
            out.remove(0)
        };
        // 铁头盔 2、铁胸甲 6、钻石护腿 6、金靴子 1 = 15
        let mut inv = Inventory::default();
        for (k, name) in ["golden_boots", "diamond_leggings", "iron_chestplate", "iron_helmet"].iter().enumerate() {
            inv.armor[k] = Some(sim::item::Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}")));
        }
        let mut p = player(GameMode::Survival);
        let want = |y: i32| (0..10).map(|i| (69 + i * 8, y, if i < 7 { "full" } else if i == 7 { "half" } else { "empty" })).collect::<Vec<_>>();
        assert_eq!(bars(&p, &inv), want(240 - 49), "7 个满的、1 个半的、2 个空的，在心上面 10 像素");
        assert_eq!(*ARMOR_HEIGHTS.lock().unwrap(), [("血条上面", 49, 39), ("饥饿条上面", 59, 49)], "（层, 左, 右）");
        assert!(bars(&p, &Inventory::default()).is_empty(), "没有护甲不画");
        // 伤害吸收多出一行心，护甲条跟着往上
        p.vitals.absorption = 4.0;
        assert_eq!(bars(&p, &inv), want(240 - 59));
        p.mode = GameMode::Creative;
        assert!(bars(&p, &inv).is_empty(), "创造模式不画");
    });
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
    note: Option<sim::text::Text>,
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

// ---------------- 模组注册按键、查询按键的辅助 ----------------

use crate::gui::menu::Menu;
use crate::options::{Bind, KEYS, Options};
use modapi::client::KeyMapping;
use std::sync::OnceLock;
use winit::keyboard::KeyCode;

/// 测试模组注册的按键：`key.rmc_test_a.ping`，分类 `rmc_test_a:main`，默认键 14（K）。
fn init_ping(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_key_mapping(KeyMapping::new("key.rmc_test_a.ping", 14, "rmc_test_a:main"));
}
static PING_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_ping };

/// 事件总线里名字是 `name` 的模组按键。
fn key_named(hooks: &modapi::Hooks, name: &str) -> KeyMapping {
    ClientContent::of(hooks).keys().iter().find(|k| k.name() == name).cloned().unwrap_or_else(|| panic!("没有注册 {name}"))
}

/// 按键设置页（界面 1280×720，用 `hooks` 里的模组按键）。
fn keys_page(hooks: &std::sync::Arc<modapi::Hooks>, o: &Options) -> (Gui, Menu) {
    let mut g = Gui::new(None, None, "en_us");
    g.resize(1280, 720);
    g.mod_hooks = Some(hooks.clone());
    let mut m = Menu::title(&mut g, o, false);
    m.test_open(&mut g, o, "keys");
    (g, m)
}

/// 把设置写成 json 存到 `tmp` 下的文件，再从那个文件读回。
fn save_and_reload(tmp: &Temp, o: &Options) -> (Options, String) {
    let file = tmp.path().join("options.json");
    std::fs::write(&file, serde_json::to_string_pretty(o).expect("设置写成 json")).expect("写设置文件");
    let text = std::fs::read_to_string(&file).expect("读设置文件");
    (Options::parse(&text).expect("读回设置"), text)
}

/// client-extensions / 模组注册按键 / 出现在按键设置里
#[test]
fn mod_key_in_keybinds_page() {
    let hooks = hooks_of(&PING_MOD);
    let mut o = Options::default();
    crate::modkeys::apply(&mut o, ClientContent::of(&hooks));
    let (mut g, mut m) = keys_page(&hooks, &o);
    let w = m.test_widgets(&mut g, &o);
    let at = w.iter().position(|x| x.0 == "BindMod(0)").expect("按键设置页里应有模组按键的条目 BindMod(0)");
    assert_eq!(w[at].2, "K", "现在的绑定应是 K");
    let head = w[..at].iter().rposition(|x| x.1).expect("模组按键前面应有分类标题");
    assert_eq!(w[head].2, "key.category.rmc_test_a.main", "模组按键所在分类的标题");
    assert!(w[head..at].iter().any(|x| !x.1 && x.2 == "key.rmc_test_a.ping"), "分类标题和按钮之间应有按键名 key.rmc_test_a.ping：{:?}", &w[head..=at]);
}

/// client-extensions / 模组注册按键 / 改绑以后保存读回
#[test]
fn mod_key_rebind_save_reload() {
    let tmp = Temp::new("mod_key_rebind_save_reload");
    let hooks = hooks_of(&PING_MOD);
    let content = ClientContent::of(&hooks);
    let mut o = Options::default();
    crate::modkeys::apply(&mut o, content);
    let (mut g, mut m) = keys_page(&hooks, &o);
    m.test_click(&mut g, &mut o, "BindMod(0)");
    m.test_key(&mut g, &mut o, KeyCode::KeyJ);
    let ping = key_named(&hooks, "key.rmc_test_a.ping");
    assert_eq!(crate::modkeys::bind_of(&o, &ping), Bind::Key(KeyCode::KeyJ), "前提：改绑到了 J");
    let before: Vec<Bind> = KEYS.iter().map(|k| o.bind(k.act)).collect();
    let (mut back, _) = save_and_reload(&tmp, &o);
    crate::modkeys::apply(&mut back, content);
    assert_eq!(crate::modkeys::bind_of(&back, &ping), Bind::Key(KeyCode::KeyJ), "读回以后 key.rmc_test_a.ping 应绑在 J");
    let after: Vec<Bind> = KEYS.iter().map(|k| back.bind(k.act)).collect();
    assert_eq!(after, before, "内置按键的绑定应和保存前一样");
    assert_eq!(back.keys, o.keys, "内置按键的绑定记录应和保存前一样");
}

/// client-extensions / 模组注册按键 / 旧设置文件能读
#[test]
fn mod_key_old_options_file() {
    // 本变更之前写的设置文件：现在的默认设置去掉 mod_keys 这一项
    let mut v = serde_json::to_value(Options::default()).expect("设置写成 json");
    v.as_object_mut().expect("设置是 json 对象").remove("mod_keys").expect("前提：现在的设置文件有 mod_keys");
    let text = serde_json::to_string_pretty(&v).unwrap();
    assert!(!text.contains("mod_keys"), "前提：文件里没有模组按键的内容");
    let mut o = Options::parse(&text).expect("旧设置文件应读取成功");
    let hooks = hooks_of(&PING_MOD);
    crate::modkeys::apply(&mut o, ClientContent::of(&hooks));
    assert_eq!(crate::modkeys::bind_of(&o, &key_named(&hooks, "key.rmc_test_a.ping")), Bind::Key(KeyCode::KeyK), "绑定应是默认的 K");
}

/// client-extensions / 模组注册按键 / 没注册的名字不写回
#[test]
fn mod_key_unregistered_not_written() {
    let tmp = Temp::new("mod_key_unregistered_not_written");
    let mut v = serde_json::to_value(Options::default()).expect("设置写成 json");
    v["mod_keys"] = serde_json::json!({ "key.gone.x": { "Key": "KeyG" } });
    let text = serde_json::to_string_pretty(&v).unwrap();
    let mut o = Options::parse(&text).expect("读设置文件");
    assert!(o.mod_keys.contains_key("key.gone.x"), "前提：读进来的设置里有 key.gone.x");
    let hooks = hooks_of(&PING_MOD);
    crate::modkeys::apply(&mut o, ClientContent::of(&hooks));
    let (_, written) = save_and_reload(&tmp, &o);
    assert!(!written.contains("key.gone.x"), "新写的文件里不应有 key.gone.x：\n{written}");
}

fn init_bad_default(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_key_mapping(KeyMapping::new("key.rmc_test_a.weird", 99999, "rmc_test_a:main"));
}
static BAD_DEFAULT_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_bad_default };

/// client-extensions / 模组注册按键 / 默认键不认识
#[test]
fn mod_key_unknown_default() {
    let hooks = std::sync::Arc::new(modapi::build(&[&BAD_DEFAULT_MOD], &modapi::Env::default()).unwrap_or_else(|e| panic!("默认键不认识时应启动成功：{e}")));
    let cap = world::log::Capture::start();
    let mut o = Options::default();
    crate::modkeys::apply(&mut o, ClientContent::of(&hooks));
    let k = key_named(&hooks, "key.rmc_test_a.weird");
    assert_eq!(crate::modkeys::bind_of(&o, &k), Bind::None, "默认键不认识的按键应没有绑定");
    assert!(cap.has("key.rmc_test_a.weird"), "日志里应有一条含 key.rmc_test_a.weird 的警告：{:?}", cap.lines());
}

fn init_same_a(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_key_mapping(KeyMapping::new("key.same", 14, "rmc_test_a:main"));
}
fn init_same_b(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.register_key_mapping(KeyMapping::new("key.same", 15, "rmc_test_b:main"));
}
static SAME_A: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_same_a };
static SAME_B: modapi::ModDef = modapi::ModDef { id: "rmc_test_b", deps: &[], init: init_same_b };

/// client-extensions / 模组注册按键 / 重名
#[test]
fn mod_key_duplicate_name() {
    match modapi::build(&[&SAME_A, &SAME_B], &modapi::Env::default()) {
        Ok(_) => panic!("两个按键同名时应启动失败"),
        Err(e) => assert!(e.contains("key.same"), "报错里应含有 key.same：{e}"),
    }
}

/// 模拟一次按下再松开 K（没有长按重复）。
fn tap_k(o: &Options, content: &ClientContent, screen_open: bool) {
    let k = Bind::Key(KeyCode::KeyK);
    crate::modkeys::on_input(o, content, k, true, false, screen_open);
    crate::modkeys::on_input(o, content, k, false, false, screen_open);
}

/// 世界推进一刻：触发客户端每刻事件。
fn client_tick(content: &ClientContent) {
    let player = modtest::client::FakePlayer::default();
    content.fire_client_tick(&modapi::client::ClientTick { player: &player });
}

static ONCE_KEY: OnceLock<KeyMapping> = OnceLock::new();
static ONCE_SEEN: Mutex<Vec<bool>> = Mutex::new(Vec::new());

fn init_once(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    let _ = ONCE_KEY.set(r.register_key_mapping(KeyMapping::new("key.rmc_test_a.ping", 14, "rmc_test_a:main")));
    r.on_client_tick(|_| ONCE_SEEN.lock().unwrap().push(ONCE_KEY.get().expect("按键句柄").consume_click()));
}
static ONCE_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_once };

/// client-extensions / 查询按键有没有按下 / 按一次消费一次
#[test]
fn consume_click_once() {
    let hooks = hooks_of(&ONCE_MOD);
    let content = ClientContent::of(&hooks);
    let o = Options::default();
    tap_k(&o, content, false);
    client_tick(content);
    client_tick(content);
    assert_eq!(*ONCE_SEEN.lock().unwrap(), [true, false], "第 1 刻返回真，第 2 刻返回假");
}

static TWICE_KEY: OnceLock<KeyMapping> = OnceLock::new();
static TWICE_TRUES: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn init_twice(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    let _ = TWICE_KEY.set(r.register_key_mapping(KeyMapping::new("key.rmc_test_a.ping", 14, "rmc_test_a:main")));
    r.on_client_tick(|_| {
        let k = TWICE_KEY.get().expect("按键句柄");
        let mut n = 0;
        while k.consume_click() {
            n += 1;
            assert!(n <= 100, "consume_click 一直返回真");
        }
        TWICE_TRUES.lock().unwrap().push(n);
    });
}
static TWICE_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_twice };

/// client-extensions / 查询按键有没有按下 / 一刻之内按了两次
#[test]
fn consume_click_twice_in_one_tick() {
    let hooks = hooks_of(&TWICE_MOD);
    let content = ClientContent::of(&hooks);
    let o = Options::default();
    tap_k(&o, content, false);
    tap_k(&o, content, false);
    client_tick(content);
    assert_eq!(*TWICE_TRUES.lock().unwrap(), [2], "下一刻里 consume_click 应返回真 2 次");
}

static SCREEN_KEY: OnceLock<KeyMapping> = OnceLock::new();
static SCREEN_SEEN: Mutex<Vec<bool>> = Mutex::new(Vec::new());

fn init_screen(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    let _ = SCREEN_KEY.set(r.register_key_mapping(KeyMapping::new("key.rmc_test_a.ping", 14, "rmc_test_a:main")));
    r.on_client_tick(|_| SCREEN_SEEN.lock().unwrap().push(SCREEN_KEY.get().expect("按键句柄").consume_click()));
}
static SCREEN_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_screen };

/// client-extensions / 查询按键有没有按下 / 界面开着不记
#[test]
fn no_click_while_screen_open() {
    let hooks = hooks_of(&SCREEN_MOD);
    let content = ClientContent::of(&hooks);
    let o = Options::default();
    // 物品栏开着：main.rs 每帧调 release_all，按键事件带 screen_open
    crate::modkeys::release_all(content);
    tap_k(&o, content, true);
    // 关掉物品栏，世界推进 1 刻
    client_tick(content);
    assert_eq!(*SCREEN_SEEN.lock().unwrap(), [false], "consume_click 应返回假");
}

/// client-extensions / 查询按键有没有按下 / 按着
#[test]
fn is_down_while_held() {
    let hooks = hooks_of(&PING_MOD);
    let content = ClientContent::of(&hooks);
    let o = Options::default();
    let ping = key_named(&hooks, "key.rmc_test_a.ping");
    let k = Bind::Key(KeyCode::KeyK);
    crate::modkeys::on_input(&o, content, k, true, false, false);
    assert!(ping.is_down(), "按住 K 时 is_down 应为真");
    crate::modkeys::on_input(&o, content, k, true, true, false);
    assert!(ping.is_down(), "长按重复期间 is_down 仍为真");
    crate::modkeys::on_input(&o, content, k, false, false, false);
    assert!(!ping.is_down(), "松开以后 is_down 应为假");
}

/// client-extensions / 模组在初始化时注册客户端内容 / 没有模组注册时只有原版的（按键设置页的条目数）
#[test]
fn vanilla_only_keybinds_count() {
    let mods = modlist::selected(Some(&["incontrol"])).unwrap_or_else(|e| panic!("模组列表里应有 incontrol：{e}"));
    assert_eq!(mods.iter().map(|m| m.id).collect::<Vec<_>>(), ["incontrol"], "前提：模组列表只有 incontrol");
    let hooks = std::sync::Arc::new(modapi::build(&mods, &modapi::Env::default()).unwrap_or_else(|e| panic!("只有 incontrol 时应启动成功：{e}")));
    let o = Options::default();
    let (mut g, mut m) = keys_page(&hooks, &o);
    let n = m.test_widgets(&mut g, &o).iter().filter(|w| w.0.starts_with("Bind(") || w.0.starts_with("BindMod(")).count();
    assert_eq!(n, KEYS.len(), "按键设置页的条目数应等于内置按键表的长度");
}

// ---------------- 容器界面的鼠标事件、容器界面接口（design.md D5） ----------------

use crate::testkit::with_inv;
use crate::gui::modscreen::{ModScreen, MouseIn, dispatch};
use crate::gui::screen::{Screen, SlotRef, Tab};
use modapi::client::ContainerScreen;
use sim::item::Stack;

/// 界面大小（GUI 像素），开界面和 `Gui::size` 都用它。
const UI: (f32, f32) = (640.0, 360.0);

/// 开着的物品栏（`creative` 为假是生存的；创造的停在 `tab`），空物品栏，配方书关着。
fn inventory_screen(creative: bool, tab: Tab) -> (Gui, Screen, Inventory) {
    let mut g = Gui::new(None, None, "en_us");
    g.size = UI;
    (g, Screen::open(creative, tab, UI, &[[false; 2]; 4]), Inventory::default())
}

/// 方块界面（箱子、工作台），方块在 (0, 64, 0)，世界里那格没有方块实体（箱子是空的）。
fn block_screen(menu: sim::uses::Menu, block: &str) -> (Screen, Inventory) {
    let id = world::id_of(block).unwrap_or_else(|| panic!("没有方块 {block}"));
    let lv = sim::level::Level::new(1);
    (Screen::block(menu, id, &lv, UI, &[[false; 2]; 4]), Inventory::default())
}

fn cobblestone(n: u8) -> Stack {
    Stack::named("cobblestone", n).expect("有圆石")
}

/// 物品栏第 k 格在界面里的编号。
fn inv_slot(sc: &Screen, k: usize) -> usize {
    sc.test_slot_of(SlotRef::Inv(k)).unwrap_or_else(|| panic!("界面里应有物品栏第 {k} 格"))
}

/// 按下事件的记录：(键, x, y, 这个位置下面是哪一格)。
static PRESS_SEEN: Mutex<Vec<(i32, f64, f64, Option<usize>)>> = Mutex::new(Vec::new());

fn init_press(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_mouse_pressed(|ev, sc| PRESS_SEEN.lock().unwrap().push((ev.button, ev.x, ev.y, sc.slot_under_mouse(ev.x, ev.y))));
}
static PRESS_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_press };

/// client-extensions / 容器界面的鼠标事件 / 按下先到模组
#[test]
fn mouse_press_reaches_mod_first() {
    let hooks = hooks_of(&PRESS_MOD);
    let content = ClientContent::of(&hooks);
    let (mut g, mut sc, mut inv) = inventory_screen(false, Tab::Inventory);
    inv.items[3] = Some(cobblestone(5));
    let i = inv_slot(&sc, 3);
    let (x, y) = sc.test_slot_center(i);
    with_inv(&mut sc, &mut inv, |sc, port| dispatch(content, sc, &mut g, port, x, y, false, MouseIn::Down(0)));
    let seen = PRESS_SEEN.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "处理器应收到 1 次：{seen:?}");
    let (button, ex, ey, under) = seen[0];
    assert_eq!(button, 1, "键是 1（左键）");
    assert!((ex - x as f64).abs() < 8.0 && (ey - y as f64).abs() < 8.0, "位置 ({ex}, {ey}) 应在第 3 格（中心 ({x}, {y})）里");
    assert_eq!(under, Some(i), "事件的位置下面是第 3 格");
    assert_eq!(inv.carried, Some(cobblestone(5)), "之后手上有 5 个圆石");
}

static CANCEL_SEEN: AtomicU32 = AtomicU32::new(0);

fn init_cancel(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_mouse_pressed(|ev, _| {
        CANCEL_SEEN.fetch_add(1, Ordering::SeqCst);
        ev.cancel();
    });
}
static CANCEL_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_cancel };

/// client-extensions / 容器界面的鼠标事件 / 取消以后界面不处理
#[test]
fn mouse_press_cancelled() {
    let hooks = hooks_of(&CANCEL_MOD);
    let content = ClientContent::of(&hooks);
    let (mut g, mut sc, mut inv) = inventory_screen(false, Tab::Inventory);
    inv.items[3] = Some(cobblestone(5));
    let (x, y) = sc.test_slot_center(inv_slot(&sc, 3));
    with_inv(&mut sc, &mut inv, |sc, port| dispatch(content, sc, &mut g, port, x, y, false, MouseIn::Down(0)));
    assert_eq!(CANCEL_SEEN.load(Ordering::SeqCst), 1, "前提：处理器收到了按下事件");
    assert_eq!(inv.carried, None, "手上还是空的");
    assert_eq!(inv.items[3], Some(cobblestone(5)), "第 3 格还是 5 个圆石");
}

static DRAG_SEEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());

fn init_drag(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_mouse_dragged(|ev, _| DRAG_SEEN.lock().unwrap().push(ev.button));
}
static DRAG_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_drag };

/// client-extensions / 容器界面的鼠标事件 / 拖动
#[test]
fn mouse_drag_event() {
    let hooks = hooks_of(&DRAG_MOD);
    let content = ClientContent::of(&hooks);
    let (mut g, mut sc, mut inv) = inventory_screen(false, Tab::Inventory);
    let (x3, y3) = sc.test_slot_center(inv_slot(&sc, 3));
    let (x4, y4) = sc.test_slot_center(inv_slot(&sc, 4));
    with_inv(&mut sc, &mut inv, |sc, port| dispatch(content, sc, &mut g, port, x3, y3, false, MouseIn::Down(1)));
    with_inv(&mut sc, &mut inv, |sc, port| dispatch(content, sc, &mut g, port, x4, y4, false, MouseIn::Move));
    let seen = DRAG_SEEN.lock().unwrap().clone();
    assert!(!seen.is_empty(), "拖动事件至少触发 1 次");
    assert!(seen.iter().all(|&b| b == 3), "拖动事件的键是 3（右键）：{seen:?}");
}

static WHEEL_USED_SEEN: AtomicU32 = AtomicU32::new(0);

fn init_wheel_used(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_mouse_scrolled(|_, _| {
        WHEEL_USED_SEEN.fetch_add(1, Ordering::SeqCst);
    });
}
static WHEEL_USED_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_wheel_used };

/// client-extensions / 容器界面的鼠标事件 / 界面用掉的滚轮不触发
#[test]
fn wheel_used_by_screen_not_fired() {
    let hooks = hooks_of(&WHEEL_USED_MOD);
    let content = ClientContent::of(&hooks);
    // 建筑方块页（物品远多于一屏 45 格）
    let (mut g, mut sc, mut inv) = inventory_screen(true, Tab::Items(0));
    // 物品网格的内容在画界面时才算出来，先画一帧
    let mut cv = Canvas::new(1.0, g.atlas.white);
    sc.draw(&mut g, &mut cv, &::game::Game::new(Default::default(), sim::player::GameMode::Creative), &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
    let first = sc.test_slot_of(SlotRef::Grid(0)).expect("物品页有物品网格");
    let last = sc.test_slot_of(SlotRef::Grid(44)).expect("物品网格一屏 45 格");
    let grid_first = |sc: &mut Screen, inv: &mut Inventory| with_inv(sc, inv, |sc, port| ModScreen { sc, port }.stack(first));
    let before = grid_first(&mut sc, &mut inv);
    assert!(before.is_some(), "前提：物品网格第一格有东西");
    assert!(with_inv(&mut sc, &mut inv, |sc, port| ModScreen { sc, port }.stack(last)).is_some(), "前提：物品网格一屏是满的");
    let (x, y) = sc.test_slot_center(first);
    // 往下滚一格
    with_inv(&mut sc, &mut inv, |sc, port| dispatch(content, sc, &mut g, port, x, y, false, MouseIn::Wheel(-1.0)));
    assert_eq!(WHEEL_USED_SEEN.load(Ordering::SeqCst), 0, "滚轮事件触发 0 次");
    assert_ne!(grid_first(&mut sc, &mut inv), before, "物品网格滚动了（第一格换了物品）");
}

static WHEEL_FREE_SEEN: Mutex<Vec<f64>> = Mutex::new(Vec::new());

fn init_wheel_free(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_mouse_scrolled(|ev, _| WHEEL_FREE_SEEN.lock().unwrap().push(ev.scroll_y));
}
static WHEEL_FREE_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_wheel_free };

/// client-extensions / 容器界面的鼠标事件 / 界面没用掉的滚轮触发
#[test]
fn wheel_not_used_by_screen_fired() {
    let hooks = hooks_of(&WHEEL_FREE_MOD);
    let content = ClientContent::of(&hooks);
    // 生存物品栏，第 3 格空着（格子里有东西时界面里的 Mouse Tweaks 滚轮手势会用掉滚轮）
    let (mut g, mut sc, mut inv) = inventory_screen(false, Tab::Inventory);
    let (x, y) = sc.test_slot_center(inv_slot(&sc, 3));
    // 往上滚一格
    with_inv(&mut sc, &mut inv, |sc, port| dispatch(content, sc, &mut g, port, x, y, false, MouseIn::Wheel(1.0)));
    let seen = WHEEL_FREE_SEEN.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "滚轮事件触发 1 次：{seen:?}");
    assert!(seen[0] > 0.0, "往上滚，事件的滚动量应是正的：{}", seen[0]);
}

static PAUSE_SEEN: AtomicU32 = AtomicU32::new(0);

fn init_pause(r: &mut modapi::Registrar) {
    use modapi::client::ClientRegistrar;
    r.on_mouse_pressed(|_, _| {
        PAUSE_SEEN.fetch_add(1, Ordering::SeqCst);
    });
}
static PAUSE_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_test_a", deps: &[], init: init_pause };

/// client-extensions / 容器界面的鼠标事件 / 别的界面不触发
/// 暂停菜单的鼠标输入走 `Menu::mouse_down`（main.rs 里只有容器界面调 `dispatch`）。
#[test]
fn pause_menu_not_fired() {
    let hooks = hooks_of(&PAUSE_MOD);
    let _content = ClientContent::of(&hooks);
    let mut g = Gui::new(None, None, "en_us");
    g.resize(1280, 720);
    g.mod_hooks = Some(hooks.clone());
    let mut o = Options::default();
    let mut m = Menu::pause();
    m.mouse_down(&mut g, &mut o, 0, false);
    assert_eq!(PAUSE_SEEN.load(Ordering::SeqCst), 0, "处理器收到 0 次");
}

/// client-extensions / 容器界面接口 / 点一格等于鼠标点
#[test]
fn container_click_slot_like_mouse() {
    let (_g, mut sc, mut inv) = inventory_screen(false, Tab::Inventory);
    inv.items[3] = Some(cobblestone(5));
    let i = inv_slot(&sc, 3);
    with_inv(&mut sc, &mut inv, |sc, port| ModScreen { sc, port }.click_slot(i, 0, false));
    assert_eq!(inv.carried, Some(cobblestone(5)), "手上有 5 个圆石");
    assert_eq!(inv.items[3], None, "第 3 格空了");
}

/// client-extensions / 容器界面接口 / 按着 Shift 点一格
#[test]
fn container_shift_click_slot() {
    let (mut sc, mut inv) = block_screen(sim::uses::Menu::Chest(glam::IVec3::new(0, 64, 0), None), "chest");
    inv.items[3] = Some(cobblestone(5));
    let i = inv_slot(&sc, 3);
    let b0 = sc.test_slot_of(SlotRef::Box(0)).expect("箱子界面有箱子的第一格");
    let boxes: Vec<usize> = (0..27).map(|k| sc.test_slot_of(SlotRef::Box(k)).expect("箱子有 27 格")).collect();
    with_inv(&mut sc, &mut inv, |sc, port| {
        let mut ms = ModScreen { sc, port };
        assert!(boxes.iter().all(|&k| ms.stack(k).is_none()), "前提：箱子是空的");
        ms.click_slot(i, 0, true);
        assert_eq!(ms.stack(b0), Some(cobblestone(5)), "箱子的第一格有 5 个圆石");
    });
    assert_eq!(inv.items[3], None, "物品栏第 3 格空了");
}

/// client-extensions / 容器界面接口 / 查格子的种类
#[test]
fn container_slot_kinds() {
    let (mut sc, mut inv) = block_screen(sim::uses::Menu::Craft(glam::IVec3::new(0, 64, 0)), "crafting_table");
    let result = sc.test_slot_of(SlotRef::Result).expect("工作台界面有结果格");
    let own = inv_slot(&sc, 3);
    with_inv(&mut sc, &mut inv, |sc, port| {
        let ms = ModScreen { sc, port };
        assert!(ms.is_crafting_output(result), "结果格\"只出不进\"为真");
        assert!(!ms.is_player_inventory(result), "结果格\"玩家物品栏的\"为假");
        assert!(!ms.is_crafting_output(own), "物品栏的格子\"只出不进\"为假");
        assert!(ms.is_player_inventory(own), "物品栏的格子\"玩家物品栏的\"为真");
    });
}

/// client-extensions / 容器界面接口 / 位置下面是哪一格
/// "返回 3"指物品栏第 3 格在界面里的编号（`ContainerScreen` 的格子按 `menu.slots` 的下标编号）。
#[test]
fn container_slot_under_mouse() {
    let (_g, mut sc, mut inv) = inventory_screen(false, Tab::Inventory);
    let i = inv_slot(&sc, 3);
    let (x, y) = sc.test_slot_center(i);
    with_inv(&mut sc, &mut inv, |sc, port| {
        let ms = ModScreen { sc, port };
        assert_eq!(ms.slot_under_mouse(x as f64, y as f64), Some(i), "第 3 格中心的位置下面是第 3 格");
        assert_eq!(ms.slot_under_mouse(1.0, 1.0), None, "界面外面的位置下面没有格子");
    });
}

/// client-extensions / 容器界面接口 / 创造模式的物品网格不该碰
#[test]
fn container_creative_grid_ignored() {
    let (_g, mut sc, mut inv) = inventory_screen(true, Tab::Items(0));
    let k = sc.test_slot_of(SlotRef::Grid(0)).expect("物品页有物品网格");
    with_inv(&mut sc, &mut inv, |sc, port| {
        let ms = ModScreen { sc, port };
        assert!(ms.is_ignored(k), "物品网格里的一格\"不该碰\"为真");
    });
}
