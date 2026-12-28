//! 界面事件和模组自己的界面（openspec 变更 mod-client-events，design.md D3～D5）。不碰窗口，`main.rs`（经 `uiwire.rs`）和测试都用它。
//!
//! - 当前界面靠比较得出：每次输入之后、每帧开头用 [`Ui::sync`] 把最上面的内置界面（[`Key`]）和上次的比，
//!   不一样就发打开、关闭、初始化。要关掉内置界面时返回它，调用方关掉以后再调一次。
//! - 模组界面是一个栈，盖在所有内置界面上面，先拿输入。
//! - 输入分两步：[`Ui::pre`] 发之前的事件，模组界面在里面处理完；返回假时内置界面照常处理，处理完调 [`Ui::post`]。

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::modgfx::ModGfx;
use crate::gui::modui;
use modapi::client::event::*;
use modapi::client::key::{KeyInput, Mods};
use modapi::client::screen::{InventoryKey, Screen, ScreenCmd, ScreenCtx, Widget, WidgetKind};
use std::collections::VecDeque;

/// 一个内置界面：名字，加一个区分用的数（菜单的页栈深度、容器的位置）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub id: &'static str,
    pub n: u64,
}

/// 一次输入，坐标是界面缩放以后的像素，键是 26.3 键码（不认识的是 -1）。
#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Move(f32, f32),
    /// 界面里的编号：0 左、1 右、2 中。
    Down(u16),
    Up(u16),
    /// 往上滚是正的。
    Wheel(f32),
    /// 按下一个键，带打出来的字。
    Key { code: i32, text: Option<&'a str>, repeat: bool },
    KeyUp(i32),
    /// 输入法打出来的字。
    Text(&'a str),
    /// 输入法正在拼的字。
    Preedit(&'a str),
}

const ESCAPE: i32 = 41;
const TAB: i32 = 43;
/// 回车、小键盘回车、空格（照 `KeyEvent.isSelection`）。
const SELECT: [i32; 3] = [40, 88, 44];

/// 界面里的键编号换成 26.3 的（1 左、2 中、3 右）。
pub fn event_button(b: u16) -> i32 {
    match b {
        0 => modapi::client::MOUSE_LEFT,
        1 => modapi::client::MOUSE_RIGHT,
        2 => modapi::client::MOUSE_MIDDLE,
        n => n as i32 + 1,
    }
}

/// 内置界面算不算用掉了这次输入（design.md D4）：鼠标键看点在不在控件上（`on_widget`，菜单以外的界面都算在），
/// 滚轮看界面自己说的（`wheel_used`），其余的看输入框是不是正在打字、界面是不是因此换了。
pub fn builtin_handled(input: &Input, on_widget: bool, wheel_used: bool, typing: bool, changed: bool) -> bool {
    match input {
        Input::Down(_) | Input::Up(_) => on_widget,
        Input::Wheel(_) => wheel_used,
        Input::Move(..) | Input::Preedit(_) => false,
        _ => typing || changed,
    }
}

/// 打出来的字里能进输入框的（控制字符不算）。
fn chars(t: &str) -> impl Iterator<Item = char> {
    t.chars().filter(|c| !c.is_control())
}

/// 开着的一个模组界面。
struct Open {
    screen: Box<dyn Screen>,
    widgets: Vec<Widget>,
    /// 键盘选中的是第几个控件。
    focus: Option<usize>,
}

#[derive(Default)]
pub struct Ui {
    stack: Vec<Open>,
    /// 初始化之后事件加到内置界面上的控件。
    extra: Vec<Widget>,
    /// 上次看到的内置界面。
    shown: Option<Key>,
    size: (i32, i32),
    /// 最早按下、还没松开的鼠标键（照 `MouseHandler.activeButton`）。
    held: Option<i32>,
    /// 这次移动的位移，给之后的拖动事件用。
    drag: (f64, f64),
    /// 要放几次点击声。
    pub clicks: u32,
    /// 模组要打开物品栏旁边的面板，调用方取走。
    pub side_panel: bool,
    /// 剪贴板里的字，调用方在 Ctrl+V 之前填。
    pub clipboard: Option<String>,
    /// 这次按键绑着物品栏的哪个动作，进来以前客户端填。
    pub inventory_key: Option<InventoryKey>,
    queue: VecDeque<ScreenCmd>,
    /// 打开事件里换成的模组界面，等内置界面关掉以后打开。
    replacement: Option<Box<dyn Screen>>,
}

impl Ui {
    /// 当前界面的名字。
    pub fn current(&self) -> Option<&str> {
        self.stack.last().map(|o| o.screen.id()).or(self.shown.map(|k| k.id))
    }

    /// 最上面的是不是模组界面。
    pub fn modal(&self) -> bool {
        !self.stack.is_empty()
    }

    /// 最上面的模组界面要不要暂停世界。
    pub fn pauses(&self) -> bool {
        self.stack.last().is_some_and(|o| o.screen.is_pause_screen())
    }

    /// 最上面的界面上，模组放的控件。
    pub fn widgets(&self) -> &[Widget] {
        self.stack.last().map_or(&self.extra, |o| &o.widgets)
    }

    /// 每客户端刻一次。
    pub fn tick(&mut self) {
        if let Some(o) = self.stack.last_mut() {
            o.screen.tick();
        }
    }

    /// 界面换了没有、大小变了没有、有没有排着队的打开和关闭。返回要调用方关掉的内置界面：关掉（菜单退一页）以后再调一次；
    /// 关不掉时先调 [`Self::accept`]。
    pub fn sync(&mut self, bus: &ClientBus, g: &mut Gui, builtin: Option<Key>) -> Option<Key> {
        let size = (g.size.0 as i32, g.size.1 as i32);
        let resized = std::mem::replace(&mut self.size, size) != size;
        let mut fresh = false;
        if builtin != self.shown {
            let from = self.current().map(str::to_owned);
            if let Some(k) = builtin {
                let mut ev = Opening::new(from.as_deref(), k.id);
                let cancelled = bus.fire::<ScreenOpening>(&mut ev);
                self.replacement = ev.take_replacement().filter(|_| !cancelled);
                if cancelled || self.replacement.is_some() {
                    return Some(k);
                }
                // 内置界面盖过模组界面（例如死了）：照 setScreen，模组界面都关掉
                self.closing(bus, from.as_deref());
                self.stack.clear();
                self.reset();
                self.shown = Some(k);
                self.init(bus, g);
                fresh = true;
            } else {
                if self.stack.is_empty() && self.replacement.is_none() {
                    self.closing(bus, from.as_deref());
                }
                self.reset();
                self.shown = None;
                if let Some(s) = self.replacement.take() {
                    self.closing(bus, from.as_deref());
                    self.push(bus, g, s);
                    fresh = true;
                }
            }
        }
        if let Some(s) = self.replacement.take() {
            let from = self.current().map(str::to_owned);
            self.closing(bus, from.as_deref());
            self.push(bus, g, s);
            fresh = true;
        }
        self.queue.extend(bus.take_screen_cmds());
        while let Some(c) = self.queue.pop_front() {
            match c {
                ScreenCmd::Open(s) => {
                    let from = self.current().map(str::to_owned);
                    let id = s.id().to_owned();
                    let mut ev = Opening::new(from.as_deref(), &id);
                    if bus.fire::<ScreenOpening>(&mut ev) {
                        continue;
                    }
                    let s = ev.take_replacement().unwrap_or(s);
                    self.closing(bus, from.as_deref());
                    self.push(bus, g, s);
                    fresh = true;
                }
                ScreenCmd::OpenSidePanel => self.side_panel = true,
                ScreenCmd::Close if self.modal() => {
                    self.pop(bus, g);
                    fresh = true;
                }
                ScreenCmd::Close => {
                    if self.shown.is_some() {
                        return self.shown;
                    }
                }
            }
        }
        if resized && !fresh && self.current().is_some() {
            self.init(bus, g);
        }
        None
    }

    /// 内置界面关不掉（标题画面、菜单退回上一页）：就当它是打开了，不发事件。
    pub fn accept(&mut self, builtin: Option<Key>) {
        self.shown = builtin;
        self.reset();
    }

    fn reset(&mut self) {
        self.extra.clear();
        self.held = None;
    }

    /// 发关闭事件；当前的是模组界面时调它的移除方法。
    fn closing(&mut self, bus: &ClientBus, id: Option<&str>) {
        let Some(id) = id else { return };
        bus.fire::<ScreenClosing>(&mut Closing { screen: id });
        if let Some(o) = self.stack.last_mut() {
            o.screen.removed();
        }
    }

    fn push(&mut self, bus: &ClientBus, g: &mut Gui, screen: Box<dyn Screen>) {
        self.reset();
        self.stack.push(Open { screen, widgets: Vec::new(), focus: None });
        self.init(bus, g);
    }

    /// 关掉最上面的模组界面，回到下面的（照 `onClose` 里的 `setScreen(lastScreen)`）。
    fn pop(&mut self, bus: &ClientBus, g: &mut Gui) {
        let from = self.current().map(str::to_owned);
        let under = self.stack.len().checked_sub(2).map(|i| self.stack[i].screen.id()).or(self.shown.map(|k| k.id)).map(str::to_owned);
        let mut replace = None;
        if let Some(u) = &under {
            let mut ev = Opening::new(from.as_deref(), u);
            if bus.fire::<ScreenOpening>(&mut ev) {
                return;
            }
            replace = ev.take_replacement();
        }
        self.closing(bus, from.as_deref());
        self.stack.pop();
        match replace {
            Some(s) => self.push(bus, g, s),
            None => {
                self.reset();
                if under.is_some() {
                    self.init(bus, g);
                }
            }
        }
    }

    /// 当前界面（重新）初始化：清掉控件，发之前、之后，中间调模组界面的 `init`。
    fn init(&mut self, bus: &ClientBus, g: &mut Gui) {
        let Some(id) = self.current().map(str::to_owned) else { return };
        let (width, height) = self.size;
        let screen = ScreenInfo { id: &id, width, height };
        let go = !bus.fire::<ScreenInitPre>(&mut InitPre::new(screen));
        let mut widgets = Vec::new();
        if let Some(o) = self.stack.last_mut() {
            o.focus = None;
            if go {
                o.screen.init(&mut ScreenCtx { width, height, widgets: &mut widgets, font_width: &mut |s| g.text_width(s) as i32, screens: bus.screens(), inventory_key: None, clipboard: &mut || None });
            }
        }
        bus.fire::<ScreenInitPost>(&mut InitPost { screen, widgets: &mut widgets });
        match self.stack.last_mut() {
            Some(o) => o.widgets = widgets,
            None => self.extra = widgets,
        }
    }

    // ---------- 输入 ----------

    /// 内置界面处理之前。返回真 = 不用再往下给了（没有界面时总是假）。`typing` 是内置界面的输入框正在打字。
    pub fn pre(&mut self, bus: &ClientBus, g: &mut Gui, input: &Input, mods: Mods, typing: bool) -> bool {
        let Some(id) = self.current().map(str::to_owned) else { return false };
        let screen = ScreenInfo { id: &id, width: self.size.0, height: self.size.1 };
        let (x, y) = (g.mouse.0 as f64, g.mouse.1 as f64);
        let modal = self.modal();
        match *input {
            Input::Move(nx, ny) => {
                let (nx, ny) = (nx as f64, ny as f64);
                self.drag = (nx - x, ny - y);
                if modal {
                    g.mouse = (nx as f32, ny as f32);
                }
                let Some(b) = self.held.filter(|_| self.drag != (0.0, 0.0)) else { return modal };
                if bus.fire::<MouseDraggedPre>(&mut ScreenDrag::new(screen, (nx, ny), b, self.drag)) {
                    g.mouse = (nx as f32, ny as f32);
                    return true;
                }
                let (dx, dy) = self.drag;
                if let Some(o) = self.stack.last_mut() {
                    o.screen.mouse_dragged(nx, ny, b, dx, dy);
                    bus.fire::<MouseDraggedPost>(&mut ScreenDrag::new(screen, (nx, ny), b, (dx, dy)));
                }
                modal
            }
            Input::Down(b) => {
                let b = event_button(b);
                self.held.get_or_insert(b);
                if bus.fire::<MousePressedPre>(&mut ScreenMouse::new(screen, x, y, b, mods.shift, false)) {
                    return true;
                }
                let mut handled = b == modapi::client::MOUSE_LEFT && self.click_widget(x, y, mods.shift);
                if let Some(o) = self.stack.last_mut().filter(|_| !handled) {
                    o.focus = None;
                    handled = o.screen.mouse_clicked(x, y, b);
                }
                if modal || handled {
                    bus.fire::<MousePressedPost>(&mut ScreenMouse::new(screen, x, y, b, mods.shift, handled));
                }
                modal || handled
            }
            Input::Up(b) => {
                let b = event_button(b);
                if self.held == Some(b) {
                    self.held = None;
                }
                if bus.fire::<MouseReleasedPre>(&mut ScreenMouse::new(screen, x, y, b, mods.shift, false)) {
                    return true;
                }
                if let Some(o) = self.stack.last_mut() {
                    let handled = o.screen.mouse_released(x, y, b);
                    bus.fire::<MouseReleasedPost>(&mut ScreenMouse::new(screen, x, y, b, mods.shift, handled));
                }
                modal
            }
            Input::Wheel(dy) => {
                let dy = dy as f64;
                if bus.fire::<MouseScrolledPre>(&mut ScreenScroll::new(screen, x, y, dy)) {
                    return true;
                }
                // CycleButton.mouseScrolled：往上滚是上一个值
                let list = self.widgets_mut();
                if let Some(w) = list.iter_mut().find(|w| w.active && w.contains(x, y) && matches!(w.kind, WidgetKind::Cycle { .. })) {
                    if dy != 0.0 {
                        w.step(if dy > 0.0 { -1 } else { 1 });
                    }
                    return true;
                }
                if let Some(o) = self.stack.last_mut()
                    && !o.screen.mouse_scrolled(x, y, dy)
                {
                    bus.fire::<MouseScrolledPost>(&mut ScreenScroll::new(screen, x, y, dy));
                }
                modal
            }
            Input::Key { code, text, repeat } => {
                let key = KeyInput { key: code, mods, repeat };
                let mut ev = ScreenKey::new(screen, key);
                ev.clipboard = self.clipboard.as_deref();
                if bus.fire::<KeyPressedPre>(&mut ev) {
                    return true;
                }
                if modal && !self.key(bus, g, &key) {
                    bus.fire::<KeyPressedPost>(&mut ScreenKey::new(screen, key));
                }
                self.typed(bus, screen, text.unwrap_or(""), typing) || modal
            }
            Input::KeyUp(code) => {
                let key = KeyInput::new(code, mods);
                if bus.fire::<KeyReleasedPre>(&mut ScreenKey::new(screen, key)) {
                    return true;
                }
                if let Some(o) = self.stack.last_mut()
                    && !o.screen.key_released(&key)
                {
                    bus.fire::<KeyReleasedPost>(&mut ScreenKey::new(screen, key));
                }
                modal
            }
            Input::Text(t) => self.typed(bus, screen, t, typing) || modal,
            Input::Preedit(t) => {
                if let Some(o) = self.stack.last_mut() {
                    o.screen.preedit(t);
                }
                modal
            }
        }
    }

    /// 打出来的字，一个一个来。返回真 = 内置界面正在打字、字被取消了，这次输入整个不给它。
    fn typed(&mut self, bus: &ClientBus, screen: ScreenInfo, t: &str, typing: bool) -> bool {
        let mut drop = false;
        for ch in chars(t) {
            if bus.fire::<CharTypedPre>(&mut ScreenChar::new(screen, ch)) {
                drop |= typing;
                continue;
            }
            if let Some(o) = self.stack.last_mut()
                && !o.screen.char_typed(ch)
            {
                bus.fire::<CharTypedPost>(&mut ScreenChar::new(screen, ch));
            }
        }
        drop
    }

    /// 模组界面的按键（照 `Screen.keyPressed`）：Esc 关、选中的控件、Tab 换焦点，剩下的给界面。返回用掉没有。
    fn key(&mut self, bus: &ClientBus, g: &mut Gui, key: &KeyInput) -> bool {
        let (width, height) = self.size;
        let Some(o) = self.stack.last_mut() else { return false };
        if key.key == ESCAPE && o.screen.should_close_on_esc() {
            if !key.repeat {
                o.screen.on_close(bus.screens());
            }
            return true;
        }
        if SELECT.contains(&key.key)
            && let Some(w) = o.focus.and_then(|i| o.widgets.get_mut(i)).filter(|w| w.active)
        {
            w.press(key.mods.shift);
            self.clicks += 1;
            return true;
        }
        if key.key == TAB {
            let usable: Vec<usize> = (0..o.widgets.len()).filter(|&i| o.widgets[i].active && !matches!(o.widgets[i].kind, WidgetKind::Label)).collect();
            let n = usable.len();
            // 没有控件的界面自己管 Tab
            if n == 0 {
                return Self::give_key((&self.clipboard, self.inventory_key), o, bus, g, key, (width, height));
            }
            let at = o.focus.and_then(|f| usable.iter().position(|&i| i == f));
            let next = match (at, key.mods.shift) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
            };
            o.focus = Some(usable[next]);
            return true;
        }
        Self::give_key((&self.clipboard, self.inventory_key), o, bus, g, key, (width, height))
    }

    fn give_key((clipboard, inventory_key): (&Option<String>, Option<InventoryKey>), o: &mut Open, bus: &ClientBus, g: &mut Gui, key: &KeyInput, (width, height): (i32, i32)) -> bool {
        let Open { screen, widgets, .. } = o;
        screen.key_pressed(key, &mut ScreenCtx { width, height, widgets, font_width: &mut |s| g.text_width(s) as i32, screens: bus.screens(), inventory_key, clipboard: &mut || clipboard.clone() })
    }

    /// 模组界面正在打字的输入框在哪。
    pub fn text_field(&self) -> Option<[f32; 4]> {
        self.stack.last()?.screen.text_field().map(|r| r.map(|v| v as f32))
    }

    /// 鼠标底下是模组界面里能点的东西。
    pub fn pointing(&self) -> bool {
        self.stack.last().is_some_and(|o| o.screen.pointing())
    }

    fn widgets_mut(&mut self) -> &mut Vec<Widget> {
        match self.stack.last_mut() {
            Some(o) => &mut o.widgets,
            None => &mut self.extra,
        }
    }

    /// 左键点控件；返回点到能用的控件没有。
    fn click_widget(&mut self, x: f64, y: f64, shift: bool) -> bool {
        let Some(i) = self.widgets_mut().iter().position(|w| w.active && w.contains(x, y)) else { return false };
        if let Some(o) = self.stack.last_mut() {
            o.focus = Some(i);
        }
        self.widgets_mut()[i].press(shift);
        self.clicks += 1;
        true
    }

    /// 内置界面处理完以后发之后的事件。`handled` = 界面用掉没有（design.md D4 的规则）。
    pub fn post(&mut self, bus: &ClientBus, g: &Gui, input: &Input, mods: Mods, handled: bool) {
        let Some(id) = self.shown.filter(|_| !self.modal()).map(|k| k.id) else { return };
        let screen = ScreenInfo { id, width: self.size.0, height: self.size.1 };
        let (x, y) = (g.mouse.0 as f64, g.mouse.1 as f64);
        match *input {
            Input::Move(nx, ny) => {
                if let Some(b) = self.held.filter(|_| self.drag != (0.0, 0.0)) {
                    bus.fire::<MouseDraggedPost>(&mut ScreenDrag::new(screen, (nx as f64, ny as f64), b, self.drag));
                }
            }
            Input::Down(b) => {
                bus.fire::<MousePressedPost>(&mut ScreenMouse::new(screen, x, y, event_button(b), mods.shift, handled));
            }
            Input::Up(b) => {
                bus.fire::<MouseReleasedPost>(&mut ScreenMouse::new(screen, x, y, event_button(b), mods.shift, handled));
            }
            _ if handled => {}
            Input::Wheel(dy) => {
                bus.fire::<MouseScrolledPost>(&mut ScreenScroll::new(screen, x, y, dy as f64));
            }
            Input::Key { code, text, repeat } => {
                bus.fire::<KeyPressedPost>(&mut ScreenKey::new(screen, KeyInput { key: code, mods, repeat }));
                self.typed_post(bus, screen, text.unwrap_or(""));
            }
            Input::KeyUp(code) => {
                bus.fire::<KeyReleasedPost>(&mut ScreenKey::new(screen, KeyInput::new(code, mods)));
            }
            Input::Text(t) => self.typed_post(bus, screen, t),
            Input::Preedit(_) => {}
        }
    }

    fn typed_post(&self, bus: &ClientBus, screen: ScreenInfo, t: &str) {
        for ch in chars(t) {
            bus.fire::<CharTypedPost>(&mut ScreenChar::new(screen, ch));
        }
    }

    // ---------- 画 ----------

    fn fire_render<E>(&self, bus: &ClientBus, g: &mut Gui, cv: &mut Canvas, pt: f32) -> bool
    where
        E: for<'a> ClientEvent<Of<'a> = ScreenRender<'a>>,
    {
        let Some(id) = self.current().filter(|_| bus.has::<E>()) else { return false };
        let screen = ScreenInfo { id, width: self.size.0, height: self.size.1 };
        let (mx, my) = (g.mouse.0 as i32, g.mouse.1 as i32);
        bus.fire::<E>(&mut ScreenRender::new(screen, &mut ModGfx::new(g, cv), mx, my, pt))
    }

    /// 画当前界面之前。返回真 = 这一帧不画它。
    pub fn render_pre(&self, bus: &ClientBus, g: &mut Gui, cv: &mut Canvas, pt: f32) -> bool {
        self.fire_render::<ScreenRenderPre>(bus, g, cv, pt)
    }

    pub fn render_post(&self, bus: &ClientBus, g: &mut Gui, cv: &mut Canvas, pt: f32) {
        self.fire_render::<ScreenRenderPost>(bus, g, cv, pt);
    }

    /// 模组界面里立体的东西。
    pub fn render_models(&mut self, g: &mut dyn modapi::client::models::ModelCanvas, width: f32, height: f32) {
        if let Some(o) = self.stack.last_mut() {
            o.screen.render_models(g, width, height);
        }
    }

    /// 画模组界面（底纹、控件、它自己画的），或者内置界面上加的控件。
    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, in_world: bool, pt: f32) {
        let Some(o) = self.stack.last_mut() else {
            modui::draw_all(g, cv, &self.extra, None);
            return;
        };
        if !o.screen.draws_background() {
            modui::background(g, cv, in_world);
        }
        modui::draw_all(g, cv, &o.widgets, o.focus);
        let (mx, my) = (g.mouse.0 as i32, g.mouse.1 as i32);
        o.screen.render(&mut ModGfx::new(g, cv), mx, my, pt);
    }
}
