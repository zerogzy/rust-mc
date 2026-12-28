//! 画面这一侧：摆着的东西怎么画、物品的样子、准星下的提示、粒子；潜行挥便当袋、挥包子告诉服务端。

mod boxes;
pub mod draw;
mod hud;
mod look;
mod particle;

use modapi::client::client_frame::{ClientFrame, ClientFrameEvent, ComputeCameraAngles};
use modapi::client::event::{ClientEvents, ClientTickPost};
use modapi::client::geometry::SubmitCustomGeometry;
use modapi::client::gui_layer::{CROSSHAIR, GuiLayers, LayerAt};
use modapi::client::input::InteractionKeyMappingTriggered;
use modapi::client::render::RenderRegistrar;
use modapi::combat::Blocks;
use modapi::{DVec3, IVec3, ItemKey, Mat4, Payload, Prio, Registrar};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::blocks::{K, kind};
use crate::hand::hot_at;
use crate::net::Ask;

#[derive(Default)]
pub struct App {
    /// 准星指着哪一格；指着空气（没有方块也没有生物）没有。
    aimed: Option<IVec3>,
    air: bool,
    tip: hud::Tip,
    /// 有人坐在里面的垃圾桶，和坐着的人脚在哪。
    hidden: Vec<IVec3>,
    sitting: Vec<DVec3>,
    /// 自己坐在垃圾桶里；是不是第一人称。
    inside: bool,
    first_person: bool,
}

#[derive(Clone, Default)]
pub struct Shared {
    app: Arc<Mutex<App>>,
    /// 砧板上的模型，烧烤也往里加。
    pub boards: draw::Boards,
}

/// 留给烧烤的那一份（`Registrar::ext`）。
#[derive(Default)]
pub struct Boards(pub draw::Boards);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn frame(&self, ev: &mut ClientFrame) {
        let state = |p: IVec3| ev.level.blocks().block(p.x, p.y, p.z);
        let mut a = self.lock();
        a.tip = match a.aimed.and_then(|p| Some((p, ev.level.block_entity(p)?))) {
            Some((p, b)) => hud::tip(state(p), b, hot_at(state(p - IVec3::Y))),
            None => hud::Tip::None,
        };
        // SitEntity 类型 1：坐在垃圾桶里
        let can = |at: DVec3| [0.0, 0.5].into_iter().map(|d| (at + DVec3::Y * d).floor().as_ivec3()).find(|&p| kind(state(p)) == K::Trash);
        let me = ev.level.player();
        a.inside = me.riding && can(me.pos).is_some();
        a.first_person = ev.first_person;
        (a.hidden, a.sitting) = std::iter::once(me).chain(ev.level.others().into_iter().map(|o| o.1)).filter(|p| p.riding).filter_map(|p| Some((can(p.pos)?, p.pos))).unzip();
    }
}

pub fn register(r: &mut Registrar, ask: Payload<Ask>, items: &[(&'static str, ItemKey)]) {
    let app = Shared::default();
    r.ext::<Boards>().0 = app.boards.clone();
    draw::register(r, &app);
    look::register(r, items);
    particle::register(r);
    let me = app.clone();
    r.on_client::<ClientFrameEvent>(Prio::Normal, move |ev| me.frame(ev));
    let me = app.clone();
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        if !t.in_world {
            *me.lock() = App::default();
        }
    });
    let me = app.clone();
    r.on_client::<SubmitCustomGeometry>(Prio::Normal, move |ev| {
        let mut a = me.lock();
        a.aimed = ev.hit.map(|h| h.0);
        a.air = ev.hit.is_none() && ev.aimed == 0;
    });
    let me = app.clone();
    r.add_gui_layer(LayerAt::Above(CROSSHAIR), "kaleidoscope_cookery:tips", move |g, c| {
        let a = me.lock();
        hud::draw(g, c.player, &a.tip, a.inside, a.first_person);
    });
    // CameraEvent：坐在垃圾桶里平视
    let me = app.clone();
    r.on_client::<ComputeCameraAngles>(Prio::Normal, move |ev| {
        if ev.first_person && me.lock().inside {
            ev.pitch = 0.0;
        }
    });
    // PlayerRenderEvent：坐在垃圾桶里的人不画
    let me = app.clone();
    r.on_humanoid_setup_anim(move |p, s| {
        let at = s.player.position().0;
        if me.lock().sitting.iter().any(|q| q.distance_squared(at) < 0.01) {
            p.root = Mat4::from_scale(modapi::Vec3::ZERO);
        }
    });
    let me = app.clone();
    r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, move |ev| {
        if !ev.attack || !ev.player.is_shift_key_down() {
            return;
        }
        match ev.player.main_hand().map(|s| s.name()) {
            Some("kaleidoscope_cookery:transmutation_lunch_bag") => ask.send_to_server(Ask::Empty),
            Some("kaleidoscope_cookery:baozi") if me.lock().air => ask.send_to_server(Ask::Throw),
            _ => {}
        }
    });
}
