//! FTB Essentials 的指令在客户端这边剩下的：聊天栏的入口、开随身界面。指令本身在 `game::essentials`（openspec 变更 game-tick D3）。

use crate::gui::chat::WHITE;
pub use ::game::essentials::{COMMANDS, hints};
pub use ::game::stored::Ess;

impl crate::App {
    fn chat(&mut self, text: impl Into<String>, color: u32) {
        let now = self.camera.game.ticks;
        if let Some(g) = self.gui.as_mut() {
            g.chat.add(text, color, now);
        }
    }

    /// 记一步 /back。
    pub fn remember_back(&mut self) {
        self.camera.game.remember_back();
    }

    /// 权威一侧开了一个随身的界面（工作台、切石机、铁砧、末影箱、垃圾桶）：这边把界面打开。
    pub(crate) fn open_here(&mut self, m: sim::uses::Menu, id: world::BlockId, label: Option<String>) {
        let Some(g) = self.gui.as_mut() else { return };
        let mut s = crate::gui::screen::Screen::block(m, id, &self.camera.game.lv, g.size, &self.options.recipe_book);
        if let Some(l) = label {
            s.trash(l);
        }
        g.screen = Some(s);
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    /// 发出去一句话：/ 开头的是指令，交给权威一侧执行。
    pub fn say_line(&mut self, line: &str) {
        if !line.starts_with('/') {
            let you = if self.options.language.starts_with("zh") { "你" } else { "Player" };
            self.chat(format!("<{you}> {line}"), WHITE);
            return;
        }
        let gui = self.gui.as_ref();
        let tr = |key: &str, args: &[String]| crate::commands::fill(gui.map_or(key.to_string(), |g| g.tr(key)), args);
        let crate::commands::Reply::Lines(lines) = crate::commands::say(line, &mut self.camera, &mut crate::WorldEdit(&mut self.streamer, &self.lod), &tr) else { return };
        lines.into_iter().for_each(|(s, color)| self.chat(s, color));
        self.take_opened();
    }

    /// 进世界时发自动发放、还没领过的套件（FTB 在玩家登录时发）。
    pub fn grant_kits(&mut self) {
        let gui = self.gui.as_ref();
        let tr = |key: &str, args: &[String]| crate::commands::fill(gui.map_or(key.to_string(), |g| g.tr(key)), args);
        let lines = self.camera.game.grant_kits(&tr);
        lines.into_iter().for_each(|(s, color)| self.chat(s, color));
    }

    /// 权威一侧通知要开、要关的界面。
    pub(crate) fn take_opened(&mut self) {
        self.camera.take_out();
        if let Some((m, id, label)) = self.camera.open_here.take() {
            self.open_here(m, id, label);
        }
    }
}

/// 随身界面用的位置（不是真方块：不检查距离，关掉时东西不往方块里存）。
pub use ::game::menu::HERE;
