//! 界面事件和模组界面接到 `App` 上（openspec 变更 mod-client-events，design.md D3）。状态机在 `screens.rs`，不碰窗口；
//! 这里从 `App` 的几个字段看出当前的内置界面、把窗口事件换成 [`Input`]、照 [`Ui`] 的要求关界面。

use crate::options::{Act, Bind, Options};
use crate::screens::{Input, Key};
use crate::{App, mouse_number, wheel};
use modapi::client::actions::ClientAction;
use modapi::client::event::{ClientBus, ClientTickPost, ClientTickPre, TickInfo};
use modapi::client::key::Mods;
use modapi::client::screen::InventoryKey;
use winit::event::{ElementState, Ime, WindowEvent};
use winit::keyboard::{KeyCode, NamedKey, PhysicalKey};

/// 一刻多长（秒）。
const TICK: f64 = 0.05;

/// 窗口事件换成界面输入；和界面没关系的是 None。`scale` 是界面缩放。
fn input_of<'a>(o: &crate::options::Options, scale: f32, event: &'a WindowEvent) -> Option<Input<'a>> {
    Some(match event {
        WindowEvent::CursorMoved { position, .. } => Input::Move(position.x as f32 / scale, position.y as f32 / scale),
        WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => Input::Down(mouse_number(*button)),
        WindowEvent::MouseInput { button, .. } => Input::Up(mouse_number(*button)),
        WindowEvent::MouseWheel { delta, .. } => Input::Wheel(wheel(o, delta) as f32),
        WindowEvent::KeyboardInput { event: k, .. } => {
            let PhysicalKey::Code(c) = k.physical_key else { return None };
            // 输入法正在处理的键不算
            if k.logical_key == NamedKey::Process {
                return None;
            }
            let code = crate::modkeys::hid_code(c);
            if k.state == ElementState::Pressed { Input::Key { code, text: k.text.as_deref(), repeat: k.repeat } } else { Input::KeyUp(code) }
        }
        WindowEvent::Ime(Ime::Commit(t)) => Input::Text(t),
        WindowEvent::Ime(Ime::Preedit(t, _)) => Input::Preedit(t),
        _ => return None,
    })
}

impl App {
    /// 最上面的内置界面，先后和 `window_event` 里问输入的先后一样。
    pub(crate) fn builtin_screen(&self) -> Option<Key> {
        let at = |p: glam::IVec3| (p.x as u32 as u64) << 40 ^ (p.y as u32 as u64) << 24 ^ p.z as u32 as u64;
        if let Some(m) = &self.menu {
            return Some(Key { id: m.page().id(), n: m.depth() as u64 });
        }
        let g = self.gui.as_ref()?;
        let one = |id| Some(Key { id, n: 0 });
        if g.death.is_some() {
            one("minecraft:death")
        } else if g.modes.is_some() {
            one("minecraft:gamemode_switcher")
        } else if g.chat.open.is_some() {
            one("minecraft:chat")
        } else if g.sign.is_some() {
            one("minecraft:sign")
        } else if self.camera.game.sleep.is_some() && self.in_world {
            one("minecraft:in_bed_chat")
        } else if let Some(p) = &g.page {
            use crate::page::Page::*;
            one(match p {
                Home(_) => "rust_mc:home",
                Manual(_) => "rust_mc:manual",
                Survey(_) => "rust_mc:survey",
                Projector(_) => "rust_mc:projector",
            })
        } else if let Some(s) = &g.screen {
            Some(Key { id: "minecraft:container", n: s.menu.map_or(0, |m| if let sim::uses::Menu::Entity(id, _) = m { (id as u64) << 1 | 1 } else { at(m.pos()) | 1 }) })
        } else {
            None
        }
    }

    /// 现在用的事件总线：在世界里是世界的，标题画面是启动时装好的那份。
    pub(crate) fn live_hooks(&self) -> std::sync::Arc<sim::hooks::Hooks> {
        if self.in_world { self.camera.game.lv.hooks.clone() } else { crate::hooks::shared() }
    }

    /// 有没有哪个界面开着（内置的或者模组的）。
    pub(crate) fn any_screen(&self) -> bool {
        self.ui.modal() || self.builtin_screen().is_some()
    }

    /// 当前内置界面的输入框正在打字。
    fn typing(&self) -> bool {
        if let Some(m) = &self.menu {
            return m.typing() || m.capturing();
        }
        let Some(g) = &self.gui else { return false };
        g.chat.open.is_some()
            || g.sign.is_some()
            || g.page.as_ref().is_some_and(|p| p.typing().is_some())
            || g.screen.as_ref().is_some_and(|s| s.typing().is_some() || crate::gui::overlay::field(modapi::client::ClientContent::of(&self.camera.game.lv.hooks)).is_some())
    }

    /// 按着的修饰键。
    pub(crate) fn mods(&self) -> Mods {
        Mods { shift: self.shift, ctrl: self.ctrl, alt: self.alt }
    }

    /// 界面换了就发事件，照排着队的命令打开、关闭。每次输入之后、每帧开头调。
    pub(crate) fn ui_sync(&mut self) {
        let hooks = self.live_hooks();
        let bus = ClientBus::of(&hooks);
        let was = self.ui.modal();
        // 取消打开时关掉一个又露出一个，最多来回几次
        for _ in 0..4 {
            let now = self.builtin_screen();
            let Some(g) = self.gui.as_mut() else { return };
            let Some(k) = self.ui.sync(bus, g, now) else { break };
            self.close_builtin(k);
            if self.builtin_screen() == now {
                self.ui.accept(now);
            }
        }
        if std::mem::take(&mut self.ui.side_panel) && self.in_world && self.builtin_screen().is_none() {
            self.open_side_panel();
        }
        for _ in 0..std::mem::take(&mut self.ui.clicks) + bus.screens().take_sounds() {
            self.fx.sounds.click();
        }
        for a in bus.take_actions() {
            self.client_action(a);
        }
        if let Some(t) = bus.screens().take_clipboard()
            && let Some(s) = self.egui_state.as_mut()
        {
            s.set_clipboard_text(t);
        }
        if was != self.ui.modal() {
            if self.ui.modal() {
                self.camera.release_all();
                self.set_grab(false);
                if self.in_world && self.builtin_screen().is_none() {
                    self.center_mouse();
                }
            } else if self.in_world && self.builtin_screen().is_none() {
                self.set_grab(true);
                self.hold_pressed();
            }
            self.update_cursor();
        } else if was && self.grabbed {
            // 模组界面开着时下面的内置界面自己关了，会把鼠标抓走
            self.camera.release_all();
            self.set_grab(false);
        }
    }

    /// 关掉一个内置界面：菜单退一页，别的走各自的关法。
    fn close_builtin(&mut self, k: Key) {
        if let Some(m) = self.menu.as_mut() {
            if m.depth() > 1 {
                m.back();
            } else if self.in_world {
                self.menu = None;
                self.set_grab(true);
                self.hold_pressed();
            }
            return;
        }
        match k.id {
            "minecraft:chat" => {
                if let Some(g) = self.gui.as_mut() {
                    g.chat.interrupt();
                }
                self.set_grab(true);
                self.hold_pressed();
                self.update_cursor();
            }
            "minecraft:gamemode_switcher" => self.close_modes(),
            "minecraft:sign" => self.close_sign(),
            "minecraft:container" => self.close_screen(),
            "minecraft:death" | "minecraft:in_bed_chat" => {} // 关不掉
            _ => {
                self.close_page();
                self.set_grab(true);
                self.hold_pressed();
            }
        }
    }

    /// 模组要客户端当场做的一件（effortless-mod）。
    fn client_action(&mut self, a: ClientAction) {
        let words = |g: &crate::gui::Gui, t: &modapi::Text| {
            let text = t.render(&|k: &str, args: &[String]| g.fill(k, &args.iter().map(String::as_str).collect::<Vec<_>>()));
            (text, 0xFF00_0000 | t.outer_color().unwrap_or(0xFF_FFFF))
        };
        match a {
            ClientAction::Chat(t) => {
                let now = self.camera.game.ticks;
                if let Some(g) = self.gui.as_mut() {
                    let (text, color) = words(g, &t);
                    g.chat.add(text, color, now);
                }
            }
            ClientAction::Overlay(t) => {
                if let Some(g) = self.gui.as_mut() {
                    let text = words(g, &t).0;
                    let ticks = if text.is_empty() { 0 } else { 60 };
                    g.message = (text, ticks);
                }
            }
            ClientAction::Sound { category, name, pos, volume, pitch } => match crate::options::SOUND_CATEGORIES.iter().position(|c| *c == category) {
                Some(c) => self.fx.sounds.play(c, &name, pos.map(|p| p.as_vec3()), volume, pitch),
                None => world::log::warn(format!("没有声音类别 {category}，不放 {name}")),
            },
            ClientAction::HoldSound { category, name, pos, volume, pitch } => match crate::options::SOUND_CATEGORIES.iter().position(|c| *c == category) {
                Some(c) => {
                    // 编号避开引擎自己的（蜜蜂那几个是小数字）
                    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
                    let key = BuildHasherDefault::<DefaultHasher>::default().hash_one((&name, pos.map(|p| p.to_array().map(f64::to_bits)))) | 1 << 63;
                    self.fx.sounds.hold(key, c, &name, pos.map(|p| p.as_vec3()), volume, pitch);
                }
                None => world::log::warn(format!("没有声音类别 {category}，不放 {name}")),
            },
            ClientAction::Particle { id, pos, vel } => {
                let c = sim::particle::ParticleCmd { particle: id, color: None, scale: 1.0, thing: None, pos, count: 0, dist: vel, speed: 1.0 };
                let p = &self.camera.game.player;
                let eye = p.pos + glam::DVec3::Y * p.eye_height_target() as f64;
                self.fx.world.put_particles(&c, eye);
            }
            ClientAction::Stream(s) => self.fx.streams.run(s, &self.fx.sounds),
            ClientAction::Swing => self.camera.hands.swing.start(),
        }
    }

    /// 界面输入：先发之前的事件，再给模组界面或内置界面，最后发之后的事件。返回真 = 用掉了，不再往下走。
    pub(crate) fn ui_input(&mut self, event: &WindowEvent, builtin: impl FnOnce(&mut Self) -> bool) -> bool {
        // 没有界面开着：先对一遍（这次输入可能就是打开界面的，之后再对）
        let scale = self.gui.as_ref().map_or(1.0, |g| g.scale as f32);
        let Some(input) = input_of(&self.options, scale, event).filter(|_| self.any_screen()) else {
            if self.ui.modal() && matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)) {
                return true;
            }
            return builtin(self);
        };
        self.ui_sync();
        let hooks = self.live_hooks();
        let bus = ClientBus::of(&hooks);
        if let Input::Key { .. } = input {
            crate::modkeys::sync(&self.options, modapi::client::ClientContent::of(&hooks));
        }
        let (mods, typing) = (self.mods(), self.typing());
        // 剪贴板只在模组界面里、正在打字时按 Ctrl+V 才读（25 是 V 的键码）
        if (self.ui.modal() || typing) && mods.ctrl && matches!(input, Input::Key { code: 25, .. }) {
            self.ui.clipboard = self.egui_state.as_mut().and_then(|s| s.clipboard_text());
        }
        self.ui.inventory_key = match event {
            WindowEvent::KeyboardInput { event: k, .. } if self.ui.modal() => match k.physical_key {
                PhysicalKey::Code(c) => inventory_key(&self.options, c),
                _ => None,
            },
            _ => None,
        };
        let Some(g) = self.gui.as_mut() else { return builtin(self) };
        if self.ui.pre(bus, g, &input, mods, typing) {
            self.ui_sync();
            self.update_cursor();
            return true;
        }
        g.wheel_used = false;
        let before = self.builtin_screen();
        let on_widget = match (&self.menu, &self.gui) {
            (Some(m), Some(g)) => m.pointing(g),
            _ => true,
        };
        let used = builtin(self);
        let wheel_used = self.gui.as_ref().is_some_and(|g| g.wheel_used);
        let handled = crate::screens::builtin_handled(&input, on_widget, wheel_used, typing, self.builtin_screen() != before);
        if let Some(g) = self.gui.as_ref() {
            self.ui.post(bus, g, &input, mods, handled);
        }
        self.ui_sync();
        used
    }

    /// 每帧调：标题画面和暂停时世界不走刻，客户端每刻事件在这里发；模组界面的每刻也在这里（世界走着时一样）。
    pub(crate) fn ui_ticks(&mut self, dt: f64) {
        self.ui_acc = (self.ui_acc + dt).min(TICK * 10.0);
        let paused = self.in_world && self.frozen();
        while self.ui_acc >= TICK {
            self.ui_acc -= TICK;
            if !self.in_world || paused {
                let hooks = self.live_hooks();
                idle_tick(ClientBus::of(&hooks), self.in_world.then(|| (&self.camera.game.player, &self.camera.game.inv)), &mut self.ui);
            } else {
                self.ui.tick();
            }
        }
    }

    /// `--ui-test <页名>`、`in:<页名>` 配 `--out`：那一页显示以后截一张图（世界停着、标题画面都不走刻，不能照刻数截）。
    pub(crate) fn page_shot(&mut self) {
        let Some(mode) = self.args.ui_test.as_deref().filter(|_| self.args.out.is_some() && !self.shot_asked) else { return };
        let in_world = mode.strip_prefix("in:");
        let Some(page) = crate::gui::menu::Page::parse(in_world.unwrap_or(mode)) else { return };
        let shown = self.renderer.is_some() && !self.ui.modal() && self.menu.as_ref().is_some_and(|m| m.page() == page);
        self.page_frames = if shown { self.page_frames + 1 } else { 0 };
        if page_shot_due(self.page_frames, in_world.is_some(), self.load_done.is_some())
            && let Some(r) = self.renderer.as_mut()
        {
            self.shot_asked = true;
            r.want_shot();
        }
    }

    /// 世界是不是停着（菜单开着，或者模组界面要暂停）。
    pub(crate) fn frozen(&self) -> bool {
        // 服务器的世界不等人；对局域网开放着的也不停（`Minecraft.isPaused` 看 `isPublished`）
        let theirs = self.camera.remote() && self.camera.local.beside.is_none();
        // 加载画面不停世界（`LevelLoadingScreen.isPauseScreen`）
        self.loading.is_none() && !(self.in_world && (theirs || self.camera.game.lan.port().is_some())) && (self.menu.is_some() || self.ui.pauses())
    }
}

/// 菜单页该不该截图了：这一页连着画了 30 帧，在世界里打开的还要世界加载完。
fn page_shot_due(frames: u32, in_world: bool, loaded: bool) -> bool {
    frames >= 30 && (!in_world || loaded)
}

#[cfg(test)]
mod tests {
    use super::page_shot_due;

    #[test]
    fn page_shot_waits_for_page_and_world() {
        assert!(!page_shot_due(0, false, false) && !page_shot_due(29, false, false));
        assert!(page_shot_due(30, false, false), "标题画面上不用等世界");
        assert!(!page_shot_due(500, true, false), "世界没加载完不截");
        assert!(page_shot_due(30, true, true));
    }
}

/// 这个键现在绑着物品栏界面里管用的哪个原版动作。
pub(crate) fn inventory_key(o: &Options, code: KeyCode) -> Option<InventoryKey> {
    o.acts(Bind::Key(code)).into_iter().find_map(|a| match a {
        Act::Inventory => Some(InventoryKey::Inventory),
        Act::Drop => Some(InventoryKey::Drop),
        Act::SwapHands => Some(InventoryKey::SwapOffhand),
        a => a.hotbar().map(InventoryKey::Hotbar),
    })
}

/// 世界不走刻时的一个客户端刻：之前、模组界面的每刻、之后。`player` 有 = 暂停，没有 = 标题画面。
pub(crate) fn idle_tick(bus: &ClientBus, player: Option<(&sim::player::Player, &crate::inventory::Inventory)>, ui: &mut crate::screens::Ui) {
    let p = player.map(|(p, inv)| crate::modclient::ClientPlayer::new(p, inv));
    let mut ev = TickInfo { in_world: p.is_some(), paused: p.is_some(), player: p.as_ref().map(|p| p as _), ..Default::default() };
    bus.fire::<ClientTickPre>(&mut ev);
    ui.tick();
    bus.fire::<ClientTickPost>(&mut ev);
}
