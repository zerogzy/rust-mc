//! 投影仪的界面发来的设置。

use crate::Game;
use sim::tech::projector::{Settings, by_name};

impl Game {
    /// 投影仪的设置。投在哪由用投影仪时定，不听界面的。
    pub(crate) fn set_projector(&mut self, off: bool, mut set: Settings) {
        let Some(s) = self.inv.hand(off).as_mut().filter(|s| s.name() == "projector") else { return };
        if set.mb.as_deref().is_some_and(|m| by_name(m).is_none()) {
            return;
        }
        (set.pos, set.mode, set.rot) = (Settings::of(s).pos, set.mode.min(1), set.rot % 4);
        *s = set.on(s.clone());
    }
}
