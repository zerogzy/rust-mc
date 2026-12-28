//! 画面和界面这一侧：摆着的东西怎么画、手上和身上怎么画、准星下的图、写字的界面、粒子、醉了镜头晃。

mod boxes;
mod draw;
mod hand;
mod hud;
mod particle;
mod text;
mod ui;

use modapi::client::client_frame::{ClientFrame, ClientFrameEvent, ComputeCameraAngles};
use modapi::client::event::{ClientEvents, ClientTickPost};
use modapi::client::geometry::SubmitCustomGeometry;
use modapi::client::gui_layer::{CROSSHAIR, GuiLayers, LayerAt};
use modapi::client::input::InteractionKeyMappingTriggered;
use modapi::client::screen::Screens;
use modapi::combat::Blocks;
use modapi::{DVec3, IVec3, ItemKey, Payload, Prio, Registrar};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::blocks::{K, kind};
use crate::decor::{Board, text_max};
use crate::net::{Ask, Tell};
use crate::shaker::Mix;
use crate::table::own;

/// 点在 [x, y, 宽, 高] 里。
fn inside([x, y, w, h]: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= x && at[0] < x + w && at[1] >= y && at[1] < y + h
}

/// 开着多久了（刻），摇晃的动作用。
fn clock() -> f32 {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    (START.elapsed().as_secs_f64() * 20.0 % 100_000.0) as f32
}

#[derive(Default)]
pub struct App {
    ask: Option<Payload<Ask>>,
    /// 准星指着哪一格；指着空气（没有方块也没有生物）没有。
    aimed: Option<IVec3>,
    air: bool,
    /// 指着的雪克杯里装着什么。
    mix: Option<Mix>,
    /// 坐着的人：脚在哪、身体朝哪。
    seated: Vec<(DVec3, f32)>,
}

#[derive(Clone)]
pub struct Shared {
    app: Arc<Mutex<App>>,
    inbox: Arc<Mutex<Vec<Tell>>>,
    screens: Screens,
}

impl Shared {
    pub fn new(r: &mut Registrar) -> Self {
        Self { app: Arc::default(), inbox: Arc::default(), screens: r.screens() }
    }

    fn lock(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 服务端说的，下一帧再看。
    pub fn tell(&self, t: Tell) {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner).push(t);
    }

    fn ask(&self, a: Ask) {
        if let Some(p) = &self.lock().ask {
            p.send_to_server(a);
        }
    }

    fn frame(&self, ev: &mut ClientFrame) {
        let state = |p: IVec3| ev.level.blocks().block(p.x, p.y, p.z);
        for Tell(at) in std::mem::take(&mut *self.inbox.lock().unwrap_or_else(PoisonError::into_inner)) {
            let at = IVec3::from(at);
            let b = ev.level.block_entity(at).and_then(|b| b.extra.get::<Board>()).cloned().unwrap_or_default();
            self.screens.open(Box::new(text::TextScreen::new(self.clone(), at, &b, text_max(state(at)))));
        }
        let mut a = self.lock();
        a.mix = a.aimed.filter(|p| kind(state(*p)) == K::Shaker).and_then(|p| ev.level.block_entity(p)?.extra.get::<Mix>().cloned());
        let me = ev.level.player();
        a.seated.clear();
        for p in std::iter::once(me).chain(ev.level.others().into_iter().map(|o| o.1)).filter(|p| p.riding) {
            a.seated.push((p.pos, p.y_body_rot_o + (p.y_body_rot - p.y_body_rot_o) * ev.partial_tick));
        }
    }
}

pub fn register(r: &mut Registrar, app: Shared, ask: Payload<Ask>, items: &[(&'static str, ItemKey)]) {
    app.lock().ask = Some(ask);
    draw::register(r, &app);
    draw::item_models(r, items);
    hand::register(r);
    particle::register(r);
    let me = app.clone();
    r.on_client::<ClientFrameEvent>(Prio::Normal, move |ev| me.frame(ev));
    let me = app.clone();
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        if !t.in_world {
            let mut a = me.lock();
            *a = App { ask: a.ask.take(), ..App::default() };
        }
    });
    let me = app.clone();
    r.on_client::<SubmitCustomGeometry>(Prio::Normal, move |ev| {
        let mut a = me.lock();
        a.aimed = ev.hit.map(|h| h.0);
        a.air = ev.hit.is_none() && ev.aimed == 0;
    });
    let me = app.clone();
    r.add_gui_layer(LayerAt::Above(CROSSHAIR), "kaleidoscope_tavern:shaker", move |g, c| hud::draw(g, c.player, c.partial_tick, me.lock().mix.as_ref()));
    // LeftClickEvent：潜行挥空（没指着东西），雪克杯里的全倒掉
    let me = app;
    r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, move |ev| {
        let full = ev.player.main_hand().is_some_and(|s| own(&s) == Some("shaker") && !Mix::of(&s).is_empty());
        if ev.attack && full && ev.player.is_shift_key_down() && me.lock().air {
            me.ask(Ask::Clear);
        }
    });
    // CameraEvent：微醺时镜头左右晃
    r.on_client::<ComputeCameraAngles>(Prio::Normal, |ev| {
        if crate::table::effect("slightly_tipsy").is_some_and(|e| ev.player.has_effect(e)) {
            let t = clock();
            ev.roll += (t / 19.0).sin() * 0.6 + (t / 13.0).cos() * 0.3 + (t / 9.0).sin() * 0.1;
        }
    });
}
