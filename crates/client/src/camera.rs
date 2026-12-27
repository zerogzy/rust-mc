//! 本地玩家控制 + 相机（原版 MouseHandler.turnPlayer、Camera.alignWithEntity/getMaxZoom、GameRenderer.bobView/calculateFov）。
//!
//! 玩家物理每秒 20 次（`sim::player`），渲染时在两刻之间插值；鼠标转向每帧立即生效（和原版一样）。

use crate::curio::Worn;
use glam::{DVec3, IVec3, Mat4, Vec3};
use modapi::client::camera::{CameraBody, CameraView};
use protocol::game::player::{PlayerCommandAction, ServerboundPlayerCommand};
use protocol::game::types::GameType;
use sim::collide::{Blocks, raycast};
use sim::player::{GameMode, Keys, Options};

use crate::effortless::{Click, Reverted, State, Summary, Took};
use crate::game::{Game, Out};
use crate::guns::{Link, Press};
use crate::options::Act;
use server::building::BuildAct;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraType {
    FirstPerson,
    ThirdBack,
    ThirdFront,
}

pub struct Controller {
    /// 权威状态（以后归服务端）；下面的都是本地的。
    pub game: Game,
    /// 由收到的包更新的世界：画面和声音读它（embedded-server；还没接上的几类仍读 `game`）。
    pub replica: crate::replica::Replica,
    /// 同进程的服务端和本地玩家的连接。
    pub(crate) local: crate::replica::Local,
    pub camera_type: CameraType,
    /// 藏进方块时强制成了第三人称（出来时切回第一人称）。
    hide_cam: bool,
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
    /// 刻速（`tick` 命令）每帧用的状态，见 `tick_rate.rs`。
    pub(crate) rate: crate::tick_rate::State,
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
    /// 权威一侧开了随身的界面、要关掉开着的界面，等 `App` 取走。
    pub open_here: Option<(sim::uses::Menu, world::BlockId, Option<sim::text::Text>)>,
    pub close: bool,
    /// 指南针、时钟的指针：(转到哪, 速度)。
    needle: [(f32, f32); 2],
    /// 模组给的第一人称镜头（`camctl`）。
    pub view: Option<CameraView>,
    /// 手里的枪。
    pub guns: crate::guns::Guns,
    /// 轻松建造：状态、设置（从选项抄来）、这一刻排着的点击、左右键按着没有。
    pub eff: crate::effortless::Eff,
    pub eff_cfg: crate::effortless::Config,
    eff_clicks: Vec<crate::effortless::Click>,
    eff_held: [bool; 2],
    /// 联机时自己的手。
    predictor: crate::predict::blocks::Predictor,
}

impl Controller {
    /// 刚开的世界换一个本地玩家：命令里的名字和 UUID，内嵌的服务端也重新连。
    pub fn set_me(&mut self, me: protocol::GameProfile) -> Result<(), String> {
        self.game.set_me(sim::commands::Me::new(&me.name, me.id.0));
        (self.local, self.replica) = (crate::replica::Local::new(me)?, Default::default());
        Ok(())
    }

    /// 改连网络上的服务器：世界由它走，这边只剩自己的手和身体（openspec 变更 remote-world）。
    pub fn join(&mut self, connection: protocol::ClientConnection, replica: crate::replica::Replica) {
        if let Some(me) = connection.profile() {
            self.game.set_me(sim::commands::Me::new(&me.name, me.id.0));
        }
        self.local.join(connection);
        self.replica = replica;
        self.game.hands_on.outbox = Some(Vec::new());
        self.predictor = Default::default();
        if let Some(l) = &self.replica.login {
            self.game.player.set_mode(match l.common_player_spawn_info.game_type {
                GameType::Creative => GameMode::Creative,
                GameType::Spectator => GameMode::Spectator,
                _ => GameMode::Survival,
            });
        }
    }

    /// 离开网络上的服务器，照 `ClientLevel.disconnect`。已经断了的什么也不做。
    pub fn leave_server(&mut self) {
        if self.local.connection.closed().is_none() {
            self.local.connection.disconnect(protocol::Component::translatable("disconnect.quitting"));
        }
    }

    /// 连着网络上的服务器。
    pub fn remote(&self) -> bool {
        self.local.remote
    }

    /// 服务器传送的照做、回执。
    fn place(&mut self) {
        for accept in self.replica.position.place(&mut self.game.player) {
            let _ = self.local.connection.send(accept);
            self.replica.chunk.pending.teleported();
        }
    }

    /// 准星指得着的别的玩家，照画面上的位置。
    fn see_people(&mut self) {
        self.interact.people.clear();
        self.interact.people.extend(self.replica.entities.people.list().iter().map(|p| (p.id, &p.player)).filter(|(_, p)| p.alive() && p.mode != GameMode::Spectator).map(|(id, p)| (id, p.bbox())));
    }

    /// 联机时手上的一刻：挖、放、打先在自己这边做，要发的发出去（openspec 变更 prediction-blocks）。
    fn predict(&mut self) {
        // 先换快捷栏再放的，换的包要先到
        self.send_actions();
        self.interact.keys = self.keys;
        for r in std::mem::take(&mut self.replica.reverted) {
            self.eff.reverted(r, &self.game.player);
        }
        let shift = self.keys.shift && self.game.ride.is_none() && self.game.seat.is_none();
        self.remote_build(shift);
        let g = &mut self.game;
        // 准星指着画面上的生物
        g.mobs.list.clear();
        g.mobs.list.extend_from_slice(self.replica.entities.mobs());
        g.mobs.pails.clear();
        g.mobs.pails.extend_from_slice(self.replica.entities.pails());
        // 骑没骑着只听服务器的
        g.ride = self.replica.entities.mounts.of(self.replica.own.id());
        if !g.player.alive() {
            return;
        }
        let mut b = crate::interact::Beasts { env: g.mob_env(), mobs: &mut g.mobs, ride: g.ride };
        self.predictor.seen = self.replica.entities.shown(1.0);
        self.predictor.tick(&mut self.interact, &mut g.player, shift, &mut g.inv, &mut self.replica.chunk, &mut g.lv, &mut b);
        if let Some(was) = &self.replica.entities.mounts.driving
            && let Some(m) = g.mobs.get_mut(was.id)
        {
            m.resume(was);
        }
        for p in self.predictor.out.drain(..) {
            // 发不出去的已经断了
            let _ = self.local.connection.send_any(p);
        }
    }

    /// 走完一刻，告诉服务器走到哪了。发不出去的已经断了，原因从连接上收。
    fn report(&mut self) {
        let (to, keys, p) = (&self.local.connection, self.game.hands_on.keys, &self.game.player);
        for c in self.replica.position.commands(p) {
            let _ = to.send(c);
        }
        if let Some(w) = self.replica.position.walk(p, keys) {
            let _ = to.send(w);
        }
        let mount = self.game.driving().and_then(|id| self.game.mobs.get(id)); // 自己驾驶的坐骑，这边算的才是权威的那一份
        if let Some(r) = self.replica.entities.mounts.drove(mount) {
            let _ = to.send(r);
        }
        self.send_actions();
    }

    /// 把攒着的动作发给服务器：背包、容器、换快捷栏、丢东西。挖、放、打在 [`Self::predict`] 里发了；
    /// 老界面的走 `rmc:ui_act`；还没有包的（精妙背包的界面）丢掉。
    fn send_actions(&mut self) {
        let Some(out) = &mut self.game.hands_on.outbox else { return };
        let inventory = &mut self.replica.inventory;
        for a in std::mem::take(out) {
            // 服务器已经关掉的不再回它，不然会关掉刚打开的下一个
            if matches!(a, ::game::Action::ContainerClose { container_id } if container_id != inventory.menu.id) {
                continue;
            }
            if let Some(p) = server::action::write(&a, inventory.state_id, &self.game.lv) {
                // 发不出去的已经断了
                let _ = self.local.connection.send_any(p);
                inventory.sent(&a);
            } else if let ::game::Action::Ui(u) = &a {
                server::payloads::send_ui_from(self.local.connection.handle(), u.clone(), &self.game.lv);
                inventory.sent(&a);
            }
        }
    }

    /// 联机时每帧收完包：动作发出去，背包和开着的容器写进影子。返回服务器让开、关的界面。
    pub fn remote_menus(&mut self) -> Vec<crate::replica::inventory::Screen> {
        // 单人的界面自己开关，这一份只用来核对
        let screens = std::mem::take(&mut self.replica.inventory.screens);
        if !self.local.remote {
            return Vec::new();
        }
        self.send_actions();
        self.replica.inventory.shadow(&mut self.game, &self.replica.items);
        self.replica.screens.shadow(&mut self.game);
        self.replica.block_entities.shadow(self.replica.inventory.menu.id != 0, &mut self.game.lv);
        screens
    }

    /// 这个世界能对局域网开放（openspec 变更 open-to-lan）；开不开放由命令和世界选项页定。
    /// `recipe` = 地形怎么来的，发给来客；None 是不给。
    pub fn set_lan(&mut self, options: server::LanOptions, recipe: Option<server::world::recipe::Recipe>) {
        self.local.server.chunks.offer = recipe.map(server::world::recipe::Offer::new);
        let lan = server::Lan::new(options);
        self.local.server.lan = Some(lan.clone());
        self.game.lan.host = Some(Box::new(lan));
    }

    pub fn new(pos: DVec3, mode: GameMode) -> Self {
        Self {
            game: Game { guns: crate::curio::gun_fits, ..Game::new(pos, mode) },
            replica: Default::default(),
            local: crate::replica::Local::new(protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME)).unwrap_or_else(|e| panic!("单人的服务端建不起来：{e}")),
            camera_type: CameraType::FirstPerson,
            hide_cam: false,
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
            rate: Default::default(),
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
            open_here: None,
            close: false,
            needle: [(0.5, 0.0), (0.0, 0.0)],
            view: None,
            guns: Default::default(),
            eff: crate::effortless::Eff::new(),
            eff_cfg: Default::default(),
            eff_clicks: Vec::new(),
            predictor: Default::default(),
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
        if self.eff_cfg != o.effortless {
            self.eff_cfg = o.effortless.clone();
        }
        self.game.client = ::game::Client { language: o.language.clone(), view_distance: o.render_distance as i32, opts: Options { auto_jump: o.auto_jump, sprint_window: o.sprint_window } };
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

    pub fn mouse(&mut self, dx: f64, dy: f64) {
        self.mouse.0 += dx;
        self.mouse.1 += dy;
    }

    /// `MouseHandler.turnPlayer`：鼠标位移乘上它再交给 `Player::turn`。
    fn turn_scale(&self) -> f64 {
        let ss = self.sensitivity * if self.guns.careful() { 0.24 } else { 0.6 } + 0.2;
        ss * ss * ss * 8.0
    }

    /// 局域网来客进出世界，每帧一次，在 [`Self::frame`] 之前；离开的要写存档，所以由拿着存档的调
    /// （openspec 变更 lan-guests）。`view` = 来客最多看多远。
    pub fn admit(&mut self, save: Option<&mut crate::save::Save>, w: &mut impl crate::interact::EditWorld, view: i32) {
        if !self.local.remote {
            self.local.server.admit(&mut self.game, save, w, view);
        }
    }

    /// 自己脚下的地形还没到，世界里还有来客：世界照走，自己不动。
    fn without_me(&mut self, dt: f64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        self.acc += dt;
        let tick = self.game.lv.tick.seconds_per_tick();
        let n = ((self.acc / tick) as u32).min(10);
        for _ in 0..n {
            self.local.receive(&mut self.game, w);
            let mut t = self.game.tick(w, &mut ::game::NoHost);
            self.local.opened.extend(server::action::opened(&mut self.game, w, &t.others));
            self.local.ticked(&mut self.game, &mut t, &*w, &mut self.replica);
            self.world_ticked(&mut t, w, fx);
        }
        self.acc %= tick;
    }

    /// 每帧调用：转向、补跑物理 tick、算插值系数。
    pub fn frame(&mut self, dt: f64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        let sens = self.turn_scale();
        let (dx, dy) = std::mem::take(&mut self.mouse);
        if (dx != 0.0 || dy != 0.0) && self.game.cmd.engine.watching().is_none() {
            let (ix, iy) = self.invert;
            self.game.player.turn(if ix { -dx } else { dx } * sens, if iy { -dy } else { dy } * sens);
        }
        // Seat.clampPassengerYaw：坐着往两边最多转 120 度
        if let Some(yaw) = self.game.seat.and_then(|s| s.yaw) {
            let d = (self.game.player.y_rot - yaw + 180.0).rem_euclid(360.0) - 180.0;
            self.game.player.y_rot += d.clamp(-120.0, 120.0) - d;
        }

        let ready = if self.local.remote {
            self.news();
            self.place();
            self.replica.position.placed && w.open(self.game.player.pos)
        } else {
            self.game.ready(w)
        };
        self.take_out();
        let guests = self.local.server.has_guests();
        if !ready && !self.local.remote && !guests {
            self.game.wait(dt);
        }
        // 两刻之间改的（面板、按键、读档、等地形时照走的时间）
        self.news();
        if !ready {
            if guests {
                self.without_me(dt, w, fx);
            }
            return;
        }
        self.acc += dt;
        let mut n = 0;
        self.interact.look = crate::camctl::look(self.view.as_ref(), &self.game.player, 1.0);
        if self.guns.armed(&self.game.inv) {
            (self.interact.attack_down, self.interact.use_down) = (false, false);
        }
        // 一刻多长看刻速（`tick rate`），不比 50 毫秒短；多出来的刻在 `rate_frame` 里只跑世界
        let tick = self.game.lv.tick.seconds_per_tick();
        while self.acc >= tick {
            self.acc -= tick;
            if n < 10 {
                crate::modclient::world_tick::<modapi::client::event::ClientTickPre>(&self.game.player, &self.game.inv, &self.game.lv);
                let now = self.game.ticks;
                self.local.receive(&mut self.game, w);
                self.see_people();
                if self.local.remote {
                    self.predict();
                }
                let mut ticked = {
                    let Self { game, interact, keys, eff, eff_cfg, eff_clicks, predictor, .. } = self;
                    if self.local.remote {
                        let events = std::mem::take(&mut predictor.events);
                        game.shadow_tick(w, predictor.hands(), events)
                    } else {
                        let mut host = Local { interact, keys: *keys, eff, eff_cfg, eff_clicks, env: None };
                        let t = game.tick(w, &mut host);
                        self.local.opened.extend(server::action::opened(game, w, &t.others));
                        t
                    }
                };
                if self.local.remote {
                    self.report();
                }
                self.local.ticked(&mut self.game, &mut ticked, &*w, &mut self.replica);
                self.guns_ticked(&mut ticked, w, fx);
                self.ticked(ticked, now, w, fx);
            }
            n += 1;
        }
        if n > 10 {
            self.acc = 0.0; // 卡太久就不追了
        }
        if !self.local.remote {
            self.rate_frame(dt, n.min(10), w, fx);
        }
        self.pt = (self.acc / tick) as f32;
        crate::warborn::zoom(&mut self.scope_zoom, self.game.hands_on.scoping.is_some(), self.pt);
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
            let p = &self.game.player;
            let eye = p.pos_at(self.pt as f64) + DVec3::Y * p.eye_height_at(self.pt) as f64;
            let seen = self.replica.entities.shown(self.pt);
            let mut l = Link { g: &mut self.game, w: &mut *w, fx: &mut *fx, local: &mut self.local, replica: &mut self.replica, eye, seen };
            self.guns.frame(dt, self.keys, &mut l, self.camera_type == CameraType::FirstPerson);
            self.guns.pose(&self.game.player, self.pt);
            let now = self.guns.now;
            for (at, name) in self.guns.printers.frame(now) {
                let k = 1.0 + (fx.sounds.rand() - 0.5) * 0.4;
                fx.sounds.play(crate::options::SND_BLOCK, &format!("guns.{name}"), Some(at), 2.0, k * 0.7);
            }
        }
        let held = [self.game.inv.selected_stack(), self.game.inv.offhand];
        self.view = crate::camctl::update(self.takes_view(), &self.game.lv.hooks, &*w, &self.game.player, self.pt, self.attack(), held, self.fov);
    }

    /// 镜头能交给模组管：第一人称、没在睡觉、手没被枪占着。
    fn takes_view(&self) -> bool {
        self.camera_type == CameraType::FirstPerson && self.game.sleep.is_none() && !self.guns.takes_hands()
    }

    fn attack(&self) -> f32 {
        if self.hands.swing.active || self.hands.swing.old > 0.0 { self.hands.swing.get(self.pt) } else { 0.0 }
    }

    /// 模组正在管的镜头。
    fn mod_view(&self) -> Option<&CameraView> {
        self.view.as_ref().filter(|_| self.takes_view())
    }

    /// 第一人称里画着自己的身体（就不画手了）。
    pub fn shows_body(&self) -> bool {
        self.mod_view().is_some_and(|v| !matches!(v.body, CameraBody::Hands))
    }

    /// 动态准星：视线落点在屏幕上离正中多远（−1..1，y 向上）。
    pub fn crosshair(&self, w: &impl Blocks, cam_pos: DVec3, cam: &gfx::Camera, aspect: f32) -> Option<[f32; 2]> {
        self.mod_view().filter(|v| v.aim_from_eye)?;
        let at = self.interact.look_at(w, &self.game.player, self.pt as f64);
        let v = cam.view.transform_point3((at - cam_pos).as_vec3());
        let t = (cam.fov_y * 0.5).tan();
        (v.z < -1e-3).then(|| [v.x / (-v.z * t * aspect), v.y / (-v.z * t)])
    }

    /// 手里拿着的会自己动的东西：指南针和时钟转指针；附近蜜蜂的嗡嗡声。
    fn hold_things(&mut self, fx: &mut crate::fx::Fx) {
        let day = self.replica.level.clock.now();
        // NeedleDirectionHelper.standardWobbler
        let clock = (day.rem_euclid(24000.0) / 24000.0) as f32;
        let clock = (clock - 0.25).rem_euclid(1.0);
        let clock = clock + ((0.5 - (clock * std::f32::consts::PI).cos() / 2.0) - clock) / 3.0;
        let to = [crate::things::compass(self.game.player.pos, self.game.player.y_rot, self.game.home()), clock];
        for (n, (to, drag)) in self.needle.iter_mut().zip(to.into_iter().zip([0.8, 0.9])) {
            let d = (to - n.0 + 0.5).rem_euclid(1.0) - 0.5;
            n.1 = (n.1 + d * 0.1) * drag;
            n.0 = (n.0 + n.1).rem_euclid(1.0);
        }
        world::visual::set_frames(crate::things::compass_frame(self.needle[0].0), (self.needle[1].0 * 64.0).round() as u32 % 64);
        // Bee.tick：带着花粉的时不时往下掉一点
        for m in self.replica.entities.mobs().iter().filter(|m| m.has(sim::mob::flag::NECTAR) && m.alive() && m.pos.distance_squared(self.game.player.pos) < 1024.0) {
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
        let mut bees: Vec<_> = self.replica.entities.mobs().iter().filter(|m| m.kind == sim::mob::Kind::Bee && m.alive()).map(|m| (m.pos.distance_squared(at), m)).filter(|b| b.0 < 256.0).collect();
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
        let h = self.game.mobs.hives.get(&p); // 权威的那一份：蜂箱里的数归背包和容器那一批
        Some([h.map_or(0, |h| h.bees.len() as u32), sim::place::num(id, "honey_level"), h.map_or(sim::mob::bee::RATION, |h| h.ration) as u32])
    }

    /// 点了床。
    pub fn lie_down(&mut self, head: IVec3, w: &impl Blocks) {
        self.game.lie_down(head, w);
        self.take_out();
    }

    /// 点了起床。世界在服务器上时由它说了才起来（`InBedChatScreen.sendWakeUp`）。
    pub(crate) fn get_up(&mut self, w: &mut impl crate::interact::EditWorld) {
        if !self.local.remote {
            return self.game.wake(w);
        }
        let _ = self.local.connection.send(ServerboundPlayerCommand { id: 0, action: PlayerCommandAction::StopSleeping, data: 0 });
    }

    /// 取走权威一侧要显示的提示，后到的盖掉先到的。
    pub(crate) fn take_out(&mut self) {
        for o in self.game.out.drain(..) {
            match o {
                Out::Say(key, args) => (self.say, self.say_args) = (Some(key), args),
                Out::Note(key, args) => self.note = Some((key, args)),
                Out::Tip(key) => self.tips.push(key),
                Out::Open { menu, state, label } => self.open_here = Some((menu, state, label)),
                Out::Close => self.close = true,
            }
        }
    }

    /// 当场重生：换一副新身体，手、挖掘、枪都重新来。界面上点的走 [`crate::replica::Local::ask_respawn`]。
    #[cfg(test)]
    pub fn respawn(&mut self) {
        self.game.respawn();
        self.reborn();
    }

    /// 服务端说重生了：本地的手、挖掘、枪重新来。
    pub(crate) fn reborn(&mut self) {
        self.hands = Default::default();
        self.interact = Default::default();
        self.guns.reset();
    }

    /// 世界走完一刻以后本地的事：照事件表放声音和粒子，箱盖、机器和环境的动画。世界这一刻没动（`tick freeze`）时什么都不做。
    pub(crate) fn world_ticked(&mut self, t: &mut ::game::Ticked, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        if !t.ran {
            return;
        }
        if let Some(looks) = t.looks.take() {
            crate::home::cc::set_looks(looks);
        }
        // 处理器交出的挥手命令（mod-interaction-events D10）：第一人称只有一套挥手动画，主手副手都让它从头开始
        if let Some(ticks) = t.swing {
            self.hands.swing.start_for(ticks);
        }
        let p = &self.game.player;
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        // 平常 `guns_ticked` 已经放掉了，只走世界的一刻才在这里放
        fx.show(self.replica.effects.take(), eye);
        fx.tick(p.pos);
        fx.lids.tick(|p| w.block(p.x, p.y, p.z));
        let seen = &self.replica.block_entities;
        fx.home.tick(seen, |p| w.block(p.x, p.y, p.z), eye, &mut fx.world, &mut fx.sounds);
        crate::ambient::tick(&*w, &self.game.lv, seen, &self.replica.level.weather, &mut fx.world, &mut fx.sounds, self.game.player.pos.floor().as_ivec3());
        crate::ieanim::tick(&self.game.lv, seen, |p| w.block(p.x, p.y, p.z), &mut fx.world, &mut fx.sounds, eye);
    }

    /// 权威一侧走完一刻以后枪的事：表现、准星、锁定、打印机。
    fn guns_ticked(&mut self, t: &mut ::game::Ticked, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        let p = &self.game.player;
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        // 和眼睛一样取这一刻走完的位置
        let seen = self.replica.entities.shown(1.0);
        self.guns.tick(t, &mut Link { g: &mut self.game, w: &mut *w, fx: &mut *fx, local: &mut self.local, replica: &mut self.replica, eye, seen });
        let now = self.guns.now;
        self.guns.printers.tick(now, &self.replica.block_entities, &*w, &self.game.player);
        if self.guns.printers.working() {
            fx.sounds.hold(2, crate::options::SND_PLAYER, "guns.crafting_in_progress", None, 1.0, 1.0);
        }
    }

    /// 权威一侧走完一刻以后本地的事：声音、粒子、手的动画、模组的客户端每刻事件。`now` = 刚走的是第几刻。
    fn ticked(&mut self, mut t: ::game::Ticked, now: u64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        crate::gui::PULL.store(self.game.hands_on.pull, std::sync::atomic::Ordering::Relaxed);
        crate::gui::BITE.store(self.game.hands_on.bite, std::sync::atomic::Ordering::Relaxed);
        self.eff_preview(w);
        for e in std::mem::take(&mut t.events) {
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
                crate::interact::Event::Say(k, ref a) => (self.say, self.say_args) = (Some(k), a.clone()),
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
        // 客户端每刻事件（mod-client-ui），在玩家每刻事件之后
        crate::modclient::client_tick(&self.game.player, &self.game.inv, &self.game.lv);
        self.warborn.tick(&self.game.inv, now);
        self.hands.swing.tick();
        self.world_ticked(&mut t, w, fx);
        self.hold_things(fx);
        fx.loops(&self.game.player);
        fx.after_move(&*w, &self.game.player, self.game.player.pos - t.before);
        fx.breaking(&*w);
        let shaking = self.game.hands_on.eating.filter(|e| !e.off && e.total() == crate::interact::SHAKE);
        self.hands.shake = shaking.map(|e| e.total() - e.left);
        self.hands.shaker = self.game.hands_on.eating.filter(|e| !e.off && e.total() == crate::interact::SHAKER).map(|e| e.total() - e.left);
        self.hands.spear = self.game.hands_on.eating.filter(|e| !e.off && e.total() == crate::interact::MOLOTOV).map(|e| e.total() - e.left);
        self.hands.eating = self.game.hands_on.eating.filter(|e| !e.off && !e.soap() && shaking.is_none() && self.hands.shaker.is_none() && self.hands.spear.is_none()).map(|e| (e.left, e.total()));
        self.hands.scoping = self.game.hands_on.scoping.is_some();
        self.hands.tick(&self.game.player, self.game.inv.selected_stack().map(|s| s.id), self.game.inv.selected_stack().map_or(0, |s| s.tag));
        fx.world.tick(&*w, &self.game.player, self.game.lv.time);
        // 联机时影子不捡东西，照收到的包放
        let taken = std::mem::take(&mut self.replica.entities.taken);
        fx.picked(if self.local.remote { taken } else { t.picked });
        self.tick_nausea();
        crate::modclient::world_tick::<modapi::client::event::ClientTickPost>(&self.game.player, &self.game.inv, &self.game.lv);
        self.take_out();
    }

    /// 这一帧准星指着的方块（画选中框用；原版每帧也 pick 一次，用帧内插值的位置）。旁观模式不显示。
    pub fn frame_hit(&self, w: &impl Blocks) -> Option<sim::collide::BlockHit> {
        if self.game.player.mode == GameMode::Spectator {
            return None;
        }
        crate::interact::pick(w, &self.game.player, self.pt as f64, crate::camctl::look(self.mod_view(), &self.game.player, self.pt)).filter(|_| !self.interact.off_block())
    }

    pub fn column(&self) -> (i32, i32) {
        ((self.game.player.pos.x.floor() as i32) >> 4, (self.game.player.pos.z.floor() as i32) >> 4)
    }

    /// 森罗酒馆 CameraAnglesEvent：微醺时镜头左右歪（三条正弦叠起来），度。
    fn tipsy(&self) -> f32 {
        let p = &self.game.player;
        if !p.vitals.has(sim::vitals::Effect::SlightlyTipsy) {
            return 0.0;
        }
        let t = p.tick_count as f64 + self.pt as f64;
        ((t / 19.0).sin() * 0.6 + (t / 13.0).cos() * 0.3 + (t / 9.0).sin() * 0.1) as f32
    }

    /// 第一人称的镜头在朝向之外另加的 (偏航, 俯仰, 侧倾)，度：枪，和 ParCool 的镜头动作（翻滚、后蹬墙跳、横向跑墙、挂杠）。
    fn sway(&self, x_rot: f32) -> [f32; 3] {
        let s = self.guns.sight();
        let (x, roll) = if self.game.sleep.is_none() { crate::parkour::camera(&self.game.player, self.pt, x_rot) } else { (x_rot, 0.0) };
        [s.yaw, x - x_rot + s.pitch, s.roll + roll]
    }

    /// 录制前补视角要知道的（render-thread D5）。`used`：到这一帧为止的鼠标累计，[`Self::frame`] 已经转过了。
    /// 不是第一人称，或者镜头不是鼠标说了算（旁观附身、睡觉、坐着有转角限制、模组接管）时没有。
    pub fn aim(&self, used: [f64; 2]) -> Option<crate::late::Aim> {
        let g = &self.game;
        let held = g.cmd.engine.watching().is_some() || g.sleep.is_some() || g.seat.is_some_and(|s| s.yaw.is_some()) || self.mod_view().is_some();
        if self.camera_type != CameraType::FirstPerson || held {
            return None;
        }
        let look = [g.player.y_rot, g.player.x_rot];
        let [yaw, pitch, roll] = self.sway(look[1]);
        // `Player::turn` 里一格是 0.15 度
        let k = self.turn_scale() * 0.15;
        let (ix, iy) = self.invert;
        Some(crate::late::Aim { used, degrees: [if ix { -k } else { k }, if iy { -k } else { k }], look, extra: [yaw, pitch, roll + self.tipsy()] })
    }

    /// 相机位置（世界坐标）和渲染用的相机。
    pub fn camera(&self, w: &impl Blocks) -> (DVec3, gfx::Camera) {
        let p = &self.game.player;
        let pt = self.pt;
        let mut pos = p.pos_at(pt as f64) + DVec3::new(0.0, p.eye_height_at(pt) as f64, 0.0);
        let (mut y_rot, mut x_rot) = (p.y_rot, p.x_rot);
        // 旁观者附在别的实体上：从它的眼睛看（commands-entity-actions design.md D7）
        if let Some(v) = self.game.cmd.engine.watching() {
            pos = p.pos_at(pt as f64) + DVec3::Y * v.eye;
            let turn = (v.to.0 - v.from.0 + 180.0).rem_euclid(360.0) - 180.0;
            (y_rot, x_rot) = (v.from.0 + turn * pt, v.from.1 + (v.to.1 - v.from.1) * pt);
        }
        if let Some((head, _)) = self.game.sleep {
            pos = head.as_dvec3() + DVec3::new(0.5, 1.1875, 0.5);
            let f = sim::place::facing_of(w.block(head.x, head.y, head.z));
            (y_rot, x_rot) = ([270.0, 90.0, 0.0, 0.0, 0.0, 180.0][f] - 180.0, 0.0);
        }
        if self.camera_type == CameraType::ThirdFront {
            y_rot += 180.0;
            x_rot = -x_rot;
        }
        let first = self.camera_type == CameraType::FirstPerson;
        let [dy, dx, roll] = if first { self.sway(x_rot) } else { [0.0; 3] };
        let mut q = crate::late::rotation(y_rot + dy, x_rot + dx, roll + self.tipsy());
        if let Some(v) = self.mod_view() {
            pos += v.shift.as_dvec3();
            q = v.rotation;
        }
        let forward = (q * Vec3::NEG_Z).as_dvec3();
        if self.camera_type != CameraType::FirstPerson {
            let far = p.attribute_value(sim::attribute::CAMERA_DISTANCE);
            pos -= forward * self.max_zoom(w, pos, forward, far);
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

    /// 第一人称旁观时附着的那个实体：镜头在它脑袋里，不画（`LevelExtractor` 跳过 `camera.entity()`）。
    pub fn unseen(&self) -> Option<sim::commands::EntityId> {
        self.game.cmd.engine.watching().filter(|_| self.camera_type == CameraType::FirstPerson).map(|w| w.target)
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
        let attack = self.attack();
        let held = self.held();
        let (p, pt) = (&self.game.player, self.pt);
        let body = self.mod_view().map_or(CameraBody::Hands, |v| v.body);
        let me = crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv);
        let mods = |layers| crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.game.lv.hooks), player: &me, layers };
        if let CameraBody::Bound { place, back, depth } = body {
            let mut own = crate::blockitem::Verts::default();
            build(&mut own, p, pt, p.pos_at(pt as f64), Show::Body, attack, held, None, self.gear(), light, p.y_rot, false, &mods(false));
            crate::camctl::attach(own, out, &place, back, depth);
            return None;
        }
        if self.camera_type == CameraType::FirstPerson && matches!(body, CameraBody::Hands) {
            let gun = self.guns.main.is_some() || self.guns.bomb.is_some() || self.guns.off.is_some() && held.is_none();
            if self.game.player.mode != GameMode::Spectator && self.game.sleep.is_none() && !gun {
                let map = self.game.inv.selected_stack().filter(|s| matches!(s.name(), "filled_map" | "system_pocket_computer")).zip(gui);
                let map = map.map(|(s, gui)| crate::hand::HeldMap { id: s.id, tag: s.tag, both: self.game.inv.offhand.is_none(), pocket: s.name() == "system_pocket_computer", lv: &self.game.lv, gui, maps, seen: &self.replica.maps });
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

    /// 轻松建造的撤销 / 重做（会写回世界）。
    pub fn eff_history(&mut self, redo: bool, w: &mut impl crate::interact::EditWorld) {
        let (strategy, reserved, shift) = (self.eff.strategy, self.eff_cfg.reserved, self.keys.shift);
        // 联机时历史在服务器上，做没做成由它说（`effortless:reverted`）
        if self.local.remote {
            return self.send_build(BuildAct::History { redo, strategy, reserved, shift });
        }
        self.game.act(::game::Action::BuildHistory { redo, strategy, reserved, shift }, w);
        let what = self.game.built.take().map(|b| Summary::of(&b, &self.game.player));
        self.eff.reverted(Reverted { redo, what }, &self.game.player);
    }

    fn send_build(&mut self, act: BuildAct) {
        // 先换快捷栏再建的，换的包要先到
        self.send_actions();
        let p = &self.game.player;
        server::payloads::send_build(self.local.connection.handle(), act, p.y_rot, p.x_rot);
    }

    /// 联机时轻松建造的点击：点够了的发给服务器做，提示、声音和复制按自己这边预演的来，照原模组的 `BUILD_CLIENT`。
    fn remote_build(&mut self, shift: bool) {
        for c in std::mem::take(&mut self.eff_clicks) {
            let took = {
                let g = &mut self.game;
                let v = crate::interact::Sight(&self.replica.chunk);
                self.eff.click(c, &self.eff_cfg, &g.player, &g.inv, shift, &mut sim::place::Edits::new(&v, &mut g.lv))
            };
            match (took, c) {
                (Took::Yes, _) => {}
                (Took::No, Click::Attack) => self.interact.press_attack(),
                (Took::No, Click::Use) => self.interact.press_use(),
                (Took::Build(id, b), _) => {
                    let built = self.game.rehearse(&b, &self.replica.chunk);
                    self.eff.built(id, &b.hits, built, &self.eff_cfg, &self.game.player);
                    if b.state != State::Copy {
                        self.send_build(BuildAct::Build(b));
                    }
                }
            }
        }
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
        let attack = self.attack();
        // 影子：姿势处理器照样走（影子里的手臂跟着变），层不调
        let me = crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv);
        let mods = crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.game.lv.hooks), player: &me, layers: false };
        match self.mod_view().map_or(CameraBody::Hands, |v| v.body) {
            CameraBody::Whole => return None,
            // 身体已经画了，只差没画出来的头
            CameraBody::Bound { place, back, .. } => {
                let mut head = crate::blockitem::Verts::default();
                build(&mut head, &self.game.player, self.pt, self.game.player.pos_at(self.pt as f64), Show::Head, attack, None, None, Default::default(), [1.0, 0.0], 0.0, false, &mods);
                crate::camctl::attach(head,out, &place, back, f32::NEG_INFINITY);
                return None;
            }
            CameraBody::Hands => {}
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
        g.look = self.hands.look;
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
        // 照原版：睡够 100 刻时间直接到早上，下一刻叫醒
        c.game.time.set(15000.0);
        while c.game.sleep.is_some() && n < 200 {
            c.game.sleep_tick(&mut w);
            c.game.pass_time();
            n += 1;
        }
        assert_eq!(n, 101);
        assert!(!c.game.out.iter().any(|o| matches!(o, ::game::Out::Say(..))), "原版醒来没有提示");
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

/// 一刻里本地交给权威一侧的：按键变成的动作（openspec 变更 game-tick D1）。
struct Local<'a> {
    interact: &'a mut crate::interact::Interact,
    keys: Keys,
    eff: &'a mut crate::effortless::Eff,
    eff_cfg: &'a crate::effortless::Config,
    eff_clicks: &'a mut Vec<crate::effortless::Click>,
    /// 这一刻开头看到的玩家（动物的反应照它算）。
    env: Option<sim::mob::Env>,
}

impl<W: crate::interact::EditWorld> ::game::Host<W> for Local<'_> {
    fn input(&mut self, g: &mut Game, w: &mut W, awake: bool) {
        self.interact.keys = self.keys;
        if !awake {
            if let Some(a) = self.interact.keys_only() {
                g.act(a, w);
            }
            return;
        }
        let env = g.mob_env();
        self.env = Some(env.clone());
        let shift = self.keys.shift && g.ride.is_none() && g.seat.is_none();
        // 轻松建造的点击：点够了的交给权威一侧做；它不要的还给平常的左右键
        for c in std::mem::take(self.eff_clicks) {
            let took = {
                let v = crate::interact::Sight(&*w);
                self.eff.click(c, self.eff_cfg, &g.player, &g.inv, shift, &mut sim::place::Edits::new(&v, &mut g.lv))
            };
            match took {
                crate::effortless::Took::Yes => {}
                crate::effortless::Took::No => match c {
                    crate::effortless::Click::Attack => self.interact.press_attack(),
                    crate::effortless::Click::Use => self.interact.press_use(),
                },
                crate::effortless::Took::Build(id, b) => {
                    let hits = b.hits.clone();
                    g.act(::game::Action::Build(b), w);
                    self.eff.built(id, &hits, g.built.take(), self.eff_cfg, &g.player);
                }
            }
        }
        let mut b = crate::interact::Beasts { mobs: &mut g.mobs, env, ride: g.ride };
        self.interact.input(&mut g.hands_on, &mut g.player, shift, &mut g.inv, w, &mut g.lv, &mut b);
    }

    fn clicks(&mut self, g: &mut Game, w: &mut W, busy: bool) {
        let env = self.env.take().unwrap_or_else(|| g.mob_env());
        let mut b = crate::interact::Beasts { mobs: &mut g.mobs, env, ride: g.ride };
        let mut whole = crate::interact::Whole { hands: &mut g.hands_on, engine: &mut g.cmd.engine };
        self.interact.clicks(busy, &mut whole, &mut g.player, &mut g.inv, w, &mut g.lv, &mut b);
    }

}
