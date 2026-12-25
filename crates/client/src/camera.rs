//! 本地玩家控制 + 相机（原版 MouseHandler.turnPlayer、Camera.alignWithEntity/getMaxZoom、GameRenderer.bobView/calculateFov）。
//!
//! 玩家物理每秒 20 次（`sim::player`），渲染时在两刻之间插值；鼠标转向每帧立即生效（和原版一样）。

use glam::{DVec3, EulerRot, IVec3, Mat4, Quat, Vec3};
use sim::collide::{Blocks, raycast};
use sim::player::{GameMode, Keys, Options};

use crate::game::{Game, Out, TICK};
use crate::guns::{Press, shoot::Field};
use crate::options::Act;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraType {
    FirstPerson,
    ThirdBack,
    ThirdFront,
}

pub struct Controller {
    /// 权威状态（以后归服务端）；下面的都是本地的。
    pub game: Game,
    pub camera_type: CameraType,
    /// 藏进方块时强制成了第三人称（出来时切回第一人称）。
    hide_cam: bool,
    pub opts: Options,
    /// 原版选项 bobView。
    pub bob_view: bool,
    /// 原版选项 fov（度）。
    pub fov: f32,
    /// 原版选项 sensitivity（0..1，默认 0.5）。
    pub sensitivity: f64,
    invert: (bool, bool),
    /// 疾跑、飞行时视野变化的强度（0..1）。
    fov_effect: f32,
    /// 反胃的画面扭曲：(上一刻强度, 这刻强度, 转了多少度, 这刻转速)（LocalPlayer.tickSpinningEffect）。
    nausea: (f32, f32, f32, f32),
    /// “切换”而不是“按住”的键：潜行、疾跑、趴下、攻击、使用。
    toggles: [bool; 5],
    pub keys: Keys,
    mouse: (f64, f64),
    acc: f64,
    pt: f32,
    /// 放置 / 破坏方块。
    pub interact: crate::interact::Interact,
    pub hands: crate::hand::Hands,
    /// 这一刻要打开的界面、要显示的提示。
    pub open: Option<sim::uses::Menu>,
    /// WarBorn：护甲换装声音、夜视仪动画。
    pub warborn: crate::warborn::State,
    /// 望远镜拉近的倍数（1 = 没拉）。
    scope_zoom: f32,
    /// 要打开的背包。
    pub pack: Option<crate::backpack::Where>,
    /// 要开手上工具箱的界面（None = 副手）。
    pub toolbox: Option<Option<usize>>,
    /// 要翻开工程师手册。
    pub manual: bool,
    /// 要打开的口袋电脑（编号）。
    pub pocket: Option<u32>,
    pub survey: Option<u32>,
    /// 要开投影仪界面（副手的？）。
    pub projector: Option<bool>,
    pub say: Option<&'static str>,
    /// say 里 %s / %d 依次填的东西。
    pub say_args: Vec<sim::uses::Arg>,
    /// 带参数的提示（后来的盖掉前面的）、头一次遇到的事的提示（排队）。
    pub note: Option<(&'static str, Vec<String>)>,
    pub tips: Vec<&'static str>,
    /// 骑着的时候空格按了几刻、松开时跳多高。
    charge: u32,
    /// 指南针、时钟的指针：(转到哪, 速度)。
    needle: [(f32, f32); 2],
    /// 镜头长在头上（Real Camera）。
    pub real: crate::realcam::State,
    /// 手里的枪。
    pub guns: crate::guns::Guns,
    /// 子弹最远飞多远：加载出来的范围。
    pub reach: f64,
    /// 轻松建造：状态、设置（从选项抄来）、这一刻排着的点击、左右键按着没有。
    pub eff: crate::effortless::Eff,
    pub eff_cfg: crate::effortless::Config,
    eff_clicks: Vec<crate::effortless::Click>,
    eff_held: [bool; 2],
}

impl Controller {
    pub fn new(pos: DVec3, mode: GameMode) -> Self {
        Self {
            game: Game::new(pos, mode),
            camera_type: CameraType::FirstPerson,
            hide_cam: false,
            opts: Options::default(),
            bob_view: true,
            fov: 70.0,
            sensitivity: 0.5,
            invert: (false, false),
            fov_effect: 1.0,
            nausea: (0.0, 0.0, 0.0, 0.0),
            toggles: [false; 5],
            keys: Keys::default(),
            mouse: (0.0, 0.0),
            acc: 0.0,
            pt: 0.0,
            interact: Default::default(),
            hands: Default::default(),
            open: None,
            pack: None,
            toolbox: None,
            manual: false,
            pocket: None,
            survey: None,
            projector: None,
            warborn: Default::default(),
            scope_zoom: 1.0,
            say: None,
            say_args: Vec::new(),
            note: None,
            tips: Vec::new(),
            charge: 0,
            needle: [(0.5, 0.0), (0.0, 0.0)],
            real: Default::default(),
            guns: Default::default(),
            reach: 256.0,
            eff: crate::effortless::Eff::new(),
            eff_cfg: Default::default(),
            eff_clicks: Vec::new(),
            eff_held: [false; 2],
        }
    }

    /// 从设置里取和操作有关的。
    pub fn apply_options(&mut self, o: &crate::options::Options) {
        self.fov = o.fov as f32;
        self.sensitivity = o.sensitivity;
        self.bob_view = o.bob_view;
        self.invert = (o.invert_x, o.invert_y);
        self.fov_effect = o.fov_effect;
        self.real.cfg = o.real_camera.clone();
        if self.eff_cfg != o.effortless {
            self.eff_cfg = o.effortless.clone();
        }
        self.game.day_speed = o.day_speed;
        self.opts = Options { auto_jump: o.auto_jump, sprint_window: o.sprint_window };
        let new = [o.toggle_sneak, o.toggle_sprint, o.toggle_crawl, o.toggle_attack, o.toggle_use];
        if new != self.toggles {
            // 改了按住 / 切换方式：先全部松开，免得卡在按下状态
            self.toggles = new;
            self.keys = Keys::default();
            self.interact.release_all();
        }
    }

    /// 按下 / 松开一个动作。返回 false = 不归这里管。
    pub fn act(&mut self, a: Act, down: bool) -> bool {
        let set = |k: &mut bool, toggle: bool| match toggle {
            true => *k ^= down,
            false => *k = down,
        };
        let [sneak, sprint, crawl, attack, use_] = self.toggles;
        let (k, it) = (&mut self.keys, &mut self.interact);
        // 拿着枪：左右键归枪管，对着方块用东西改按 G
        if matches!(a, Act::Attack | Act::Use) && self.guns.armed(&self.game.inv) {
            let left = a == Act::Attack;
            self.guns.press(if left { Press::Left(down) } else { Press::Right(down) });
            *(if left { &mut it.attack_down } else { &mut it.use_down }) = false;
            return true;
        }
        // 拿着枪：R 只换弹，不躲闪 / 受身 / 横向跑墙
        if matches!(a, Act::Dodge | Act::Breakfall | Act::HWallRun) && self.guns.armed(&self.game.inv) {
            (k.dodge, k.breakfall, k.hwall) = (false, false, false);
            return true;
        }
        // 轻松建造接管左右键（被动模式下要按着被动建造键）
        if a == Act::EffPassive {
            self.eff.passive_held = down;
            return true;
        }
        if matches!(a, Act::Attack | Act::Use) {
            let i = (a == Act::Use) as usize;
            if !down && self.eff_held[i] {
                self.eff_held[i] = false;
                return true;
            }
            if down && self.eff.active(&self.eff_cfg) && self.game.player.mode != GameMode::Spectator && self.game.inv.carry.is_none() {
                self.eff_held[i] = true;
                self.eff_clicks.push(if i == 0 { crate::effortless::Click::Attack } else { crate::effortless::Click::Use });
                return true;
            }
        }
        match a {
            Act::Forward => k.forward = down,
            Act::Back => k.backward = down,
            Act::Left => k.left = down,
            Act::Right => k.right = down,
            Act::Jump => k.jump = down,
            Act::Sneak => set(&mut k.shift, sneak),
            Act::Sprint => set(&mut k.sprint, sprint),
            Act::Crawl => set(&mut k.crawl, crawl),
            Act::FastRun => k.fast_run = down,
            Act::Dodge => k.dodge = down,
            Act::Breakfall => k.breakfall = down,
            Act::HWallRun => k.hwall = down,
            Act::Cling => k.cling = down,
            Act::Vault => k.vault = down,
            Act::HangDown => k.hang = down,
            Act::WallSlide => k.wall_slide = down,
            Act::WallJump => k.wall_jump = down,
            Act::HideInBlock => k.hide = down,
            Act::QuickTurn => k.quick_turn = down,
            Act::Flipping => k.flip = down,
            Act::Attack => {
                if down {
                    it.press_attack();
                }
                set(&mut it.attack_down, attack);
            }
            Act::Use => {
                if down {
                    it.press_use();
                }
                set(&mut it.use_down, use_);
            }
            Act::Pick if down => it.press_pick(),
            Act::Pick => {}
            Act::Interact if self.guns.armed(&self.game.inv) => {
                if down {
                    it.press_use();
                }
            }
            Act::Reload | Act::FireMode | Act::Inspect | Act::ScopeSwitch if down && self.guns.operable().is_some() => self.guns.press(match a {
                Act::Reload => Press::Reload,
                Act::FireMode => Press::Mode,
                Act::Inspect => Press::Inspect,
                _ => Press::Scope,
            }),
            _ => return false,
        }
        true
    }

    /// 打开界面 / 失去焦点：松开所有按住的键；“切换”开着的保持（原版关界面时也会恢复）。
    pub fn release_all(&mut self) {
        let k = self.keys;
        let [sneak, sprint, crawl, attack, use_] = self.toggles;
        self.keys = Keys { shift: k.shift && sneak, sprint: k.sprint && sprint, crawl: k.crawl && crawl, ..Keys::default() };
        self.interact.attack_down &= attack;
        self.interact.use_down &= use_;
        self.eff_held = [false; 2];
        self.eff.passive_held = false;
        self.guns.release();
    }

    /// 关掉界面时补上还按着的移动键（KeyMapping.setAll）。
    pub fn hold(&mut self, a: Act) {
        let toggled = match a {
            Act::Sneak => self.toggles[0],
            Act::Sprint => self.toggles[1],
            Act::Crawl => self.toggles[2],
            Act::Attack | Act::Use | Act::Pick => true,
            _ => false,
        };
        if !toggled {
            self.act(a, true);
        }
    }

    pub fn cycle_camera(&mut self) {
        self.camera_type = match self.camera_type {
            CameraType::FirstPerson => CameraType::ThirdBack,
            CameraType::ThirdBack => CameraType::ThirdFront,
            CameraType::ThirdFront => CameraType::FirstPerson,
        };
    }

    pub fn cycle_mode(&mut self) {
        let next = match self.game.player.mode {
            GameMode::Survival => GameMode::Creative,
            GameMode::Creative => GameMode::Spectator,
            GameMode::Spectator => GameMode::Survival,
        };
        self.game.player.set_mode(next);
    }

    pub fn mouse(&mut self, dx: f64, dy: f64) {
        self.mouse.0 += dx;
        self.mouse.1 += dy;
    }

    /// 每帧调用：转向、补跑物理 tick、算插值系数。
    pub fn frame(&mut self, dt: f64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        // MouseHandler.turnPlayer
        let ss = self.sensitivity * if self.guns.careful() { 0.24 } else { 0.6 } + 0.2;
        let sens = ss * ss * ss * 8.0;
        let (dx, dy) = std::mem::take(&mut self.mouse);
        if dx != 0.0 || dy != 0.0 {
            let (ix, iy) = self.invert;
            self.game.player.turn(if ix { -dx } else { dx } * sens, if iy { -dy } else { dy } * sens);
        }
        // Seat.clampPassengerYaw：坐着往两边最多转 120 度
        if let Some(yaw) = self.game.seat.and_then(|s| s.yaw) {
            let d = (self.game.player.y_rot - yaw + 180.0).rem_euclid(360.0) - 180.0;
            self.game.player.y_rot += d.clamp(-120.0, 120.0) - d;
        }

        let ready = self.game.ready(w);
        self.take_out();
        if !ready {
            return self.game.wait(dt);
        }
        self.acc += dt;
        let mut n = 0;
        self.interact.look = self.real.look(&self.game.player, 1.0);
        if self.guns.armed(&self.game.inv) {
            (self.interact.attack_down, self.interact.use_down) = (false, false);
        }
        while self.acc >= TICK {
            self.acc -= TICK;
            if n < 10 {
                crate::modclient::world_tick::<modapi::client::event::ClientTickPre>(&self.game.player, &self.game.inv, &self.game.lv);
                // Minecraft.tick：先处理按键（交互），再跑世界（玩家、掉落物、粒子）。
                let alive = self.game.player.alive();
                self.game.player.vitals.asleep = self.game.sleep.is_some();
                // 模组事件的世界信息：这一刻开始时的时刻和每种生物的数量
                self.game.lv.clock = self.game.time.now().floor() as i64;
                self.game.mobs.take_census(&mut self.game.lv);
                if !alive {
                    self.interact.stop_eating(&mut self.game.player);
                } else if self.game.sleep.is_none() {
                    let env = self.game.mob_env();
                    let shift = self.keys.shift && self.game.ride.is_none() && self.game.seat.is_none();
                    self.eff_clicks_tick(shift, w);
                    let mut b = crate::interact::Beasts { mobs: &mut self.game.mobs, env, ride: self.game.ride };
                    self.interact.tick(&mut self.game.player, shift, &mut self.game.inv, w, &mut self.game.lv, &mut b);
                }
                crate::gui::PULL.store(self.interact.pull, std::sync::atomic::Ordering::Relaxed);
                crate::gui::BITE.store(self.interact.bite, std::sync::atomic::Ordering::Relaxed);
                self.eff_preview(w);
                for e in std::mem::take(&mut self.interact.events) {
                    match e {
                        crate::interact::Event::Swing => self.hands.swing.start(),
                        crate::interact::Event::ItemUsed => self.hands.item_used(),
                        crate::interact::Event::ResetSwap => self.hands.reset_swap(),
                        crate::interact::Event::Open(m) => self.open = Some(m),
                        crate::interact::Event::Backpack(w) => self.pack = Some(w),
                        crate::interact::Event::Toolbox(w) => self.toolbox = Some(w),
                        crate::interact::Event::Manual => self.manual = true,
                        crate::interact::Event::Pocket(id) => self.pocket = Some(id),
                        crate::interact::Event::Survey(t) => self.survey = Some(t),
                        crate::interact::Event::Projector(off) => self.projector = Some(off),
                        crate::interact::Event::Sit(s) => (self.game.seat, self.game.ride) = (Some(s), None),
                        crate::interact::Event::Bed(head) => {
                            (self.game.ride, self.game.seat) = (None, None);
                            self.lie_down(head, w);
                        }
                        crate::interact::Event::Ride(id) => (self.game.ride, self.game.seat) = (Some(id), None),
                        crate::interact::Event::Say(k, ref a) => (self.say, self.say_args) = (Some(k), a.clone()),
                        crate::interact::Event::Placed { pos, id } if sim::level::kind(id) == sim::level::Kind::Beehive => self.game.mobs.add_hive(pos),
                        crate::interact::Event::Placed { pos, id } if sim::level::kind(id) == sim::level::Kind::Feeder => {
                            self.game.mobs.feeders.insert(pos);
                        }
                        _ => {}
                    }
                    if let crate::interact::Event::Happy = e {
                        fx.world.puff("happy", self.game.player.pos + glam::DVec3::Y, glam::DVec3::new(0.25, 0.35, 0.25), 12);
                    }
                    if let crate::interact::Event::Crumbs { id, count } = e {
                        fx.world.crumbs(&self.game.player, id, count);
                    }
                    fx.event(&e);
                }
                // 受伤、死亡、重生事件（mod-interaction-events D6），排在玩家每刻事件之前
                crate::hooks::life_tick(&mut self.game.life, &mut self.game.player, &mut self.game.inv, w, &mut self.game.lv, &mut self.interact.note);
                // 客户端发给服务端的消息（mod-interaction-events D12），也在玩家每刻事件之前
                crate::hooks::payload_tick(&mut self.game.player, &mut self.game.inv, w, &mut self.game.lv, &mut self.interact.note);
                // 玩家每刻事件，再客户端每刻事件（mod-client-ui）
                self.game.vehicle_before(&mut crate::game::vehicle::Bridge);
                crate::modclient::after_tick(self.game.ticks, &mut self.game.player, &mut self.game.inv, w, &mut self.game.lv, &mut self.interact.note);
                self.game.vehicle_after(&crate::game::vehicle::Bridge);
                // 函数文件在世界更新之前（vanilla-commands D7）；命令改了时刻，这一刻余下的就按新的算
                crate::vanilla_commands::tick(self, w);
                crate::backpack::work::tick(&mut self.game.pack_work, self.game.ticks, &mut self.game.player, &mut self.game.inv, &mut self.game.lv, &mut self.game.drops.list);
                self.warborn.tick(&mut self.game.player, &self.game.inv, self.game.ticks);
                self.game.carry_tick(w);
                // Carry On：抱着东西慢（创造也慢，slownessInCreative 能关）
                (self.game.player.wings, self.game.player.god) = (self.game.ess.fly, self.game.ess.god);
                self.game.player.quick = (1.0 + self.game.ess.speed as f32 / 100.0).max(0.0);
                self.game.player.burden = self.game.inv.carry.as_ref().map_or(1.0, |l| l.burden_by(&sim::haul::rules(&self.game.lv.hooks), self.game.player.mode == GameMode::Creative));
                self.hands.swing.tick();
                self.steer();
                self.game.sit_tick(&*w, self.keys.shift);
                self.world_tick(w, fx);
                let aim = self.interact.hit().map(|h| h.pos);
                let (before, ground) = self.game.body_tick(w, self.keys, &self.opts, alive, aim, &mut self.interact.note);
                {
                    let p = &mut self.game.player;
                    let jumped = ground && !p.on_ground && p.delta.y > 0.0;
                    let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
                    let mut f = Field { w: &mut *w, lv: &mut self.game.lv, mobs: &mut self.game.mobs, fx: &mut *fx, ride: self.game.ride, eye, reach: self.reach };
                    self.guns.tick(p, &mut self.game.inv, &mut f, jumped);
                }
                let now = self.guns.now;
                self.guns.printers.tick(now, &self.game.lv, &*w, &self.game.player);
                if self.guns.printers.working() {
                    fx.sounds.hold(2, crate::options::SND_PLAYER, "guns.crafting_in_progress", None, 1.0, 1.0);
                }
                self.game.tick_maps(&*w);
                self.hold_things(fx);
                self.game.butcher_tick();
                fx.loops(&self.game.player);
                fx.after_move(&*w, &self.game.player, self.game.player.pos - before);
                let shaking = self.interact.eating.filter(|e| !e.off && e.total() == crate::interact::SHAKE);
                self.hands.shake = shaking.map(|e| e.total() - e.left);
                self.hands.shaker = self.interact.eating.filter(|e| !e.off && e.total() == crate::interact::SHAKER).map(|e| e.total() - e.left);
                self.hands.spear = self.interact.eating.filter(|e| !e.off && e.total() == crate::interact::MOLOTOV).map(|e| e.total() - e.left);
                self.hands.eating = self.interact.eating.filter(|e| !e.off && !e.soap() && shaking.is_none() && self.hands.shaker.is_none() && self.hands.spear.is_none()).map(|e| (e.left, e.total()));
                self.hands.scoping = self.interact.scoping.is_some();
                self.hands.tick(&self.game.player, self.game.inv.selected_stack().map(|s| s.id), self.game.inv.selected_stack().map_or(0, |s| s.tag));
                let grab = self.game.player.mode != GameMode::Spectator && self.game.player.alive();
                fx.world.tick(&*w, &self.game.player, self.game.lv.time);
                let picked = self.game.drops.tick(&*w, &self.game.player, grab, &mut self.game.inv, &mut self.game.lv, self.game.player.mode == GameMode::Creative);
                fx.picked(picked);
                self.game.machine_items(w);
                self.game.inv.tick();
                self.tick_nausea();
                // 这一刻里不管怎么死的，物品栏都在这一刻掉出去（26.3 `ServerPlayer.die` 当场掉，vanilla-parity design.md D3）
                crate::hooks::settle_death(&self.game.player, &mut self.game.inv, &mut self.game.lv);
                crate::modclient::world_tick::<modapi::client::event::ClientTickPost>(&self.game.player, &self.game.inv, &self.game.lv);
                self.game.ticks += 1;
                self.game.pass_time();
                self.take_out();
            }
            n += 1;
        }
        if n > 10 {
            self.acc = 0.0; // 卡太久就不追了
        }
        self.pt = (self.acc / TICK) as f32;
        crate::warborn::zoom(&mut self.scope_zoom, self.interact.scoping.is_some(), self.pt);
        self.game.player.parkour_frame(self.pt);
        // ParCool HideInBlock：藏着时强制第三人称（背后）
        if self.game.player.pk.hiding() {
            if self.camera_type == CameraType::FirstPerson {
                (self.camera_type, self.hide_cam) = (CameraType::ThirdBack, true);
            }
        } else if std::mem::take(&mut self.hide_cam) && self.camera_type == CameraType::ThirdBack {
            self.camera_type = CameraType::FirstPerson;
        }
        {
            let p = &mut self.game.player;
            let eye = p.pos_at(self.pt as f64) + DVec3::Y * p.eye_height_at(self.pt) as f64;
            let mut f = Field { w: &mut *w, lv: &mut self.game.lv, mobs: &mut self.game.mobs, fx: &mut *fx, ride: self.game.ride, eye, reach: self.reach };
            self.guns.frame(dt, self.keys, p, &mut self.game.inv, &mut f, self.camera_type == CameraType::FirstPerson);
            self.guns.pose(p, self.pt);
            let now = self.guns.now;
            for (at, name) in self.guns.printers.frame(now) {
                let k = 1.0 + (fx.sounds.rand() - 0.5) * 0.4;
                fx.sounds.play(crate::options::SND_BLOCK, &format!("guns.{name}"), Some(at), 2.0, k * 0.7);
            }
        }
        let scene = crate::realcam::Scene { player: &self.game.player, pt: self.pt, attack: self.attack(), held: [self.game.inv.selected_stack(), self.game.inv.offhand].map(|s| s.map(|s| s.id)), fov: self.fov };
        self.real.update(self.camera_type == CameraType::FirstPerson && self.game.sleep.is_none() && !self.guns.takes_hands(), &*w, &scene);
    }

    fn attack(&self) -> f32 {
        if self.hands.swing.active || self.hands.swing.old > 0.0 { self.hands.swing.get(self.pt) } else { 0.0 }
    }

    /// Real Camera 正在管的镜头。
    fn real_view(&self) -> Option<&crate::realcam::View> {
        self.real.view.as_ref().filter(|_| self.camera_type == CameraType::FirstPerson && self.game.sleep.is_none() && !self.guns.takes_hands())
    }

    /// 第一人称里画着自己的身体（就不画手了）。
    pub fn shows_body(&self) -> bool {
        self.real_view().is_some_and(|v| !matches!(v.body, crate::realcam::Body::Hands))
    }

    /// 动态准星：视线落点在屏幕上离正中多远（−1..1，y 向上）。
    pub fn crosshair(&self, w: &impl Blocks, cam_pos: DVec3, cam: &gfx::Camera, aspect: f32) -> Option<[f32; 2]> {
        self.real_view().filter(|_| self.real.cfg.dynamic_crosshair)?;
        let at = self.interact.look_at(w, &self.game.player, self.pt as f64);
        let v = cam.view.transform_point3((at - cam_pos).as_vec3());
        let t = (cam.fov_y * 0.5).tan();
        (v.z < -1e-3).then(|| [v.x / (-v.z * t * aspect), v.y / (-v.z * t)])
    }

    /// 手里拿着的会自己动的东西：指南针和时钟转指针；附近蜜蜂的嗡嗡声。
    fn hold_things(&mut self, fx: &mut crate::fx::Fx) {
        let day = self.game.time.now();
        // NeedleDirectionHelper.standardWobbler
        let clock = (day.rem_euclid(24000.0) / 24000.0) as f32;
        let clock = (clock - 0.25).rem_euclid(1.0);
        let clock = clock + ((0.5 - (clock * std::f32::consts::PI).cos() / 2.0) - clock) / 3.0;
        let to = [crate::things::compass(self.game.player.pos, self.game.player.y_rot, crate::things::SPAWN), clock];
        for (n, (to, drag)) in self.needle.iter_mut().zip(to.into_iter().zip([0.8, 0.9])) {
            let d = (to - n.0 + 0.5).rem_euclid(1.0) - 0.5;
            n.1 = (n.1 + d * 0.1) * drag;
            n.0 = (n.0 + n.1).rem_euclid(1.0);
        }
        world::visual::set_frames(crate::things::compass_frame(self.needle[0].0), (self.needle[1].0 * 64.0).round() as u32 % 64);
        // Bee.tick：带着花粉的时不时往下掉一点
        for m in self.game.mobs.list.iter().filter(|m| m.has(sim::mob::flag::NECTAR) && m.alive() && m.pos.distance_squared(self.game.player.pos) < 1024.0) {
            if fx.sounds.rand() < 0.05 {
                for _ in 0..1 + (fx.sounds.rand() * 2.0) as u32 {
                    let (a, b) = (fx.sounds.rand() as f64, fx.sounds.rand() as f64);
                    let at = m.pos + DVec3::new(a * 0.6 - 0.3, m.height() * 0.5, b * 0.6 - 0.3);
                    fx.world.spark(crate::entities::Kind::Nectar, at, DVec3::ZERO, crate::entities::NECTAR);
                }
            }
        }
        // BeeSoundInstance：最近的四只
        let at = self.game.player.pos;
        let mut bees: Vec<_> = self.game.mobs.list.iter().filter(|m| m.kind == sim::mob::Kind::Bee && m.alive()).map(|m| (m.pos.distance_squared(at), m)).filter(|b| b.0 < 256.0).collect();
        bees.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, m) in bees.into_iter().take(4) {
            let speed = (m.pos - m.old).with_y(0.0).length() as f32;
            let base = if m.baby() { 1.1 } else { 0.7 };
            fx.hum(m.id, m.angry(), m.pos, 0.6 * (speed / 0.25).clamp(0.25, 1.0) * 2.0, base + (speed * 2.0).min(0.4));
        }
    }

    /// 准星指着要喂的蜂箱：(几只蜜蜂, 几格蜜, 几份口粮)。
    pub fn hive_care(&self, w: &impl Blocks) -> Option<[u32; 3]> {
        let p = self.interact.hit().filter(|h| h.point.distance_squared(self.game.player.pos) <= 144.0)?.pos;
        let id = w.block(p.x, p.y, p.z);
        if !sim::mob::bee::managed(id) {
            return None;
        }
        let h = self.game.mobs.hives.get(&p);
        Some([h.map_or(0, |h| h.bees.len() as u32), sim::place::num(id, "honey_level"), h.map_or(sim::mob::bee::RATION, |h| h.ration) as u32])
    }

    /// 点了床。
    pub fn lie_down(&mut self, head: IVec3, w: &impl Blocks) {
        self.game.lie_down(head, w);
        self.take_out();
    }

    /// 取走权威一侧要显示的提示，后到的盖掉先到的。
    fn take_out(&mut self) {
        for o in self.game.out.drain(..) {
            match o {
                Out::Say(key, args) => (self.say, self.say_args) = (Some(key), args),
                Out::Note(key, args) => self.note = Some((key, args)),
                Out::Tip(key) => self.tips.push(key),
            }
        }
    }

    /// 死亡界面点了重生：换一副新身体，手、挖掘、枪都重新来。
    pub fn respawn(&mut self) {
        self.game.respawn();
        self.hands = Default::default();
        self.interact = Default::default();
        self.guns.reset();
    }

    /// 骑着：按住空格蓄力、松开起跳。
    fn steer(&mut self) {
        if self.game.ride.is_none() {
            return;
        }
        let k = self.keys;
        let jump = if k.jump {
            self.charge += 1;
            0.0
        } else {
            // LocalPlayer.aiStep：0.1 一刻涨到 1，按太久又回落到 0.8；AbstractHorse.onPlayerJump：至少 0.4
            let n = std::mem::take(&mut self.charge) as f32;
            let p = if n < 10.0 { n * 0.1 } else { 0.8 + 2.0 / (n - 9.0) * 0.1 };
            if n == 0.0 { 0.0 } else if p >= 0.9 { 1.0 } else { 0.4 + 0.4 * p / 0.9 }
        };
        self.game.steer(k, jump);
    }

    /// 世界走一刻：`Game` 先走、先结算，再照事件表放声音和粒子。
    fn world_tick(&mut self, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        let aim = self.interact.hit().map(|h| h.pos);
        if let Some(looks) = self.game.world_tick(w, self.keys.shift, aim, &mut self.interact.note) {
            crate::home::cc::set_looks(looks);
        }
        // 处理器交出的挥手命令（mod-interaction-events D10）
        crate::hooks::swing_cmds(&self.game.lv, &mut self.hands);
        // 先结算（扣血、击退、掉落物），再照事件表放声音和粒子
        let shows = self.game.settle(&crate::interact::Sight(&*w));
        let p = &self.game.player;
        fx.show(shows, p.pos, p.pos + DVec3::Y * p.eye_height_target() as f64);
        self.game.rain_on(&*w);
        fx.lids.tick(|p| w.block(p.x, p.y, p.z));
        fx.home.tick(&self.game.lv, |p| w.block(p.x, p.y, p.z), self.game.player.pos + DVec3::Y * self.game.player.eye_height_target() as f64, &mut fx.world, &mut fx.sounds);
        crate::ambient::tick(&*w, &self.game.lv, &mut fx.world, &mut fx.sounds, self.game.player.pos.floor().as_ivec3());
        crate::ieanim::tick(&self.game.lv, |p| w.block(p.x, p.y, p.z), &mut fx.world, &mut fx.sounds, self.game.player.pos + DVec3::Y * self.game.player.eye_height_target() as f64);
    }

    /// 这一帧准星指着的方块（画选中框用；原版每帧也 pick 一次，用帧内插值的位置）。旁观模式不显示。
    pub fn frame_hit(&self, w: &impl Blocks) -> Option<sim::collide::BlockHit> {
        if self.game.player.mode == GameMode::Spectator {
            return None;
        }
        crate::interact::pick(w, &self.game.player, self.pt as f64, self.real_view().and_then(|_| self.real.look(&self.game.player, self.pt))).filter(|_| !self.interact.off_block())
    }

    pub fn column(&self) -> (i32, i32) {
        ((self.game.player.pos.x.floor() as i32) >> 4, (self.game.player.pos.z.floor() as i32) >> 4)
    }

    /// 相机位置（世界坐标）和渲染用的相机。
    pub fn camera(&self, w: &impl Blocks) -> (DVec3, gfx::Camera) {
        let p = &self.game.player;
        let pt = self.pt;
        let mut pos = p.pos_at(pt as f64) + DVec3::new(0.0, p.eye_height_at(pt) as f64, 0.0);
        let (mut y_rot, mut x_rot) = (p.y_rot, p.x_rot);
        if let Some((head, _)) = self.game.sleep {
            pos = head.as_dvec3() + DVec3::new(0.5, 1.1875, 0.5);
            let f = sim::place::facing_of(w.block(head.x, head.y, head.z));
            (y_rot, x_rot) = ([270.0, 90.0, 0.0, 0.0, 0.0, 180.0][f] - 180.0, 0.0);
        }
        if self.camera_type == CameraType::ThirdFront {
            y_rot += 180.0;
            x_rot = -x_rot;
        }
        // 森罗酒馆 CameraAnglesEvent：微醺时镜头左右歪（三条正弦叠起来）
        let tipsy = if p.vitals.has(sim::vitals::Effect::SlightlyTipsy) {
            let t = p.tick_count as f64 + pt as f64;
            ((t / 19.0).sin() * 0.6 + (t / 13.0).cos() * 0.3 + (t / 9.0).sin() * 0.1) as f32
        } else {
            0.0
        };
        // Camera.setRotation：rotationYXZ(π - yRot, -xRot, -roll)，看向 (0,0,-1)。
        let mut q = Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - y_rot.to_radians(), -x_rot.to_radians(), -tipsy.to_radians());
        let first = self.camera_type == CameraType::FirstPerson;
        if first {
            let s = self.guns.sight();
            // ParCool 的第一人称镜头动作（翻滚、后蹬墙跳、横向跑墙、挂杠）
            let (x_rot, roll) = if self.game.sleep.is_none() { crate::parkour::camera(p, pt, x_rot) } else { (x_rot, 0.0) };
            q = Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - (y_rot + s.yaw).to_radians(), -(x_rot + s.pitch).to_radians(), -(s.roll + roll + tipsy).to_radians());
        }
        if let Some(v) = self.real_view() {
            pos += v.shift.as_dvec3();
            q = v.q;
        }
        let forward = (q * Vec3::NEG_Z).as_dvec3();
        if self.camera_type != CameraType::FirstPerson {
            pos -= forward * self.max_zoom(w, pos, forward, 4.0);
        }

        let view = self.shake(pt) * self.nausea_warp(pt) * Mat4::from_quat(q.conjugate());
        let block = pos.floor();
        let cam = gfx::Camera {
            block: IVec3::new(block.x as i32, block.y as i32, block.z as i32),
            frac: (pos - block).as_vec3(),
            view,
            fov_y: {
                let wet = if crate::interact::fluid_at(w, pos).is_some() { 1.0 - self.fov_effect * (1.0 - 0.857_142_87) } else { 1.0 };
                let fov = self.fov * wet * (1.0 + (p.fov_modifier_at(pt) - 1.0) * self.fov_effect) * self.scope_zoom;
                (if first { self.guns.fov(fov) } else { fov }).to_radians()
            },
        };
        (pos, cam)
    }

    /// Camera.getMaxZoom：8 条略微错开的射线，碰到方块就把距离缩短。
    fn max_zoom(&self, w: &impl Blocks, pos: DVec3, forward: DVec3, mut dist: f64) -> f64 {
        for i in 0..8 {
            let o = DVec3::new(((i & 1) * 2 - 1) as f64, ((i >> 1 & 1) * 2 - 1) as f64, ((i >> 2 & 1) * 2 - 1) as f64) * 0.1;
            let from = pos + o;
            let to = from - forward * dist;
            if let Some(hit) = raycast(w, from, to) {
                let d = hit.distance(pos);
                if d < dist {
                    dist = d;
                }
            }
        }
        dist
    }

    /// 镜头晃动：受伤歪一下、死了倒下（bobHurt），再加走路摇晃。
    /// 反胃：效果的渐变（MobEffectInstance.BlendState，进 150 刻、出 20 刻、剩 60 刻就开始出）和转圈（7°/刻）。
    fn tick_nausea(&mut self) {
        let left = self.game.player.vitals.effects.iter().find(|e| e.0 == sim::vitals::Effect::Nausea).map(|e| e.1);
        let n = &mut self.nausea;
        n.0 = n.1;
        let on = left.is_some_and(|l| l > 60);
        n.1 = (n.1 + if on { 1.0 / 150.0 } else { -1.0 / 20.0 }).clamp(0.0, 1.0);
        n.3 = if n.1 > 0.0 { 7.0 } else { 0.0 };
        n.2 += n.3;
    }

    /// GameRenderer.renderLevel 里的扭曲：绕 (0, √2/2, √2/2) 转、横向拉伸 1/skew、再转回来。
    fn nausea_warp(&self, pt: f32) -> Mat4 {
        let n = self.nausea;
        let k = n.0 + (n.1 - n.0) * pt;
        if k <= 0.0 {
            return Mat4::IDENTITY;
        }
        let skew = (5.0 / (k * k + 5.0) - k * 0.04).powi(2);
        let axis = Vec3::new(0.0, std::f32::consts::SQRT_2 / 2.0, std::f32::consts::SQRT_2 / 2.0);
        let a = (n.2 + pt * n.3).to_radians();
        Mat4::from_axis_angle(axis, a) * Mat4::from_scale(Vec3::new(1.0 / skew, 1.0, 1.0)) * Mat4::from_axis_angle(axis, -a)
    }

    fn shake(&self, pt: f32) -> Mat4 {
        let v = &self.game.player.vitals;
        let mut m = Mat4::IDENTITY;
        if v.dead.is_some() {
            let t = (v.death_time as f32 + pt).min(20.0);
            m = Mat4::from_rotation_z((40.0 - 8000.0 / (t + 200.0)).to_radians());
        }
        let hurt = v.hurt_time as f32 - pt;
        if hurt >= 0.0 {
            let len = if v.hurt_len > 0 { v.hurt_len as f32 } else { 10.0 };
            let a = (-((hurt / len).powi(4) * std::f32::consts::PI).sin() * 14.0).to_radians();
            m *= Mat4::from_rotation_y(-v.hurt_dir.to_radians()) * Mat4::from_rotation_z(a) * Mat4::from_rotation_y(v.hurt_dir.to_radians());
        }
        if self.bob_view { m * self.bob_matrix(pt) } else { m }
    }

    /// GameRenderer.bobView：走路时镜头左右摇、上下点。
    pub fn bob_matrix(&self, pt: f32) -> Mat4 {
        let p = &self.game.player;
        let w = p.backwards_walk_dist_at(pt);
        let b = p.bob_at(pt);
        let pi = std::f32::consts::PI;
        Mat4::from_translation(Vec3::new((w * pi).sin() * b * 0.5, -((w * pi).cos() * b).abs(), 0.0))
            * Mat4::from_rotation_z(((w * pi).sin() * b * 3.0).to_radians())
            * Mat4::from_rotation_x((((w * pi - 0.2).cos() * b).abs() * 5.0).to_radians())
    }

    /// 现在拿着的：(物品, 附加信息)。
    fn held(&self) -> Option<(world::BlockId, u32)> {
        self.game.inv.selected_stack().map(|s| (s.id, s.tag))
    }

    /// 第三人称画自己；第一人称画手（旁观模式都不画手）。light = 眼睛那一格的 (天空, 方块) / 15。
    /// 返回两只手拿枪的位置（画了整个人的时候）。
    pub fn entity_vertices(&self, cam_pos: DVec3, out: &mut crate::blockitem::Verts, light: [f32; 2], gui: Option<&mut crate::gui::Gui>, maps: &mut crate::things::Maps) -> Option<[Mat4; 2]> {
        use crate::player_model::{Show, build};
        use crate::realcam::Body;
        let attack = self.attack();
        let held = self.held();
        let (p, pt) = (&self.game.player, self.pt);
        let body = self.real_view().map_or(Body::Hands, |v| v.body);
        let me = crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv);
        let mods = |layers| crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.game.lv.hooks), player: &me, layers };
        if let Body::Bound { place, back, depth } = body {
            let mut own = crate::blockitem::Verts::default();
            build(&mut own, p, pt, p.pos_at(pt as f64), Show::Body, attack, held, None, self.gear(), light, p.y_rot, false, &mods(false));
            crate::realcam::attach(own, out, &place, back, depth);
            return None;
        }
        if self.camera_type == CameraType::FirstPerson && matches!(body, Body::Hands) {
            let gun = self.guns.main.is_some() || self.guns.bomb.is_some() || self.guns.off.is_some() && held.is_none();
            if self.game.player.mode != GameMode::Spectator && self.game.sleep.is_none() && !gun {
                let map = self.game.inv.selected_stack().filter(|s| matches!(s.name(), "filled_map" | "system_pocket_computer")).zip(gui);
                let map = map.map(|(s, gui)| crate::hand::HeldMap { id: s.id, tag: s.tag, both: self.game.inv.offhand.is_none(), pocket: s.name() == "system_pocket_computer", lv: &self.game.lv, gui, maps });
                self.hands.build(out, &self.game.player, self.pt, self.shake(self.pt), light, map, &mods(false));
            }
            return None;
        }
        // 森罗酒馆 PlayerRenderEvent：草丛潜行藏住时不画自己
        if p.hidden {
            return None;
        }
        let show = if p.mode == GameMode::Spectator { Show::Head } else { Show::All };
        Some(build(out, p, pt, cam_pos, show, attack, held, self.guns.grip(), self.gear(), light, p.y_rot + if self.camera_type == CameraType::ThirdFront { 180.0 } else { 0.0 }, self.camera_type != CameraType::FirstPerson, &mods(show == Show::All))).filter(|_| show == Show::All)
    }

    /// 轻松建造：排着的点击（建造会写回世界）。挖了很多格时只留一部分碎屑和声音（原版服务器每格都发，太吵也太卡）。
    fn eff_clicks_tick(&mut self, shift: bool, w: &mut impl crate::interact::EditWorld) {
        let clicks = std::mem::take(&mut self.eff_clicks);
        if clicks.is_empty() {
            return;
        }
        let before = self.game.lv.events.len();
        for c in clicks {
            let (eff, cfg, p, inv) = (&mut self.eff, &self.eff_cfg, &self.game.player, &mut self.game.inv);
            let took = crate::interact::edit(w, &mut self.game.lv, |e| eff.click(c, cfg, p, inv, shift, e));
            if !took {
                match c {
                    crate::effortless::Click::Attack => self.interact.press_attack(),
                    crate::effortless::Click::Use => self.interact.press_use(),
                }
            }
        }
        thin_breaks(&mut self.game.lv.events, before);
    }

    /// 轻松建造的撤销 / 重做（会写回世界）。
    pub fn eff_history(&mut self, redo: bool, w: &mut impl crate::interact::EditWorld) {
        let before = self.game.lv.events.len();
        let shift = self.keys.shift;
        let (eff, cfg, p, inv) = (&mut self.eff, &self.eff_cfg, &self.game.player, &mut self.game.inv);
        crate::interact::edit(w, &mut self.game.lv, |e| if redo { eff.redo(cfg, p, inv, shift, e) } else { eff.undo(cfg, p, inv, shift, e) });
        thin_breaks(&mut self.game.lv.events, before);
    }

    /// 轻松建造的预览（只看不写）。
    fn eff_preview(&mut self, w: &mut impl crate::interact::EditWorld) {
        let held = self.eff_held[0] || self.eff_held[1] || self.interact.attack_down || self.interact.use_down;
        let shift = self.keys.shift;
        let v = crate::interact::Sight(&*w);
        let before = self.game.lv.events.len();
        {
            let mut e = sim::place::Edits::new(&v, &mut self.game.lv);
            self.eff.tick(&self.eff_cfg, &self.game.player, &self.game.inv, shift, held, &mut e);
        }
        self.game.lv.events.truncate(before);
    }

    /// 第一人称时自己的身体只投影子（第三人称时身体本来就画出来了，不用另给）。
    pub fn own_shadow(&self, cam_pos: DVec3, out: &mut crate::blockitem::Verts) -> Option<[Mat4; 2]> {
        if self.camera_type != CameraType::FirstPerson || self.game.player.mode == GameMode::Spectator {
            return None;
        }
        use crate::player_model::{Show, build};
        use crate::realcam::Body;
        let attack = self.attack();
        // 影子：姿势处理器照样走（影子里的手臂跟着变），层不调
        let me = crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv);
        let mods = crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.game.lv.hooks), player: &me, layers: false };
        match self.real_view().map_or(Body::Hands, |v| v.body) {
            Body::Whole => return None,
            // 身体已经画了，只差没画出来的头
            Body::Bound { place, back, .. } => {
                let mut head = crate::blockitem::Verts::default();
                build(&mut head, &self.game.player, self.pt, self.game.player.pos_at(self.pt as f64), Show::Head, attack, None, None, Default::default(), [1.0, 0.0], 0.0, false, &mods);
                crate::realcam::attach(head, out, &place, back, f32::NEG_INFINITY);
                return None;
            }
            Body::Hands => {}
        }
        Some(build(out, &self.game.player, self.pt, cam_pos, Show::All, attack, self.held(), self.guns.grip(), self.gear(), [1.0, 0.0], 0.0, false, &mods))
    }

    pub fn pt(&self) -> f32 {
        self.pt
    }

    /// 背上看得见的：鞘翅、枪。
    pub fn gear(&self) -> crate::curio::Gear {
        let mut g = self.game.inv.gear();
        g.nvg_age = self.warborn.age(self.game.ticks) + self.pt;
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interact::EditWorld;
    use std::collections::HashMap;
    use world::{AIR, BlockId, blocks::reg};

    struct Flat(HashMap<[i32; 3], BlockId>);
    impl Blocks for Flat {
        fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
            self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { world::STONE } else { AIR })
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }
    impl EditWorld for Flat {
        fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
            self.0.extend(list.iter().copied());
            true
        }
    }

    #[test]
    fn sleeping() {
        let r = reg();
        let head = r.with(r.with(r.default_of("red_bed").unwrap(), "facing", "north"), "part", "head");
        let foot = r.with(head, "part", "foot");
        let mut w = Flat(HashMap::from([([0, 64, 0], head), ([0, 64, 1], foot)]));
        let mut c = Controller::new(DVec3::new(2.5, 64.0, 0.5), GameMode::Survival);
        let bed = IVec3::new(0, 64, 0);
        // 白天：只设重生点
        c.game.lv.day = 4000.0;
        c.lie_down(bed, &w);
        assert!(c.game.sleep.is_none() && c.game.spawn.unwrap().0 == bed);
        c.lie_down(bed, &w);
        assert_eq!(c.say, Some("block.minecraft.bed.no_sleep"));
        // 太远
        c.game.player.pos.x = 9.5;
        c.lie_down(bed, &w);
        assert_eq!(c.say, Some("block.minecraft.bed.too_far_away"));
        // 晚上：睡 100 刻到早上，站在床边、面朝床
        c.game.player.pos.x = 2.5;
        c.game.lv.day = 15000.0;
        c.lie_down(bed, &w);
        assert!(c.game.sleep.is_some());
        let mut n = 0;
        // 时间飞快地过，外面看到过了 24000 就叫醒
        let mut t = 15000.0;
        while c.game.sleep.is_some() && n < 200 {
            t += c.game.time_rate(t, [100, 50]);
            c.game.morning = t >= 24000.0;
            c.game.sleep_tick(&mut w);
            n += 1;
        }
        assert_eq!(n, 82);
        assert_eq!([5000.0, 15000.0, 23600.0].map(|t| c.game.time_rate(t, [100, 50])), [1.0, 0.5, 1.0]);
        let p = c.game.player.pos;
        assert!(c.game.sleep.is_none() && p.y == 64.0 && (p.x - 0.5).abs() <= 1.0 && (p.z - 0.5).abs() <= 2.0, "{p}");
        // 死了在床边重生；床没了回出生点
        c.game.player.pos = DVec3::new(40.5, 64.0, 40.5);
        c.game.player.hurt(sim::vitals::Cause::Void, 99.0);
        assert!(!c.game.player.alive());
        c.respawn();
        assert!(c.game.find_bed(&w) && c.game.spawned && c.game.player.alive() && c.game.player.vitals.health == 20.0);
        assert!((c.game.player.pos - DVec3::new(0.5, 64.0, 0.5)).length() < 2.5, "{}", c.game.player.pos);
        let lone = Flat(HashMap::new());
        c.respawn();
        assert!(c.game.find_bed(&lone) && !c.game.spawned && c.game.spawn.is_none());
        (c.game.player.pos, c.game.spawned) = (DVec3::new(2.5, 64.0, 0.5), true);
        // 头顶堵着
        w.0.insert([0, 65, 0], world::STONE);
        c.lie_down(bed, &w);
        assert_eq!(c.say, Some("block.minecraft.bed.obstructed"));
    }
}

/// 一批里挖掉的格子：碎屑和破坏声最多留 64 个（均匀挑）。
fn thin_breaks(events: &mut Vec<sim::level::Event>, from: usize) {
    const KEEP: usize = 64;
    let n = events[from..].iter().filter(|e| matches!(e, sim::level::Event::Broke { .. })).count();
    if n <= KEEP {
        return;
    }
    let (mut i, mut k) = (0usize, 0usize);
    events.retain(|e| {
        i += 1;
        if i <= from || !matches!(e, sim::level::Event::Broke { .. }) {
            return true;
        }
        k += 1;
        (k - 1) * KEEP / n != k * KEEP / n
    });
}

