//! 不是容器的整页界面：家具、手册……从一个地方收输入、每帧走、画。

use winit::keyboard::KeyCode;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::home::{Do, page::HomePage};
use crate::inventory::Inventory;
use ::game::menu::{Port, UiAct};

/// 界面要外面办的事。
pub enum Out {
    Sound(&'static str),
    Copy(String),
    /// 家具的界面要做的事；电脑里的电子音。
    Home(Do),
    Retro(&'static str),
    Close,
    /// 快捷栏上面的提示（翻译键）。
    Say(&'static str),
}

pub enum Page {
    /// 家具的（起名、画门垫、电脑）。
    Home(Box<HomePage>),
    /// 精妙背包的界面（要 Level，输入 / 每帧 / 画 / 关在 main.rs 里单独转给它）。
    /// 森罗烧烤高级厨具架的快捷界面（按住 Caps Lock）。
    Rack(Box<crate::kgrack::Shortcut>),
    /// 沉浸工程的工程师手册。
    Manual(Box<crate::manual::Manual>),
    /// 沉浸原油的勘测图。
    Survey(Box<crate::survey::SurveyPage>),
    /// 沉浸原油的投影仪。
    Projector(Box<crate::projector::ProjectorPage>),
}

/// 点一下、松开、滚轮、按键。
#[derive(Clone, Copy)]
pub enum In<'a> {
    Move,
    Down(u16, bool),
    Up(u16),
    Wheel(f32),
    Key(KeyCode, Option<&'a str>, bool, bool),
    Release(KeyCode),
    Commit(&'a str),
    Preedit(&'a str),
}

impl Page {
    pub fn input(&mut self, g: &mut Gui, port: &mut Port, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match self {
            Page::Home(p) => p.input(g, e, paste, out),
            Page::Rack(r) => r.input(g, e, out),
            Page::Manual(m) => m.input(g, e, paste, out),
            Page::Survey(_) => {}
            Page::Projector(p) => p.input(g, port, e, paste, out),
        }
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        match self {
            Page::Home(p) => p.typing(),
            Page::Rack(_) | Page::Survey(_) => None,
            Page::Manual(m) => m.typing(),
            Page::Projector(p) => p.typing(),
        }
    }

    /// 关掉之前：手上拿的放回去。
    pub fn close(&mut self, port: &mut Port) {
        port.ui(UiAct::PutBack);
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory) {
        match self {
            Page::Home(p) => p.draw(g, cv),
            Page::Rack(r) => r.draw(g, cv),
            Page::Manual(m) => m.draw(g, cv, inv),
            Page::Survey(p) => p.draw(g, cv),
            Page::Projector(p) => p.draw(g, cv),
        }
    }
}
