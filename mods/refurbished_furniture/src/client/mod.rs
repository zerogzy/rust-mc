//! 画面和界面这一侧：机器的面板、整页的界面、拿扳手看到的电线、家具上画的东西、一直响的声音、配方页。

pub mod computer;
pub mod draw;
pub mod note;
pub mod paddle;
pub mod page;
pub mod panel;
pub mod particle;
pub mod recipes;
pub mod rig;
pub mod ui;
pub mod wires;

use modapi::client::actions::{ClientActions, ClientActionsRegistrar};
use modapi::client::baked::BakedRegistrar;
use modapi::client::client_frame::{ClientFrame, ClientFrameEvent};
use modapi::client::event::{
    CharTypedPre, ClientEvents, ClientTickPost, KeyPressedPre, KeyReleasedPre, MouseDraggedPre, MousePressedPre, MouseReleasedPre, MouseScrolledPre, UiTest,
};
use modapi::client::geometry::SubmitCustomGeometry;
use modapi::client::gui_layer::{GuiLayers, LayerAt};
use modapi::client::input::InteractionKeyMappingTriggered;
use modapi::client::recipe_view::RecipeViewRegistrar;
use modapi::client::screen::Screens;
use modapi::{IVec3, Payload, Prio, Registrar};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::home::*;
use crate::net::{Ask, Tell};
use crate::power::Homes;
use computer::Device;
use page::PageScreen;
use panel::{Act, Panel, eats};
use particle::Kinds;
use rig::SharedRig;
use ui::{Canvas, Pen, Tex};
use wires::{Click, Seen, View, Walls, Wire};

/// `textures/gui/` 下的一张图和它的尺寸。
macro_rules! gui_tex {
    ($name:literal, $w:literal, $h:literal) => {
        $crate::client::ui::Tex(concat!("refurbished_furniture:textures/gui/", $name, ".png"), $w, $h)
    };
}
pub(crate) use gui_tex;

/// 点在 [x, y, 宽, 高] 里。
pub fn inside([x, y, w, h]: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= x && at[0] < x + w && at[1] >= y && at[1] < y + h
}

/// 10×10 的小图标。
pub fn icon(cv: &mut Canvas, x: f32, y: f32, [u, v]: [f32; 2]) {
    const ICONS: Tex = gui_tex!("icons", 64, 64);
    cv.blit(ICONS, x, y, 10.0, 10.0, u, v, 0xFFFF_FFFF);
}

/// 开着多久了，动画和闪烁用。
pub fn millis() -> u64 {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64
}

/// 走到一台电脑跟前多近才接着用它。
const COMPUTER: f64 = 8.0;

pub struct App {
    pub ask: Option<Payload<Ask>>,
    pub actions: ClientActions,
    /// 开着的机器界面。
    pub panel: Option<Panel>,
    pub shift: bool,
    /// 开着的电脑、连着的电器；停电、拆了、走远了。
    pub computer: Option<IVec3>,
    pub computer_gone: bool,
    pub devices: Vec<Device>,
    /// 一天里的第几刻。
    pub day_time: u64,
    pub view: View,
    /// 准星指着哪一格。
    aimed: Option<IVec3>,
    /// 截图自测：第几次每帧开始、过几秒对着面前的东西按右键、点开电脑里的第几个程序。
    since: Option<Instant>,
    press: bool,
    /// 截图自测：手里换到快捷栏第几格（拿着哪格归客户端管，服务端改了会被盖掉）。
    slot: Option<usize>,
    pub program: Option<usize>,
}

#[derive(Clone)]
pub struct Shared {
    app: Arc<Mutex<App>>,
    inbox: Arc<Mutex<Vec<Tell>>>,
    screens: Screens,
    rig: SharedRig,
}

impl Shared {
    pub fn new(r: &mut Registrar) -> Self {
        let app = App {
            ask: None,
            actions: r.client_actions(),
            panel: None,
            shift: false,
            computer: None,
            computer_gone: false,
            devices: Vec::new(),
            day_time: 0,
            view: View::default(),
            aimed: None,
            since: None,
            press: false,
            slot: None,
            program: None,
        };
        Self { app: Arc::new(Mutex::new(app)), inbox: Arc::default(), screens: r.screens(), rig: SharedRig::default() }
    }

    pub fn lock(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 服务端说的，下一帧再看。
    pub fn tell(&self, t: Tell) {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner).push(t);
    }

    fn hear(&self, t: Tell) {
        match t {
            Tell::Open { page, pos } => self.screens.open(Box::new(PageScreen::new(self.clone(), self.screens.clone(), page, pos.into()))),
            Tell::Boxes(l) => {
                if let Some(p) = &mut self.lock().panel {
                    p.boxes(l);
                }
            }
            Tell::Mailed(r) => {
                if let Some(p) = &mut self.lock().panel {
                    p.answer(r);
                }
            }
            Tell::Near(l) => {
                if let Some(p) = &mut self.lock().panel {
                    p.near(l);
                }
            }
        }
    }

    fn frame(&self, ev: &mut ClientFrame) {
        let told = std::mem::take(&mut *self.inbox.lock().unwrap_or_else(PoisonError::into_inner));
        told.into_iter().for_each(|t| self.hear(t));
        let mut a = self.lock();
        let a = &mut *a;
        let p = ev.level.player();
        let (eye, look, reach) = (ev.eye, p.look_vector().as_dvec3(), p.block_range());
        let held = ev.level.items().selected_stack().is_some_and(|s| is_own(&s, "wrench"));
        if held {
            a.view.held = true;
            if a.view.aim(&*ev.level, eye, look, reach) {
                a.actions.play_sound("player", format!("{NS}item.wrench.hover_link"), None, 1.0, 1.0);
            }
        } else {
            a.view.plain(&*ev.level, a.aimed);
        }
        if let Some(c) = a.computer {
            let on = Some(state(&*ev.level, c)).is_some_and(|s| kind(s) == K::Computer && on(s, "powered"));
            a.computer_gone = !on || eye.distance_squared(c.as_dvec3() + CENTER) > COMPUTER * COMPUTER;
            let seen = Seen::around(&*ev.level, c.as_dvec3() + CENTER);
            a.devices = seen.devices(c).into_iter().filter_map(|p| device(&*ev.level, p)).collect();
        }
        if let Some(slot) = a.slot.take() {
            ev.level.select_slot(slot);
        }
        // 截图自测：东西摆好、同步过来以后按一下右键
        if a.press && a.since.is_some_and(|t| t.elapsed().as_secs_f64() > 3.0) {
            a.press = false;
            ev.level.press_use();
        }
    }

    pub fn register(&self, r: &mut Registrar, ask: Payload<Ask>, kinds: Kinds) {
        self.lock().ask = Some(ask.clone());
        draw::register(r, &self.rig);
        self.world(r, kinds, ask.clone());
        self.input(r);
        for i in 0..recipes::PAGES {
            r.register_recipe_category(move || recipes::all().swap_remove(i));
        }
        let me = self.clone();
        r.on_client::<UiTest>(Prio::Normal, move |ev| {
            if ev.mod_id == crate::MOD.id {
                let mut a = me.lock();
                a.since = Some(Instant::now());
                a.press = ev.what.starts_with("use=");
                a.slot = Some(crate::views::slot(ev.what));
                crate::views::ON.store(true, std::sync::atomic::Ordering::Relaxed);
                a.program = ev.what.strip_prefix("computer=").and_then(|n| n.parse().ok());
                ask.send_to_server(Ask::Test(ev.what.to_owned()));
            }
        });
    }

    /// 每帧、每刻、世界里画的、准星下面的字、拿扳手点。
    fn world(&self, r: &mut Registrar, kinds: Kinds, ask: Payload<Ask>) {
        let me = self.clone();
        r.on_client::<ClientFrameEvent>(Prio::Normal, move |ev| {
            me.frame(ev);
            let out = me.lock().actions.clone();
            // 卡了一下就少走几刻，动画不用追
            for _ in 0..ev.ticks.len().min(4) {
                me.rig.lock().tick(&*ev.level, ev.eye, kinds, &out);
            }
        });
        let me = self.clone();
        r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
            let mut a = me.lock();
            if let Some(l) = t.player.and_then(|p| p.level()) {
                a.day_time = l.day_time().rem_euclid(24000.0) as u64;
            }
            if !t.in_world {
                (a.view, a.aimed) = (View::default(), None);
                me.rig.lock().quiet();
            } else if !t.paused {
                me.rig.lock().hold(&a.actions);
            }
        });
        let walls = Walls { inside: r.register_world_texture(&format!("{NS}misc/powerable_area")), outside: r.register_world_texture(&format!("{NS}misc/unpowerable_area")) };
        let me = self.clone();
        r.on_client::<SubmitCustomGeometry>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            a.aimed = ev.hit.map(|h| h.0);
            if a.view.held {
                let eye = ev.player.old_pos.lerp(ev.player.pos, ev.partial_tick as f64) + modapi::DVec3::Y * ev.player.eye_height_target() as f64;
                wires::emit(ev.graphics, &walls, &a.view, ev.camera, eye, ev.player.look_vector().as_dvec3(), millis() as f64 / 1000.0);
            }
        });
        let me = self.clone();
        r.add_gui_layer(LayerAt::Above(modapi::client::gui_layer::CROSSHAIR), "refurbished_furniture:hints", move |g, _| {
            let a = me.lock();
            if let Some(h) = &a.view.hint {
                let pen = Pen::new(g);
                let (gui, mut cv) = pen.split((0.0, 0.0), false, false);
                wires::hud(&gui, &mut cv, h);
            }
        });
        let me = self.clone();
        r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            if !a.view.held {
                return;
            }
            let pos = |p: IVec3| p.to_array();
            match (ev.attack, a.view.wire) {
                (true, Some(Wire::Link(p, q))) => {
                    ask.send_to_server(Ask::Unlink { a: pos(p), b: pos(q) });
                    a.view.wire = None;
                }
                (false, Some(Wire::Node(_))) => {
                    let chain = ev.player.is_shift_key_down();
                    match a.view.click(chain) {
                        Click::Nothing => {}
                        Click::Picked(_) => a.actions.play_sound("player", format!("{NS}item.wrench.selected_node"), None, 1.0, 1.0),
                        Click::Linked(from, to) => ask.send_to_server(Ask::Link { from: pos(from), to: pos(to), chain }),
                    }
                }
                _ => return,
            }
            a.actions.swing();
            ev.cancel();
        });
    }

    /// 机器界面开着时的鼠标、键盘：点在自己控件上的、正在打字的才拿走。
    fn input(&self, r: &mut Registrar) {
        const HERE: &str = "minecraft:container";
        let me = self.clone();
        r.on_client::<MousePressedPre>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            let Some(p) = a.panel.as_mut().filter(|_| ev.screen.id == HERE && ev.button == modapi::client::MOUSE_LEFT) else { return };
            let at = [ev.x as f32 - p.at[0], ev.y as f32 - p.at[1]];
            if p.wants(at) {
                p.acts.push(Act::Click(at, ev.shift));
                me.screens.play_down_sound();
                ev.cancel();
            } else {
                p.blur();
            }
        });
        let me = self.clone();
        r.on_client::<MouseDraggedPre>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            if let Some(p) = a.panel.as_mut().filter(|p| ev.screen.id == HERE && p.dragging()) {
                p.acts.push(Act::Drag(ev.y as f32 - p.at[1]));
                ev.cancel();
            }
        });
        let me = self.clone();
        r.on_client::<MouseReleasedPre>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            if let Some(p) = a.panel.as_mut().filter(|p| ev.screen.id == HERE && p.dragging()) {
                p.acts.push(Act::Release);
                ev.cancel();
            }
        });
        let me = self.clone();
        r.on_client::<MouseScrolledPre>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            if let Some(p) = a.panel.as_mut().filter(|_| ev.screen.id == HERE) {
                p.acts.push(Act::Wheel(ev.scroll_y as f32));
            }
        });
        let me = self.clone();
        r.on_client::<KeyPressedPre>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            if matches!(ev.key.key, 225 | 229) {
                a.shift = true;
            }
            if let Some(p) = a.panel.as_mut().filter(|p| ev.screen.id == HERE && p.is_typing())
                && eats(&ev.key)
            {
                p.acts.push(Act::Key(ev.key, ev.clipboard.map(str::to_owned)));
                ev.cancel();
            }
        });
        let me = self.clone();
        r.on_client::<KeyReleasedPre>(Prio::Normal, move |ev| {
            if matches!(ev.key.key, 225 | 229) {
                me.lock().shift = false;
            }
        });
        let me = self.clone();
        r.on_client::<CharTypedPre>(Prio::Normal, move |ev| {
            let mut a = me.lock();
            if let Some(p) = a.panel.as_mut().filter(|p| ev.screen.id == HERE && p.is_typing()) {
                p.acts.push(Act::Text(ev.ch));
                ev.cancel();
            }
        });
    }
}

/// 画面上这一格的方块状态。
fn state(level: &dyn modapi::client::client_frame::FrameAccess, p: IVec3) -> modapi::BlockId {
    use modapi::combat::Blocks;
    level.blocks().block(p.x, p.y, p.z)
}

/// “智能家居”里列出来的一样电器。
fn device(level: &dyn modapi::client::client_frame::FrameAccess, p: IVec3) -> Option<Device> {
    let b = level.block_entity(p)?;
    let h = b.extra.get::<Home>()?;
    let key = match kind(state(level, p)) {
        K::Freezer => "freezer",
        K::Microwave => "microwave",
        K::Recycle => "recycle_bin",
        K::Stove => "stove",
        K::Switch => "lightswitch",
        _ => return None,
    };
    let name = if b.title != 0 { modapi::building::sim::item::title_text(b.title).to_string() } else { h.name.clone() };
    Some(Device { pos: p, name, key, on: h.enabled })
}
