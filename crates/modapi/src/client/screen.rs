//! 模组自己的界面（openspec 变更 mod-client-events，design.md D5），照 26.3 `Screen`、`Button`、`CycleButton`、`StringWidget`。
//!
//! 这里只有接口和控件的数据；画、命中、换焦点在客户端（`crates/client/src/gui/modui.rs`）。
//! 模组实现 [`Screen`]，用 [`Screens::open`] 打开（在 `init` 里 `r.screens()` 拿句柄）。
//! 用不到的方法都有默认实现，最小的界面只写 `id` 和 `init`。

use super::GuiGraphics;
use super::key::KeyInput;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// 模组的界面（照 `Screen`）。坐标是界面缩放以后的像素。
pub trait Screen: Send {
    /// 界面的名字 `<模组>:<路径>`，界面事件里用它认。
    fn id(&self) -> &str;
    /// 放控件（照 `init`）。打开时、窗口大小变了以后、从盖在上面的界面回来时调，调之前控件已经清空。
    fn init(&mut self, cx: &mut ScreenCtx);
    /// 自己画的，在背景和控件上面（照先调 `super.extractRenderState` 再画自己的写法）。
    fn render(&mut self, _g: &mut dyn GuiGraphics, _mouse_x: i32, _mouse_y: i32, _partial_tick: f32) {}
    /// 每帧画一次界面下面那层的立体模型（[`ModelLayer::Panel`](super::models::ModelLayer::Panel)）；`width`、`height` 是没取整的界面大小。
    fn render_models(&mut self, _g: &mut dyn super::models::ModelCanvas, _width: f32, _height: f32) {}
    /// 每客户端刻一次。
    fn tick(&mut self) {}
    /// 控件没用掉的按键；返回用掉没有。
    fn key_pressed(&mut self, _key: &KeyInput, _cx: &mut ScreenCtx) -> bool {
        false
    }
    fn key_released(&mut self, _key: &KeyInput) -> bool {
        false
    }
    fn char_typed(&mut self, _ch: char) -> bool {
        false
    }
    /// 输入法正在拼的字变了，空的是拼完或者取消了（照 `preeditUpdated`）。
    fn preedit(&mut self, _text: &str) {}
    /// 正在打字的输入框在哪（x y 宽 高），没有是 `None`；客户端照它开关输入法、摆候选框。
    fn text_field(&self) -> Option<[i32; 4]> {
        None
    }
    /// 鼠标底下的东西能点，光标换成手。
    fn pointing(&self) -> bool {
        false
    }
    /// 控件没用掉的鼠标按下；`button` 是 1 左、2 中、3 右。
    fn mouse_clicked(&mut self, _x: f64, _y: f64, _button: i32) -> bool {
        false
    }
    fn mouse_released(&mut self, _x: f64, _y: f64, _button: i32) -> bool {
        false
    }
    fn mouse_dragged(&mut self, _x: f64, _y: f64, _button: i32, _dx: f64, _dy: f64) -> bool {
        false
    }
    fn mouse_scrolled(&mut self, _x: f64, _y: f64, _scroll_y: f64) -> bool {
        false
    }
    /// 按 Esc 时调，默认回到上一个界面（照 `onClose`）。
    fn on_close(&mut self, screens: &Screens) {
        screens.close();
    }
    /// 不再显示了，每次显示完调一次（照 `removed`）。
    fn removed(&mut self) {}
    /// 底纹自己画（照盖掉 `extractBackground`），客户端不铺菜单的底纹。
    fn draws_background(&self) -> bool {
        false
    }
    /// 开着时世界暂停不暂停（照 `isPauseScreen`）。
    fn is_pause_screen(&self) -> bool {
        true
    }
    /// 按 Esc 关不关（照 `shouldCloseOnEsc`）。
    fn should_close_on_esc(&self) -> bool {
        true
    }
}

/// 排着队的界面命令，客户端在每次输入之后和每帧开头执行。
pub enum ScreenCmd {
    Open(Box<dyn Screen>),
    /// 关掉现在的界面，回到它下面的那个。
    Close,
    /// 打开物品栏，旁边的面板开着。
    OpenSidePanel,
}

/// 打开、关闭界面的句柄（照 `Minecraft.setScreen`）。克隆出来的是同一个队列。
#[derive(Clone, Default)]
pub struct Screens(Arc<Mutex<Vec<ScreenCmd>>>, Arc<Mutex<Option<String>>>, Arc<AtomicU32>);

impl Screens {
    /// 打开一个界面，盖在现在的上面；关掉以后回到现在的这个。
    pub fn open(&self, s: Box<dyn Screen>) {
        self.push(ScreenCmd::Open(s));
    }

    /// 关掉现在的界面，回到它下面的那个，没有就回到游戏。
    pub fn close(&self) {
        self.push(ScreenCmd::Close);
    }

    /// 打开物品栏，连同旁边那块面板（[`side_panel`](super::side_panel)）。没有面板时就是打开物品栏。
    pub fn open_side_panel(&self) {
        self.push(ScreenCmd::OpenSidePanel);
    }

    /// 放一声按钮的声音（照 `AbstractWidget.playDownSound`），自己画、自己认点击的界面用。
    pub fn play_down_sound(&self) {
        self.2.fetch_add(1, Ordering::Relaxed);
    }

    /// 客户端用：上次以来要放几声。
    pub fn take_sounds(&self) -> u32 {
        self.2.swap(0, Ordering::Relaxed)
    }

    /// 放进剪贴板（照 `KeyboardHandler.setClipboard`）。
    pub fn set_clipboard(&self, s: String) {
        *self.1.lock().unwrap_or_else(PoisonError::into_inner) = Some(s);
    }

    /// 客户端用：要放进剪贴板的字，取走。
    pub fn take_clipboard(&self) -> Option<String> {
        self.1.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn push(&self, c: ScreenCmd) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(c);
    }

    pub(super) fn take(&self) -> Vec<ScreenCmd> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// 初始化和处理按键时给界面的东西。
pub struct ScreenCtx<'a> {
    pub width: i32,
    pub height: i32,
    /// 客户端用；界面用 [`add`](Self::add)。
    pub widgets: &'a mut Vec<Widget>,
    /// 量字宽（照 `Font.width`）。
    pub font_width: &'a mut dyn FnMut(&str) -> i32,
    pub screens: &'a Screens,
    /// 剪贴板里的字（照 `KeyboardHandler.getClipboard`）。
    pub clipboard: &'a mut dyn FnMut() -> Option<String>,
    /// 按下的键绑着物品栏的哪个动作（照 `options.keyInventory.matches(event)` 这几句）；不是处理按键时是 `None`。
    pub inventory_key: Option<InventoryKey>,
}

/// 物品栏界面里管用的几个原版按键（照 `AbstractContainerScreen.keyPressed`、`checkHotbarKeyPressed`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryKey {
    /// `key.inventory`。
    Inventory,
    /// `key.drop`。
    Drop,
    /// `key.swapOffhand`。
    SwapOffhand,
    /// `key.hotbar.1` 到 `key.hotbar.9`，从 0 数。
    Hotbar(usize),
}

impl ScreenCtx<'_> {
    /// 放一个控件（照 `addRenderableWidget`），先放的先画、Tab 先到。
    pub fn add(&mut self, w: Widget) {
        self.widgets.push(w);
    }
}

/// 按钮的动作。
pub type OnPress = Box<dyn FnMut() + Send>;
/// 循环按钮换了值，参数是新值的下标。
pub type OnValueChange = Box<dyn FnMut(usize) + Send>;

/// 控件是哪一种。
pub enum WidgetKind {
    Button(OnPress),
    /// 照 `CycleButton`：`message` 是名字，显示成“名字: 值”。
    Cycle { values: Vec<WidgetText>, index: usize, on_change: OnValueChange },
    /// 照 `StringWidget`，左对齐。
    Label,
}

/// 控件上的字：原样的，或者语言键。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WidgetText {
    Literal(String),
    /// 语言键（照 `Component.translatable`）。
    Key(&'static str),
}

impl From<&str> for WidgetText {
    fn from(s: &str) -> Self {
        Self::Literal(s.to_owned())
    }
}

impl From<String> for WidgetText {
    fn from(s: String) -> Self {
        Self::Literal(s)
    }
}

/// 一个控件。
pub struct Widget {
    pub kind: WidgetKind,
    pub message: WidgetText,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// 不可用的画成灰的，点了没反应。
    pub active: bool,
}

impl Widget {
    /// 按钮（照 `Button.builder(message, onPress).bounds(x, y, w, h)`）。
    pub fn button(message: impl Into<WidgetText>, x: i32, y: i32, w: i32, h: i32, on_press: impl FnMut() + Send + 'static) -> Self {
        Self { kind: WidgetKind::Button(Box::new(on_press)), message: message.into(), x, y, w, h, active: true }
    }

    /// 循环按钮（照 `CycleButton.builder(…).withValues(values).create(x, y, w, h, name, onValueChange)`）。
    #[allow(clippy::too_many_arguments)]
    pub fn cycle(name: impl Into<WidgetText>, values: Vec<WidgetText>, index: usize, x: i32, y: i32, w: i32, h: i32, on_change: impl FnMut(usize) + Send + 'static) -> Self {
        Self { kind: WidgetKind::Cycle { values, index, on_change: Box::new(on_change) }, message: name.into(), x, y, w, h, active: true }
    }

    /// 开关（照 `CycleButton.onOffBuilder`）：值的先后是开、关。
    #[allow(clippy::too_many_arguments)]
    pub fn on_off(name: impl Into<WidgetText>, on: bool, x: i32, y: i32, w: i32, h: i32, mut on_change: impl FnMut(bool) + Send + 'static) -> Self {
        Self::cycle(name, vec![WidgetText::Key("options.on"), WidgetText::Key("options.off")], !on as usize, x, y, w, h, move |i| on_change(i == 0))
    }

    /// 一行文字，左上角在 (x, y)，不能点。
    pub fn label(text: impl Into<WidgetText>, x: i32, y: i32) -> Self {
        Self { kind: WidgetKind::Label, message: text.into(), x, y, w: 0, h: 9, active: false }
    }

    /// 改成不可用。
    pub fn inactive(mut self) -> Self {
        self.active = false;
        self
    }

    /// (x, y) 在不在控件里（文字不算）。
    pub fn contains(&self, x: f64, y: f64) -> bool {
        !matches!(self.kind, WidgetKind::Label) && x >= self.x as f64 && y >= self.y as f64 && x < (self.x + self.w) as f64 && y < (self.y + self.h) as f64
    }

    /// 客户端用：按了一下（左键或回车）；`back` 是按着 Shift。循环按钮换值（照 `CycleButton.onPress`）。
    pub fn press(&mut self, back: bool) {
        match &mut self.kind {
            WidgetKind::Button(f) => f(),
            WidgetKind::Cycle { .. } => self.step(if back { -1 } else { 1 }),
            WidgetKind::Label => {}
        }
    }

    /// 客户端用：循环按钮往后（正）或往前（负）换一个值，头尾相接（照 `cycleValue`）；别的控件不动。
    pub fn step(&mut self, by: isize) {
        if let WidgetKind::Cycle { values, index, on_change } = &mut self.kind
            && !values.is_empty()
        {
            *index = (*index as isize + by).rem_euclid(values.len() as isize) as usize;
            on_change(*index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_wraps_both_ways() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let mut w = Widget::cycle("x", vec!["a".into(), "b".into(), "c".into()], 0, 0, 0, 10, 10, move |i| g.lock().unwrap().push(i));
        w.press(true);
        w.press(false);
        w.press(false);
        assert_eq!(*got.lock().unwrap(), [2, 0, 1]);
    }

    #[test]
    fn hit_edges() {
        let w = Widget::button("x", 10, 20, 30, 5, || {});
        assert!(w.contains(10.0, 20.0) && w.contains(39.9, 24.9));
        assert!(!w.contains(40.0, 20.0) && !w.contains(10.0, 25.0));
        assert!(!Widget::label("x", 0, 0).contains(0.0, 0.0));
    }
}
