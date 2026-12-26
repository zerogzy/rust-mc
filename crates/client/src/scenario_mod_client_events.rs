//! 场景测试：能力 `mod-client-events` 里界面的打开关闭、初始化、画图、按键、鼠标事件（openspec 变更 mod-client-events，design.md D3～D5）。
//! 处理器先后和取消的场景在 `crates/modapi/tests/scenario/mod_client_events.rs`；测试台是 `ui_stage.rs`，每个输入走真实流程。
//! 每个测试用自己的模组和自己的 static 记录（测试并行跑）。

use crate::gui::screen::{Screen as Container, SlotRef};
use crate::ui_stage::Stage;
use modapi::client::event::*;
use modapi::client::key::KeyInput;
use modapi::client::screen::{Screen, ScreenCtx, Widget};
use modapi::client::{ClientRegistrar, GuiGraphics};
use modapi::{Env, Hooks, ModDef, Prio, Registrar};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use winit::keyboard::KeyCode;

const PAUSE: &str = "minecraft:menu/pause";
const OPTIONS: &str = "minecraft:menu/options";
const PANEL: &str = "rmc_test_ui:panel";
/// 暂停菜单的“选项”按钮。
const OPTIONS_BUTTON: &str = "Open(Options)";

/// 26.3 键码。
const KEY_J: i32 = 13;
const KEY_K: i32 = 14;
const KEY_R: i32 = 21;
const KEY_ESC: i32 = 41;

const RED: u32 = 0xFFFF_0000;
const GREEN: u32 = 0xFF00_FF00;
const BLUE: u32 = 0xFF00_00FF;

fn hooks_of(m: &'static ModDef) -> Arc<Hooks> {
    Arc::new(modapi::build(&[m], &Env::default()).expect("测试模组应通过启动检查"))
}

const fn test_mod(init: fn(&mut Registrar)) -> ModDef {
    ModDef { id: "rmc_test_ui", deps: &[], init }
}

/// 取走记录。
fn take<T>(log: &Mutex<Vec<T>>) -> Vec<T> {
    std::mem::take(&mut *log.lock().unwrap())
}

/// 测试用的模组界面：(20, 20) 有一个 60×20 的按钮，自己画一个蓝色块；对 K 返回“用掉了”，别的键没用掉。
#[derive(Default)]
struct Panel {
    /// 初始化调了几次。
    inits: Arc<AtomicU32>,
}

impl Screen for Panel {
    fn id(&self) -> &str {
        PANEL
    }
    fn init(&mut self, cx: &mut ScreenCtx) {
        self.inits.fetch_add(1, Ordering::SeqCst);
        cx.add(Widget::button("B", 20, 20, 60, 20, || {}));
    }
    fn render(&mut self, g: &mut dyn GuiGraphics, _mouse_x: i32, _mouse_y: i32, _partial_tick: f32) {
        g.fill(100, 100, 110, 110, BLUE);
    }
    fn key_pressed(&mut self, key: &KeyInput, _cx: &mut ScreenCtx) -> bool {
        key.key == KEY_K
    }
}

/// 在世界里打开测试界面。
fn open_panel(s: &mut Stage, p: Panel) {
    ClientBus::of(&s.hooks).screens().open(Box::new(p));
    s.sync();
}

/// 世界里开着测试界面的测试台。
fn panel_stage(m: &'static ModDef) -> Stage {
    let mut s = Stage::world(hooks_of(m));
    open_panel(&mut s, Panel::default());
    assert_eq!(s.current(), Some(PANEL), "前提：测试界面开着");
    s
}

/// 世界里开着暂停菜单的测试台。
fn pause_stage(m: &'static ModDef) -> Stage {
    let mut s = Stage::world(hooks_of(m));
    s.pause();
    assert_eq!(s.current(), Some(PAUSE), "前提：暂停菜单开着");
    s
}

// ---------------- 打开和关闭界面的事件 ----------------

/// 打开、关闭事件的记录。
#[derive(Debug, PartialEq)]
enum Turn {
    /// 旧界面、新界面。
    Open(Option<String>, String),
    Close(String),
}

fn opened(old: Option<&str>, new: &str) -> Turn {
    Turn::Open(old.map(str::to_owned), new.to_owned())
}

fn closed(id: &str) -> Turn {
    Turn::Close(id.to_owned())
}

/// 把打开、关闭都记进 `log`。
fn log_turns(r: &mut Registrar, log: &'static Mutex<Vec<Turn>>) {
    r.on_client::<ScreenOpening>(Prio::First, move |ev| log.lock().unwrap().push(opened(ev.current, ev.new)));
    r.on_client::<ScreenClosing>(Prio::First, move |ev| log.lock().unwrap().push(closed(ev.screen)));
}

static OPEN_LOG: Mutex<Vec<Turn>> = Mutex::new(Vec::new());
static OPEN_MOD: ModDef = test_mod(|r| log_turns(r, &OPEN_LOG));

/// mod-client-events / 打开和关闭界面的事件 / 打开暂停菜单
#[test]
fn opening_pause_menu() {
    let mut s = Stage::world(hooks_of(&OPEN_MOD));
    assert_eq!(s.current(), None, "前提：没有界面");
    s.pause();
    assert_eq!(take(&OPEN_LOG), [opened(None, PAUSE)]);
    assert_eq!(s.current(), Some(PAUSE));
}

static PAGE_LOG: Mutex<Vec<Turn>> = Mutex::new(Vec::new());
static PAGE_MOD: ModDef = test_mod(|r| log_turns(r, &PAGE_LOG));

/// mod-client-events / 打开和关闭界面的事件 / 换一页
#[test]
fn switching_menu_page() {
    let mut s = pause_stage(&PAGE_MOD);
    take(&PAGE_LOG);
    s.click_menu(OPTIONS_BUTTON);
    assert_eq!(take(&PAGE_LOG), [opened(Some(PAUSE), OPTIONS), closed(PAUSE)]);
    assert_eq!(s.current(), Some(OPTIONS));
}

static CLOSE_LOG: Mutex<Vec<Turn>> = Mutex::new(Vec::new());
static CLOSE_MOD: ModDef = test_mod(|r| log_turns(r, &CLOSE_LOG));

/// mod-client-events / 打开和关闭界面的事件 / 关掉
#[test]
fn closing_pause_menu_with_esc() {
    let mut s = pause_stage(&CLOSE_MOD);
    take(&CLOSE_LOG);
    s.key(KeyCode::Escape, None);
    assert_eq!(take(&CLOSE_LOG), [closed(PAUSE)]);
    assert_eq!(s.current(), None, "回到游戏");
}

static REFUSE_LOG: Mutex<Vec<Turn>> = Mutex::new(Vec::new());

fn init_refuse(r: &mut Registrar) {
    log_turns(r, &REFUSE_LOG);
    r.on_client::<ScreenOpening>(Prio::Normal, |ev| {
        if ev.new == OPTIONS {
            ev.cancel();
        }
    });
}
static REFUSE_MOD: ModDef = test_mod(init_refuse);

/// mod-client-events / 打开和关闭界面的事件 / 取消打开
#[test]
fn cancelled_opening_keeps_old_screen() {
    let mut s = pause_stage(&REFUSE_MOD);
    take(&REFUSE_LOG);
    s.click_menu(OPTIONS_BUTTON);
    assert_eq!(s.current(), Some(PAUSE), "当前界面还是暂停菜单");
    assert_eq!(take(&REFUSE_LOG), [opened(Some(PAUSE), OPTIONS)], "只有被取消的那次打开，没有关闭");
}

fn init_replace(r: &mut Registrar) {
    r.on_client::<ScreenOpening>(Prio::Normal, |ev| {
        if ev.new == OPTIONS {
            ev.set_new_screen(Box::new(Panel::default()));
        }
    });
}
static REPLACE_MOD: ModDef = test_mod(init_replace);

/// mod-client-events / 打开和关闭界面的事件 / 换成模组界面
#[test]
fn opening_replaced_by_mod_screen() {
    let mut s = pause_stage(&REPLACE_MOD);
    s.click_menu(OPTIONS_BUTTON);
    assert_eq!(s.current(), Some(PANEL));
}

// ---------------- 界面初始化的事件 ----------------

static ADDED_PRESSES: AtomicU32 = AtomicU32::new(0);

fn init_added(r: &mut Registrar) {
    r.on_client::<ScreenInitPost>(Prio::Normal, |ev| {
        if ev.screen.id == PAUSE {
            ev.add(Widget::button("A", 4, 4, 60, 20, || {
                ADDED_PRESSES.fetch_add(1, Ordering::SeqCst);
            }));
        }
    });
}
static ADDED_MOD: ModDef = test_mod(init_added);

/// mod-client-events / 界面初始化的事件 / 往暂停菜单上加按钮
#[test]
fn button_added_to_pause_menu() {
    let mut s = pause_stage(&ADDED_MOD);
    s.move_to(10.0, 10.0);
    s.down(0);
    assert_eq!(ADDED_PRESSES.load(Ordering::SeqCst), 1, "按钮的动作做了一次");
    assert_eq!(s.current(), Some(PAUSE), "暂停菜单还开着");
}

static COVER_PRESSES: AtomicU32 = AtomicU32::new(0);

fn init_cover(r: &mut Registrar) {
    r.on_client::<ScreenInitPost>(Prio::Normal, |ev| {
        if ev.screen.id == PAUSE {
            ev.add(Widget::button("A", 0, 0, 427, 240, || {
                COVER_PRESSES.fetch_add(1, Ordering::SeqCst);
            }));
        }
    });
}
static COVER_MOD: ModDef = test_mod(init_cover);

/// mod-client-events / 界面初始化的事件 / 往暂停菜单上加按钮（盖住菜单自己的按钮时，点击先给加上去的）
#[test]
fn added_button_gets_click_before_menu() {
    let mut s = pause_stage(&COVER_MOD);
    s.click_menu(OPTIONS_BUTTON);
    assert_eq!(COVER_PRESSES.load(Ordering::SeqCst), 1, "加上去的按钮做了一次");
    assert_eq!(s.current(), Some(PAUSE), "菜单自己的按钮没有点到");
}

/// (之前还是之后, 界面, 宽, 高)。
static RESIZE_LOG: Mutex<Vec<(&str, String, i32, i32)>> = Mutex::new(Vec::new());

fn init_resize(r: &mut Registrar) {
    r.on_client::<ScreenInitPre>(Prio::Normal, |ev| RESIZE_LOG.lock().unwrap().push(("pre", ev.screen.id.to_owned(), ev.screen.width, ev.screen.height)));
    r.on_client::<ScreenInitPost>(Prio::Normal, |ev| {
        RESIZE_LOG.lock().unwrap().push(("post", ev.screen.id.to_owned(), ev.screen.width, ev.screen.height));
        ev.add(Widget::button("A", 4, 4, 60, 20, || {}));
    });
}
static RESIZE_MOD: ModDef = test_mod(init_resize);

/// mod-client-events / 界面初始化的事件 / 大小变了重来
#[test]
fn resize_reinitializes_screen() {
    let mut s = pause_stage(&RESIZE_MOD);
    assert_eq!(take(&RESIZE_LOG), [("pre", PAUSE.to_owned(), 427, 240), ("post", PAUSE.to_owned(), 427, 240)], "前提：打开时初始化了一次");
    s.resize(320.0, 240.0);
    assert_eq!(take(&RESIZE_LOG), [("pre", PAUSE.to_owned(), 320, 240), ("post", PAUSE.to_owned(), 320, 240)]);
    assert_eq!(s.widgets().len(), 1, "加上去的按钮只有一个");
}

static NO_INIT_POSTS: AtomicU32 = AtomicU32::new(0);

fn init_no_init(r: &mut Registrar) {
    r.on_client::<ScreenInitPre>(Prio::Normal, |ev| {
        if ev.screen.id == PANEL {
            ev.cancel();
        }
    });
    r.on_client::<ScreenInitPost>(Prio::Normal, |ev| {
        if ev.screen.id == PANEL {
            NO_INIT_POSTS.fetch_add(1, Ordering::SeqCst);
        }
    });
}
static NO_INIT_MOD: ModDef = test_mod(init_no_init);

/// mod-client-events / 界面初始化的事件 / 取消初始化
#[test]
fn cancelled_init_skips_mod_screen_init() {
    let mut s = Stage::world(hooks_of(&NO_INIT_MOD));
    let inits = Arc::new(AtomicU32::new(0));
    open_panel(&mut s, Panel { inits: inits.clone() });
    assert_eq!(s.current(), Some(PANEL), "界面照样打开");
    assert_eq!(inits.load(Ordering::SeqCst), 0, "界面的初始化没有调");
    assert!(s.widgets().is_empty(), "界面上没有控件");
    assert_eq!(NO_INIT_POSTS.load(Ordering::SeqCst), 1, "之后的事件收到一次");
}

// ---------------- 画界面的事件 ----------------

/// (之前还是之后, 界面, 鼠标 x, 鼠标 y, 一刻里的进度)。
static DRAW_LOG: Mutex<Vec<(&str, String, i32, i32, f32)>> = Mutex::new(Vec::new());

fn init_draw(r: &mut Registrar) {
    r.on_client::<ScreenRenderPre>(Prio::Normal, |ev| {
        DRAW_LOG.lock().unwrap().push(("pre", ev.screen.id.to_owned(), ev.mouse_x, ev.mouse_y, ev.partial_tick));
        ev.g.fill(0, 0, 10, 10, RED);
    });
    r.on_client::<ScreenRenderPost>(Prio::Normal, |ev| {
        DRAW_LOG.lock().unwrap().push(("post", ev.screen.id.to_owned(), ev.mouse_x, ev.mouse_y, ev.partial_tick));
        ev.g.fill(0, 0, 10, 10, GREEN);
    });
}
static DRAW_MOD: ModDef = test_mod(init_draw);

/// mod-client-events / 画界面的事件 / 先后
#[test]
fn render_events_wrap_screen_content() {
    let mut s = panel_stage(&DRAW_MOD);
    s.move_to(200.0, 150.0);
    take(&DRAW_LOG);
    let cv = s.draw();
    // 测试台画一帧的进度是 0.5
    assert_eq!(take(&DRAW_LOG), [("pre", PANEL.to_owned(), 200, 150, 0.5), ("post", PANEL.to_owned(), 200, 150, 0.5)]);
    // 一个色块是 6 个顶点
    let at = |c: [f32; 4]| cv.verts.iter().enumerate().filter(|(_, v)| v.color == c).map(|(i, _)| i).collect::<Vec<_>>();
    let (red, green, blue) = (at([1.0, 0.0, 0.0, 1.0]), at([0.0, 1.0, 0.0, 1.0]), at([0.0, 0.0, 1.0, 1.0]));
    let n = cv.verts.len();
    assert_eq!(red, (0..6).collect::<Vec<_>>(), "红色块最先画");
    assert_eq!(green, (n - 6..n).collect::<Vec<_>>(), "绿色块最后画");
    assert_eq!(blue.len(), 6, "界面自己的蓝色块画了，在红色和绿色中间");
}

static HIDE_POSTS: AtomicU32 = AtomicU32::new(0);

fn init_hide(r: &mut Registrar) {
    r.on_client::<ScreenRenderPre>(Prio::Normal, |ev| {
        if ev.screen.id == PAUSE {
            ev.cancel();
        }
    });
    r.on_client::<ScreenRenderPost>(Prio::Normal, |ev| {
        if ev.screen.id == PAUSE {
            HIDE_POSTS.fetch_add(1, Ordering::SeqCst);
        }
    });
}
static HIDE_MOD: ModDef = test_mod(init_hide);
static PLAIN_MOD: ModDef = test_mod(|_| {});

/// mod-client-events / 画界面的事件 / 取消以后不画
#[test]
fn cancelled_render_draws_nothing() {
    assert!(!pause_stage(&PLAIN_MOD).draw().verts.is_empty(), "前提：不取消时菜单有东西画出来");
    let mut s = pause_stage(&HIDE_MOD);
    let cv = s.draw();
    assert_eq!(cv.verts.len(), 0, "菜单的控件一个都没画");
    assert_eq!(HIDE_POSTS.load(Ordering::SeqCst), 1, "画之后的事件收到一次");
}

// ---------------- 界面里的按键和打字事件 ----------------

static ESC_CANCELS: AtomicU32 = AtomicU32::new(0);

fn init_esc(r: &mut Registrar) {
    r.on_client::<KeyPressedPre>(Prio::Normal, |ev| {
        if ev.key.key == KEY_ESC {
            ESC_CANCELS.fetch_add(1, Ordering::SeqCst);
            ev.cancel();
        }
    });
}
static ESC_MOD: ModDef = test_mod(init_esc);

/// mod-client-events / 界面里的按键和打字事件 / 取消按键
#[test]
fn cancelled_esc_keeps_pause_menu() {
    let mut s = pause_stage(&ESC_MOD);
    s.key(KeyCode::Escape, None);
    assert_eq!(ESC_CANCELS.load(Ordering::SeqCst), 1, "前提：收到了键码 41 的按下");
    assert_eq!(s.current(), Some(PAUSE), "暂停菜单还开着");
}

static USED_PRE: Mutex<Vec<i32>> = Mutex::new(Vec::new());
static USED_POST: Mutex<Vec<i32>> = Mutex::new(Vec::new());

fn init_used(r: &mut Registrar) {
    r.on_client::<KeyPressedPre>(Prio::Normal, |ev| USED_PRE.lock().unwrap().push(ev.key.key));
    r.on_client::<KeyPressedPost>(Prio::Normal, |ev| USED_POST.lock().unwrap().push(ev.key.key));
}
static USED_MOD: ModDef = test_mod(init_used);

/// mod-client-events / 界面里的按键和打字事件 / 模组界面用掉的键
#[test]
fn key_used_by_mod_screen_has_no_post() {
    let mut s = panel_stage(&USED_MOD);
    s.key(KeyCode::KeyK, Some("k"));
    s.key(KeyCode::KeyJ, Some("j"));
    assert_eq!(take(&USED_PRE), [KEY_K, KEY_J], "之前的事件收到 K 和 J");
    assert_eq!(take(&USED_POST), [KEY_J], "之后的事件只收到 J");
}

static TYPING_KEYS: Mutex<Vec<i32>> = Mutex::new(Vec::new());
static TYPING_CHARS: Mutex<Vec<char>> = Mutex::new(Vec::new());
static TYPING_POSTS: AtomicU32 = AtomicU32::new(0);

fn init_typing(r: &mut Registrar) {
    r.on_client::<KeyPressedPre>(Prio::Normal, |ev| TYPING_KEYS.lock().unwrap().push(ev.key.key));
    r.on_client::<CharTypedPre>(Prio::Normal, |ev| TYPING_CHARS.lock().unwrap().push(ev.ch));
    r.on_client::<KeyPressedPost>(Prio::Normal, |_| {
        TYPING_POSTS.fetch_add(1, Ordering::SeqCst);
    });
    r.on_client::<CharTypedPost>(Prio::Normal, |_| {
        TYPING_POSTS.fetch_add(1, Ordering::SeqCst);
    });
}
static TYPING_MOD: ModDef = test_mod(init_typing);

/// mod-client-events / 界面里的按键和打字事件 / 正在打字
#[test]
fn typing_in_name_field_has_no_post() {
    let mut s = Stage::title(hooks_of(&TYPING_MOD));
    // 直接打开新建世界页：从世界列表点过去要读存档目录
    s.menu.as_mut().expect("标题画面开着").test_open(&mut s.g, &s.o, "create");
    s.sync();
    assert_eq!(s.current(), Some("minecraft:menu/create"), "前提：新建世界页开着");
    assert!(s.menu.as_ref().is_some_and(|m| m.typing()), "前提：名字框正在打字");
    s.key(KeyCode::KeyR, Some("r"));
    assert_eq!(take(&TYPING_KEYS), [KEY_R], "之前的事件收到一次按键");
    assert_eq!(take(&TYPING_CHARS), ['r'], "之前的事件收到一次字符");
    assert_eq!(TYPING_POSTS.load(Ordering::SeqCst), 0, "之后的事件都没有收到");
}

static RELEASE_LOG: Mutex<Vec<(&str, i32)>> = Mutex::new(Vec::new());

fn init_release(r: &mut Registrar) {
    r.on_client::<KeyReleasedPre>(Prio::Normal, |ev| RELEASE_LOG.lock().unwrap().push(("pre", ev.key.key)));
    r.on_client::<KeyReleasedPost>(Prio::Normal, |ev| RELEASE_LOG.lock().unwrap().push(("post", ev.key.key)));
}
static RELEASE_MOD: ModDef = test_mod(init_release);

/// mod-client-events / 界面里的按键和打字事件 / 松开
#[test]
fn key_release_events() {
    let mut s = pause_stage(&RELEASE_MOD);
    s.key(KeyCode::KeyK, Some("k"));
    assert_eq!(s.current(), Some(PAUSE), "前提：K 没有让界面换");
    assert!(take(&RELEASE_LOG).is_empty(), "还没松开");
    s.key_up(KeyCode::KeyK);
    assert_eq!(take(&RELEASE_LOG), [("pre", KEY_K), ("post", KEY_K)]);
}

// ---------------- 所有界面的鼠标事件 ----------------

/// (之前还是之后, 界面, 键, x, y)。
type Press = (&'static str, String, i32, f64, f64);

/// 把按下之前、之后都记进 `log`。
fn log_presses(r: &mut Registrar, log: &'static Mutex<Vec<Press>>) {
    r.on_client::<MousePressedPre>(Prio::Normal, move |ev| log.lock().unwrap().push(("pre", ev.screen.id.to_owned(), ev.button, ev.x, ev.y)));
    r.on_client::<MousePressedPost>(Prio::Normal, move |ev| log.lock().unwrap().push(("post", ev.screen.id.to_owned(), ev.button, ev.x, ev.y)));
}

static PRESS_LOG: Mutex<Vec<Press>> = Mutex::new(Vec::new());
static PRESS_MOD: ModDef = test_mod(|r| log_presses(r, &PRESS_LOG));

/// mod-client-events / 所有界面的鼠标事件 / 暂停菜单也收到
#[test]
fn pause_menu_mouse_press_events() {
    let mut s = pause_stage(&PRESS_MOD);
    s.move_to(5.0, 6.0);
    s.down(0);
    assert_eq!(take(&PRESS_LOG), [("pre", PAUSE.to_owned(), 1, 5.0, 6.0), ("post", PAUSE.to_owned(), 1, 5.0, 6.0)]);
}

static BUTTON_LOG: Mutex<Vec<Press>> = Mutex::new(Vec::new());
static BUTTON_MOD: ModDef = test_mod(|r| log_presses(r, &BUTTON_LOG));

/// mod-client-events / 所有界面的鼠标事件 / 暂停菜单也收到（按键编号：2 中、3 右）
#[test]
fn mouse_button_numbers() {
    let mut s = pause_stage(&BUTTON_MOD);
    s.move_to(5.0, 6.0);
    // 测试台的编号：2 中、1 右
    for b in [2, 1] {
        s.down(b);
        s.up(b);
    }
    let got: Vec<_> = take(&BUTTON_LOG).into_iter().map(|p| (p.0, p.2)).collect();
    assert_eq!(got, [("pre", 2), ("post", 2), ("pre", 3), ("post", 3)]);
}

static BLOCK_PRES: AtomicU32 = AtomicU32::new(0);
static BLOCK_POSTS: AtomicU32 = AtomicU32::new(0);

fn init_block(r: &mut Registrar) {
    r.on_client::<MousePressedPre>(Prio::Normal, |ev| {
        BLOCK_PRES.fetch_add(1, Ordering::SeqCst);
        ev.cancel();
    });
    r.on_client::<MousePressedPost>(Prio::Normal, |_| {
        BLOCK_POSTS.fetch_add(1, Ordering::SeqCst);
    });
}
static BLOCK_MOD: ModDef = test_mod(init_block);

/// mod-client-events / 所有界面的鼠标事件 / 取消按下
#[test]
fn cancelled_press_does_not_click_menu() {
    let mut s = pause_stage(&BLOCK_MOD);
    s.click_menu(OPTIONS_BUTTON);
    assert_eq!(BLOCK_PRES.load(Ordering::SeqCst), 1, "前提：收到了按下");
    assert_eq!(s.current(), Some(PAUSE), "当前界面还是暂停菜单");
    assert_eq!(BLOCK_POSTS.load(Ordering::SeqCst), 0, "之后的事件没有收到");
}

static HANDLED_LOG: Mutex<Vec<bool>> = Mutex::new(Vec::new());

fn init_handled(r: &mut Registrar) {
    r.on_client::<MousePressedPost>(Prio::Normal, |ev| HANDLED_LOG.lock().unwrap().push(ev.handled));
}
static HANDLED_MOD: ModDef = test_mod(init_handled);

/// mod-client-events / 所有界面的鼠标事件 / 用掉没有
#[test]
fn press_post_tells_handled() {
    let mut s = panel_stage(&HANDLED_MOD);
    s.click(30.0, 30.0, 0);
    s.click(200.0, 200.0, 0);
    assert_eq!(take(&HANDLED_LOG), [true, false], "点按钮是真，点空白处是假");
}

/// (键, dx, dy)。
static DRAG_PRE: Mutex<Vec<(i32, f64, f64)>> = Mutex::new(Vec::new());
static DRAG_POST: Mutex<Vec<(i32, f64, f64)>> = Mutex::new(Vec::new());

fn init_drag(r: &mut Registrar) {
    r.on_client::<MouseDraggedPre>(Prio::Normal, |ev| DRAG_PRE.lock().unwrap().push((ev.button, ev.dx, ev.dy)));
    r.on_client::<MouseDraggedPost>(Prio::Normal, |ev| DRAG_POST.lock().unwrap().push((ev.button, ev.dx, ev.dy)));
}
static DRAG_MOD: ModDef = test_mod(init_drag);

/// mod-client-events / 所有界面的鼠标事件 / 拖动的位移
#[test]
fn drag_carries_delta() {
    let mut s = panel_stage(&DRAG_MOD);
    s.move_to(10.0, 10.0);
    s.down(0);
    s.move_to(14.0, 11.0);
    s.move_to(15.0, 15.0);
    let want = [(1, 4.0, 1.0), (1, 1.0, 4.0)];
    assert_eq!(take(&DRAG_PRE), want, "之前的事件");
    assert_eq!(take(&DRAG_POST), want, "之后的事件");
}

static HOVER_DRAGS: AtomicU32 = AtomicU32::new(0);

fn init_hover(r: &mut Registrar) {
    r.on_client::<MouseDraggedPre>(Prio::Normal, |_| {
        HOVER_DRAGS.fetch_add(1, Ordering::SeqCst);
    });
    r.on_client::<MouseDraggedPost>(Prio::Normal, |_| {
        HOVER_DRAGS.fetch_add(1, Ordering::SeqCst);
    });
}
static HOVER_MOD: ModDef = test_mod(init_hover);

/// mod-client-events / 所有界面的鼠标事件 / 没按着不算拖动
#[test]
fn move_without_button_is_not_drag() {
    let mut s = panel_stage(&HOVER_MOD);
    s.move_to(10.0, 10.0);
    s.move_to(14.0, 11.0);
    assert_eq!(HOVER_DRAGS.load(Ordering::SeqCst), 0, "从没按过");
    s.down(0);
    s.up(0);
    s.move_to(200.0, 200.0);
    assert_eq!(HOVER_DRAGS.load(Ordering::SeqCst), 0, "按下又松开以后");
}

/// 世界里开着一个空箱子，鼠标在物品栏第 3 格上。
fn chest_stage(m: &'static ModDef) -> Stage {
    let mut s = Stage::world(hooks_of(m));
    let id = world::id_of("chest").expect("有箱子");
    let lv = sim::level::Level::new(1);
    let sc = Container::block(sim::uses::Menu::Chest(glam::IVec3::new(0, 64, 0), None), id, &lv, s.g.size, &[[false; 2]; 4]);
    let (x, y) = sc.test_slot_center(sc.test_slot_of(SlotRef::Inv(3)).expect("箱子界面里有物品栏第 3 格"));
    s.open_container(sc);
    assert_eq!(s.current(), Some("minecraft:container"), "前提：箱子界面开着");
    s.move_to(x, y);
    s
}

static CHEST_LOG: Mutex<Vec<&str>> = Mutex::new(Vec::new());

/// 先注册原有的，顺带查先后不是照注册先后来的。
fn init_chest(r: &mut Registrar) {
    r.on_mouse_pressed(|_, _| CHEST_LOG.lock().unwrap().push("原有的"));
    r.on_client::<MousePressedPre>(Prio::Normal, |_| CHEST_LOG.lock().unwrap().push("新的"));
}
static CHEST_MOD: ModDef = test_mod(init_chest);

/// mod-client-events / 所有界面的鼠标事件 / 容器界面里先后
#[test]
fn container_press_new_event_first() {
    let mut s = chest_stage(&CHEST_MOD);
    s.down(0);
    assert_eq!(take(&CHEST_LOG), ["新的", "原有的"]);
}

static CHEST_CANCEL_LOG: Mutex<Vec<&str>> = Mutex::new(Vec::new());

fn init_chest_cancel(r: &mut Registrar) {
    r.on_mouse_pressed(|_, _| CHEST_CANCEL_LOG.lock().unwrap().push("原有的"));
    r.on_client::<MousePressedPre>(Prio::Normal, |ev| {
        CHEST_CANCEL_LOG.lock().unwrap().push("新的");
        ev.cancel();
    });
}
static CHEST_CANCEL_MOD: ModDef = test_mod(init_chest_cancel);

/// mod-client-events / 所有界面的鼠标事件 / 容器界面里先后（新的被取消）
#[test]
fn container_press_cancelled_skips_old_event() {
    let mut s = chest_stage(&CHEST_CANCEL_MOD);
    s.down(0);
    assert_eq!(take(&CHEST_CANCEL_LOG), ["新的"], "原有的收不到");
}
