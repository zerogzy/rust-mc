//! F3 当修饰键，F3 + F4 切模式（原版 `KeyboardHandler.keyPress`、`GameModeSwitcherScreen`）。画面在 `gui/modes.rs`。

use crate::gui::menu::{Menu, Page};
use crate::gui::{chat::WHITE, modes};
use crate::options::{Act, Bind, bind_name};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

impl crate::App {
    /// F3 按下、松开，不管现在谁在用输入：松开时才开关调试画面，按着它用过别的键就不动。
    pub(crate) fn debug_key(&mut self, down: bool) {
        if !down
            && !std::mem::take(&mut self.debug_used)
            && self.in_world
            && let Some(g) = self.gui.as_mut()
        {
            g.f3.overlay = !g.f3.overlay;
        }
    }

    /// 按着 F3 按 F6：打开、关掉选 F3 里有哪些项的界面（`KeyboardHandler.handleDebugKeys`）。返回 true = 用掉了。
    pub(crate) fn debug_options(&mut self) -> bool {
        if !self.in_world || !self.pressed.contains(&self.options.bind(Act::Stats)) {
            return false;
        }
        match self.menu.as_ref().map(|m| m.page()) {
            Some(Page::Debug) => self.menu.as_mut().expect("刚看过").back(),
            None if !self.screen_open() && !self.panel_open && self.gui.as_ref().is_some_and(|g| g.chat.open.is_none()) => {
                self.pause();
                self.menu = Some(Menu::debug_options());
            }
            _ => return false,
        }
        self.debug_used = true;
        true
    }

    /// 世界里按了切模式的键：按着 F3 才算，要有 `gamemode` 命令的权限。
    pub(crate) fn open_modes(&mut self) {
        if !self.pressed.contains(&self.options.bind(Act::Stats)) {
            return;
        }
        self.debug_used = true;
        let Some(g) = self.gui.as_mut() else { return };
        g.modes = modes::Modes::open(&self.camera.game.player, self.camera.game.command_level());
        if g.modes.is_none() {
            let text = format!("§e§l{}§r {}", g.tr("debug.prefix"), g.tr("debug.gamemodes.error"));
            self.chat(text, WHITE);
            return;
        }
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    pub(crate) fn close_modes(&mut self) {
        if let Some(g) = self.gui.as_mut() {
            g.modes = None;
        }
        self.set_grab(true);
        self.hold_pressed();
        self.update_cursor();
    }

    /// 切模式界面的输入。返回 true = 用掉了。
    pub(crate) fn modes_input(&mut self, event: &WindowEvent) -> bool {
        let Some(g) = self.gui.as_mut().filter(|g| g.modes.is_some()) else { return false };
        match event {
            WindowEvent::CursorMoved { position, .. } => g.mouse = (position.x as f32 / g.scale as f32, position.y as f32 / g.scale as f32),
            WindowEvent::KeyboardInput { event: k, .. } => {
                if let PhysicalKey::Code(code) = k.physical_key {
                    self.modes_key(code, k.state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::Ime(_) => {}
            _ => return false,
        }
        true
    }

    /// 界面开着时按下、松开一个键。
    pub(crate) fn modes_key(&mut self, code: KeyCode, down: bool) {
        let b = Bind::Key(code);
        let Some(m) = self.gui.as_mut().and_then(|g| g.modes.as_mut()) else { return };
        if down && code == KeyCode::Escape {
            self.close_modes();
        } else if down && b == self.options.bind(Act::GameMode) {
            m.next();
        } else if !down && b == self.options.bind(Act::Stats) {
            let to = m.selected();
            self.close_modes();
            if to != self.camera.game.player.mode {
                self.say_line(&format!("/gamemode {}", modes::word(to)));
            }
        }
    }

    /// `--ui-test modes`：第 40 刻走真实按键的路按住 F3、按 F4；`modes:switch` 再按两次 F4、松开 F3，切成旁观。
    pub(crate) fn modes_play(&mut self) {
        let what = self.args.ui_test.as_deref();
        if !matches!(what, Some("modes" | "modes:switch")) || self.load_done.is_none() || self.debug_used || self.camera.game.ticks < 40 || self.shot_asked {
            return;
        }
        let switch = what == Some("modes:switch");
        if switch && self.modes_shot_ready() {
            return;
        }
        self.camera.game.player.previous_mode = None;
        let (f3, f4) = (self.options.bind(Act::Stats), self.options.bind(Act::GameMode));
        self.bind_event(f4, true, false);
        assert!(self.gui.as_ref().is_some_and(|g| g.modes.is_none()), "单按 F4 不该打开");
        self.pressed.insert(f3);
        self.debug_key(true);
        self.bind_event(f3, true, false);
        self.bind_event(f4, true, false);
        assert!(self.gui.as_ref().is_some_and(|g| g.modes.is_some()), "F3 + F4 应当打开");
        if switch {
            let (Bind::Key(f3k), Bind::Key(f4k)) = (f3, f4) else { return };
            while self.gui.as_ref().and_then(|g| g.modes.as_ref()).is_some_and(|m| m.selected() != sim::player::GameMode::Spectator) {
                self.modes_key(f4k, true);
            }
            self.pressed.remove(&f3);
            self.debug_key(false);
            self.modes_key(f3k, false);
            assert!(!self.gui.as_ref().is_some_and(|g| g.f3.overlay), "按着 F3 用过别的键，松开不开调试画面");
        }
    }

    /// `--ui-test modes:switch` 切成了旁观才截图；别的视图不等。
    pub(crate) fn modes_shot_ready(&self) -> bool {
        self.args.ui_test.as_deref() != Some("modes:switch") || self.camera.game.player.mode == sim::player::GameMode::Spectator
    }

    /// 提示里写的切模式的键名。
    pub(crate) fn modes_key_name(&self) -> String {
        let gui = self.gui.as_ref();
        bind_name(self.options.bind(Act::GameMode), &|k| gui.map_or(k.to_string(), |g| g.tr(k)))
    }
}
