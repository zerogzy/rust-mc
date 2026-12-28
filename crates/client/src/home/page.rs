//! 老模组的整页界面：沉浸工程的设置。

use glam::IVec3;
use world::BlockId;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::page::{In, Out};
use crate::replica::block_entity::BlockEntities;

pub enum HomePage {
    IeRs(super::iecfg::RsConfig),
    IeMif(super::mif::MifGui),
}

impl HomePage {
    pub fn pos(&self) -> IVec3 {
        match self {
            HomePage::IeRs(r) => r.pos,
            HomePage::IeMif(m) => m.pos,
        }
    }

    /// 那格还是不是这个界面该管的东西。
    pub fn fits(&self, id: BlockId) -> bool {
        match self {
            HomePage::IeRs(_) => super::iecfg::RsConfig::fits(id),
            HomePage::IeMif(_) => super::mif::MifGui::fits(id),
        }
    }

    pub fn input(&mut self, g: &Gui, e: In, out: &mut Vec<Out>) {
        match self {
            HomePage::IeRs(r) => r.input(g, e, out),
            HomePage::IeMif(m) => m.input(g, e, out),
        }
    }

    pub fn frame(&mut self, seen: &BlockEntities, get: &dyn Fn(IVec3) -> BlockId) {
        match self {
            HomePage::IeRs(r) => r.frame(seen, get),
            HomePage::IeMif(m) => m.frame(seen),
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (w, h) = g.size;
        cv.gradient(0.0, 0.0, w, h, 0xC010_1010, 0xD010_1010);
        match self {
            HomePage::IeRs(r) => r.draw(g, cv),
            HomePage::IeMif(m) => m.draw(g, cv),
        }
    }
}
