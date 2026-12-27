//! 界面事件、模组界面的测试台（只在测试时编译，openspec 变更 mod-client-events）。
//!
//! 有真的 `Gui`、菜单、容器界面和 [`Ui`]，没有窗口和显卡。每个输入方法走的是 `App::ui_input` 的同一个流程：
//! `Ui::pre` → 内置界面处理 → `Ui::post` → `Ui::sync`。没有原版资源，所以语言键的译文就是键本身（控件的译文有英文退路）。

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::{Cmd, Menu};
use crate::gui::modscreen::{MouseIn, dispatch};
use crate::gui::screen::Screen as Container;
use crate::inventory::Inventory;
use crate::options::Options;
use crate::screens::{Input, Key, Ui, builtin_handled};
use modapi::client::ClientContent;
use modapi::client::event::ClientBus;
use modapi::client::key::Mods;
use modapi::client::screen::Widget;
use sim::hooks::Hooks;
use std::sync::Arc;
use winit::keyboard::KeyCode;

pub struct Stage {
    pub hooks: Arc<Hooks>,
    pub g: Gui,
    pub o: Options,
    pub ui: Ui,
    /// 在不在世界里。
    pub in_world: bool,
    pub menu: Option<Menu>,
    /// 开着的容器界面。
    pub container: Option<Container>,
    pub inv: Inventory,
    /// 按着的修饰键。
    pub mods: Mods,
    /// 放过几次点击声（模组控件的）。
    pub clicks: u32,
}

impl Stage {
    /// 在世界里、没有界面开着，界面大小 427×240。
    pub fn world(hooks: Arc<Hooks>) -> Self {
        let mut g = Gui::new(None, None, "en_us");
        g.size = (427.0, 240.0);
        g.mod_hooks = Some(hooks.clone());
        let mut s = Self { hooks, g, o: Options::default(), ui: Ui::default(), in_world: true, menu: None, container: None, inv: Inventory::default(), mods: Mods::default(), clicks: 0 };
        s.sync();
        s
    }

    /// 停在标题画面。
    pub fn title(hooks: Arc<Hooks>) -> Self {
        let mut s = Self::world(hooks);
        s.in_world = false;
        s.menu = Some(Menu::title(&mut s.g, &s.o, false));
        s.sync();
        s
    }

    /// 打开暂停菜单。
    pub fn pause(&mut self) {
        self.menu = Some(Menu::pause());
        self.sync();
    }

    /// 打开一个容器界面。
    pub fn open_container(&mut self, sc: Container) {
        self.container = Some(sc);
        self.sync();
    }

    /// 当前界面的名字，没有界面是 `None`。
    pub fn current(&self) -> Option<&str> {
        self.ui.current()
    }

    fn builtin(&self) -> Option<Key> {
        if let Some(m) = &self.menu {
            return Some(Key { id: m.page().id(), n: m.depth() as u64 });
        }
        self.container.as_ref().map(|_| Key { id: "minecraft:container", n: 0 })
    }

    /// 界面换了就发事件（`App::ui_sync`）。每个输入之后自动调；测试在事件以外用 `Screens` 打开、关闭界面以后自己调一次。
    pub fn sync(&mut self) {
        let hooks = self.hooks.clone();
        let bus = ClientBus::of(&hooks);
        for _ in 0..4 {
            let now = self.builtin();
            if self.ui.sync(bus, &mut self.g, now).is_none() {
                break;
            }
            match self.menu.as_mut() {
                Some(m) if m.depth() > 1 => m.back(),
                Some(_) if self.in_world => self.menu = None,
                Some(_) => {}
                None => self.container = None,
            }
            if self.builtin() == now {
                self.ui.accept(now);
            }
        }
        self.clicks += std::mem::take(&mut self.ui.clicks);
    }

    fn input(&mut self, input: Input, builtin: impl FnOnce(&mut Self)) {
        self.sync();
        if self.current().is_none() {
            return;
        }
        let hooks = self.hooks.clone();
        let bus = ClientBus::of(&hooks);
        crate::modkeys::sync(&self.o, ClientContent::of(&hooks));
        let typing =self.menu.as_ref().is_some_and(|m| m.typing() || m.capturing());
        if !self.ui.pre(bus, &mut self.g, &input, self.mods, typing) {
            self.g.wheel_used = false;
            let before = self.builtin();
            let on_widget = self.menu.as_ref().is_none_or(|m| m.pointing(&self.g));
            builtin(self);
            if let Some(m) = self.menu.as_mut()
                && std::mem::take(&mut m.cmds).iter().any(|c| matches!(c, Cmd::Resume))
            {
                self.menu = None;
            }
            let handled = builtin_handled(&input, on_widget, self.g.wheel_used, typing, self.builtin() != before);
            self.ui.post(bus, &self.g, &input, self.mods, handled);
        }
        self.sync();
    }

    fn container_mouse(&mut self, m: MouseIn) {
        let hooks = self.hooks.clone();
        if let Some(sc) = self.container.as_mut() {
            let (x, y) = self.g.mouse;
            let (g, shift) = (&mut self.g, self.mods.shift);
            crate::testkit::with_inv(sc, &mut self.inv, |sc, port| dispatch(ClientContent::of(&hooks), sc, g, port, x, y, shift, m));
        }
    }

    /// 鼠标移到 (x, y)（界面像素）。
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.input(Input::Move(x, y), |s| {
            let dy = y - s.g.mouse.1;
            s.g.mouse = (x, y);
            match s.menu.as_mut() {
                Some(m) => m.mouse_move(&mut s.g, &mut s.o, dy),
                None => s.container_mouse(MouseIn::Move),
            }
        });
    }

    /// 在现在的位置按下一个键：0 左、1 右、2 中。
    pub fn down(&mut self, button: u16) {
        self.input(Input::Down(button), |s| match s.menu.as_mut() {
            Some(m) => m.mouse_down(&mut s.g, &mut s.o, button, s.mods.shift),
            None => s.container_mouse(MouseIn::Down(button as u8)),
        });
    }

    pub fn up(&mut self, button: u16) {
        self.input(Input::Up(button), |s| match s.menu.as_mut() {
            Some(m) if button == 0 => m.mouse_up(),
            Some(_) => {}
            None => s.container_mouse(MouseIn::Up(button as u8)),
        });
    }

    /// 移到 (x, y)，按下再松开（0 左、1 右、2 中）。
    pub fn click(&mut self, x: f32, y: f32, button: u16) {
        self.move_to(x, y);
        self.down(button);
        self.up(button);
    }

    /// 左键点菜单里 id 的 Debug 写法是 `id` 的控件，例如 `Open(Options)`（真的走鼠标事件）。
    pub fn click_menu(&mut self, id: &str) {
        let (x, y) = self.menu.as_mut().expect("菜单开着").test_center(&mut self.g, &self.o, id);
        self.click(x, y, 0);
    }

    /// 滚轮，往上滚是正的。
    pub fn wheel(&mut self, dy: f32) {
        self.input(Input::Wheel(dy), |s| match s.menu.as_mut() {
            Some(m) => {
                s.g.wheel_used = m.scrolls();
                m.wheel(dy);
            }
            None => s.container_mouse(MouseIn::Wheel(dy)),
        });
    }

    /// 按下一个键，`text` 是它打出来的字。
    pub fn key(&mut self, code: KeyCode, text: Option<&str>) {
        self.ui.inventory_key = crate::uiwire::inventory_key(&self.o, code);
        self.input(Input::Key { code: crate::modkeys::hid_code(code), text, repeat: false }, |s| match s.menu.as_mut() {
            Some(m) => m.key(&mut s.g, &mut s.o, code, text, s.mods.shift, s.mods.ctrl, false, &mut || None),
            None if code == KeyCode::Escape => s.container = None,
            None => {}
        });
    }

    /// 松开一个键。
    pub fn key_up(&mut self, code: KeyCode) {
        self.input(Input::KeyUp(crate::modkeys::hid_code(code)), |s| {
            if let Some(m) = s.menu.as_mut() {
                m.key_up(&s.g, &mut s.o, code);
            }
        });
    }

    /// 界面大小变了。
    pub fn resize(&mut self, w: f32, h: f32) {
        self.g.size = (w, h);
        self.sync();
    }

    /// 画一帧当前界面（先后和 `App::frame` 一样，没有背景的模糊），一刻里的进度是 0.5。
    pub fn draw(&mut self) -> Canvas {
        self.sync();
        let hooks = self.hooks.clone();
        let bus = ClientBus::of(&hooks);
        let mut cv = Canvas::new(1.0, self.g.atlas.white);
        if self.current().is_none() {
            return cv;
        }
        if !self.ui.render_pre(bus, &mut self.g, &mut cv, 0.5) {
            if let Some(m) = self.menu.as_mut().filter(|_| !self.ui.modal()) {
                m.draw(&mut self.g, &mut cv, &self.o);
            }
            self.ui.draw(&mut self.g, &mut cv, self.in_world, 0.5);
        }
        self.ui.render_post(bus, &mut self.g, &mut cv, 0.5);
        cv
    }

    /// 当前界面上模组放的控件（模组界面自己的，或者事件加到内置界面上的）。
    pub fn widgets(&self) -> &[Widget] {
        self.ui.widgets()
    }

    /// 控件上显示的字。
    pub fn label(&self, w: &Widget) -> String {
        crate::gui::modui::label(&self.g, w)
    }

    /// 菜单里的控件：(id 的 Debug 写法, 能不能用, 字)。
    pub fn menu_widgets(&mut self) -> Vec<(String, bool, String)> {
        self.menu.as_mut().expect("菜单开着").test_active(&mut self.g, &self.o)
    }
}
