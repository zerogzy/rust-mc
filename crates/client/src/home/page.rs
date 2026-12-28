//! 老模组的整页界面：森罗酒馆写字、沉浸工程的设置、CC 电脑。

use glam::IVec3;
use world::BlockId;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::page::{In, Out};
use crate::replica::block_entity::BlockEntities;

pub enum HomePage {
    Text(super::text::TextPage),
    IeRs(super::iecfg::RsConfig),
    IeMif(super::mif::MifGui),
    Cc(Box<super::cc::CcPage>),
}

impl HomePage {
    pub fn pos(&self) -> IVec3 {
        match self {
            HomePage::Text(t) => t.pos,
            HomePage::IeRs(r) => r.pos,
            HomePage::IeMif(m) => m.pos,
            HomePage::Cc(c) => c.pos,
        }
    }

    /// 那格还是不是这个界面该管的东西。
    pub fn fits(&self, id: BlockId) -> bool {
        match self {
            HomePage::Text(_) => super::text::TextPage::fits(id),
            HomePage::IeRs(_) => super::iecfg::RsConfig::fits(id),
            HomePage::IeMif(_) => super::mif::MifGui::fits(id),
            HomePage::Cc(c) => c.pocket || sim::tech::tk(id) == sim::tech::Tk::Computer,
        }
    }

    pub fn input(&mut self, g: &Gui, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match self {
            HomePage::Text(t) => t.input(g, e, paste, out),
            HomePage::IeRs(r) => r.input(g, e, out),
            HomePage::IeMif(m) => m.input(g, e, out),
            HomePage::Cc(c) => c.input(g, e, paste, out),
        }
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        match self {
            HomePage::Text(t) => Some(t.field),
            _ => None,
        }
    }

    pub fn frame(&mut self, seen: &BlockEntities, get: &dyn Fn(IVec3) -> BlockId) {
        match self {
            HomePage::IeRs(r) => r.frame(seen, get),
            HomePage::IeMif(m) => m.frame(seen),
            // CC 电脑的屏幕在 `Level` 里，见 `App::page_frame`
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (w, h) = g.size;
        cv.gradient(0.0, 0.0, w, h, 0xC010_1010, 0xD010_1010);
        match self {
            HomePage::Text(t) => t.draw(g, cv),
            HomePage::IeRs(r) => r.draw(g, cv),
            HomePage::IeMif(m) => m.draw(g, cv),
            HomePage::Cc(c) => c.draw(g, cv),
        }
    }
}
