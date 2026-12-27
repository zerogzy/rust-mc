//! 场景测试：能力 `mod-screens`（openspec 变更 mod-client-events），除了「Mouse Tweaks 的设置界面」那一条需求。
//! 输入都走测试台 [`Stage`] 的真实流程。每个测试用自己的 `static` 记录，并行跑不互相影响。

use crate::gui::canvas::Canvas;
use crate::ui_stage::Stage;
use modapi::Prio;
use modapi::client::GuiGraphics;
use modapi::client::event::{ClientBus, ClientEvents, KeyPressedPre, ScreenKey};
use modapi::client::key::KeyInput;
use modapi::client::screen::{InventoryKey, Screen, ScreenCtx, Widget, WidgetKind};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use winit::keyboard::KeyCode;

// ---------------- 测试界面 `rmc_test_ui:panel` ----------------

const PANEL: &str = "rmc_test_ui:panel";
/// “颜色”的值，先后照规格。
const COLORS: [&str; 3] = ["红", "绿", "蓝"];
/// 自己画的色块：从 (200, 150) 到 (210, 160)，不碰三个控件。
const MARK: [i32; 4] = [200, 150, 210, 160];

/// 测试界面收到了什么。
struct Rec {
    /// 每次初始化拿到的宽高。
    init: Mutex<Vec<(i32, i32)>>,
    /// “按我”的动作做了几次。
    pressed: AtomicU32,
    /// “颜色”的回调收到的值。
    colors: Mutex<Vec<&'static str>>,
    keys: Mutex<Vec<KeyInput>>,
    /// 每次按键绑着的物品栏动作。
    acts: Mutex<Vec<Option<InventoryKey>>>,
    ticks: AtomicU32,
    removed: AtomicU32,
}

impl Rec {
    const fn new() -> Self {
        Self { init: Mutex::new(Vec::new()), pressed: AtomicU32::new(0), colors: Mutex::new(Vec::new()), keys: Mutex::new(Vec::new()), acts: Mutex::new(Vec::new()), ticks: AtomicU32::new(0), removed: AtomicU32::new(0) }
    }

    fn init(&self) -> Vec<(i32, i32)> {
        self.init.lock().unwrap().clone()
    }

    fn pressed(&self) -> u32 {
        self.pressed.load(Ordering::SeqCst)
    }

    fn colors(&self) -> Vec<&'static str> {
        self.colors.lock().unwrap().clone()
    }

    fn keys(&self) -> Vec<i32> {
        self.keys.lock().unwrap().iter().map(|k| k.key).collect()
    }

    fn ticks(&self) -> u32 {
        self.ticks.load(Ordering::SeqCst)
    }

    fn removed(&self) -> u32 {
        self.removed.load(Ordering::SeqCst)
    }
}

struct Panel {
    rec: &'static Rec,
    /// “按我”能不能用。
    active: bool,
    esc_closes: bool,
    pauses: bool,
    /// 自己画不画色块。
    mark: bool,
    /// 底纹自己画。
    bare: bool,
}

impl Panel {
    fn new(rec: &'static Rec) -> Self {
        Self { rec, active: true, esc_closes: true, pauses: true, mark: false, bare: false }
    }
}

impl Screen for Panel {
    fn id(&self) -> &str {
        PANEL
    }

    fn init(&mut self, cx: &mut ScreenCtx) {
        let rec = self.rec;
        rec.init.lock().unwrap().push((cx.width, cx.height));
        let b = Widget::button("按我", 10, 40, 100, 20, move || {
            rec.pressed.fetch_add(1, Ordering::SeqCst);
        });
        cx.add(if self.active { b } else { b.inactive() });
        cx.add(Widget::cycle("颜色", COLORS.iter().map(|c| (*c).into()).collect(), 0, 10, 64, 150, 20, move |i| rec.colors.lock().unwrap().push(COLORS[i])));
        cx.add(Widget::label("面板", 10, 10));
    }

    fn render(&mut self, g: &mut dyn GuiGraphics, _mouse_x: i32, _mouse_y: i32, _partial_tick: f32) {
        if self.mark {
            g.fill(MARK[0], MARK[1], MARK[2], MARK[3], 0xFF12_3456);
        }
    }

    fn tick(&mut self) {
        self.rec.ticks.fetch_add(1, Ordering::SeqCst);
    }

    fn key_pressed(&mut self, key: &KeyInput, cx: &mut ScreenCtx) -> bool {
        self.rec.acts.lock().unwrap().push(cx.inventory_key);
        self.rec.keys.lock().unwrap().push(*key);
        true
    }

    fn removed(&mut self) {
        self.rec.removed.fetch_add(1, Ordering::SeqCst);
    }

    fn is_pause_screen(&self) -> bool {
        self.pauses
    }

    fn draws_background(&self) -> bool {
        self.bare
    }

    fn should_close_on_esc(&self) -> bool {
        self.esc_closes
    }
}

// ---------------- 辅助 ----------------

fn hooks_of(mods: &[&modapi::ModDef]) -> Arc<modapi::Hooks> {
    Arc::new(modapi::build(mods, &modapi::Env::default()).expect("测试模组应通过启动检查"))
}

/// 只拿界面句柄：这样每份 `Hooks` 有自己的界面队列，不用共用的空总线。
fn init_ui(r: &mut modapi::Registrar) {
    let _ = r.screens();
}
static UI: modapi::ModDef = modapi::ModDef { id: "rmc_test_ui", deps: &[], init: init_ui };

/// 用 `Screens` 打开界面，确认它成了当前界面。
fn open(s: &mut Stage, p: Panel) {
    ClientBus::of(&s.hooks).screens().open(Box::new(p));
    s.sync();
    assert_eq!(s.current(), Some(PANEL), "测试界面应已打开");
}

/// 在世界里打开着测试界面，界面大小 427×240。
fn world_with(p: Panel) -> Stage {
    let mut s = Stage::world(hooks_of(&[&UI]));
    open(&mut s, p);
    s
}

/// “颜色”按钮上显示的字。
fn color_label(s: &Stage) -> String {
    let w = s.widgets().iter().find(|w| matches!(w.kind, WidgetKind::Cycle { .. })).expect("界面上有循环按钮");
    s.label(w)
}

// ---------------- 打开和关闭模组界面 ----------------

/// mod-screens / 打开和关闭模组界面 / 初始化拿到大小
#[test]
fn init_gets_size() {
    static REC: Rec = Rec::new();
    let s = world_with(Panel::new(&REC));
    assert_eq!(REC.init(), [(427, 240)], "初始化调一次，拿到 427、240");
    assert_eq!(s.widgets().len(), 3, "界面上有 3 个控件");
}

/// mod-screens / 打开和关闭模组界面 / Esc 回到上一个界面
#[test]
fn esc_returns_to_previous_screen() {
    static REC: Rec = Rec::new();
    let mut s = Stage::world(hooks_of(&[&UI]));
    s.pause();
    assert_eq!(s.current(), Some("minecraft:menu/pause"));
    open(&mut s, Panel::new(&REC));
    assert_eq!(REC.removed(), 0, "还开着，不该调移除方法");
    s.key(KeyCode::Escape, None);
    assert_eq!(s.current(), Some("minecraft:menu/pause"));
    assert_eq!(REC.removed(), 1, "移除方法调一次");
}

/// mod-screens / 打开和关闭模组界面 / Esc 回到游戏
#[test]
fn esc_returns_to_game() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.key(KeyCode::Escape, None);
    assert_eq!(s.current(), None, "没有界面开着");
}

/// mod-screens / 打开和关闭模组界面 / 不让 Esc 关
#[test]
fn esc_can_be_refused() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel { esc_closes: false, ..Panel::new(&REC) });
    s.key(KeyCode::Escape, None);
    assert_eq!(s.current(), Some(PANEL), "它还是当前界面");
    assert_eq!(REC.removed(), 0, "移除方法没有调");
}

/// mod-screens / 打开和关闭模组界面 / 大小变了
#[test]
fn resize_reinitializes() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.resize(320.0, 240.0);
    assert_eq!(REC.init(), [(427, 240), (320, 240)], "初始化又调了一次，拿到 320、240");
    assert_eq!(s.widgets().len(), 3, "旧控件清掉了，还是 3 个");
}

static HANDLER_REC: Rec = Rec::new();

fn init_open_in_handler(r: &mut modapi::Registrar) {
    let screens = r.screens();
    r.on_client::<KeyPressedPre>(Prio::Normal, move |ev: &mut ScreenKey| {
        if ev.key.key == 14 {
            screens.open(Box::new(Panel::new(&HANDLER_REC)));
        }
    });
}
static OPEN_IN_HANDLER: modapi::ModDef = modapi::ModDef { id: "rmc_test_ui", deps: &[], init: init_open_in_handler };

/// mod-screens / 打开和关闭模组界面 / 需求正文：在客户端事件的处理器里打开（没有单独的场景）
#[test]
fn opens_from_event_handler() {
    let mut s = Stage::world(hooks_of(&[&OPEN_IN_HANDLER]));
    s.pause();
    s.key(KeyCode::KeyK, Some("k"));
    assert_eq!(s.current(), Some(PANEL));
    assert_eq!(HANDLER_REC.init(), [(427, 240)]);
}

// ---------------- 模组界面暂停游戏 ----------------

/// mod-screens / 模组界面暂停游戏 / 默认暂停
///
/// 测试台没有整个 `App`，只查 `Ui::pauses()`：世界走不走刻由 `App::frozen` 用它决定（真的时候世界的 `dt` 是 0）。
#[test]
fn pauses_by_default() {
    static REC: Rec = Rec::new();
    let mut s = Stage::world(hooks_of(&[&UI]));
    assert!(!s.ui.pauses(), "没有界面时不暂停");
    open(&mut s, Panel::new(&REC));
    for i in 0..10 {
        assert!(s.ui.pauses(), "第 {i} 刻应暂停");
        s.ui.tick();
    }
}

/// mod-screens / 模组界面暂停游戏 / 不暂停
///
/// 和上一个一样只查 `Ui::pauses()`，由 `App::frozen` 用它决定世界走不走刻。
#[test]
fn can_leave_world_running() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel { pauses: false, ..Panel::new(&REC) });
    for i in 0..10 {
        assert!(!s.ui.pauses(), "第 {i} 刻不该暂停");
        s.ui.tick();
    }
    assert_eq!(s.current(), Some(PANEL), "界面一直开着");
}

// ---------------- 按钮、循环按钮和文字 ----------------

/// mod-screens / 按钮、循环按钮和文字 / 点按钮
#[test]
fn left_click_presses_button() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.move_to(20.0, 50.0);
    s.down(0);
    assert_eq!(REC.pressed(), 1, "按下时动作做一次");
    assert_eq!(s.clicks, 1, "放一次点击声");
    s.up(0);
    assert_eq!(REC.pressed(), 1, "松开不再做");
}

/// mod-screens / 按钮、循环按钮和文字 / 右键不算
#[test]
fn right_click_does_nothing() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.click(20.0, 50.0, 1);
    assert_eq!(REC.pressed(), 0);
    assert_eq!(s.clicks, 0, "没有点击声");
}

/// mod-screens / 按钮、循环按钮和文字 / 不可用的按钮
#[test]
fn inactive_button_does_nothing() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel { active: false, ..Panel::new(&REC) });
    s.click(20.0, 50.0, 0);
    assert_eq!(REC.pressed(), 0);
    assert_eq!(s.clicks, 0, "没有点击声");
}

/// mod-screens / 按钮、循环按钮和文字 / 循环按钮往后
#[test]
fn cycle_forward() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    assert_eq!(color_label(&s), "颜色: 红", "开始是红");
    s.click(20.0, 74.0, 0);
    assert_eq!(color_label(&s), "颜色: 绿");
    s.click(20.0, 74.0, 0);
    s.click(20.0, 74.0, 0);
    assert_eq!(REC.colors(), ["绿", "蓝", "红"]);
    assert_eq!(color_label(&s), "颜色: 红");
}

/// mod-screens / 按钮、循环按钮和文字 / 循环按钮往前
#[test]
fn cycle_backward_with_shift() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.mods.shift = true;
    s.click(20.0, 74.0, 0);
    assert_eq!(REC.colors(), ["蓝"]);
}

/// mod-screens / 按钮、循环按钮和文字 / 滚轮换值
#[test]
fn cycle_by_wheel() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.move_to(20.0, 74.0);
    s.wheel(-1.0);
    s.wheel(1.0);
    assert_eq!(REC.colors(), ["绿", "红"]);
}

/// mod-screens / 按钮、循环按钮和文字 / 键盘操作
#[test]
fn tab_then_enter() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.key(KeyCode::Tab, None);
    s.key(KeyCode::Enter, None);
    assert_eq!(REC.pressed(), 1);
}

/// mod-screens / 按钮、循环按钮和文字 / 键盘操作：再按一次 Tab 到第二个控件，空格也算点（需求正文）
#[test]
fn tab_twice_then_space() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.key(KeyCode::Tab, None);
    s.key(KeyCode::Tab, None);
    s.key(KeyCode::Space, Some(" "));
    assert_eq!(REC.colors(), ["绿"]);
    assert_eq!(REC.pressed(), 0, "选中的已经不是“按我”");
}

// ---------------- 界面自己画和处理输入 ----------------

/// 画布里各四边形（6 个顶点一组）的 [左, 上, 右, 下]。测试台的缩放是 1，屏幕像素就是界面像素。
fn quads(cv: &Canvas) -> Vec<[f32; 4]> {
    assert_eq!(cv.verts.len() % 6, 0, "画布的顶点数应是 6 的倍数");
    let bounds = |q: &[gfx::GuiVertex]| q.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, v| [r[0].min(v.pos[0]), r[1].min(v.pos[1]), r[2].max(v.pos[0]), r[3].max(v.pos[1])]);
    cv.verts.chunks(6).map(bounds).collect()
}

/// mod-screens / 界面自己画和处理输入 / 自己画的在控件上面
///
/// 没有原版贴图时按钮的底图画不出来，但字（缺字框）照画，所以按“落在控件范围里的四边形”认控件。
#[test]
fn own_drawing_is_above_widgets() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel { mark: true, ..Panel::new(&REC) });
    let q = quads(&s.draw());
    let marks: Vec<usize> = (0..q.len()).filter(|&i| q[i] == MARK.map(|v| v as f32)).collect();
    assert_eq!(marks.len(), 1, "色块应有且只有 1 个");
    // 文字“面板”的范围四周放宽，容下阴影和字形的上下沿
    for (name, r) in [("按我", [10.0, 40.0, 110.0, 60.0]), ("颜色", [10.0, 64.0, 160.0, 84.0]), ("面板", [8.0, 6.0, 60.0, 24.0])] {
        let inside: Vec<usize> = (0..q.len()).filter(|&i| q[i][0] >= r[0] && q[i][1] >= r[1] && q[i][2] <= r[2] && q[i][3] <= r[3]).collect();
        let last = *inside.last().unwrap_or_else(|| panic!("“{name}”应画出来"));
        assert!(marks[0] > last, "色块（第 {} 个四边形）应排在“{name}”（最后是第 {last} 个）之后", marks[0]);
    }
}

/// mod-screens / 自己画格子的界面 / 自己画底纹
#[test]
fn screen_draws_its_own_background() {
    static REC: Rec = Rec::new();
    let drawn = |bare| {
        let mut s = world_with(Panel { mark: true, bare, ..Panel::new(&REC) });
        s.g.stub_tex("gui/inworld_menu_background", 16, 16);
        quads(&s.draw())
    };
    // 底纹是一块块平铺的：看四个角上盖没盖着
    let corners = |q: &[[f32; 4]]| [(1.0, 1.0), (426.0, 1.0), (1.0, 239.0), (426.0, 239.0)].map(|(x, y)| q.iter().any(|r| r[0] <= x && r[1] <= y && r[2] >= x && r[3] >= y));
    assert_eq!(corners(&drawn(false)), [true; 4], "前提：平常先铺一层盖住整个画面的底纹");
    assert_eq!(corners(&drawn(true)), [false; 4], "说了自己画就不铺");
}

/// mod-screens / 自己画格子的界面 / 改过的键也认得
#[test]
fn inventory_keys_follow_the_bindings() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.o.set_bind(crate::options::Act::Hotbar3, crate::options::Bind::Key(KeyCode::KeyR));
    for c in [KeyCode::KeyR, KeyCode::Digit3, KeyCode::KeyE, KeyCode::KeyQ, KeyCode::KeyF, KeyCode::Digit1] {
        s.key(c, None);
    }
    use InventoryKey::{Drop, Hotbar, Inventory, SwapOffhand};
    assert_eq!(*REC.acts.lock().unwrap(), [Some(Hotbar(2)), None, Some(Inventory), Some(Drop), Some(SwapOffhand), Some(Hotbar(0))]);
}

/// mod-screens / 界面自己画和处理输入 / 收到按键
#[test]
fn key_reaches_screen() {
    static REC: Rec = Rec::new();
    let mut s = world_with(Panel::new(&REC));
    s.key(KeyCode::KeyK, Some("k"));
    assert_eq!(REC.keys(), [14], "收到键码 14，一次");
}

/// mod-screens / 界面自己画和处理输入 / 每刻
#[test]
fn ticks_every_client_tick() {
    static REC: Rec = Rec::new();
    let mut s = Stage::title(hooks_of(&[&UI]));
    open(&mut s, Panel::new(&REC));
    assert_eq!(REC.ticks(), 0, "还没过刻");
    let hooks = s.hooks.clone();
    for _ in 0..5 {
        crate::uiwire::idle_tick(ClientBus::of(&hooks), None, &mut s.ui);
    }
    assert_eq!(REC.ticks(), 5);
}

// ---------------- 设置界面的登记和模组页 ----------------

fn init_plain(_r: &mut modapi::Registrar) {}
/// 没登记设置界面的模组。
static PLAIN: modapi::ModDef = modapi::ModDef { id: "rmc_test_plain", deps: &[], init: init_plain };

static LIST_REC: Rec = Rec::new();
fn init_list(r: &mut modapi::Registrar) {
    r.register_config_screen(|| Box::new(Panel::new(&LIST_REC)));
}
static LIST: modapi::ModDef = modapi::ModDef { id: "rmc_test_ui", deps: &[], init: init_list };

/// mod-screens / 设置界面的登记和模组页 / 列出模组
#[test]
fn mods_page_lists_mods() {
    let mut s = Stage::title(hooks_of(&[&PLAIN, &LIST]));
    s.click_menu("Open(Mods)");
    assert_eq!(s.current(), Some("minecraft:menu/mods"));
    // 去掉标题和“完成”按钮，剩下的都是模组的行
    let rows: Vec<(String, bool)> = s.menu_widgets().into_iter().filter(|(id, _, label)| id != "Back" && label != "模组").map(|(_, active, label)| (label, active)).collect();
    assert_eq!(rows, [("rmc_test_plain".to_owned(), false), ("rmc_test_ui".to_owned(), true)], "两行，先后和模组列表一样，第一行不可用，第二行可用");
}

/// mod-screens / 设置界面的登记和模组页 / 列出模组：暂停菜单也有“模组”按钮（需求正文）
#[test]
fn pause_menu_opens_mods_page() {
    let mut s = Stage::world(hooks_of(&[&UI]));
    s.pause();
    s.click_menu("Open(Mods)");
    assert_eq!(s.current(), Some("minecraft:menu/mods"));
}

static CONFIG_REC: Rec = Rec::new();
fn init_config(r: &mut modapi::Registrar) {
    r.register_config_screen(|| Box::new(Panel::new(&CONFIG_REC)));
}
static CONFIG: modapi::ModDef = modapi::ModDef { id: "rmc_test_ui", deps: &[], init: init_config };

/// mod-screens / 设置界面的登记和模组页 / 打开再关掉
#[test]
fn config_screen_opens_and_returns() {
    let mut s = Stage::title(hooks_of(&[&PLAIN, &CONFIG]));
    s.click_menu("Open(Mods)");
    // 第二行是唯一登记了设置界面的，所以是第 0 个设置界面
    s.click_menu("ModConfig(0)");
    assert_eq!(s.current(), Some(PANEL), "点了以后是它的设置界面");
    s.key(KeyCode::Escape, None);
    assert_eq!(s.current(), Some("minecraft:menu/mods"), "关掉回到“模组”页");
    assert_eq!(CONFIG_REC.removed(), 1);
}

static TWICE_REC: Rec = Rec::new();
fn init_twice(r: &mut modapi::Registrar) {
    r.register_config_screen(|| Box::new(Panel::new(&TWICE_REC)));
    r.register_config_screen(|| Box::new(Panel::new(&TWICE_REC)));
}
static TWICE: modapi::ModDef = modapi::ModDef { id: "rmc_test_ui", deps: &[], init: init_twice };

/// mod-screens / 设置界面的登记和模组页 / 登记两次
#[test]
fn registering_config_twice_fails() {
    let err = modapi::build(&[&TWICE], &modapi::Env::default()).err().expect("登记两次应启动失败");
    assert!(err.contains("rmc_test_ui"), "报错里应含有模组 id：{err}");
}
