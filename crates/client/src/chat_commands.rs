//! 聊天栏的入口、权威一侧通知要开的随身界面。指令本身在 `game::command`（openspec 变更 game-tick D3）。

impl crate::App {
    pub(crate) fn chat(&mut self, text: impl Into<String>, color: u32) {
        let now = self.camera.game.ticks;
        if let Some(g) = self.gui.as_mut() {
            g.chat.add(text, color, now);
        }
    }

    /// 权威一侧开了一个界面（随身的工作台、切石机、铁砧、末影箱、垃圾桶，模组在一批改动里打开的）：这边把界面打开。
    pub(crate) fn open_here(&mut self, m: sim::uses::Menu, id: world::BlockId, label: Option<sim::text::Text>) {
        let Some(g) = self.gui.as_mut() else { return };
        let label = label.map(|t| t.render(&|key, args| crate::commands::fill(g.tr(key), args)));
        let Some(mut s) = crate::gui::screen::Screen::try_block(m, id, &self.camera.game.lv, g.size, &self.options.recipe_book) else { return };
        if let Some(l) = label {
            s.trash(l);
        }
        g.screen = Some(s);
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    /// 发出去一句话或者一条指令，由服务端办（`commands.rs`）。
    pub fn say_line(&mut self, line: &str) {
        let gui = self.gui.as_ref();
        let tr = |key: &str, args: &[String]| crate::commands::fill(gui.map_or(key.to_string(), |g| g.tr(key)), args);
        let crate::commands::Reply::Lines(lines) = crate::commands::say(line, &mut self.camera, &mut crate::WorldEdit(&mut self.streamer, &self.lod), &tr) else { return };
        lines.into_iter().for_each(|(s, color)| self.chat(s, color));
        self.take_opened();
    }

    /// 每帧一次：收到的话进聊天栏，标题交给界面，输入框里要问服务端的候选去问。
    pub(crate) fn chat_frame(&mut self) {
        let Some(g) = self.gui.as_mut() else { return };
        let c = &mut self.camera;
        c.news();
        if g.chat.open.is_some() && c.ask(&mut crate::WorldEdit(&mut self.streamer, &self.lod)) {
            g.chat.refresh(&|before| crate::commands::hints(before, c));
        }
        let words = g.words();
        let tr = |key: &str, args: &[String]| crate::commands::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), args);
        for (s, color) in c.take_lines(&tr) {
            g.chat.add(s, color, c.game.ticks);
        }
        c.replica.chat.titles.drain(..).for_each(|t| g.titles.apply(t.shown(&tr)));
    }

    /// 权威一侧通知要开、要关的界面。
    pub(crate) fn take_opened(&mut self) {
        self.camera.take_out();
        if let Some((m, id, label)) = self.camera.open_here.take() {
            self.open_here(m, id, label);
        }
    }
}
