//! 枪（Point Blank 2.2.0 搬过来的；只自己用，不能发布）。
//! `Guns` 管着手里的枪：按键、换枪、瞄准、锁定、什么时候该打该装，和特效；`view` 负责画出来。
//! 打中谁、弹药扣多少、火箭怎么飞在 `game::guns`，这里到时候交一个 [`GunAct`] 过去（openspec 变更 game-mods）。

pub mod body;
pub mod effects;
pub mod held;
pub mod look;
pub mod motion;
pub mod printer;
pub mod state;
pub mod ui;
pub mod view;
pub mod walk;

pub use ::game::guns::{data, off_ok, stack};

use geo::{Controller, Loop, Play, Rigged, Stage};
use glam::{DVec3, IVec3};
use ::game::guns::{GunAct, shoot, spare};
use ::game::{Action, Game, PlayerAct, Show, Ticked};
use sim::item::Slot;
use sim::player::{GameMode, Keys, Player};
use std::sync::Arc;
use world::BlockId;

use crate::interact::EditWorld;
use crate::inventory::Inventory;
use crate::options::SND_PLAYER;
use data::{When, gun_of};
use effects::Effects;
use held::Held;
use motion::{Ease, Lean, Leap, Rumble, Slide};
use state::{Ev, Say, St};
use view::Flash;
use walk::Foot;

/// 按键；开火和瞄准分按下、松开。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Press {
    Left(bool),
    Right(bool),
    Reload,
    Mode,
    Inspect,
    Scope,
    /// F：两只手的东西对调。
    Swap,
}

/// 正在收枪，收完要干什么。
#[derive(Clone, Copy, PartialEq, Debug)]
enum Want {
    Slot(usize),
    Hands,
    /// 收到饰品栏第几格（那里有枪就换出来）。
    Holster(usize),
}

/// 标枪的锁定。
#[derive(Default)]
pub struct Lock {
    pub target: Option<u32>,
    pub count: [u32; 2],
    pub max: u32,
    /// 正在涨 1、正在退 −1、没有 0。
    way: i8,
}

impl Lock {
    fn full(&self) -> bool {
        self.count[1] > 0 && self.count[1] == self.max
    }

    /// Err = 锁不上；Ok(Some) = 该响了：0 开始锁、1 锁定。
    fn up(&mut self, id: u32) -> Result<Option<usize>, ()> {
        if self.target.is_some_and(|t| t != id) || self.way < 0 {
            return Err(());
        }
        self.target = Some(id);
        let (was, full) = (self.way, self.full());
        self.count[0] = self.count[1];
        if self.count[1] < self.max {
            (self.count[1], self.way) = (self.count[1] + 1, 1);
        }
        Ok(if self.full() && !full { Some(1) } else { (was != 1 && self.way == 1).then_some(0) })
    }

    fn down(&mut self, id: Option<u32>) {
        self.count[0] = self.count[1];
        if self.count[1] > 0 {
            (self.count[1], self.way) = (self.count[1] - 1, -1);
        } else {
            (self.way, self.target) = (0, id);
        }
    }
}

/// 手里的手雷：拿出来 → 能扔 → 拔销 → 扔出去 → 缓一下。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Arm {
    Idle,
    Draw,
    Pull,
    Thrown,
}

pub struct Bomb {
    pub look: Arc<look::Look>,
    pub rig: Rigged,
    arm: Arm,
    since: f64,
    trigger: bool,
    todo: Option<&'static str>,
}

impl Bomb {
    fn new(now: f64, quiet: bool) -> Option<Self> {
        let look = look::look("grenade")?;
        let rig = Rigged::new(look.model.clone(), look.anims.clone(), vec![Controller::new("hand", 0.0)]);
        let arm = if quiet { Arm::Idle } else { Arm::Draw };
        Some(Self { look, rig, arm, since: now, trigger: false, todo: Some("animation.model.draw") })
    }

    /// 走时间；返回 true = 现在扔出去。
    fn step(&mut self, now: f64) -> bool {
        let t = now - self.since;
        let next = match self.arm {
            Arm::Idle if self.trigger => Arm::Pull,
            Arm::Draw if t > 380.0 => Arm::Idle,
            Arm::Pull if t > 1000.0 => Arm::Thrown,
            Arm::Thrown if t > 1000.0 => Arm::Idle,
            _ => return false,
        };
        if next == Arm::Pull {
            (self.trigger, self.todo) = (false, Some("animation.model.throw"));
        }
        // 缓完了还有手雷：重新拿出来一颗
        if next == Arm::Idle && self.arm == Arm::Thrown {
            self.todo = Some("animation.model.draw");
        }
        (self.arm, self.since) = (next, now);
        next == Arm::Thrown
    }

    fn frame(&mut self, now: f64, first: bool, heard: &mut Vec<(String, f32)>) {
        let mut todo = self.todo.take();
        let mut events = Vec::new();
        let handle = |_: usize, c: &mut Controller, set: &geo::AnimSet| {
            if let Some(n) = todo.take() {
                c.restart();
                c.set(set, &[Stage::new(n, Loop::Hold)]);
            }
            if first { Play::Continue } else { Play::Stop }
        };
        self.rig.tick(now / 50.0, handle, &mut events);
        heard.extend(events.into_iter().filter(|e| e.what == geo::What::Sound).map(|e| (e.text.trim_start_matches("pointblank:").to_string(), 1.0)));
    }
}

/// 镜头要跟着动多少：度。
#[derive(Clone, Copy, Default, Debug)]
pub struct Sight {
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
}

pub struct Guns {
    /// 枪的钟，毫秒。
    pub now: f64,
    acc: f64,
    pub main: Option<Held>,
    pub off: Option<Held>,
    pub bomb: Option<Bomb>,
    slot: usize,
    /// 进世界头一次看手里的东西：不放掏枪动作。
    fresh: bool,
    want: Option<(Want, f64)>,
    press: Vec<Press>,
    /// 左键、右键还按着。
    down: [bool; 2],
    sprint: f64,
    pub lean: Lean,
    pub scope_lean: Lean,
    pub spot_lean: Lean,
    pub leap: Leap,
    pub rumble: Rumble,
    pub lock: Lock,
    pub spread: Slide,
    /// 视野拉近（两层缓动）。
    zoom: Ease,
    zoom2: Ease,
    pub zoomed: f32,
    /// 准星张开多大（1..7）。
    cross: Ease,
    wide: f32,
    seen: [f32; 2],
    pub fx: Effects,
    /// 飞着的榴弹、火箭、手雷：权威一侧每刻交过来的样子。
    pub missiles: Vec<shoot::Flying>,
    pub printers: printer::Printers,
    /// 上次告诉权威一侧的：瞄着、忙着。
    told: (bool, bool),
    /// 上一帧画出来的枪口在世界哪里（主手、副手）。
    pub muzzles: [Option<DVec3>; 2],
    /// 枪口的火光等贴在枪上的特效。
    pub flashes: Vec<Flash>,
    pub view: view::View,
    /// 第三人称的身体动作。
    pub body: body::Body,
}

impl Default for Guns {
    fn default() -> Self {
        Self {
            now: 0.0,
            acc: 0.0,
            main: None,
            off: None,
            bomb: None,
            slot: usize::MAX,
            fresh: true,
            want: None,
            press: Vec::new(),
            down: [false; 2],
            sprint: -1e9,
            lean: Lean::new(0.01, 0.1, 1.221_730_5, 0.436_332_32),
            scope_lean: Lean::new(0.06, 0.2, 0.1, 1.0),
            spot_lean: Lean::new(0.005, 0.05, 1.0, 1.0),
            leap: Leap::default(),
            rumble: Rumble::default(),
            lock: Lock::default(),
            spread: Slide::new(180.0),
            zoom: Ease::new(200.0),
            zoom2: Ease::new(200.0),
            zoomed: 0.0,
            cross: Ease::new(100.0),
            wide: 1.0,
            seen: [0.0; 2],
            fx: Effects::default(),
            missiles: Vec::new(),
            printers: Default::default(),
            told: (false, false),
            muzzles: [None; 2],
            flashes: Vec::new(),
            view: view::View::default(),
            body: body::Body::default(),
        }
    }
}

fn gun_id(s: Slot) -> Option<BlockId> {
    s.filter(|s| gun_of(s.id).is_some()).map(|s| s.id)
}

fn is_bomb(s: Slot) -> bool {
    s.is_some_and(|s| s.name() == "grenade")
}

/// 打偏一点。
fn scatter(dir: DVec3, k: f64) -> DVec3 {
    (dir + DVec3::new(motion::rand() - 0.5, motion::rand() - 0.5, motion::rand() - 0.5) * 2.0 * k).normalize()
}

/// 枪这一帧（一刻）要用的外面的东西。
pub struct Link<'a, W> {
    pub g: &'a mut Game,
    pub w: &'a mut W,
    pub fx: &'a mut crate::fx::Fx,
    pub local: &'a mut crate::replica::Local,
    pub replica: &'a mut crate::replica::Replica,
    /// 画面上现在的眼睛。
    pub eye: DVec3,
    /// 画面上现在显示的是第几刻（插值以后的）。
    pub seen: f64,
}

/// 枪口离眼睛再远就不认（人瞬移了，枪口还是上一帧的）。
const MUZZLE: f64 = 3.5;

impl Guns {
    /// 左右键归枪管。
    pub fn armed(&self, inv: &Inventory) -> bool {
        let s = inv.selected_stack();
        gun_id(s).is_some() || is_bomb(s) || s.is_none() && gun_id(inv.offhand).is_some()
    }

    /// 换世界、死了重来。
    pub fn reset(&mut self) {
        *self = Self { now: self.now, told: self.told, ..Self::default() };
    }

    pub fn press(&mut self, k: Press) {
        self.press.push(k);
    }

    /// 松开扳机、不瞄了（打开界面、切到别的窗口）。
    pub fn release(&mut self) {
        let [l, r] = self.down;
        if l {
            self.press.push(Press::Left(false));
        }
        if r {
            self.press.push(Press::Right(false));
        }
    }

    /// 两只手都拿着能双持的枪。
    pub fn dual(&self) -> bool {
        self.off.is_some() && self.main.as_ref().is_some_and(|m| m.b.gun().dual)
    }

    /// 说了算的那把：主手，主手没枪就是副手。
    pub fn operable(&self) -> Option<&Held> {
        self.main.as_ref().or(self.off.as_ref())
    }

    fn hand(&mut self, off: bool) -> &mut Option<Held> {
        if off { &mut self.off } else { &mut self.main }
    }

    /// 要换到快捷栏第几格：先把手里的枪收好。现在就能换的返回第几格，由调用方发动作。
    pub fn select(&mut self, inv: &Inventory, n: usize) -> Option<usize> {
        if inv.carry.is_some() {
            return None; // 抱着东西换不了
        }
        let now = self.now;
        let same = self.slot == inv.selected && self.main.as_ref().map(|m| m.id) == gun_id(inv.selected_stack());
        let Some(m) = self.main.as_mut().filter(|_| same) else {
            return Some(n);
        };
        let leaving = matches!(self.want, Some((Want::Slot(_), _)));
        if n == inv.selected {
            if leaving {
                m.act(now, 0, false, [0.0; 2], &mut Vec::new(), |m, e, o| m.unstow(e, o));
                m.walk = walk::Walk::new(now);
                self.want = None;
            }
        } else if leaving {
            self.want = Some((Want::Slot(n), now));
        } else if self.want.is_none() {
            if self.stow(false) {
                self.want = Some((Want::Slot(n), now));
            } else {
                // 正在打：直接换走
                return Some(n);
            }
        }
        None
    }

    /// 背上 / 腰上的枪：拔出来、收回去。返回 true = 现在就能换，由调用方发动作；手里有枪就先收好再换。
    pub fn holster(&mut self, inv: &Inventory, k: usize) -> bool {
        if self.want.is_some() || !inv.can_draw(k) {
            return false;
        }
        if self.main.is_some() {
            if self.stow(false) {
                self.want = Some((Want::Holster(k), self.now));
            }
            return false;
        }
        true
    }

    /// 滚轮：从正要换去的那格接着算。
    pub fn heading(&self, inv: &Inventory) -> usize {
        match self.want {
            Some((Want::Slot(n), _)) => n,
            _ => inv.selected,
        }
    }

    fn stow(&mut self, off: bool) -> bool {
        let now = self.now;
        let Some(h) = self.hand(off) else { return true };
        let ok = h.act(now, 0, false, [0.0; 2], &mut Vec::new(), |m, e, o| m.stow(e, o));
        if ok {
            h.set_aim(now, false);
            h.m.trigger = false;
        }
        ok
    }

    /// 手里的东西变了没有。
    fn sync(&mut self, p: &Player, inv: &Inventory) {
        let now = self.now;
        let quiet = std::mem::take(&mut self.fresh);
        let here = p.alive() && p.mode != GameMode::Spectator;
        let (hand, side) = (inv.selected_stack().filter(|_| here), inv.offhand.filter(|_| here && off_ok(inv.offhand)));
        let moved = self.slot != inv.selected;
        self.slot = inv.selected;
        if moved {
            self.lean.reset();
            self.scope_lean.reset();
            self.spot_lean.reset();
            self.leap = Leap::default();
            self.lock.down(None);
        }
        for (off, s) in [(false, hand), (true, side)] {
            let id = gun_id(s);
            let old = self.hand(off).as_ref().map(|h| h.id);
            if old == id && (off || !moved || id.is_none()) {
                continue;
            }
            let mut h = s.and_then(|s| Held::new(&s, off, now));
            if !quiet && let Some(h) = &mut h {
                h.act(now, 0, false, [0.0; 2], &mut Vec::new(), |m, e, o| m.draw(e, o));
            }
            *self.hand(off) = h;
            self.flashes.retain(|f| f.off != off);
            if !off && matches!(self.want, Some((Want::Slot(_), _))) {
                self.want = None;
            }
        }
        if is_bomb(hand) != self.bomb.is_some() || is_bomb(hand) && moved {
            self.bomb = if is_bomb(hand) { Bomb::new(now, quiet) } else { None };
        }
        for (off, s) in [(false, hand), (true, side)] {
            if let (Some(h), Some(s)) = (self.hand(off), s)
                && h.tag != s.tag
            {
                h.refresh(&s);
            }
        }
        let both = self.dual();
        for h in [&mut self.main, &mut self.off].into_iter().flatten() {
            h.pair(both);
        }
    }

    /// 交一个动作给权威一侧，当场收它发来的表现，放出来。
    fn act<W: EditWorld>(&mut self, l: &mut Link<W>, a: GunAct) {
        l.local.gun(a, l.g, l.w);
        l.local.effects(l.g, &*l.w, l.replica);
        self.show(l.replica.effects.take(), &l.g.player, l.fx);
    }

    /// 放枪的表现。
    fn show(&mut self, list: Vec<Show>, p: &Player, fx: &mut crate::fx::Fx) {
        let now = self.now;
        let mut rest = Vec::new();
        for s in list {
            match s {
                Show::GunHit { off, muzzle, at, effects } => {
                    for t in effects {
                        if t == "laser" {
                            self.flash(t, off, at.distance(muzzle) as f32);
                        } else {
                            self.fx.tracer(now, t, muzzle, at);
                        }
                    }
                }
                Show::Burst { name, pos, size } => self.fx.burst(now, name, pos, size),
                Show::Smoke { trails, from, to } => {
                    if let Some(kind) = trails.iter().find_map(|t| effects::trail(t)) {
                        self.fx.puff(now, kind, from, to);
                    }
                }
                Show::Rumble { pos, power } => {
                    let far = pos.distance(p.pos).max(1.0);
                    self.rumble.go(now, power as f64 * (-0.2 * far).exp(), 0.5, 1.5, 0.01, 500.0);
                }
                Show::Launch(m) => self.missiles.push(m),
                s => rest.push(s),
            }
        }
        fx.show(rest, p.pos + DVec3::Y * p.eye_height_target() as f64);
    }

    /// 瞄着、忙着没有变，变了告诉权威一侧。
    fn tell<W: EditWorld>(&mut self, l: &mut Link<W>) {
        let now = self.main.as_ref().map_or((false, false), |m| (m.m.aiming, !m.m.st.idle() && m.m.st != St::Draw));
        if now != self.told {
            self.told = now;
            self.act(l, GunAct::Hold { aiming: now.0, busy: now.1 });
        }
    }

    /// 手里那把装的东西变了：照格子里的来。
    fn again(&mut self, off: bool, inv: &Inventory) {
        let s = if off { inv.offhand } else { inv.selected_stack() };
        if let (Some(h), Some(s)) = (self.hand(off), s)
            && h.id == s.id
            && !(h.tag == s.tag && (h.b.endless() || h.m.ammo == h.b.loaded()))
        {
            h.refresh(&s);
        }
    }

    /// 每帧。keys = 现在按着的键；first = 第一人称。
    pub fn frame<W: EditWorld>(&mut self, dt: f64, keys: Keys, l: &mut Link<W>, first: bool) {
        let dt = (dt * 1000.0).min(250.0);
        self.now += dt;
        let now = self.now;
        self.finish(l);
        self.sync(&l.g.player, &l.g.inv);
        self.rumble.frame(now);
        if self.main.is_none() && self.off.is_none() && self.bomb.is_none() {
            self.press.clear();
            (self.down, self.zoomed) = ([false; 2], 0.0);
            return self.tell(l);
        }
        let creative = l.g.player.mode == GameMode::Creative;
        for k in std::mem::take(&mut self.press) {
            self.key(k, l, creative);
        }
        // 状态机每 5 毫秒走一步，帧率低也不会少打
        self.acc += dt;
        let steps = (self.acc / 5.0) as u32;
        self.acc -= steps as f64 * 5.0;
        for i in 0..steps {
            let t = now - self.acc - (steps - 1 - i) as f64 * 5.0;
            for off in [false, true] {
                let Some(mut h) = self.hand(off).take() else { continue };
                let left = if h.m.st == St::Prep { spare(&h.b, &l.g.inv, creative) } else { 0 };
                let p = &l.g.player;
                let mut out = Vec::new();
                h.step(t, left, p.sprinting, [p.x_rot as f64, p.y_rot as f64], &mut out);
                self.done(&mut h, &out, l);
                *self.hand(off) = Some(h);
            }
            let main = self.main.as_ref();
            let aiming = main.is_some_and(|m| m.m.aiming);
            let shooting = aiming && main.is_some_and(|m| m.m.st.firing() && m.b.gun().scope_overlay.is_some());
            self.scope_lean.modify(t, if shooting { 0.01 } else { 1.0 });
            let look = [l.g.player.y_rot as f64, l.g.player.x_rot as f64];
            for lean in [&mut self.lean, &mut self.scope_lean, &mut self.spot_lean] {
                lean.step(t, 5.0, look, aiming);
            }
            if self.bomb.as_mut().is_some_and(|b| b.step(t)) {
                let (eye, dir) = (l.eye, l.g.player.look_vector().as_dvec3());
                self.act(l, GunAct::Throw { eye, dir });
            }
        }
        self.tell(l);
        self.leap.frame(now);
        let p = &mut l.g.player;
        if p.sprinting || keys.sprint && keys.forward && !keys.backward {
            self.sprint = now;
        }
        let aiming = self.main.as_ref().is_some_and(|m| m.m.aiming);
        let slow = p.is_crouching_pose() || p.is_crawling_pose();
        let reloading = [&self.main, &self.off].into_iter().flatten().any(|h| h.m.st.reloading());
        let foot = Foot {
            first,
            ground: p.on_ground,
            sprint: !aiming && !reloading && now - self.sprint <= 120.0,
            moving: keys.forward != keys.backward || keys.left != keys.right,
            slow,
            fwd: keys.forward,
            back: keys.backward,
            left: keys.left && !keys.forward && !keys.backward,
            right: keys.right && !keys.forward && !keys.backward,
            aiming,
            reloading,
            speed: if slow || p.swimming || p.water > 0.0 { 0.6f64.sqrt() } else { 1.0 },
            ..Foot::default()
        };
        let mut heard = Vec::new();
        let mut look = [p.x_rot as f64, p.y_rot as f64];
        for h in [&mut self.main, &mut self.off].into_iter().flatten() {
            let foot = Foot { firing: h.m.st.firing(), drawing: h.m.st == St::Draw, ..foot };
            h.frame(now, &foot, &mut look, &mut heard);
        }
        (p.x_rot, p.y_rot) = (look[0].clamp(-90.0, 90.0) as f32, look[1] as f32);
        if let Some(b) = &mut self.bomb {
            b.frame(now, first, &mut heard);
        }
        for (name, volume) in heard {
            l.fx.sounds.play(SND_PLAYER, &format!("guns.{name}"), Some(l.eye.as_vec3()), volume, 1.0);
        }
        // 弹药以格子里的为准
        for off in [false, true] {
            self.again(off, &l.g.inv);
        }
        let dual = self.dual();
        self.spread.set(now, dual);
        self.spread.frame(now);
        let zoom = self.main.as_ref().map_or(0.0, |m| m.b.far_zoom() * m.aim.value as f32);
        let eased = self.zoom.to(now, zoom);
        self.zoomed = if first { self.zoom2.to(now, eased) } else { 0.0 };
        self.flashes.retain(|f| now - f.at < f.life());
    }

    /// 收枪收完了：换格子、换手。
    fn finish<W: EditWorld>(&mut self, l: &mut Link<W>) {
        let Some((want, since)) = self.want else { return };
        let gone = |h: &Option<Held>| h.as_ref().is_none_or(|h| h.m.st == St::Hidden);
        let late = self.now - since > 12_000.0;
        match want {
            Want::Slot(n) if gone(&self.main) || late => {
                l.g.act(Action::SetCarriedItem { slot: n as i16 }, l.w);
                self.want = None;
            }
            Want::Hands if gone(&self.main) && gone(&self.off) || late => {
                l.g.act(Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO }, l.w);
                // 换完手，两边都重新掏出来
                (self.main, self.off, self.want) = (None, None, None);
            }
            Want::Holster(k) if gone(&self.main) || late => {
                self.act(l, GunAct::Holster { slot: k });
                (self.main, self.want) = (None, None);
            }
            _ => {}
        }
    }

    fn key<W: EditWorld>(&mut self, k: Press, l: &mut Link<W>, creative: bool) {
        let busy = self.want.is_some();
        let dual = self.dual();
        let now = self.now;
        // 左键管副手那把的时候
        let left_off = dual || self.main.is_none();
        match k {
            Press::Left(d) => {
                self.down[0] = d;
                if let Some(b) = &mut self.bomb {
                    b.trigger = d;
                }
                if !d {
                    if let Some(h) = self.hand(left_off) {
                        h.m.trigger = false;
                    }
                } else if !busy {
                    self.fire(left_off, l);
                }
            }
            Press::Right(d) => {
                self.down[1] = d;
                if dual {
                    if d && !busy {
                        self.fire(false, l);
                    } else if !d {
                        self.main.as_mut().unwrap().m.trigger = false;
                    }
                } else if self.main.as_ref().is_some_and(|m| !d || !busy && m.b.sight().can_aim()) {
                    self.main.as_mut().unwrap().set_aim(now, d);
                    self.tell(l);
                }
            }
            Press::Reload if !busy => {
                for off in if dual { vec![true, false] } else { vec![self.main.is_none()] } {
                    self.reload(off, true, l, creative);
                }
            }
            Press::Mode if !busy => {
                let Some(m) = self.main.as_mut().filter(|m| m.b.modes().len() >= 2) else { return };
                if !m.act(now, 0, false, [0.0; 2], &mut Vec::new(), |m, e, o| m.switch(e, o)) {
                    return;
                }
                self.act(l, GunAct::NextMode);
                self.again(false, &l.g.inv);
                self.main.as_mut().unwrap().mode_clip();
            }
            Press::Inspect if !busy && l.g.inv.offhand.is_none() => {
                if let Some(m) = &mut self.main {
                    m.act(now, 0, false, [0.0; 2], &mut Vec::new(), |m, e, o| m.inspect(e, o));
                }
            }
            Press::Scope if !busy => {
                if self.main.as_ref().is_some_and(|m| m.m.aiming) {
                    self.act(l, GunAct::NextScope);
                    self.again(false, &l.g.inv);
                }
            }
            Press::Swap if !busy => {
                // 主手的枪不能双持就不让放到副手去
                if off_ok(l.g.inv.selected_stack()) && self.stow(false) && self.stow(true) {
                    self.want = Some((Want::Hands, now));
                }
            }
            _ => {}
        }
    }

    fn reload<W: EditWorld>(&mut self, off: bool, key: bool, l: &mut Link<W>, creative: bool) {
        let now = self.now;
        let Some(mut h) = self.hand(off).take() else { return };
        if !off && !h.b.gun().dual && l.g.inv.offhand.is_some() {
            if key {
                h.m.say = Some((Say::FreeHand, now + 2000.0));
            }
        } else {
            let mut out = Vec::new();
            let (left, p) = (spare(&h.b, &l.g.inv, creative), &l.g.player);
            h.act(now, left, p.sprinting, [p.x_rot as f64, p.y_rot as f64], &mut out, |m, e, o| m.reload(e, o));
            self.done(&mut h, &out, l);
        }
        *self.hand(off) = Some(h);
    }

    /// 扣扳机。
    fn fire<W: EditWorld>(&mut self, off: bool, l: &mut Link<W>) {
        let now = self.now;
        let Some(mut h) = self.hand(off).take() else { return };
        if h.b.gun().lock_ms == 0.0 || self.lock.full() {
            let p = &l.g.player;
            let mut out = Vec::new();
            h.act(now, 0, p.sprinting, [p.x_rot as f64, p.y_rot as f64], &mut out, |m, e, o| m.fire(e, o));
            self.done(&mut h, &out, l);
        }
        *self.hand(off) = Some(h);
    }

    /// 状态机说发生了什么：该打、该装了，告诉权威一侧。
    fn done<W: EditWorld>(&mut self, h: &mut Held, out: &[Ev], l: &mut Link<W>) {
        for e in out {
            match e {
                Ev::Load(n) => self.act(l, GunAct::Load { off: h.off, count: *n }),
                Ev::Fire => self.shoot(h, l),
                _ => {}
            }
        }
    }

    fn shoot<W: EditWorld>(&mut self, h: &mut Held, l: &mut Link<W>) {
        let b = h.b.clone();
        let g = b.gun();
        let Some(mode) = b.mode() else { return };
        let p = &l.g.player;
        let aiming = h.m.aiming;
        let dir = p.look_vector().as_dvec3();
        let [plain, steady, run] = g.inaccuracy;
        let mut loose = if aiming { steady } else if p.sprinting { run } else { plain };
        if mode.pellets > 0 {
            loose += mode.spread;
        }
        let loose = loose / b.accuracy();
        let (eye, seen) = (l.eye, l.seen);
        let muzzle = self.muzzles[h.off as usize].filter(|m| m.distance(eye) <= MUZZLE).unwrap_or(eye + dir * 2.0);
        let locks = g.lock_ms > 0.0;
        let count = if b.shot().is_some() { 1 } else { mode.pellets.max(1) };
        // 锁定了的火箭直着出去；散布在这掷，画的弹道和打中的是同一条
        let dirs = (0..count).map(|_| if locks { dir } else { scatter(dir, loose) }).collect();
        let target = if locks { self.lock.target } else { None };
        self.act(l, GunAct::Fire { off: h.off, aiming, eye, muzzle, dirs, target, seen });
        for e in b.effects(When::Firing) {
            self.flash(e, h.off, 0.0);
        }
    }

    fn flash(&mut self, name: &'static str, off: bool, len: f32) {
        self.flashes.push(Flash { name, off, at: self.now, roll: (motion::rand_look() * 360.0) as f32, len });
    }

    /// 每刻（20 Hz，权威一侧走完以后）。
    pub fn tick<W: EditWorld>(&mut self, t: &mut Ticked, l: &mut Link<W>) {
        let now = self.now;
        self.fx.tick(now);
        self.show(l.replica.effects.take(), &l.g.player, l.fx);
        if let Some(m) = l.replica.effects.take_missiles() {
            self.missiles = m;
        }
        for h in [&mut self.main, &mut self.off].into_iter().flatten() {
            h.tick();
        }
        self.measure(&l.g.player, t.sprinting);
        let Some(m) = &self.main else {
            return self.lock.down(None);
        };
        let aiming = m.m.aiming;
        if t.jumped {
            self.leap.jump(now, aiming);
        }
        // 锁定：瞄着、闲着、准星指着活的
        let g = m.b.gun();
        if self.lock.way == 0 {
            self.lock.max = (g.lock_ms / 50.0) as u32;
        }
        if aiming && m.m.st.idle() && g.lock_ms > 0.0 {
            let mut bodies = shoot::bodies(&l.g.mobs, l.g.ride, l.eye, 400.0);
            let people = l.replica.entities.people.list().iter().filter(|p| p.player.alive() && p.player.mode != GameMode::Spectator);
            bodies.extend(shoot::people(people.map(|p| (p.id, &p.player)), l.eye, 400.0));
            let id = shoot::trace(&*l.w, &bodies, l.eye, l.g.player.look_vector().as_dvec3(), 400.0, false).mob;
            match id.map(|i| self.lock.up(i)) {
                Some(Ok(ring)) => {
                    if let Some(s) = ring.and_then(|i| g.lock_sounds[i].as_ref()) {
                        l.fx.sounds.play(SND_PLAYER, &format!("guns.{s}"), Some(l.eye.as_vec3()), 1.0, 1.0);
                    }
                }
                _ => self.lock.down(id),
            }
        } else {
            self.lock.down(None);
        }
        // 创造模式打空了自动换弹
        if l.g.player.mode == GameMode::Creative && self.want.is_none() {
            for off in if self.dual() { vec![true, false] } else { vec![false] } {
                if self.hand(off).as_ref().is_some_and(|h| h.m.ammo == 0 && h.m.st.idle()) {
                    self.reload(off, false, l, true);
                }
            }
            self.tell(l);
        }
    }

    /// 第三人称的身体跟着动作走。
    pub fn pose(&mut self, p: &Player, pt: f32) {
        match self.main.as_ref().or(self.off.as_ref()) {
            Some(h) => self.body.update(self.now, h, p, pt),
            None => self.body.clear(),
        }
    }

    /// 画别人看到的自己要用的。
    pub fn grip(&self) -> Option<(&body::Body, f64)> {
        self.operable().map(|_| (&self.body, self.now))
    }

    /// 准星张开多大（getCrosshairExpansionRatio）。
    fn measure(&mut self, p: &Player, sprinting: bool) {
        let Some(h) = self.operable() else { return };
        let shots = h.m.shots;
        let mut k = 1.0 + (p.pos - p.old_pos).with_y(0.0).length() as f32 * 8.0;
        if sprinting {
            k *= 3.0;
        }
        if !p.on_ground {
            k *= 2.4;
        }
        if p.is_crawling_pose() {
            k *= 0.8;
        } else if p.is_crouching_pose() {
            k *= 0.7;
        }
        k += ((p.y_rot - self.seen[0]).abs() + (p.x_rot - self.seen[1]).abs()) * 0.1;
        self.seen = [p.y_rot, p.x_rot];
        if shots > 0 {
            k *= 4.0;
        }
        self.wide = k.clamp(1.0, 7.0);
    }

    /// 该画枪的准星的话，张开多少（0 起）。
    pub fn crosshair(&mut self) -> Option<f32> {
        let h = self.operable()?;
        let on = !h.m.aiming && (h.m.st.firing() || h.m.st.idle());
        let (now, to) = (self.now, self.wide);
        let k = self.cross.to(now, to);
        on.then_some(k.clamp(1.0, 7.0) - 1.0)
    }

    /// 镜头要歪多少（第一人称）。
    pub fn sight(&self) -> Sight {
        let mut s = Sight { roll: (self.rumble.roll * 0.5) as f32, ..Sight::default() };
        let Some(top) = self.leading() else { return s };
        for h in [&self.main, &self.off].into_iter().flatten() {
            let a = h.m.aiming;
            s.roll += (h.shake.roll * if a { 1.5 } else { 1.0 } + h.rumble.roll) as f32;
            s.yaw += (h.shake.yaw * if a { 0.1 } else { 1.0 }) as f32;
        }
        s.roll += self.lean.roll as f32 * 15.0;
        s.yaw += self.lean.yaw as f32 * 15.0;
        let c = top.camera().map(f32::to_degrees);
        Sight { pitch: s.pitch - c.x, yaw: s.yaw - c.y, roll: s.roll - c.z }
    }

    /// 镜头跟着哪把枪的动作：开火的、再是忙着的、再是主手。
    pub fn leading(&self) -> Option<&Held> {
        let held = || [&self.main, &self.off].into_iter().flatten();
        held().find(|h| h.m.st.firing()).or_else(|| held().find(|h| !h.m.st.idle())).or_else(|| held().next())
    }

    /// 瞄着带倍率的镜子：鼠标放慢。
    pub fn careful(&self) -> bool {
        self.main.as_ref().is_some_and(|m| m.m.aiming && (m.b.gun().scope_overlay.is_some() || m.b.pip().is_some()))
    }

    /// 现在该显示的提示（换弹中……）。
    pub fn saying(&self, off: bool) -> Option<&'static str> {
        let h = if off { self.off.as_ref() } else { self.main.as_ref() };
        h?.m.saying(self.now).map(Say::key)
    }
}
