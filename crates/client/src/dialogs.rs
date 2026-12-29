//! 对话框和窗口、权威一侧之间的来往（openspec 变更 commands-display design.md D5）。界面在 `gui/menu/dialog.rs`。

use crate::App;
use crate::gui::menu::Menu;
use sim::commands::dialog::Dialog;
use std::sync::Arc;

impl App {
    /// 每帧一次：打开、关掉命令要的对话框。`ticked` 是游戏走了一刻。
    pub(crate) fn dialogs(&mut self, ticked: bool) {
        let asked = std::mem::take(&mut self.camera.replica.dialogs.asked);
        if !self.in_world {
            return;
        }
        if let Some(m) = self.menu.as_mut().filter(|_| ticked) {
            m.library = self.camera.replica.dialogs.library.clone();
            m.tick();
        }
        for d in asked {
            match d {
                Some(d) => self.show_dialog(d),
                None => {
                    if let Some(m) = self.menu.as_mut() {
                        m.clear_dialog();
                        if m.closed() {
                            self.close_menu();
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn show_dialog(&mut self, d: Arc<Dialog>) {
        let Some(g) = self.gui.as_mut() else { return };
        let fresh = self.menu.is_none();
        let m = self.menu.get_or_insert_with(Menu::in_game);
        m.library = self.camera.replica.dialogs.library.clone();
        m.show_dialog(g, d);
        if fresh {
            self.camera.release_all();
            self.set_grab(false);
            self.center_mouse();
        }
        self.update_cursor();
    }

    /// 关掉菜单回游戏；底下还开着别的界面时鼠标归它。
    pub(crate) fn close_menu(&mut self) {
        self.menu = None;
        if self.gui.as_ref().is_some_and(|g| g.screen.is_none() && g.page.is_none() && g.chat.open.is_none() && g.death.is_none()) {
            self.set_grab(true);
            self.hold_pressed();
        }
        self.update_cursor();
    }

    /// 打开聊天框，先填上 `text`。
    pub(crate) fn open_chat(&mut self, text: &str) {
        let Some(g) = self.gui.as_mut() else { return };
        let c = &self.camera;
        g.chat.start(text, &|b| crate::commands::hints(b, c));
        self.chat_opened();
    }

    /// 按聊天键、指令键打开聊天框，有草稿就填回来。
    pub(crate) fn open_chat_by_key(&mut self, command: bool) {
        let Some(g) = self.gui.as_mut() else { return };
        let c = &self.camera;
        g.chat.start_by_key(command, &|b| crate::commands::hints(b, c));
        self.chat_opened();
    }

    fn chat_opened(&mut self) {
        self.camera.release_all();
        self.set_grab(false);
        self.update_cursor();
    }
}

/// 后处理效果（design.md D6）。
impl App {
    pub(crate) fn post_effects(&mut self) {
        let (Some(r), Some(jar)) = (self.renderer.as_mut(), self.gui.as_mut().and_then(|g| g.jar.as_mut())) else { return };
        let ids = if self.in_world { &self.camera.replica.display.effects[..] } else { &[] };
        if let Err(e) = r.set_post_effects(ids, self.options.blur as f32, &mut |name| jar.read(name).ok()) {
            eprintln!("后处理效果开不了：{e}");
        }
    }
}
