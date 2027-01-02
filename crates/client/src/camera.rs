//! 本地玩家控制 + 相机（原版 MouseHandler.turnPlayer、Camera.alignWithEntity/getMaxZoom、GameRenderer.bobView/calculateFov）。
//!
//! 玩家物理每秒 20 次（`sim::player`），渲染时在两刻之间插值；鼠标转向每帧立即生效（和原版一样）。

use modapi::client::client_frame::{CalculatePlayerTurn, CameraAngles, ClientFrame, ClientFrameEvent, ComputeCameraAngles, FinalFov, Hotbar, HotbarInput, HotbarTriggered, ModifyFinalFov, PlayerTurn, Ticked};
use modapi::client::event::ClientBus;
use crate::curio::Worn;
use glam::{DVec3, IVec3, Mat4, Vec3};
use modapi::client::camera::{CameraBody, CameraView};
use modapi::client::render::RenderContent;
use protocol::game::player::{PlayerCommandAction, ServerboundPlayerCommand};
use protocol::game::types::GameType;
use sim::collide::{Blocks, raycast};
use sim::player::{GameMode, Keys, Options};

use crate::game::{Game, Out};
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
    /// 原版选项 screenEffectScale、damageTiltStrength。
    screen_effect: f32,
    damage_tilt: f32,
    /// 反胃的画面扭曲：(上一刻强度, 这刻强度, 转了多少度, 这刻转速)（LocalPlayer.tickSpinningEffect）。
    nausea: (f32, f32, f32, f32),
    /// “切换”而不是“按住”的键：潜行、疾跑、趴下、攻击、使用。
    toggles: [bool; 4],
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
    /// 模组把视野乘了多少（1 = 没改）。
    mod_fov: f32,
    /// 要开手上工具箱的界面（None = 副手）。
    pub toolbox: Option<Option<usize>>,
    /// 要翻开工程师手册。
    pub manual: bool,
    pub survey: Option<sim::item::Stack>,
    /// 要开投影仪界面（副手的？）。
    pub projector: Option<bool>,
    pub say: Option<&'static str>,
    /// say 里 %s / %d 依次填的东西。
    pub say_args: Vec<sim::uses::Arg>,
    /// 带参数的提示（后来的盖掉前面的）。
    pub note: Option<(&'static str, Vec<String>)>,
    /// 权威一侧开了随身的界面、要关掉开着的界面，等 `App` 取走。
    pub open_here: Option<(sim::uses::Menu, world::BlockId, Option<sim::text::Text>)>,
    pub close: bool,
    /// 指南针、时钟的指针：(转到哪, 速度)。
    needle: [(f32, f32); 2],
    /// 模组给的第一人称镜头（`camctl`）。
    pub view: Option<CameraView>,
    /// 模组这一帧说了不许疾跑。
    no_sprint: bool,
    /// 攻击键、使用键这一下被模组取消了，还按着。
    mod_held: [bool; 2],
    /// 联机时自己的手。
    pub(crate) predictor: crate::predict::blocks::Predictor,
    /// 旁观附身，见 `spectate.rs`。
    pub(crate) watch: Option<crate::spectate::Watch>,
}

impl Controller {
    /// 刚开的世界换一个本地玩家：命令里的名字和 UUID，内嵌的服务端也重新连。
    pub fn set_me(&mut self, me: protocol::GameProfile) -> Result<(), String> {
        self.game.set_me(sim::commands::Me::new(&me.name, me.id.0));
        (self.local, self.replica, self.watch) = (crate::replica::Local::new(me)?, Default::default(), None);
        Ok(())
    }

    /// 改连网络上的服务器：世界由它走，这边只剩自己的手和身体（openspec 变更 remote-world）。
    pub fn join(&mut self, connection: protocol::ClientConnection, replica: crate::replica::Replica) {
        if let Some(me) = connection.profile() {
            self.game.set_me(sim::commands::Me::new(&me.name, me.id.0));
        }
        self.local.join(connection);
        self.game.lv.client_side = true;
        (self.replica, self.watch) = (replica, None);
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
        let shift = self.keys.shift && self.game.ride.is_none() && self.game.seat.is_none();
        let g = &mut self.game;
        // 准星指着画面上的生物
        g.mobs.list.clear();
        g.mobs.list.extend_from_slice(self.replica.entities.mobs());
        // 骑没骑着只听服务器的
        g.ride = self.replica.entities.mounts.of(self.replica.own.id());
        if !g.player.alive() {
            return;
        }
        let mut b = crate::interact::Beasts { env: g.mob_env(), mobs: &mut g.mobs, ride: g.ride };
        self.predictor.seen = self.replica.entities.shown(1.0);
        self.predictor.tick(&mut self.interact, &mut g.player, shift, &mut g.inv, &mut self.replica.chunk, &mut g.lv, &mut b);
        let chunk = &self.replica.chunk;
        self.replica.block_entities.foresee(self.predictor.placed.drain(..), |p| chunk.block(p.to_array()));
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

    fn send_actions(&mut self) {
        send_actions(&mut self.game, &mut self.replica, &self.local, &mut self.predictor);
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
        self.game.menu.enchantments = self.replica.enchantments.clone();
        // 先把旧页面积下的操作送出，换表以后才确认新版本。确认和点击在同一条可靠有序通道。
        let sync = &mut self.replica.recipe_sync;
        if sync.revision != sync.acknowledged {
            let _ = self.local.connection.send(protocol::game::inventory::ServerboundRecipeRevision { revision: sync.revision });
            sync.acknowledged = sync.revision;
        }
        self.game.lv.recipes = self.replica.recipes.clone();
        if !self.game.menu.recipes.same(&self.replica.recipes) {
            let result = self.game.menu.result.take();
            self.game.menu.set_recipes(&self.replica.recipes, &self.game.inv);
            self.game.menu.result = result;
        }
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
            game: Game::new(pos, mode),
            replica: Default::default(),
            local: crate::replica::Local::new(protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME)).unwrap_or_else(|e| panic!("单人的服务端建不起来：{e}")),
            camera_type: CameraType::FirstPerson,
            hide_cam: false,
            bob_view: true,
            fov: 70.0,
            sensitivity: 0.5,
            invert: (false, false),
            fov_effect: 1.0,
            screen_effect: 1.0,
            damage_tilt: 1.0,
            nausea: (0.0, 0.0, 0.0, 0.0),
            toggles: [false; 4],
            keys: Keys::default(),
            mouse: (0.0, 0.0),
            acc: 0.0,
            rate: Default::default(),
            pt: 0.0,
            interact: Default::default(),
            hands: Default::default(),
            open: None,
            toolbox: None,
            manual: false,
            survey: None,
            projector: None,
            mod_fov: 1.0,
            say: None,
            say_args: Vec::new(),
            note: None,
            open_here: None,
            close: false,
            needle: [(0.5, 0.0), (0.0, 0.0)],
            view: None,
            no_sprint: false,
            mod_held: [false; 2],
            predictor: Default::default(),
            watch: None,
        }
    }

    /// 从设置里取和操作有关的。
    pub fn apply_options(&mut self, o: &crate::options::Options) {
        self.fov = o.fov as f32;
        self.sensitivity = o.sensitivity;
        self.bob_view = o.bob_view;
        self.invert = (o.invert_x, o.invert_y);
        self.fov_effect = o.fov_effect;
        (self.screen_effect, self.damage_tilt) = (o.screen_effect, o.damage_tilt);
        let left_handed = o.main_hand == crate::options::MainHand::Left;
        self.game.client = ::game::Client { language: o.language.clone(), view_distance: o.render_distance as i32, left_handed, opts: Options { auto_jump: o.auto_jump, sprint_window: o.sprint_window } };
        self.game.player.left_handed = left_handed;
        if self.remote() {
            // 照 `Options.broadcastOptions`；发不出去是断了，每帧收包时会报
            let c = &mut self.local.connection;
            let (main_hand, particle_status) = o.told();
            let told = protocol::ClientInformation { language: o.language.clone(), view_distance: o.render_distance as u8, main_hand, particle_status, ..c.information().clone() };
            let _ = c.broadcast_client_information(told);
        }
        let new = [o.toggle_sneak, o.toggle_sprint, o.toggle_attack, o.toggle_use];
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
        let [sneak, sprint, attack, use_] = self.toggles;
        let (k, it) = (&mut self.keys, &mut self.interact);
        // 模组接管的那一下（InputEvent.InteractionKeyMappingTriggered）：按下时取消了的，松开也不往下走
        if matches!(a, Act::Attack | Act::Use) {
            let i = (a == Act::Use) as usize;
            if !down && std::mem::take(&mut self.mod_held[i]) {
                return true;
            }
            if down && self.game.player.mode != GameMode::Spectator && !self.game.inv.hands.busy && crate::modclient::interaction_key(i == 0, &self.game.player, &self.game.inv, &self.game.lv) {
                self.mod_held[i] = true;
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
            _ => return false,
        }
        true
    }

    /// 打开界面 / 失去焦点：松开所有按住的键；“切换”开着的保持（原版关界面时也会恢复）。
    pub fn release_all(&mut self) {
        let k = self.keys;
        let [sneak, sprint, attack, use_] = self.toggles;
        self.keys = Keys { shift: k.shift && sneak, sprint: k.sprint && sprint, ..Keys::default() };
        self.interact.attack_down &= attack;
        self.interact.use_down &= use_;
        self.mod_held = [false; 2];
    }

    /// 关掉界面时补上还按着的移动键（KeyMapping.setAll）。
    pub fn hold(&mut self, a: Act) {
        let toggled = match a {
            Act::Sneak => self.toggles[0],
            Act::Sprint => self.toggles[1],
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
        let mut turn = PlayerTurn { mouse_sensitivity: self.sensitivity };
        ClientBus::of(&self.game.lv.hooks).fire::<CalculatePlayerTurn>(&mut turn);
        let ss = turn.mouse_sensitivity * 0.6 + 0.2;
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
        if (dx != 0.0 || dy != 0.0) && self.watch.is_none() {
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
            let pos = self.game.player.pos;
            self.replica.position.placed && w.open(pos) && !self.local.beside.as_ref().is_some_and(|b| b.landing(pos))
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
        // 收完包、走刻之前办模组交给客户端的任务，照 `Minecraft.runTick` 的先后
        jvmbridge::run_client_tasks();
        if !ready {
            if guests {
                self.without_me(dt, w, fx);
            }
            return;
        }
        self.acc += dt;
        let mut n = 0;
        self.interact.look = crate::camctl::look(self.view.as_ref(), &self.game.player, 1.0);
        let mut ran = Vec::new();
        // 一刻多长看刻速（`tick rate`），不比 50 毫秒短；多出来的刻在 `rate_frame` 里只跑世界
        let tick = self.game.lv.tick.seconds_per_tick();
        while self.acc >= tick {
            self.acc -= tick;
            if n < 10 {
                self.mod_tick::<modapi::client::event::ClientTickPre>(&*w);
                self.local.receive(&mut self.game, w);
                self.see_people();
                if self.local.remote {
                    self.predict();
                }
                let mut ticked = {
                    let Self { game, interact, keys, predictor, .. } = self;
                    if self.local.remote {
                        let events = std::mem::take(&mut predictor.events);
                        game.shadow_tick(w, predictor.hands(), events)
                    } else {
                        let mut host = Local { interact, keys: *keys, env: None };
                        let t = game.tick(w, &mut host);
                        self.local.opened.extend(server::action::opened(game, w, &t.others));
                        t
                    }
                };
                if self.local.remote {
                    self.report();
                }
                self.local.ticked(&mut self.game, &mut ticked, &*w, &mut self.replica);
                    self.watch_tick();
                ran.push(Ticked { jumped: ticked.jumped, sprinting: self.game.player.sprinting });
                self.game.player.sprinting &= !self.no_sprint;
                self.ticked(ticked, w, fx);
            }
            n += 1;
        }
        if n > 10 {
            self.acc = 0.0; // 卡太久就不追了
        }
        if !self.local.remote {
            self.rate_frame(dt, n.min(10), w, fx);
            // 世界就在这条线程上：模组交给服务端的任务在两刻之间办
            let left = std::time::Duration::from_secs_f64((tick - self.acc).max(0.0));
            self.game.run_mod_tasks(w, std::time::Instant::now() + left);
        }
        self.pt = (self.acc / tick) as f32;
        self.compute_fov();
        self.game.player.ext_frame(self.pt);
        // 模组要求从背后看（藏在方块里）
        if RenderContent::of(&self.game.lv.hooks).animation().is_some_and(|a| a.detached(&self.game.player)) {
            if self.camera_type == CameraType::FirstPerson {
                (self.camera_type, self.hide_cam) = (CameraType::ThirdBack, true);
            }
        } else if std::mem::take(&mut self.hide_cam) && self.camera_type == CameraType::ThirdBack {
            self.camera_type = CameraType::FirstPerson;
        }
        self.client_frame(dt, &ran, w);
        let held = [self.game.inv.selected_stack(), self.game.inv.offhand.clone()];
        self.view = crate::camctl::update(self.takes_view(), &self.game.lv.hooks, &*w, &self.game.player, self.pt, self.attack(), held, self.fov);
    }

    /// 模组的每帧事件（pointblank-mod）。
    fn client_frame(&mut self, dt: f64, ticks: &[Ticked], w: &mut impl crate::interact::EditWorld) {
        self.no_sprint = false;
        let hooks = self.game.lv.hooks.clone();
        let bus = ClientBus::of(&hooks);
        if !bus.has::<ClientFrameEvent>() {
            return;
        }
        let p = &self.game.player;
        let eye = p.pos_at(self.pt as f64) + DVec3::Y * p.eye_height_at(self.pt) as f64;
        let seen_tick = self.replica.entities.shown(self.pt);
        let first_person = self.camera_type == CameraType::FirstPerson;
        let mut level = crate::modmodels::Frame { game: &mut self.game, w, local: &mut self.local, replica: &mut self.replica, interact: &mut self.interact, predictor: &mut self.predictor, no_sprint: &mut self.no_sprint };
        bus.fire::<ClientFrameEvent>(&mut ClientFrame { dt, partial_tick: self.pt, first_person, keys: self.keys, held: self.mod_held, eye, seen_tick, ticks, level: &mut level });
    }

    /// 换格子、换手之前问模组；真 = 模组自己来。
    pub fn hotbar_taken(&self, input: HotbarInput) -> bool {
        let me = self.me();
        ClientBus::of(&self.game.lv.hooks).fire::<HotbarTriggered>(&mut Hotbar::new(input, &me, self.game.inv.selected))
    }

    fn me(&self) -> crate::modclient::ClientPlayer<'_> {
        crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv)
    }

    /// 镜头能交给模组管：第一人称、没在睡觉、手没被别的模组占着。
    fn takes_view(&self) -> bool {
        self.camera_type == CameraType::FirstPerson && self.game.sleep.is_none() && !crate::modmodels::hands_taken(&self.me())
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
                Out::Open { menu, state, label } => self.open_here = Some((menu, state, label)),
                Out::Close => self.close = true,
            }
        }
    }

    /// 当场重生：换一副新身体，手、挖掘都重新来。界面上点的走 [`crate::replica::Local::ask_respawn`]。
    #[cfg(test)]
    pub fn respawn(&mut self) {
        self.game.respawn();
        self.reborn();
    }

    /// 服务端说重生了：本地的手、挖掘重新来。
    pub(crate) fn reborn(&mut self) {
        self.hands = Default::default();
        self.interact = Default::default();
    }

    /// 世界走完一刻以后本地的事：照事件表放声音和粒子，箱盖、机器和环境的动画。世界这一刻没动（`tick freeze`）时什么都不做。
    pub(crate) fn world_ticked(&mut self, t: &mut ::game::Ticked, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        if !t.ran {
            return;
        }
        // 处理器交出的挥手命令（mod-interaction-events D10）
        if let Some((ticks, off)) = t.swing {
            self.hands.swing.start_for(ticks, off);
        }
        let p = &self.game.player;
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        fx.show(self.replica.effects.take(), eye);
        self.game.lv.clouds.iter().for_each(|c| fx.world.cloud(c, eye));
        self.replica.entities.tick_arrows(|at, color, n| fx.world.arrow_puff(at, color, n, eye));
        self.game.lv.thrown.iter().filter(|t| t.in_water(&*w)).for_each(|t| fx.world.thrown_bubbles(t, eye));
        fx.tick(p.pos);
        fx.lids.tick(|p| w.block(p.x, p.y, p.z));
        let seen = &self.replica.block_entities;
        crate::flushed::tick(&mut fx.flushed);
        crate::ambient::tick(&*w, &self.game.lv, &self.replica.level.weather, &mut fx.world, &mut fx.sounds, self.game.player.pos.floor().as_ivec3());
        crate::ieanim::tick(&self.game.lv, seen, |p| w.block(p.x, p.y, p.z), &mut fx.world, &mut fx.sounds, eye);
    }

    /// 权威一侧走完一刻以后本地的事：声音、粒子、手的动画、模组的客户端每刻事件。
    fn ticked(&mut self, mut t: ::game::Ticked, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        let using = self.game.hands_on.eating.as_ref().map_or(0, |e| (e.using().0 as u64) << 32 | (e.using().1 as u64 + 1));
        crate::gui::USING.store(using, std::sync::atomic::Ordering::Relaxed);
        for e in std::mem::take(&mut t.events) {
            match e {
                crate::interact::Event::Swing => self.hands.swing.start(),
                crate::interact::Event::SwingOff => self.hands.swing.start_off(),
                crate::interact::Event::ItemUsed => self.hands.item_used(false),
                crate::interact::Event::ItemUsedOff => self.hands.item_used(true),
                crate::interact::Event::ResetSwap => self.hands.reset_swap(),
                crate::interact::Event::Open(m) => self.open = Some(m),
                crate::interact::Event::Toolbox(w) => self.toolbox = Some(w),
                crate::interact::Event::Manual => self.manual = true,
                crate::interact::Event::Survey(ref s) => self.survey = Some(s.clone()),
                crate::interact::Event::Projector(off) => self.projector = Some(off),
                crate::interact::Event::Say(k, ref a) => (self.say, self.say_args) = (Some(k), a.clone()),
                _ => {}
            }
            if let crate::interact::Event::Crumbs { id, count } = e {
                fx.world.crumbs(&self.game.player, id, count);
            }
            fx.event(&e);
        }
        // 客户端每刻事件（mod-client-ui），在玩家每刻事件之后
        crate::modclient::client_tick(&self.game.player, &self.game.inv, &self.game.lv);
        self.hands.swing.tick();
        self.world_ticked(&mut t, w, fx);
        self.hold_things(fx);
        fx.loops(&self.game.player);
        fx.after_move(&*w, &self.game.player, self.game.player.pos - t.before);
        fx.breaking(&*w);
        self.hands.eating = self.game.hands_on.eating.filter(|e| !e.still()).map(|e| (e.off, e.left, e.total()));
        self.hands.scoping = self.game.hands_on.scoping.is_some();
        self.hands.tick(&self.game.player, self.game.inv.selected, self.game.inv.selected_stack());
        // 副手的由模组画的，引擎不画它
        self.hands.tick_off(self.game.inv.offhand.clone().filter(|s| !crate::modmodels::owns_hand(Some(s.clone()), true)));
        fx.world.tick(&*w, &self.game.player, self.game.lv.time);
        self.mob_particles(&*w, fx);
        // 联机时影子不捡东西，照收到的包放
        let taken = std::mem::take(&mut self.replica.entities.taken);
        fx.picked(if self.local.remote { taken } else { t.picked });
        self.tick_nausea();
        self.mod_tick::<modapi::client::event::ClientTickPost>(&*w);
        self.take_out();
    }

    /// 生物每刻自己放的粒子（`aiStep` 里只在客户端做的那一段）。
    fn mob_particles(&self, w: &impl Blocks, fx: &mut crate::fx::Fx) {
        let p = &self.game.player;
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        for m in self.replica.entities.mobs().iter().filter(|m| m.alive()) {
            let Some(class) = sim::mob::types::get(m.kind).map(|t| &t.builder.class) else { continue };
            let mut put = Vec::new();
            let mut random = || fx.sounds.rand() as f64;
            // `Entity.spawnSprintParticle`；速度没有同步，用这一刻挪的算（走路的地面摩擦 0.6 × 0.91）
            let vel = (m.pos - m.old) * 0.546;
            if class.sprint_particle.is_some_and(|f| f(vel, &mut random)) {
                let on = (m.pos - DVec3::Y * 0.2).floor().as_ivec3();
                let at = m.pos + DVec3::new((random() - 0.5) * m.width(), 0.1, (random() - 0.5) * m.width());
                let block = sim::particle::ParticleCmd { particle: world::Identifier::of("minecraft", "block").expect("原版的名字"), color: None, scale: 1.0, thing: Some(w.block(on.x, on.y, on.z)), pos: at, count: 0, dist: DVec3::new(vel.x * -4.0, 1.5, vel.z * -4.0), speed: 1.0 };
                put.push(block);
            }
            if let Some(f) = class.client_tick {
                f(m, &mut random, &mut |c| put.push(c));
            }
            put.iter().for_each(|c| fx.world.put_particles(c, eye));
        }
    }

    /// 模组的每刻事件。
    fn mod_tick<E>(&mut self, w: &impl crate::interact::EditWorld)
    where
        E: for<'a> modapi::client::event::ClientEvent<Of<'a> = modapi::client::event::TickInfo<'a>>,
    {
        let keys = [self.mod_held[0] || self.interact.attack_down, self.mod_held[1] || self.interact.use_down];
        crate::modclient::world_tick::<E>(&self.game.player, &self.game.inv, w, &mut self.game.lv, keys);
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

    /// 镜头在朝向 `[偏航, 俯仰]` 之外另加的 (偏航, 俯仰, 侧倾)，度：模组的第一人称镜头动作（如 ParCool 的翻滚、挂杠）、
    /// 模组改镜头角度的事件（[`ComputeCameraAngles`]）。
    fn sway(&self, first: bool, [y_rot, x_rot]: [f32; 2]) -> [f32; 3] {
        let (mut pitch, mut roll) = (x_rot, 0.0);
        let moves = RenderContent::of(&self.game.lv.hooks).animation().filter(|_| first && self.game.sleep.is_none());
        if let Some((x, r)) = moves.map(|a| a.camera(&self.game.player, self.pt, x_rot)) {
            (pitch, roll) = (x, roll + r);
        }
        let me = self.me();
        let mut ev = CameraAngles { player: &me, partial_tick: self.pt, first_person: first, pitch, yaw: y_rot, roll };
        ClientBus::of(&self.game.lv.hooks).fire::<ComputeCameraAngles>(&mut ev);
        [ev.yaw - y_rot, ev.pitch - x_rot, ev.roll]
    }

    /// 录制前补视角要知道的（render-thread D5）。`used`：到这一帧为止的鼠标累计，[`Self::frame`] 已经转过了。
    /// 不是第一人称，或者镜头不是鼠标说了算（旁观附身、睡觉、坐着有转角限制、模组接管）时没有。
    pub fn aim(&self, used: [f64; 2]) -> Option<crate::late::Aim> {
        let g = &self.game;
        let held = self.watch.is_some() || g.sleep.is_some() || g.seat.is_some_and(|s| s.yaw.is_some()) || self.mod_view().is_some();
        if self.camera_type != CameraType::FirstPerson || held {
            return None;
        }
        let look = [g.player.y_rot, g.player.x_rot];
        // `Player::turn` 里一格是 0.15 度
        let k = self.turn_scale() * 0.15;
        let (ix, iy) = self.invert;
        Some(crate::late::Aim { used, degrees: [if ix { -k } else { k }, if iy { -k } else { k }], look, extra: self.sway(true, look) })
    }

    /// 相机位置（世界坐标）和渲染用的相机。
    /// 每帧问一次模组要多大的视野（mod-client-frame）。
    pub fn compute_fov(&mut self) {
        let bus = modapi::client::event::ClientBus::of(&self.game.lv.hooks);
        let player = crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv);
        let mut ev = modapi::client::viewport::Fov { player: &player, partial_tick: self.pt, fov: self.fov };
        bus.fire::<modapi::client::viewport::ComputeFov>(&mut ev);
        self.mod_fov = (ev.fov / self.fov).clamp(0.01, 3.0);
    }

    pub fn camera(&self, w: &impl Blocks) -> (DVec3, gfx::Camera) {
        let p = &self.game.player;
        let pt = self.pt;
        let mut pos = p.pos_at(pt as f64) + DVec3::new(0.0, p.eye_height_at(pt) as f64, 0.0);
        let (mut y_rot, mut x_rot) = (p.y_rot, p.x_rot);
        // 旁观者附在别的实体上：从它的眼睛看（commands-entity-actions design.md D7）
        if let Some(v) = self.watch_view() {
            (pos, (y_rot, x_rot)) = v;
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
        // Camera.setRotation：rotationYXZ(π - yRot, -xRot, -roll)，看向 (0,0,-1)。
        let first = self.camera_type == CameraType::FirstPerson;
        let [dy, dx, roll] = self.sway(first, [y_rot, x_rot]);
        let mut q = crate::late::rotation(y_rot + dy, x_rot + dx, roll);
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
                let fov = self.fov * wet * (1.0 + (p.fov_modifier_at(pt) - 1.0) * self.fov_effect) * self.mod_fov;
                let mut ev = FinalFov { first_person: first, fov };
                modapi::client::event::ClientBus::of(&self.game.lv.hooks).fire::<ModifyFinalFov>(&mut ev);
                ev.fov.to_radians()
            },
        };
        (pos, cam)
    }

    /// 第一人称旁观时附着的那个实体：镜头在它脑袋里，不画（`LevelExtractor` 跳过 `camera.entity()`）。
    pub fn unseen(&self) -> Option<sim::commands::EntityId> {
        self.watching().filter(|_| self.camera_type == CameraType::FirstPerson)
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

    /// 反胃有多强，0–1。
    pub fn nausea_at(&self, pt: f32) -> f32 {
        self.nausea.0 + (self.nausea.1 - self.nausea.0) * pt
    }

    /// GameRenderer.renderLevel 里的扭曲：绕 (0, √2/2, √2/2) 转、横向拉伸 1/skew、再转回来。
    fn nausea_warp(&self, pt: f32) -> Mat4 {
        let n = self.nausea;
        let k = self.nausea_at(pt) * self.screen_effect.powi(2);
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
            let a = (-((hurt / len).powi(4) * std::f32::consts::PI).sin() * 14.0 * self.damage_tilt).to_radians();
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

    /// 现在拿着的。
    fn held(&self) -> Option<sim::item::Stack> {
        self.game.inv.selected_stack()
    }

    /// 第三人称画自己；第一人称画手（旁观模式都不画手）。`light` 查一格的 (天空, 方块)，查的是玩家眼睛那一格，不是镜头那一格。
    /// 返回两只手拿枪的位置（画了整个人的时候）。
    pub fn entity_vertices(&self, cam_pos: DVec3, out: &mut crate::blockitem::Verts, light: impl Fn(i32, i32, i32) -> (u8, u8), gui: Option<&mut crate::gui::Gui>, maps: &mut crate::things::Maps) -> Option<[Mat4; 2]> {
        use crate::player_model::{Show, build};
        let attack = self.attack();
        let held = self.held();
        let (p, pt) = (&self.game.player, self.pt);
        let light = crate::people::light_of(p, pt, light);
        let body = self.mod_view().map_or(CameraBody::Hands, |v| v.body);
        let me = crate::modclient::ClientPlayer::new(&self.game.player, &self.game.inv);
        let mods = |layers| crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.game.lv.hooks), player: &me, layers };
        if let CameraBody::Bound { place, back, depth } = body {
            let mut own = crate::blockitem::Verts::default();
            build(&mut own, p, pt, p.pos_at(pt as f64), Show::Body, attack, held, self.gear(), light, p.y_rot, false, &mods(false));
            crate::camctl::attach(own, out, &place, back, depth);
            return None;
        }
        if self.camera_type == CameraType::FirstPerson && matches!(body, CameraBody::Hands) {
            // 主手的、主手空着时副手的由模组画：引擎的手不画
            let own = |s| crate::modmodels::owns_hand(s, true);
            let taken = own(self.game.inv.selected_stack()) || held.is_none() && own(self.game.inv.offhand.clone());
            if self.game.player.mode != GameMode::Spectator && self.game.sleep.is_none() && !taken {
                let picture = |s: &sim::item::Stack| modapi::client::render::RenderContent::of(&self.game.lv.hooks).map_like(s);
                // 手落到底以前还画原来那张（`extractRenderState` 看的是 `mainHandItem`）
                let held = [false, true].map(|off| self.hands.drawn(off)).map(|s| s.map(|s| (s.clone(), picture(&s))).filter(|(s, p)| s.tag != 0 && sim::map::is_map(s) || p.is_some()));
                let map = gui.filter(|_| held.iter().any(Option::is_some)).map(|gui| crate::hand::HeldMap { held, time: self.game.lv.time, gui, maps, seen: &self.replica.maps });
                self.hands.build(out, &self.game.player, self.pt, self.shake(self.pt), light, map, &mods(false));
            }
            return None;
        }
        // 森罗酒馆 PlayerRenderEvent：草丛潜行藏住时不画自己
        if p.hidden {
            return None;
        }
        let show = if p.mode == GameMode::Spectator { Show::Head } else { Show::All };
        Some(build(out, p, pt, cam_pos, show, attack, held, self.gear(), light, p.y_rot + if self.camera_type == CameraType::ThirdFront { 180.0 } else { 0.0 }, self.camera_type != CameraType::FirstPerson, &mods(show == Show::All))).filter(|_| show == Show::All)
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
                build(&mut head, &self.game.player, self.pt, self.game.player.pos_at(self.pt as f64), Show::Head, attack, None, Default::default(), [1.0, 0.0], 0.0, false, &mods);
                crate::camctl::attach(head,out, &place, back, f32::NEG_INFINITY);
                return None;
            }
            CameraBody::Hands => {}
        }
        Some(build(out, &self.game.player, self.pt, cam_pos, Show::All, attack, self.held(), self.gear(), [1.0, 0.0], 0.0, false, &mods))
    }

    pub fn pt(&self) -> f32 {
        self.pt
    }

    /// 背上看得见的：鞘翅、枪。
    pub fn gear(&self) -> crate::curio::Gear {
        let mut g = self.game.inv.gear();
        (g.look, g.swing_off) = (self.hands.look, self.hands.swing.off);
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

    /// 设置里的受伤晃动、画面扭曲：0 不动，中间按比例（扭曲按平方，`GameRenderer.bobHurt`、`renderLevel`）
    #[test]
    fn tilt_and_warp_follow_the_settings() {
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (c.game.player.vitals.hurt_time, c.game.player.vitals.hurt_len) = (8, 10);
        c.nausea = (1.0, 1.0, 40.0, 0.0);
        let mut set = |damage_tilt, screen_effect| {
            c.apply_options(&crate::options::Options { damage_tilt, screen_effect, bob_view: false, ..Default::default() });
            let turn = glam::Quat::from_mat4(&c.shake(0.0)).to_axis_angle().1;
            (turn, c.nausea_warp(0.0))
        };
        let ((full, warp), (half, half_warp), none) = (set(1.0, 1.0), set(0.5, 0.5), set(0.0, 0.0));
        assert!(full > 0.05 && (half * 2.0 - full).abs() < 1e-3, "{full} {half}");
        assert!(none.0.abs() < 1e-6 && none.1 == Mat4::IDENTITY);
        assert!(warp != Mat4::IDENTITY);
        c.nausea = (0.25, 0.25, 40.0, 0.0);
        c.screen_effect = 1.0;
        assert!(half_warp.abs_diff_eq(c.nausea_warp(0.0), 1e-6), "一半等于反胃只有四分之一");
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
        assert_eq!(c.say.take(), Some("block.minecraft.bed.no_sleep"));
        c.lie_down(bed, &w);
        assert_eq!(c.say, Some("block.minecraft.bed.no_sleep"));
        // 重生点只设了一次，也只说一次
        assert_eq!(c.game.cmd.chat, [sim::text::Text::key("block.minecraft.set_spawn")]);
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

/// 把攒着的动作发给服务器：背包、容器、换快捷栏、丢东西。挖、放、打在 [`Controller::predict`] 里发了；
/// 老界面的走 `rmc:ui_act`；还没有包的丢掉。模组当场要发消息时先发这些，按发出的先后到。
pub fn send_actions(game: &mut Game, replica: &mut crate::replica::Replica, local: &crate::replica::Local, predictor: &mut crate::predict::blocks::Predictor) {
    let Some(out) = &mut game.hands_on.outbox else { return };
    predictor.sending(out, &mut game.player);
    let inventory = &mut replica.inventory;
    for a in std::mem::take(out) {
        // 服务器已经关掉的不再回它，不然会关掉刚打开的下一个
        if matches!(a, ::game::Action::ContainerClose { container_id } if container_id != inventory.menu.id) {
            continue;
        }
        if let Some(p) = server::action::write(&a, inventory.state_id, &game.lv) {
            // 发不出去的已经断了
            let _ = local.connection.send_any(p);
            inventory.sent(&a);
        } else if let ::game::Action::Ui(u) = &a {
            server::payloads::send_ui_from(local.connection.handle(), u.clone(), &game.lv);
            inventory.sent(&a);
        }
    }
}
