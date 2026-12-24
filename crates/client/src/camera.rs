//! 本地玩家控制 + 相机（原版 MouseHandler.turnPlayer、Camera.alignWithEntity/getMaxZoom、GameRenderer.bobView/calculateFov）。
//!
//! 玩家物理每秒 20 次（`sim::player`），渲染时在两刻之间插值；鼠标转向每帧立即生效（和原版一样）。

use glam::{DVec3, EulerRot, IVec3, Mat4, Quat, Vec3};
use sim::collide::{Blocks, raycast};
use sim::player::{GameMode, Keys, Options, Player};

use crate::guns::{Press, shoot::Field};
use crate::options::Act;

const TICK: f64 = 0.05;
/// 骑在驯鹿、猪背上，脚比它的脚高多少。
fn seat(k: sim::mob::Kind) -> f64 {
    if k == sim::mob::Kind::Pig { 0.27 } else { 1.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraType {
    FirstPerson,
    ThirdBack,
    ThirdFront,
}

/// 玩家会撞上的世界：方块，加上活塞正在推的方块。
struct Solid<'a, W> {
    w: &'a W,
    moving: &'a world::fast::Map<glam::IVec3, sim::level::Moving>,
}

impl<W: Blocks> Blocks for Solid<'_, W> {
    fn block(&self, x: i32, y: i32, z: i32) -> world::BlockId {
        self.w.block(x, y, z)
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.w.column_loaded(x, z)
    }
    fn height(&self) -> world::LevelHeight {
        self.w.height()
    }
    fn ceiling(&self, x: i32, z: i32) -> Option<i32> {
        self.w.ceiling(x, z)
    }
    fn extra(&self, region: &sim::Aabb, out: &mut Vec<sim::Aabb>) {
        for (&p, m) in self.moving {
            out.extend(sim::piston::moving_boxes(p, m).filter(|b| b.intersects(region)));
        }
    }
}

/// 睡觉时时间快多少倍（BetterDays 的 sleepSpeedMax）：一整晚大约五秒。
pub const SLEEP_SPEED: f64 = 110.0;

pub struct Controller {
    pub player: Player,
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
    spawned: bool,
    /// 刚从存档放下来：要是埋在地里（地形变过），挪到地面上。
    settle: bool,
    /// 从什么时候开始找能落脚的陆地。
    search: Option<std::time::Instant>,
    /// 一共跑了多少物理 tick（测试用）。
    pub ticks: u64,
    /// 放置 / 破坏方块。
    pub interact: crate::interact::Interact,
    pub inv: crate::inventory::Inventory,
    pub hands: crate::hand::Hands,
    /// 世界里自己会动的东西：红石、水、庄稼、箱子里的东西……
    pub lv: sim::level::Level,
    /// 模拟多远（区块）。
    pub sim_radius: i32,
    /// 床上躺着：(床头, 躺了几刻)。
    pub sleep: Option<(IVec3, u32)>,
    /// 分流带给玩家定的方向（persistentData conveyorDir）。
    pub belt_split: Vec<(IVec3, u8)>,
    pub belt_chute: (Option<IVec3>, u64, u64),
    /// FTB Essentials 的存档部分。
    pub ess: crate::essentials::Ess,
    /// 画面黑到哪了（Player.sleepCounter：醒来后 100..110 淡出）。
    pub sleep_timer: u32,
    /// 睡够了，该跳到早上。
    pub morning: bool,
    /// 重生点：床头、朝向。
    pub spawn: Option<(IVec3, f32)>,
    /// 这一刻要打开的界面、要显示的提示。
    pub open: Option<sim::uses::Menu>,
    /// 要打开的背包。
    /// 精妙背包升级的冷却。
    pub pack_work: crate::backpack::work::Work,
    /// WarBorn：护甲换装声音、夜视仪动画。
    pub warborn: crate::warborn::State,
    /// 望远镜拉近的倍数（1 = 没拉）。
    scope_zoom: f32,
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
    /// 带参数的提示（后来的盖掉前面的）、头一次遇到的事的提示（排队）；说过的都记着。
    pub note: Option<(&'static str, Vec<String>)>,
    pub tips: Vec<&'static str>,
    pub told: std::collections::BTreeSet<String>,
    /// 点了重生，等重生点那一列加载好。
    respawning: bool,
    pub mobs: sim::mob::Mobs,
    /// 骑着谁；空格按了几刻、松开时跳多高。
    pub ride: Option<u32>,
    /// 坐在哪件家具上。
    pub seat: Option<crate::interact::Seat>,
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
    /// 受伤、死亡、重生事件的每刻分发用：上一刻活没活着、刚重生留下的旧玩家（mod-interaction-events design.md D6；不存档）。
    pub life: sim::hooks::Life,
    /// 原版命令和函数文件（openspec 变更 vanilla-commands）。
    pub cmd: crate::vanilla_commands::State,
}

impl Controller {
    pub fn new(pos: DVec3, mode: GameMode) -> Self {
        Self {
            player: Player::new(pos, mode),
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
            spawned: false,
            settle: false,
            search: None,
            ticks: 0,
            interact: Default::default(),
            inv: Default::default(),
            hands: Default::default(),
            lv: sim::level::Level::new(1),
            sim_radius: 8,
            sleep: None,
            belt_split: Vec::new(),
            belt_chute: (None, 0, 0),
            ess: Default::default(),
            sleep_timer: 0,
            morning: false,
            spawn: None,
            open: None,
            pack: None,
            toolbox: None,
            manual: false,
            pocket: None,
            survey: None,
            projector: None,
            pack_work: Default::default(),
            warborn: Default::default(),
            scope_zoom: 1.0,
            say: None,
            say_args: Vec::new(),
            note: None,
            tips: Vec::new(),
            told: Default::default(),
            respawning: false,
            mobs: sim::mob::Mobs::new(1),
            ride: None,
            seat: None,
            charge: 0,
            needle: [(0.5, 0.0), (0.0, 0.0)],
            real: Default::default(),
            guns: Default::default(),
            reach: 256.0,
            eff: crate::effortless::Eff::new(),
            eff_cfg: Default::default(),
            eff_clicks: Vec::new(),
            eff_held: [false; 2],
            life: Default::default(),
            cmd: Default::default(),
        }
    }

    /// 直接放到指定位置（不落地）。
    pub fn place(&mut self, pos: DVec3, y_rot: f32, x_rot: f32) {
        self.player.pos = pos;
        self.player.old_pos = pos;
        self.player.y_rot = y_rot;
        self.player.x_rot = x_rot;
        self.player.y_body_rot = y_rot;
        self.player.y_body_rot_o = y_rot;
        self.spawned = true;
        self.settle = true;
        if self.player.may_fly() {
            self.player.flying = true;
        }
    }

    /// 传送。y = None：等那里的地形下载好，落在地面上（下面是水就找最近的陆地）。
    pub fn teleport(&mut self, x: f64, y: Option<f64>, z: f64) {
        let p = &mut self.player;
        (p.pos, p.delta, p.fall_distance) = (DVec3::new(x, y.unwrap_or(150.0), z), DVec3::ZERO, 0.0);
        p.old_pos = p.pos;
        (self.ride, self.seat, self.search) = (None, None, None);
        (self.spawned, self.settle) = (y.is_some(), y.is_some());
    }

    /// 被命令传送了，位置已经改好：下来、起床，不再找落脚的地方。
    pub fn moved(&mut self) {
        (self.ride, self.seat, self.sleep, self.search) = (None, None, None, None);
        (self.spawned, self.settle) = (true, false);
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
        if matches!(a, Act::Attack | Act::Use) && self.guns.armed(&self.inv) {
            let left = a == Act::Attack;
            self.guns.press(if left { Press::Left(down) } else { Press::Right(down) });
            *(if left { &mut it.attack_down } else { &mut it.use_down }) = false;
            return true;
        }
        // 拿着枪：R 只换弹，不躲闪 / 受身 / 横向跑墙
        if matches!(a, Act::Dodge | Act::Breakfall | Act::HWallRun) && self.guns.armed(&self.inv) {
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
            if down && self.eff.active(&self.eff_cfg) && self.player.mode != GameMode::Spectator && self.inv.carry.is_none() {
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
            Act::Interact if self.guns.armed(&self.inv) => {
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
        let next = match self.player.mode {
            GameMode::Survival => GameMode::Creative,
            GameMode::Creative => GameMode::Spectator,
            GameMode::Spectator => GameMode::Survival,
        };
        self.player.set_mode(next);
    }

    pub fn mouse(&mut self, dx: f64, dy: f64) {
        self.mouse.0 += dx;
        self.mouse.1 += dy;
    }

    /// 每帧调用：转向、补跑物理 tick、算插值系数。
    pub fn frame(&mut self, dt: f64, mut day: f64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        // 聊天栏里的命令刚定的时刻，`App` 还没拿走
        day = self.cmd.clock.map_or(day, |t| t as f64);
        // MouseHandler.turnPlayer
        let ss = self.sensitivity * if self.guns.careful() { 0.24 } else { 0.6 } + 0.2;
        let sens = ss * ss * ss * 8.0;
        let (dx, dy) = std::mem::take(&mut self.mouse);
        if dx != 0.0 || dy != 0.0 {
            let (ix, iy) = self.invert;
            self.player.turn(if ix { -dx } else { dx } * sens, if iy { -dy } else { dy } * sens);
        }
        // Seat.clampPassengerYaw：坐着往两边最多转 120 度
        if let Some(yaw) = self.seat.and_then(|s| s.yaw) {
            let d = (self.player.y_rot - yaw + 180.0).rem_euclid(360.0) - 180.0;
            self.player.y_rot += d.clamp(-120.0, 120.0) - d;
        }

        if self.respawning && !self.find_bed(w) {
            return;
        }
        if !self.spawned {
            let (x, z) = (self.player.pos.x.floor() as i32, self.player.pos.z.floor() as i32);
            let top = |x, z| w.height().ys().rev().find(|&y| w.solid(x, y, z)).unwrap_or(64);
            // 脚下是水就一圈圈往外找最近的陆地；300 格内都没有就落在水里
            let mut at = None;
            'find: for r in 0..38i32 {
                for k in 0..(8 * r).max(1) {
                    let (side, o) = (k / (2 * r).max(1), k % (2 * r).max(1) - r);
                    let (dx, dz) = match side {
                        0 => (o, -r),
                        1 => (r, o),
                        2 => (-o, r),
                        _ => (-r, -o),
                    };
                    let (x, z) = (x + dx * 8, z + dz * 8);
                    if !w.column_loaded(x, z) {
                        // 视距小的话外圈永远不会加载，等几秒就不等了
                        if r < 12 || self.search.get_or_insert_with(std::time::Instant::now).elapsed().as_secs() < 8 {
                            return;
                        }
                        break 'find;
                    }
                    let y = top(x, z);
                    if world::reg().state(w.block(x, y + 1, z)).fluid == 0 {
                        at = Some((x, y, z));
                        break 'find;
                    }
                }
            }
            self.search = None;
            let (x, y, z) = at.unwrap_or_else(|| {
                // 落在水面上，不要沉到海底
                let wet = |y: &i32| world::reg().state(w.block(x, *y, z)).fluid != 0;
                (x, w.height().ys().rev().find(wet).unwrap_or(64) - 1, z)
            });
            self.player.pos = DVec3::new(x as f64 + 0.5, y as f64 + 1.0, z as f64 + 0.5);
            self.player.old_pos = self.player.pos;
            self.spawned = true;
        }

        // 脚下的列还没加载时不跑物理（读档开始那几帧），不然会掉下去。
        if !w.open(self.player.pos) && self.player.mode != GameMode::Spectator {
            return;
        }
        if self.settle && w.column_loaded(self.player.pos.x.floor() as i32, self.player.pos.z.floor() as i32) {
            self.settle = false;
            let p = self.player.pos.floor().as_ivec3();
            if w.solid(p.x, p.y, p.z) && w.solid(p.x, p.y + 1, p.z) {
                let top = w.height().ys().rev().find(|&y| w.solid(p.x, y, p.z)).unwrap_or(p.y);
                self.player.pos.y = top as f64 + 1.0;
                self.player.old_pos = self.player.pos;
            }
        }
        self.acc += dt;
        let mut n = 0;
        self.interact.look = self.real.look(&self.player, 1.0);
        if self.guns.armed(&self.inv) {
            (self.interact.attack_down, self.interact.use_down) = (false, false);
        }
        while self.acc >= TICK {
            self.acc -= TICK;
            if n < 10 {
                crate::modclient::world_tick::<modapi::client::event::ClientTickPre>(&self.player, &self.inv, &self.lv);
                // Minecraft.tick：先处理按键（交互），再跑世界（玩家、掉落物、粒子）。
                let alive = self.player.alive();
                self.player.vitals.asleep = self.sleep.is_some();
                // 模组事件的世界信息：这一刻开始时的时刻和每种生物的数量
                self.lv.clock = day.floor() as i64;
                self.mobs.take_census(&mut self.lv);
                if !alive {
                    self.interact.stop_eating(&mut self.player);
                } else if self.sleep.is_none() {
                    let env = self.mob_env(day);
                    let shift = self.keys.shift && self.ride.is_none() && self.seat.is_none();
                    self.eff_clicks_tick(shift, w);
                    let mut b = crate::interact::Beasts { mobs: &mut self.mobs, env, ride: self.ride };
                    self.interact.tick(&mut self.player, shift, &mut self.inv, w, &mut self.lv, &mut b);
                }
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
                        crate::interact::Event::Sit(s) => (self.seat, self.ride) = (Some(s), None),
                        crate::interact::Event::Bed(head) => {
                            (self.ride, self.seat) = (None, None);
                            self.lie_down(head, w);
                        }
                        crate::interact::Event::Ride(id) => (self.ride, self.seat) = (Some(id), None),
                        crate::interact::Event::Say(k, ref a) => (self.say, self.say_args) = (Some(k), a.clone()),
                        crate::interact::Event::Placed { pos, id } if sim::level::kind(id) == sim::level::Kind::Beehive => self.mobs.add_hive(pos),
                        crate::interact::Event::Placed { pos, id } if sim::level::kind(id) == sim::level::Kind::Feeder => {
                            self.mobs.feeders.insert(pos);
                        }
                        _ => {}
                    }
                    if let crate::interact::Event::Happy = e {
                        fx.world.puff("happy", self.player.pos + glam::DVec3::Y, glam::DVec3::new(0.25, 0.35, 0.25), 12);
                    }
                    if let crate::interact::Event::Crumbs { id, count } = e {
                        fx.world.crumbs(&self.player, id, count);
                    }
                    fx.event(&e);
                }
                // 受伤、死亡、重生事件（mod-interaction-events D6），排在玩家每刻事件之前
                crate::hooks::life_tick(&mut self.life, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
                // 客户端发给服务端的消息（mod-interaction-events D12），也在玩家每刻事件之前
                crate::hooks::payload_tick(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
                // 玩家每刻事件，再客户端每刻事件（mod-client-ui）
                crate::modclient::after_tick(self.ticks, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
                // 函数文件在世界更新之前（vanilla-commands D7）；命令定的时刻从这一刻起算
                crate::vanilla_commands::tick(self, w);
                day = self.cmd.clock.map_or(day, |t| t as f64);
                crate::backpack::work::tick(&mut self.pack_work, self.ticks, &mut self.player, &mut self.inv, &mut self.lv, &mut fx.world.items);
                self.warborn.tick(&mut self.player, &self.inv, self.ticks);
                self.carry_tick(w);
                // Carry On：抱着东西慢（创造也慢，slownessInCreative 能关）
                (self.player.wings, self.player.god) = (self.ess.fly, self.ess.god);
                self.player.quick = (1.0 + self.ess.speed as f32 / 100.0).max(0.0);
                self.player.burden = self.inv.carry.as_ref().map_or(1.0, |l| l.burden_by(&sim::haul::rules(&self.lv.hooks), self.player.mode == GameMode::Creative));
                self.hands.swing.tick();
                self.steer();
                self.sit_tick(&*w);
                self.world_tick(day, w, fx);
                self.sleep_tick(w);
                let before = self.player.pos;
                let ground = self.player.on_ground;
                self.player.elytra = self.inv.wings().is_some();
                self.player.boost = self.lv.rockets.iter().filter(|r| r.attached).count() as u32;
                {
                    let solid = Solid { w: &*w, moving: &self.lv.moving };
                    // 坐着的人屁股比脚高 0.6（Avatar.DEFAULT_VEHICLE_ATTACHMENT）
                    let chair = self.seat.map(|s| s.at - DVec3::Y * 0.6);
                    let seat = self.ride.and_then(|id| self.mobs.get(id)).filter(|m| m.alive()).map(|m| m.pos + DVec3::Y * seat(m.kind));
                    if let Some(seat) = seat.or(chair).filter(|_| alive) {
                        self.player.ride(&solid, seat);
                    } else if self.sleep.is_none() {
                        self.ride = None;
                        let keys = if alive { self.keys } else { Keys::default() };
                        self.player.pk.look_at = self.interact.hit().map(|h| h.pos);
                        self.player.tick(&solid, keys, &self.opts);
                    } else {
                        (self.player.old_pos, self.player.delta) = (before, DVec3::ZERO);
                    }
                    self.player.live(&solid);
                }
                // 身上的效果交出的命令（mod-effects-particles D2）
                if !self.player.fx_cmds.is_empty() {
                    let cmds = std::mem::take(&mut self.player.fx_cmds);
                    crate::hooks::apply(cmds, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
                }
                // 沉浸工程：碰到带电的裸线（创造不电）
                if alive && self.player.mortal() && self.lv.wirenet.touches(&self.player.bbox()) {
                    let body = self.player.bbox();
                    for d in crate::interact::edit(w, &mut self.lv, |e| e.ie_shock(body)) {
                        self.player.hurt_in(&crate::interact::Sight(&*w), sim::vitals::Cause::WireShock, d);
                        // ApiUtils.knockbackNoSource：朝看的反方向推，力度 = 伤害 / 10
                        let p = &mut self.player;
                        let look = p.look_vector().as_dvec3().with_y(0.0).normalize_or_zero() * (d as f64 / 10.0);
                        let v = p.delta;
                        p.delta = glam::DVec3::new(v.x / 2.0 - look.x, if p.on_ground { (v.y / 2.0 + d as f64 / 10.0).min(0.4) } else { v.y }, v.z / 2.0 - look.z);
                    }
                }
                // 沉浸工程：站在传送带上被带着走（ConveyorBlock.entityInside）；摩擦在下一刻 travel 里乘，这里先按脚下的摩擦折一下
                if alive && self.sleep.is_none() && self.ride.is_none() && self.seat.is_none() && crate::entities::on_belt(&*w, &self.player.bbox()) {
                    let p = &mut self.player;
                    let bb = p.bbox().deflate(1.0e-5);
                    let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
                    let mut split = std::mem::take(&mut self.belt_split);
                    let mut body = sim::tech::conveyor::Body {
                        id: 0xF_FFFF,
                        pos: p.pos,
                        old_y: p.old_pos.y,
                        delta: p.delta,
                        width: 0.6,
                        height: p.bbox().max.y - p.bbox().min.y,
                        player: true,
                        living: true,
                        shift: p.crouching,
                        flying: p.flying,
                        on_ground: p.on_ground,
                        fall: p.fall_distance as f32,
                        tick_count: p.tick_count,
                        stack: None,
                        age: 0,
                        pickup_delay: 0,
                        no_magnet: false,
                        split: &mut split,
                        chute: self.belt_chute,
                    };
                    crate::interact::edit(w, &mut self.lv, |e| {
                        for x in lo.x..=hi.x {
                            for y in lo.y..=hi.y {
                                for z in lo.z..=hi.z {
                                    e.conveyor_collide(IVec3::new(x, y, z), &mut body);
                                }
                            }
                        }
                    });
                    if body.delta != p.delta || body.pos != p.pos {
                        let below = (body.pos - DVec3::Y * 0.5).floor().as_ivec3();
                        let f = if body.on_ground { world::blocks::reg().block(w.block(below.x, below.y, below.z)).friction as f64 * 0.91 } else { 0.91 };
                        p.delta = DVec3::new(body.delta.x * f, body.delta.y, body.delta.z * f);
                        p.pos = body.pos;
                        p.on_ground = body.on_ground;
                        p.fall_distance = body.fall as f64;
                    }
                    self.belt_chute = body.chute;
                    self.belt_split = split;
                }
                // 沉浸工程：掉进转着的粉碎机（创造不伤）
                if alive && self.player.mortal() && touches_machine(&*w, &self.player.bbox()) {
                    let body = self.player.bbox();
                    if let Some((c, d)) = crate::interact::edit(w, &mut self.lv, |e| e.mb_hurt(&body)) {
                        self.player.hurt_in(&crate::interact::Sight(&*w), c, d);
                    }
                }
                if self.sleep.is_some() && self.player.vitals.hurt_time == 10 {
                    self.wake(w);
                }
                if let Some((at, d)) = self.player.landed.take() {
                    // 踩坏耕地；摔进森罗的垃圾桶就坐在里面
                    let sit = crate::interact::edit(w, &mut self.lv, |e| e.fall_on(at, d));
                    if let Some(sim::uses::Did::Sit { pos, at, yaw }) = sit
                        && self.seat.is_none()
                        && self.ride.is_none()
                    {
                        self.seat = Some(crate::interact::Seat { pos, at, yaw });
                    }
                }
                // 飞一秒磨损一点
                if self.player.gliding > 0 && self.player.gliding % 20 == 0 && self.player.mortal() {
                    let worn = self.inv.wings().is_some_and(|w| {
                        *w = w.and_then(|s| s.wear(1));
                        w.is_some_and(|s| s.broken())
                    });
                    if worn {
                        self.player.sound("entity.item.break", 0.8, 1.0, 0.2);
                    }
                }
                {
                    let p = &mut self.player;
                    let jumped = ground && !p.on_ground && p.delta.y > 0.0;
                    let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
                    let mut f = Field { w: &mut *w, lv: &mut self.lv, mobs: &mut self.mobs, fx: &mut *fx, ride: self.ride, eye, reach: self.reach };
                    self.guns.tick(p, &mut self.inv, &mut f, jumped);
                }
                let now = self.guns.now;
                self.guns.printers.tick(now, &self.lv, &*w, &self.player);
                if self.guns.printers.working() {
                    fx.sounds.hold(2, crate::options::SND_PLAYER, "guns.crafting_in_progress", None, 1.0, 1.0);
                }
                self.hold_things(&*w, day, fx);
                self.butcher_tick();
                fx.loops(&self.player);
                fx.after_move(&*w, &self.player, self.player.pos - before);
                let shaking = self.interact.eating.filter(|e| !e.off && e.total() == crate::interact::SHAKE);
                self.hands.shake = shaking.map(|e| e.total() - e.left);
                self.hands.shaker = self.interact.eating.filter(|e| !e.off && e.total() == crate::interact::SHAKER).map(|e| e.total() - e.left);
                self.hands.spear = self.interact.eating.filter(|e| !e.off && e.total() == crate::interact::MOLOTOV).map(|e| e.total() - e.left);
                self.hands.eating = self.interact.eating.filter(|e| !e.off && !e.soap() && shaking.is_none() && self.hands.shaker.is_none() && self.hands.spear.is_none()).map(|e| (e.left, e.total()));
                self.hands.scoping = self.interact.scoping.is_some();
                self.hands.tick(&self.player, self.inv.selected_stack().map(|s| s.id), self.inv.selected_stack().map_or(0, |s| s.tag));
                let grab = self.player.mode != GameMode::Spectator && self.player.alive();
                let picked = fx.world.tick(&*w, &self.player, grab, &mut self.inv, &mut self.lv, self.player.mode == GameMode::Creative);
                fx.picked(picked);
                self.machine_items(w, fx);
                self.inv.tick();
                self.tick_nausea();
                // 这一刻里不管怎么死的，物品栏都在这一刻掉出去（26.3 `ServerPlayer.die` 当场掉，vanilla-parity design.md D3）
                crate::hooks::settle_death(&self.player, &mut self.inv, &mut self.lv);
                crate::modclient::world_tick::<modapi::client::event::ClientTickPost>(&self.player, &self.inv, &self.lv);
                self.ticks += 1;
            }
            n += 1;
        }
        if n > 10 {
            self.acc = 0.0; // 卡太久就不追了
        }
        self.pt = (self.acc / TICK) as f32;
        crate::warborn::zoom(&mut self.scope_zoom, self.interact.scoping.is_some(), self.pt);
        self.player.parkour_frame(self.pt);
        // ParCool HideInBlock：藏着时强制第三人称（背后）
        if self.player.pk.hiding() {
            if self.camera_type == CameraType::FirstPerson {
                (self.camera_type, self.hide_cam) = (CameraType::ThirdBack, true);
            }
        } else if std::mem::take(&mut self.hide_cam) && self.camera_type == CameraType::ThirdBack {
            self.camera_type = CameraType::FirstPerson;
        }
        {
            let p = &mut self.player;
            let eye = p.pos_at(self.pt as f64) + DVec3::Y * p.eye_height_at(self.pt) as f64;
            let mut f = Field { w: &mut *w, lv: &mut self.lv, mobs: &mut self.mobs, fx: &mut *fx, ride: self.ride, eye, reach: self.reach };
            self.guns.frame(dt, self.keys, p, &mut self.inv, &mut f, self.camera_type == CameraType::FirstPerson);
            self.guns.pose(p, self.pt);
            let now = self.guns.now;
            for (at, name) in self.guns.printers.frame(now) {
                let k = 1.0 + (fx.sounds.rand() - 0.5) * 0.4;
                fx.sounds.play(crate::options::SND_BLOCK, &format!("guns.{name}"), Some(at), 2.0, k * 0.7);
            }
        }
        let scene = crate::realcam::Scene { player: &self.player, pt: self.pt, attack: self.attack(), held: [self.inv.selected_stack(), self.inv.offhand].map(|s| s.map(|s| s.id)), fov: self.fov };
        self.real.update(self.camera_type == CameraType::FirstPerson && self.sleep.is_none() && !self.guns.takes_hands(), &*w, &scene);
    }

    fn attack(&self) -> f32 {
        if self.hands.swing.active || self.hands.swing.old > 0.0 { self.hands.swing.get(self.pt) } else { 0.0 }
    }

    /// Real Camera 正在管的镜头。
    fn real_view(&self) -> Option<&crate::realcam::View> {
        self.real.view.as_ref().filter(|_| self.camera_type == CameraType::FirstPerson && self.sleep.is_none() && !self.guns.takes_hands())
    }

    /// 第一人称里画着自己的身体（就不画手了）。
    pub fn shows_body(&self) -> bool {
        self.real_view().is_some_and(|v| !matches!(v.body, crate::realcam::Body::Hands))
    }

    /// 动态准星：视线落点在屏幕上离正中多远（−1..1，y 向上）。
    pub fn crosshair(&self, w: &impl Blocks, cam_pos: DVec3, cam: &gfx::Camera, aspect: f32) -> Option<[f32; 2]> {
        self.real_view().filter(|_| self.real.cfg.dynamic_crosshair)?;
        let at = self.interact.look_at(w, &self.player, self.pt as f64);
        let v = cam.view.transform_point3((at - cam_pos).as_vec3());
        let t = (cam.fov_y * 0.5).tan();
        (v.z < -1e-3).then(|| [v.x / (-v.z * t * aspect), v.y / (-v.z * t)])
    }

    fn mob_env(&mut self, day: f64) -> sim::mob::Env {
        let p = &self.player;
        let here = p.alive() && p.mode != GameMode::Spectator;
        sim::mob::Env {
            pos: p.pos,
            eye: p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0),
            bbox: p.bbox(),
            seen: here,
            prey: here && p.mode == GameMode::Survival,
            sneaking: p.crouching,
            held: self.inv.selected_stack().map(|s| s.name()),
            off: self.inv.offhand.map(|s| s.name()),
            worn: self.inv.armor.map(|s| s.map(|s| s.name())),
            staff: here && [self.inv.selected_stack(), self.inv.offhand].iter().flatten().any(|s| s.name() == "shepherd_staff"),
            day: day.rem_euclid(24000.0),
            radius: self.sim_radius,
            rain: self.lv.weather.is_raining(),
            thunder: self.lv.weather.is_thundering(),
            clock: day.floor() as i64,
        }
    }

    /// 屠宰工艺：身上带着尸体（CarcassItem.inventoryTick）每件每刻千分之一沾血——穿着屠夫靴 / 围裙就磨它们，没穿就上血迹 / 血溅；
    /// 身上带着口罩、手套、靴子、围裙就去掉对应的效果；血迹、血溅往下滴血。
    fn butcher_tick(&mut self) {
        use sim::vitals::Effect as E;
        let (p, inv) = (&mut self.player, &mut self.inv);
        if !p.alive() {
            return;
        }
        let creative = p.mode == GameMode::Creative;
        let carried: Vec<&'static str> = inv.items.iter().chain(&inv.armor).chain([&inv.offhand]).flatten().map(|s| s.name()).collect();
        for _ in carried.iter().filter(|n| n.ends_with("_carcass")) {
            if p.vitals.rand() * 1000.0 >= 1.0 {
                continue;
            }
            for (k, gear, e) in [(0, "boots", E::BloodTrail), (1, "apron", E::BloodSplatter)] {
                match inv.armor[k] {
                    Some(s) if s.name() == gear => {
                        if !creative {
                            inv.armor[k] = s.wear(1);
                        }
                    }
                    _ => p.affect(e, 3600, 0),
                }
            }
        }
        for (gear, e) in [("mask", E::PungentReek), ("gloves", E::DirtyHands), ("boots", E::BloodTrail), ("apron", E::BloodSplatter)] {
            if carried.contains(&gear) && p.vitals.has(e) {
                p.vitals.effects.retain(|x| x.0 != e);
            }
        }
        if p.vitals.has(E::BloodTrail) {
            self.lv.puff("falling_lava", p.pos - DVec3::Y * 0.25, DVec3::new(0.25, 0.5, 0.25), 3);
        }
        if p.vitals.has(E::BloodSplatter) && p.vitals.rand() < 0.2 {
            self.lv.puff("falling_lava", p.pos + DVec3::Y, DVec3::new(0.5, 0.5, 0.25), 1);
        }
    }

    /// 手里拿着的会自己动的东西：地图接着画，指南针和时钟转指针；附近蜜蜂的嗡嗡声。
    fn hold_things(&mut self, w: &impl crate::interact::EditWorld, day: f64, fx: &mut crate::fx::Fx) {
        for s in self.inv.items.iter_mut().chain([&mut self.inv.offhand, &mut self.inv.carried]).chain(&mut self.inv.curios.slots) {
            self.lv.settle_map(s);
        }
        for s in [self.inv.selected_stack(), self.inv.offhand].into_iter().chain(self.inv.curios.slots).flatten().filter(|s| s.name() == "filled_map") {
            if let Some(m) = self.lv.maps.get_mut((s.tag as usize).wrapping_sub(1)) {
                m.update(&crate::interact::Sight(w), self.player.pos);
            }
        }
        // NeedleDirectionHelper.standardWobbler
        let clock = (day.rem_euclid(24000.0) / 24000.0) as f32;
        let clock = (clock - 0.25).rem_euclid(1.0);
        let clock = clock + ((0.5 - (clock * std::f32::consts::PI).cos() / 2.0) - clock) / 3.0;
        let to = [crate::things::compass(self.player.pos, self.player.y_rot, crate::things::SPAWN), clock];
        for (n, (to, drag)) in self.needle.iter_mut().zip(to.into_iter().zip([0.8, 0.9])) {
            let d = (to - n.0 + 0.5).rem_euclid(1.0) - 0.5;
            n.1 = (n.1 + d * 0.1) * drag;
            n.0 = (n.0 + n.1).rem_euclid(1.0);
        }
        world::visual::set_frames(crate::things::compass_frame(self.needle[0].0), (self.needle[1].0 * 64.0).round() as u32 % 64);
        // Bee.tick：带着花粉的时不时往下掉一点
        for m in self.mobs.list.iter().filter(|m| m.has(sim::mob::flag::NECTAR) && m.alive() && m.pos.distance_squared(self.player.pos) < 1024.0) {
            if fx.sounds.rand() < 0.05 {
                for _ in 0..1 + (fx.sounds.rand() * 2.0) as u32 {
                    let (a, b) = (fx.sounds.rand() as f64, fx.sounds.rand() as f64);
                    let at = m.pos + DVec3::new(a * 0.6 - 0.3, m.height() * 0.5, b * 0.6 - 0.3);
                    fx.world.spark(crate::entities::Kind::Nectar, at, DVec3::ZERO, crate::entities::NECTAR);
                }
            }
        }
        // BeeSoundInstance：最近的四只
        let at = self.player.pos;
        let mut bees: Vec<_> = self.mobs.list.iter().filter(|m| m.kind == sim::mob::Kind::Bee && m.alive()).map(|m| (m.pos.distance_squared(at), m)).filter(|b| b.0 < 256.0).collect();
        bees.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, m) in bees.into_iter().take(4) {
            let speed = (m.pos - m.old).with_y(0.0).length() as f32;
            let base = if m.baby() { 1.1 } else { 0.7 };
            fx.hum(m.id, m.angry(), m.pos, 0.6 * (speed / 0.25).clamp(0.25, 1.0) * 2.0, base + (speed * 2.0).min(0.4));
        }
    }

    /// 骑着：移动键给坐骑，按住空格蓄力、松开起跳，潜行下来。
    fn steer(&mut self) {
        let Some(id) = self.ride else { return };
        let k = self.keys;
        let rod = [self.inv.selected_stack(), self.inv.offhand].iter().flatten().any(|s| s.name() == "carrot_on_a_stick");
        let axis = |a: bool, b: bool| a as i32 as f32 - b as i32 as f32;
        let jump = if k.jump {
            self.charge += 1;
            0.0
        } else {
            // LocalPlayer.aiStep：0.1 一刻涨到 1，按太久又回落到 0.8；AbstractHorse.onPlayerJump：至少 0.4
            let n = std::mem::take(&mut self.charge) as f32;
            let p = if n < 10.0 { n * 0.1 } else { 0.8 + 2.0 / (n - 9.0) * 0.1 };
            if n == 0.0 { 0.0 } else if p >= 0.9 { 1.0 } else { 0.4 + 0.4 * p / 0.9 }
        };
        if k.shift || !self.player.alive() || !self.mobs.steer(id, self.player.y_rot, axis(k.left, k.right), axis(k.forward, k.backward), jump, rod) {
            self.ride = None;
            // 下来站在旁边，别卡在坐骑身体里
            if let Some(m) = self.mobs.get(id) {
                let a = (self.player.y_rot as f64).to_radians();
                let side = DVec3::new(a.cos(), 0.0, a.sin()) * (m.width() / 2.0 + 0.4);
                self.player.pos = m.pos + side + DVec3::Y * 0.1;
                self.player.old_pos = self.player.pos;
            }
        }
    }

    /// 坐着：潜行、椅子没了就起来，站到前面或者旁边。
    fn sit_tick(&mut self, w: &impl crate::interact::EditWorld) {
        let Some(s) = self.seat else { return };
        use sim::level::{Kind, kind};
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let there = matches!(kind(get(s.pos)), Kind::Chair | Kind::Stool | Kind::Sofa | Kind::Toilet | Kind::KcStool | Kind::KcBench | Kind::KcChair | Kind::KcTrash);
        if there && !self.keys.shift && self.player.alive() && self.sleep.is_none() && self.ride.is_none() {
            return;
        }
        self.seat = None;
        if self.sleep.is_some() || self.ride.is_some() {
            return;
        }
        let front = sim::place::from_yaw(s.yaw.unwrap_or(self.player.y_rot));
        let fits = |p: DVec3| sim::collide::no_collision(w, &sim::Aabb::at_feet(p, 0.6, 1.8), Default::default());
        let out = sim::furniture::stand_up(&get, s.pos, front, &fits);
        self.player.pos = out.unwrap_or(s.pos.as_dvec3() + DVec3::new(0.5, 1.01, 0.5));
        self.player.old_pos = self.player.pos;
    }

    /// 隔一阵看一眼动物会在意的：地上能吃的、附近的箱子和鸡笼；准星指着的花还有没有蜜。
    fn survey(&mut self, w: &impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        use sim::level::{Kind, kind};
        let at = self.player.pos;
        if self.ticks % 10 == 0 {
            let food = fx.world.items.iter().filter(|i| i.picked.is_none() && sim::mob::farm::wanted(i.stack.name()));
            self.mobs.crumbs.clear();
            self.mobs.crumbs.extend(food.map(|i| (i.pos, i.stack.name())));
        }
        if self.ticks % 100 == 0 {
            let m = &mut self.mobs;
            [&mut m.homes, &mut m.stores, &mut m.cages].into_iter().for_each(|l| l.clear());
            for (&p, be) in self.lv.entities.iter().filter(|(p, _)| p.as_dvec3().distance_squared(at) < 9216.0) {
                let id = w.block(p.x, p.y, p.z);
                match kind(id) {
                    Kind::Chest | Kind::TrappedChest | Kind::Barrel => {
                        m.homes.push(p);
                        if sim::place::Edits::tempting(be).is_some() {
                            m.stores.push(p);
                        }
                    }
                    Kind::Cage if world::blocks::reg().is(id, "occupied", "true") => m.cages.push(p),
                    _ => {}
                }
            }
        }
        if self.ticks % 20 == 0
            && let Some(p) = self.interact.hit().map(|h| h.pos)
            && let id = w.block(p.x, p.y, p.z)
            && world::blocks::reg().tag(id, "flowers")
            && self.mobs.nectar(id, p)
            && fx.sounds.rand() < 0.25
        {
            let n = 1 + (fx.sounds.rand() * 2.0) as u32;
            fx.world.puff("wax_on", p.as_dvec3() + DVec3::new(0.5, 0.73, 0.5), DVec3::new(0.14, 0.11, 0.14), n);
        }
    }

    /// 准星指着要喂的蜂箱：(几只蜜蜂, 几格蜜, 几份口粮)。
    pub fn hive_care(&self, w: &impl Blocks) -> Option<[u32; 3]> {
        let p = self.interact.hit().filter(|h| h.point.distance_squared(self.player.pos) <= 144.0)?.pos;
        let id = w.block(p.x, p.y, p.z);
        if !sim::mob::bee::managed(id) {
            return None;
        }
        let h = self.mobs.hives.get(&p);
        Some([h.map_or(0, |h| h.bees.len() as u32), sim::place::num(id, "honey_level"), h.map_or(sim::mob::bee::RATION, |h| h.ration) as u32])
    }

    /// 放出来的鸡、孵出来的小鸡、要说的话：从事件里挑出来。
    fn hear(&mut self, w: &mut impl crate::interact::EditWorld) {
        use sim::level::Event as E;
        // 生物、爆炸这些事件交出的命令
        crate::hooks::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
        let at = self.player.pos;
        for e in std::mem::take(&mut self.lv.events) {
            match e {
                E::Hen { pos, food, health } => self.mobs.add_hen(pos, false, food, health),
                E::Chick { pos } => self.mobs.add_hen(pos, true, 0, 0.0),
                E::Note { key, args } => self.note = Some((key, args)),
                E::Tip { key, pos } => {
                    if pos.is_none_or(|(p, r)| (p.as_dvec3() + 0.5).distance(at) <= r) && self.told.insert(key.into()) {
                        self.tips.push(key);
                    }
                }
                e => self.lv.events.push(e),
            }
        }
    }

    /// 动物走一刻，把它们做的事接过来。
    /// 掉在沉浸工程机器上的物品（MultiblockPartBlock.entityInside → onEntityCollision）：冲压机、粉碎机、锯木机、灌装机收进去。
    fn machine_items(&mut self, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        self.belt_items(w, fx);
        self.magnet_items(fx);
        let items = &mut fx.world.items;
        let mut i = 0;
        while i < items.len() {
            if items[i].picked.is_some() || items[i].stack.count == 0 {
                i += 1;
                continue;
            }
            let bb = items[i].bbox().deflate(1.0e-5);
            let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
            'cells: for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        if !is_machine(w.block(x, y, z)) {
                            continue;
                        }
                        let p = IVec3::new(x, y, z);
                        // 同一格里的别的掉落物（getEntitiesOfClass(ItemEntity, 这一格)）
                        let cell = sim::collide::Aabb::new(p.as_dvec3(), p.as_dvec3() + 1.0);
                        let mut idx = vec![i];
                        idx.extend((0..items.len()).filter(|&j| j != i && items[j].picked.is_none() && items[j].stack.count > 0 && items[j].bbox().intersects(&cell)));
                        let mut stacks: Vec<_> = idx.iter().map(|&j| items[j].stack).collect();
                        if crate::interact::edit(w, &mut self.lv, |e| e.mb_collide_items(p, &mut stacks, &bb)) {
                            for (&j, s) in idx.iter().zip(&stacks) {
                                items[j].stack.count = s.count;
                            }
                            break 'cells;
                        }
                    }
                }
            }
            i += 1;
        }
        items.retain(|it| it.stack.count > 0);
    }

    fn mob_tick(&mut self, day: f64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        self.survey(&*w, fx);
        let env = self.mob_env(day);
        // 处理器交出的生物拿走、放回（mod-interaction-events D11），在生物更新之前
        self.mobs.run_level_cmds(&mut self.lv);
        self.mobs.run_effect_cmds(&crate::interact::Sight(&*w), &env, &mut self.lv);
        self.mobs.tick(&crate::interact::Sight(&*w), &env);
        // 沉浸工程：动物碰到带电的裸线
        if !self.lv.wirenet.is_empty() {
            for i in 0..self.mobs.list.len() {
                let m = &self.mobs.list[i];
                if !m.alive() || !self.lv.wirenet.touches(&m.bbox()) {
                    continue;
                }
                let (body, pos) = (m.bbox(), m.pos);
                let (yaw, pitch) = (m.yaw.to_radians() as f64, m.pitch.to_radians() as f64);
                let look = glam::DVec3::new(-yaw.sin() * pitch.cos(), 0.0, yaw.cos() * pitch.cos());
                for d in crate::interact::edit(w, &mut self.lv, |e| e.ie_shock(body)) {
                    // 无敌时间里没扣血也照样被推开（原版 knockbackNoSource 不看 hurt 的结果）
                    if !self.mobs.hurt_from(&crate::interact::Sight(&*w), i, d, sim::vitals::Cause::WireShock, 0, Some(pos + look), d as f64 / 10.0) {
                        let m = &mut self.mobs.list[i];
                        let (v, k) = (m.vel, d as f64 / 10.0);
                        m.vel = glam::DVec3::new(v.x / 2.0 - look.x * k, if m.on_ground { (v.y / 2.0 + k).min(0.4) } else { v.y }, v.z / 2.0 - look.z * k);
                    }
                }
            }
        }
        // 沉浸工程：通了电的刀片刺网（insertEnergy）电那一片里的活物；动物碰到刺网（onEntityCollision）水平速度 /5、扎一下
        let shocks = std::mem::take(&mut self.lv.razor_shocks);
        if !shocks.is_empty() && self.player.alive() && self.player.mortal() && shocks.iter().any(|a| a.intersects(&self.player.bbox())) {
            self.player.hurt_in(&crate::interact::Sight(&*w), sim::vitals::Cause::RazorShock, sim::tech::razor::SHOCK);
        }
        for i in 0..self.mobs.list.len() {
            let m = &self.mobs.list[i];
            if !m.alive() {
                continue;
            }
            let body = m.bbox();
            let shocked = shocks.iter().any(|a| a.intersects(&body));
            if touches_razor(&*w, &body) {
                let m = &mut self.mobs.list[i];
                m.vel.x /= 5.0;
                m.vel.z /= 5.0;
                self.mobs.hurt_from(&crate::interact::Sight(&*w), i, sim::tech::razor::damage(0), sim::vitals::Cause::RazorWire, 0, None, 0.0);
            }
            if shocked {
                self.mobs.hurt_from(&crate::interact::Sight(&*w), i, sim::tech::razor::SHOCK, sim::vitals::Cause::RazorShock, 0, None, 0.0);
            }
        }
        // 沉浸工程：动物掉进粉碎机
        for i in 0..self.mobs.list.len() {
            let m = &self.mobs.list[i];
            if !m.alive() || !touches_machine(&*w, &m.bbox()) {
                continue;
            }
            let body = m.bbox();
            if let Some((c, d)) = crate::interact::edit(w, &mut self.lv, |e| e.mb_hurt(&body)) {
                self.mobs.hurt_from(&crate::interact::Sight(&*w), i, d, c, 0, None, 0.0);
            }
        }
        let out = std::mem::take(&mut self.mobs.out);
        self.lv.events.extend(out.events);
        if !out.blocks.is_empty() {
            crate::interact::edit(w, &mut self.lv, |e| {
                for (p, id) in out.blocks {
                    e.set(p.into(), id);
                }
            });
        }
        // 动物吃掉地上的、老鼠翻箱子、狐狸踩蛋
        for (p, name) in out.eaten {
            let items = &mut fx.world.items;
            let near = (0..items.len()).filter(|&i| items[i].picked.is_none() && items[i].stack.name() == name).min_by(|&a, &b| items[a].pos.distance_squared(p).total_cmp(&items[b].pos.distance_squared(p)));
            if let Some(i) = near.filter(|&i| items[i].pos.distance_squared(p) < 4.0) {
                match items[i].stack.with(items[i].stack.count - 1) {
                    Some(s) => items[i].stack = s,
                    None => {
                        items.remove(i);
                    }
                }
            }
        }
        if !(out.pilfer.is_empty() && out.crush.is_empty()) {
            crate::interact::edit(w, &mut self.lv, |e| {
                out.pilfer.into_iter().for_each(|p| e.pilfer(p));
                out.crush.into_iter().for_each(|p| e.crush_egg(p));
            });
        }
        for (kind, damage, from) in out.hits {
            if self.player.hurt_in(&crate::interact::Sight(&*w), sim::vitals::Cause::Mob(kind), damage) {
                if kind == sim::mob::Kind::Bee {
                    self.player.affect(sim::vitals::Effect::Poison, 200, 0);
                }
                // LivingEntity.knockback(0.4)：击退抗性（护甲材料）按比例减，减完没了就不动
                let k = 0.4 * (1.0 - self.player.vitals.guard.knockback.clamp(0.0, 1.0) as f64);
                if k > 0.0 {
                    let d = (self.player.pos - from).with_y(0.0).normalize_or_zero() * k;
                    let v = &mut self.player.delta;
                    *v = DVec3::new(v.x / 2.0 + d.x, if self.player.on_ground { (v.y / 2.0 + k).min(0.4) } else { v.y }, v.z / 2.0 + d.z);
                }
            }
        }
        if self.ride.is_none() && self.seat.is_none() && !self.player.flying {
            self.player.delta += out.push.clamp_length_max(0.2);
        }
    }

    /// 世界自己走一刻，把发生的事交给 fx。
    fn world_tick(&mut self, day: f64, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        self.mob_tick(day, w, fx);
        sim::food::kc::drive_mills(&mut self.mobs, &mut self.lv, &|q| w.block(q.x, q.y, q.z));
        use sim::level::{Body, Loose};
        let p = &self.player;
        let lv = &mut self.lv;
        lv.day = day.rem_euclid(24000.0);
        lv.clock = day.floor() as i64;
        lv.bodies.clear();
        if p.mode != GameMode::Spectator {
            lv.bodies.push(Body { bbox: p.bbox(), living: true, shift: self.keys.shift, on_ground: p.on_ground, hen: false });
            // 动物排在玩家后面：踩压力板、被活塞推
            lv.bodies.extend(self.mobs.list.iter().map(|m| Body { bbox: m.bbox(), living: m.alive(), shift: false, on_ground: m.on_ground, hen: m.kind == sim::mob::Kind::Chicken }));
        }
        let items = &mut fx.world.items;
        lv.loose.clear();
        lv.loose.extend(items.iter().map(|i| Loose { pos: i.pos, stack: i.picked.is_none().then_some(i.stack) }));
        // PocketComputerItem.inventoryTick：身上每台口袋电脑
        let mut looks = Vec::new();
        for s in self.inv.items.iter_mut().chain(self.inv.armor.iter_mut()).chain([&mut self.inv.offhand]).flatten() {
            if s.name() == "system_pocket_computer" {
                lv.cc_pocket(s, p.pos);
                if let (Some(id), _) = sim::tech::cc::item_state(s) {
                    let (on, blink) = lv.cc_pocket_state(s);
                    looks.push((id, if blink { 2 } else { on as u8 }));
                }
            }
        }
        if !looks.is_empty() || lv.cc.is_some() {
            crate::home::cc::set_looks(looks);
        }
        let list = lv.tick(&crate::interact::Sight(&*w), p.pos.floor().as_ivec3(), self.sim_radius);
        crate::cc_jobs::run(lv, p, &self.mobs);
        if !list.is_empty() {
            w.apply(&list);
        }
        let mut k = 0;
        items.retain_mut(|i| {
            let l = lv.loose[k];
            k += 1;
            if i.picked.is_some() {
                return true;
            }
            i.pos = l.pos;
            match l.stack {
                Some(s) => {
                    i.stack = s;
                    // 岩浆和火里烧掉
                    let hot = w.block(i.pos.x.floor() as i32, i.pos.y.floor() as i32, i.pos.z.floor() as i32);
                    let burn = world::blocks::reg().state(hot).lava() || matches!(world::blocks::reg().block(hot).name, "fire" | "soul_fire");
                    !burn || s.name().starts_with("netherite") || s.name() == "ancient_debris"
                }
                None => false,
            }
        });
        // 处理器的命令、延后到时间的命令（mod-effects-particles D6、D8）：在下面算爆炸伤生物之前执行，命令引起的爆炸才算得到
        self.lv.events.append(&mut self.mobs.out.events);
        crate::hooks::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
        let due = self.lv.release_later();
        if !due.is_empty() {
            crate::hooks::apply(due, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.interact.note);
        }
        for e in &self.lv.events {
            use sim::level::Event as E;
            use sim::vitals::Cause;
            match *e {
                E::Push { body, delta, launch } if body > 0 => {
                    if let Some(m) = self.mobs.list.get_mut(body - 1) {
                        m.pos += delta;
                        m.on_ground = false;
                        if let Some(d) = launch {
                            m.vel[d as usize / 2] = if d % 2 == 0 { 1.0 } else { -1.0 };
                        }
                    }
                }
                E::Zap { body } if body > 0 && body <= self.mobs.list.len() => {
                    self.mobs.hurt_from(&crate::interact::Sight(&*w), body - 1, 5.0, Cause::Lightning, 0, None, 0.0);
                }
                E::Crush { body, damage } | E::Burst { body, damage } | E::Slice { body, damage } | E::Flare { body, damage } | E::Harm { body, damage, .. } if body > 0 && body <= self.mobs.list.len() => {
                    // 原因和玩家那边一样（`fx.rs`）
                    let cause = match *e {
                        E::Crush { .. } => Cause::Anvil,
                        E::Burst { .. } => Cause::Firework,
                        E::Slice { .. } => Cause::Fan,
                        E::Harm { cause, .. } => cause,
                        _ => Cause::Flarestack,
                    };
                    self.mobs.hurt_from(&crate::interact::Sight(&*w), body - 1, damage, cause, 0, None, 0.0);
                }
                E::Explode { pos, power, .. } => {
                    for i in 0..self.mobs.list.len() {
                        let d = self.mobs.list[i].pos.distance(pos) / (power as f64 * 2.0);
                        if d <= 1.0 {
                            let k = 1.0 - d;
                            self.mobs.hurt_from(&crate::interact::Sight(&*w), i, ((k * k + k) / 2.0 * 7.0 * power as f64 * 2.0 + 1.0) as f32, Cause::Explosion, 0, Some(pos), k);
                        }
                    }
                }
                _ => {}
            }
        }
        let angry: Vec<IVec3> = self.lv.events.iter().filter_map(|e| if let sim::level::Event::Rouse { pos } = e { Some(*pos) } else { None }).collect();
        for p in angry {
            let env = self.mob_env(day);
            self.mobs.rouse(&crate::interact::Sight(&*w), &env, p);
        }
        self.lv.events.append(&mut self.mobs.out.events);
        self.hear(w);
        // 处理器交出的挥手命令（mod-interaction-events D10）
        crate::hooks::swing_cmds(&self.lv, &mut self.hands);
        fx.level(&mut self.lv, &mut self.player, &crate::interact::Sight(&*w));
        self.player.rained = self.lv.weather.is_raining() && {
            let b = self.player.bbox();
            let (x, z) = (self.player.pos.x.floor() as i32, self.player.pos.z.floor() as i32);
            let (roof, c) = (w.roof(x, z), w.climate(x, z));
            [b.min.y, b.max.y].iter().any(|y| sim::weather::rained(&self.lv.weather, c, roof, y.floor() as i32))
        };
        fx.lids.tick(|p| w.block(p.x, p.y, p.z));
        fx.home.tick(&self.lv, |p| w.block(p.x, p.y, p.z), self.player.pos + DVec3::Y * self.player.eye_height_target() as f64, &mut fx.world, &mut fx.sounds);
        crate::ambient::tick(&*w, &self.lv, &mut fx.world, &mut fx.sounds, self.player.pos.floor().as_ivec3());
        crate::ieanim::tick(&self.lv, |p| w.block(p.x, p.y, p.z), &mut fx.world, &mut fx.sounds, self.player.pos + DVec3::Y * self.player.eye_height_target() as f64);
    }

    /// 每刻：死了，或者执行过 `/carryon place`，就把抱着的东西放下。
    pub(crate) fn carry_tick(&mut self, w: &mut impl crate::interact::EditWorld) {
        if std::mem::take(&mut self.inv.carry_place) || !self.player.alive() {
            self.drop_carry(w);
        }
    }

    /// 抱着的东西放在最近的空地上（Carry On 的 `PlacementHandler.placeCarried`，死亡和指令都走这里）。
    /// 没有空地就掉成物品（`dropAsItem`）：方块一个，里面的东西各自掉出来。
    fn drop_carry(&mut self, w: &mut impl crate::interact::EditWorld) {
        use sim::haul::Load;
        let Some(load) = self.inv.carry.take() else { return };
        match *load {
            Load::Beast(m) => _ = self.mobs.set_beast(*m, self.player.pos),
            Load::Block { id, inside, hive } => {
                let c = self.player.pos.floor().as_ivec3();
                let free = |q: IVec3| {
                    let id = w.block(q.x, q.y, q.z);
                    let s = world::blocks::reg().state(id);
                    (id == world::AIR || s.flag(world::blocks::flag::REPLACEABLE)) && s.fluid == 0
                };
                let mut near: Vec<IVec3> = (-3..=3).flat_map(|x| (-3..=3).flat_map(move |y| (-3..=3).map(move |z| IVec3::new(x, y, z)))).collect();
                near.sort_by_key(|d| d.length_squared());
                // getDeathPlacementPos：放上去站得住，也不和玩家、生物重叠（isUnobstructed）
                let bodies: Vec<sim::Aabb> = self.mobs.list.iter().filter(|m| m.alive()).map(|m| m.bbox()).chain([self.player.bbox()]).collect();
                let clear = |q: IVec3| {
                    sim::collide::solid_boxes(id).iter().all(|b| {
                        let at = |i: usize| q.as_dvec3() + DVec3::new(b[i] as f64, b[i + 1] as f64, b[i + 2] as f64);
                        let part = sim::Aabb { min: at(0), max: at(3) };
                        !bodies.iter().any(|a| a.intersects(&part))
                    })
                };
                let spots: Vec<IVec3> = near.into_iter().map(|d| c + d).filter(|&q| free(q) && clear(q)).collect();
                let Some(q) = crate::interact::edit(w, &mut self.lv, |e| spots.into_iter().find(|&q| e.survives(id, q))) else {
                    let block = world::blocks::reg().item_id(id).map(|i| sim::item::Stack::new(i, 1));
                    let inside = inside.into_iter().flat_map(|b| b.items).flatten();
                    self.lv.events.extend(block.into_iter().chain(inside).map(|stack| sim::level::Event::Pop { pos: c, stack }));
                    return;
                };
                crate::interact::edit(w, &mut self.lv, |e| e.set_load(q, id, &inside));
                match hive {
                    Some(h) => _ = self.mobs.hives.insert(q, h),
                    None if sim::level::kind(id) == sim::level::Kind::Beehive => self.mobs.add_hive(q),
                    None => {}
                }
                if sim::level::kind(id) == sim::level::Kind::Feeder {
                    self.mobs.feeders.insert(q);
                }
            }
        }
    }

    /// 点了床（ServerPlayer.startSleepInBed）。
    pub fn lie_down(&mut self, head: IVec3, w: &impl Blocks) {
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let id = get(head);
        let r = world::blocks::reg();
        let foot = head - sim::place::vec(sim::place::facing_of(id));
        let p = self.player.pos;
        let near = |b: IVec3| (p.x - b.x as f64 - 0.5).abs() <= 3.0 && (p.y - b.y as f64).abs() <= 2.0 && (p.z - b.z as f64 - 0.5).abs() <= 3.0;
        if !near(head) && !near(foot) {
            self.say = Some("block.minecraft.bed.too_far_away");
            return;
        }
        if sim::uses::bed_blocked(&get, head) {
            self.say = Some("block.minecraft.bed.obstructed");
            return;
        }
        let set = r.block(id).name != "straw_bed" && self.spawn.map(|s| s.0) != Some(head);
        if set {
            self.spawn = Some((head, self.player.y_rot));
            self.say = Some("block.minecraft.set_spawn");
        }
        if !self.lv.is_night() {
            if !set {
                self.say = Some("block.minecraft.bed.no_sleep");
            }
            return;
        }
        self.sleep = Some((head, 0));
        self.sleep_timer = 0;
        self.player.flying = false;
        self.player.sprinting = false;
        self.player.pos = head.as_dvec3() + DVec3::new(0.5, 0.6875, 0.5);
        self.player.old_pos = self.player.pos;
        self.player.fall_distance = 0.0;
    }

    /// 时间走多快（BetterDays）：睡着了飞快地过，平时看设置。`t` = 世界时间。
    pub fn time_rate(&self, t: f64, rate: [i32; 2]) -> f64 {
        if self.sleep.is_some() {
            return SLEEP_SPEED;
        }
        // 23500 天亮，12500 天黑
        let night = (12500.0..23500.0).contains(&t.rem_euclid(24000.0));
        rate[night as usize] as f64 / 100.0
    }

    fn sleep_tick(&mut self, w: &mut impl crate::interact::EditWorld) {
        match &mut self.sleep {
            Some((head, n)) => {
                *n += 1;
                self.sleep_timer = (*n).min(100);
                let (head, n) = (*head, *n);
                let gone = sim::level::kind(w.block(head.x, head.y, head.z)) != sim::level::Kind::Bed;
                if std::mem::take(&mut self.morning) {
                    // TimeService.handleMorning
                    self.lv.weather.reset();
                    self.say = Some("Tempus fugit!");
                    self.wake(w);
                } else if gone {
                    self.wake(w);
                } else if n > 1 {
                    self.lv.weather.pass(SLEEP_SPEED as i32 - 1);
                }
            }
            None if self.sleep_timer > 0 => {
                self.sleep_timer = self.sleep_timer.max(100) + 1;
                if self.sleep_timer >= 110 {
                    self.sleep_timer = 0;
                }
            }
            None => {}
        }
    }

    /// 起床：站到床边，面朝床。
    pub fn wake(&mut self, w: &mut impl crate::interact::EditWorld) {
        let Some((head, _)) = self.sleep.take() else { return };
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let id = get(head);
        if sim::level::kind(id) != sim::level::Kind::Bed {
            return;
        }
        let out = bed_side(w, head, self.player.y_rot).unwrap_or(head.as_dvec3() + DVec3::new(0.5, 1.1, 0.5));
        self.stand_by(head, out);
        // 草床只能睡一次
        if world::blocks::reg().block(id).name == "straw_bed" {
            crate::interact::edit(w, &mut self.lv, |e| e.destroy(head, id, None, false));
        }
    }

    /// 站到 out，面朝床。
    fn stand_by(&mut self, head: IVec3, out: DVec3) {
        let d = head.as_dvec3() + 0.5 - out;
        let p = &mut self.player;
        (p.pos, p.old_pos) = (out, out);
        (p.y_rot, p.x_rot) = ((d.z.atan2(d.x).to_degrees() - 90.0) as f32, 0.0);
    }

    /// 死亡界面点了重生：换一副新身体，等重生点加载好再站过去（PlayerList.respawn）。
    pub fn respawn(&mut self) {
        let at = self.spawn.map_or(DVec3::new(0.5, 150.0, 0.5), |(p, _)| p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5));
        // 延后给旧身体的命令不给新身体（mod-effects-particles D6）
        self.lv.forget_player_cmds();
        // 附件只留标了 copyOnDeath 的（design.md D7）
        let mut keep = std::mem::take(&mut self.player.attachments);
        // 重生事件（mod-interaction-events D6）：筛之前留一份旧位置和旧附件，下一刻 life_tick 触发 PlayerClone
        if self.lv.hooks.has::<sim::hooks::PlayerClone>() {
            self.life.respawned(self.player.pos, keep.clone());
        }
        keep.on_death();
        let spectator = self.player.mode == sim::player::GameMode::Spectator;
        self.player = Player::new(at, self.player.mode);
        self.player.attachments = keep;
        // 不保留物品栏（没有 keepInventory）：新玩家是新的物品栏，全空、选中第 0 格，死着期间进去的东西也没了；
        // 旁观者整份留着（26.3 `ServerPlayer.restoreFrom`，vanilla-parity design.md D3）
        let inv = &mut self.inv;
        if !spectator {
            for s in inv.items.iter_mut().chain(&mut inv.armor).chain([&mut inv.offhand, &mut inv.carried]).chain(&mut inv.craft).chain(&mut inv.curios.slots) {
                *s = None;
            }
            inv.selected = 0;
        }
        inv.death_dropped = false;
        self.hands = Default::default();
        self.interact = Default::default();
        self.guns.reset();
        (self.sleep, self.sleep_timer, self.ride, self.seat) = (None, 0, None, None);
        (self.spawned, self.respawning) = (false, true);
    }

    /// 床边站得下就去床边；床没了就回出生点。返回 false = 还没加载好。
    fn find_bed(&mut self, w: &impl Blocks) -> bool {
        if let Some((head, yaw)) = self.spawn {
            if !w.column_loaded(head.x, head.z) {
                return false;
            }
            let bed = sim::level::kind(w.block(head.x, head.y, head.z)) == sim::level::Kind::Bed;
            match bed.then(|| bed_side(w, head, yaw)).flatten() {
                Some(out) => {
                    self.stand_by(head, out);
                    self.spawned = true;
                }
                None => {
                    self.spawn = None;
                    self.say = Some("block.minecraft.spawn.not_valid");
                    self.player.pos = DVec3::new(0.5, 150.0, 0.5);
                    self.player.old_pos = self.player.pos;
                }
            }
        }
        self.respawning = false;
        true
    }

    /// 这一帧准星指着的方块（画选中框用；原版每帧也 pick 一次，用帧内插值的位置）。旁观模式不显示。
    pub fn frame_hit(&self, w: &impl Blocks) -> Option<sim::collide::BlockHit> {
        if self.player.mode == GameMode::Spectator {
            return None;
        }
        crate::interact::pick(w, &self.player, self.pt as f64, self.real_view().and_then(|_| self.real.look(&self.player, self.pt))).filter(|_| !self.interact.off_block())
    }

    pub fn column(&self) -> (i32, i32) {
        ((self.player.pos.x.floor() as i32) >> 4, (self.player.pos.z.floor() as i32) >> 4)
    }

    /// 相机位置（世界坐标）和渲染用的相机。
    pub fn camera(&self, w: &impl Blocks) -> (DVec3, gfx::Camera) {
        let p = &self.player;
        let pt = self.pt;
        let mut pos = p.pos_at(pt as f64) + DVec3::new(0.0, p.eye_height_at(pt) as f64, 0.0);
        let (mut y_rot, mut x_rot) = (p.y_rot, p.x_rot);
        if let Some((head, _)) = self.sleep {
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
            let (x_rot, roll) = if self.sleep.is_none() { crate::parkour::camera(p, pt, x_rot) } else { (x_rot, 0.0) };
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
        let left = self.player.vitals.effects.iter().find(|e| e.0 == sim::vitals::Effect::Nausea).map(|e| e.1);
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
        let v = &self.player.vitals;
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
        let p = &self.player;
        let w = p.backwards_walk_dist_at(pt);
        let b = p.bob_at(pt);
        let pi = std::f32::consts::PI;
        Mat4::from_translation(Vec3::new((w * pi).sin() * b * 0.5, -((w * pi).cos() * b).abs(), 0.0))
            * Mat4::from_rotation_z(((w * pi).sin() * b * 3.0).to_radians())
            * Mat4::from_rotation_x((((w * pi - 0.2).cos() * b).abs() * 5.0).to_radians())
    }

    /// 现在拿着的：(物品, 附加信息)。
    fn held(&self) -> Option<(world::BlockId, u32)> {
        self.inv.selected_stack().map(|s| (s.id, s.tag))
    }

    /// 第三人称画自己；第一人称画手（旁观模式都不画手）。light = 眼睛那一格的 (天空, 方块) / 15。
    /// 返回两只手拿枪的位置（画了整个人的时候）。
    pub fn entity_vertices(&self, cam_pos: DVec3, out: &mut crate::blockitem::Verts, light: [f32; 2], gui: Option<&mut crate::gui::Gui>, maps: &mut crate::things::Maps) -> Option<[Mat4; 2]> {
        use crate::player_model::{Show, build};
        use crate::realcam::Body;
        let attack = self.attack();
        let held = self.held();
        let (p, pt) = (&self.player, self.pt);
        let body = self.real_view().map_or(Body::Hands, |v| v.body);
        let me = crate::modclient::ClientPlayer::new(&self.player, &self.inv);
        let mods = |layers| crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.lv.hooks), player: &me, layers };
        if let Body::Bound { place, back, depth } = body {
            let mut own = crate::blockitem::Verts::default();
            build(&mut own, p, pt, p.pos_at(pt as f64), Show::Body, attack, held, None, self.gear(), light, p.y_rot, false, &mods(false));
            crate::realcam::attach(own, out, &place, back, depth);
            return None;
        }
        if self.camera_type == CameraType::FirstPerson && matches!(body, Body::Hands) {
            let gun = self.guns.main.is_some() || self.guns.bomb.is_some() || self.guns.off.is_some() && held.is_none();
            if self.player.mode != GameMode::Spectator && self.sleep.is_none() && !gun {
                let map = self.inv.selected_stack().filter(|s| matches!(s.name(), "filled_map" | "system_pocket_computer")).zip(gui);
                let map = map.map(|(s, gui)| crate::hand::HeldMap { id: s.id, tag: s.tag, both: self.inv.offhand.is_none(), pocket: s.name() == "system_pocket_computer", lv: &self.lv, gui, maps });
                self.hands.build(out, &self.player, self.pt, self.shake(self.pt), light, map, &mods(false));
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
        let before = self.lv.events.len();
        for c in clicks {
            let (eff, cfg, p, inv) = (&mut self.eff, &self.eff_cfg, &self.player, &mut self.inv);
            let took = crate::interact::edit(w, &mut self.lv, |e| eff.click(c, cfg, p, inv, shift, e));
            if !took {
                match c {
                    crate::effortless::Click::Attack => self.interact.press_attack(),
                    crate::effortless::Click::Use => self.interact.press_use(),
                }
            }
        }
        thin_breaks(&mut self.lv.events, before);
    }

    /// 轻松建造的撤销 / 重做（会写回世界）。
    pub fn eff_history(&mut self, redo: bool, w: &mut impl crate::interact::EditWorld) {
        let before = self.lv.events.len();
        let shift = self.keys.shift;
        let (eff, cfg, p, inv) = (&mut self.eff, &self.eff_cfg, &self.player, &mut self.inv);
        crate::interact::edit(w, &mut self.lv, |e| if redo { eff.redo(cfg, p, inv, shift, e) } else { eff.undo(cfg, p, inv, shift, e) });
        thin_breaks(&mut self.lv.events, before);
    }

    /// 轻松建造的预览（只看不写）。
    fn eff_preview(&mut self, w: &mut impl crate::interact::EditWorld) {
        let held = self.eff_held[0] || self.eff_held[1] || self.interact.attack_down || self.interact.use_down;
        let shift = self.keys.shift;
        let v = crate::interact::Sight(&*w);
        let before = self.lv.events.len();
        {
            let mut e = sim::place::Edits::new(&v, &mut self.lv);
            self.eff.tick(&self.eff_cfg, &self.player, &self.inv, shift, held, &mut e);
        }
        self.lv.events.truncate(before);
    }

    /// 第一人称时自己的身体只投影子（第三人称时身体本来就画出来了，不用另给）。
    pub fn own_shadow(&self, cam_pos: DVec3, out: &mut crate::blockitem::Verts) -> Option<[Mat4; 2]> {
        if self.camera_type != CameraType::FirstPerson || self.player.mode == GameMode::Spectator {
            return None;
        }
        use crate::player_model::{Show, build};
        use crate::realcam::Body;
        let attack = self.attack();
        // 影子：姿势处理器照样走（影子里的手臂跟着变），层不调
        let me = crate::modclient::ClientPlayer::new(&self.player, &self.inv);
        let mods = crate::modworld::ModRender { content: modapi::client::render::RenderContent::of(&self.lv.hooks), player: &me, layers: false };
        match self.real_view().map_or(Body::Hands, |v| v.body) {
            Body::Whole => return None,
            // 身体已经画了，只差没画出来的头
            Body::Bound { place, back, .. } => {
                let mut head = crate::blockitem::Verts::default();
                build(&mut head, &self.player, self.pt, self.player.pos_at(self.pt as f64), Show::Head, attack, None, None, Default::default(), [1.0, 0.0], 0.0, false, &mods);
                crate::realcam::attach(head, out, &place, back, f32::NEG_INFINITY);
                return None;
            }
            Body::Hands => {}
        }
        Some(build(out, &self.player, self.pt, cam_pos, Show::All, attack, self.held(), self.guns.grip(), self.gear(), [1.0, 0.0], 0.0, false, &mods))
    }

    pub fn pt(&self) -> f32 {
        self.pt
    }

    /// 背上看得见的：鞘翅、枪。
    pub fn gear(&self) -> crate::curio::Gear {
        let mut g = self.inv.gear();
        g.nvg_age = self.warborn.age(self.ticks) + self.pt;
        g
    }
}

/// 床边能站的地方。
fn bed_side(w: &impl Blocks, head: IVec3, yaw: f32) -> Option<DVec3> {
    let get = |p: IVec3| w.block(p.x, p.y, p.z);
    let fits = |p: DVec3| sim::collide::no_collision(w, &sim::Aabb::at_feet(p, 0.6, 1.8), Default::default());
    sim::uses::bed_exit(&get, head, yaw, &fits)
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
        c.lv.day = 4000.0;
        c.lie_down(bed, &w);
        assert!(c.sleep.is_none() && c.spawn.unwrap().0 == bed);
        c.lie_down(bed, &w);
        assert_eq!(c.say, Some("block.minecraft.bed.no_sleep"));
        // 太远
        c.player.pos.x = 9.5;
        c.lie_down(bed, &w);
        assert_eq!(c.say, Some("block.minecraft.bed.too_far_away"));
        // 晚上：睡 100 刻到早上，站在床边、面朝床
        c.player.pos.x = 2.5;
        c.lv.day = 15000.0;
        c.lie_down(bed, &w);
        assert!(c.sleep.is_some());
        let mut n = 0;
        // 时间飞快地过，外面看到过了 24000 就叫醒
        let mut t = 15000.0;
        while c.sleep.is_some() && n < 200 {
            t += c.time_rate(t, [100, 50]);
            c.morning = t >= 24000.0;
            c.sleep_tick(&mut w);
            n += 1;
        }
        assert_eq!(n, 82);
        assert_eq!([5000.0, 15000.0, 23600.0].map(|t| c.time_rate(t, [100, 50])), [1.0, 0.5, 1.0]);
        let p = c.player.pos;
        assert!(c.sleep.is_none() && p.y == 64.0 && (p.x - 0.5).abs() <= 1.0 && (p.z - 0.5).abs() <= 2.0, "{p}");
        // 死了在床边重生；床没了回出生点
        c.player.pos = DVec3::new(40.5, 64.0, 40.5);
        c.player.hurt(sim::vitals::Cause::Void, 99.0);
        assert!(!c.player.alive());
        c.respawn();
        assert!(c.find_bed(&w) && c.spawned && c.player.alive() && c.player.vitals.health == 20.0);
        assert!((c.player.pos - DVec3::new(0.5, 64.0, 0.5)).length() < 2.5, "{}", c.player.pos);
        let lone = Flat(HashMap::new());
        c.respawn();
        assert!(c.find_bed(&lone) && !c.spawned && c.spawn.is_none());
        (c.player.pos, c.spawned) = (DVec3::new(2.5, 64.0, 0.5), true);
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

impl Controller {
    /// 电磁铁（ElectromagnetBlockEntity.tickServer → performMagnetAttraction）：这一刻吸的磁铁把范围里的掉落物往跟前拉。
    fn magnet_items(&mut self, fx: &mut crate::fx::Fx) {
        let magnets = std::mem::take(&mut self.lv.magnets);
        for m in &magnets {
            for it in fx.world.items.iter_mut() {
                // MAGNET_SOURCE_PREDICATE：没在拾取冷却、刚吸到跟前的 40 刻里不吸、已经被别的磁铁吸着的不吸、传送带上的不吸
                if it.stack.count == 0 || it.picked.is_some() || it.pickup_delay > 0 || !it.bbox().intersects(&m.area) {
                    continue;
                }
                if it.magnet.1 > 0 && it.tick_count.wrapping_sub(it.magnet.1) < sim::tech::magnet::COOLDOWN {
                    continue;
                }
                if it.magnet.0.is_some_and(|k| k != m.key) || it.no_magnet {
                    continue;
                }
                if let Some(v) = sim::tech::magnet::pull(m, it.pos) {
                    if it.magnet.0.is_none() {
                        let vol = 0.125 + fx.world.rng.d() as f32 * 0.25;
                        self.lv.sound_at(it.pos, "immersiveengineering:electromagnet", vol, 1.0);
                        it.magnet.0 = Some(m.key);
                    }
                    it.delta = v;
                }
                if it.pos.distance_squared(m.source) <= 1.0 {
                    it.magnet.1 = it.tick_count;
                }
            }
        }
    }

    /// 掉落物压着传送带（ItemEntity.tick → move → checkInsideBlocks → ConveyorBlock.entityInside），改完速度再乘这一刻的摩擦。
    fn belt_items(&mut self, w: &mut impl crate::interact::EditWorld, fx: &mut crate::fx::Fx) {
        let items = &mut fx.world.items;
        if !items.iter().any(|it| it.on_belt.is_some()) {
            return;
        }
        crate::interact::edit(w, &mut self.lv, |e| {
            for it in items.iter_mut() {
                let Some(f) = it.on_belt.take() else { continue };
                let bb = it.bbox().deflate(1.0e-5);
                let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
                let mut body = sim::tech::conveyor::Body {
                    id: it.id,
                    pos: it.pos,
                    old_y: it.old_y,
                    delta: it.delta,
                    width: 0.25,
                    height: 0.25,
                    player: false,
                    living: false,
                    shift: false,
                    flying: false,
                    on_ground: it.on_ground,
                    fall: it.fall,
                    tick_count: it.tick_count,
                    stack: Some(it.stack),
                    age: it.age,
                    pickup_delay: it.pickup_delay,
                    no_magnet: it.no_magnet,
                    split: &mut it.split,
                    chute: it.chute,
                };
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            e.conveyor_collide(IVec3::new(x, y, z), &mut body);
                        }
                    }
                }
                it.delta = body.delta;
                it.on_ground = body.on_ground;
                it.fall = body.fall;
                it.age = body.age;
                it.pickup_delay = body.pickup_delay;
                it.no_magnet = body.no_magnet;
                it.chute = body.chute;
                if body.pos != it.pos {
                    it.pos = body.pos;
                }
                it.stack.count = body.stack.map_or(0, |s| s.count);
                it.delta.x *= f;
                it.delta.y *= 0.98;
                it.delta.z *= f;
                if it.on_ground && it.delta.y < 0.0 {
                    it.delta.y *= -0.5;
                }
            }
        });
    }
}

fn is_machine(id: world::BlockId) -> bool {
    sim::level::kind(id) == sim::level::Kind::IeMultiblock
}

/// 碰箱压到沉浸工程多方块没有（先粗筛，再开编辑）。
/// 身子碰到刀片刺网的格子没有（RazorWireBlockEntity.onEntityCollision）。
fn touches_razor(w: &impl sim::collide::Blocks, bb: &sim::collide::Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| sim::tech::tk(w.block(x, y, z)) == sim::tech::Tk::RazorWire)))
}

fn touches_machine(w: &impl sim::collide::Blocks, bb: &sim::collide::Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| is_machine(w.block(x, y, z)))))
}
