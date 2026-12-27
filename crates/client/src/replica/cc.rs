//! 服务端发来的 CC 电脑的屏幕（openspec 变更 net-computers D2）。收到以后写进影子 `Level::cc_seen`，界面和手上的模型照旧读
//! `Level::cc_out`。服务端的那一半在 `server/src/sync/cc.rs`。

use crate::game::Game;
use server::sync::cc::ScreenDown;

/// 最多记几台电脑的屏幕。
const MAX_SCREENS: usize = 16;

#[derive(Default)]
pub struct Screens(pub Vec<ScreenDown>);

impl Screens {
    /// 连着别人的服务器时，收完包调。
    pub fn shadow(&mut self, game: &mut Game) {
        let seen = &mut game.lv.cc_seen;
        for s in self.0.drain(..) {
            if seen.len() >= MAX_SCREENS && !seen.contains_key(&s.id) {
                seen.clear();
            }
            seen.insert(s.id, s.out);
        }
    }
}
