//! 本地玩家的移动（原版 LocalPlayer / AbstractClientPlayer / Player / LivingEntity / Entity 里和移动有关的部分）。
//!
//! 每秒 20 次 `tick`，渲染时在上一刻和这一刻之间插值。
//! 坐标和角度沿用原版：yRot 是偏航（度，0 = 朝 +Z），xRot 是俯仰（度，正 = 往下看）。

pub mod ext;
pub mod remote;
pub mod shown;
pub mod steps;
mod fluids;

use crate::attribute;
use crate::collide::{self, Aabb, Blocks, Ctx, EPS};
use ext::DynBlocks;
use glam::{DVec2, DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

pub const WIDTH: f64 = 0.6;
pub const STAND_HEIGHT: f64 = 1.8;
pub const STAND_EYE: f32 = 1.62;
pub const CROUCH_HEIGHT: f64 = 1.5;
pub const CROUCH_EYE: f32 = 1.27;
/// 趴下（原版 Pose.SWIMMING 在陆地上就是爬行）：0.6×0.6，眼高 0.4。
pub const CRAWL_HEIGHT: f64 = 0.6;
pub const CRAWL_EYE: f32 = 0.4;
pub const WALKING_SPEED: f32 = 0.1; // Abilities.walkingSpeed，也是移动速度属性的基础值
const FLYING_SPEED: f32 = 0.05; // Abilities.flyingSpeed
const SPRINT_MULTIPLIER: f32 = 1.3; // 疾跑修饰 +30%（ADD_MULTIPLIED_TOTAL）
const SNEAKING_SPEED: f32 = 0.3; // 属性 sneaking_speed 默认值
const JUMP_STRENGTH: f32 = 0.42;
const GRAVITY: f64 = 0.08;
const STEP_HEIGHT: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Survival,
    Creative,
    Spectator,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Standing,
    Crouching,
    /// 趴下 / 爬行（原版 Pose.SWIMMING）。
    Crawling,
    /// 张着鞘翅飞（Pose.FALL_FLYING），身体大小和趴着一样。
    Gliding,
}

/// 原版 Input：这一刻按住的键。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub shift: bool,
    pub sprint: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub auto_jump: bool,
    /// 双击前进进入疾跑的窗口（tick），原版默认 7。
    pub sprint_window: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self { auto_jump: false, sprint_window: 7 }
    }
}

/// 原版 WalkAnimationState。
#[derive(Clone, Copy, Debug, Default)]
pub struct WalkAnimation {
    pub speed_old: f32,
    pub speed: f32,
    pub position: f32,
}

impl WalkAnimation {
    fn update(&mut self, target: f32, factor: f32) {
        self.speed_old = self.speed;
        self.speed += (target - self.speed) * factor;
        self.position += self.speed;
    }

    pub fn speed_at(&self, pt: f32) -> f32 {
        (self.speed_old + (self.speed - self.speed_old) * pt).min(1.0)
    }

    pub fn position_at(&self, pt: f32) -> f32 {
        self.position - self.speed * (1.0 - pt)
    }
}

/// 收着的翅膀（ElytraAnimationState 的默认值）。
const WING_REST: glam::Vec3 = glam::Vec3::new(0.261_799_4, 0.0, -0.261_799_4);

#[derive(Clone)]
pub struct Player {
    /// 模组挂在玩家上的数据（design.md D7）。
    pub attachments: crate::attach::Attachments,
    /// 哪些物品现在用不了（`Player.getCooldowns`）；`Game::body_tick` 每刻走一下。
    pub cooldowns: crate::cooldown::ItemCooldowns,
    /// 还要几刻才能再捡经验球（`takeXpDelay`），不存档。
    pub take_xp_delay: u8,
    /// 模组把他藏起来了（[`crate::hooks::Cmd::Hide`]）：第三人称不画，生物丢目标。
    pub hidden: bool,
    /// 玩家名（`getName`）；不知道是谁时是空的。
    pub name: String,
    pub pos: DVec3,
    pub old_pos: DVec3,
    pub delta: DVec3,
    pub y_rot: f32,
    pub x_rot: f32,
    pub y_body_rot: f32,
    pub y_body_rot_o: f32,
    pub y_head_rot: f32,
    pub y_head_rot_o: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub minor_horizontal_collision: bool,
    pub vertical_collision: bool,
    pub fall_distance: f64,
    pub mode: GameMode,
    /// 上一个模式（`getPreviousGameModeForPlayer`），没换过就是 None。
    pub previous_mode: Option<GameMode>,
    pub flying: bool,
    pub sprinting: bool,
    /// LocalPlayer.crouching（决定是否慢走）。
    pub crouching: bool,
    pub pose: Pose,
    pub tick_count: u32,
    /// 趴下动画进度 0..1（原版 LivingEntity.swimAmount）。
    pub swim_amount: f32,
    pub swim_amount_o: f32,
    pub walk: WalkAnimation,
    pub walk_dist: f32,
    pub walk_dist_o: f32,
    pub bob: f32,
    pub bob_o: f32,
    /// 相机眼高的平滑（原版 Camera.tick）。
    pub eye_height: f32,
    pub eye_height_o: f32,
    /// 视野倍率的平滑（原版 GameRenderer.tickFov）。
    pub fov_modifier: f32,
    pub fov_modifier_o: f32,

    /// 这一刻的按键（`LocalPlayer.input`）。
    pub keys: Keys,
    xxa: f32,
    zza: f32,
    jumping: bool,
    speed: f32,
    no_jump_delay: i32,
    jump_trigger_time: i32,
    sprint_trigger_time: i32,
    auto_jump_time: i32,
    boxes: Vec<Aabb>,
    /// 踩着的那一格。
    support: Option<IVec3>,
    /// 下一次移动要乘的黏滞系数。
    stuck: Option<DVec3>,
    /// 身体泡在水、岩浆里多深（格）。
    pub water: f64,
    pub lava: f64,
    /// 在淋雨（外面每刻填）。
    pub rained: bool,
    /// 眼睛在水里、岩浆里。
    pub eye_water: bool,
    pub eye_lava: bool,
    /// 上一刻眼睛在水或能游泳的模组流体里（原版 wasEyeInWater：游泳、潜水判断用）。
    under: bool,
    /// 泡在哪些模组流体里（fluids.rs）。
    soak: fluids::Soak,
    pub swimming: bool,
    /// 在水里待久了看得更远（0..600）。
    water_vision: i32,
    first_tick: bool,
    /// 这一刻要响的声音：(名字, 音量, 音调, 音调浮动)。
    pub sounds: Vec<(String, f32, f32, f32)>,
    /// 要冒的粒子：(名字, 位置, 散开, 个数)。
    pub puffs: Vec<(&'static str, DVec3, DVec3, u32)>,
    pub vitals: crate::vitals::Vitals,
    /// 经验和分数。
    pub xp: crate::experience::Xp,
    /// 这一刻落地了：(踩着哪格, 落了多远)。
    pub landed: Option<(IVec3, f64)>,
    /// 这一刻在会弹的方块上起跳、弹起来，脚下冒的粒子。
    pub sprung: Option<world::Identifier>,
    /// 骑着动物、坐着。
    pub riding: bool,
    /// 身上穿着能用的鞘翅、身上连着几支烟花（外面每刻填）。
    pub elytra: bool,
    /// 模组给的飞行、无敌（`Cmd::SetAbilities`）；不存档，重生后没有。
    pub wings: bool,
    pub god: bool,
    /// 移动速度属性上的修饰符（`Cmd::SetSpeedModifier`，`ADD_MULTIPLIED_BASE`）；不存档，重生后没有。
    pub speed_modifiers: Vec<(world::Identifier, f32)>,
    /// 世界的规则和难度里玩家要用的（`Level::brief` 每刻抄来；默认是原版默认值）。
    pub world: crate::gamerules::ForPlayer,
    /// 世界边界（`Level::brief` 每刻抄来）。
    pub border: crate::border::Border,
    /// 主手是左手（`Player.getMainArm`，他在设置里选的）。
    pub left_handed: bool,
    /// 举着望远镜（WarBorn，UseAnim.SPYGLASS）：0 没有、1 主手、2 副手。
    pub scoping: u8,
    /// 按住用着模组的东西（`ItemUse::start_using`）：0 没有、1 主手、2 副手。
    pub holding: u8,
    /// 按住了几刻；不发给别人。
    pub held_for: u32,
    /// 正举着能挡的东西，过了它的延迟（`LivingEntity.isBlocking`）；不发给别人，副本自己看手里的东西算。
    pub guarding: bool,
    /// 按住用着的是弓：视野跟着拉弓收窄（`AbstractClientPlayer.getFieldOfViewModifier`）；不发给别人。
    pub drawing_bow: bool,
    pub boost: u32,
    /// 张着鞘翅飞了多少刻，0 = 没在飞。
    pub gliding: u32,
    /// 翅膀张开的角度 (x, y, z) 和上一刻的。
    pub wing: glam::Vec3,
    pub wing_o: glam::Vec3,
    /// 披风跟到哪了（`ClientAvatarState` 的 `xCloak` 等）。
    pub cloak: DVec3,
    pub cloak_o: DVec3,
    /// 最后爬过的东西（死亡消息用），落地清掉。
    pub(crate) climbed: Option<&'static str>,
    /// 模组的扩展（parcool-mod design.md D1）。
    pub ext: ext::ExtSlot,
    /// 准星指着的方块（扩展用，持有玩家的一方每刻填）。
    pub aim: Option<IVec3>,
    /// 这一刻的位置被扩展定死了，不碰撞。
    pinned: bool,
    /// 自己在客户端走路的人报来的：他那边强制趴着（扩展只在他那边跑）。
    pub forced_crawl: bool,
    /// 受伤时当场触发事件要用的东西（mod-entity-ai design.md D9）；没人订阅时是 None。
    pub bus: Option<Box<crate::hooks::DamageBus>>,
    /// 这次死亡的死亡事件已经在 `hurt_in` 里触发过了。
    pub(crate) death_told: bool,
    /// 这一刻还没分发的受伤记录：(原因, 实际扣掉的血量, 减伤之前的伤害)，`hurt` 真的扣了血就记一条，最多
    /// [`crate::hooks::HURTS_MAX`] 条（满了丢最早的）。只在内存里，不存档；持有玩家的一方每刻取走
    /// （mod-interaction-events design.md D6）。
    pub hurts: Vec<(crate::vitals::Cause, f32, f32)>,
    /// 这一刻全挡住的，还没告诉进度（`entity_hurt_player` 的 `blocked`）；同 `hurts` 由持有玩家的一方每刻取走。
    pub deflected: Vec<crate::vitals::Cause>,
    /// 身上的效果交出、还没执行的命令（mod-effects-particles design.md D2）：持有玩家的一方在 `live` 之后取走执行。
    pub fx_cmds: Vec<crate::hooks::Cmd>,
    /// 被打飞、炸飞了几次（26.3 `Entity.hurtMarked`）：这时的速度要告诉他自己。只在内存里。
    pub knocks: u32,
    /// 最近一次打飞后的速度。另记一份：客户端自己走路的人，`delta` 同一刻里会被盖成走了多远。
    pub knock: DVec3,
    /// 被风爆、爆炸推过的速度，全加在一起（`Player.pushFromExplosion`）：客户端加在自己的速度上，不是换掉。只在内存里。
    pub pushed: DVec3,
    /// 最近一次打飞时的 `pushed`：之前推的已经在 `knock` 里了，不再另外告诉他。
    pub knock_pushed: DVec3,
    /// 位置由客户端报来的：最近报的那一步走了多少（`ServerPlayer.lastKnownClientMovement`）。网络一抖，服务端一刻里会收到
    /// 两步或者一步没有，不能拿 `old_pos` 算。None = 不是报来的。
    pub reported: Option<DVec3>,
}

fn wrap_degrees(a: f32) -> f32 {
    let mut a = a % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

fn impulse(pos: bool, neg: bool) -> f32 {
    if pos == neg { 0.0 } else if pos { 1.0 } else { -1.0 }
}

impl Player {
    /// 写上名字。
    pub fn named(mut self, name: String) -> Self {
        self.name = name;
        self
    }

    pub fn new(pos: DVec3, mode: GameMode) -> Self {
        Self {
            name: String::new(),
            attachments: Default::default(),
            cooldowns: Default::default(),
            take_xp_delay: 0,
            hidden: false,
            pos,
            old_pos: pos,
            delta: DVec3::ZERO,
            y_rot: 0.0,
            x_rot: 0.0,
            y_body_rot: 0.0,
            y_body_rot_o: 0.0,
            y_head_rot: 0.0,
            y_head_rot_o: 0.0,
            on_ground: false,
            horizontal_collision: false,
            minor_horizontal_collision: false,
            vertical_collision: false,
            fall_distance: 0.0,
            mode,
            previous_mode: None,
            flying: mode == GameMode::Spectator,
            sprinting: false,
            crouching: false,
            pose: Pose::Standing,
            tick_count: 0,
            swim_amount: 0.0,
            swim_amount_o: 0.0,
            walk: WalkAnimation::default(),
            walk_dist: 0.0,
            walk_dist_o: 0.0,
            bob: 0.0,
            bob_o: 0.0,
            eye_height: STAND_EYE,
            eye_height_o: STAND_EYE,
            fov_modifier: 1.0,
            fov_modifier_o: 1.0,
            keys: Keys::default(),
            xxa: 0.0,
            zza: 0.0,
            jumping: false,
            speed: WALKING_SPEED,
            no_jump_delay: 0,
            jump_trigger_time: 0,
            sprint_trigger_time: 0,
            auto_jump_time: 0,
            boxes: Vec::new(),
            support: None,
            stuck: None,
            water: 0.0,
            rained: false,
            lava: 0.0,
            eye_water: false,
            eye_lava: false,
            under: false,
            soak: Default::default(),
            sprung: None,
            riding: false,
            elytra: false,
            wings: false,
            god: false,
            speed_modifiers: Vec::new(),
            world: Default::default(),
            border: Default::default(),
            left_handed: false,
            scoping: 0,
            holding: 0,
            held_for: 0,
            guarding: false,
            drawing_bow: false,
            boost: 0,
            gliding: 0,
            wing: WING_REST,
            wing_o: WING_REST,
            cloak: DVec3::ZERO,
            cloak_o: DVec3::ZERO,
            swimming: false,
            water_vision: 0,
            first_tick: true,
            sounds: Vec::new(),
            puffs: Vec::new(),
            vitals: Default::default(),
            xp: Default::default(),
            landed: None,
            climbed: None,
            ext: Default::default(),
            aim: None,
            pinned: false,
            forced_crawl: false,
            bus: None,
            death_told: false,
            hurts: Vec::new(),
            deflected: Vec::new(),
            fx_cmds: Vec::new(),
            knocks: 0,
            knock: DVec3::ZERO,
            pushed: DVec3::ZERO,
            knock_pushed: DVec3::ZERO,
            reported: None,
        }
    }

    /// 别的东西把他打飞、炸飞了，速度变成 `delta`。
    pub fn knocked(&mut self, delta: DVec3) {
        // `Entity.setDeltaMovement`
        if !delta.is_finite() {
            return;
        }
        (self.delta, self.knock, self.knock_pushed) = (delta, delta, self.pushed);
        self.knocks = self.knocks.wrapping_add(1);
    }

    /// 爆炸推了他一把：加在现在的速度上（`Entity.push`）。
    pub fn push(&mut self, v: DVec3) {
        self.delta += v;
        self.pushed += v;
    }

    /// 他一刻走多少（`Entity.getKnownMovement`）：扔东西时加在扔出去的速度上。`delta` 在服务端不算数。
    pub fn known_movement(&self) -> DVec3 {
        self.reported.unwrap_or(self.pos - self.old_pos)
    }

    /// 往上抛 `up`，按击退抗性打折（`IronGolem.doHurtTarget`）。
    pub fn throw_up(&mut self, up: f64) {
        let k = 1.0 - self.vitals.guard_now().knockback as f64;
        if k > 0.0 {
            self.knocked(self.delta + DVec3::Y * up * k);
        }
    }

    pub fn may_fly(&self) -> bool {
        self.mode != GameMode::Survival || self.wings
    }

    pub fn set_mode(&mut self, mode: GameMode) {
        if mode != self.mode {
            self.previous_mode = Some(self.mode);
        }
        self.mode = mode;
        match mode {
            GameMode::Survival => self.flying = false,
            GameMode::Creative => {}
            GameMode::Spectator => self.flying = true,
        }
    }

    /// LocalPlayer.getWaterVision。
    pub fn water_vision(&self) -> f32 {
        if !self.eye_water {
            return 0.0;
        }
        let t = self.water_vision as f32;
        (t / 100.0).clamp(0.0, 1.0) * 0.6 + ((t - 100.0) / 500.0).clamp(0.0, 1.0) * 0.4
    }

    /// EntityFluidInteraction.update + Entity.updateFluidInteraction：泡了多深、眼睛在不在里面、被水流推。
    fn update_fluids(&mut self, w: &impl Blocks) {
        self.under = self.eye_swims();
        let was = self.wet();
        (self.water, self.lava, self.eye_water, self.eye_lava) = (0.0, 0.0, false, false);
        self.soak = Default::default();
        let b = self.bbox().deflate(0.001);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.ceil().as_ivec3() - 1);
        let feet = self.pos.floor().as_ivec3();
        let eye = self.pos.y + self.eye_height_target() as f64;
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        self.soak.set_feet(reg().state(get(feet)).liquid);
        // 水、岩浆，后面是 soak 里的模组流体
        let mut push = [(DVec3::ZERO, 0u32); fluids::PUSHES];
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let p = IVec3::new(x, y, z);
                    let Some(f) = crate::fluid::fluid_of(get(p)) else { continue };
                    let top = y as f64 + crate::fluid::height(&get, p) as f64;
                    if top < b.min.y {
                        continue;
                    }
                    if x == feet.x && z == feet.z && eye >= y as f64 && eye <= top {
                        match f.kind {
                            world::blocks::WATER => self.eye_water = true,
                            world::blocks::LAVA => self.eye_lava = true,
                            k => self.soak.set_eye(k),
                        }
                    }
                    let deep = top - self.pos.y;
                    let (i, h) = if f.water() {
                        self.water = self.water.max(deep);
                        (0, self.water)
                    } else if f.lava() {
                        self.lava = self.lava.max(deep);
                        (1, self.lava)
                    } else {
                        let Some((i, h)) = self.soak.touch(f.kind, deep) else { continue };
                        (2 + i, h)
                    };
                    let k = if h < 0.4 { h } else { 1.0 };
                    if !self.flying {
                        let s = &mut push[i];
                        s.0 += crate::fluid::flow(&get, p) * k;
                        s.1 += 1;
                    }
                }
            }
        }
        if self.wet() {
            self.fall_distance = 0.0;
            if !was && !self.first_tick && !self.no_physics() {
                // doWaterSplashEffect
                let d = self.delta;
                let v = ((d.x * d.x * 0.2 + d.y * d.y + d.z * d.z * 0.2).sqrt() * 0.2).min(1.0) as f32;
                self.sound(if v < 0.25 { "entity.player.splash" } else { "entity.player.splash.high_speed" }, v, 1.0, 0.4);
            }
        } else if self.lava > 0.0 {
            self.fall_distance *= 0.5;
        }
        self.first_tick = false;
        if self.no_physics() {
            return;
        }
        for (i, (v, n)) in push.into_iter().enumerate() {
            if n == 0 || v.length_squared() < 1.0e-5 {
                continue;
            }
            let scale = match i {
                0 => 0.014,
                1 => 0.007 / 3.0,
                _ => match self.soak.push_scale(i - 2) {
                    Some(s) => s,
                    None => continue,
                },
            };
            let mut v = v / n as f64 * scale;
            if self.delta.x.abs() < 0.003 && self.delta.z.abs() < 0.003 && v.length() < 0.0045 {
                v = v.normalize() * 0.0045;
            }
            self.delta += v;
        }
        let eye_swims = self.eye_swims();
        if eye_swims != self.under {
            self.sound(if eye_swims { "ambient.underwater.enter" } else { "ambient.underwater.exit" }, 1.0, 1.0, 0.0);
        }
        // updateSwimming
        self.swimming = !self.flying
            && self.sprinting
            && (self.wet() || self.in_swimmable())
            && (self.swimming || (self.under || self.eye_in_swimmable()) && self.feet_swims());
        // waterVisionTime
        self.water_vision = (self.water_vision + if self.eye_water { 1 } else { -10 }).clamp(0, 600);
    }

    /// 只在浅水里（头在外面）：不能疾跑。
    fn shallow(&self) -> bool {
        (self.wet() || self.in_swimmable()) && !self.under
    }

    pub fn no_physics(&self) -> bool {
        self.mode == GameMode::Spectator || self.pinned
    }

    pub fn height(&self, pose: Pose) -> f64 {
        match pose {
            Pose::Standing => STAND_HEIGHT,
            Pose::Crouching => CROUCH_HEIGHT,
            Pose::Crawling | Pose::Gliding => CRAWL_HEIGHT,
        }
    }

    pub fn eye_height_target(&self) -> f32 {
        if let Some(e) = self.ask_ext(None, |e| e.eye_height()) {
            return e;
        }
        match self.pose {
            Pose::Standing => STAND_EYE,
            Pose::Crouching => CROUCH_EYE,
            Pose::Crawling | Pose::Gliding => CRAWL_EYE,
        }
    }

    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, WIDTH, self.height(self.pose))
    }

    pub fn can_fit(&self, w: &impl Blocks, pose: Pose) -> bool {
        collide::no_collision(w, &Aabb::at_feet(self.pos, WIDTH, self.height(pose)).deflate(EPS), self.ctx())
    }

    /// 脚手架这类看谁在碰的方块要的信息。
    pub fn ctx(&self) -> Ctx {
        Ctx { bottom: self.pos.y, descending: self.keys.shift }
    }

    /// 脚所在那一格的方块。
    pub(crate) fn in_block(&self, w: &impl Blocks) -> BlockId {
        let p = self.pos.floor().as_ivec3();
        w.block(p.x, p.y, p.z)
    }

    /// 原版 Entity.checkSupportingBlock：脚底真正踩着的那一格（离中心最近的）。
    fn find_support(&self, w: &impl Blocks) -> Option<IVec3> {
        let b = self.bbox();
        let feet = Aabb { min: DVec3::new(b.min.x, b.min.y - 1.0e-6, b.min.z), max: DVec3::new(b.max.x, b.min.y, b.max.z) };
        let mut boxes = Vec::new();
        collide::collect(w, &feet, self.ctx(), &mut boxes);
        let cell = |a: &Aabb| ((a.min + a.max) * 0.5).floor().as_ivec3();
        let dist = |c: IVec3| (c.as_dvec3() + 0.5).distance_squared(self.pos);
        boxes.iter().map(cell).min_by(|a, b| dist(*a).total_cmp(&dist(*b)))
    }

    /// 原版 Entity.getOnPos(offset)：影响脚下的那一格。
    pub fn on_pos(&self, w: &impl Blocks, offset: f64) -> IVec3 {
        let y = (self.pos.y - offset).floor() as i32;
        match self.support {
            Some(s) => {
                let id = w.block(s.x, s.y, s.z);
                let r = reg();
                let tall = (offset <= 0.5 && r.tag(id, "fences")) || r.tag(id, "walls") || r.block(id).is("FenceGateBlock");
                if offset <= 1.0e-5 || tall { s } else { IVec3::new(s.x, y, s.z) }
            }
            None => IVec3::new(self.pos.x.floor() as i32, y, self.pos.z.floor() as i32),
        }
    }

    /// 脚下的方块（脚步声、摩擦）。
    pub fn block_on(&self, w: &impl Blocks, offset: f64) -> BlockId {
        let p = self.on_pos(w, offset);
        w.block(p.x, p.y, p.z)
    }

    /// 自己这一格的系数是 1 就看脚下那格（getBlockSpeedFactor / getBlockJumpFactor）。
    /// getBlockSpeedFactor；身上的模组效果能替它说了算（`MobEffect::block_speed_factor`）。
    fn speed_factor(&self, w: &impl Blocks) -> f32 {
        let own = crate::effect::behaviours(&self.vitals).find_map(|b| b.block_speed_factor(&|| self.block_on(w, 0.500_001)));
        if let Some(k) = own {
            return k;
        }
        let k = self.block_factor(w, |b| b.speed);
        // LivingEntity.getBlockSpeedFactor：lerp(movement_efficiency, k, 1)
        match self.vitals.attribute(attribute::MOVEMENT_EFFICIENCY, 0.0, 1.0) {
            Some(e) => k + e as f32 * (1.0 - k),
            None => k,
        }
    }

    /// getEffectiveGravity：缓降往下掉时最多 0.01。
    fn gravity(&self) -> f64 {
        if self.delta.y <= 0.0 && self.vitals.has(crate::vitals::Effect::SlowFalling) { self.pull().min(0.01) } else { self.pull() }
    }

    /// 重力属性（`LivingEntity.getDefaultGravity`）。
    fn pull(&self) -> f64 {
        self.vitals.attribute(attribute::GRAVITY, 0.0, 1.0).unwrap_or(GRAVITY)
    }

    /// 挖掘速度的效果倍数（Player.getDestroySpeed）：急迫每级 +20%，挖掘疲劳 0.3 / 0.09 / 0.0027 / 0.00081。
    pub fn dig_factor(&self) -> f32 {
        use crate::vitals::Effect;
        let haste = self.vitals.amp(Effect::Haste).map_or(1.0, |a| 1.0 + 0.2 * (a as f32 + 1.0));
        let tired = self.vitals.amp(Effect::MiningFatigue).map_or(1.0, |a| [0.3, 0.09, 0.0027, 8.1e-4][(a as usize).min(3)]);
        haste * tired
    }

    fn block_factor(&self, w: &impl Blocks, f: impl Fn(&world::blocks::Block) -> f32) -> f32 {
        let here = f(reg().block(self.in_block(w)));
        if here == 1.0 { f(reg().block(self.block_on(w, 0.500_001))) } else { here }
    }

    /// 原版 LivingEntity.onClimbable：梯子、藤蔓、脚手架，以及梯子上方打开的同向活板门。
    pub fn on_climbable(&self, w: &impl Blocks) -> bool {
        if self.flying || self.no_physics() {
            return false;
        }
        let r = reg();
        let id = self.in_block(w);
        // PostBlock.isLadder：杆子能爬
        if r.tag(id, "climbable") || crate::tech::posts::is_post(id) || self.ask_ext(false, |e| e.on_climbable(self, &DynBlocks(w))) {
            return true;
        }
        // FluidPipeBlockEntity.onEntityCollision：盖了脚手架的管道碰着就像梯子（applyLadderLogic）
        let b = self.bbox().deflate(1.0e-5);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let q = w.block(x, y, z);
                    if q != world::AIR && crate::tech::tk(q) == crate::tech::Tk::Pipe && r.is(q, "cover", "true") {
                        return true;
                    }
                }
            }
        }
        let p = self.pos.floor().as_ivec3();
        let below = w.block(p.x, p.y - 1, p.z);
        r.is(id, "open", "true") && r.block(id).is("TrapDoorBlock") && r.block(below).is("LadderBlock") && r.get(id, "facing") == r.get(below, "facing")
    }

    /// 身体碰到的黏人方块（原版 makeStuckInBlock）：蜘蛛网、甜浆果丛、细雪。
    fn stuck_in(&self, w: &impl Blocks) -> Option<DVec3> {
        let b = self.bbox().deflate(1.0e-5);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        let mut out = None;
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let id = w.block(x, y, z);
                    out = match reg().block(id).name {
                        "cobweb" => Some(crate::effect::behaviours(&self.vitals).find_map(|b| b.cobweb_speed()).unwrap_or(DVec3::new(0.25, 0.05, 0.25))),
                        "sweet_berry_bush" => Some(DVec3::new(0.8, 0.75, 0.8)),
                        "powder_snow" => Some(DVec3::new(0.9, 1.5, 0.9)),
                        _ if crate::behavior::any() => crate::behavior::of_state(id).and_then(|b| b.stuck_multiplier(id)).or(out),
                        _ => out,
                    };
                }
            }
        }
        out
    }

    /// 移动速度属性（含疾跑修饰）。
    pub fn movement_speed_attribute(&self) -> f32 {
        self.movement_speed_with(self.ask_ext(0.0, |e| e.speed_add()))
    }

    /// 同上，属性的基础值另加 `add`（扩展在自己手里算的时候用）。
    pub fn movement_speed_with(&self, add: f32) -> f32 {
        // LivingEntity.tryAddFrost：冻着走得慢
        let add = add - 0.05 * self.vitals.frost();
        // 迅捷：ADD_MULTIPLIED_TOTAL 每级 +20%
        let speed = self.vitals.amp(crate::vitals::Effect::Speed).map_or(1.0, |a| 1.0 + 0.2 * (a as f32 + 1.0));
        // 缓慢：ADD_MULTIPLIED_TOTAL 每级 −15%
        let speed = speed * self.vitals.amp(crate::vitals::Effect::Slowness).map_or(1.0, |a| (1.0 - 0.15 * (a as f32 + 1.0)).max(0.0));
        let more = (1.0 + self.speed_modifiers.iter().map(|m| m.1).sum::<f32>()).max(0.0);
        let times = if self.sprinting { SPRINT_MULTIPLIER } else { 1.0 } * more * speed;
        if let Some(v) = self.vitals.attribute(attribute::Attribute::MovementSpeed, add as f64, times as f64) {
            return v as f32;
        }
        let base = WALKING_SPEED + add;
        (if self.sprinting { base * SPRINT_MULTIPLIER } else { base }) * more * speed
    }

    /// 换掉移动速度属性上这个 id 的修饰符；None 是去掉。
    pub fn set_speed_modifier(&mut self, id: world::Identifier, amount: Option<f32>) {
        self.speed_modifiers.retain(|m| m.0 != id);
        self.speed_modifiers.extend(amount.map(|a| (id, a)));
    }

    /// 原版 Entity.turn：鼠标位移 × 0.15 度。
    pub fn turn(&mut self, dx: f64, dy: f64) {
        self.x_rot = (self.x_rot + (dy * 0.15) as f32).clamp(-90.0, 90.0);
        self.y_rot += (dx * 0.15) as f32;
    }

    /// 原版 Entity.getViewVector。
    pub fn look_vector(&self) -> glam::Vec3 {
        let (y, x) = (self.y_rot.to_radians(), self.x_rot.to_radians());
        glam::Vec3::new(-y.sin() * x.cos(), -x.sin(), y.cos() * x.cos())
    }

    /// 每秒 20 次。`keys` 是这一刻按住的键。
    pub fn tick(&mut self, w: &impl Blocks, keys: Keys, opts: &Options) {
        // 原版 LocalPlayer.tick：脚下这一列没加载就整个跳过。
        // （不同：飞得够高、肯定撞不到东西时照常走。）
        if !w.open(self.pos) && !self.no_physics() {
            self.old_pos = self.pos;
            return;
        }

        self.riding = false;
        // Player.tick 开头：noPhysics = isSpectator()
        self.pinned = false;
        // Entity.baseTick / ClientAvatarState.tick
        self.old_pos = self.pos;
        self.walk_dist_o = self.walk_dist;
        self.move_cloak();
        self.y_body_rot_o = self.y_body_rot;
        self.y_head_rot_o = self.y_head_rot;
        self.tick_count += 1;
        self.landed = None;

        // Player.tick 开头
        if self.no_physics() {
            self.on_ground = false;
        }

        self.update_fluids(w);

        self.move_swim();

        self.local_ai_step(w, keys, opts);

        self.turn_body();

        // Player.tick 末尾
        self.update_pose(w);
        self.move_wings();
        // PlayerTickEvent.Post
        self.with_ext((), |e, p| e.tick(p, &DynBlocks(w)));

        self.smooth_view();
    }

    /// 骑着动物的一刻：位置由坐骑定，自己不走（代替 tick）。
    pub fn ride(&mut self, w: &impl Blocks, pos: DVec3) {
        self.move_cloak();
        (self.old_pos, self.pos, self.delta) = (self.pos, pos, DVec3::ZERO);
        (self.walk_dist_o, self.bob_o) = (self.walk_dist, self.bob);
        (self.y_body_rot_o, self.y_head_rot_o) = (self.y_body_rot, self.y_head_rot);
        self.swim_amount_o = self.swim_amount;
        self.swim_amount = 0.0;
        self.tick_count += 1;
        self.bob *= 0.6;
        (self.fall_distance, self.on_ground, self.landed) = (0.0, true, None);
        (self.flying, self.sprinting, self.crouching, self.swimming, self.riding) = (false, false, false, false, true);
        self.keys = Keys::default();
        self.pose = Pose::Standing;
        self.walk.update(0.0, 0.4);
        self.update_fluids(w);
        self.y_head_rot = self.y_rot;
        self.tick_head_turn(self.y_rot);
        self.gliding = 0;
        self.move_wings();
        self.smooth_view();
    }

    /// ClientAvatarState.moveCloak：每刻跟上 1/4；差得太远（传送）直接跳过去，三个轴各管各的。
    fn move_cloak(&mut self) {
        self.cloak_o = self.cloak;
        for i in 0..3 {
            let d = self.pos[i] - self.cloak[i];
            if d.abs() > 10.0 {
                self.cloak[i] = self.pos[i];
                self.cloak_o[i] = self.pos[i];
            } else {
                self.cloak[i] += d * 0.25;
            }
        }
    }

    /// ElytraAnimationState.tick：翅膀往目标角度靠。
    fn move_wings(&mut self) {
        use std::f32::consts::PI;
        self.wing_o = self.wing;
        let to = if self.gliding > 0 {
            let v = self.delta.normalize_or_zero().y as f32;
            let k = if v < 0.0 { 1.0 - (-v).powf(1.5) } else { 1.0 };
            glam::Vec3::new(PI / 12.0 + (PI / 9.0 - PI / 12.0) * k, 0.0, -PI / 12.0 + (PI / 12.0 - PI / 2.0) * k)
        } else if self.is_crouching_pose() {
            glam::Vec3::new(PI * 2.0 / 9.0, 0.087_266_46, -PI / 4.0)
        } else {
            WING_REST
        };
        self.wing += (to - self.wing) * 0.3;
    }

    fn smooth_view(&mut self) {
        // Camera.tick：眼高平滑；GameRenderer.tickFov：视野平滑
        self.eye_height_o = self.eye_height;
        self.eye_height += (self.eye_height_target() - self.eye_height) * 0.5;
        self.fov_modifier_o = self.fov_modifier;
        let mut target = 1.0f32;
        if self.flying {
            target *= 1.1;
        }
        target *= (self.movement_speed_attribute() / WALKING_SPEED + 1.0) / 2.0;
        if self.drawing_bow {
            target *= 1.0 - (self.held_for as f32 / 20.0).min(1.0).powi(2) * 0.15;
        }
        self.fov_modifier = (self.fov_modifier + (target - self.fov_modifier) * 0.5).clamp(0.1, 1.5);
    }

    /// 原版 LivingEntity.tickHeadTurn。
    fn tick_head_turn(&mut self, target: f32) {
        let d = wrap_degrees(target - self.y_body_rot);
        self.y_body_rot += d * 0.3;
        let head_diff = wrap_degrees(self.y_rot - self.y_body_rot);
        // `Player.getMaxHeadRotationRelativeToBody`
        let max = if self.guarding { 15.0 } else { 50.0 };
        if head_diff.abs() > max {
            self.y_body_rot += head_diff - head_diff.signum() * max;
        }
    }

    /// 原版 Player.updatePlayerPose。
    /// 强制趴着：扩展说的，或者他自己那边报来的。
    pub fn crawls(&self) -> bool {
        self.forced_crawl || self.ask_ext(false, |e| e.forced_crawl())
    }

    /// 挤不下想要的姿势时：能潜行就潜行，否则趴下（原版一格高的空间里自动爬行）。
    fn update_pose(&mut self, w: &impl Blocks) {
        if !self.can_fit(w, Pose::Crawling) {
            return;
        }
        let desired = if self.crawls() {
            Pose::Crawling
        } else if self.flying {
            Pose::Standing
        } else if self.gliding > 0 {
            Pose::Gliding
        } else if self.swimming {
            Pose::Crawling
        } else if self.keys.shift {
            Pose::Crouching
        } else {
            Pose::Standing
        };
        self.pose = if self.no_physics() || self.can_fit(w, desired) {
            desired
        } else if self.can_fit(w, Pose::Crouching) {
            Pose::Crouching
        } else {
            Pose::Crawling
        };
    }

    /// 原版 LocalPlayer.isMovingSlowly：潜行或趴着。
    pub fn moving_slowly(&self) -> bool {
        self.crouching || self.pose == Pose::Crawling && !self.wet() && !self.in_swimmable()
    }

    /// 原版 LocalPlayer.aiStep。
    fn local_ai_step(&mut self, w: &impl Blocks, keys: Keys, opts: &Options) {
        if self.sprint_trigger_time > 0 {
            self.sprint_trigger_time -= 1;
        }
        let was_jumping = self.keys.jump;
        let was_shift = self.keys.shift;
        let had_forward = self.move_vector().y > 1.0e-5;

        self.crouching = !self.flying
            && !self.swimming
            && self.can_fit(w, Pose::Crouching)
            && (self.keys.shift || !self.can_fit(w, Pose::Standing));

        // input.tick()
        if keys.shift && !was_shift && !self.vitals.effects.is_empty() {
            let own: Vec<_> = crate::effect::behaviours(&self.vitals).collect();
            own.into_iter().for_each(|b| b.on_shift_pressed(self));
        }
        self.keys = keys;
        self.with_ext((), |e, p| e.input(p));

        let mut was_auto_jump = false;
        if self.auto_jump_time > 0 {
            self.auto_jump_time -= 1;
            was_auto_jump = true;
            self.keys.jump = true;
        }

        if !self.no_physics() {
            let r = WIDTH * 0.35;
            for (sx, sz) in [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.move_towards_closest_space(w, self.pos.x + sx * r, self.pos.z + sz * r);
            }
        }

        if was_shift || self.keys.backward || self.vitals.using {
            self.sprint_trigger_time = 0;
        }

        let has_forward = self.move_vector().y > 1.0e-5;
        // canStartSprinting
        let blind = self.vitals.has(crate::vitals::Effect::Blindness);
        if !self.sprinting && self.gliding == 0 && has_forward && self.enough_food() && !blind && !self.vitals.using && (self.flying || !self.shallow()) && (!self.moving_slowly() || self.under) {
            if !had_forward {
                if self.sprint_trigger_time > 0 {
                    self.sprinting = true;
                } else {
                    self.sprint_trigger_time = opts.sprint_window;
                }
            }
            if self.keys.sprint {
                self.sprinting = true;
            }
        }
        // shouldStopRunSprinting
        let stop = if self.swimming {
            !self.wet() && !self.in_swimmable() || !self.enough_food() || !has_forward && !self.grounded() && !self.keys.shift
        } else {
            !self.flying && self.shallow() || !self.enough_food() || !has_forward || self.horizontal_collision && !self.minor_horizontal_collision
        };
        if self.sprinting && (stop || blind) {
            self.sprinting = false;
        }

        let mut just_toggled = false;
        if self.may_fly() {
            if self.mode == GameMode::Spectator {
                if !self.flying {
                    self.flying = true;
                    just_toggled = true;
                }
            } else if !was_jumping && self.keys.jump && !was_auto_jump {
                if self.jump_trigger_time == 0 {
                    self.jump_trigger_time = 7;
                } else if !self.swimming {
                    self.flying = !self.flying;
                    if self.flying && self.grounded() {
                        self.jump_from_ground(w);
                    }
                    just_toggled = true;
                    self.jump_trigger_time = 0;
                }
            }
        }
        // LocalPlayer.aiStep → tryToStartFallFlying：空中再按一下空格张开鞘翅
        if self.keys.jump && !was_jumping && !just_toggled && !self.flying && self.gliding == 0 && self.can_glide() && !self.wet() && !self.on_climbable(w) && !self.ask_ext(false, |e| e.cancel_fall_flying()) {
            self.gliding = 1;
            self.sprinting = false;
        }

        // goDownInWater
        if self.wet() && self.keys.shift && !self.flying {
            self.delta.y -= 0.04;
        }

        if self.flying {
            let ya = (self.keys.jump as i32 - self.keys.shift as i32) as f64;
            if ya != 0.0 {
                self.delta.y += ya * FLYING_SPEED as f64 * 3.0;
            }
        }

        // AbstractClientPlayer.aiStep → updateBob
        self.bob_o = self.bob;
        let t_bob = if self.grounded() { (self.delta.x.hypot(self.delta.z) as f32).min(0.1) } else { 0.0 };
        self.bob += (t_bob - self.bob) * 0.4;

        self.player_ai_step(w, opts);

        if self.grounded() && self.flying && self.mode != GameMode::Spectator {
            self.flying = false;
        }
    }

    /// ClientInput.moveVector：(左, 前)，斜走时归一化。
    pub fn move_vector(&self) -> DVec2 {
        let v = DVec2::new(impulse(self.keys.left, self.keys.right) as f64, impulse(self.keys.forward, self.keys.backward) as f64);
        if v.length_squared() > 0.0 { v.normalize() } else { v }
    }

    /// 原版 Player.aiStep → LivingEntity.aiStep。
    fn player_ai_step(&mut self, w: &impl Blocks, opts: &Options) {
        if self.jump_trigger_time > 0 {
            self.jump_trigger_time -= 1;
        }
        if self.flying {
            self.fall_distance = 0.0;
        }

        // LivingEntity.aiStep
        if self.no_jump_delay > 0 {
            self.no_jump_delay -= 1;
        }
        if self.delta.x * self.delta.x + self.delta.z * self.delta.z < 9.0e-6 {
            self.delta.x = 0.0;
            self.delta.z = 0.0;
        }
        if self.delta.y.abs() < 0.003 {
            self.delta.y = 0.0;
        }

        // LocalPlayer.applyInput
        let m = self.modify_input(self.move_vector().as_vec2());
        self.xxa = m.x;
        self.zza = m.y;
        self.jumping = self.keys.jump;

        if self.jumping {
            if self.floats_up() {
                self.delta.y += 0.04; // jumpInLiquid
            } else if self.grounded() && self.no_jump_delay == 0 {
                // 浅水里也要踩着地才跳得起来：没踩地时上面已经往上浮了
                self.jump_from_ground(w);
                self.no_jump_delay = 10;
            }
        } else {
            self.no_jump_delay = 0;
        }

        // Player.travel
        let input = DVec3::new(self.xxa as f64, 0.0, self.zza as f64);
        if self.swimming {
            let look = self.look_vector().y as f64;
            let p = DVec3::new(self.pos.x, self.pos.y + 0.9, self.pos.z).floor().as_ivec3();
            if look <= 0.0 || self.jumping || crate::fluid::fluid_of(w.block(p.x, p.y, p.z)).is_some() {
                self.delta.y += (look - self.delta.y) * if look < -0.2 { 0.085 } else { 0.06 };
            }
        }
        if self.gliding > 0 {
            if self.flying || !self.can_glide() { self.gliding = 0 } else { self.gliding += 1 }
        }
        if self.flying {
            let original_y = self.delta.y;
            self.travel_in_air(w, input, opts);
            self.delta.y = original_y * 0.6;
        } else if self.travels_in_fluid() && !self.no_physics() {
            self.travel_in_fluid(w, input, opts);
        } else if self.gliding > 0 && self.on_climbable(w) {
            self.gliding = 0;
            self.travel_in_air(w, input, opts);
        } else if self.gliding > 0 {
            self.glide(w, opts);
        } else {
            self.travel_in_air(w, input, opts);
        }

        // calculateEntityAnimation（玩家不算竖直方向）
        let d = (self.pos.x - self.old_pos.x).hypot(self.pos.z - self.old_pos.z) as f32;
        self.walk.update((d * 4.0).min(1.0), 0.4);

        // Player.aiStep 末尾
        self.y_head_rot = self.y_rot;
        self.speed = self.movement_speed_attribute();
    }

    /// 原版 LocalPlayer.modifyInput。
    fn modify_input(&self, input: glam::Vec2) -> glam::Vec2 {
        if input.length_squared() == 0.0 {
            return input;
        }
        let mut v = input * 0.98;
        if self.vitals.using {
            v *= 0.2;
        }
        if self.moving_slowly() {
            v *= self.vitals.attribute(attribute::SNEAKING_SPEED, 0.0, 1.0).map_or(SNEAKING_SPEED, |v| v as f32);
        }
        // modifyInputSpeedForSquareMovement
        let len = v.length();
        if len <= 0.0 {
            return v;
        }
        let dir = v / len;
        let (ax, ay) = (dir.x.abs(), dir.y.abs());
        let tan = if ay > ax { ax / ay } else { ay / ax };
        let to_square = (1.0 + tan * tan).sqrt();
        dir * (len * to_square).min(1.0)
    }

    /// 弹起来的声音和粒子。
    fn spring(&mut self, s: &crate::behavior::Spring) {
        self.sound(s.sound.0, s.sound.1, s.sound.2, s.sound.3);
        self.sprung = s.particle;
    }

    /// 原版 LivingEntity.jumpFromGround。
    pub fn jump_from_ground(&mut self, w: &impl Blocks) {
        if self.ask_ext(false, |e| e.cancel_jump()) {
            return;
        }
        // 会弹的方块：站的这格或者脚下那格
        let spring = crate::behavior::any().then(|| [self.in_block(w), self.block_on(w, 0.500_001)].into_iter().find_map(|id| crate::behavior::of_state(id)?.jump_factor(id))).flatten();
        let factor = match spring {
            Some(s) => {
                self.spring(&s);
                s.power as f32
            }
            None => self.block_factor(w, |b| b.jump),
        };
        // 跳跃提升：每级 +0.1（getJumpBoostPower）
        let strength = self.vitals.attribute(attribute::JUMP_STRENGTH, 0.0, 1.0).map_or(JUMP_STRENGTH, |v| v as f32);
        let power = strength * factor + self.vitals.amp(crate::vitals::Effect::JumpBoost).map_or(0.0, |a| 0.1 * (a as f32 + 1.0));
        self.tire(if self.sprinting { 0.2 } else { 0.05 });
        if power <= 1.0e-5 {
            return;
        }
        self.delta.y = self.delta.y.max(power as f64);
        if self.sprinting {
            let a = self.y_rot.to_radians();
            self.delta.x += -(a.sin() as f64) * 0.2;
            self.delta.z += a.cos() as f64 * 0.2;
        }
        self.with_ext((), |e, p| e.on_jump(p));
    }

    /// LivingEntity.travelInFluid（NeoForge 26.3）：模组流体自己的移动，再水、岩浆；都不是（类型全默认的模组流体）就没有移动。
    fn travel_in_fluid(&mut self, w: &impl Blocks, input: DVec3, opts: &Options) {
        let falling = self.delta.y <= 0.0;
        let old_y = self.pos.y;
        if !self.move_in_mod_fluid(w, input, opts) && (self.wet() || self.lava > 0.0) {
            self.travel_in_water_or_lava(w, input, opts, falling);
        }
        // jumpOutOfFluid：靠着岸边往上爬
        if self.horizontal_collision {
            let b = self.bbox().offset(DVec3::new(self.delta.x, self.delta.y + 0.6 - self.pos.y + old_y, self.delta.z));
            let (lo, hi) = (b.min.floor().as_ivec3(), b.max.ceil().as_ivec3());
            let wet = (lo.x..hi.x).any(|x| (lo.y..hi.y).any(|y| (lo.z..hi.z).any(|z| crate::fluid::fluid_of(w.block(x, y, z)).is_some())));
            if !wet && collide::no_collision(w, &b, self.ctx()) {
                self.delta.y = 0.3;
            }
        }
    }

    /// 原版 LivingEntity.travelInWater / travelInLava。`falling`：移动之前在往下落。
    fn travel_in_water_or_lava(&mut self, w: &impl Blocks, input: DVec3, opts: &Options, falling: bool) {
        let water = self.wet();
        let pull = self.pull();
        // getFluidFallingAdjustedMovement
        let sink = |s: &Self, y: f64| {
            if s.sprinting || pull == 0.0 {
                y
            } else if falling && (y - 0.005).abs() >= 0.003 && (y - pull / 16.0).abs() < 0.003 {
                -0.003
            } else {
                y - pull / 16.0
            }
        };
        // 在水里走得多快（water_movement_efficiency）：越大越像在地上，悬着只有一半
        let walk = if water { self.vitals.attribute(attribute::WATER_MOVEMENT_EFFICIENCY, 0.0, 1.0).map_or(0.0, |v| v as f32) } else { 0.0 };
        let walk = if self.on_ground { walk } else { walk * 0.5 };
        let push = if water { 0.02 * self.ask_ext(1.0, |e| e.swim_speed()) } else { 0.02 };
        self.move_relative(if walk > 0.0 { push + (self.speed - push) * walk } else { push }, input);
        self.do_move(w, self.delta, opts);
        let drag = 0.8f32 as f64;
        if water {
            let slow = if self.sprinting { 0.9f32 } else { 0.8f32 };
            let slow = if walk > 0.0 { slow + (0.546_000_06 - slow) * walk } else { slow } as f64;
            if self.horizontal_collision && self.on_climbable(w) {
                self.delta.y = 0.2;
            }
            self.delta = DVec3::new(self.delta.x * slow, self.delta.y * drag, self.delta.z * slow);
            self.delta.y = sink(self, self.delta.y);
        } else {
            if self.lava <= 0.4 {
                self.delta = DVec3::new(self.delta.x * 0.5, self.delta.y * drag, self.delta.z * 0.5);
                self.delta.y = sink(self, self.delta.y);
            } else {
                self.delta *= 0.5;
            }
            self.delta.y -= pull / 4.0;
        }
    }

    /// 原版 LivingEntity.travelInAir。
    fn travel_in_air(&mut self, w: &impl Blocks, input: DVec3, opts: &Options) {
        let block_friction = if self.grounded() { reg().block(self.block_on(w, 0.500_001)).friction } else { 1.0 };
        // handleRelativeFrictionAndCalculateMovement
        let speed = if self.grounded() {
            if block_friction > 0.6 { self.speed * (0.216_000_02 / (block_friction * block_friction * block_friction)) } else { self.speed }
        } else if self.flying {
            if self.sprinting { FLYING_SPEED * 2.0 } else { FLYING_SPEED }
        } else if self.sprinting {
            0.025_999_999
        } else {
            0.02
        };
        self.move_relative(speed, input);
        // handleOnClimbable：在梯子上横着最快 0.15，往下最快 0.15，潜行不往下滑（脚手架除外）。
        if self.on_climbable(w) {
            self.fall_distance = 0.0;
            // FallLocation.blockToFallLocation
            self.climbed = Some(match reg().block(self.in_block(w)).name {
                "ladder" => "ladder",
                "vine" => "vines",
                "scaffolding" => "scaffolding",
                n if n.ends_with("trapdoor") => "ladder",
                _ => "other_climbable",
            });
            let m = 0.15f32 as f64;
            let mut y = self.delta.y.max(-m);
            if y < 0.0 && self.keys.shift && reg().block(self.in_block(w)).name != "scaffolding" {
                y = 0.0;
            }
            self.delta = DVec3::new(self.delta.x.clamp(-m, m), y, self.delta.z.clamp(-m, m));
        }
        self.do_move(w, self.delta, opts);
        let mut movement_y = self.delta.y;
        if (self.horizontal_collision || self.jumping) && self.on_climbable(w) {
            movement_y = 0.2;
        }
        if self.delta.y <= 0.0 && self.vitals.has(crate::vitals::Effect::SlowFalling) {
            self.fall_distance = 0.0;
        }
        movement_y -= self.gravity();
        let friction = block_friction * 0.91;
        self.delta = DVec3::new(self.delta.x * friction as f64, movement_y * 0.98, self.delta.z * friction as f64);
    }

    /// LivingEntity.canGlide。
    fn can_glide(&self) -> bool {
        self.elytra && !self.grounded() && !self.riding && self.alive()
    }

    /// 张着鞘翅飞的一刻：LivingEntity.travelFallFlying、updateFallFlyingMovement；身上连着的每支烟花先各推一下
    /// （FireworkRocketEntity.tick）。
    fn glide(&mut self, w: &impl Blocks, opts: &Options) {
        let look = self.look_vector().as_dvec3();
        let lean = (self.x_rot as f64).to_radians();
        let flat = look.x.hypot(look.z);
        let mut v = self.delta;
        for _ in 0..self.boost {
            v += look * 0.1 + (look * 1.5 - v) * 0.5;
        }
        let pace = v.x.hypot(v.z);
        let lift = lean.cos().powi(2);
        v.y += self.gravity() * (lift * 0.75 - 1.0);
        if v.y < 0.0 && flat > 0.0 {
            let c = v.y * -0.1 * lift;
            v += DVec3::new(look.x * c / flat, c, look.z * c / flat);
        }
        if lean < 0.0 && flat > 0.0 {
            let c = pace * -lean.sin() * 0.04;
            v += DVec3::new(-look.x * c / flat, c * 3.2, -look.z * c / flat);
        }
        if flat > 0.0 {
            v.x += (look.x / flat * pace - v.x) * 0.1;
            v.z += (look.z / flat * pace - v.z) * 0.1;
        }
        self.delta = v * DVec3::new(0.99, 0.98, 0.99);
        self.do_move(w, self.delta, opts);
        // handleFallFlyingCollisions
        if self.horizontal_collision {
            let damage = ((pace - self.delta.x.hypot(self.delta.z)) * 10.0 - 3.0) as f32;
            if damage > 0.0 {
                self.sound(if damage as i32 > 4 { "entity.player.big_fall" } else { "entity.player.small_fall" }, 1.0, 1.0, 0.0);
                self.harm(w, crate::vitals::Cause::Wall, damage);
            }
        }
        // checkFallDistanceAccumulation
        if self.delta.y > -0.5 && self.fall_distance > 1.0 {
            self.fall_distance = 1.0;
        }
    }

    /// 原版 Entity.moveRelative + getInputVector。
    fn move_relative(&mut self, speed: f32, input: DVec3) {
        let len = input.length_squared();
        if len < 1.0e-7 {
            return;
        }
        let m = if len > 1.0 { input.normalize() } else { input } * speed as f64;
        let (s, c) = (self.y_rot.to_radians().sin() as f64, self.y_rot.to_radians().cos() as f64);
        self.delta += DVec3::new(m.x * c - m.z * s, m.y, m.z * c + m.x * s);
    }

    /// 原版 Entity.move（含 LocalPlayer.move 的自动跳跃和走路距离）。
    fn do_move(&mut self, w: &impl Blocks, delta: DVec3, opts: &Options) {
        // 扩展把位置定死了：不碰撞
        if let Some(p) = self.ask_ext(None, |e| e.forced_position()) {
            self.pinned = true;
            self.pos = p;
            return;
        }
        let (px, pz) = (self.pos.x, self.pos.z);
        if self.no_physics() {
            self.pos += delta;
            self.horizontal_collision = false;
            self.vertical_collision = false;
            self.minor_horizontal_collision = false;
        } else {
            let mut delta = delta;
            if let Some(m) = self.stuck.take() {
                delta *= m;
                self.delta = DVec3::ZERO;
            }
            let delta = if self.gliding > 0 { delta } else { self.maybe_back_off_from_edge(w, delta) };
            let movement = self.collide(w, delta);
            if movement.length_squared() > 1.0e-7 || delta.length_squared() - movement.length_squared() < 1.0e-7 {
                self.pos += movement;
            }
            let x_col = (delta.x - movement.x).abs() > 1.0e-5;
            let z_col = (delta.z - movement.z).abs() > 1.0e-5;
            self.horizontal_collision = x_col || z_col;
            self.vertical_collision = delta.y != movement.y;
            let below = self.vertical_collision && delta.y < 0.0;
            self.on_ground = below;
            self.support = if below { self.find_support(w) } else { None };
            self.minor_horizontal_collision = self.horizontal_collision && self.is_horizontal_collision_minor(movement);

            // checkFallDamage
            let mut fell = 0.0;
            if movement.y < 0.0 {
                self.fall_distance -= movement.y;
            }
            if self.on_ground {
                fell = self.fall_distance;
                if self.fall_distance > 0.0 {
                    self.land(w);
                }
                self.fall_distance = 0.0;
                self.climbed = None;
            }

            // restituteMovementAfterCollisions（粘液块、床会弹起来，其他碰到就清零）
            if self.vertical_collision || self.horizontal_collision {
                if x_col {
                    self.delta.x = 0.0;
                }
                if z_col {
                    self.delta.z = 0.0;
                }
                if self.vertical_collision {
                    let cur = self.delta.y;
                    let pull = self.pull();
                    let under = self.block_on(w, 0.2f32 as f64);
                    let on = reg().block(under);
                    let spring = (below && -cur > pull && !self.keys.shift).then(|| crate::behavior::of_state(under)?.bounce(under, fell)).flatten();
                    let bounce = if !below || -cur <= pull || self.keys.shift {
                        0.0
                    } else if on.is("SlimeBlock") {
                        1.0
                    } else if on.is("BedBlock") {
                        0.75
                    } else {
                        0.0
                    };
                    self.delta.y = if let Some(s) = spring {
                        self.delta.x *= s.sideways;
                        self.delta.z *= s.sideways;
                        self.spring(&s);
                        s.power
                    } else if bounce > 0.0 {
                        let part = movement.y / cur;
                        (part * pull - cur) * (1.0 + part * (0.98f32 as f64 - 1.0)) * bounce
                    } else {
                        0.0
                    };
                }
            }
            self.step_on(w);
            // SlimeBlock.stepOn：在粘液块上走得慢
            if self.on_ground && !self.keys.shift && self.delta.y.abs() < 0.1 && reg().block(self.block_on(w, 0.2f32 as f64)).is("SlimeBlock") {
                let k = 0.4 + self.delta.y.abs() * 0.2;
                self.delta.x *= k;
                self.delta.z *= k;
            }
            if !self.flying {
                let f = self.speed_factor(w) as f64;
                self.delta.x *= f;
                self.delta.z *= f;
                self.stuck = self.stuck_in(w);
                if self.stuck.is_some() {
                    self.fall_distance = 0.0;
                }
            }
            // 飞着的也算（原版只有旁观的不算），蛛网拖不慢飞着的人在上面
            let b = self.bbox();
            crate::entity_inside::run(w, &b, &mut crate::entity_inside::PlayerInside { p: self, w });
        }
        let dx = (self.pos.x - px) as f32;
        let dz = (self.pos.z - pz) as f32;
        self.update_auto_jump(w, dx, dz, opts);
        self.walk_dist += dx.hypot(dz) * 0.6;
    }

    /// 踩着模组方块（`Entity.move` 里的 `Block.stepOn`）。
    fn step_on(&mut self, w: &impl Blocks) {
        if !self.on_ground || !crate::behavior::any() {
            return;
        }
        let on = self.on_pos(w, 0.2f32 as f64);
        let id = w.block(on.x, on.y, on.z);
        if let Some(b) = crate::behavior::of_state(id) {
            b.step_on(&mut crate::entity_inside::PlayerInside { p: self, w }, id, on);
        }
    }

    /// 这一刻按着跳（LivingEntity.jumping）。
    pub(crate) fn jumping(&self) -> bool {
        self.jumping
    }

    /// 原版 Entity.collide（含 0.6 格自动上台阶）。
    fn collide(&mut self, w: &impl Blocks, movement: DVec3) -> DVec3 {
        let aabb = self.bbox();
        let mut boxes = std::mem::take(&mut self.boxes);
        let step = if movement.length_squared() == 0.0 {
            movement
        } else {
            let reach = aabb.expand_towards(movement);
            collide::collect(w, &reach, self.ctx(), &mut boxes);
            self.border.bounds().walls(self.pos, &reach, &mut boxes);
            collide::collide_with_shapes(movement, &aabb, &boxes)
        };
        let x_col = movement.x != step.x;
        let y_col = movement.y != step.y;
        let z_col = movement.z != step.z;
        let on_ground_after = y_col && movement.y < 0.0;
        let mut result = step;
        let step_height = self.step_height();
        if step_height > 0.0 && (on_ground_after || self.grounded()) && (x_col || z_col) {
            let grounded = if on_ground_after { aabb.offset(DVec3::new(0.0, step.y, 0.0)) } else { aabb };
            let mut up = grounded.expand_towards(DVec3::new(movement.x, step_height as f64, movement.z));
            if !on_ground_after {
                up = up.expand_towards(DVec3::new(0.0, -1.0e-5, 0.0));
            }
            collide::collect(w, &up, self.ctx(), &mut boxes);
            self.border.bounds().walls(self.pos, &up, &mut boxes);
            let skip = step.y as f32;
            // collectCandidateStepUpHeights：碰撞盒的 Y 坐标里，相对脚底在 [0, 0.6] 内的。
            let mut cands: Vec<f32> = Vec::new();
            for b in &boxes {
                for y in [b.min.y, b.max.y] {
                    let rel = (y - grounded.min.y) as f32;
                    if rel >= 0.0 && rel != skip && rel <= step_height && !cands.contains(&rel) {
                        cands.push(rel);
                    }
                }
            }
            cands.sort_by(f32::total_cmp);
            for h in cands {
                let from_ground = collide::collide_with_shapes(DVec3::new(movement.x, h as f64, movement.z), &grounded, &boxes);
                let hd = |v: DVec3| v.x * v.x + v.z * v.z;
                if hd(from_ground) > hd(step) {
                    let to_ground = aabb.min.y - grounded.min.y;
                    result = from_ground - DVec3::new(0.0, to_ground, 0.0);
                    break;
                }
            }
        }
        self.boxes = boxes;
        result
    }

    /// step_height 属性：0.6。
    pub fn step_height(&self) -> f32 {
        self.vitals.attribute(attribute::STEP_HEIGHT, 0.0, 1.0).map_or(STEP_HEIGHT, |v| v as f32)
    }

    /// 原版 Player.maybeBackOffFromEdge：潜行时不会从边缘掉下去。
    fn maybe_back_off_from_edge(&self, w: &impl Blocks, delta: DVec3) -> DVec3 {
        let max_down = self.step_height() as f64;
        if self.flying || delta.y > 0.0 || !(self.keys.shift || self.ask_ext(false, |e| e.stay_on_edge())) || !self.is_above_ground(w, max_down) {
            return delta;
        }
        let (mut dx, mut dz) = (delta.x, delta.z);
        let sx = dx.signum() * 0.05;
        let sz = dz.signum() * 0.05;
        while dx != 0.0 && self.can_fall_at_least(w, dx, 0.0, max_down) {
            if dx.abs() <= 0.05 {
                dx = 0.0;
                break;
            }
            dx -= sx;
        }
        while dz != 0.0 && self.can_fall_at_least(w, 0.0, dz, max_down) {
            if dz.abs() <= 0.05 {
                dz = 0.0;
                break;
            }
            dz -= sz;
        }
        while dx != 0.0 && dz != 0.0 && self.can_fall_at_least(w, dx, dz, max_down) {
            if dx.abs() <= 0.05 { dx = 0.0 } else { dx -= sx }
            if dz.abs() <= 0.05 { dz = 0.0 } else { dz -= sz }
        }
        DVec3::new(dx, delta.y, dz)
    }

    fn is_above_ground(&self, w: &impl Blocks, max_down: f64) -> bool {
        self.grounded() || self.fall_distance < max_down && !self.can_fall_at_least(w, 0.0, 0.0, max_down - self.fall_distance)
    }

    fn can_fall_at_least(&self, w: &impl Blocks, dx: f64, dz: f64, min_height: f64) -> bool {
        let b = self.bbox();
        collide::no_collision(
            w,
            &Aabb {
                min: DVec3::new(b.min.x + EPS + dx, b.min.y - min_height - EPS, b.min.z + EPS + dz),
                max: DVec3::new(b.max.x - EPS + dx, b.min.y, b.max.z - EPS + dz),
            },
            self.ctx(),
        )
    }

    /// 原版 LocalPlayer.isHorizontalCollisionMinor。
    fn is_horizontal_collision_minor(&self, movement: DVec3) -> bool {
        let a = self.y_rot.to_radians();
        let (s, c) = (a.sin() as f64, a.cos() as f64);
        let gx = self.xxa as f64 * c - self.zza as f64 * s;
        let gz = self.zza as f64 * c + self.xxa as f64 * s;
        let al = gx * gx + gz * gz;
        let ml = movement.x * movement.x + movement.z * movement.z;
        if al < 1.0e-5 || ml < 1.0e-5 {
            return false;
        }
        let dot = gx * movement.x + gz * movement.z;
        (dot / (al * ml).sqrt()).clamp(-1.0, 1.0).acos() < 0.139_626_34
    }

    /// 原版 LocalPlayer.moveTowardsClosestSpace：卡进方块时往最近的空格推。
    fn move_towards_closest_space(&mut self, w: &impl Blocks, x: f64, z: f64) {
        let (bx, by, bz) = (x.floor() as i32, self.pos.y.floor() as i32, z.floor() as i32);
        if !w.solid(bx, by, bz) {
            return;
        }
        let (xd, zd) = (x - bx as f64, z - bz as f64);
        let mut best: Option<(i32, i32)> = None;
        let mut closest = f64::MAX;
        // WEST, EAST, NORTH, SOUTH
        for (sx, sz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let axis_d = if sx != 0 { xd } else { zd };
            let to_edge = if sx + sz > 0 { 1.0 - axis_d } else { axis_d };
            if to_edge < closest && !w.solid(bx + sx, by, bz + sz) {
                closest = to_edge;
                best = Some((sx, sz));
            }
        }
        if let Some((sx, sz)) = best {
            if sx != 0 {
                self.delta.x = 0.1 * sx as f64;
            } else {
                self.delta.z = 0.1 * sz as f64;
            }
        }
    }

    /// 原版 LocalPlayer.updateAutoJump。
    fn update_auto_jump(&mut self, w: &impl Blocks, xa: f32, za: f32, opts: &Options) {
        let moving = self.move_vector().length_squared() > 0.0;
        if !(opts.auto_jump && self.auto_jump_time <= 0 && self.grounded() && !self.keys.shift && moving) {
            return;
        }
        let begin = self.pos;
        let end = begin + DVec3::new(xa as f64, 0.0, za as f64);
        let mut diff = DVec3::new(xa as f64, 0.0, za as f64);
        let mut dist_sq = diff.length_squared() as f32;
        if dist_sq <= 0.001 {
            let mv = self.move_vector();
            let (ix, iz) = (self.speed as f64 * mv.x, self.speed as f64 * mv.y);
            let a = self.y_rot.to_radians();
            let (s, c) = (a.sin() as f64, a.cos() as f64);
            diff = DVec3::new(ix * c - iz * s, 0.0, iz * c + ix * s);
            dist_sq = diff.length_squared() as f32;
            if dist_sq <= 0.001 {
                return;
            }
        }
        let inv = 1.0 / dist_sq.sqrt();
        let dir = diff * inv as f64;
        let a = self.y_rot.to_radians();
        let facing = DVec3::new(-(a.sin() as f64), 0.0, a.cos() as f64);
        if ((facing.x * dir.x + facing.z * dir.z) as f32) < -0.15 {
            return;
        }
        let bb = self.bbox();
        let mut ceil = glam::IVec3::new(self.pos.x.floor() as i32, bb.max.y.floor() as i32, self.pos.z.floor() as i32);
        if w.collision_top(ceil.x, ceil.y, ceil.z).is_some() {
            return;
        }
        ceil.y += 1;
        if w.collision_top(ceil.x, ceil.y, ceil.z).is_some() {
            return;
        }
        let jump_height = 1.2f32;
        let look_ahead = (self.speed * 7.0).max(1.0 / inv);
        let seg_end = end + dir * look_ahead as f64;
        let (width, height) = (WIDTH, self.height(self.pose));
        let test = Aabb::new(begin, seg_end + DVec3::new(0.0, height, 0.0)).inflate(DVec3::new(width, 0.0, width));
        let seg_begin = begin + DVec3::new(0.0, 0.51, 0.0);
        let seg_end = seg_end + DVec3::new(0.0, 0.51, 0.0);
        let right = dir.cross(DVec3::Y) * (width * 0.5);
        let (lb, le, rb, re) = (seg_begin - right, seg_end - right, seg_begin + right, seg_end + right);
        let mut boxes = Vec::new();
        collide::collect(w, &test, self.ctx(), &mut boxes);
        let mut obstacle = f32::MIN_POSITIVE;
        let mut found = false;
        for b in &boxes {
            if b.intersects_segment(lb, le) || b.intersects_segment(rb, re) {
                obstacle = b.max.y as f32;
                found = true;
                let c = b.center().floor().as_ivec3();
                let mut steps = 1;
                while (steps as f32) < jump_height {
                    let above = c + glam::IVec3::new(0, steps, 0);
                    if let Some(top) = w.collision_top(above.x, above.y, above.z) {
                        obstacle = above.y as f32 + top;
                        if obstacle - self.pos.y as f32 > jump_height {
                            return;
                        }
                    }
                    if steps > 1 {
                        ceil.y += 1;
                        if w.collision_top(ceil.x, ceil.y, ceil.z).is_some() {
                            return;
                        }
                    }
                    steps += 1;
                }
                break;
            }
        }
        if found {
            let yd = obstacle - self.pos.y as f32;
            if !(yd <= 0.5) && !(yd > jump_height) {
                self.auto_jump_time = 1;
            }
        }
    }

    /// 插值后的位置。
    pub fn pos_at(&self, pt: f64) -> DVec3 {
        self.old_pos.lerp(self.pos, pt)
    }

    pub fn eye_height_at(&self, pt: f32) -> f32 {
        self.eye_height_o + (self.eye_height - self.eye_height_o) * pt
    }

    pub fn fov_modifier_at(&self, pt: f32) -> f32 {
        self.fov_modifier_o + (self.fov_modifier - self.fov_modifier_o) * pt
    }

    pub fn bob_at(&self, pt: f32) -> f32 {
        self.bob_o + (self.bob - self.bob_o) * pt
    }

    /// ClientAvatarState.getBackwardsInterpolatedWalkDistance。
    pub fn backwards_walk_dist_at(&self, pt: f32) -> f32 {
        let wda = self.walk_dist - self.walk_dist_o;
        -(self.walk_dist + wda * pt)
    }

    /// ClientAvatarState.getInterpolatedWalkDistance。
    pub fn walk_dist_at(&self, pt: f32) -> f32 {
        self.walk_dist_o + (self.walk_dist - self.walk_dist_o) * pt
    }

    pub fn cloak_at(&self, pt: f32) -> DVec3 {
        self.cloak_o.lerp(self.cloak, pt as f64)
    }

    pub fn swim_amount_at(&self, pt: f32) -> f32 {
        self.swim_amount_o + (self.swim_amount - self.swim_amount_o) * pt
    }

    pub fn is_crawling_pose(&self) -> bool {
        self.pose == Pose::Crawling
    }

    pub fn is_crouching_pose(&self) -> bool {
        self.pose == Pose::Crouching
    }
}

#[cfg(test)]
mod step_tests {
    use super::steps::Steps;
    use super::*;
    use world::blocks::reg;
    use world::{AIR, BlockId};

    /// y < 64 是石头，64 那一层铺着给的方块。
    struct Floor(BlockId);

    impl Blocks for Floor {
        fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
            match y {
                ..64 => world::STONE,
                64 => self.0,
                _ => AIR,
            }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    /// 走 5 格听到的：名字、音量。
    fn walk(top: &str, change: impl Fn(&mut Player)) -> Vec<(&'static str, f32)> {
        let w = Floor(reg().default_of(top).unwrap_or_else(|| panic!("应有方块 {top}")));
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        p.on_ground = true;
        change(&mut p);
        let mut steps = Steps::default();
        (0..20).flat_map(|_| steps.after_move(&w, &p, DVec3::X * 0.25, || 0.5)).map(|h| (h.sound, h.volume)).collect()
    }

    #[test]
    fn 走路每满一格响一次() {
        let stone = walk("air", |_| {});
        assert!((2..=3).contains(&stone.len()), "5 格 × 0.6：{stone:?}");
        assert!(stone.iter().all(|s| *s == ("block.stone.step", 0.15)), "{stone:?}");
        // 踩地毯：地毯的，再加下面那块轻一点的（`playCombinationStepSounds`）
        let carpet = walk("white_carpet", |_| {});
        assert_eq!(carpet.len(), stone.len() * 2, "{carpet:?}");
        assert!(carpet.chunks(2).all(|s| s == [("block.wool.step", 0.15), ("block.stone.step", 0.05)]), "{carpet:?}");
    }

    #[test]
    fn 潜行飞行旁观不响() {
        assert_eq!(walk("air", |p| p.crouching = true), []);
        assert_eq!(walk("air", |p| p.flying = true), []);
        assert_eq!(walk("air", |p| p.mode = GameMode::Spectator), []);
        assert_eq!(walk("air", |p| p.on_ground = false), []);
    }
}

#[cfg(test)]
mod swim_tests {
    use super::*;

    /// y < 64 石头；64..70 是水（x ≥ 8 处是岸）。
    struct Pool;
    impl Blocks for Pool {
        fn block(&self, x: i32, y: i32, _: i32) -> BlockId {
            if y < 64 || x >= 8 && y < 70 { world::STONE } else if y < 70 { reg().default_of("water").unwrap() } else { world::AIR }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    #[test]
    fn swims() {
        let o = Options::default();
        let mut p = Player::new(DVec3::new(0.5, 66.0, 0.5), GameMode::Survival);
        // 不动：慢慢沉底
        for _ in 0..200 {
            p.tick(&Pool, Keys::default(), &o);
        }
        assert!(p.on_ground && p.eye_water && (p.pos.y - 64.0).abs() < 0.01, "{}", p.pos.y);
        // 按住跳：浮到水面
        for _ in 0..200 {
            p.tick(&Pool, Keys { jump: true, ..Default::default() }, &o);
        }
        assert!(p.pos.y > 68.5 && p.pos.y < 70.0, "{}", p.pos.y);
        // 沉下去，朝 +X 疾跑：变成游泳姿势，比走快
        for _ in 0..60 {
            p.tick(&Pool, Keys::default(), &o);
        }
        (p.y_rot, p.x_rot) = (-90.0, 0.0);
        p.pos.x = -100.5;
        for _ in 0..40 {
            p.tick(&Pool, Keys { forward: true, sprint: true, ..Default::default() }, &o);
        }
        assert!(p.swimming && p.pose == Pose::Crawling);
        let v = (p.pos.x - p.old_pos.x) * 20.0;
        assert!(v > 3.0 && v < 6.5, "{v}");
        // 靠岸按着跳能爬上去
        p.pos.x = 6.0;
        for _ in 0..200 {
            p.tick(&Pool, Keys { forward: true, jump: true, ..Default::default() }, &o);
        }
        assert!(p.pos.x > 8.0 && p.pos.y >= 70.0, "{:?}", p.pos);
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    /// 全是空气；x ≥ edge 的地方没加载，只知道最高到 100。
    struct Sky {
        edge: i32,
    }
    impl Blocks for Sky {
        fn block(&self, _: i32, _: i32, _: i32) -> BlockId {
            world::AIR
        }
        fn column_loaded(&self, x: i32, _: i32) -> bool {
            x < self.edge
        }
        fn ceiling(&self, _: i32, _: i32) -> Option<i32> {
            Some(100)
        }
    }

    fn flyer(y: f64) -> Player {
        let mut p = Player::new(DVec3::new(0.0, y, 0.5), GameMode::Survival);
        (p.elytra, p.gliding, p.y_rot, p.x_rot) = (true, 1, -90.0, 0.0);
        p.delta = DVec3::new(15.0, 0.0, 0.0); // 300 格/秒
        p
    }

    /// elytra-flight / 鞘翅照原版飞 / 和原版公式一样、潜行不刹车。参照数是照 26.3 `updateFallFlyingMovement` 和
    /// `FireworkRocketEntity.tick` 另外写的一遍双精度算式算出来的；原版的 `Mth.sin` 查表、阻力是 float，所以容差 0.01 格。
    #[test]
    fn glides_like_vanilla() {
        let fly = |n: u32, speed: f64, pitch: f32, rockets: u32, shift: bool| {
            let mut p = flyer(900.0);
            (p.delta.x, p.x_rot) = (speed, pitch);
            for _ in 0..n {
                p.boost = rockets;
                p.tick(&Sky { edge: 100_000 }, Keys { shift, ..Keys::default() }, &Options::default());
            }
            [p.pos.x, p.pos.y - 900.0]
        };
        for (n, speed, pitch, rockets, want) in [
            (100, 1.0, 0.0, 0, [112.1786, -13.8318]),
            (60, 1.0, 30.0, 0, [73.2259, -17.0791]),
            (40, 1.5, -30.0, 0, [35.5180, 20.4632]),
            (60, 1.0, 0.0, 1, [99.6946, -1.8685]),
            (60, 1.0, 0.0, 3, [100.8764, -1.1871]),
        ] {
            for shift in [false, true] {
                let got = fly(n, speed, pitch, rockets, shift);
                assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01), "{n} 刻、初速 {speed}、低头 {pitch}、{rockets} 支烟花、潜行 {shift}：{got:?}，应是 {want:?}");
            }
        }
    }

    #[test]
    fn high_flight_crosses_unloaded_land() {
        let mut p = flyer(900.0);
        for _ in 0..60 {
            p.tick(&Sky { edge: 200 }, Keys::default(), &Options::default());
        }
        // 每刻有 1% 的阻力（原版），60 刻飞不到 900 格，但早就越过了没加载的边
        assert!(p.pos.x > 600.0, "{:?}", p.pos);
    }

    /// elytra-flight / 飞到没加载的地方等着 / 低空停住再接着飞：不提前减速，进了没加载的列停住，加载好了接着飞。
    #[test]
    fn low_flight_waits_at_unloaded_land() {
        let o = Options::default();
        let mut p = flyer(60.0);
        let mut slowest = f64::MAX;
        while p.pos.x < 400.0 {
            p.tick(&Sky { edge: 400 }, Keys::default(), &o);
            slowest = slowest.min(p.pos.x - p.old_pos.x);
        }
        assert!(slowest > 10.0, "到边上之前不该减速，最慢的一刻走了 {slowest}");
        let at = p.pos;
        for _ in 0..20 {
            p.tick(&Sky { edge: 400 }, Keys::default(), &o);
        }
        assert_eq!(p.pos, at, "没加载的地方应停着等");
        p.tick(&Sky { edge: 100_000 }, Keys::default(), &o);
        assert!(p.pos.x - at.x > 10.0, "加载好了应接着原来的速度飞，走了 {}", p.pos.x - at.x);
    }
}
