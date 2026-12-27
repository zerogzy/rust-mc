//! 场景测试：能力 `mod-client-events` 里 HUD 的完整层顺序、层画之前和之后的事件（openspec 变更 mod-client-events，design.md D6）。
//! 每个测试用自己的模组和自己的 static 记录（测试并行跑）。

use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::gui::hudwalk::{HudState, Sleep, hide_crosshair, wanted};
use crate::inventory::{Inventory, Stack};
use gfx::GuiVertex;
use modapi::client::event::*;
use modapi::client::gui_layer::{GuiLayers, LayerAt};
use modapi::client::{ClientContent, ClientRegistrar};
use modapi::{Env, Hooks, ModDef, Prio, Registrar};
use sim::player::{GameMode, Player};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const CROSSHAIR: &str = "minecraft:crosshair";
const HOTBAR: &str = "minecraft:hotbar";
const PLAYER_HEALTH: &str = "minecraft:player_health";

// ---------------- 辅助 ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<测试名>`，丢掉时删除（测试失败 panic 时也删）。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 假的原版 jar 里有的贴图（`textures/` 下），各一张 9×9 的纯色图。
const TEXTURES: [&str; 13] = [
    "gui/sprites/hud/hotbar",
    "gui/sprites/hud/hotbar_selection",
    "gui/sprites/hud/hotbar_offhand_left",
    "gui/sprites/hud/heart/container",
    "gui/sprites/hud/heart/full",
    "gui/sprites/hud/food_empty",
    "gui/sprites/hud/food_full",
    "gui/sprites/widget/button",
    "gui/sprites/widget/button_highlighted",
    "item/clock_00",
    "item/clock_05",
    "misc/powder_snow_outline",
    "block/fire_1",
];

fn png(c: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 9, 9);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().expect("写 png 头").write_image_data(&c.repeat(81)).expect("写 png 像素");
    out
}

/// 用假的原版 jar 建界面，320×240。先绑定 `Temp`、后绑定 `Gui`，这样 jar 先关、目录后删。
fn gui(test: &str) -> (Temp, Gui) {
    let tmp = Temp(std::env::temp_dir().join(format!("rmc-test-{}-{test}", std::process::id())));
    let _ = std::fs::remove_dir_all(&tmp.0);
    std::fs::create_dir_all(&tmp.0).expect("建临时目录");
    let p = tmp.0.join("client.jar");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).expect("建假的原版 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (i, n) in TEXTURES.iter().enumerate() {
        z.start_file(format!("assets/minecraft/textures/{n}.png"), opt).expect("写 zip 条目");
        z.write_all(&png([i as u8 * 20, 255 - i as u8 * 20, 100, 255])).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0));
    let mut g = Gui::new(Some(jar), None, "en_us");
    g.size = (320.0, 240.0);
    (tmp, g)
}

fn hooks_of(m: &'static ModDef) -> Arc<Hooks> {
    Arc::new(modapi::build(&[m], &Env::default()).expect("测试模组应通过启动检查"))
}

const fn test_mod(init: fn(&mut Registrar)) -> ModDef {
    ModDef { id: "rmc_test_ui", deps: &[], init }
}

/// 满血的玩家。
fn player(mode: GameMode) -> Player {
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), mode);
    p.mode = mode;
    p.vitals.health = 20.0;
    p.vitals.absorption = 0.0;
    p
}

/// 第一格有 5 个石头的物品栏。
fn stones() -> Inventory {
    let mut inv = Inventory::default();
    inv.items[0] = Some(stack("stone", 5));
    inv
}

fn stack(name: &str, count: u8) -> Stack {
    Stack::named(name, count).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 照完整的层顺序画一帧（缩放 1），返回画布和准星画不画。
fn walk(g: &mut Gui, hooks: &Hooks, p: &Player, inv: &Inventory, hidden: bool) -> (Canvas, bool) {
    let (content, bus) = (ClientContent::of(hooks), ClientBus::of(hooks));
    assert!(wanted(content, bus), "前提：有新的层或层事件的处理器，照完整的层顺序画");
    let s = HudState { player: p, inv, level: None, partial_tick: 0.5, hidden, scoped: false, first_person: true, no_hotbar: false, no_chat: false, ticks: 0, sleep: Sleep::default() };
    g.icons.frame();
    let mut cv = Canvas::new(1.0, g.atlas.white);
    let crosshair = g.walk_hud(&mut cv, content, bus, &s);
    (cv, crosshair)
}

/// 完整的层顺序。
fn order(hooks: &Hooks) -> Vec<String> {
    ClientContent::of(hooks).full_layers().map(|(id, _)| id.to_owned()).collect()
}

/// 一段顶点的 (位置最小, 位置最大, uv 最小, uv 最大)。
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

/// 画布里满足 `f` 的四边形（6 个顶点一组）的下标。
fn quads_where(cv: &Canvas, f: impl Fn(&[GuiVertex]) -> bool) -> Vec<usize> {
    assert_eq!(cv.verts.len() % 6, 0, "画布的顶点数应是 6 的倍数");
    cv.verts.chunks(6).enumerate().filter(|(_, q)| f(q)).map(|(i, _)| i).collect()
}

/// 用精灵 `name` 画的四边形。
fn sprite_quads(g: &mut Gui, cv: &Canvas, name: &str) -> Vec<usize> {
    tex_quads(g, cv, &format!("gui/sprites/{name}"))
}

/// 用贴图 `name`（`textures/` 下的路径）画的四边形。
fn tex_quads(g: &mut Gui, cv: &Canvas, name: &str) -> Vec<usize> {
    let r: Rect = g.tex(name).unwrap_or_else(|| panic!("假的原版 jar 里应有 {name}"));
    let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32);
    quads_where(cv, |q| {
        let (_, _, a, b) = bounds(q);
        a[0] >= x0 && a[1] >= y0 && b[0] <= x1 && b[1] <= y1
    })
}

/// 快捷栏那一条（界面底边往上 23 像素以内）里的四边形：底图、选中框、物品和数量。别的层都画在它上方。
fn hotbar_quads(cv: &Canvas) -> Vec<usize> {
    quads_where(cv, |q| bounds(q).1[1] > 240.0 - 22.0)
}

/// 从 (x, 3) 到 (x + 10, 13) 的纯色块。
fn mark_quads(g: &Gui, cv: &Canvas, x: f32) -> Vec<usize> {
    let w = g.atlas.white;
    let uv = [w.x as f32 + 0.5, w.y as f32 + 0.5];
    quads_where(cv, |q| bounds(q) == ([x, 3.0], [x + 10.0, 13.0], uv, uv))
}

/// 取走记录。
fn take(log: &Mutex<Vec<String>>) -> Vec<String> {
    std::mem::take(&mut *log.lock().unwrap())
}

/// 把画之前、画之后的层各记进一个表。
fn log_layers(r: &mut Registrar, pre: &'static Mutex<Vec<String>>, post: &'static Mutex<Vec<String>>) {
    r.on_client::<GuiLayerPre>(Prio::First, move |ev| pre.lock().unwrap().push(ev.layer.to_owned()));
    r.on_client::<GuiLayerPost>(Prio::First, move |ev| post.lock().unwrap().push(ev.layer.to_owned()));
}

/// 只订阅、什么都不做的模组：对照用。
static QUIET: ModDef = test_mod(|r| r.on_client::<GuiLayerPre>(Prio::Normal, |_| {}));

// ---------------- 原版的每一层都能当锚点 ----------------

/// mod-client-events / 原版的每一层都能当锚点 / 顺序表
#[test]
fn full_layer_order() {
    let ids = order(&Hooks::empty());
    assert_eq!(ids.len(), 24);
    assert_eq!(ids[0], "minecraft:camera_overlays");
    assert_eq!(ids[1], "minecraft:crosshair");
    assert_eq!(ids[23], "minecraft:subtitle_overlay");
    let hotbar = ids.iter().position(|l| l == "minecraft:hotbar").expect("应有 minecraft:hotbar");
    assert_eq!(ids[hotbar + 1], "minecraft:player_health", "快捷栏紧挨在血条前面");
}

static BAR_MOD: ModDef = test_mod(|r| r.add_gui_layer(LayerAt::Above(HOTBAR), "rmc_test_ui:bar", |g, _| g.fill(2, 3, 12, 13, 0xFF12_3456)));

/// mod-client-events / 原版的每一层都能当锚点 / 插在快捷栏上面
#[test]
fn layer_above_hotbar() {
    let (_tmp, mut g) = gui("layer_above_hotbar");
    let hooks = hooks_of(&BAR_MOD);
    let ids = order(&hooks);
    assert_eq!(ids.len(), 25);
    let hotbar = ids.iter().position(|l| l == HOTBAR).expect("应有 minecraft:hotbar");
    assert_eq!(ids[hotbar + 1], "rmc_test_ui:bar", "紧跟在快捷栏后面");

    let (cv, _) = walk(&mut g, &hooks, &player(GameMode::Survival), &stones(), false);
    let marks = mark_quads(&g, &cv, 2.0);
    assert_eq!(marks.len(), 1, "层画一次");
    assert_eq!(sprite_quads(&mut g, &cv, "hud/hotbar").len(), 1, "快捷栏底图画一次");
    let bar = hotbar_quads(&cv);
    let hearts = sprite_quads(&mut g, &cv, "hud/heart/container");
    assert_eq!(hearts.len(), 10, "血量上限 20 应画 10 个心形底图");
    assert!(marks[0] > *bar.last().unwrap(), "层（第 {} 个四边形）应在快捷栏（{bar:?}）之后", marks[0]);
    assert!(marks[0] < hearts[0], "层（第 {} 个四边形）应在血条（{hearts:?}）之前", marks[0]);
}

static ENDS_MOD: ModDef = test_mod(|r| {
    r.add_gui_layer(LayerAt::AboveAll, "rmc_test_ui:top", |g, _| g.fill(20, 3, 30, 13, 0xFF12_3456));
    r.add_gui_layer(LayerAt::BelowAll, "rmc_test_ui:bottom", |g, _| g.fill(2, 3, 12, 13, 0xFF65_4321));
});

/// mod-client-events / 原版的每一层都能当锚点 / 最上面和最下面
#[test]
fn layers_at_both_ends() {
    let (_tmp, mut g) = gui("layers_at_both_ends");
    let hooks = hooks_of(&ENDS_MOD);
    let ids = order(&hooks);
    assert_eq!(ids.len(), 26);
    assert_eq!(ids[25], "rmc_test_ui:top");
    assert_eq!(ids[0], "rmc_test_ui:bottom");

    // 画的先后和顺序表一致
    let (cv, _) = walk(&mut g, &hooks, &player(GameMode::Survival), &stones(), false);
    let last = cv.verts.len() / 6 - 1;
    assert_eq!(mark_quads(&g, &cv, 20.0), [last], "最上面的层最后画");
    assert_eq!(mark_quads(&g, &cv, 2.0), [0usize], "最下面的层最先画");
}

static NO_ANCHOR_MOD: ModDef = test_mod(|r| r.add_gui_layer(LayerAt::Above("minecraft:no_such_layer"), "rmc_test_ui:lost", |_, _| {}));

/// mod-client-events / 原版的每一层都能当锚点 / 锚点不存在
#[test]
fn missing_anchor_fails() {
    let e = modapi::build(&[&NO_ANCHOR_MOD], &Env::default()).err().expect("锚点不存在应启动失败");
    assert!(e.contains("minecraft:no_such_layer"), "报错里应含有锚点的 id：{e}");
}

// ---------------- HUD 层画之前和之后的事件 ----------------

static HOTBAR_PRE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HOTBAR_POST: Mutex<Vec<String>> = Mutex::new(Vec::new());
static NO_HOTBAR_MOD: ModDef = test_mod(|r| {
    log_layers(r, &HOTBAR_PRE, &HOTBAR_POST);
    r.on_client::<GuiLayerPre>(Prio::Normal, |ev| {
        if ev.layer == HOTBAR {
            ev.cancel();
        }
    });
});

/// mod-client-events / HUD 层画之前和之后的事件 / 取消快捷栏
#[test]
fn cancel_hotbar() {
    let (_tmp, mut g) = gui("cancel_hotbar");
    let (p, inv) = (player(GameMode::Survival), stones());
    // 对照：不取消时画快捷栏
    let (cv, _) = walk(&mut g, &hooks_of(&QUIET), &p, &inv, false);
    assert_eq!(sprite_quads(&mut g, &cv, "hud/hotbar").len(), 1, "对照：不取消时画快捷栏");
    assert!(hotbar_quads(&cv).len() > 2, "对照：底图、选中框以外还有物品");

    let (cv, _) = walk(&mut g, &hooks_of(&NO_HOTBAR_MOD), &p, &inv, false);
    assert!(hotbar_quads(&cv).is_empty(), "快捷栏（底图、选中框、物品）不画");
    assert_eq!(sprite_quads(&mut g, &cv, "hud/heart/container").len(), 10, "血条照常画");
    assert_eq!(sprite_quads(&mut g, &cv, "hud/heart/full").len(), 10, "血条照常画");
    let (pre, post) = (take(&HOTBAR_PRE), take(&HOTBAR_POST));
    assert_eq!(pre.iter().filter(|l| *l == HOTBAR).count(), 1, "快捷栏的画之前收到一次");
    assert!(!post.iter().any(|l| l == HOTBAR), "快捷栏的画之后不发：{post:?}");
    assert!(post.iter().any(|l| l == PLAYER_HEALTH), "血条的画之后照发：{post:?}");
}

static NO_CROSSHAIR_MOD: ModDef = test_mod(|r| {
    r.on_client::<GuiLayerPre>(Prio::Normal, |ev| {
        if ev.layer == CROSSHAIR {
            ev.cancel();
        }
    });
});

/// mod-client-events / HUD 层画之前和之后的事件 / 取消准星
///
/// 准星在后处理里画，`main.rs` 在 `walk_hud` 返回假时用 `hide_crosshair` 关标记；这里照样接起来。
#[test]
fn cancel_crosshair() {
    let (_tmp, mut g) = gui("cancel_crosshair");
    let (p, inv) = (player(GameMode::Survival), stones());
    let mut frame = |hooks: &Hooks, mut flags: f32| {
        if !walk(&mut g, hooks, &p, &inv, false).1 {
            hide_crosshair(&mut flags);
        }
        flags
    };
    // 界面尺寸 2（位 4 起）、亮度选项（位 2）、普通准星（位 1），小数部分是夜视
    let on = 38.99f32;
    assert_eq!(frame(&hooks_of(&QUIET), on), on, "对照：不取消时标记不动");
    let off = frame(&hooks_of(&NO_CROSSHAIR_MOD), on);
    assert_eq!(off as u32 & 0b10, 0, "准星标记是关的");
    assert_eq!(off as u32, 36, "别的标记不动");
    assert_eq!(off.fract(), on.fract(), "夜视不动");
    // 枪的准星（位 3）
    assert_eq!(frame(&hooks_of(&NO_CROSSHAIR_MOD), 44.0), 36.0, "枪的准星标记也关");
}

static EACH_PRE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static EACH_POST: Mutex<Vec<String>> = Mutex::new(Vec::new());
static EACH_MOD: ModDef = test_mod(|r| log_layers(r, &EACH_PRE, &EACH_POST));

/// mod-client-events / HUD 层画之前和之后的事件 / 每一层都发
#[test]
fn events_for_every_layer() {
    let (_tmp, mut g) = gui("events_for_every_layer");
    let hooks = hooks_of(&EACH_MOD);
    walk(&mut g, &hooks, &player(GameMode::Survival), &stones(), false);
    let (pre, post) = (take(&EACH_PRE), take(&EACH_POST));
    assert_eq!((pre.len(), post.len()), (24, 24));
    let ids = order(&hooks);
    assert_eq!(pre, ids, "画之前的先后和完整顺序一样");
    assert_eq!(post, ids, "画之后的先后和完整顺序一样");
}

static HIDDEN_PRE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HIDDEN_POST: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HIDDEN_MOD: ModDef = test_mod(|r| log_layers(r, &HIDDEN_PRE, &HIDDEN_POST));

/// mod-client-events / HUD 层画之前和之后的事件 / 隐藏界面
#[test]
fn events_when_hidden() {
    let (_tmp, mut g) = gui("events_when_hidden");
    let (p, inv) = (player(GameMode::Survival), stones());
    // 对照：不隐藏时快捷栏、血条、准星都画，下面的判断方法看得出来
    let (cv, crosshair) = walk(&mut g, &hooks_of(&QUIET), &p, &inv, false);
    assert_eq!(sprite_quads(&mut g, &cv, "hud/hotbar").len(), 1, "对照：不隐藏时画快捷栏");
    assert!(hotbar_quads(&cv).len() > 2, "对照：底图、选中框以外还有物品");
    assert_eq!(sprite_quads(&mut g, &cv, "hud/heart/container").len(), 10, "对照：不隐藏时画血条");
    assert_eq!(sprite_quads(&mut g, &cv, "hud/heart/full").len(), 10, "对照：不隐藏时画血条");
    assert!(crosshair, "对照：不隐藏时画准星");

    let hooks = hooks_of(&HIDDEN_MOD);
    let (cv, crosshair) = walk(&mut g, &hooks, &p, &inv, true);
    let (pre, post) = (take(&HIDDEN_PRE), take(&HIDDEN_POST));
    assert_eq!((pre.len(), post.len()), (24, 24));
    let ids = order(&hooks);
    assert_eq!(pre, ids, "画之前的先后和完整顺序一样");
    assert_eq!(post, ids, "画之后的先后和完整顺序一样");
    assert!(sprite_quads(&mut g, &cv, "hud/hotbar").is_empty(), "快捷栏不画");
    assert!(hotbar_quads(&cv).is_empty(), "快捷栏（底图、选中框、物品）不画");
    assert!(sprite_quads(&mut g, &cv, "hud/heart/container").is_empty(), "血条不画");
    assert!(sprite_quads(&mut g, &cv, "hud/heart/full").is_empty(), "血条不画");
    assert!(!crosshair, "准星标记是关的");
}

static HIDDEN_LAYER_PRE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HIDDEN_LAYER_POST: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HIDDEN_NEW_CALLS: AtomicUsize = AtomicUsize::new(0);
static HIDDEN_OLD_CALLS: AtomicUsize = AtomicUsize::new(0);
static HIDDEN_LAYERS_MOD: ModDef = test_mod(|r| {
    log_layers(r, &HIDDEN_LAYER_PRE, &HIDDEN_LAYER_POST);
    r.add_gui_layer(LayerAt::Above(HOTBAR), "rmc_test_ui:new", |_, _| {
        HIDDEN_NEW_CALLS.fetch_add(1, Ordering::Relaxed);
    });
    r.register_layer_above("minecraft:food_level", "rmc_test_ui:old", |_, _| {
        HIDDEN_OLD_CALLS.fetch_add(1, Ordering::Relaxed);
    });
});

/// mod-client-events / HUD 层画之前和之后的事件 / 隐藏界面时的模组层
#[test]
fn mod_layers_when_hidden() {
    let (_tmp, mut g) = gui("mod_layers_when_hidden");
    let hooks = hooks_of(&HIDDEN_LAYERS_MOD);
    let (p, inv) = (player(GameMode::Survival), stones());
    // 取走两层各自的调用次数：(新方法, 旧方法)
    let calls = || (HIDDEN_NEW_CALLS.swap(0, Ordering::Relaxed), HIDDEN_OLD_CALLS.swap(0, Ordering::Relaxed));

    walk(&mut g, &hooks, &p, &inv, false);
    assert_eq!(calls(), (1, 1), "对照：不隐藏时两层都调用一次");
    take(&HIDDEN_LAYER_PRE);
    take(&HIDDEN_LAYER_POST);

    walk(&mut g, &hooks, &p, &inv, true);
    assert_eq!(calls(), (1, 0), "隐藏时新方法插的调用一次，旧方法插的不调用");
    for (when, log) in [("画之前", take(&HIDDEN_LAYER_PRE)), ("画之后", take(&HIDDEN_LAYER_POST))] {
        for id in ["rmc_test_ui:new", "rmc_test_ui:old"] {
            assert_eq!(log.iter().filter(|l| *l == id).count(), 1, "{id} 的{when}应收到一次：{log:?}");
        }
    }
}

/// mod-client-events / HUD 层画之前和之后的事件 / 隐藏界面时的相机叠加
#[test]
fn camera_overlays_when_hidden() {
    let (_tmp, mut g) = gui("camera_overlays_when_hidden");
    let hooks = hooks_of(&QUIET);
    let (mut p, inv) = (player(GameMode::Survival), stones());
    (p.vitals.fire, p.vitals.frozen) = (100, 70);
    assert!(p.vitals.frost() > 0.0, "前提：冻出了冰霜");

    let (cv, _) = walk(&mut g, &hooks, &p, &inv, false);
    assert!(!tex_quads(&mut g, &cv, "block/fire_1").is_empty(), "不隐藏时画火");
    assert!(!tex_quads(&mut g, &cv, "misc/powder_snow_outline").is_empty(), "不隐藏时画冰霜");

    let (cv, _) = walk(&mut g, &hooks, &p, &inv, true);
    assert!(!tex_quads(&mut g, &cv, "block/fire_1").is_empty(), "隐藏时照样画火");
    assert!(tex_quads(&mut g, &cv, "misc/powder_snow_outline").is_empty(), "隐藏时不画冰霜");
}

/// 用旧方法插层的模组，不算“新的方法”。
static OLD_WAY_MOD: ModDef = test_mod(|r| r.register_layer_above("minecraft:food_level", "rmc_test_ui:old", |_, _| {}));
/// 只订阅画之后。
static POST_ONLY_MOD: ModDef = test_mod(|r| r.on_client::<GuiLayerPost>(Prio::Normal, |_| {}));

/// 拆成三段之前的 `Gui::hud`，照抄 5678848 的 `gui/mod.rs`。
/// 改动：私有的 `tips` 队头、`tool_timer` 从参数传。
#[allow(clippy::too_many_arguments)]
fn hud_before(g: &mut Gui, cv: &mut Canvas, inv: &Inventory, creative: bool, spectator: bool, pt: f32, tip: Option<(String, i32)>, tool_timer: i32) {
    message_before(g, cv, pt, tip);
    if spectator {
        return;
    }
    hotbar_before(g, cv, inv, pt);
    item_name_before(g, cv, inv, creative, tool_timer);
}

#[inline(never)]
fn message_before(g: &mut Gui, cv: &mut Canvas, pt: f32, tip: Option<(String, i32)>) {
    if let Some((s, left)) = tip {
        let a = ((left as f32 - pt) * 255.0 / 20.0).clamp(0.0, 255.0) as u32;
        let lines = g.wrap(&s, (g.size.0 - 40.0).min(320.0));
        let y0 = g.size.1 - 86.0 - lines.len() as f32 * 10.0;
        for (k, l) in lines.iter().enumerate().filter(|_| a > 8) {
            let w = g.text_width(l);
            g.text(cv, l, ((g.size.0 - w) / 2.0).floor(), y0 + k as f32 * 10.0, a << 24 | 0xFF_AA00, true);
        }
    }
    if g.message.1 > 0 {
        let a = ((g.message.1 as f32 - pt) * 255.0 / 20.0).clamp(0.0, 255.0) as u32;
        let s = g.message.0.clone();
        let w = g.text_width(&s);
        if a > 8 {
            g.text(cv, &s, ((g.size.0 - w) / 2.0).floor(), g.size.1 - 72.0, a << 24 | 0xFF_FFFF, true);
        }
    }
}

#[inline(never)]
fn hotbar_before(g: &mut Gui, cv: &mut Canvas, inv: &Inventory, pt: f32) {
    let cx = (g.size.0 / 2.0).floor();
    let h = g.size.1;
    if let Some(r) = g.sprite("hud/hotbar") {
        cv.blit(r, cx - 91.0, h - 22.0, 182.0, 22.0);
    }
    if let Some(r) = g.sprite("hud/hotbar_selection") {
        cv.blit(r, cx - 92.0 + inv.selected as f32 * 20.0, h - 23.0, 24.0, 23.0);
    }
    if let Some(off) = inv.offhand {
        if let Some(r) = g.sprite("hud/hotbar_offhand_left") {
            cv.blit(r, cx - 120.0, h - 23.0, 29.0, 24.0);
        }
        g.item(cv, off, cx - 117.0, h - 19.0, 0.0);
    }
    for i in 0..9 {
        if let Some(s) = inv.items[i] {
            let pop = inv.pop[i] as f32 - pt;
            g.item(cv, s, cx - 88.0 + 20.0 * i as f32, h - 19.0, pop);
        }
    }
}

#[inline(never)]
fn item_name_before(g: &mut Gui, cv: &mut Canvas, inv: &Inventory, creative: bool, tool_timer: i32) {
    let h = g.size.1;
    if tool_timer > 0
        && let Some(s) = inv.selected_stack()
    {
        let name = g.stack_name(&s);
        let alpha = ((tool_timer * 256 / 10) as u32).min(255);
        if alpha > 0 {
            let w = g.text_width(&name);
            let x = ((g.size.0 - w) / 2.0).floor();
            let y = h - 59.0 + if creative { 14.0 } else { 0.0 };
            // black_box：颜色的低位让编译器推成常量时，编译这个函数要几十 GB 内存（`docs/lessons.md`）
            g.font.draw_as(cv, &mut g.atlas, &name, x, y, std::hint::black_box((alpha << 24) | 0xFF_FFFF), true, s.title != 0);
        }
    }
}

/// 拆出来之前睡觉遮罩的画法，照抄 5678848 的 `main.rs`。改动：状态从 `Sleep` 取。
fn sleep_before(g: &mut Gui, cv: &mut Canvas, s: Sleep) {
    if s.timer > 0 {
        let t = s.timer as f32;
        let a = if t > 100.0 { 1.0 - (t - 100.0) / 10.0 } else { t / 100.0 };
        let (w, h) = g.size;
        cv.fill(0.0, 0.0, w, h, ((220.0 * a) as u32) << 24 | 0x10_1020);
        if s.in_bed {
            let k = s.clock;
            if let Some(r) = g.tex(&format!("item/clock_{k:02}")) {
                cv.blit(r, w - 80.0, 16.0, 64.0, 64.0);
            }
            let s = g.tr("multiplayer.stopSleeping");
            g.button(cv, &s, [(w / 2.0).floor() - 100.0, h - 40.0, 200.0, 20.0]);
        }
    }
}

/// 逐个顶点的全部内容，按位比。
fn verts(cv: &Canvas) -> Vec<[u32; 9]> {
    cv.verts.iter().map(|v| [v.pos[0], v.pos[1], v.uv[0], v.uv[1], v.color[0], v.color[1], v.color[2], v.color[3], v.layer].map(f32::to_bits)).collect()
}

const SCALE: f32 = 2.0;
const PT: f32 = 0.5;
/// 语言文件里没有的键原样显示；这句比 280 像素宽，会折行。
const TIP: &str = "rmc test tip that is long enough to be wrapped into more than one line on screen";

/// 提示显示几刻。
fn tip_ticks() -> i32 {
    80 + TIP.chars().count() as i32 * 3
}

/// 对照拆之前的画法时的一种状态。
struct HudCase {
    mode: GameMode,
    offhand: Option<Stack>,
    selected: usize,
    /// 有没有提示和消息。
    text: bool,
    /// 过了几刻。
    after: i32,
}

/// 这种状态下新旧画法的顶点一样。
#[inline(never)]
fn same_as_before(g: &mut Gui, inv: &mut Inventory, HudCase { mode, offhand, selected, text, after }: HudCase) {
    let tip_ticks = tip_ticks();
    let (creative, spectator) = (mode == GameMode::Creative, mode == GameMode::Spectator);
    let case = format!("{mode_name}，副手 {off}，选中 {selected}，提示和消息 {text}，过了 {after} 刻", mode_name = if spectator { "旁观" } else if creative { "创造" } else { "生存" }, off = offhand.is_some());
    (inv.offhand, inv.selected) = (offhand, selected);
    // 清掉上一种状态，再走 after + 1 刻
    g.tick(None);
    g.forget_tips();
    g.message = (String::new(), 0);
    if text {
        g.tip(TIP);
        g.message = ("rmc test message".into(), 50);
    }
    for _ in 0..=after {
        g.tick(inv.selected_stack());
    }
    let tip = text.then(|| (TIP.to_owned(), tip_ticks - 1 - after));
    let tool_timer = (40 - after).max(0);

    let mut old = Canvas::new(SCALE, g.atlas.white);
    hud_before(g, &mut old, inv, creative, spectator, PT, tip, tool_timer);
    let mut new = Canvas::new(SCALE, g.atlas.white);
    g.hud(&mut new, inv, creative, spectator, PT);

    // 先确认这个状态真的画了要比的东西
    let row = |y: f32| quads_where(&old, |q| bounds(q).0[1] == y * SCALE).len();
    assert_eq!(old.verts.is_empty(), spectator && !text, "{case}：有没有画东西");
    assert_eq!(row(240.0 - 72.0) > 0, text && after < 49, "{case}：消息");
    assert_eq!(row(240.0 - 86.0 - 10.0) > 0, text, "{case}：提示的最后一行");
    assert_eq!(row(240.0 - 86.0 - 20.0) > 0, text, "{case}：提示折成了几行");
    let name_y = if creative { 240.0 - 45.0 } else { 240.0 - 59.0 };
    assert_eq!(row(name_y) > 0, !spectator && tool_timer > 0, "{case}：物品名");
    assert_eq!(sprite_quads(g, &old, "hud/hotbar").len(), !spectator as usize, "{case}：快捷栏");
    assert_eq!(sprite_quads(g, &old, "hud/hotbar_offhand_left").len(), (!spectator && offhand.is_some()) as usize, "{case}：副手格");

    assert!(verts(&old) == verts(&new), "{case}：和拆之前画的顶点不一样（{} 个、{} 个）", old.verts.len(), new.verts.len());
}

/// mod-client-events / HUD 层画之前和之后的事件 / 没有人订阅
///
/// 血条、饥饿条那一段（`draw_hud_layers`）和拆之前的对照在 `gui/vitals.rs` 的 `split_tests`。
#[test]
fn nobody_subscribed_same_vertices() {
    let on = |h: &Hooks| wanted(ClientContent::of(h), ClientBus::of(h));
    assert!(!on(&Hooks::empty()), "没有模组时走原来的画法");
    assert!(!on(&hooks_of(&OLD_WAY_MOD)), "只用旧方法插层时走原来的画法");
    assert!(on(&hooks_of(&BAR_MOD)) && on(&hooks_of(&QUIET)) && on(&hooks_of(&POST_ONLY_MOD)), "对照：新方法插层、订阅画之前、订阅画之后，都要照完整顺序画");

    let (_tmp, mut g) = gui("nobody_subscribed_same_vertices");
    g.scale = SCALE as u32;
    let mut inv = stones();
    inv.pop[0] = 3;
    inv.items[1] = Some(Stack { damage: 100, title: sim::item::title_id("rmc test name"), ..stack("iron_pickaxe", 1) });
    // 图标每帧限量画，先逐个画好，两边才拿到同样的图
    for s in [stack("stone", 1), stack("iron_pickaxe", 1), stack("stick", 1)] {
        g.icons.frame();
        let r = g.icons.item(s.id, g.scale, &mut g.atlas);
        assert!(r.w > 0, "前提：{} 的图标画好了", s.name());
    }
    let tip_ticks = tip_ticks();
    let mut cases = Vec::new();
    for mode in [GameMode::Survival, GameMode::Creative, GameMode::Spectator] {
        for offhand in [None, Some(stack("stick", 2))] {
            for selected in [0, 1] {
                for text in [false, true] {
                    // 刚换物品、物品名正在淡出（剩 5 刻）、提示正在淡出（剩 10 刻，物品名已经没了）
                    for after in [0, 35, tip_ticks - 11] {
                        cases.push(HudCase { mode, offhand, selected, text, after });
                    }
                }
            }
        }
    }
    assert_eq!(cases.len(), 72);
    for c in cases {
        same_as_before(&mut g, &mut inv, c);
    }

    // 睡觉遮罩也从 main.rs 挪进了 Gui
    for in_bed in [false, true] {
        for timer in [0, 40, 100, 105] {
            let s = Sleep { in_bed, timer, clock: 5 };
            let mut old = Canvas::new(SCALE, g.atlas.white);
            sleep_before(&mut g, &mut old, s);
            let mut new = Canvas::new(SCALE, g.atlas.white);
            g.sleep_overlay(&mut new, s);
            assert_eq!(old.verts.is_empty(), timer == 0, "遮罩只在躺过以后画");
            assert!(verts(&old) == verts(&new), "躺着 {in_bed}、{timer} 刻：睡觉遮罩和以前不一样");
        }
    }
}
