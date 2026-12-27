//! 轻松建造的客户端：按键（EffortlessClientManager.onKeyInput）、点击、每刻的预览、轮盘和界面上点的，
//! 和要说的、要响的（聊天栏、快捷栏上面的字、声音）。真做的一批交给权威一侧（`crate::server`），结果从消息回来。

use super::screens::{Apply, SettingsScreen};
use super::wheel::{Do, View, WheelScreen};
use super::pattern::{Axis, Pattern, Transformer};
use super::shape::Mode;
use super::{Click, Config, Eff, Line, Nudge, Out, Reverted, State, Took, Transform, draw, ui};
use crate::net::{BuildAct, Order};
use modapi::building::{sim, world};
use modapi::client::actions::{ClientActions, ClientActionsRegistrar};
use modapi::client::event::{ClientEvents, ClientTickPost, ClientTickPre, ScreenOpening, TickInfo, UiTest};
use modapi::client::geometry::SubmitCustomGeometry;
use modapi::client::gui_layer::{GuiLayers, LayerAt};
use modapi::client::input::InteractionKeyMappingTriggered;
use modapi::client::screen::Screens;
use modapi::client::{ClientRegistrar, KEY_UNBOUND, KeyMapping};
use modapi::{Payload, Prio, Registrar, Text};
use sim::player::Player;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use world::blocks::reg;

/// 按键做什么。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum KeyAct {
    Settings,
    Radial,
    Passive,
    Undo,
    Redo,
    ToggleClip,
    TogglePattern,
    ToggleReplace,
    EditClip,
    EditPattern,
    Move(Nudge),
    Rotate(Axis),
    Mirror(Axis),
}

const DEFAULT: &str = "effortless:default";
const CLIPBOARD: &str = "effortless:clipboard";

/// EffortlessKeys：语言键中间那段、做什么、默认键（26.3 的键码）、分类。
const KEYS: [(&str, KeyAct, i32, &str); 22] = [
    ("settings", KeyAct::Settings, KEY_UNBOUND, DEFAULT),
    // 左 Alt
    ("build_mode_radial", KeyAct::Radial, 226, DEFAULT),
    ("passive_build_modifier", KeyAct::Passive, KEY_UNBOUND, DEFAULT),
    // [ 和 ]
    ("undo", KeyAct::Undo, 47, DEFAULT),
    ("redo", KeyAct::Redo, 48, DEFAULT),
    ("toggle_clipboard", KeyAct::ToggleClip, KEY_UNBOUND, DEFAULT),
    ("toggle_pattern", KeyAct::TogglePattern, KEY_UNBOUND, DEFAULT),
    ("toggle_replace", KeyAct::ToggleReplace, KEY_UNBOUND, DEFAULT),
    ("edit_clipboard", KeyAct::EditClip, KEY_UNBOUND, DEFAULT),
    ("edit_pattern", KeyAct::EditPattern, KEY_UNBOUND, DEFAULT),
    // 方向键、PageUp、PageDown
    ("move_left", KeyAct::Move(Nudge::Left), 80, CLIPBOARD),
    ("move_right", KeyAct::Move(Nudge::Right), 79, CLIPBOARD),
    ("move_forward", KeyAct::Move(Nudge::Forward), 82, CLIPBOARD),
    ("move_backward", KeyAct::Move(Nudge::Backward), 81, CLIPBOARD),
    ("move_up", KeyAct::Move(Nudge::Up), 75, CLIPBOARD),
    ("move_down", KeyAct::Move(Nudge::Down), 78, CLIPBOARD),
    ("rotate_x", KeyAct::Rotate(Axis::X), KEY_UNBOUND, CLIPBOARD),
    ("rotate_y", KeyAct::Rotate(Axis::Y), KEY_UNBOUND, CLIPBOARD),
    ("rotate_z", KeyAct::Rotate(Axis::Z), KEY_UNBOUND, CLIPBOARD),
    ("mirror_x", KeyAct::Mirror(Axis::X), KEY_UNBOUND, CLIPBOARD),
    ("mirror_y", KeyAct::Mirror(Axis::Y), KEY_UNBOUND, CLIPBOARD),
    ("mirror_z", KeyAct::Mirror(Axis::Z), KEY_UNBOUND, CLIPBOARD),
];

/// 客户端的全部状态，各个处理器和界面共用一份。
pub struct App {
    pub eff: Eff,
    pub cfg: Config,
    /// 设置存在哪个目录；没有（测试里）就不存。
    dir: Option<PathBuf>,
    /// 这一刻排着的点击。
    clicks: Vec<Click>,
    /// 权威一侧说的撤销、重做的结果，还没处理的。
    reverted: Vec<Reverted>,
    /// 撤销、重做还没发的：朝向要到这一刻里才看得到。
    reverts: Vec<bool>,
    /// 剪贴板历史改过几次，开着的界面照它换。
    pub history_version: u32,
    order: Payload<Order>,
    actions: ClientActions,
    screens: Screens,
    /// 上次看到的玩家在哪（界面里“移到玩家处”）。
    pub(super) at: glam::DVec3,
}

/// 句柄，克隆出来的是同一份。
#[derive(Clone)]
pub struct Shared(Arc<Mutex<App>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, App> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 登记客户端的一切，连同权威一侧。返回的句柄测试里拿来看状态。
pub fn register(r: &mut Registrar) -> Shared {
    // 句柄要在 `App` 建好以前交出去，先占位
    let slot: Arc<Mutex<Option<Shared>>> = Arc::default();
    let to = slot.clone();
    let (order, _) = crate::server::register(r, move |v| {
        if let Some(app) = &*to.lock().unwrap_or_else(PoisonError::into_inner) {
            app.lock().reverted.push(v);
        }
    });
    let (actions, screens) = (r.client_actions(), r.screens());
    let app = Shared(Arc::new(Mutex::new(App {
        eff: Eff::new(),
        cfg: Config::default(),
        dir: None,
        clicks: Vec::new(),
        reverted: Vec::new(),
        reverts: Vec::new(),
        history_version: 0,
        order,
        actions,
        screens,
        at: Default::default(),
    })));
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(app.clone());

    let a = app.clone();
    r.on_config_dir(move |dir| {
        let mut a = a.lock();
        (a.cfg, a.dir) = (Config::load(dir), Some(dir.to_owned()));
    });
    let keys: Vec<(KeyAct, KeyMapping)> = KEYS.iter().map(|&(name, act, key, cat)| (act, r.register_key_mapping(KeyMapping::new(&format!("key.effortless.{name}.desc"), key, cat)))).collect();

    let a = app.clone();
    r.on_client::<InteractionKeyMappingTriggered>(Prio::Normal, move |ev| {
        let mut a = a.lock();
        if a.eff.active(&a.cfg) {
            a.clicks.push(if ev.attack { Click::Attack } else { Click::Use });
            ev.cancel();
        }
    });
    let a = app.clone();
    r.on_client::<ClientTickPre>(Prio::Normal, move |t| a.lock().before(t));
    let a = app.clone();
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        a.keys(&keys, t);
        a.lock().after(t);
    });
    // 按 Esc 打开暂停菜单：点了一半的不算了
    let a = app.clone();
    r.on_client::<ScreenOpening>(Prio::Normal, move |ev| {
        if ev.new == "minecraft:menu/pause" {
            a.lock().eff.reset();
        }
    });
    let a = app.clone();
    r.add_gui_layer(LayerAt::AboveAll, "effortless:tooltip", move |g, ctx| {
        let a = a.lock();
        let pen = ui::Pen::new(g);
        let (mut gui, mut cv) = pen.split((0.0, 0.0), false);
        draw::hud(&mut gui, &mut cv, &a.eff, ctx.partial_tick);
    });
    let a = app.clone();
    r.on_client::<SubmitCustomGeometry>(Prio::Normal, move |ev| {
        let a = a.lock();
        draw::world(ev.graphics, &a.eff, &a.cfg, ev.camera, ev.look, ev.light);
    });
    let a = app.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id == "effortless" {
            a.show_view(ev.what, ev.player.position().0);
        }
    });
    app
}

impl Shared {
    /// 截图自测 `--ui-test effortless:<what>`：选“地板”，图案是绕玩家的镜像加往上叠一层；`world`、`build` 由引擎接着点，
    /// `wheel` 开着轮盘，别的是设置里的某一页。
    fn show_view(&self, what: &str, at: glam::DVec3) {
        let mut a = self.lock();
        a.at = at;
        a.eff.set_mode(Mode::Floor);
        a.eff.pattern = Pattern {
            enabled: true,
            transformers: vec![
                Transformer::Mirror { name: String::new(), position: [at.x.floor() + 0.5, at.y.floor(), at.z.floor() + 0.5], axis: Axis::X, size: 16 },
                Transformer::Array { name: String::new(), offset: [0, 2, 0], count: 2 },
            ],
        };
        let screens = a.screens.clone();
        match what {
            "world" | "build" => {}
            "wheel" => {
                // 这个按键没登记，没人会松开它，轮盘一直开着
                let held = KeyMapping::new("key.effortless.build_mode_radial.desc", KEY_UNBOUND, DEFAULT);
                held.press();
                screens.open(Box::new(WheelScreen::new(self.clone(), held, screens.clone(), a.view())));
            }
            _ => {
                let s = super::screens::Screen::settings(&a.cfg, at);
                screens.open(Box::new(SettingsScreen::new(self.clone(), screens.clone(), s, a.history_version).with_test(what)));
            }
        }
    }

    fn keys(&self, keys: &[(KeyAct, KeyMapping)], t: &mut TickInfo) {
        for (act, k) in keys {
            if *act == KeyAct::Passive {
                self.lock().eff.passive_held = k.is_down();
                continue;
            }
            while k.consume_click() {
                if !t.in_world {
                    continue;
                }
                if *act == KeyAct::Radial {
                    let (view, screens) = { let a = self.lock(); (a.view(), a.screens.clone()) };
                    screens.open(Box::new(WheelScreen::new(self.clone(), k.clone(), screens.clone(), view)));
                    continue;
                }
                self.lock().screens.play_down_sound();
                match *act {
                    KeyAct::Settings | KeyAct::EditClip | KeyAct::EditPattern => self.open(*act),
                    a => {
                        let mut s = self.lock();
                        s.press(a, t);
                    }
                }
            }
        }
    }

    /// 设置、图案、剪贴板界面。
    pub(super) fn open(&self, act: KeyAct) {
        let a = self.lock();
        let s = match act {
            KeyAct::EditPattern => super::screens::Screen::pattern(&a.eff.pattern, &a.cfg, a.at),
            KeyAct::EditClip => super::screens::Screen::clipboard(a.eff.clip, &a.eff.snapshot, &a.cfg, a.at),
            _ => super::screens::Screen::settings(&a.cfg, a.at),
        };
        a.screens.open(Box::new(SettingsScreen::new(self.clone(), a.screens.clone(), s, a.history_version)));
    }

    /// 轮盘上点了什么。
    pub(super) fn act(&self, d: Do) {
        self.lock().screens.play_down_sound();
        if let Do::EditClip | Do::EditPattern | Do::Settings = d {
            self.lock().screens.close();
            return self.open(match d {
                Do::EditClip => KeyAct::EditClip,
                Do::EditPattern => KeyAct::EditPattern,
                _ => KeyAct::Settings,
            });
        }
        let a = &mut *self.lock();
        let e = &mut a.eff;
        match d {
            Do::Mode(m) => e.set_mode(m),
            Do::Scroll(back) => {
                let m = if back { e.mode.previous() } else { e.mode.next() };
                e.set_mode(m);
            }
            Do::Feature(f, v) => {
                let i = e.mode.index();
                if a.cfg.features.len() < super::MODES.len() {
                    a.cfg.features.resize(super::MODES.len(), Default::default());
                }
                a.cfg.features[i].set(f, v);
                e.reset();
                a.save();
            }
            Do::NextStrategy => {
                e.strategy = e.strategy.next();
                e.reset();
            }
            Do::ToggleQuick => {
                e.quick = !e.quick;
                e.reset();
            }
            Do::ToggleClip => {
                let on = !e.clip;
                e.set_clip(on);
            }
            Do::TogglePattern => {
                e.pattern.enabled = !e.pattern.enabled;
                e.reset();
            }
            Do::Undo | Do::Redo => a.revert(d == Do::Redo),
            Do::EditClip | Do::EditPattern | Do::Settings => {}
        }
    }
}

impl App {
    /// 轮盘上要显示的现状。
    pub(super) fn view(&self) -> View {
        let e = &self.eff;
        View {
            mode: e.mode,
            features: self.cfg.features(e.mode),
            strategy: e.strategy,
            quick: e.quick,
            clip: e.clip,
            pattern: e.pattern.enabled,
            passive: self.cfg.passive,
            transformers: e.pattern.transformers.clone(),
        }
    }

    fn save(&self) {
        if let Some(d) = &self.dir {
            self.cfg.save(d);
        }
    }

    /// 撤销（或重做）最近一次，下一刻发出去。
    pub fn revert(&mut self, redo: bool) {
        self.reverts.push(redo);
    }

    fn press(&mut self, act: KeyAct, t: &mut TickInfo) {
        let e = &mut self.eff;
        match act {
            KeyAct::Undo | KeyAct::Redo => self.revert(act == KeyAct::Redo),
            KeyAct::ToggleClip => e.toggle_clip(),
            KeyAct::TogglePattern => e.toggle_pattern(),
            KeyAct::ToggleReplace => e.toggle_replace(),
            KeyAct::Move(n) => {
                if let Some(level) = &mut t.level {
                    level.rehearse(&mut |_, p, _| e.nudge(n, p));
                }
            }
            KeyAct::Rotate(a) => e.transform(Transform::Rotate(a)),
            KeyAct::Mirror(a) => e.transform(Transform::Mirror(a)),
            KeyAct::Settings | KeyAct::Radial | KeyAct::Passive | KeyAct::EditClip | KeyAct::EditPattern => {}
        }
    }

    /// 界面改了东西。
    pub(super) fn apply(&mut self, a: Apply) {
        let e = &mut self.eff;
        match a {
            Apply::Config(c) => {
                self.cfg = *c;
                self.save();
            }
            Apply::Pattern(p) => {
                e.pattern = p;
                e.reset();
            }
            Apply::Clip(on, mut s) => {
                s.load();
                if e.clip != on {
                    e.set_clip(on);
                }
                e.snapshot = s;
                e.reset();
            }
        }
    }

    /// 每刻开头：收撤销、重做的结果，再处理排着的点击。点够了的这一刻就发给权威一侧做，提示、声音和复制按自己这边预演的来，
    /// 照原模组的 `BUILD_CLIENT`。
    fn before(&mut self, t: &mut TickInfo) {
        if !t.in_world {
            // 回到标题画面：下个世界从头来
            self.eff = Eff::new();
            self.clicks.clear();
            self.reverted.clear();
            self.reverts.clear();
            return;
        }
        let Some(level) = &mut t.level else { return };
        let Self { eff, cfg, clicks, reverted, reverts, order, at, .. } = self;
        level.rehearse(&mut |e, p, items| {
            *at = p.pos;
            let send = |act| order.send_to_server(Order { y_rot: p.y_rot, x_rot: p.x_rot, act });
            for r in std::mem::take(reverted) {
                eff.reverted(r, p);
            }
            for redo in std::mem::take(reverts) {
                send(BuildAct::History { redo, strategy: eff.strategy, reserved: cfg.reserved, shift: shift(p) });
            }
            for c in std::mem::take(clicks) {
                if let Took::Build(id, build) = eff.click(c, cfg, p, items, shift(p), e) {
                    eff.built(id, &build.hits, build.rehearse(p, items, e), cfg, p);
                    // 复制只要自己这边记下来
                    if build.state != State::Copy {
                        send(BuildAct::Build(build));
                    }
                }
            }
        });
    }

    /// 每刻末尾：重新算预览，把要说的、要响的交出去。
    fn after(&mut self, t: &mut TickInfo) {
        if let Some(level) = &mut t.level {
            let held = t.keys_down[0] || t.keys_down[1];
            level.rehearse(&mut |e, p, items| self.eff.tick(&self.cfg, p, items, shift(p), held, e));
        }
        for o in std::mem::take(&mut self.eff.out) {
            self.show(o);
        }
    }

    fn show(&mut self, o: Out) {
        let play = |name: &str, at, volume, pitch| self.actions.play_sound("block", name, Some(at), volume, pitch);
        match o {
            Out::Chat(l) => self.actions.chat(text(&l)),
            // player.sendMessage(_, true)：一直显示到下一次换（空 = 清掉）
            Out::Bar(l) => self.actions.overlay_message(text(&l)),
            Out::Sounds(list, at) => {
                // playDelayed(sound, i)：第 i 声晚 i 刻（这里同一刻放，音量照原版）
                for (kind, id, n) in list {
                    let b = reg().block(id);
                    let (name, volume, pitch) = match kind {
                        0 => (b.sounds[0], (b.volume + 1.0) / 2.0, b.pitch * 0.8),
                        2 => (b.sounds[2], (b.volume + 1.0) / 2.0, b.pitch * 0.8),
                        3 => (b.sounds[3], (b.volume + 1.0) / 2.0, b.pitch * 0.8),
                        _ => (b.sounds[3], (b.volume + 1.0) / 3.0, b.pitch * 0.5),
                    };
                    for _ in 0..n {
                        play(name, at, volume, pitch);
                    }
                }
            }
            Out::Tick(at) => {
                let b = reg().block(world::AIR);
                play(b.sounds[3], at, (b.volume + 1.0) / 2.0 * 0.1, b.pitch * 0.2);
            }
            Out::Swing => self.actions.swing(),
            Out::ToolBroke => self.actions.play_sound("player", "entity.item.break", None, 0.8, 0.8 + self.eff.chance() * 0.4),
            Out::History(s) => {
                let h = &mut self.cfg.history;
                h.insert(0, s);
                h.truncate(super::CLIP_HISTORY);
                self.history_version += 1;
                self.save();
            }
        }
    }
}

/// 潜行着没有；骑着、坐着时 Shift 是下来，不算（`Player.isShiftKeyDown` 在引擎里也是这么用的）。
fn shift(p: &Player) -> bool {
    p.keys.shift
}

/// 要翻译的一行 → 文字。片段以 \0 开头的是原文；参数以 effortless.、key. 开头的也翻译。
fn text(l: &Line) -> Text {
    let word = |s: &str| if s.starts_with("effortless.") || s.starts_with("key.") { Text::TranslatableWith { key: known(s).into(), args: Vec::new() } } else { Text::literal(s) };
    Text::Joined(l.0.iter().map(|(k, _, args)| match k.strip_prefix('\u{0}') {
        Some(raw) => Text::literal(raw),
        None => Text::TranslatableWith { key: known(k).into(), args: args.iter().map(|a| word(a)).collect() },
    }).collect())
}

/// 语言键留一份永久的（`Text` 的键是 `&'static str`）。键都是这个模组写死的那些拼出来的，数量有限。
fn known(key: &str) -> &'static str {
    static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut k = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(s) = k.get(key) {
        return s;
    }
    let s: &'static str = Box::leak(key.to_owned().into_boxed_str());
    k.insert(s);
    s
}
