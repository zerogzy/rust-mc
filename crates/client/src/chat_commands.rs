//! 聊天栏的入口、权威一侧通知要开的随身界面。指令本身在 `game::command`（openspec 变更 game-tick D3）。

use crate::gui::chat::WHITE;

impl crate::App {
    pub(crate) fn chat(&mut self, text: impl Into<String>, color: u32) {
        let now = self.camera.game.ticks;
        if let Some(g) = self.gui.as_mut() {
            g.chat.add(text, color, now);
        }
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

    /// 权威一侧通知要开、要关的界面。
    pub(crate) fn take_opened(&mut self) {
        self.camera.take_out();
        if let Some((m, id, label)) = self.camera.open_here.take() {
            self.open_here(m, id, label);
        }
    }
}
