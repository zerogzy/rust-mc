//! 画面和界面这一侧：锅、板、灶上的东西，状态条上的效果，厨锅界面，冒的烟和汽。

mod draw;
mod hud;
pub mod panel;
mod particle;
mod smoke;

use modapi::Registrar;

pub fn register(r: &mut Registrar) {
    draw::register(r);
    hud::register(r);
    let steam = particle::register(r);
    smoke::register(r, steam);
}
