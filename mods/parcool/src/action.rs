//! 跑酷（ParCool 3.4.3.3，不带物品：没有滑索、绳索、钩子方块，没有“不竭”药水，没有服务器限制界面）。
//!
//! 判定、数值、顺序照原版 common/action/*.java 抄；后端不照搬它的 Action/ByteBuffer/同步那一套，
//! 每个动作只留状态和几个钩子，经玩家扩展接进 Player 的移动（这一刻的跑酷处理在 `PlayerExt::tick`，
//! 对应 ParCool 挂在 PlayerTickEvent.Post 上的 ActionProcessor.onTick）。
//! 配置取整合包 parcool-client.toml 的值（写死成常量）。动作动画的状态（Animator）也在这里，
//! 画模型、相机的那部分在 [`crate::anim`]。

use crate::keys::{Bound, Held};
use modapi::player::collide::{self, Aabb, Blocks};
use modapi::player::{DynBlocks, ExtParticle as Fx, GameMode, Player, PlayerExt, Pose, WIDTH, flag};
use modapi::{AIR, BlockId, DVec3, IVec3, reg};
use std::any::Any;
use std::cell::RefCell;
use std::f64::consts::PI;
use std::ops::{Deref, DerefMut};

/// 所有动作，顺序 = 原版 Parkourability 里的处理顺序（RideZipline 不搬）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum A {
    BreakfallReady,
    CatLeap,
    ChargeJump,
    ClimbPoles,
    ClimbUp,
    ClingToCliff,
    HideInBlock,
    Crawl,
    Dive,
    Dodge,
    FastRun,
    FastSwim,
    Flipping,
    HangDown,
    HorizontalWallRun,
    JumpFromBar,
    QuickTurn,
    Roll,
    SkyDive,
    Slide,
    Tap,
    Vault,
    VerticalWallRun,
    WallJump,
    WallSlide,
    StartSwimByCrawl,
}
const N: usize = 26;
const ORDER: [A; N] = [
    A::BreakfallReady,
    A::CatLeap,
    A::ChargeJump,
    A::ClimbPoles,
    A::ClimbUp,
    A::ClingToCliff,
    A::HideInBlock,
    A::Crawl,
    A::Dive,
    A::Dodge,
    A::FastRun,
    A::FastSwim,
    A::Flipping,
    A::HangDown,
    A::HorizontalWallRun,
    A::JumpFromBar,
    A::QuickTurn,
    A::Roll,
    A::SkyDive,
    A::Slide,
    A::Tap,
    A::Vault,
    A::VerticalWallRun,
    A::WallJump,
    A::WallSlide,
    A::StartSwimByCrawl,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Timing {
    None,
    OnStart,
    OnWorking,
}

/// 体力消耗（整合包配置）和消耗时机（各动作的 getStaminaConsumeTiming）。
const COST: [(i32, Timing); N] = {
    use Timing::*;
    [
        (0, None),        // BreakfallReady
        (200, OnStart),   // CatLeap
        (100, OnStart),   // ChargeJump
        (0, None),        // ClimbPoles
        (150, OnStart),   // ClimbUp
        (2, OnWorking),   // ClingToCliff
        (0, None),        // HideInBlock
        (0, None),        // Crawl
        (0, None),        // Dive
        (80, OnStart),    // Dodge
        (2, OnWorking),   // FastRun
        (3, OnWorking),   // FastSwim
        (80, OnStart),    // Flipping
        (3, OnWorking),   // HangDown
        (2, OnWorking),   // HorizontalWallRun
        (100, OnStart),   // JumpFromBar
        (0, None),        // QuickTurn
        (100, OnStart),   // Roll
        (0, None),        // SkyDive
        (0, None),        // Slide
        (100, OnStart),   // Tap
        (50, OnStart),    // Vault
        (150, OnStart),   // VerticalWallRun
        (120, OnStart),   // WallJump
        (8, OnWorking),   // WallSlide
        (0, None),        // StartSwimByCrawl
    ]
};

// parcool-client.toml
const DODGE_COOL: i32 = 11;
const SUCCESSIVE_DODGE_COOL: i32 = 30;
const SUCCESSIVE_DODGE_COUNT: i32 = 3;
const JUST_TIME_BREAKFALL: i32 = 5;
const COYOTE: i32 = 3;
const LOWEST_BREAKFALL: f64 = 2.0;
const BREAKFALL_SAFE_HEIGHT: f64 = 6.0;
const BREAKFALL_REDUCTION: f32 = 0.6;
const WALL_RUN_TICKS: i32 = 25;
const SLIDE_TICKS: i32 = 15;
const FAST_RUN_MODIFIER: f32 = 2.0;
const FAST_SWIM_MODIFIER: f32 = 2.0;
const DODGE_SPEED: f64 = 1.0;
const SKY_DIVE_DECREASE: f64 = 0.98;
const WALL_JUMP_ANGLE: f64 = 110.0;
pub const STAMINA_MAX: i32 = 2000;
const STAMINA_RECOVERY: i32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir4 {
    Front,
    Back,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    ToWall,
    RightAgainstWall,
    LeftAgainstWall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAxis {
    X,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultKind {
    SpeedRight,
    SpeedLeft,
    Kong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallJumpKind {
    Back,
    SwingRightArm,
    SwingLeftArm,
}

/// 原版 KeyRecorder.KeyState。
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub pressed: bool,
    pub released: bool,
    pub down: i32,
    pub up: i32,
    pub prev_up: i32,
}

impl Default for Key {
    fn default() -> Self {
        Self { pressed: false, released: false, down: 0, up: 0, prev_up: i32::MAX }
    }
}

impl Key {
    fn record(&mut self, d: bool) {
        self.pressed = d && self.down == 0;
        self.released = !d && self.up == 0;
        if self.pressed && self.up > 0 {
            self.prev_up = self.up;
        }
        if d {
            self.down += 1;
            self.up = 0;
        } else {
            self.down = 0;
            self.up += 1;
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Recorder {
    pub forward: Key,
    pub back: Key,
    pub right: Key,
    pub left: Key,
    pub sneak: Key,
    pub jump: Key,
    pub sprint: Key,
    pub crawl: Key,
    pub fast_run: Key,
    pub dodge: Key,
    pub breakfall: Key,
    pub wall_jump: Key,
    pub quick_turn: Key,
    pub flipping: Key,
    pub grab: Key,
    /// 最后一次按着方向键时的移动方向 (左, 0, 前)。
    pub last_dir: Option<DVec3>,
}

/// 原版 AdditionalProperties。
#[derive(Clone, Debug)]
pub struct Props {
    pub sprinting: i32,
    pub not_landing: i32,
    pub previous_not_landing: i32,
    pub landing: i32,
    pub last_sprinting: i32,
    pub not_sprinting: i32,
    pub not_creative_flying: i32,
    pub sneaking: i32,
    pub not_sneaking: i32,
    pub in_water: i32,
    pub not_in_water: i32,
    pub after_jump: i32,
    pub actual_not_landing: i32,
    pub in_air_by_jumping: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            sprinting: 0,
            not_landing: 0,
            previous_not_landing: i32::MAX,
            landing: 0,
            last_sprinting: 0,
            not_sprinting: 0,
            not_creative_flying: 0,
            sneaking: 0,
            not_sneaking: 0,
            in_water: 0,
            not_in_water: 0,
            after_jump: 0,
            // 原版从 0 开始（刚进世界的 3 刻里算站在地上）；这里从“已经离地”开始，免得刚出生在空中就被当成站着
            actual_not_landing: COYOTE,
            in_air_by_jumping: false,
        }
    }
}

/// 体力（ReadonlyStamina + ParCoolStaminaHandler）。不存档。
#[derive(Clone, Copy, Debug)]
pub struct Stamina {
    pub value: i32,
    pub max: i32,
    pub exhausted: bool,
    cool: i32,
}

impl Default for Stamina {
    fn default() -> Self {
        Self { value: 0, max: STAMINA_MAX, exhausted: false, cool: 0 }
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct St {
    doing: bool,
    tick: i32,
    not: i32,
}

/// 正在播的动作动画（ParCool 的 Animator 子类），tick = 播了几刻。
#[derive(Clone, Copy, Debug)]
pub struct Animator {
    pub kind: Anim,
    pub tick: i32,
}

#[derive(Clone, Copy, Debug)]
pub enum Anim {
    BackwardWallJump,
    CatLeap,
    ChargeJump,
    ClimbUp,
    ClingToCliff,
    Crawl,
    Dive(DiveHost),
    DiveIntoWater { sky: bool },
    Dodge(Dir4),
    FastRun,
    FastSwim,
    Flipping { back: bool },
    Hang,
    HideInBlock { stand: bool, diving: bool },
    HorizontalWallRun { right: bool },
    JumpCharging,
    JumpFromBar,
    KongVault { yrd: f32, yrd_o: f32 },
    Roll(Dir4),
    Sliding,
    SpeedVault { right: bool },
    Tap,
    VerticalWallRun,
    WallJump { right: bool },
    WallSlide,
}

/// DiveAnimationHostAnimator 的状态。
#[derive(Clone, Copy, Debug)]
pub struct DiveHost {
    pub init_y: f64,
    pub in_air: bool,
    pub sky: Option<SkyDive>,
    pub old_sky: bool,
    pub trans: bool,
    pub trans_tick: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct SkyDive {
    pub start_pitch: f32,
    pub tick: i32,
    pub fwd: i32,
    pub fwd_o: i32,
    pub right: i32,
    pub right_o: i32,
}

/// 开始一个动作时带的数据（原版 canStart 写进 ByteBuffer 的那些）。
#[derive(Clone, Copy)]
enum Start {
    Plain,
    CatLeap(DVec3),
    Cling(DVec3),
    Dive(f64, bool),
    Dodge(Dir4, DVec3),
    Flip(bool),
    Hang(f64),
    Hide { stand: bool, diving: bool, area: (IVec3, IVec3), point: DVec3, enter: DVec3, look: DVec3 },
    HWall { right: bool, wall: DVec3, run: DVec3 },
    QuickTurn(DVec3),
    Roll(Dir4),
    Slide(DVec3),
    Vault(VaultKind, DVec3, f64),
    VWall(f64, f32, DVec3),
    WallJump(DVec3, DVec3, WallJumpKind),
    WallSlide(f64),
}

#[derive(Clone, Default)]
pub struct Parkour {
    st: [St; N],
    pub props: Props,
    pub keys: Recorder,
    pub stamina: Stamina,
    /// BehaviorEnforcer 的几类标记：哪些动作登记过（位 = 动作序号）。
    mark_jump: u32,
    mark_sneak: u32,
    mark_edge: u32,
    mark_fall_fly: u32,
    /// 正在播的动画、被动的下落动画计数（PassiveCustomAnimation）。
    pub anim: Option<Animator>,
    pub falling_tick: i32,
    /// 这一刻要冒的粒子（客户端取走）。
    pub fx: Vec<Fx>,
    /// 准星指着的方块（客户端每刻填，藏进方块用）。
    pub look_at: Option<IVec3>,
    /// 强制趴下（setForcedPose(SWIMMING)）。
    forced_crawl: bool,
    /// 登记的按键，和这一刻按着的。
    bound: Bound,
    held: Held,

    cat_cool: i32,
    cat_ready: bool,
    cat_ready_tick: i32,
    pub charge_tick: i32,
    charge_last: i32,
    pub charge_not: i32,
    charge_cool: i32,
    charge_started: bool,
    pub cling_arm: f32,
    pub cling_facing: Option<Facing>,
    cling_wall: Option<DVec3>,
    dive_just_jumped: bool,
    dive_init_y: f64,
    pub dive_ys_o: f64,
    pub dive_ys: f64,
    dive_falling: i32,
    dodge_cool: i32,
    dodge_count: i32,
    dodge_scool: i32,
    flip_just_jumped: bool,
    pub hang_swing: f64,
    pub hang_arm: f32,
    pub hang_ortho: bool,
    pub hang_axis: Option<BarAxis>,
    hide_point: Option<DVec3>,
    hide_area: Option<(IVec3, IVec3)>,
    hide_enter: Option<DVec3>,
    pub hide_look: Option<DVec3>,
    hide_block: BlockId,
    hide_key: bool,
    hide_diving: bool,
    hide_exit: Option<(DVec3, DVec3)>,
    hwall_cool: i32,
    hwall_body_yaw: f32,
    hwall_wall: Option<DVec3>,
    hwall_run: Option<DVec3>,
    qturn_right: bool,
    qturn_start: Option<DVec3>,
    roll_start: bool,
    pub slide_vec: Option<DVec3>,
    tap_start: bool,
    vault_height: f64,
    vault_dir: Option<DVec3>,
    vwall_ys: f64,
    vwall_wall: Option<DVec3>,
    wj_jump: bool,
    wj_possible: bool,
    wj_info: Option<(DVec3, DVec3, WallJumpKind)>,
    pub ws_wall: Option<DVec3>,
    ws_pcool: i8,
    ws_dmg: i32,
    ws_taken: i32,
    ws_dcool: i8,
}

impl Parkour {
    pub fn new(bound: Bound) -> Self {
        Self { dive_init_y: 0.42, bound, ..Default::default() }
    }

    pub fn doing(&self, a: A) -> bool {
        self.st[a as usize].doing
    }

    pub fn doing_tick(&self, a: A) -> i32 {
        self.st[a as usize].tick
    }

    pub fn not_doing_tick(&self, a: A) -> i32 {
        self.st[a as usize].not
    }

    fn marked(&self, mask: u32) -> bool {
        (0..N).any(|i| mask & (1 << i) != 0 && self.st[i].doing)
    }

    /// ChargeJump.isCharging。
    pub fn charging(&self) -> bool {
        self.charge_tick > 0 && !self.doing(A::ChargeJump)
    }

    /// 体力条右边那格的状态（猫跳、蓄力跳、躲闪的冷却），0..1；None = 不显示（Action.wantsToShowStatusBar）。
    pub fn status(&self) -> Option<f32> {
        let v = if self.cat_cool > 0 {
            self.cat_cool as f32 / 30.0
        } else if self.charging() {
            self.charge_tick as f32 / 18.0
        } else if self.dodge_cool > 0 || self.dodge_count >= SUCCESSIVE_DODGE_COUNT {
            let s = if self.dodge_count >= SUCCESSIVE_DODGE_COUNT { self.dodge_scool as f32 / SUCCESSIVE_DODGE_COOL as f32 } else { 0.0 };
            (self.dodge_cool as f32 / DODGE_COOL as f32).max(s)
        } else {
            return None;
        };
        Some(v.clamp(0.0, 1.0))
    }

    /// 藏在方块里（相机强制第三人称、不显示名字）。
    pub fn hiding(&self) -> bool {
        self.doing(A::HideInBlock)
    }

    /// Animation.setAnimator（动画总开关开着）。
    fn set_anim(&mut self, kind: Anim) {
        self.anim = Some(Animator { kind, tick: 0 });
    }

    /// 动画该不该拿掉（Animator.shouldRemoved）。
    pub fn anim_removed(&self, a: &Animator) -> bool {
        let t = a.tick;
        match a.kind {
            Anim::BackwardWallJump => t >= 12,
            Anim::CatLeap => !self.doing(A::CatLeap) || t > 20,
            Anim::ChargeJump => t >= 10,
            Anim::ClimbUp => 10 <= t,
            Anim::ClingToCliff => !self.doing(A::ClingToCliff),
            Anim::Crawl => !self.doing(A::Crawl),
            Anim::Dive(_) => !self.doing(A::Dive),
            Anim::DiveIntoWater { .. } => t >= 9,
            Anim::Dodge(_) => t >= 11,
            Anim::FastRun => !self.doing(A::FastRun),
            Anim::FastSwim => !self.doing(A::FastSwim),
            Anim::Flipping { .. } => !self.doing(A::Flipping) || t >= 12,
            Anim::Hang => !self.doing(A::HangDown),
            Anim::HideInBlock { .. } => !self.doing(A::HideInBlock),
            Anim::HorizontalWallRun { .. } => !self.doing(A::HorizontalWallRun),
            Anim::JumpCharging => !self.charging(),
            Anim::JumpFromBar => t >= 8,
            Anim::KongVault { .. } => t >= 11,
            Anim::Roll(_) => !self.doing(A::Roll),
            Anim::Sliding => !self.doing(A::Slide) && self.not_doing_tick(A::Slide) >= 5,
            Anim::SpeedVault { .. } => t >= 11,
            Anim::Tap => t >= 8,
            Anim::VerticalWallRun => t >= 10,
            Anim::WallJump { .. } => t >= 11,
            Anim::WallSlide => !self.doing(A::WallSlide),
        }
    }

    /// 现在还在播的动画（拿掉的当作没有）。
    pub fn animator(&self) -> Option<&Animator> {
        self.anim.as_ref().filter(|a| !self.anim_removed(a))
    }

    fn has_anim(&self) -> bool {
        self.animator().is_some()
    }

    fn consume(&mut self, creative: bool, v: i32) {
        if creative {
            return;
        }
        let s = &mut self.stamina;
        s.cool = 30;
        if s.exhausted {
            return;
        }
        s.value -= v;
        if s.value < 0 {
            s.value = 0;
            s.exhausted = true;
        }
    }

    fn recover(&mut self, v: i32) {
        let s = &mut self.stamina;
        s.value += v;
        if s.value > s.max {
            s.value = s.max;
            s.exhausted = false;
        }
    }

    /// 体力耗尽的惩罚（ActionProcessor：移动速度 −0.05、不能疾跑）。
    pub fn exhausted(&self) -> bool {
        self.stamina.exhausted
    }
}

// ---------- 小工具（VectorUtil / Vec3） ----------

fn nrm(v: DVec3) -> DVec3 {
    let l = v.length();
    if l < 1.0e-4 { DVec3::ZERO } else { v / l }
}

fn flat(v: DVec3) -> DVec3 {
    DVec3::new(v.x, 0.0, v.z)
}

/// VectorUtil.toYawDegree。
pub fn yaw_deg(v: DVec3) -> f32 {
    (v.z.atan2(v.x).to_degrees() - 90.0) as f32
}

/// VectorUtil.fromYawDegree。
pub fn from_yaw(d: f32) -> DVec3 {
    let r = (d as f64).to_radians();
    DVec3::new(-r.sin(), 0.0, r.cos())
}

/// Vec3.yRot（Mth 的 float 三角函数）。
pub fn y_rot(v: DVec3, a: f32) -> DVec3 {
    let (s, c) = (a.sin() as f64, a.cos() as f64);
    DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
}

/// 把 a 投到 b 的坐标里：(a·b, 0, −a.x b.z + a.z b.x)（原版到处这样写的“dividedVec”）。
fn divide(a: DVec3, b: DVec3) -> DVec3 {
    nrm(DVec3::new(a.x * b.x + a.z * b.z, 0.0, -a.x * b.z + a.z * b.x))
}

fn bp(v: DVec3) -> IVec3 {
    v.floor().as_ivec3()
}

fn is_air(id: BlockId) -> bool {
    id == AIR || matches!(reg().block(id).name, "cave_air" | "void_air")
}

fn impulse(pos: bool, neg: bool) -> f32 {
    if pos == neg { 0.0 } else if pos { 1.0 } else { -1.0 }
}

impl Parkour {
    /// LivingEntityMixin.onClimbable：爬杆（单根栅栏、玻璃板、铁栏杆，竖着的细木柱、末地烛）。
    fn climbable(&self, p: &Player, w: &impl Blocks) -> bool {
        if self.doing(A::ClimbUp) || self.doing(A::ChargeJump) || self.charging() {
            return false;
        }
        let pos = p.pos.floor().as_ivec3();
        let id = p.block_on(w, 1.0e-5);
        let r = reg();
        let b = r.block(id);
        let cls = |p: IVec3, c: &str| P::loaded(w, p) && r.block(P::at(w, p)).is(c);
        let stacked = |c: &str| cls(pos + IVec3::Y, c) || cls(pos - IVec3::Y, c);
        if b.is("CrossCollisionBlock") {
            let on = |d: &str| r.is(id, d, "true");
            let z = on("north") as i32 + on("south") as i32;
            let x = on("east") as i32 + on("west") as i32;
            (z + x <= 1 || z == 1 && x == 1) && stacked("CrossCollisionBlock")
        } else if b.is("RotatedPillarBlock") {
            !r.state(id).flag(flag::COLLISION_FULL) && stacked("RotatedPillarBlock") && r.is(id, "axis", "y")
        } else if b.is("EndRodBlock") {
            !r.state(id).flag(flag::COLLISION_FULL) && matches!(r.get(id, "facing"), Some("up" | "down"))
        } else {
            false
        }
    }
}

impl PlayerExt for Parkour {
    fn clone_box(&self) -> Box<dyn PlayerExt> {
        Box::new(self.clone())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn input(&mut self, p: &mut Player) {
        self.held = if p.alive() { crate::keys::held(&self.bound) } else { Held::default() };
        P { p, pk: self }.pk_record_keys();
    }

    /// PlayerMixin.onJumpFromGround。
    fn cancel_jump(&self) -> bool {
        self.marked(self.mark_jump)
    }

    fn on_jump(&mut self, p: &mut Player) {
        P { p, pk: self }.pk_on_jump();
    }

    /// PlayerMixin.onIsStayingOnGroundSurface。
    fn stay_on_edge(&self) -> bool {
        self.marked(self.mark_edge)
    }

    /// EntityMixin.onOnGround：起跳以外离开地面后 3 刻内还算站在地上（土狼时间）。
    fn on_ground(&self) -> bool {
        !self.props.in_air_by_jumping && self.props.actual_not_landing < COYOTE
    }

    /// PlayerMixin.onTryToStartFallFlying。
    fn cancel_fall_flying(&self) -> bool {
        self.marked(self.mark_fall_fly) || self.wj_possible
    }

    /// 疾跑（FastRun）+0.02，体力耗尽 −0.05。
    fn speed_add(&self) -> f32 {
        let mut v = 0.0;
        if self.doing(A::FastRun) {
            v += FAST_RUN_MODIFIER / 100.0;
        }
        if self.stamina.exhausted {
            v -= 0.05;
        }
        v
    }

    /// 快速游泳 +modifier/8。
    fn swim_speed(&self) -> f32 {
        if self.doing(A::FastSwim) { 1.0 + FAST_SWIM_MODIFIER / 8.0 } else { 1.0 }
    }

    fn on_climbable(&self, p: &Player, w: &DynBlocks) -> bool {
        self.climbable(p, w)
    }

    fn fall(&mut self, p: &mut Player, w: &DynBlocks, distance: f64) -> Option<f32> {
        P { p, pk: self }.pk_fall(w, distance)
    }

    /// PlayerDamageHandler.onAttack：躲闪的前 10 刻不吃不穿甲的伤害。
    fn dodging(&self) -> bool {
        self.doing(A::Dodge) && self.doing_tick(A::Dodge) <= 10
    }

    /// EntityMixin.onIsInWall：藏在方块里不窒息。
    fn no_suffocate(&self) -> bool {
        self.doing(A::HideInBlock) || self.hide_exit.is_some() && self.not_doing_tick(A::HideInBlock) < 2
    }

    /// EntityMixin.onGetEyeHeight：藏在方块里时的眼高。
    fn eye_height(&self) -> Option<f32> {
        let (a, b) = self.hide_area?;
        if !self.doing(A::HideInBlock) {
            return None;
        }
        let area = (b.y - a.y + 1) as f32;
        let eye = 1.8 * 0.85;
        Some(if area < eye { eye } else { area + 0.2 })
    }

    /// BehaviorEnforcer.getEnforcedPosition（藏进、钻出方块）。
    fn forced_position(&self) -> Option<DVec3> {
        if self.doing(A::HideInBlock) {
            let (p, e) = (self.hide_point?, self.hide_enter?);
            return Some(if self.doing_tick(A::HideInBlock) == 0 { e + (p - e) * 0.75 } else { p });
        }
        let (p, e) = self.hide_exit?;
        let n = self.not_doing_tick(A::HideInBlock);
        (n <= 1).then(|| if n == 0 { p + (e - p) * 0.65 } else { e })
    }

    /// Crawl / Slide 的 setForcedPose。
    fn forced_crawl(&self) -> bool {
        self.forced_crawl
    }

    fn tick(&mut self, p: &mut Player, w: &DynBlocks) {
        self.look_at = p.aim;
        P { p, pk: self }.parkour_tick(w);
    }

    fn frame(&mut self, p: &mut Player, pt: f32) {
        P { p, pk: self }.parkour_frame(pt);
    }

    fn take_particles(&mut self) -> Vec<Fx> {
        std::mem::take(&mut self.fx)
    }
}

/// 玩家和他的跑酷状态放在一起，原件写在 `Player` 上的那些方法都在这上面。
struct P<'a> {
    p: &'a mut Player,
    pk: &'a mut Parkour,
}

impl Deref for P<'_> {
    type Target = Player;
    fn deref(&self) -> &Player {
        self.p
    }
}

impl DerefMut for P<'_> {
    fn deref_mut(&mut self) -> &mut Player {
        self.p
    }
}

thread_local!(static BOXES: RefCell<Vec<Aabb>> = const { RefCell::new(Vec::new()) });

impl P<'_> {
    fn free(&self, w: &impl Blocks, b: &Aabb) -> bool {
        BOXES.with(|v| {
            let mut v = v.borrow_mut();
            collide::collect(w, b, self.ctx(), &mut v);
            v.is_empty()
        })
    }

    fn loaded(w: &impl Blocks, p: IVec3) -> bool {
        w.column_loaded(p.x, p.z)
    }

    fn at(w: &impl Blocks, p: IVec3) -> BlockId {
        w.block(p.x, p.y, p.z)
    }

    fn friction_at(w: &impl Blocks, p: IVec3) -> f32 {
        reg().block(Self::at(w, p)).friction
    }

    fn bb_h(&self) -> f64 {
        self.height(self.pose)
    }

    fn in_water(&self) -> bool {
        self.wet()
    }

    /// isVisuallyCrawling：趴着且不在水里。
    fn visually_crawling(&self) -> bool {
        self.pose == Pose::Crawling && !self.in_water()
    }

    fn grounded(&self) -> bool {
        self.on_ground || self.pk.on_ground()
    }

    fn creative(&self) -> bool {
        self.mode != GameMode::Survival
    }

    /// Input 的 (leftImpulse, forwardImpulse)：潜行、趴着时 ×0.3。
    fn impulses(&self) -> (f32, f32) {
        let k = if self.moving_slowly() { 0.3 } else { 1.0 };
        (impulse(self.keys.left, self.keys.right) * k, impulse(self.keys.forward, self.keys.backward) * k)
    }

    /// KeyBindings.getCurrentMoveVector：(左, 0, 前) 归一化。
    fn move_dir(&self) -> DVec3 {
        let v = self.move_vector();
        if v.length_squared() == 0.0 { DVec3::ZERO } else { DVec3::new(v.x, 0.0, v.y).normalize() }
    }

    fn key_fwd(&self) -> bool {
        self.keys.forward && !self.keys.backward
    }

    fn key_back(&self) -> bool {
        self.keys.backward && !self.keys.forward
    }

    fn any_move_key(&self) -> bool {
        self.keys.forward || self.keys.backward || self.keys.left || self.keys.right
    }

    fn look(&self) -> DVec3 {
        self.look_vector().as_dvec3()
    }

    // ---------- WorldUtil ----------

    /// WorldUtil.getRunnableWall。
    fn runnable_wall(&self, w: &impl Blocks, range: f64) -> Option<DVec3> {
        let width = WIDTH * 0.4f32 as f64;
        let (p, h) = (self.pos, self.bb_h());
        let boxes = [
            Aabb::new(DVec3::new(p.x - width, p.y, p.z - width), DVec3::new(p.x + width, p.y + h * 0.3, p.z + width)),
            Aabb::new(DVec3::new(p.x - width, p.y + h * 0.85, p.z - width), DVec3::new(p.x + width, p.y + h, p.z + width)),
        ];
        let blocked = |d: DVec3| boxes.iter().all(|b| !self.free(w, &b.expand_towards(d)));
        let mut wall = DVec3::ZERO;
        if blocked(DVec3::new(range, 0.0, 0.0)) {
            wall.x += 1.0;
        }
        if blocked(DVec3::new(-range, 0.0, 0.0)) {
            wall.x -= 1.0;
        }
        if blocked(DVec3::new(0.0, 0.0, range)) {
            wall.z += 1.0;
        }
        if blocked(DVec3::new(0.0, 0.0, -range)) {
            wall.z -= 1.0;
        }
        (wall != DVec3::ZERO).then_some(wall)
    }

    /// WorldUtil.getWall。
    fn get_wall(&self, w: &impl Blocks, range: f64) -> Option<DVec3> {
        let width = WIDTH * 0.49;
        let (p, half) = (self.pos, self.bb_h() / 2.0);
        let boxes: [Aabb; 2] = std::array::from_fn(|i| {
            Aabb::new(DVec3::new(p.x - width, p.y + half * i as f64, p.z - width), DVec3::new(p.x + width, p.y + half * (i + 1) as f64, p.z + width))
        });
        let blocked = |d: DVec3| boxes.iter().all(|b| !self.free(w, &b.expand_towards(d)));
        let mut wall = DVec3::ZERO;
        if blocked(DVec3::new(range, 0.0, 0.0)) {
            wall.x += 1.0;
        }
        if blocked(DVec3::new(-range, 0.0, 0.0)) {
            wall.x -= 1.0;
        }
        if blocked(DVec3::new(0.0, 0.0, range)) {
            wall.z += 1.0;
        }
        if blocked(DVec3::new(0.0, 0.0, -range)) {
            wall.z -= 1.0;
        }
        (wall != DVec3::ZERO).then_some(wall)
    }

    /// WorldUtil.getVaultableStep。
    fn vaultable_step(&self, w: &impl Blocks) -> Option<DVec3> {
        let d = WIDTH * 0.5;
        let distance = WIDTH / 2.0;
        let h = self.bb_h();
        let base = (h * 0.86).min(self.wall_height(w));
        let p = self.pos;
        let bottom = Aabb::new(DVec3::new(p.x - d, p.y, p.z - d), DVec3::new(p.x + d, p.y + base, p.z + d));
        let top = Aabb::new(DVec3::new(p.x - d, p.y + base, p.z - d), DVec3::new(p.x + d, p.y + base + h, p.z + d));
        let step = |dx: f64, dz: f64| {
            !self.free(w, &bottom.expand_towards(DVec3::new(dx * distance, 0.0, dz * distance)))
                && self.free(w, &top.expand_towards(DVec3::new(dx * (distance + 1.8), 0.0, dz * (distance + 1.8))))
        };
        let mut s = DVec3::ZERO;
        if step(1.0, 0.0) {
            s.x += 1.0;
        }
        if step(-1.0, 0.0) {
            s.x -= 1.0;
        }
        if step(0.0, 1.0) {
            s.z += 1.0;
        }
        if step(0.0, -1.0) {
            s.z -= 1.0;
        }
        if s == DVec3::ZERO {
            return None;
        }
        if s.x == 0.0 || s.z == 0.0 {
            let t = bp(self.pos + s + DVec3::new(0.0, 0.5, 0.0));
            if !Self::loaded(w, t) {
                return None;
            }
            let id = Self::at(w, t);
            let r = reg();
            if r.block(id).is("StairBlock") {
                if r.get(id, "half") != Some("bottom") {
                    return Some(s);
                }
                let f = r.get(id, "facing");
                if s.z > 0.0 && f == Some("south") || s.z < 0.0 && f == Some("north") || s.x > 0.0 && f == Some("east") || s.x < 0.0 && f == Some("west") {
                    return None;
                }
            }
        }
        Some(s)
    }

    /// WorldUtil.getWallHeight(entity, direction, maxHeight, accuracy)。
    fn wall_height_dir(&self, w: &impl Blocks, dir: DVec3, max: f64, acc: f64) -> f64 {
        let d = WIDTH * 0.49;
        let dir = nrm(dir);
        let p = self.pos;
        let mut can = false;
        let mut h = 0.0;
        while h < max {
            let b = Aabb::new(
                DVec3::new(p.x + d + if dir.x > 0.0 { 1.0 } else { 0.0 }, p.y + h, p.z + d + if dir.z > 0.0 { 1.0 } else { 0.0 }),
                DVec3::new(p.x - d + if dir.x < 0.0 { -1.0 } else { 0.0 }, p.y + h + acc, p.z - d + if dir.z < 0.0 { -1.0 } else { 0.0 }),
            );
            if !self.free(w, &b) {
                can = true;
            } else if can {
                return h;
            }
            h += acc;
        }
        max
    }

    /// WorldUtil.getWallHeight(entity)。
    fn wall_height(&self, w: &impl Blocks) -> f64 {
        let Some(wall) = self.get_wall(w, WIDTH * 0.5) else { return 0.0 };
        let h = self.bb_h();
        let acc = h / 18.0f32 as f64;
        let d = WIDTH * 0.5;
        let n = (h / acc).round() as i32;
        let p = self.pos;
        let mut can = false;
        for i in 0..n {
            let b = Aabb::new(
                DVec3::new(p.x + d + if wall.x > 0.0 { 1.0 } else { 0.0 }, p.y + acc * i as f64, p.z + d + if wall.z > 0.0 { 1.0 } else { 0.0 }),
                DVec3::new(p.x - d + if wall.x < 0.0 { -1.0 } else { 0.0 }, p.y + acc * (i + 1) as f64, p.z - d + if wall.z < 0.0 { -1.0 } else { 0.0 }),
            );
            if !self.free(w, &b) {
                can = true;
            } else if can {
                return acc * i as f64;
            }
        }
        h
    }

    /// WorldUtil.getHangableBars。
    fn hangable_bars(&self, w: &impl Blocks) -> Option<BarAxis> {
        let bw = WIDTH / 4.0;
        let (p, h) = (self.pos, self.bb_h());
        let bb = Aabb::new(DVec3::new(p.x - bw, p.y + h, p.z - bw), DVec3::new(p.x + bw, p.y + h + 0.35, p.z + bw));
        if self.free(w, &bb) {
            return None;
        }
        let pos = IVec3::new(p.x.floor() as i32, (p.y + h + 0.4).floor() as i32, p.z.floor() as i32);
        if !Self::loaded(w, pos) {
            return None;
        }
        let id = Self::at(w, pos);
        let r = reg();
        let b = r.block(id);
        let full = || r.state(id).flag(flag::COLLISION_FULL);
        if b.is("RotatedPillarBlock") {
            if full() {
                return None;
            }
            match r.get(id, "axis") {
                Some("x") => Some(BarAxis::X),
                Some("z") => Some(BarAxis::Z),
                _ => None,
            }
        } else if b.is("EndRodBlock") {
            if full() {
                return None;
            }
            match r.get(id, "facing") {
                Some("east" | "west") => Some(BarAxis::X),
                Some("north" | "south") => Some(BarAxis::Z),
                _ => None,
            }
        } else if b.is("CrossCollisionBlock") || b.is("WallBlock") {
            let on = |d: &str| r.get(id, d).is_some_and(|v| v != "false" && v != "none");
            let z = on("north") as i32 + on("south") as i32;
            let x = on("east") as i32 + on("west") as i32;
            if x > 0 && z == 0 {
                Some(BarAxis::X)
            } else if z > 0 && x == 0 {
                Some(BarAxis::Z)
            } else {
                None
            }
        } else {
            None
        }
    }

    /// WorldUtil.existsSpaceBelow。
    fn space_below(&self, w: &impl Blocks) -> bool {
        let c = self.pos;
        if !Self::loaded(w, bp(c)) {
            return false;
        }
        let (h, wd) = (self.bb_h() * 1.5, WIDTH * 2.0);
        self.free(w, &Aabb::new(DVec3::new(c.x - wd, c.y - 9.0, c.z - wd), DVec3::new(c.x + wd, c.y + h, c.z + wd)))
    }

    /// WorldUtil.existsDivableSpace。
    fn divable_space(&self, w: &impl Blocks) -> bool {
        let (wd, h, wide) = (WIDTH * 1.5, self.bb_h() * 1.5, WIDTH * 2.0);
        let mut c = self.pos;
        if !Self::loaded(w, bp(c)) {
            return false;
        }
        let dir = from_yaw(self.y_head_rot);
        for i in 0..4 {
            let q = c + dir * (wd * i as f64);
            if !self.free(w, &Aabb::new(DVec3::new(q.x - wd, q.y + 0.05, q.z - wd), DVec3::new(q.x + wd, q.y + h, q.z + wd))) {
                return false;
            }
        }
        c += dir * 4.0;
        if self.free(w, &Aabb::new(DVec3::new(c.x - wide, c.y - 7.0, c.z - wide), DVec3::new(c.x + wide, c.y + h, c.z + wide))) {
            return true;
        }
        let cb = bp(DVec3::new(c.x, c.y - 0.5, c.z));
        if !Self::loaded(w, cb) {
            return false;
        }
        let name = |i: i32| reg().block(Self::at(w, cb - IVec3::new(0, i, 0))).name;
        let mut i = 0;
        let mut level = -1;
        while i < 6 {
            let n = name(i);
            if !matches!(n, "air" | "cave_air" | "void_air") {
                if n != "water" {
                    return false;
                }
                level = i;
                break;
            }
            i += 1;
        }
        if level == -1 {
            return false;
        }
        let mut filled = true;
        while i < level + 3 {
            if name(i) != "water" {
                filled = false;
                break;
            }
            i += 1;
        }
        filled && self.free(w, &Aabb::new(DVec3::new(c.x - wide, c.y - 2.9, c.z - wide), DVec3::new(c.x + wide, c.y + h, c.z + wide)))
    }

    /// WorldUtil.getGrabbableWall。
    fn grabbable_wall(&self, w: &impl Blocks) -> Option<DVec3> {
        let distance = WIDTH / 2.0;
        let (h, eye) = (self.bb_h(), self.eye_height_target() as f64);
        let b1 = eye + (h - eye) / 2.0f32 as f64;
        let b2 = h + (h - eye) / 2.0f32 as f64;
        self.grabbable_wall_at(w, distance, b1).or_else(|| self.grabbable_wall_at(w, distance, b2))
    }

    fn grabbable_wall_at(&self, w: &impl Blocks, distance: f64, base: f64) -> Option<DVec3> {
        let d = WIDTH * 0.49;
        let (p, h) = (self.pos, self.bb_h());
        let side = Aabb::new(DVec3::new(p.x - d, p.y + base - h / 6.0f32 as f64, p.z - d), DVec3::new(p.x + d, p.y + base, p.z + d));
        let top = Aabb::new(DVec3::new(p.x - d, p.y + base, p.z - d), DVec3::new(p.x + d, p.y + h, p.z + d));
        let grab = |v: DVec3| !self.free(w, &side.expand_towards(v)) && self.free(w, &top.expand_towards(v));
        let (mut x, mut z) = (0i32, 0i32);
        if grab(DVec3::new(distance, 0.0, 0.0)) {
            x += 1;
        }
        if grab(DVec3::new(-distance, 0.0, 0.0)) {
            x -= 1;
        }
        if grab(DVec3::new(0.0, 0.0, distance)) {
            z += 1;
        }
        if grab(DVec3::new(0.0, 0.0, -distance)) {
            z -= 1;
        }
        if x == 0 && z == 0 {
            return None;
        }
        let y = (p.y + base - 0.3).floor() as i32;
        let slip = if x != 0 && z != 0 {
            let p1 = IVec3::new((p.x + x as f64).floor() as i32, y, p.z.floor() as i32);
            let p2 = IVec3::new(p.x.floor() as i32, y, (p.z + z as f64).floor() as i32);
            if !Self::loaded(w, p1) || !Self::loaded(w, p2) {
                return None;
            }
            Self::friction_at(w, p1).min(Self::friction_at(w, p2))
        } else {
            let (mut bx, mut bz) = (p.x + x as f64, p.z + z as f64);
            let mut q = IVec3::new(bx.floor() as i32, y, bz.floor() as i32);
            if !Self::loaded(w, q) {
                return None;
            }
            if Self::at(w, q) == AIR {
                if x != 0 {
                    bz += (bz - bz.floor() - 0.5).signum();
                } else {
                    bx += (bx - bx.floor() - 0.5).signum();
                }
                q = IVec3::new(bx.floor() as i32, y, bz.floor() as i32);
            }
            Self::friction_at(w, q)
        };
        (slip <= 0.9).then(|| DVec3::new(x as f64, 0.0, z as f64))
    }

    /// WorldUtil.isHideAbleBlock（标签 parcool:hide_able = 干草块 + 树叶）。
    fn hideable(id: BlockId) -> bool {
        reg().block(id).name == "hay_block" || reg().tag(id, "leaves")
    }

    /// WorldUtil.getHideAbleSpace。
    fn hideable_space(&self, w: &impl Blocks, base: IVec3) -> Option<(IVec3, IVec3)> {
        if !Self::loaded(w, base) {
            return None;
        }
        let block = Self::at(w, base);
        if !Self::hideable(block) {
            return None;
        }
        let same = |id: BlockId| reg().block(id).name == reg().block(block).name;
        let ok = |p: IVec3| Self::loaded(w, p) && same(Self::at(w, p)) && is_air(Self::at(w, p + IVec3::Y));
        let up = base + IVec3::Y;
        if !is_air(Self::at(w, up)) {
            return ok(up).then_some((base, up));
        }
        let h = self.bb_h();
        if h >= 2.0 || WIDTH >= 1.0 {
            return None;
        }
        if h < 1.0 {
            return Some((base, base));
        }
        let l = self.look();
        let (s, n, e, wst) = (base + IVec3::Z, base - IVec3::Z, base + IVec3::X, base - IVec3::X);
        let order: [IVec3; 4] = if l.z.abs() > l.x.abs() {
            let (a, b) = if l.x > 0.0 { (e, wst) } else { (wst, e) };
            if l.z > 0.0 { [s, a, b, n] } else { [n, a, b, s] }
        } else if l.x > 0.0 {
            let (a, b) = if l.z > 0.0 { (s, n) } else { (n, s) };
            [e, a, b, wst]
        } else {
            let (a, b) = if l.z > 0.0 { (s, n) } else { (n, s) };
            [wst, a, b, e]
        };
        if let Some(&q) = order.iter().find(|&&q| ok(q)) {
            return Some((base, q));
        }
        let below = base - IVec3::Y;
        (same(Self::at(w, below)) && (self.pos.y - below.y as f64).abs() < 0.2).then_some((below, base))
    }

    // ---------- 接进移动的钩子 ----------

    /// KeyRecorder.onClientTick（在 input.tick 之后），以及 isShiftKeyDown 的取消。
    fn pk_record_keys(&mut self) {
        let (k, h) = (self.keys, self.pk.held);
        let (fwd, back) = (self.key_fwd(), self.key_back());
        let moving = self.any_move_key();
        let dir = self.move_dir();
        let r = &mut self.pk.keys;
        r.forward.record(fwd);
        r.back.record(back);
        r.right.record(k.right);
        r.left.record(k.left);
        r.sneak.record(k.shift);
        r.jump.record(k.jump);
        r.sprint.record(k.sprint);
        r.crawl.record(h.crawl);
        r.fast_run.record(h.fast_run);
        r.dodge.record(h.dodge);
        r.breakfall.record(h.breakfall);
        r.wall_jump.record(h.wall_jump);
        r.quick_turn.record(h.quick_turn);
        r.flipping.record(h.flip);
        r.grab.record(h.cling);
        if moving {
            r.last_dir = Some(dir);
        }
        // LocalPlayerMixin.onIsShiftKeyDown
        if self.pk.marked(self.pk.mark_sneak) {
            self.keys.shift = false;
        }
    }

    /// PlayerJumpHandler.onJump（跳起来之后）。
    fn pk_on_jump(&mut self) {
        let pk = &mut *self.pk;
        pk.props.after_jump = 0;
        pk.props.in_air_by_jumping = true;
        // Dive.onJump
        pk.dive_init_y = self.p.delta.y;
        pk.dive_just_jumped = true;
        // Flipping.onJump
        pk.flip_just_jumped = true;
        // ChargeJump.onJump
        let mut power = pk.charge_tick as f64 / 18.0;
        if power >= 0.5 {
            pk.charge_started = true;
        } else {
            power = pk.charge_last as f64 / 18.0;
            if power > 0.5 && pk.charge_not < 5 {
                pk.charge_started = true;
            }
        }
        if pk.charge_started {
            self.delta.y += 0.16 * power;
        }
    }

    // 下面几个和玩家自己的同名方法一样，但算上跑酷：调进来的时候玩家身上的扩展是空的

    fn on_climbable(&self, w: &impl Blocks) -> bool {
        self.p.on_climbable(w) || !self.flying && !self.no_physics() && self.pk.climbable(self.p, w)
    }

    fn movement_speed_attribute(&self) -> f32 {
        self.p.movement_speed_with(self.pk.speed_add())
    }

    fn eye_height_target(&self) -> f32 {
        self.pk.eye_height().unwrap_or_else(|| self.p.eye_height_target())
    }

    fn jump_from_ground(&mut self, w: &impl Blocks) {
        if !self.pk.cancel_jump() {
            self.p.jump_from_ground(w);
            self.pk_on_jump();
        }
    }

    /// PlayerDamageHandler.onFall：受身、从空中钻进干草/树叶。返回伤害倍数，None = 不受伤。
    fn pk_fall(&mut self, w: &impl Blocks, d: f64) -> Option<f32> {
        // 客户端那边：ChargeJump.onLand
        if self.pk.props.not_landing > 5 && d < 0.4 {
            let dash = self.pk.not_doing_tick(A::FastRun);
            if self.pk.charge_cool <= 0 && !self.any_move_key() && dash < 15 {
                (self.pk.charge_tick, self.pk.charge_last, self.pk.charge_not) = (23, 23, 0);
            }
        }
        if self.pk.doing(A::BreakfallReady) {
            let just = self.pk.doing_tick(A::BreakfallReady) < JUST_TIME_BREAKFALL;
            if d <= LOWEST_BREAKFALL {
                return Some(1.0);
            }
            self.start_breakfall(just);
            if d < BREAKFALL_SAFE_HEIGHT || just && d < BREAKFALL_SAFE_HEIGHT * 1.34 {
                return None;
            }
            return Some(if just { 0.66 * BREAKFALL_REDUCTION } else { BREAKFALL_REDUCTION });
        }
        if self.hide_standby() {
            let base = self.pos.floor().as_ivec3() - IVec3::Y;
            if let Some((a, b)) = self.hideable_space(w, base) {
                let stand = self.bb_h() < ((b.y - a.y).abs() + 1) as f64;
                if !stand {
                    return if d < 10.0 { None } else { Some(0.4) };
                }
            }
        }
        Some(1.0)
    }

    /// BreakfallReady.startBreakfall。
    fn start_breakfall(&mut self, just: bool) {
        let mut sound = false;
        if just {
            self.sound("parcool:parcool.action.breakfall.just", 1.0, 1.0, 0.0);
            let pos = self.pos + DVec3::new(0.0, self.bb_h() / 2.0, 0.0);
            for _ in 0..12 {
                let v = DVec3::new(self.vitals.rand() as f64 - 0.5, self.vitals.rand() as f64 - 0.5, self.vitals.rand() as f64 - 0.5) * 0.5;
                self.pk.fx.push(Fx::EndRod { pos, v });
            }
        } else {
            sound = true;
        }
        let k = if just { 0.25 } else { 1.0 };
        let creative = self.creative();
        if !self.any_move_key() {
            self.pk.consume(creative, (k * COST[A::Tap as usize].0 as f32) as i32);
            if sound {
                self.sound("parcool:parcool.action.breakfall.tap", 1.0, 1.0, 0.0);
            }
            self.pk.tap_start = true;
        } else {
            self.pk.consume(creative, (k * COST[A::Roll as usize].0 as f32) as i32);
            if sound {
                self.sound("parcool:parcool.action.breakfall.roll", 1.0, 1.0, 0.0);
            }
            self.pk.roll_start = true;
        }
    }

    fn hide_standby(&self) -> bool {
        let pk = &self.pk;
        pk.hide_key && (pk.doing(A::Dive) || pk.not_doing_tick(A::Dive) < 2) && pk.props.landing <= 1
    }

    fn doing_nothing(&self) -> bool {
        !self.pk.st.iter().any(|s| s.doing)
    }

    // ---------- 每刻 ----------

    /// ActionProcessor.onTick（PlayerTickEvent.Post）。
    fn parkour_tick(&mut self, w: &impl Blocks) {
        self.pk.fx.clear();
        if !self.alive() {
            return;
        }
        self.anim_tick();
        self.props_tick();
        for a in ORDER {
            self.process(w, a);
        }
        // 体力：ParCoolStaminaHandler.onTick
        if self.creative() {
            // 创造/旁观：体力无限，不显示
        } else {
            let s = &mut self.pk.stamina;
            if s.cool > 0 {
                s.cool -= 1;
            }
            if s.cool <= 0 {
                let v = if self.grounded() { STAMINA_RECOVERY } else { STAMINA_RECOVERY / 5 };
                self.pk.recover(v);
            }
        }
        // 耗尽惩罚
        if self.pk.stamina.exhausted {
            self.sprinting = false;
        }
    }

    /// Animation.tick：被动下落动画计数、当前动画往前走一刻。
    fn anim_tick(&mut self) {
        // PassiveCustomAnimation.tick
        let falling = !self.grounded() && self.fall_distance > 1.0 && !self.flying && self.gliding == 0 && !self.pk.doing(A::ClingToCliff);
        self.pk.falling_tick = if falling { self.pk.falling_tick + 1 } else { 0 };
        if let Some(a) = self.pk.anim
            && self.pk.anim_removed(&a)
        {
            self.pk.anim = None;
        }
        let sky_doing = self.pk.doing(A::SkyDive);
        let dive_pitch = self.dive_pitch(1.0);
        let (fwd, back, right, left) = (self.key_fwd(), self.key_back(), self.keys.right, self.keys.left);
        let (body, body_o) = (self.y_body_rot, self.y_body_rot_o);
        let Some(a) = &mut self.pk.anim else { return };
        a.tick += 1;
        match &mut a.kind {
            Anim::Dive(h) => {
                if let Some(s) = &mut h.sky {
                    s.tick += 1;
                    (s.fwd_o, s.right_o) = (s.fwd, s.right);
                    step_count(&mut s.fwd, fwd, back);
                    step_count(&mut s.right, right, left);
                }
                if h.trans {
                    h.trans_tick += 1;
                    if h.trans_tick >= 6 {
                        (h.trans_tick, h.trans) = (0, false);
                    }
                }
                // checkTransition（原版在画的时候查，这里每刻查一次）
                if !(h.in_air && a.tick < 10) {
                    if sky_doing != h.old_sky {
                        (h.trans, h.trans_tick) = (true, 0);
                    }
                    h.old_sky = sky_doing;
                    if sky_doing && h.sky.is_none() {
                        h.sky = Some(SkyDive { start_pitch: dive_pitch, tick: 0, fwd: 0, fwd_o: 0, right: 0, right_o: 0 });
                    } else if !sky_doing && !h.trans {
                        h.sky = None;
                    }
                }
            }
            Anim::KongVault { yrd, yrd_o } => {
                *yrd_o = *yrd;
                let (c, o) = (from_yaw(body), from_yaw(body_o));
                *yrd = ((o.x * c.z - c.x * o.z) / (c.x * o.x + c.z * o.z)).atan() as f32;
            }
            _ => {}
        }
    }

    /// DiveAnimator 的俯仰角（180 × getFactor(下落速度)）。
    pub fn dive_pitch(&self, pt: f32) -> f32 {
        let Some(Animator { kind: Anim::Dive(h), .. }) = self.pk.anim else { return 0.0 };
        180.0 * dive_factor(self.pk.dive_ys_o + (self.pk.dive_ys - self.pk.dive_ys_o) * pt as f64, h.init_y)
    }

    /// AdditionalProperties.onTick。
    fn props_tick(&mut self) {
        let ground = self.grounded();
        let (field, sprint, shift, flying, wet) = (self.on_ground, self.sprinting, self.keys.shift, self.flying, self.in_water());
        let p = &mut self.pk.props;
        if field {
            p.in_air_by_jumping = false;
            p.actual_not_landing = 0;
        } else {
            p.actual_not_landing += 1;
        }
        p.after_jump += 1;
        if sprint {
            p.not_sprinting = 0;
            p.sprinting += 1;
            p.last_sprinting = p.sprinting;
        } else {
            p.sprinting = 0;
            p.not_sprinting += 1;
        }
        if shift {
            p.sneaking += 1;
            p.not_sneaking = 0;
        } else {
            p.sneaking = 0;
            p.not_sneaking += 1;
        }
        if ground {
            if p.not_landing > 0 {
                p.previous_not_landing = p.not_landing;
            }
            p.not_landing = 0;
            p.landing += 1;
        } else {
            p.not_landing += 1;
            p.landing = 0;
        }
        if flying {
            p.not_creative_flying = 0;
        } else {
            p.not_creative_flying += 1;
        }
        if wet {
            p.in_water += 1;
            p.not_in_water = 0;
        } else {
            p.in_water = 0;
            p.not_in_water += 1;
        }
    }

    /// ActionProcessor.processAction。
    fn process(&mut self, w: &impl Blocks, a: A) {
        let s = &mut self.pk.st[a as usize];
        if s.doing {
            s.tick += 1;
            s.not = 0;
        } else {
            s.not += 1;
            s.tick = 0;
        }
        self.on_tick(w, a);
        // checkAndChangeActionState
        if self.pk.doing(a) {
            if self.pk.stamina.exhausted || !self.can_continue(w, a) {
                self.pk.st[a as usize].doing = false;
                for m in [&mut self.pk.mark_jump, &mut self.pk.mark_sneak, &mut self.pk.mark_edge, &mut self.pk.mark_fall_fly] {
                    *m &= !(1 << a as u32);
                }
                self.on_stop(a);
            }
        } else if self.mode != GameMode::Spectator
            && !self.pk.stamina.exhausted
            && let Some(start) = self.can_start(w, a)
        {
            self.pk.st[a as usize].doing = true;
            self.on_start(w, a, start);
            if COST[a as usize].1 == Timing::OnStart {
                let c = self.creative();
                self.pk.consume(c, COST[a as usize].0);
            }
        }
        if self.pk.doing(a) {
            self.working(w, a);
            if COST[a as usize].1 == Timing::OnWorking {
                let c = self.creative();
                self.pk.consume(c, COST[a as usize].0);
            }
        }
    }

    /// onTick + onClientTick。
    fn on_tick(&mut self, w: &impl Blocks, a: A) {
        match a {
            A::CatLeap => {
                if self.pk.cat_cool > 0 {
                    self.pk.cat_cool -= 1;
                }
                if self.pk.keys.sneak.pressed && self.pk.not_doing_tick(A::FastRun) < 10 {
                    self.pk.cat_ready = true;
                }
                if self.pk.cat_ready {
                    self.pk.cat_ready_tick += 1;
                }
                if self.pk.cat_ready_tick > 10 {
                    (self.pk.cat_ready, self.pk.cat_ready_tick) = (false, 0);
                }
            }
            A::ChargeJump => self.charge_client_tick(),
            A::Dive => {
                let pk = &mut self.pk;
                if !pk.doing(A::Dive) || !(pk.dive_ys < 0.0) && pk.dive_falling <= 0 {
                    pk.dive_falling = 0;
                } else {
                    pk.dive_falling += 1;
                }
            }
            A::Dodge => {
                let pk = &mut self.pk;
                if pk.dodge_cool > 0 {
                    pk.dodge_cool -= 1;
                }
                if pk.dodge_scool > 0 {
                    pk.dodge_scool -= 1;
                } else {
                    pk.dodge_count = 0;
                }
            }
            A::HideInBlock => self.pk.hide_key = self.pk.held.hide,
            A::HorizontalWallRun => {
                if self.pk.hwall_cool > 0 {
                    self.pk.hwall_cool -= 1;
                }
            }
            A::VerticalWallRun => self.pk.vwall_ys = self.delta.y,
            A::WallJump => {
                self.pk.wj_jump = false;
                self.pk.wj_info = self.wall_jump_check(w);
                self.pk.wj_possible = self.pk.wj_info.is_some();
            }
            _ => {}
        }
    }

    /// ChargeJump.onClientTick。
    fn charge_client_tick(&mut self) {
        let ok = self.grounded()
            && self.pk.charge_cool <= 0
            && !self.visually_crawling()
            && !self.sprinting
            && !self.in_water()
            && !self.any_move_key()
            && !self.pk.doing(A::Crawl);
        let shift = self.keys.shift;
        let pk = &mut self.pk;
        if ok {
            if shift && pk.keys.sneak.prev_up > 5 {
                pk.charge_tick = (pk.charge_tick + 1).min(18);
                pk.charge_last = pk.charge_tick;
                pk.charge_not = 0;
            } else {
                pk.charge_tick = (pk.charge_tick - 1).max(0);
                pk.charge_not += 1;
            }
            if pk.charging() {
                let t = from_yaw(self.y_head_rot);
                let c = from_yaw(self.y_body_rot);
                let diff = ((c.x * t.z - t.x * c.z) / (t.x * c.x + t.z * c.z)).atan();
                self.y_body_rot = yaw_deg(y_rot(c, (-diff / 2.0) as f32));
            }
        } else {
            if pk.charge_cool > 0 {
                pk.charge_cool -= 1;
            }
            pk.charge_tick = 0;
            pk.charge_not += 1;
        }
        if self.pk.charging() && !self.pk.has_anim() {
            self.pk.set_anim(Anim::JumpCharging);
        }
    }

    /// WallJump.checkCanStart（每刻都查，结果也用来挡鞘翅）。
    fn wall_jump_check(&self, w: &impl Blocks) -> Option<(DVec3, DVec3, WallJumpKind)> {
        let wall = self.get_wall(w, WIDTH * 0.65)?;
        let mut jd = self.jump_direction(wall)?;
        let pk = &self.pk;
        let cling = pk.doing(A::ClingToCliff);
        let ok = !self.grounded()
            && !self.in_water()
            && self.gliding == 0
            && !self.flying
            && pk.props.not_creative_flying > 10
            && (!cling && pk.not_doing_tick(A::ClingToCliff) > 3 || cling && pk.cling_facing != Some(Facing::ToWall))
            && !pk.doing(A::Crawl)
            && !pk.doing(A::VerticalWallRun)
            && pk.props.not_landing > 4
            && !(pk.not_doing_tick(A::WallJump) <= 8);
        if !ok {
            return None;
        }
        let div = divide(wall, jd);
        let ldiv = divide(nrm(flat(self.look())), wall);
        let kind = if ldiv.x > 0.707 {
            WallJumpKind::Back
        } else if div.z > 0.0 {
            WallJumpKind::SwingRightArm
        } else {
            WallJumpKind::SwingLeftArm
        };
        let ly = nrm(self.look()).y;
        jd = if ly > 0.5 { nrm(jd + DVec3::new(0.0, ly * 2.0, 0.0)) } else { nrm(jd + DVec3::Y) };
        Some((jd, wall, kind))
    }

    /// WallJump.getJumpDirection。
    fn jump_direction(&self, wall: DVec3) -> Option<DVec3> {
        let wall = nrm(wall);
        let v = nrm(flat(self.look()));
        let dot = wall.dot(v);
        if dot > -WALL_JUMP_ANGLE.to_radians().cos() {
            return None;
        }
        let value = if dot > 0.0 { v + wall * (2.0 * (-v).dot(wall) / wall.length()) } else { v };
        Some(nrm(nrm(value) + wall * -0.7))
    }

    fn can_start(&mut self, w: &impl Blocks, a: A) -> Option<Start> {
        let pk = &self.pk;
        let ok = |b: bool| b.then_some(Start::Plain);
        match a {
            A::BreakfallReady => ok(self.can_continue(w, a)),
            A::CatLeap => {
                if self.delta.length_squared() < 0.001 {
                    return None;
                }
                let m = nrm(flat(self.delta));
                (self.grounded()
                    && !self.in_water()
                    && pk.cat_cool <= 0
                    && pk.cat_ready_tick > 0
                    && pk.charge_tick < 9
                    && !pk.doing(A::HideInBlock)
                    && !pk.doing(A::Roll)
                    && !pk.doing(A::Tap)
                    && pk.keys.sneak.released)
                    .then_some(Start::CatLeap(m))
            }
            A::ChargeJump => {
                let s = self.pk.charge_started;
                self.pk.charge_started = false;
                ok(s)
            }
            A::ClimbPoles => None,
            A::ClimbUp => ok(pk.doing(A::ClingToCliff)
                && pk.doing_tick(A::ClingToCliff) > 2
                && pk.cling_facing == Some(Facing::ToWall)
                && pk.keys.jump.pressed),
            A::ClingToCliff => {
                if !(self.delta.y < 0.2 && !pk.doing(A::HorizontalWallRun) && self.pk.held.cling && !self.keys.shift) {
                    return None;
                }
                let wall = self.grabbable_wall(w)?;
                (0.5 < nrm(wall).dot(nrm(flat(self.look())))).then_some(Start::Cling(wall))
            }
            A::HideInBlock => self.hide_can_start(w),
            A::Crawl => ok(pk.keys.crawl.pressed
                && (self.pose == Pose::Crouching || !pk.keys.dodge.pressed)
                && ![A::Roll, A::Tap, A::ClingToCliff, A::Dive].iter().any(|&x| pk.doing(x))
                && pk.not_doing_tick(A::Vault) >= 8
                && !pk.doing(A::HideInBlock)
                && !self.riding
                && matches!(self.pose, Pose::Standing | Pose::Crouching)
                && !self.in_water()
                && self.gliding == 0
                && !self.on_climbable(w)),
            A::Dive => {
                if self.riding {
                    return None;
                }
                let in_air = self.delta.y < 0.0
                    && pk.props.not_landing > 10
                    && pk.props.not_in_water > 30
                    && pk.keys.jump.down > 10
                    && !pk.doing(A::CatLeap)
                    && self.space_below(w);
                let just = pk.dive_just_jumped;
                self.pk.dive_just_jumped = false;
                if in_air || just && self.divable_space(w) && self.pk.doing(A::FastRun) {
                    (!self.pk.doing(A::Crawl) && !self.visually_crawling()).then_some(Start::Dive(self.pk.dive_init_y, in_air))
                } else {
                    None
                }
            }
            A::Dodge => {
                let mut dir = None;
                let mut vec = pk.keys.last_dir;
                if pk.keys.dodge.pressed {
                    if self.key_back() {
                        dir = Some(Dir4::Back);
                    }
                    if self.key_fwd() {
                        dir = Some(Dir4::Front);
                    }
                    if self.keys.left {
                        dir = Some(Dir4::Left);
                    }
                    if self.keys.right {
                        dir = Some(Dir4::Right);
                    }
                    if dir.is_some() {
                        vec = Some(self.move_dir());
                    }
                }
                let (dir, vec) = (dir?, vec?);
                ((pk.props.landing > 5 || pk.props.previous_not_landing < 2)
                    && self.grounded()
                    && pk.dodge_count < SUCCESSIVE_DODGE_COUNT
                    && pk.dodge_cool <= 0
                    && !self.in_water()
                    && !self.keys.shift
                    && !pk.doing(A::Crawl)
                    && !pk.doing(A::Roll)
                    && !pk.doing(A::Tap))
                    .then_some(Start::Dodge(dir, vec))
            }
            A::FastRun | A::FastSwim => ok(self.can_continue(w, a)),
            A::Flipping => {
                let back = self.key_back();
                let k = &pk.keys;
                let input = pk.flip_just_jumped && (self.key_fwd() && k.forward.down < 4 || self.key_back() && k.back.down < 4);
                self.pk.flip_just_jumped = false;
                let pk = &self.pk;
                (input
                    && !self.in_water()
                    && !self.keys.shift
                    && !pk.doing(A::Crawl)
                    && !pk.doing(A::Dive)
                    && !pk.doing(A::ChargeJump)
                    && !pk.doing(A::HideInBlock)
                    && !self.pk.cancel_jump()
                    && pk.props.not_landing <= 1)
                    .then_some(Start::Flip(back))
            }
            A::HangDown => {
                let f = (3.0 * nrm(flat(self.look())).dot(self.delta)).clamp(-1.0, 1.0);
                (self.delta.y.abs() < 0.2
                    && self.pk.held.hang
                    && !pk.doing(A::JumpFromBar)
                    && !pk.doing(A::ClingToCliff)
                    && self.hangable_bars(w).is_some()
                    && !self.keys.shift)
                    .then_some(Start::Hang(f))
            }
            A::HorizontalWallRun => {
                let wall = self.runnable_wall(w, WIDTH * 0.65f32 as f64)?;
                let wv = nrm(wall);
                let look = nrm(flat(from_yaw(self.y_body_rot)));
                let div = divide(wv, look);
                if div.z.abs() < 0.9 {
                    return None;
                }
                let mut run = y_rot(wv, std::f32::consts::FRAC_PI_2);
                if run.dot(look) < 0.0 {
                    run = -run;
                }
                (!pk.wj_jump
                    && self.pk.held.hwall
                    && !pk.doing(A::Crawl)
                    && !pk.doing(A::Dodge)
                    && !pk.doing(A::Vault)
                    && !pk.doing(A::ClingToCliff)
                    && !self.in_water()
                    && self.delta.y.abs() < 0.5
                    && pk.hwall_cool == 0
                    && !self.grounded()
                    && pk.props.not_landing > 5
                    && (pk.doing(A::FastRun) || pk.not_doing_tick(A::FastRun) < 10))
                    .then_some(Start::HWall { right: div.z > 0.0, wall, run })
            }
            A::JumpFromBar => ok(pk.doing(A::HangDown) && pk.doing_tick(A::HangDown) > 2 && pk.keys.jump.pressed),
            A::QuickTurn => {
                let l = self.look();
                (pk.keys.quick_turn.pressed && !pk.doing(A::Vault) && !pk.doing(A::Roll) && !pk.doing(A::Flipping) && !pk.doing(A::ClingToCliff))
                    .then_some(Start::QuickTurn(DVec3::new(l.x, 0.0, l.z)))
            }
            A::Roll => {
                let (li, fi) = self.impulses();
                let dir = if li < -0.5 {
                    Dir4::Right
                } else if li > 0.5 {
                    Dir4::Left
                } else if fi < -0.5 {
                    Dir4::Back
                } else {
                    Dir4::Front
                };
                pk.roll_start.then_some(Start::Roll(dir))
            }
            A::SkyDive => ok(pk.doing_tick(A::Dive) > 15 && pk.not_doing_tick(A::SkyDive) > 20 && pk.keys.jump.pressed),
            A::Slide => {
                let v = nrm(flat(self.look()));
                (pk.keys.crawl.pressed
                    && self.grounded()
                    && !pk.doing(A::Roll)
                    && !pk.doing(A::Tap)
                    && pk.doing(A::Crawl)
                    && !self.in_water()
                    && pk.doing_tick(A::FastRun) > 5)
                    .then_some(Start::Slide(v))
            }
            A::Tap => ok(pk.tap_start),
            A::Vault => {
                let look = nrm(flat(self.look()));
                let step = nrm(self.vaultable_step(w)?);
                let div = divide(look, step);
                if div.x < 0.707106 {
                    return None;
                }
                // VaultAnimationMode = Dynamic
                let kind = if div.x > 0.99 {
                    VaultKind::Kong
                } else if div.z > 0.0 {
                    VaultKind::SpeedRight
                } else {
                    VaultKind::SpeedLeft
                };
                let wh = self.wall_height(w);
                (!self.in_water() && self.pk.doing(A::FastRun) && wh > self.bb_h() * 0.44).then_some(Start::Vault(kind, step, wh))
            }
            A::VerticalWallRun => {
                let t = pk.props.after_jump;
                let h = self.bb_h();
                let able = self.delta.y.abs() <= h / 5.0
                    && 4 < t
                    && t < 13
                    && pk.not_doing_tick(A::VerticalWallRun) > 15
                    && self.gliding == 0
                    && self.keys.jump
                    && ![A::ClingToCliff, A::Crawl, A::CatLeap, A::WallSlide, A::HorizontalWallRun, A::Vault, A::Flipping].iter().any(|&x| pk.doing(x))
                    && pk.not_doing_tick(A::FastRun) < 8
                    && pk.props.last_sprinting > 12
                    && self.look().y > 0.0;
                if !able {
                    return None;
                }
                let wall = nrm(self.get_wall(w, WIDTH * 0.5)?);
                if wall.dot(from_yaw(self.y_head_rot)) <= 0.93 {
                    return None;
                }
                let height = self.wall_height_dir(w, wall, h * 2.2, 0.2);
                if height <= h * 1.3 {
                    return None;
                }
                let t = IVec3::new((self.pos.x + wall.x).floor() as i32, (self.pos.y + h * 0.5).floor() as i32, (self.pos.z + wall.z).floor() as i32);
                if !Self::loaded(w, t) {
                    return None;
                }
                Some(Start::VWall(height, Self::friction_at(w, t), wall))
            }
            A::WallJump => {
                if pk.wj_possible && pk.keys.wall_jump.pressed {
                    pk.wj_info.map(|(d, wall, k)| Start::WallJump(d, wall, k))
                } else {
                    None
                }
            }
            A::WallSlide => {
                let ys = self.delta.y.abs();
                self.can_continue(w, a).then_some(Start::WallSlide(ys))
            }
            A::StartSwimByCrawl => ok(self.in_water() && !self.swimming && pk.keys.crawl.pressed),
        }
    }

    /// HideInBlock.canStart。
    fn hide_can_start(&self, w: &impl Blocks) -> Option<Start> {
        let pk = &self.pk;
        if !(!self.sprinting
            && !self.no_physics()
            && self.grounded()
            && !self.in_water()
            && !self.riding
            && self.pose != Pose::Crawling
            && pk.not_doing_tick(A::HideInBlock) >= 6
            && !pk.doing(A::Crawl))
        {
            return None;
        }
        let mut base = None;
        let mut diving = false;
        if self.hide_standby() {
            base = Some(self.pos.floor().as_ivec3() - IVec3::Y);
            diving = true;
        } else if self.pk.held.hide && self.pose == Pose::Crouching && self.doing_nothing() {
            base = pk.look_at;
        }
        if !diving && self.vitals.hurt_time > 0 {
            return None;
        }
        let (a, b) = self.hideable_space(w, base?)?;
        let point = DVec3::new(0.5 + (a.x + b.x) as f64 / 2.0, a.y.min(b.y) as f64, 0.5 + (a.z + b.z) as f64 / 2.0);
        if self.pos.distance_squared(point) >= 1.8 * 1.8 {
            return None;
        }
        let area = (a.min(b), a.max(b));
        let stand = self.bb_h() < (area.1.y - area.0.y + 1) as f64;
        if stand && diving {
            return None;
        }
        let l = self.look();
        let look = if stand {
            if l.x.abs() > l.z.abs() { DVec3::new(l.x.signum_nz(), 0.0, 0.0) } else { DVec3::new(0.0, 0.0, l.z.signum_nz()) }
        } else if (a.z - b.z).abs() > (a.x - b.x).abs() {
            DVec3::new(0.0, 0.0, l.z.signum_nz())
        } else {
            DVec3::new(l.x.signum_nz(), 0.0, 0.0)
        };
        Some(Start::Hide { stand, diving, area, point, enter: self.pos, look })
    }

    fn can_continue(&self, w: &impl Blocks, a: A) -> bool {
        let pk = &self.pk;
        match a {
            A::BreakfallReady => {
                self.pk.held.breakfall && !pk.stamina.exhausted && !pk.doing(A::Crawl) && !self.in_water() && (!self.grounded() || pk.props.landing < 3)
            }
            A::CatLeap => (pk.doing_tick(A::CatLeap) <= 1 || !self.grounded()) && self.gliding == 0 && !self.in_water() && self.lava <= 0.0,
            A::ChargeJump => pk.doing_tick(A::ChargeJump) < 10,
            A::ClimbPoles => false,
            A::ClimbUp => pk.doing_tick(A::ClimbUp) < 2,
            A::ClingToCliff => {
                self.pk.held.cling && !pk.doing(A::HorizontalWallRun) && !pk.doing(A::ClimbUp) && self.grabbable_wall(w).is_some()
            }
            A::HideInBlock => {
                let changed = pk.hide_area.is_some_and(|(a, b)| {
                    (a.y..=b.y).any(|y| (a.z..=b.z).any(|z| (a.x..=b.x).any(|x| reg().block(w.block(x, y, z)).name != reg().block(pk.hide_block).name)))
                });
                if changed {
                    return false;
                }
                (self.vitals.hurt_time <= 0 || pk.hide_diving && pk.doing_tick(A::HideInBlock) < 10)
                    && self.pose == Pose::Standing
                    && (pk.doing_tick(A::HideInBlock) < 6 || self.pk.held.hide || pk.keys.sneak.down > 0)
            }
            A::Crawl => {
                if self.can_fit(w, Pose::Standing) && !self.pk.held.crawl {
                    return false;
                }
                !pk.doing(A::Roll)
                    && !pk.doing(A::Tap)
                    && !pk.doing(A::ClingToCliff)
                    && !pk.doing(A::Dive)
                    && pk.not_doing_tick(A::Vault) >= 8
                    && !self.riding
                    && !self.in_water()
                    && self.gliding == 0
                    && !self.on_climbable(w)
            }
            A::Dive => {
                self.gliding == 0
                    && !self.flying
                    && !self.in_water()
                    && self.lava <= 0.0
                    && !self.swimming
                    && !self.grounded()
                    && (pk.dive_falling <= 5 || !(self.fall_distance < 0.1))
                    && !pk.stamina.exhausted
            }
            A::Dodge => {
                !pk.doing(A::Roll) && !pk.doing(A::ClingToCliff) && pk.doing_tick(A::Dodge) < 11 && !self.in_water() && self.gliding == 0 && !self.flying
            }
            A::FastRun => {
                !self.in_water()
                    && !self.riding
                    && self.gliding == 0
                    && self.sprinting
                    && !self.visually_crawling()
                    && !self.swimming
                    && !self.keys.shift
                    && ![A::Crawl, A::ClingToCliff, A::HangDown, A::HideInBlock].iter().any(|&x| pk.doing(x))
                    && self.pk.held.fast_run
            }
            A::FastSwim => {
                self.in_water() && !self.riding && self.gliding == 0 && self.sprinting && self.swimming && !pk.doing(A::FastRun) && self.pk.held.fast_run
            }
            A::Flipping => !self.grounded() || pk.doing_tick(A::Flipping) <= 10,
            A::HangDown => {
                !pk.stamina.exhausted && self.pk.held.hang && !pk.doing(A::JumpFromBar) && !pk.doing(A::ClingToCliff) && self.hangable_bars(w).is_some()
            }
            A::HorizontalWallRun => {
                let Some(wall) = self.runnable_wall(w, WIDTH * 0.65f32 as f64) else { return false };
                let (li, fi) = impulses_raw(self);
                let input = y_rot(nrm(DVec3::new(li as f64, 0.0, fi as f64)), -(self.y_rot.to_radians()));
                if nrm(wall).dot(input) < -0.86 {
                    return false;
                }
                pk.doing_tick(A::HorizontalWallRun) < WALL_RUN_TICKS
                    && !pk.stamina.exhausted
                    && !pk.wj_jump
                    && !pk.doing(A::Crawl)
                    && !pk.doing(A::Dodge)
                    && !pk.doing(A::Vault)
                    && self.pk.held.hwall
                    && !self.grounded()
            }
            A::JumpFromBar => pk.doing_tick(A::JumpFromBar) < 2,
            A::QuickTurn => pk.doing_tick(A::QuickTurn) < 4,
            A::Roll => pk.doing_tick(A::Roll) <= 9,
            A::SkyDive => pk.doing(A::Dive) && !pk.keys.jump.pressed,
            A::Slide => pk.doing_tick(A::Slide) < SLIDE_TICKS && pk.doing(A::Crawl),
            A::Tap => pk.doing_tick(A::Tap) < 8,
            A::Vault => pk.doing_tick(A::Vault) < 11,
            A::VerticalWallRun => {
                let Some(wall) = self.get_wall(w, WIDTH * 0.5) else { return false };
                nrm(wall).dot(from_yaw(self.y_head_rot)) > 0.93 && pk.vwall_ys > 0.0 || pk.doing_tick(A::VerticalWallRun) > 30
            }
            A::WallJump | A::StartSwimByCrawl => false,
            A::WallSlide => {
                self.get_wall(w, WIDTH * 0.5).is_some()
                    && !self.grounded()
                    && !pk.doing(A::FastRun)
                    && !pk.doing(A::Dodge)
                    && !self.flying
                    && self.delta.y <= 0.0
                    && self.pk.held.wall_slide
                    && !pk.stamina.exhausted
                    && !pk.doing(A::Dive)
                    && !pk.doing(A::ClingToCliff)
                    && pk.not_doing_tick(A::ClingToCliff) > 12
            }
        }
    }

    fn mark(&mut self, which: u8, a: A) {
        let m = match which {
            0 => &mut self.pk.mark_jump,
            1 => &mut self.pk.mark_sneak,
            2 => &mut self.pk.mark_edge,
            _ => &mut self.pk.mark_fall_fly,
        };
        *m |= 1 << a as u32;
    }

    /// 粒子：BlockParticleOption（看不见的方块不冒）。
    fn dust(&mut self, w: &impl Blocks, at: IVec3, pos: DVec3, v: DVec3) {
        let id = Self::at(w, at);
        if !is_air(id) {
            self.pk.fx.push(Fx::Dust { pos, v, id, at });
        }
    }

    fn rand(&mut self) -> f64 {
        self.vitals.rand() as f64
    }

    /// onStart + onStartInLocalClient（+ 单人时服务器那边的 onStartInServer）。
    fn on_start(&mut self, w: &impl Blocks, a: A, s: Start) {
        match (a, s) {
            (A::CatLeap, Start::CatLeap(dir)) => {
                self.sound("parcool:parcool.action.catleap", 1.0, 1.0, 0.0);
                self.pk.cat_cool = 30;
                // spawnJumpEffect
                let at = bp(self.pos + DVec3::new(0.0, -0.2, 0.0));
                if Self::loaded(w, at) {
                    for _ in 0..20 {
                        let p = self.pos;
                        let pp = DVec3::new(p.x + (dir.x * -0.5 + self.rand() - 0.5) * WIDTH, p.y + 0.1, p.z + (dir.z * -0.5 + self.rand() - 0.5) * WIDTH);
                        let v = nrm(pp - p) * (2.5 + 8.0 * self.rand()) + DVec3::new(0.0, 1.5, 0.0);
                        self.dust(w, at, pp, v);
                    }
                }
                self.jump_from_ground(w);
                self.delta = DVec3::new(dir.x, self.delta.y * 1.16667, dir.z);
                self.pk.set_anim(Anim::CatLeap);
            }
            (A::ChargeJump, _) => {
                self.pk.charge_cool = 30;
                self.sound("parcool:parcool.action.charge_jump", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::ChargeJump);
            }
            (A::ClimbUp, _) => {
                self.delta.y = 0.6;
                self.sound("parcool:parcool.action.cling_to_cliff.jump", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::ClimbUp);
            }
            (A::ClingToCliff, Start::Cling(wall)) => {
                self.mark(3, a);
                self.pk.cling_arm = 0.0;
                self.pk.cling_wall = Some(wall);
                self.pk.cling_facing = Some(Facing::ToWall);
                self.mark(1, a);
                self.sound("parcool:parcool.action.cling_to_cliff.grab", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::ClingToCliff);
            }
            (A::HideInBlock, Start::Hide { stand, diving, area, point, enter, look }) => {
                let pk = &mut self.pk;
                pk.hide_diving = diving;
                pk.hide_area = Some(area);
                pk.hide_block = w.block(area.0.x, area.0.y, area.0.z);
                pk.hide_point = Some(point);
                pk.hide_enter = Some(enter);
                pk.hide_look = Some(look);
                pk.hide_exit = None;
                self.mark(1, a);
                self.pose = Pose::Standing;
                self.hide_sound(w, point);
                self.hide_particles(w);
                self.pk.set_anim(Anim::HideInBlock { stand, diving });
            }
            (A::Dive, Start::Dive(y, in_air)) => {
                (self.pk.dive_ys_o, self.pk.dive_ys) = (y, y);
                self.pk.set_anim(Anim::Dive(DiveHost { init_y: y, in_air, sky: None, old_sky: false, trans: false, trans_tick: 0 }));
            }
            (A::Dodge, Start::Dodge(dir, vec)) => {
                let pk = &mut self.pk;
                pk.dodge_cool = DODGE_COOL;
                if pk.dodge_count < SUCCESSIVE_DODGE_COUNT {
                    pk.dodge_count += 1;
                }
                self.sound("parcool:parcool.action.dodge", 1.0, 1.0, 0.0);
                self.pk.dodge_scool = SUCCESSIVE_DODGE_COOL;
                if self.grounded() {
                    // VectorUtil.rotateYDegrees(dodgeVec, 相机的 yRot)
                    let r = self.y_rot.to_radians();
                    let (s, c) = (r.sin() as f64, r.cos() as f64);
                    let v = DVec3::new(vec.x * c - vec.z * s, vec.y, vec.x * s + vec.z * c) * (0.9 * DODGE_SPEED);
                    self.delta = v;
                    self.pk.set_anim(Anim::Dodge(dir));
                    self.mark(0, a);
                    self.mark(2, a);
                }
            }
            (A::Flipping, Start::Flip(back)) => self.pk.set_anim(Anim::Flipping { back }),
            (A::HangDown, Start::Hang(f)) => {
                self.pk.hang_arm = 0.0;
                self.pk.hang_swing = f;
                self.pk.hang_axis = self.hangable_bars(w);
                self.hang_ortho();
                self.delta = DVec3::ZERO;
                self.pk.set_anim(Anim::Hang);
                self.mark(1, a);
                self.sound("parcool:parcool.action.hang_down.grab", 1.0, 1.0, 0.0);
            }
            (A::HorizontalWallRun, Start::HWall { right, wall, run }) => {
                self.pk.hwall_wall = Some(wall);
                self.pk.hwall_run = Some(run);
                self.sound("parcool:parcool.action.h_wall_run", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::HorizontalWallRun { right });
            }
            (A::JumpFromBar, _) => {
                let look = nrm(flat(self.look()));
                self.delta += look * (WIDTH * 0.75f32 as f64);
                self.sound("parcool:parcool.action.hang_down.jump", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::JumpFromBar);
            }
            (A::QuickTurn, Start::QuickTurn(l)) => {
                self.pk.qturn_right = !self.pk.qturn_right;
                self.pk.qturn_start = Some(nrm(l));
            }
            (A::Roll, Start::Roll(dir)) => {
                self.pk.roll_start = false;
                let mut v = from_yaw(self.y_body_rot) * WIDTH.sqrt();
                v = match dir {
                    Dir4::Back => -v,
                    Dir4::Left => y_rot(v, std::f32::consts::FRAC_PI_2),
                    Dir4::Right => y_rot(v, -std::f32::consts::FRAC_PI_2),
                    Dir4::Front => v,
                };
                self.delta = DVec3::new(v.x, 0.0, v.z);
                self.pk.set_anim(Anim::Roll(dir));
                self.mark(0, a);
            }
            (A::Slide, Start::Slide(v)) => {
                self.pk.slide_vec = Some(v);
                self.sound("parcool:parcool.action.slide", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::Sliding);
                self.mark(0, a);
            }
            (A::Tap, _) => {
                self.pk.tap_start = false;
                self.pk.set_anim(Anim::Tap);
                self.mark(0, a);
            }
            (A::Vault, Start::Vault(kind, dir, h)) => {
                self.sound("parcool:parcool.action.vault", 1.0, 1.0, 0.0);
                self.pk.vault_dir = Some(dir);
                self.pk.vault_height = h;
                self.pk.set_anim(match kind {
                    VaultKind::SpeedRight => Anim::SpeedVault { right: true },
                    VaultKind::SpeedLeft => Anim::SpeedVault { right: false },
                    VaultKind::Kong => Anim::KongVault { yrd: 0.0, yrd_o: 0.0 },
                });
            }
            (A::VerticalWallRun, Start::VWall(h, slip, wall)) => {
                self.sound("parcool:parcool.action.v_wall_run", 1.0, 1.0, 0.0);
                self.delta = DVec3::new(self.delta.x, (if slip <= 0.8 { 0.32 } else { 0.16 }) * h.sqrt(), self.delta.z);
                // 原版这里接着调 onStartInOtherClient，又响一次
                self.pk.vwall_wall = Some(wall);
                self.sound("parcool:parcool.action.v_wall_run", 1.0, 1.0, 0.0);
                self.pk.set_anim(Anim::VerticalWallRun);
            }
            (A::WallJump, Start::WallJump(jd, wall, kind)) => {
                self.pk.wj_jump = true;
                self.fall_distance = 0.0;
                self.sound("parcool:parcool.action.wall_jump", 1.0, 1.0, 0.0);
                let jm = jd * 0.59;
                let h = self.bb_h();
                let at = IVec3::new((self.pos.x + wall.x).floor() as i32, (self.pos.y + h * 0.25).floor() as i32, (self.pos.z + wall.z).floor() as i32);
                let slip = if Self::loaded(w, at) { Self::friction_at(w, at) } else { 0.6 };
                let m = self.delta;
                let ys = if slip > 0.9 {
                    m.y
                } else {
                    if Self::loaded(w, at) {
                        self.wall_jump_particles(w, at, wall, jd);
                    }
                    if m.y > jm.y { m.y + jm.y } else { jm.y }
                };
                self.delta = DVec3::new(m.x + jm.x, ys, m.z + jm.z);
                self.pk.set_anim(match kind {
                    WallJumpKind::Back => Anim::BackwardWallJump,
                    WallJumpKind::SwingRightArm => Anim::WallJump { right: true },
                    WallJumpKind::SwingLeftArm => Anim::WallJump { right: false },
                });
            }
            (A::WallSlide, Start::WallSlide(ys)) => {
                self.pk.ws_pcool = 0;
                self.pk.ws_dmg = (5.5 * (ys - 1.0) / self.bb_h()) as i32;
                self.pk.ws_taken = 0;
                self.pk.ws_dcool = 0;
            }
            (A::StartSwimByCrawl, _) => {
                self.sprinting = true;
                self.swimming = true;
            }
            _ => {}
        }
    }

    /// HangDown 里反复算的“身子和杆子垂直”。
    fn hang_ortho(&mut self) {
        let b = from_yaw(self.y_body_rot);
        self.pk.hang_ortho = self.pk.hang_axis == Some(BarAxis::X) && b.x.abs() < b.z.abs() || self.pk.hang_axis == Some(BarAxis::Z) && b.z.abs() < b.x.abs();
    }

    fn hide_sound(&mut self, w: &impl Blocks, point: DVec3) {
        let b = reg().block(Self::at(w, bp(point + DVec3::new(0.0, 0.2, 0.0))));
        if !b.sounds[0].is_empty() {
            self.sound(b.sounds[0], 1.0, 1.0, 0.0);
        }
    }

    fn hide_particles(&mut self, w: &impl Blocks) {
        let Some((a, b)) = self.pk.hide_area else { return };
        for y in a.y..=b.y {
            for z in a.z..=b.z {
                for x in a.x..=b.x {
                    if !w.column_loaded(x, z) {
                        break;
                    }
                    self.pk.fx.push(Fx::Destroy(IVec3::new(x, y, z), self.pk.hide_block));
                }
            }
        }
    }

    /// WallJump.spawnJumpParticles。
    fn wall_jump_particles(&mut self, w: &impl Blocks, at: IVec3, wall: DVec3, jd: DVec3) {
        let pos = self.pos;
        let hj = nrm(flat(jd));
        let wall = nrm(wall);
        let ortho = nrm(y_rot(wall, std::f32::consts::FRAC_PI_2));
        let diff = nrm(DVec3::new(-wall.x * hj.x - wall.z * hj.z, 0.0, wall.z * hj.x - wall.x * hj.z) * DVec3::new(1.0, 0.0, -1.0));
        let base = DVec3::new(-wall.x * diff.x + wall.z * diff.z, 0.0, -wall.x * diff.z - wall.z * diff.x);
        for _ in 0..10 {
            let (r1, r2, r3) = (self.rand(), self.rand(), self.rand());
            let pp = DVec3::new(
                pos.x + (wall.x * 0.4 + ortho.x * (r1 - 0.5)) * WIDTH,
                pos.y + 0.1 + 0.3 * r2,
                pos.z + (wall.z * 0.4 + ortho.z * (r3 - 0.5)) * WIDTH,
            );
            let (r4, r5, r6) = (self.rand(), self.rand(), self.rand());
            let v = y_rot(base, ((PI / 5.0) * (r4 - 0.5)) as f32) * (3.0 + 9.0 * r5) + DVec3::new(0.0, -jd.y * 3.0 * r6, 0.0);
            self.dust(w, at, pp, v);
        }
    }

    /// 贴着墙跑、跑墙冒的碎屑（HorizontalWallRun / VerticalWallRun / WallSlide 的 spawn*Particle）。
    fn wall_particle(&mut self, w: &impl Blocks, wall: DVec3, kind: u8) {
        let pos = self.pos;
        let h = self.bb_h();
        let at = IVec3::new((pos.x + wall.x).floor() as i32, (pos.y + h * 0.25).floor() as i32, (pos.z + wall.z).floor() as i32);
        if !Self::loaded(w, at) {
            return;
        }
        let wn = nrm(wall);
        let ortho = y_rot(wn, std::f32::consts::FRAC_PI_2);
        let (r1, r2, r3) = (self.rand(), self.rand(), self.rand());
        let y = if kind == 2 { pos.y + h - 0.2 + 0.3 * r2 } else { pos.y + 0.1 + 0.3 * r2 };
        let pp = DVec3::new(pos.x + (wn.x * 0.4 + ortho.x * (r1 - 0.5)) * WIDTH, y, pos.z + (wn.z * 0.4 + ortho.z * (r3 - 0.5)) * WIDTH);
        let (r4, r5) = (self.rand(), self.rand());
        let v = match kind {
            // 横向跑墙：沿跑的方向往后
            0 => {
                let run = self.pk.hwall_run.unwrap_or_default();
                y_rot(run - wn, ((PI / 5.0) * (r4 - 0.5)) as f32) * (3.0 + 6.0 * r5) + DVec3::new(0.0, 1.5, 0.0)
            }
            // 竖着跑墙
            1 => y_rot(-wn, ((PI / 5.0) * (r4 - 0.5)) as f32) * (2.0 + 4.0 * r5) + DVec3::new(0.0, 0.5, 0.0),
            // 贴墙滑
            _ => y_rot(-wn, ((PI / 10.0) * (r4 - 0.5)) as f32) * 0.05 + DVec3::new(0.0, -0.5 - r5, 0.0),
        };
        self.dust(w, at, pp, v);
    }

    /// onStopInLocalClient + onStop。
    fn on_stop(&mut self, a: A) {
        match a {
            A::Crawl => self.pk.forced_crawl = false,
            A::Dive => {
                if self.in_water() && self.pk.props.not_landing >= 5 && self.delta.y < 0.0 {
                    let sky = self.pk.doing(A::SkyDive);
                    self.pk.set_anim(Anim::DiveIntoWater { sky });
                }
            }
            A::HideInBlock => {
                let pk = &mut self.pk;
                if let (Some(p), Some(e)) = (pk.hide_point, pk.hide_enter) {
                    pk.hide_exit = Some((p, e));
                }
                if let Some((a, b)) = pk.hide_area {
                    for y in a.y..=b.y {
                        for z in a.z..=b.z {
                            for x in a.x..=b.x {
                                pk.fx.push(Fx::Destroy(IVec3::new(x, y, z), pk.hide_block));
                            }
                        }
                    }
                }
                // 原版放的是 hidingPoint 上方那格的破坏声；这时那格就是藏身的方块
                let b = reg().block(self.pk.hide_block);
                if !b.sounds[0].is_empty() {
                    self.sound(b.sounds[0], 1.0, 1.0, 0.0);
                }
                let pk = &mut self.pk;
                (pk.hide_point, pk.hide_enter, pk.hide_area, pk.hide_look) = (None, None, None, None);
            }
            A::HorizontalWallRun => self.pk.hwall_cool = 10,
            A::Slide => {
                if !self.pk.has_anim() {
                    self.pk.set_anim(Anim::Crawl);
                }
                if !self.pk.doing(A::Crawl) {
                    (self.swim_amount, self.swim_amount_o) = (0.0, 0.0);
                }
                self.pk.forced_crawl = false;
            }
            _ => {}
        }
    }

    /// onWorkingTick + onWorkingTickInClient + onWorkingTickInLocalClient（+ 服务器那边的 onServerTick/onWorkingTickInServer）。
    fn working(&mut self, w: &impl Blocks, a: A) {
        match a {
            A::ClingToCliff => {
                self.fall_distance = 0.0;
                // client
                self.pk.cling_wall = self.grabbable_wall(w).map(nrm);
                if let Some(wall) = self.pk.cling_wall {
                    let l = nrm(flat(self.look()));
                    let ang = divide(wall, l);
                    self.pk.cling_facing = Some(if ang.x > 0.342 {
                        Facing::ToWall
                    } else if ang.z < 0.0 {
                        Facing::RightAgainstWall
                    } else {
                        Facing::LeftAgainstWall
                    });
                }
                // local
                self.pk.cling_arm += flat(self.delta).length_squared() as f32;
                if self.keys.left && self.keys.right {
                    self.delta = DVec3::ZERO;
                } else if let (Some(wall), Some(Facing::ToWall)) = (self.pk.cling_wall, self.pk.cling_facing) {
                    let v = nrm(y_rot(wall, std::f32::consts::FRAC_PI_2)) * 0.1;
                    self.delta = if self.keys.left {
                        v
                    } else if self.keys.right {
                        -v
                    } else {
                        DVec3::ZERO
                    };
                } else {
                    self.delta = DVec3::ZERO;
                }
            }
            A::HideInBlock => {
                self.delta = DVec3::ZERO;
                self.sprinting = false;
                self.pose = Pose::Standing;
            }
            A::Crawl => {
                self.sprinting = false;
                self.pk.forced_crawl = true;
                if !self.pk.has_anim() {
                    self.pk.set_anim(Anim::Crawl);
                }
            }
            A::Dive => {
                self.pk.dive_ys_o = self.pk.dive_ys;
                self.pk.dive_ys = self.delta.y;
            }
            A::FastRun => {
                if !self.pk.has_anim() {
                    self.pk.set_anim(Anim::FastRun);
                }
            }
            A::FastSwim => {
                self.sprinting = true;
                if !self.pk.has_anim() {
                    self.pk.set_anim(Anim::FastSwim);
                }
            }
            A::HangDown => {
                // client
                self.pk.hang_axis = self.hangable_bars(w);
                self.hang_ortho();
                self.pk.hang_swing /= if self.pk.hang_ortho { 1.05 } else { 1.5 };
                // local
                let b = from_yaw(self.y_body_rot);
                let (mut xs, mut zs) = (0.0, 0.0);
                let x_axis = self.pk.hang_axis == Some(BarAxis::X);
                if self.pk.hang_ortho {
                    if x_axis {
                        xs = (if b.z > 0.0 { 1.0 } else { -1.0 }) * 0.1;
                    } else {
                        zs = (if b.x > 0.0 { 1.0 } else { -1.0 }) * 0.1;
                    }
                    self.delta = if self.keys.left {
                        DVec3::new(xs, 0.0, -zs)
                    } else if self.keys.right {
                        DVec3::new(-xs, 0.0, zs)
                    } else {
                        DVec3::ZERO
                    };
                } else {
                    if x_axis {
                        xs = (if b.x > 0.0 { 1.0 } else { -1.0 }) * 0.1;
                    } else {
                        zs = (if b.z > 0.0 { 1.0 } else { -1.0 }) * 0.1;
                    }
                    self.delta = if self.key_fwd() {
                        DVec3::new(xs, 0.0, zs)
                    } else if self.key_back() {
                        DVec3::new(-xs, 0.0, -zs)
                    } else {
                        DVec3::ZERO
                    };
                }
                self.pk.hang_arm += flat(self.delta).length_squared() as f32;
            }
            A::HorizontalWallRun => {
                // client：冒碎屑
                if let (Some(_), Some(wall)) = (self.pk.hwall_run, self.pk.hwall_wall) {
                    self.wall_particle(w, wall, 0);
                }
                // local
                if self.runnable_wall(w, WIDTH * 0.65f32 as f64).is_some()
                    && let (Some(wall), Some(run)) = (self.pk.hwall_wall, self.pk.hwall_run)
                {
                    let l = from_yaw(self.y_body_rot);
                    let diff = divide(l, run).z.asin();
                    self.pk.hwall_body_yaw = yaw_deg(y_rot(l, (diff / 10.0) as f32));
                    let h = self.bb_h();
                    let at = IVec3::new((self.pos.x + wall.x).floor() as i32, (self.pos.y + h * 0.5).floor() as i32, (self.pos.z + wall.z).floor() as i32);
                    if Self::loaded(w, at) {
                        let slip = Self::friction_at(w, at);
                        if slip <= 0.8 {
                            let scale = 0.2 * (self.movement_speed_attribute() / modapi::player::WALKING_SPEED) as f64;
                            let t = self.pk.doing_tick(A::HorizontalWallRun) as f64 / WALL_RUN_TICKS as f64;
                            self.delta = DVec3::new(run.x * scale, self.delta.y * (slip as f64 - 0.1) * t, run.z * scale);
                        }
                    }
                }
            }
            A::SkyDive => {
                let (li, fi) = self.impulses();
                let fwd = from_yaw(self.y_head_rot);
                let left = y_rot(fwd, std::f32::consts::FRAC_PI_2) * (li as f64 * 0.0);
                let fwd = fwd * (fi as f64 * 0.03);
                self.delta = self.delta * DVec3::new(1.0, SKY_DIVE_DECREASE, 1.0) + fwd + left;
            }
            A::Slide => {
                self.sprinting = false;
                self.pk.forced_crawl = true;
                // client：冒碎屑
                if let Some(dir) = self.pk.slide_vec {
                    let at = self.pos.floor().as_ivec3() - IVec3::Y;
                    let (r1, r2, r3, r4) = (self.rand(), self.rand(), self.rand(), self.rand());
                    let p = self.pos;
                    let pp = DVec3::new(p.x + (r1 - 0.5) * WIDTH, p.y + 0.01 + 0.2 * r2, p.z + (r3 - 0.5) * WIDTH);
                    let v = -dir * (2.5 + 5.0 * r4) + DVec3::new(0.0, 1.5, 0.0);
                    let tint = bp(p + DVec3::new(0.0, -0.5, 0.0));
                    let id = Self::at(w, at);
                    if !is_air(id) {
                        self.pk.fx.push(Fx::Dust { pos: pp, v, id, at: tint });
                    }
                }
                // local
                if let Some(v) = self.pk.slide_vec {
                    let v = v * (self.movement_speed_attribute() as f64 * 4.5);
                    self.delta = (if self.grounded() { v } else { v * 0.6 }) + DVec3::new(0.0, self.delta.y, 0.0);
                }
            }
            A::Tap => self.delta *= DVec3::new(0.01, 1.0, 0.01),
            A::Vault => {
                if let Some(dir) = self.pk.vault_dir {
                    let t = self.pk.doing_tick(A::Vault);
                    let k = self.bb_h() / 1.8f32 as f64;
                    if t < 2 {
                        self.delta = DVec3::new(dir.x / 10.0, (self.pk.vault_height + 0.02) / 2.0 / k, dir.z / 10.0);
                    } else if t == 2 {
                        let d = nrm(dir);
                        self.pk.vault_dir = Some(d);
                        self.delta = DVec3::new(d.x * 0.45, 0.075 * k, d.z * 0.45);
                    }
                }
            }
            A::VerticalWallRun => {
                if let Some(wall) = self.pk.vwall_wall {
                    self.wall_particle(w, wall, 1);
                }
            }
            A::WallSlide => {
                // onWorkingTick
                self.pk.ws_wall = self.get_wall(w, WIDTH * 0.5);
                if let Some(wall) = self.pk.ws_wall {
                    let h = self.bb_h();
                    let at = IVec3::new((self.pos.x + wall.x).floor() as i32, (self.pos.y + h * 0.75).floor() as i32, (self.pos.z + wall.z).floor() as i32);
                    if Self::loaded(w, at) {
                        let slip = Self::friction_at(w, at).sqrt() as f64;
                        self.fall_distance *= slip;
                        self.delta *= DVec3::new(0.8, slip, 0.8);
                    }
                }
                // client
                if !self.pk.has_anim() {
                    self.pk.set_anim(Anim::WallSlide);
                }
                self.pk.ws_pcool -= 1;
                if self.pk.ws_pcool <= 0 {
                    self.pk.ws_pcool = 2;
                    if let Some(wall) = self.pk.ws_wall
                        && self.rand() >= 0.5
                    {
                        self.wall_particle(w, wall, 2);
                    }
                }
                // server：摩擦烫伤
                if self.pk.ws_dcool <= 0 && self.pk.ws_dmg > {
                    let t = self.pk.ws_taken;
                    self.pk.ws_taken += 1;
                    t
                } {
                    self.pk.ws_dcool = 1;
                    let cool = self.vitals.cooldown;
                    self.vitals.cooldown = 0;
                    self.harm(w, modapi::Cause::WallSlide, 0.3);
                    self.vitals.cooldown = cool;
                } else {
                    self.pk.ws_dcool -= 1;
                }
            }
            _ => {}
        }
    }

    /// 每帧（RenderFrameEvent.Pre）：各动作改身体朝向、视角（onRenderTick）。pt = 这一帧在两刻之间的位置。
    pub fn parkour_frame(&mut self, pt: f32) {
        let pk = &self.pk;
        // 动画的 onRenderTick
        if let Some(a) = pk.animator() {
            match a.kind {
                Anim::Dodge(Dir4::Right) | Anim::Roll(Dir4::Right) => self.y_body_rot = self.y_head_rot - 5.0,
                Anim::Dodge(Dir4::Left) | Anim::Roll(Dir4::Left) => self.y_body_rot = self.y_head_rot + 5.0,
                _ => {}
            }
        }
        let pk = &self.pk;
        if pk.doing(A::ClingToCliff)
            && let (Some(wall), Some(f)) = (pk.cling_wall, pk.cling_facing)
        {
            match f {
                Facing::ToWall => self.y_body_rot = yaw_deg(wall),
                Facing::RightAgainstWall => {
                    self.y_body_rot = yaw_deg(y_rot(wall, -std::f32::consts::FRAC_PI_2));
                    self.y_body_rot_o = self.y_body_rot;
                }
                Facing::LeftAgainstWall => {
                    self.y_body_rot = yaw_deg(y_rot(wall, std::f32::consts::FRAC_PI_2));
                    self.y_body_rot_o = self.y_body_rot;
                }
            }
        }
        let pk = &self.pk;
        if pk.doing(A::HangDown) && pk.hang_axis.is_some() {
            let body = nrm(from_yaw(self.y_body_rot));
            let l = self.look();
            let ideal = if l.x.abs() > l.z.abs() { DVec3::new(if l.x > 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0) } else { DVec3::new(0.0, 0.0, if l.z > 0.0 { 1.0 } else { -1.0 }) };
            let diff = body.dot(ideal).clamp(-1.0, 1.0).acos() / 4.0;
            self.y_body_rot = yaw_deg(y_rot(ideal, diff as f32));
        }
        let pk = &self.pk;
        if pk.doing(A::HorizontalWallRun)
            && let Some(run) = pk.hwall_run
        {
            let l = from_yaw(self.y_head_rot);
            let diff = divide(l, run).z.asin();
            if diff.abs() > PI / 4.0 {
                self.y_rot = yaw_deg(y_rot(run, (-diff.signum() * PI / 4.0) as f32));
            }
            self.y_body_rot = self.pk.hwall_body_yaw;
            self.y_body_rot_o = self.y_body_rot;
        }
        let pk = &self.pk;
        if pk.doing(A::QuickTurn)
            && let Some(start) = pk.qturn_start
        {
            let phase = (pk.doing_tick(A::QuickTurn) as f32 + pt) / 4.0;
            let r = y_rot(start, std::f32::consts::PI * phase * if pk.qturn_right { -1.0 } else { 1.0 });
            self.y_rot = yaw_deg(r);
        }
        if self.pk.doing(A::SkyDive) {
            self.y_body_rot = self.y_head_rot;
        }
        let pk = &self.pk;
        if pk.doing(A::VerticalWallRun)
            && let Some(wall) = pk.vwall_wall
        {
            self.y_head_rot = yaw_deg(wall);
            self.y_body_rot = self.y_head_rot;
            self.y_body_rot_o = self.y_body_rot;
        }
    }
}

/// 没乘潜行系数的 Input.getMoveVector（HorizontalWallRun 用）。
fn impulses_raw(p: &P) -> (f32, f32) {
    p.impulses()
}

/// SkyDiveAnimator.tick 里前后、左右计数往按键方向走。
fn step_count(c: &mut i32, pos: bool, neg: bool) {
    if pos {
        if neg {
            *c -= c.signum();
        } else if *c < 8 {
            *c += 1;
        }
    } else if neg {
        if *c > -8 {
            *c -= 1;
        }
    } else {
        *c -= c.signum();
    }
}

/// DiveAnimator.getFactor。
pub fn dive_factor(ys: f64, init: f64) -> f32 {
    (2.0 / (1.0 + (ys / init - 1.0).exp()) - 0.9621).max(0.0) as f32
}

trait SignumNz {
    fn signum_nz(self) -> f64;
}

impl SignumNz for f64 {
    /// x > 0 ? 1 : −1（原版写法，0 算负）。
    fn signum_nz(self) -> f64 {
        if self > 0.0 { 1.0 } else { -1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::STONE;
    use modapi::client::{KEY_UNBOUND, KeyMapping};
    use modapi::player::{ExtSlot, Keys, Options};
    use std::sync::Arc;

    // 按键在 `Bound` 里的位置
    const FAST_RUN: usize = 3;
    const DODGE: usize = 6;

    fn pk(p: &Player) -> &Parkour {
        p.ext.get().unwrap()
    }

    fn key(p: &Player, i: usize) -> KeyMapping {
        pk(p).bound.as_ref().unwrap()[i].clone()
    }

    struct Floor;
    impl Blocks for Floor {
        fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
            if y < 64 { STONE } else { AIR }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    fn rested() -> Player {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let keys = std::array::from_fn(|i| KeyMapping::new(&i.to_string(), KEY_UNBOUND, "parcool:parcool"));
        p.ext = ExtSlot(Some(Box::new(Parkour::new(Some(Arc::new(keys))))));
        for _ in 0..150 {
            p.tick(&Floor, Keys::default(), &Options::default());
        }
        p
    }

    #[test]
    fn stamina_recovers_on_ground() {
        let p = rested();
        assert_eq!(pk(&p).stamina.value, STAMINA_MAX);
        assert!(!pk(&p).exhausted());
    }

    #[test]
    fn dodge_left_pushes_sideways_and_costs_stamina() {
        let mut p = rested();
        p.y_rot = 0.0; // 朝 +z，左边是 +x
        let dodge = key(&p, DODGE);
        dodge.press();
        p.tick(&Floor, Keys { left: true, ..Default::default() }, &Options::default());
        dodge.release();
        assert!(pk(&p).doing(A::Dodge));
        // 动作在这一刻末尾开始，下一刻才挪
        p.tick(&Floor, Keys::default(), &Options::default());
        assert!(p.pos.x - 0.5 > 0.3, "{:?}", p.pos);
        assert_eq!(pk(&p).stamina.value, STAMINA_MAX - 80);
        assert!(matches!(pk(&p).animator().map(|a| a.kind), Some(Anim::Dodge(Dir4::Left))));
    }

    #[test]
    fn fast_run_is_faster_than_sprint() {
        let run = |fast: bool| {
            let mut p = rested();
            if fast {
                key(&p, FAST_RUN).press();
            }
            let k = Keys { forward: true, sprint: true, ..Default::default() };
            for _ in 0..40 {
                p.tick(&Floor, k, &Options::default());
            }
            ((p.pos - p.old_pos).length(), pk(&p).doing(A::FastRun))
        };
        let (slow, a) = (run(false), run(true));
        assert!(!slow.1 && a.1);
        assert!(a.0 > slow.0 * 1.2, "{} {}", a.0, slow.0);
    }
}
