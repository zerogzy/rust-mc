//! 把 [`Guns`] 接到引擎上：按键、每帧和每刻、镜头、画面、身上背着的枪、弹药数、两个界面。
//!
//! 服务端发来的先进收件箱：单人时 [`FrameAccess::send_now`](modapi::client::client_frame::FrameAccess::send_now)
//! 当场就送回来，那时 [`Guns`] 正被占着。

use super::look::Paint;
use super::ui::{self, Snap};
use super::view::{self, Cam};
use super::{Guns, Link, Press};
use crate::act::{is_gun, off_ok};
use crate::bench::stands;
use crate::data::full;
use crate::net::{Ask, Tell};
use crate::views::{self, Later};
use modapi::building::sim::collide::pick_block;
use modapi::client::actions::{ClientActions, ClientActionsRegistrar};
use modapi::client::client_frame::{
    CalculatePlayerTurn, ClientFrame, ClientFrameEvent, ComputeCameraAngles, HotbarInput, HotbarTriggered, ModifyFinalFov, RenderCrosshair,
};
use modapi::client::event::{ClientEvents, ClientTickPost, GuiLayerPre};
use modapi::client::gui_layer::{GuiLayers, HOTBAR, LayerAt};
use modapi::client::input::InteractionKeyMappingTriggered;
use modapi::client::item_decoration::ItemDecorationRegistrar;
use modapi::client::key::KeyConflictContext;
use modapi::client::models::{ItemRenderer, ModelCanvas, ModelLayer, ModelRegistrar, Models, RenderModels};
use modapi::client::recipe_view::RecipeViewRegistrar;
use modapi::client::render::{HumanoidPose, ItemDisplayContext, Light, PartPose, RenderRegistrar};
use modapi::client::screen::Screens;
use modapi::client::worn::WornRegistrar;
use modapi::client::{ClientRegistrar, KeyMapping};
use modapi::player::GameMode;
use modapi::{BlockId, IVec3, Mat4, Payload, Prio, Registrar, Slot, Stack, Text, Vec3};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 客户端的全部状态。
pub struct App {
    pub guns: Guns,
    /// 界面看的那份物品栏和时刻，每帧换。
    pub snap: Snap,
    pub ask: Option<Payload<Ask>>,
    /// 攻击键、使用键被枪拿走、还按着。
    held: [bool; 2],
    /// 要替玩家按一下使用键、要拔哪边的枪、要换到第几格：碰得到世界的那一帧做。
    use_block: bool,
    draw: Option<bool>,
    go: Option<usize>,
    dead: bool,
    first: bool,
    /// 准星指着能用的方块。
    hint: bool,
    /// 截图自测：过几秒要做的，和从什么时候算起。
    pub later: Vec<(f64, Later)>,
    since: Option<f64>,
}

/// 句柄，克隆出来的是同一份。
#[derive(Clone)]
pub struct Shared {
    app: Arc<Mutex<App>>,
    inbox: Arc<Mutex<Vec<Tell>>>,
    pub actions: ClientActions,
    pub screens: Screens,
}

#[derive(Clone, Copy)]
enum KeyAct {
    Press(Press),
    Interact,
    Attachments,
    Draw(bool),
}

const CATEGORY: &str = "pointblank:main";

/// 语言键、做什么、默认键（26.3 的键码：R、B、I、V、G、Y、H、N）。
const KEYS: [(&str, KeyAct, i32); 8] = [
    ("key.pointblack.reload", KeyAct::Press(Press::Reload), 21),
    ("key.pointblack.firemode", KeyAct::Press(Press::Mode), 5),
    ("key.pointblack.inspect", KeyAct::Press(Press::Inspect), 12),
    ("key.pointblack.scope_switch", KeyAct::Press(Press::Scope), 25),
    ("key.pointblack.interact", KeyAct::Interact, 10),
    (ATTACHMENTS, KeyAct::Attachments, 28),
    ("key.pointblank.draw_back", KeyAct::Draw(true), 11),
    ("key.pointblank.draw_belt", KeyAct::Draw(false), 17),
];
const ATTACHMENTS: &str = "key.pointblack.attachments";

impl App {
    fn new() -> Self {
        Self {
            guns: Guns::default(),
            snap: Snap::default(),
            ask: None,
            held: [false; 2],
            use_block: false,
            draw: None,
            go: None,
            dead: false,
            first: true,
            hint: false,
            later: Vec::new(),
            since: None,
        }
    }
}

impl Shared {
    pub fn new(r: &mut Registrar) -> Self {
        Self { app: Arc::new(Mutex::new(App::new())), inbox: Arc::default(), actions: r.client_actions(), screens: r.screens() }
    }

    pub fn lock(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 从头来，枪的钟也归零（逐刻对照的测试用）。
    #[doc(hidden)]
    pub fn restart(&self) {
        let mut a = self.lock();
        *a = App { ask: a.ask.take(), ..App::new() };
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// 服务端说的，下一次有空时放出来。
    pub fn tell(&self, t: Tell) {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner).push(t);
    }

    pub fn register(&self, r: &mut Registrar, ask: Payload<Ask>, items: &[(&'static str, BlockId)]) {
        self.lock().ask = Some(ask.clone());
        let keys: Arc<Vec<(KeyAct, KeyMapping)>> = Arc::new(
            KEYS.iter()
                .map(|&(name, act, key)| {
                    // 改枪的键在界面里也管用：再按一次关掉
                    let at = if let KeyAct::Attachments = act { KeyConflictContext::Universal } else { KeyConflictContext::InGame };
                    (act, r.register_key_mapping(KeyMapping::new(name, key, CATEGORY).context(at)))
                })
                .collect(),
        );
        self.input(r, &keys);
        self.view(r, &keys);
        let solid: Arc<Solid> = Arc::new(Solid);
        for &(name, id) in items {
            let Some(dual) = crate::data::listed(name) else { continue };
            if super::look::solid(name) {
                r.register_item_renderer(id, solid.clone());
            }
            if dual {
                r.register_item_decoration(id, |g, _, x, y| ui::badge(g, x, y));
            }
        }
        r.register_recipe_category(ui::printing);
        views::register(r, self, ask);
    }

    /// 按键、每帧。
    fn input(&self, r: &mut Registrar, keys: &Arc<Vec<(KeyAct, KeyMapping)>>) {
        let me = self.clone();
        r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, move |ev| {
            if !Guns::armed(ev.player.main_hand(), ev.player.off_hand()) {
                return;
            }
            ev.cancel();
            let k = !ev.attack as usize;
            let mut a = me.lock();
            if !std::mem::replace(&mut a.held[k], true) {
                a.guns.press(if ev.attack { Press::Left(true) } else { Press::Right(true) });
            }
        });
        let me = self.clone();
        r.on_client::<HotbarTriggered>(Prio::Normal, move |ev| {
            let held = ev.player.main_hand();
            let mut a = me.lock();
            let from = a.guns.heading(ev.selected);
            let (to, plain) = match ev.input {
                HotbarInput::SwapHands => {
                    if a.guns.operable().is_some() {
                        a.guns.press(Press::Swap);
                        ev.cancel();
                    } else if !off_ok(held) {
                        // 主手那把不能双持
                        ev.cancel();
                    }
                    return;
                }
                HotbarInput::Slot(n) => (n, n),
                HotbarInput::Scroll(d) => ((from as i32 + d).rem_euclid(9) as usize, (ev.selected as i32 + d).rem_euclid(9) as usize),
            };
            if !a.guns.select(ev.selected, held, to) {
                ev.cancel();
            } else if to != plain {
                a.go = Some(to);
                ev.cancel();
            }
        });
        let me = self.clone();
        let keys = keys.clone();
        r.on_client::<ClientFrameEvent>(Prio::Normal, move |ev| me.frame(ev, &keys));
        let me = self.clone();
        r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
            if !t.in_world {
                me.lock().guns.reset();
                me.inbox.lock().unwrap_or_else(PoisonError::into_inner).clear();
            }
        });
        r.on_client::<CalculatePlayerTurn>(Prio::Normal, {
            let me = self.clone();
            move |t| {
                if me.lock().guns.careful() {
                    // 灵敏度算成转多快是 0.6s + 0.2，要让 0.6s 变成 0.24s
                    t.mouse_sensitivity *= 0.4;
                }
            }
        });
    }

    /// 镜头、画面、HUD。
    fn view(&self, r: &mut Registrar, keys: &Arc<Vec<(KeyAct, KeyMapping)>>) {
        let me = self.clone();
        r.on_client::<ComputeCameraAngles>(Prio::Normal, move |c| {
            if c.first_person {
                let s = me.lock().guns.sight();
                (c.pitch, c.yaw, c.roll) = (c.pitch + s.pitch, c.yaw + s.yaw, c.roll + s.roll);
            }
        });
        let me = self.clone();
        r.on_client::<ModifyFinalFov>(Prio::Normal, move |f| {
            if f.first_person {
                f.fov = me.lock().guns.fov(f.fov);
            }
        });
        let me = self.clone();
        r.on_client::<RenderCrosshair>(Prio::Normal, move |c| {
            let mut a = me.lock();
            if a.guns.operable().is_some() {
                let k = a.guns.crosshair().filter(|_| !c.screen_open);
                (c.hidden, c.spread) = (k.is_none(), k);
            }
        });
        let me = self.clone();
        // 标枪的镜子占满屏幕：别的都收起来
        r.on_client::<GuiLayerPre>(Prio::Normal, move |l| {
            let a = me.lock();
            if a.first && ui::through_scope(&a.guns) {
                l.cancel();
            }
        });
        let (me, interact) = (self.clone(), keys.iter().find(|k| matches!(k.0, KeyAct::Interact)).map(|k| k.1.clone()));
        r.add_gui_layer(LayerAt::Above(HOTBAR), "ammo", move |g, _| {
            let a = me.lock();
            let key = interact.as_ref().filter(|_| a.hint).map(|k| g.key_name(k));
            ui::hud(&a.guns, g, &a.snap.items, key.as_deref());
        });
        let me = self.clone();
        r.on_client::<RenderModels>(Prio::Normal, move |m| me.draw(m));
        let me = self.clone();
        r.on_humanoid_setup_anim(move |pose, state| {
            if state.player.is_local() {
                me.lock().guns.shoulder(pose);
            }
        });
        r.register_worn_layer(|g, c| {
            if !c.body {
                return;
            }
            for (at, s) in c.extra {
                if !is_gun(s.id) {
                    continue;
                }
                let turn = |x: f32, y: f32, z: f32| Mat4::from_rotation_z(z.to_radians()) * Mat4::from_rotation_y(y.to_radians()) * Mat4::from_rotation_x(x.to_radians());
                // 身体部件 y 朝下、−x 是右手边、+z 是背后（单位：格）
                let at = match at.as_str() {
                    crate::act::BACK => Mat4::from_translation(Vec3::new(0.0, 0.36, 0.2)) * turn(0.0, 0.0, 45.0),
                    crate::act::BELT => Mat4::from_translation(Vec3::new(-0.3, 0.72, 0.0)) * turn(0.0, 90.0, 0.0) * turn(0.0, 0.0, -60.0),
                    _ => continue,
                };
                // 画的时候要减半格，侧面的摆法里已经减过了
                let side = view::side(s.id) * Mat4::from_translation(Vec3::splat(0.5));
                let at = c.pose * part(&c.model.body) * at * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0)) * side;
                g.item(s, ItemDisplayContext::None, at, c.light);
            }
        });
    }

    fn frame(&self, ev: &mut ClientFrame, keys: &[(KeyAct, KeyMapping)]) {
        let mut a = self.lock();
        let a = &mut *a;
        let Some(ask) = a.ask.clone() else { return };
        a.first = ev.first_person;
        // 重生以后从头来
        let dead = !ev.level.player().alive();
        if std::mem::replace(&mut a.dead, dead) && !dead {
            a.guns.reset();
        }
        let items = ev.level.items();
        let (main, armed) = (items.selected_stack(), Guns::armed(items.selected_stack(), items.slots[modapi::PlayerItems::OFFHAND].clone()));
        for (act, key) in keys {
            while key.consume_click() {
                match act {
                    KeyAct::Press(p) if a.guns.operable().is_some() => a.guns.press(*p),
                    KeyAct::Press(_) => {}
                    KeyAct::Interact => a.use_block |= armed,
                    KeyAct::Attachments => {
                        if main.clone().is_some_and(|s| stands(&s)) {
                            a.guns.release();
                            a.snap.items = items.clone();
                            let shut = key.clone();
                            self.screens.open(Box::new(ui::screen(self.clone(), ui::Page::Parts(Box::new(ui::Parts::new())), Some(shut))));
                        }
                    }
                    KeyAct::Draw(back) => a.draw = Some(*back),
                }
            }
        }
        for k in 0..2 {
            if a.held[k] && !ev.held[k] {
                a.held[k] = false;
                a.guns.press(if k == 0 { Press::Left(false) } else { Press::Right(false) });
            }
        }
        let mut l = Link { items, level: &mut *ev.level, ask: &ask, inbox: &self.inbox, actions: &self.actions, eye: ev.eye, seen: ev.seen_tick, open: None };
        if let Some(n) = a.go.take() {
            l.level.select_slot(n);
            l.items = l.level.items();
        }
        if std::mem::take(&mut a.use_block) {
            l.level.press_use();
            l.items = l.level.items();
        }
        if let Some(back) = a.draw.take()
            && a.guns.holster(&l.items, back)
        {
            // 试着换一下，放不下就不发
            if crate::act::draw(&mut l.items.clone(), if back { crate::act::BACK } else { crate::act::BELT }) {
                a.guns.act(&mut l, Ask::Holster { back });
            } else {
                self.actions.overlay_message(Text::translatable("curios.full", &[]));
            }
        }
        for t in ev.ticks {
            a.guns.tick(*t, &mut l);
        }
        a.guns.frame(ev.dt, ev.keys, &mut l, ev.first_person);
        if armed {
            l.level.release_attack_and_use();
        }
        a.guns.pose(l.level.player(), ev.partial_tick);
        let now = a.guns.now;
        for (at, name) in a.guns.printers.frame(now) {
            let k = 1.0 + (super::motion::rand_look() as f32 - 0.5) * 0.4;
            self.actions.play_sound("block", full(&name), Some(at.as_dvec3()), 2.0, k * 0.7);
        }
        let p = l.level.player();
        a.hint = armed && p.mode != GameMode::Spectator && pick_block(&l.level.blocks(), ev.eye, p.look_vector().as_dvec3(), p.block_range()).is_some_and(|h| {
            use modapi::combat::Blocks;
            ui::usable(l.level.blocks().block(h.pos.x, h.pos.y, h.pos.z))
        });
        let since = *a.since.get_or_insert(now);
        let feet = p.pos;
        for (_, what) in a.later.extract_if(.., |w| now - since >= w.0 * 1000.0) {
            match what {
                Later::Press(p) => a.guns.press(p),
                Later::Parts => self.screens.open(Box::new(ui::screen(self.clone(), ui::Page::Parts(Box::new(ui::Parts::new())), None))),
                Later::Print(k, craft) => {
                    let mut page = ui::Print::new(views::printer_at(feet));
                    page.test(k, craft);
                    self.screens.open(Box::new(ui::screen(self.clone(), ui::Page::Print(Box::new(page)), None)));
                }
            }
        }
        let open = l.open.take().map(IVec3::from);
        a.snap = Snap { items: l.items, now };
        if let Some(at) = open.filter(|p| a.guns.printers.at(*p) == Some(super::printer::At::Idle)) {
            a.guns.release();
            self.screens.open(Box::new(ui::screen(self.clone(), ui::Page::Print(Box::new(ui::Print::new(at))), None)));
        }
    }

    fn draw(&self, m: &mut Models) {
        let mut a = self.lock();
        let first = a.first;
        let guns = &mut a.guns;
        if first {
            m.hand_fov = guns.hand_fov().to_radians();
        }
        let c = m.camera;
        let cam = Cam { pos: c.pos, view: c.view, clip: c.clip, fov: c.fov, hand_fov: m.hand_fov, aspect: c.aspect, pt: m.partial_tick, light: c.light };
        let mut paint = Paint(&mut *m.canvas);
        if m.first_person {
            guns.draw_first(&mut paint, &cam);
        }
        if let Some(h) = m.hands {
            guns.draw_third(&mut paint, &cam, h, c.light, m.shadows || !m.body_seen, m.body_seen);
        }
        guns.draw_world(&mut paint, &cam, m.shadows, m.light_at);
        if first {
            ui::scope(guns, &mut paint, (m.gui[0], m.gui[1]), m.partial_tick);
        }
    }
}

/// ModelPart.translateAndRotate。
fn part(p: &PartPose) -> Mat4 {
    Mat4::from_translation(Vec3::new(p.x, p.y, p.z) / 16.0) * Mat4::from_rotation_z(p.z_rot) * Mat4::from_rotation_y(p.y_rot) * Mat4::from_rotation_x(p.x_rot)
}

impl Guns {
    /// 拿着枪：换成枪的身体动作，头和两臂再跟着视线。
    fn shoulder(&self, m: &mut HumanoidPose) {
        let Some((b, now)) = self.grip() else { return };
        let look = Vec3::new(m.head.x_rot, m.head.y_rot.clamp(-75f32.to_radians(), 75f32.to_radians()), 0.0);
        let all = [&mut m.head, &mut m.body, &mut m.right_arm, &mut m.left_arm, &mut m.right_leg, &mut m.left_leg];
        for (i, q) in all.into_iter().enumerate() {
            let (at, mut r) = b.limb(now, i, (Vec3::new(q.x, q.y, q.z), Vec3::new(q.x_rot, q.y_rot, q.z_rot)));
            if matches!(i, 0 | 2 | 3) {
                r += look;
            }
            *q = PartPose { x: at.x, y: at.y, z: at.z, x_rot: r.x, y_rot: r.y, z_rot: r.z };
        }
        let (at, r) = b.limb(now, 6, (Vec3::ZERO, Vec3::ZERO));
        m.root = Mat4::from_translation(at + Vec3::Y * 0.7) * Mat4::from_rotation_z(r.z) * Mat4::from_rotation_y(r.y) * Mat4::from_rotation_x(r.x) * Mat4::from_translation(Vec3::Y * -0.7);
    }
}

/// 有立体模型的东西怎么画。
struct Solid;

impl ItemRenderer for Solid {
    fn transform(&self, s: &Stack, display: ItemDisplayContext) -> Mat4 {
        use ItemDisplayContext as D;
        let (at, left) = match display {
            D::ThirdPersonLeftHand => ("thirdperson_lefthand", true),
            D::ThirdPersonRightHand => ("thirdperson_righthand", false),
            D::FirstPersonLeftHand => ("firstperson_lefthand", true),
            D::FirstPersonRightHand => ("firstperson_righthand", false),
            D::Ground => ("ground", false),
            D::Fixed => ("fixed", false),
            _ => return Mat4::from_translation(Vec3::splat(-0.5)),
        };
        view::display(s.id, at, left)
    }
    fn render(&self, g: &mut dyn ModelCanvas, layer: ModelLayer, s: &Stack, pose: &Mat4, light: Light) {
        view::solid(&mut Paint(g), layer, s, pose, light);
    }
    fn owns_hand(&self, s: &Stack, first_person: bool) -> bool {
        is_gun(s.id) || first_person && super::is_bomb(Slot::Some(s.clone()))
    }
}
