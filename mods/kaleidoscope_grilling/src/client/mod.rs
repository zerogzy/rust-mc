//! 画面这一侧：物品和方块怎么画、厨具架的两个界面、提示框里多的几行、麻了以后的准星。

mod draw;
mod look;
mod rack;
mod tips;

use kaleidoscope_cookery::hand::on;
use modapi::client::actions::ClientActionsRegistrar;
use modapi::client::client_frame::{ClientFrame, ClientFrameEvent};
use modapi::client::event::{ClientEvents, ClientTickPost, KeyPressedPre, KeyReleasedPre};
use modapi::client::gui_layer::{CROSSHAIR, GuiLayers, LayerAt};
use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use modapi::client::{ClientRegistrar, KeyMapping};
use modapi::command::Text;
use modapi::{DVec3, IVec3, ItemKey, MenuKey, Payload, Prio, Registrar};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::blocks::{K, kind};
use crate::kit::{msg, voice};
use crate::net::Ask;
use crate::rack::memory;

/// USB HID 用法码：Caps Lock。
const CAPS: i32 = 57;
/// 快捷键管多远的架子。
const REACH: i32 = 8;
/// 多远以内的烤架听得见。
const HEAR: f64 = 24.0;

#[derive(Default)]
pub struct App {
    /// 世界走到第几刻。
    now: u64,
    /// 第一人称，而且麻着。
    numb: bool,
    first_person: bool,
    /// 准星这一帧挪过。
    turned: bool,
    /// 界面里快捷键按着没有。
    held: bool,
    /// 右键打开的架子。
    panel: Option<rack::Panel>,
    /// 要找最近的架子；弹出来的界面看着哪一个，和里面的样子。
    find: bool,
    watch: Option<IVec3>,
    seen: Option<rack::Seen>,
    /// 点着、放着串的烤架，每刻看一次。
    look: bool,
    sizzling: Vec<DVec3>,
}

#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<App>>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, App> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 返回要不要弹出快捷界面（真）、说附近没有（假）。
    fn frame(&self, ev: &ClientFrame) -> Option<bool> {
        let mut a = self.lock();
        a.first_person = ev.first_person;
        let me = ev.level.player();
        if std::mem::take(&mut a.look) {
            // GrillBlockEntity.clientTick：滋滋响，响在架子面上
            let list = ev.level.block_entities(me.pos, HEAR, &|id| kind(id) == K::Grill && on(id, "lit"));
            a.sizzling = list.into_iter().filter(|b| ev.level.block_entity(b.0).is_some_and(|e| e.items.iter().any(Option::is_some))).map(|b| b.0.as_dvec3() + DVec3::new(0.5, 0.35, 0.5)).collect();
        }
        let near = |p: IVec3| (p - me.pos.floor().as_ivec3()).abs().max_element() <= REACH;
        let found = std::mem::take(&mut a.find).then(|| {
            // 正方体的角比边远
            let list = ev.level.block_entities(me.pos, REACH as f64 * 1.8, &|id| kind(id) == K::Rack);
            let best = list.into_iter().map(|b| b.0).filter(|&p| near(p)).min_by_key(|p| p.distance_squared(me.pos.floor().as_ivec3()));
            a.watch = best;
            best.is_some()
        });
        a.seen = a.watch.filter(|&p| near(p)).and_then(|pos| {
            let b = ev.level.block_entity(pos)?;
            let remembered = memory(me).0.get(ev.level.items().selected).copied().flatten().filter(|m| m.0 == pos.to_array()).map(|m| m.1 as usize);
            Some(rack::Seen { pos, items: b.items.clone(), remembered })
        });
        found
    }
}

pub fn register(r: &mut Registrar, ask: Payload<Ask>, menu: MenuKey, items: &[(&'static str, ItemKey)]) {
    let app = Shared::default();
    draw::register(r);
    let boards = r.ext::<kaleidoscope_cookery::client::Boards>().0.clone();
    kaleidoscope_cookery::client::draw::add_boards(r, &boards, crate::MOD.id, crate::RESOURCES);
    let me = app.clone();
    look::register(r, items, move |s| crate::rec::is_hot(s, me.lock().now));
    tips::register(r, &app);
    r.menu_screen(menu, MenuScreen::painted(Arc::new(rack::Painter(app.clone()))));

    let key = r.register_key_mapping(KeyMapping::new("key.kaleidoscope_grilling.rack_swap", CAPS, "kaleidoscope_grilling:kaleidoscope_grilling"));
    let (me, k) = (app.clone(), key.clone());
    r.on_client::<KeyPressedPre>(Prio::Normal, move |ev| {
        if k.matches(&ev.key) {
            me.lock().held = true;
        }
    });
    let (me, k) = (app.clone(), key.clone());
    r.on_client::<KeyReleasedPre>(Prio::Normal, move |ev| {
        if k.matches(&ev.key) {
            me.lock().held = false;
        }
    });
    let (me, to) = (app.clone(), ask.clone());
    r.on_mouse_pressed(move |ev, s| {
        rack::merge(&me, &to, ev, s);
        if !ev.is_cancelled() {
            rack::clicked(&me, &to, ev, s);
        }
    });

    let (me, k, out) = (app.clone(), key.clone(), r.client_actions());
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        let mut a = me.lock();
        let wanted = std::iter::from_fn(|| k.consume_click().then_some(())).count() > 0;
        if !t.in_world {
            *a = App::default();
            return;
        }
        a.look = true;
        for &at in &a.sizzling {
            out.hold_sound_at("block", voice!("grill_loop"), at, 0.65, 1.0);
        }
        if wanted && t.player.is_some_and(|p| !p.is_spectator()) {
            a.find = true;
        }
    });
    let (screens, actions, me) = (r.screens(), r.client_actions(), app.clone());
    r.on_client::<ClientFrameEvent>(Prio::Normal, move |ev| match me.frame(ev) {
        Some(true) => screens.open(Box::new(rack::Shortcut::new(me.clone(), ask.clone(), key.clone(), screens.clone()))),
        Some(false) => actions.overlay_message(Text::with(msg!("rack_not_found"), Vec::new())),
        None => {}
    });
    let numb = crate::effects::effect("numb");
    // 每帧记下几点了、麻没麻
    r.add_gui_layer(LayerAt::Below(CROSSHAIR), "kaleidoscope_grilling:clock", move |_, c| {
        let mut a = app.lock();
        a.now = c.player.level().map_or(a.now, |l| l.game_time());
        a.numb = a.first_person && numb.is_some_and(|e| c.player.has_effect(e));
    });
}
