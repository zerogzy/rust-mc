//! 按键、收服务端的消息、把 [`Screen`](super::screen::Screen) 接到模组界面的接口上。
//!
//! 界面点一下，先在自己这份 [`Port`] 上照同一套规则算一遍，再告诉服务端；服务端算到了最后发的那一件，就换成它的结果。

use super::model::{self, Looks};
use super::screen::Screen;
use super::ui::{In, Out, Pen};
use crate::menu::{PackAct, PackMenu};
use crate::net::{Ask, Tell, View};
use crate::packs::{Packs, Refusal};
use crate::server::Host;
use modapi::building::sim::collide::pick_block;
use modapi::building::sim::place::dir_of;
use modapi::client::actions::{ClientActions, ClientActionsRegistrar};
use modapi::client::event::{ClientEvents, ClientTickPost, TickInfo, UiTest};
use modapi::client::key::{KeyConflictContext, KeyInput, KeyModifier, Mods};
use modapi::client::screen::{Screen as ModScreen, ScreenCtx, Screens};
use modapi::client::{ClientRegistrar, GuiGraphics, KEY_UNBOUND, KeyMapping};
use modapi::{ItemKey, Payload, PlayerItems, Prio, Registrar, Stack, Text};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 界面这边的一份背包和物品栏。
pub struct Port {
    generation: u32,
    revision: u32,
    pub lv: Packs,
    pub inv: PlayerItems,
    pub menu: PackMenu,
    /// 开着的这件背包。
    pub item: Stack,
    pub creative: bool,
    /// 发了几件事。
    pub(super) sent: u32,
    ask: Payload<Ask>,
}

impl Port {
    pub(super) fn new(v: &View, ask: Payload<Ask>) -> Option<Self> {
        let mut p = Self {
            generation: v.generation,
            revision: v.revision,
            lv: Packs::default(),
            inv: PlayerItems::new(&[const { None }; 36], None, 0),
            menu: PackMenu::new(v.at, v.pack),
            item: v.item.0.clone(),
            creative: v.creative,
            sent: 0,
            ask,
        };
        p.show(v).then_some(p)
    }

    /// 换成服务端说的样子；编号不对的是坏包，不要。
    pub(super) fn show(&mut self, v: &View) -> bool {
        let Some((lv, slots, carried)) = v.unpack().filter(|_| v.pack == self.menu.pack) else { return false };
        self.revision = v.revision;
        self.generation = v.generation;
        (self.lv, self.inv.slots, self.inv.carried) = (lv, slots, carried);
        (self.item, self.creative) = (v.item.0.clone(), v.creative);
        true
    }

    /// 做一件事。
    pub fn act(&mut self, a: PackAct) {
        self.menu.act(a.clone(), self.creative, &mut self.inv, &mut self.lv);
        // 扔东西、声音、换不了卡的提示都等服务端
        self.menu.fx.clear();
        self.sent += 1;
        self.ask.send_to_server(Ask::Act { seq: self.sent, revision: self.revision, act: a });
    }
}

pub struct App {
    port: Option<Port>,
    /// 开过几次界面，换了一个背包就要重新摆。
    opened: u32,
    /// 界面还没看的换卡结果。
    upgraded: Vec<Result<(), Refusal>>,
    looks: Looks,
    ask: Option<Payload<Ask>>,
    open_key: Option<KeyMapping>,
    actions: ClientActions,
    screens: Screens,
    /// 截图自测要打开的存储设置页。
    page: Option<usize>,
}

/// 句柄，克隆出来的是同一份。
#[derive(Clone)]
pub struct Shared(Arc<Mutex<App>>);

/// 按键做什么。
#[derive(Clone, Copy)]
enum KeyAct {
    Open,
    Interact,
    Swap,
    Toggle(u8),
}

const CATEGORY: &str = "sophisticatedbackpacks:main";

/// 语言键的后半、做什么、默认键（26.3 的键码：K、C、Z、X）、带 Alt。
const KEYS: [(&str, KeyAct, i32, KeyModifier); 8] = [
    ("open_backpack", KeyAct::Open, 14, KeyModifier::None),
    ("inventory_interaction", KeyAct::Interact, 6, KeyModifier::None),
    ("tool_swap", KeyAct::Swap, KEY_UNBOUND, KeyModifier::None),
    ("toggle_upgrade_1", KeyAct::Toggle(0), 29, KeyModifier::Alt),
    ("toggle_upgrade_2", KeyAct::Toggle(1), 27, KeyModifier::Alt),
    ("toggle_upgrade_3", KeyAct::Toggle(2), KEY_UNBOUND, KeyModifier::Alt),
    ("toggle_upgrade_4", KeyAct::Toggle(3), KEY_UNBOUND, KeyModifier::Alt),
    ("toggle_upgrade_5", KeyAct::Toggle(4), KEY_UNBOUND, KeyModifier::Alt),
];

impl Shared {
    pub fn new(r: &mut Registrar) -> Self {
        let (actions, screens) = (r.client_actions(), r.screens());
        Self(Arc::new(Mutex::new(App { port: None, opened: 0, upgraded: Vec::new(), looks: Looks::default(), ask: None, open_key: None, actions, screens, page: None })))
    }

    fn lock(&self) -> MutexGuard<'_, App> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 服务端说的。
    pub fn tell(&self, t: Tell) {
        let mut a = self.lock();
        match t {
            Tell::Open(v) => {
                let Some(ask) = a.ask.clone() else { return };
                let showing = a.port.is_some();
                a.port = Port::new(&v, ask);
                a.upgraded.clear();
                a.opened += 1;
                if a.port.is_some() && !showing {
                    let s = PackScreen::new(self.clone(), a.screens.clone());
                    a.screens.open(Box::new(s));
                }
            }
            Tell::View { seq, view } => {
                if let Some(p) = a.port.as_mut().filter(|p| seq >= p.sent) {
                    p.show(&view);
                }
            }
            Tell::Upgrade(r) => a.upgraded.push(r),
            Tell::Say(key, args) => {
                let word = |s: &String| s.strip_prefix('@').map_or_else(|| Text::literal(s.clone()), |k| Text::TranslatableWith { key: known(k).into(), args: Vec::new() });
                a.actions.overlay_message(Text::TranslatableWith { key: known(&key).into(), args: args.iter().map(word).collect() });
            }
            Tell::Close => a.port = None,
            Tell::Looks { reset, looks } => a.looks.update(reset, looks),
        }
    }

    /// 登记按键、画法、测试视图。
    pub fn register(&self, r: &mut Registrar, ask: Payload<Ask>, packs: &[ItemKey]) {
        self.lock().ask = Some(ask.clone());
        model::register(r, &self.lock().looks, packs);
        let keys: Vec<(KeyAct, KeyMapping)> = KEYS
            .iter()
            .map(|&(name, act, key, m)| {
                // 打开背包的键在界面里也管用：再按一次关掉
                let at = if let KeyAct::Open = act { KeyConflictContext::Universal } else { KeyConflictContext::InGame };
                (act, r.register_key_mapping(KeyMapping::new(&format!("key.sophisticatedbackpacks.{name}"), key, CATEGORY).modifier(m).context(at)))
            })
            .collect();
        self.lock().open_key = Some(keys[0].1.clone());
        let to = ask.clone();
        r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
            for (act, k) in &keys {
                while k.consume_click() {
                    if t.in_world {
                        press(*act, t, &to);
                    }
                }
            }
        });
        let a = self.clone();
        r.on_client::<UiTest>(Prio::Normal, move |ev| {
            if ev.mod_id == "sophisticatedbackpacks" {
                a.lock().page = ev.what.split(':').find_map(|p| p.strip_prefix("set")?.parse().ok());
                ask.send_to_server(Ask::Test(ev.what.to_owned()));
            }
        });
    }
}

fn press(act: KeyAct, t: &mut TickInfo, to: &Payload<Ask>) {
    match act {
        KeyAct::Open => to.send_to_server(Ask::Open),
        KeyAct::Toggle(k) => to.send_to_server(Ask::Toggle(k)),
        KeyAct::Interact | KeyAct::Swap => {
            let Some(level) = &mut t.level else { return };
            level.rehearse(&mut |e, p, _| {
                let eye = p.pos + modapi::DVec3::Y * p.eye_height_target() as f64;
                let Some(h) = pick_block(&*e, eye, p.look_vector().as_dvec3(), p.block_range()) else { return };
                let pos = h.pos.to_array();
                to.send_to_server(if let KeyAct::Swap = act { Ask::Swap { pos } } else { Ask::Interact { pos, face: dir_of(h.normal) as u8 } });
            });
        }
    }
}

/// 语言键留一份永久的（[`Text`] 的键是 `&'static str`）；都是服务端从写死的那些里挑的，太多了就是坏包，不再记。
fn known(key: &str) -> &'static str {
    static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut k = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(s) = k.get(key) {
        return s;
    }
    if k.len() >= 256 || key.len() > 200 {
        return "";
    }
    let s: &'static str = Box::leak(key.to_owned().into_boxed_str());
    k.insert(s);
    s
}

/// 接到引擎上的背包界面。输入先排着，画的时候才有字宽可量，那时处理。
struct PackScreen {
    app: Shared,
    screens: Screens,
    inner: Option<(u32, Screen)>,
    queue: Vec<((f32, f32), Mods, In)>,
    at: (f32, f32),
    mods: Mods,
    field: Option<[f32; 4]>,
}

impl PackScreen {
    fn new(app: Shared, screens: Screens) -> Self {
        Self { app, screens, inner: None, queue: Vec::new(), at: (0.0, 0.0), mods: Mods::default(), field: None }
    }

    fn push(&mut self, e: In) -> bool {
        self.queue.push((self.at, self.mods, e));
        true
    }
}

/// 0 左、1 右、2 中（`InputConstants` 以前的编号，点格子的规则照它写）。
fn button(b: i32) -> Option<u16> {
    match b {
        modapi::client::MOUSE_LEFT => Some(0),
        modapi::client::MOUSE_RIGHT => Some(1),
        modapi::client::MOUSE_MIDDLE => Some(2),
        _ => None,
    }
}

impl ModScreen for PackScreen {
    fn id(&self) -> &str {
        "sophisticatedbackpacks:backpack"
    }
    fn init(&mut self, _: &mut ScreenCtx) {}
    fn is_pause_screen(&self) -> bool {
        false
    }
    fn draws_background(&self) -> bool {
        true
    }
    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        let mut a = self.app.lock();
        let a = &mut *a;
        let Some(port) = &mut a.port else {
            // 背包不在原处了，或者被别的界面盖过
            return self.screens.close();
        };
        port.menu.enchantments = g.enchantments();
        let table = g.world_recipes();
        if port.generation != table.generation {
            // 模组消息和配方分片到达顺序不定。不能给旧页面的点击盖上新版本。
            self.queue.clear();
            self.inner = None;
            return;
        }
        if !port.menu.recipes.same(&table) {
            port.menu.set_recipes(&table, &mut port.lv);
            self.queue.clear();
            self.inner = None;
        }
        let mouse = (mx as f32, my as f32);
        let pen = Pen::new(g);
        let (mut gui, mut cv) = pen.split(mouse, self.mods.shift, self.mods.ctrl);
        if self.inner.as_ref().is_none_or(|i| i.0 != a.opened) {
            let mut s = Screen::new(port.menu.at, port.menu.pack, gui.stack_name(&port.item), port.creative, &port.lv);
            if let Some(t) = a.page.take() {
                s.test_settings(&port.lv, t);
            }
            self.inner = Some((a.opened, s));
        }
        let Some((_, s)) = &mut self.inner else { return };
        s.creative = port.creative;
        a.upgraded.drain(..).for_each(|r| s.upgraded(r));
        let mut out = Vec::new();
        for (at, mods, e) in std::mem::take(&mut self.queue) {
            (gui.mouse, gui.shift, gui.ctrl) = (at, mods.shift, mods.ctrl);
            s.input(&mut gui, port, e, &mut out);
        }
        (gui.mouse, gui.shift, gui.ctrl) = (mouse, self.mods.shift, self.mods.ctrl);
        s.input(&mut gui, port, In::Move, &mut out);
        s.frame();
        s.draw(&mut gui, &mut cv, port);
        self.field = s.typing();
        for o in out {
            match o {
                Out::Click => self.screens.play_down_sound(),
                Out::Sound(n) => a.actions.play_sound("ui", n, None, 1.0, 1.0),
                Out::Copy(s) => self.screens.set_clipboard(s),
                Out::Close => self.screens.close(),
            }
        }
    }
    fn key_pressed(&mut self, k: &KeyInput, cx: &mut ScreenCtx) -> bool {
        /// V 的键码。
        const V: i32 = 25;
        self.mods = k.mods;
        if self.field.is_none() && self.app.lock().open_key.as_ref().is_some_and(|o| o.matches(k)) {
            cx.screens.close();
            return true;
        }
        let paste = if k.mods.ctrl && k.key == V { (cx.clipboard)() } else { None };
        self.push(In::Key(*k, paste, cx.inventory_key))
    }
    fn key_released(&mut self, k: &KeyInput) -> bool {
        self.mods = k.mods;
        true
    }
    fn char_typed(&mut self, ch: char) -> bool {
        self.push(In::Text(ch.into()))
    }
    fn preedit(&mut self, text: &str) {
        self.push(In::Preedit(text.into()));
    }
    fn text_field(&self) -> Option<[i32; 4]> {
        self.field.map(|r| r.map(|v| v as i32))
    }
    fn mouse_clicked(&mut self, x: f64, y: f64, b: i32) -> bool {
        self.at = (x as f32, y as f32);
        let shift = self.mods.shift;
        button(b).is_some_and(|b| self.push(In::Down(b, shift)))
    }
    fn mouse_released(&mut self, x: f64, y: f64, b: i32) -> bool {
        self.at = (x as f32, y as f32);
        button(b).is_some_and(|b| self.push(In::Up(b)))
    }
    fn mouse_dragged(&mut self, x: f64, y: f64, _: i32, _: f64, _: f64) -> bool {
        self.at = (x as f32, y as f32);
        self.push(In::Move)
    }
    fn mouse_scrolled(&mut self, x: f64, y: f64, d: f64) -> bool {
        self.at = (x as f32, y as f32);
        self.push(In::Wheel(d as f32))
    }
    fn on_close(&mut self, screens: &Screens) {
        if !self.inner.as_mut().is_some_and(|i| i.1.back()) {
            screens.close();
        }
    }
    /// 手上拿着的放回物品栏，放不下的扔出去；记住搜索词。
    fn removed(&mut self) {
        let mut a = self.app.lock();
        let Some(mut p) = a.port.take() else { return };
        if let Some((_, s)) = self.inner.as_mut().filter(|i| i.0 == a.opened) {
            s.close(&mut p, &mut Vec::new());
        } else {
            // 等配方分片时没有布局，仍要通知服务端归还手上的物品。
            p.act(PackAct::Close);
        }
    }
}
