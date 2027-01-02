//! 动物。外观、数值、习性照原版和 Better Animals Plus，后端是自己的，不搬原版的实体系统：
//!
//! - 一只动物就是一个普通结构体，全放在一个数组里（编号从小到大）；没有每只一堆的“行为”对象，想什么由 brain.rs 里一个函数按优先级决定；
//! - 近的每刻想一次，远的隔 2～8 刻想一次；站着不动的不算物理（隔 8 刻看一眼脚下）；出了模拟范围的完全冻住；
//! - 找人找猎物走空间格子表，不扫全部；直着能走就不找路，A* 每刻总共有预算；
//! - 没被玩家碰过的动物走远就消失，回来时按种子重新放，不越攒越多。

pub mod ai;
pub mod animal;
mod arrow;
pub mod attributes;
pub mod bee;
pub mod biome_spawns;
mod brain;
pub mod brain_ai;
pub mod convert;
mod effects;
pub mod ext;
mod harm;
pub mod kind;
pub mod leash;
pub mod monster;
mod natural;
pub mod shown;
mod path;
pub mod poi;
pub mod ridden;
pub mod teams;
mod touch;
pub mod types;

use crate::collide::{self, Aabb, Blocks, Ctx};
use crate::commands::{Done, EntityId, Hit, Trigger};
use crate::damage_type::By;
use crate::attribute::ATTACK_KNOCKBACK;
use crate::enchantment::{Being, Enchantments, Target, Value};
use crate::enchantment_ground::Did;
use crate::enchantment_helper::{self, After, Held, Owner, Source};
use crate::entity_inside::{Cauldron, in_cauldron};
use crate::ids::Ids;
use crate::item::Stack;
use crate::level::{Event, View};
use crate::vitals::Cause;
pub use ai::{pack_difference, unpack_difference};
pub(crate) use arrow::in_water;
pub use arrow::{Arrow, Dart, Pickup, Rebound};
pub use effects::kind_of;
use glam::{DVec3, IVec3};
pub use kind::{Kind, Spec};
pub use leash::Tie;
use monster::EquipmentSlot;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
pub use touch::Used;
use world::BlockId;
use world::blocks::reg;

/// 0 号玩家的实体编号（`target`、`by` 里用）；只有一个玩家时就是他。
pub const PLAYER: u32 = u32::MAX;
/// 最高的这么多个编号留给玩家；生物从 1 往上数。
const PLAYER_IDS: u32 = 1 << 16;

/// 第 n 个玩家的实体编号。
pub const fn player_id(n: u16) -> u32 {
    PLAYER - n as u32
}

/// 这个实体编号是不是玩家。
pub const fn is_player(id: u32) -> bool {
    id > PLAYER - PLAYER_IDS
}

/// 动物的活动半径最多几个区块。
const RANGE: i32 = 8;
/// 倒下多少刻以后去掉（`LivingEntity.tickDeath`）。
pub(crate) const GONE: u8 = 20;
/// 野生动物少于这么多就在远处慢慢补。
const FEW: usize = 24;

pub mod flag {
    pub const TAME: u32 = 1;
    /// 主人让坐下。
    pub const SIT: u32 = 2;
    pub const SHEARED: u32 = 4;
    pub const SLEEP: u32 = 8;
    /// 玩家养过、打过、喂过：走远也留着。
    pub const KEEP: u32 = 16;
    /// 熊立起来。
    pub const STAND: u32 = 32;
    /// 贴着树干往上爬。
    pub const CLIMB: u32 = 64;
    /// 狐狸压低身子准备扑。
    pub const CROUCH: u32 = 128;
    /// 猫躺着。
    pub const LIE: u32 = 256;
    /// 在跑。
    pub const RUN: u32 = 512;
    /// 撞到东西了。
    pub const BUMP: u32 = 1024;
    /// 背着鞍。
    pub const SADDLE: u32 = 2048;
    /// 蜜蜂带着花粉、蜇过人了。
    pub const NECTAR: u32 = 4096;
    pub const STUNG: u32 = 8192;
    /// 在天上：照目标直着飞，不走路。
    pub const FLY: u32 = 1 << 15;
    /// 叫 Grumm（森罗酒馆“颠倒”起的名字）：画的时候倒过来。
    pub const GRUMM: u32 = 1 << 17;
    /// 夜里才打人的（`Hostile::Night`）天黑了、还没认主人：画成凶相。
    pub const PROWL: u32 = 1 << 18;
    /// 盯着目标、举着手（`Mob.isAggressive`）；正拉着弓（`LivingEntity.isUsingItem`）；左撇子（`Mob.isLeftHanded`）。
    pub const AGGRESSIVE: u32 = 1 << 19;
    pub const USING_ITEM: u32 = 1 << 20;
    pub const LEFT_HANDED: u32 = 1 << 21;
    /// 不想事、不动（`Mob.isNoAi`）：不走、不落、推不动、不打人，照样受伤、叫、长大。
    pub const NO_AI: u32 = 1 << 22;
    /// 正在变成另一种（`isUnderWaterConverting`、`isFreezeConverting`）：画的时候发抖。
    pub const CONVERTING: u32 = 1 << 23;
    /// 躺在床上睡觉（`Pose.SLEEPING`），村民用；原有动物打盹是 `SLEEP`。
    pub const IN_BED: u32 = 1 << 24;
}

/// 躺着时的宽、高、眼高（`LivingEntity.SLEEPING_DIMENSIONS`）。
const SLEEPING: f64 = 0.2;

/// 头往两边最多转多少度（`Mob.getMaxHeadYRot`）。
const MAX_HEAD_YAW: f32 = 75.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Act {
    #[default]
    Idle,
    Stroll,
    Flee,
    Follow,
    Fight,
    Mate,
}

#[derive(Clone, Debug, Default)]
pub struct Mob {
    /// 发光还剩几刻（森罗酒馆“洞察”照的）。
    pub glow: u16,
    pub id: u32,
    pub kind: Kind,
    pub variant: u8,
    /// 羊毛、项圈的颜色（染料顺序）。
    pub color: u8,
    pub flags: u32,
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    /// 身体朝向（度，和玩家一样：0 = 南）、头的朝向、俯仰；_o 是上一刻的。
    pub yaw: f32,
    pub yaw_o: f32,
    pub head: f32,
    pub head_o: f32,
    pub pitch: f32,
    pub pitch_o: f32,
    /// 走路动作：走了多少、幅度。
    pub walk: f32,
    pub stride: f32,
    pub stride_o: f32,
    pub health: f32,
    pub hurt: u8,
    pub death: u8,
    /// 刚受过伤，还有几刻不再受伤（`invulnerableTime`）。
    pub invul: u8,
    /// 上一下没算护甲的伤害（`lastHurt`）：还在无敌时间里时，更重的一下只补差额。
    pub last_hurt: f32,
    /// < 0 是小的（还要多少刻长大）；> 0 是刚生过。
    pub age: i32,
    pub love: u16,
    pub on_ground: bool,
    pub wet: bool,
    /// 还要烧几刻（`remainingFireTicks`），0 = 没着火。
    pub fire: i16,
    pub fall: f32,
    pub act: Act,
    /// 要去哪、多快（speed 的倍数）；路点倒着放。
    pub goal: Option<DVec3>,
    pub pace: f32,
    path: Vec<IVec3>,
    stuck: u8,
    /// 在打谁（PLAYER 或动物编号，0 = 没有），还记多久。
    pub target: u32,
    pub grudge: u16,
    /// 上一个打它的（PLAYER 或动物编号，0 = 没有；`LivingEntity.lastHurtByMob`），还记多久。
    pub attacker: u32,
    attacked: u16,
    /// 玩家功劳独立于最后一击。离线和读档后只凭 UUID 认人，不能复用旧编号。
    pub player_credit: Option<([i32; 4], u16)>,
    /// 还没登记 UUID 的单机或测试环境。
    local_credit: Option<(u32, u16)>,
    /// 受惊还剩多少刻。
    pub scare: u16,
    pub cooldown: u8,
    /// 吃草：40 → 0。
    pub eat: u8,
    /// 低头吃别的东西（模组放的）：每刻减 1，画成吃草的样子。
    pub chew: u8,
    /// 鸟啄地的倒计时（≤ 60 时在啄）。
    pub peck: u16,
    egg: u16,
    /// 多久以后又会饿（去打猎）。
    pub full: u16,
    /// 看哪：0 不特意看，1 看玩家，2 看 look 方向。
    gaze: u8,
    look: f32,
    look_left: u8,
    /// 头上次停在哪、停了几刻（[`Self::follow_head`]）。
    steady: (f32, u8),
    /// 立起来的进度；扇翅膀。
    pub stand: f32,
    pub stand_o: f32,
    pub flap: f32,
    pub flap_o: f32,
    pub spread: f32,
    pub spread_o: f32,
    beat: f32,
    moved: f32,
    next_step: f32,
    /// 有人骑着：侧、前（-1..1）、起跳力度。
    ride: Option<[f32; 3]>,
    /// 这一刻由骑手的客户端领着走：走之前在哪（[`Mobs::hold`]）。
    led: Option<DVec3>,
    mating: u8,
    pub leash: Option<Tie>,
    /// 主人的 UUID，从高到低四段（`TamableAnimal.DATA_OWNERUUID_ID`）。驯服了却是 None 的算 0 号位玩家的（旧存档）。
    pub owner: Option<[i32; 4]>,
    /// 摞在谁头上（动物编号，0 = 站在地上）。
    pub on: u32,
    /// 胡萝卜钓竿催着跑：(过了几刻, 一共几刻)。
    spur: (u16, u16),
    pub bee: bee::Bee,
    /// 被赶着去哪。
    pub order: Option<(DVec3, f32)>,
    /// 身上的状态效果（mod-effects-particles design.md D5），随存档。
    pub effects: Vec<crate::effect::MobEffectInstance>,
    /// 模组加的数据：字段、附件、属性修饰符、Goal 的运行状态（mod-entity-ai design.md D5）。没有时是 None。
    pub(crate) ext: Option<Box<ext::Ext>>,
    /// 这一刻没让它走（离玩家太远）。
    still: bool,
    /// 副本：服务端发来的最大血量，修饰符不发。
    seen_max: Option<f32>,
}

impl Mob {
    /// 这只身上写成一个 id 的组件（`Entity.get`），由实体类说（[`types::EntityClass::component`]）。
    pub fn component(&self, key: &str) -> Option<String> {
        types::get(self.kind)?.builder.class.component?(self, key)
    }

    #[inline]
    pub fn has(&self, f: u32) -> bool {
        self.flags & f != 0
    }
    pub fn set(&mut self, f: u32, on: bool) {
        if on { self.flags |= f } else { self.flags &= !f }
    }
    #[inline]
    pub fn baby(&self) -> bool {
        self.age < 0
    }
    /// 正在做什么（场景测试看得见行为用，mod-entities design.md D4）。
    pub fn doing(&self) -> Act {
        self.act
    }
    /// 正在走的速度倍数（乘种类的速度）。
    pub fn pace(&self) -> f32 {
        self.pace
    }
    #[inline]
    pub fn scale(&self) -> f64 {
        if !self.baby() {
            1.0
        } else if self.kind.is_builtin() {
            0.5
        } else {
            // 模组类型的幼体倍数（实体类的 baby_dimensions，不写是 0.5；mod-entities design.md D5）
            types::get(self.kind).map_or(0.5, |t| t.builder.class.baby_scale as f64)
        }
    }
    /// 现在的叫声：种类登记的，实体类重写了的照它（`getHurtSound`、`getDeathSound`、`getSoundVolume`）。
    pub(super) fn voice(&self) -> kind::Voice {
        let mut v = self.kind.spec().voice;
        if let Some(class) = types::get(self.kind).map(|t| &t.builder.class) {
            if let Some(s) = class.sounds_by.map(|f| f(self)) {
                (v.hurt, v.death) = (s.hurt, s.death);
            }
            v.volume = class.sound_volume.map_or(v.volume, |f| f(self));
        }
        v
    }
    /// 音调另外乘多少（重写的 `getVoicePitch`）。
    fn tone(&self) -> f32 {
        types::get(self.kind).map_or(1.0, |t| t.builder.class.voice_pitch)
    }
    /// 个头随自己的字段变的那几种乘多少（`EntityClass::dimensions_scale`）。
    #[inline]
    pub(super) fn grown(&self) -> f64 {
        if self.ext.is_none() { 1.0 } else { types::get(self.kind).and_then(|t| t.builder.class.dimensions_scale).map_or(1.0, |f| f(self)) }
    }
    /// 史莱姆一类的个头（`AbstractCubeMob.getSize`）；别的是 None。
    pub fn cube_size(&self) -> Option<i32> {
        types::get(self.kind).filter(|t| t.builder.class.cube_mob).and_then(|t| t.builder.class.dimensions_scale).map(|f| f(self) as i32)
    }
    /// 幼体的宽高写死了的（`BABY_DIMENSIONS`）。
    fn baby_size(&self) -> Option<[f32; 2]> {
        if self.baby() { types::get(self.kind)?.builder.class.baby_size } else { None }
    }
    #[inline]
    pub fn width(&self) -> f64 {
        if self.is_sleeping() {
            return SLEEPING;
        }
        self.baby_size().map_or_else(|| self.kind.spec().size[0] * self.scale() * self.grown(), |s| s[0] as f64)
    }
    #[inline]
    pub fn height(&self) -> f64 {
        if self.is_sleeping() {
            return SLEEPING;
        }
        self.baby_size().map_or_else(|| self.kind.spec().size[1] * self.scale() * self.grown(), |s| s[1] as f64)
    }
    #[inline]
    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, self.width(), self.height())
    }
    #[inline]
    pub fn alive(&self) -> bool {
        self.death == 0
    }
    pub fn max_hp(&self) -> f32 {
        if let Some(max) = self.seen_max {
            return max;
        }
        if self.modified(types::Attribute::MaxHealth) {
            return self.attribute_value(types::Attribute::MaxHealth) as f32;
        }
        if self.has(flag::TAME) { self.kind.tame_hp() } else { self.kind.spec().hp }
    }
    pub fn at(&self, pt: f64) -> DVec3 {
        self.old.lerp(self.pos, pt)
    }
    /// 画面上这一帧眼睛在哪（`Entity.getEyePosition(partialTick)`）。
    pub fn eye_at(&self, pt: f64) -> DVec3 {
        self.at(pt) + DVec3::Y * self.eye_height()
    }
    /// 脚在哪一格。
    pub fn cell(&self) -> IVec3 {
        (self.pos + DVec3::Y * 0.1).floor().as_ivec3()
    }
    /// 坐着、躺着、睡着：不走。
    fn parked(&self) -> bool {
        self.has(flag::SIT | flag::SLEEP | flag::LIE)
    }
    /// 停下，忘掉要去哪。
    pub fn stop(&mut self) {
        self.goal = None;
        self.path.clear();
        self.set(flag::RUN, false);
    }
    /// 被拿走再放下：忘掉正要做的事，醒过来，从坐骑上下来。
    pub fn set_down(&mut self) {
        self.stop();
        self.wake();
        self.set(flag::FLY | flag::CLIMB | flag::BUMP, false);
        (self.vel, self.on, self.target, self.scare, self.hurt, self.stride, self.stride_o) = (DVec3::ZERO, 0, 0, 0, 0, 0.0, 0.0);
    }
    fn wake(&mut self) {
        self.set(flag::SLEEP | flag::LIE | flag::CROUCH, false);
    }
    /// 一刻开头：上一刻的位置、朝向、动作记下来，画面在两者之间插值。
    fn remember(&mut self) {
        (self.old, self.yaw_o, self.head_o, self.pitch_o, self.stride_o) = (self.pos, self.yaw, self.head, self.pitch, self.stride);
        (self.stand_o, self.flap_o, self.spread_o) = (self.stand, self.flap, self.spread);
    }
    /// 扇翅膀，在移动之前：看的是上一刻着没着地。
    fn wings(&mut self) {
        self.spread = (self.spread + if self.on_ground { -0.3 } else { 1.2 }).clamp(0.0, 1.0);
        if !self.on_ground {
            self.beat = if self.kind == Kind::Chicken { 1.0 } else { 0.3 };
        }
        self.beat *= 0.9;
        self.flap += self.beat * 2.0;
    }
    /// 立起来的进度、走路动作（calculateEntityAnimation），在移动之后。返回水平挪了多远。
    #[inline]
    fn legs(&mut self) -> f32 {
        let up = if self.has(flag::STAND) { 1.0f32 / 6.0 } else { -1.0 / 6.0 };
        self.stand = (self.stand + up).clamp(0.0, 1.0);
        let d = (self.pos.x - self.old.x).hypot(self.pos.z - self.old.z) as f32;
        self.stride += ((d * 4.0).min(1.0) - self.stride) * 0.4;
        if self.stride < 0.001 {
            self.stride = 0.0;
        }
        self.walk += self.stride * if self.baby() { 3.0 } else { 1.0 };
        d
    }
    /// 这一刻挪过的，头离身体最多 [`MAX_HEAD_YAW`]，在移动之后（`BodyRotationControl.clientTick` 的 `rotateHeadIfNecessary`，
    /// 和原版一样两边都算）：身体一刻转 24 度，头只转 10 度，掉头时头会落在后面，嵌进身体。
    pub fn hold_head(&mut self) {
        let off = wrap(self.head - self.yaw);
        if self.shifted() && off.abs() > MAX_HEAD_YAW {
            self.head = self.yaw + off.clamp(-MAX_HEAD_YAW, MAX_HEAD_YAW);
        }
    }
    /// 这一刻横着挪过（`BodyRotationControl.isMoving`）。
    fn shifted(&self) -> bool {
        (self.pos - self.old).with_y(0.0).length_squared() > 2.500_000_3e-7
    }
    /// 这一刻身体该朝哪，移动之后算（`BodyRotationControl.clientTick`）。走着的朝走的方向，头收在两侧；站着的跟着头：
    /// 头转过 15 度就收到 75 度以内，停了 10 刻以后再用 10 刻转到和头对齐。只在服务端算，客户端照包里的朝向。
    fn follow_head(&mut self) -> f32 {
        if self.shifted() {
            self.hold_head();
            self.steady = (self.head, 0);
            return self.yaw;
        }
        let most = if wrap(self.head - self.steady.0).abs() > 15.0 {
            self.steady = (self.head, 0);
            MAX_HEAD_YAW
        } else {
            self.steady.1 = self.steady.1.saturating_add(1);
            if self.steady.1 <= 10 {
                return self.yaw;
            }
            MAX_HEAD_YAW * (1.0 - ((self.steady.1 - 10) as f32 / 10.0).min(1.0))
        };
        let off = wrap(self.head - self.yaw);
        if off.abs() <= most { self.yaw } else { self.head - off.clamp(-most, most) }
    }
    /// 副本走一刻的动作：先 [`Self::remember`]，挪到 pos，算出翅膀和腿。和 `Mobs::tick_one` 里的次序一样，
    /// 标志位、死没死、摞没摞着要先换成这一刻的（openspec 变更 entity-sync D3）。
    pub fn limbs(&mut self, pos: DVec3, on_ground: bool) {
        self.remember();
        // 服务端没让它走：动作停在原处
        if self.still {
            (self.pos, self.on_ground) = (pos, on_ground);
            return;
        }
        // 手里的东西用了几刻不发，自己数（`LivingEntity.updatingUsingItem`）
        if self.has(flag::USING_ITEM) {
            self.ext_mut().using += 1;
        } else if let Some(e) = &mut self.ext {
            e.using = 0;
        }
        if self.on == 0 && self.alive() && self.kind.spec().egg.is_some() {
            self.wings();
        }
        (self.pos, self.on_ground) = (pos, on_ground);
        if self.on == 0 {
            self.legs();
        }
    }
}

/// 再走一步、抬高 0.6 格的地方没有方块也没有液体（`Entity.isFree`）。
fn can_leave_water(w: &Land<impl View>, m: &Mob) -> bool {
    let b = m.bbox().offset(m.vel + DVec3::Y * 0.6);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.ceil().as_ivec3());
    let dry = (lo.x..hi.x).all(|x| (lo.y..hi.y).all(|y| (lo.z..hi.z).all(|z| crate::fluid::fluid_of(w.block(x, y, z)).is_none())));
    dry && collide::no_collision(w, &b, Ctx::default())
}

/// 水里往下沉的速度（`travelInWater` 的 0.8 倍加 `getFluidFallingAdjustedMovement`）：`moved` 是这一刻竖着走了多少，`gravity` 是陆地上的重力。
fn sink(moved: f64, gravity: f64) -> f64 {
    let (y, g) = (moved * 0.8, gravity / 16.0);
    if moved <= 0.0 && (y - 0.005).abs() >= 0.003 && (y - g).abs() < 0.003 { -0.003 } else { y - g }
}

/// 脚在水面下多深，看到头顶为止（`getFluidHeight` 看整个身子）；没在水里不大于 0。
fn depth(w: &Land<impl View>, m: &Mob) -> f64 {
    let mut c = m.pos.floor().as_ivec3();
    let get = |q: IVec3| w.block(q.x, q.y, q.z);
    let Some(own) = crate::fluid::fluid_of(get(c)) else { return 0.0 };
    let head = m.pos.y + m.height();
    while ((c.y + 1) as f64) < head && crate::fluid::fluid_of(get(c + IVec3::Y)).is_some_and(|f| f.kind == own.kind) {
        c.y += 1;
    }
    c.y as f64 + crate::fluid::height(&get, c) as f64 - m.pos.y
}

/// 扔出来的东西：蛋、獾刨的土，射出来的箭。
#[derive(Clone, Debug)]
pub struct Shot {
    /// 从 1 数，一次运行里不重复。
    pub id: u32,
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    /// 画成什么物品。
    pub item: BlockId,
    /// 蛋：孵出什么；土块：谁刨的。
    kind: Kind,
    /// 是蛋，不是打人的土块。
    hatch: bool,
    age: u16,
    /// 是箭（vanilla-extra-mobs design.md D8）。
    pub arrow: Option<Arrow>,
}

impl Shot {
    /// 客户端的副本：画它只要位置和样子。
    pub fn replica(id: u32, pos: DVec3, item: BlockId) -> Shot {
        Shot { id, pos, old: pos, vel: DVec3::ZERO, item, kind: Kind::Cow, hatch: true, age: 0, arrow: None }
    }

    /// 飞一步，两端都用。返回撞上方块或世界边界没有。
    pub fn fly(&mut self, w: &impl Blocks, border: &crate::border::Bounds) -> bool {
        if let Some(mut a) = self.arrow.clone() {
            let hit = self.fly_arrow(&mut a, w, border);
            self.arrow = Some(a);
            return hit;
        }
        self.old = self.pos;
        let to = self.pos + self.vel;
        let wall = collide::raycast(w, self.pos, to);
        let wall = border.clip(self.pos, wall.unwrap_or(to)).or(wall);
        self.pos = wall.unwrap_or(to);
        self.vel = self.vel * 0.99 - DVec3::Y * 0.03;
        wall.is_some()
    }
}

/// 一个玩家这一刻的样子，连同世界的时间和天气（同一刻的各个玩家这几项都一样）。
#[derive(Clone, Copy)]
pub struct Env {
    /// 这个玩家的实体编号（[`PLAYER`]、[`player_id`]）。
    pub who: u32,
    pub pos: DVec3,
    pub eye: DVec3,
    pub bbox: Aabb,
    /// 活着、不是旁观：看得见。
    pub seen: bool,
    /// 打得着（生存模式）。
    pub prey: bool,
    pub sneaking: bool,
    pub held: Option<&'static str>,
    /// 副手。
    pub off: Option<&'static str>,
    /// 盔甲格穿着什么（脚、腿、胸、头）。
    pub worn: [Option<&'static str>; 4],
    /// 往哪看（`getViewVector`）。
    pub look: DVec3,
    /// 准星指着哪一格。
    pub aim: Option<IVec3>,
    /// 一天里的时刻 0..24000。
    pub day: f64,
    /// 模拟半径（区块）。
    pub radius: i32,
    pub rain: bool,
    pub thunder: bool,
    /// 累计的时刻（不取余的 dayTime；事件上下文用）。
    pub clock: i64,
    /// 世界一共走了多少刻（`getGameTime`；事件上下文用）。
    pub time: u64,
}

impl Env {
    /// 一个玩家也不在场时用的：在 `pos`，看不见、打不着。
    fn nobody(world: &crate::hooks::World, pos: DVec3) -> Self {
        Self {
            who: 0,
            pos,
            eye: pos,
            bbox: Aabb::at_feet(pos, 0.0, 0.0),
            seen: false,
            prey: false,
            sneaking: false,
            held: None,
            off: None,
            worn: [None; 4],
            look: DVec3::Z,
            aim: None,
            day: world.clock.rem_euclid(24_000) as f64,
            radius: 0,
            rain: world.rain,
            thunder: world.thunder,
            clock: world.clock,
            time: world.time,
        }
    }

    pub fn night(&self) -> bool {
        (13000.0..23000.0).contains(&self.day)
    }

    /// 离 pos 的水平距离的平方。
    #[inline]
    pub fn flat2(&self, pos: DVec3) -> f64 {
        pos.with_y(0.0).distance_squared(self.pos.with_y(0.0))
    }
}

/// `pick` 点头的玩家里离 pos 最近的（`EntityGetter.getNearestPlayer`；一样近的取前面的）。
fn nearest(players: &[Env], pos: DVec3, pick: impl Fn(&Env) -> bool) -> Option<&Env> {
    let mut best: Option<(f64, &Env)> = None;
    for p in players.iter().filter(|p| pick(p)) {
        let d = p.pos.distance_squared(pos);
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, p));
        }
    }
    best.map(|b| b.1)
}

/// 水平距离的平方。
fn flat(a: DVec3, b: DVec3) -> f64 {
    a.with_y(0.0).distance_squared(b.with_y(0.0))
}

/// 离最近的玩家的水平距离的平方。
#[inline]
fn flat2(players: &[Env], pos: DVec3) -> f64 {
    players.iter().map(|p| p.flat2(pos)).fold(f64::INFINITY, f64::min)
}

/// 在 `/forceload` 的区块里：离玩家再远也照常走、不收走。
#[inline]
fn kept(forceloads: &std::collections::BTreeSet<(i32, i32)>, pos: DVec3) -> bool {
    !forceloads.is_empty() && forceloads.contains(&(pos.x.floor() as i32 >> 4, pos.z.floor() as i32 >> 4))
}

/// 见 [`Mobs::owned_by`]。
fn owned(people: &[(u32, [i32; 4])], m: &Mob, who: u32) -> bool {
    m.has(flag::TAME)
        && match m.owner {
            Some(u) => people.iter().any(|p| *p == (who, u)),
            None => who == PLAYER,
        }
}

/// 这只动物该理哪个玩家（multi-player-sim design.md D3）：正在打的、牵着它的、主人、10 格内拿着它吃的东西的、看得见的里最近的。
fn focus<'a>(players: &'a [Env], people: &[(u32, [i32; 4])], m: &Mob) -> &'a Env {
    if let [only] = players {
        return only;
    }
    let of = |id: u32| players.iter().find(|p| p.who == id);
    let held = match m.leash {
        Some(Tie::Hand(who)) => of(who),
        _ => None,
    };
    let food = |p: &Env| p.pos.distance_squared(m.pos) < 100.0 && brain::tempting(m, p);
    // 模组类型的 Goal 自己挑
    let food = || if m.kind.wild() { nearest(players, m.pos, food) } else { None };
    let owner = || players.iter().find(|p| p.seen && owned(people, m, p.who));
    of(m.target).or(held).or_else(owner).or_else(food).or_else(|| nearest(players, m.pos, |p| p.seen)).or_else(|| nearest(players, m.pos, |_| true)).unwrap_or(&players[0])
}

/// 打死生物的那一个，掉东西时看（enchantment-loot design.md D3）。
struct Killer {
    by: Source,
    /// 身上起作用的附魔。
    worn: Vec<Held>,
    /// 直接打的那一下，手里那件上的附魔；箭射死的没有。
    weapon: Vec<(String, i32)>,
}

impl Killer {
    /// 每种附魔的最高等级（`EnchantmentHelper.getEnchantmentLevel`）。
    fn levels(&self) -> Vec<(String, i32)> {
        let mut out: Vec<(String, i32)> = Vec::new();
        for h in &self.worn {
            match out.iter_mut().find(|l| l.0 == h.enchantment.id) {
                Some(l) => l.1 = l.1.max(h.level),
                None => out.push((h.enchantment.id.clone(), h.level)),
            }
        }
        out
    }
}

/// 这一刻对外面做的事。
#[derive(Default)]
pub struct Out {
    pub events: Vec<Event>,
    pub blocks: Vec<([i32; 3], BlockId)>,
    /// 打了玩家：(谁打的, 伤害, 从哪打来的, 打了哪个玩家)。
    pub hits: Vec<(Kind, f32, DVec3, u32)>,
    /// `hits` 里第几条是哪一只打的（实体编号）；不是近身打的没有。
    pub hit_by: Vec<(usize, u32, bool)>,
    /// `hits` 里第几条打伤了，就给那个玩家加这个效果（`doHurtTarget` 里的 `addEffect`）。
    pub hit_effects: Vec<(usize, crate::effect::MobEffectInstance)>,
    /// `hits` 里第几条打伤了，就把那个玩家往上抛多少（没算击退抗性）。
    pub hit_lifts: Vec<(usize, f64)>,
    /// `hits` 里第几条打伤了，才放的声音。
    pub hit_sounds: Vec<(usize, Event)>,
    /// 射中了玩家：(原因, 伤害, 从哪打来的, 打了哪个玩家)。
    pub shot: Vec<(Cause, f32, DVec3, u32)>,
    /// `shot` 里第几条打伤了，就给那个玩家加这个效果（`Arrow.doPostHurtEffects`）。
    pub shot_effects: Vec<(usize, crate::effect::MobEffectInstance)>,
    /// `shot` 里第几条是哪支箭；荆棘反伤这类没有。
    pub shot_by: Vec<(usize, Dart)>,
    /// `shot` 里第几条没打伤的话，箭弹回去的样子。
    pub shot_back: Vec<(usize, Rebound)>,
    /// 玩家的箭射中了玩家：(伤害, 从哪打来的, 打了哪个玩家, 箭, 没打伤时弹回去的样子)。
    pub duel: Vec<(f32, DVec3, u32, Dart, Rebound)>,
    /// 玩家的箭射中以后落回他自己身上的事（荆棘）：(哪个玩家, 什么事, 附魔的主人)。
    pub back: Vec<(u32, After, Owner)>,
    /// 点着了玩家：(哪个玩家, 烧几刻)。
    pub ignite: Vec<(usize, i32)>,
    /// 把玩家挤开：(哪个玩家, 往哪)。同一个玩家可以有好几条，加起来算。
    pub push: Vec<(u32, DVec3)>,
    /// 吃掉了地上的哪件东西（各一个）。
    pub eaten: Vec<(DVec3, &'static str)>,
    /// 玩家对生物做的、进度要看的事。
    pub done: Vec<(Trigger, Done)>,
    /// 模组的动物要改的世界（[`animal::Herd::edit`]）。
    pub edits: Vec<Box<dyn FnOnce(&mut crate::place::Edits) + Send>>,
    /// 让哪个玩家（实体编号）执行哪条命令（[`animal::Herd::tell`]）。
    pub asks: Vec<(u32, crate::hooks::Cmd)>,
    /// 等着掷的交易（vanilla-extra-villager-mob）：生物走完一刻、打开对着它的菜单之前办。
    pub offers: Vec<crate::trading::OfferRequest>,
    /// 谁变成了谁（编号）：名字、标签由管着它们的一方带过去。
    pub converted: Vec<(u32, u32)>,
    /// 哪个玩家做到了什么、对哪几只（编号）：只算他的，和 [`Self::done`] 不一样。
    pub achieved: Vec<(u32, Trigger, Vec<u32>)>,
    /// 捡走了地上的哪件东西（编号）几个。
    pub picked: Vec<(u32, u8)>,
}

impl Out {
    /// 第 `by` 只（种类 `kind`，站在 `from`）近身打了玩家 `who`。`effects` = 打伤了接着算附魔的事。
    pub fn hit(&mut self, kind: Kind, by: u32, damage: f32, from: DVec3, who: u32, effects: bool) {
        self.hit_by.push((self.hits.len(), by, effects));
        self.hits.push((kind, damage, from, who));
    }

    pub(crate) fn note(&mut self, t: Trigger, who: &[u32], hit: Option<Hit>) {
        self.done.push((t, Done { who: who.iter().map(|&id| EntityId::Mob(id)).collect(), hit, ..Done::default() }));
    }
    pub(crate) fn cry(&mut self, pos: DVec3, name: &'static str, volume: f32, pitch: f32) {
        if !name.is_empty() {
            self.events.push(Event::Cry { pos, name, volume, pitch });
        }
    }
    fn puff(&mut self, kind: &'static str, m: &Mob, count: u32) {
        let (w, h) = (m.width(), m.height());
        self.events.push(Event::Puff { kind, pos: m.pos + DVec3::Y * h * 0.6, spread: DVec3::new(w * 0.7, h * 0.4, w * 0.7), count });
    }
    pub(crate) fn drop(&mut self, pos: DVec3, name: &str, n: u32) {
        // 一叠放不下的分成几叠（`LootTable.createStackSplitter`）
        for k in (0..n).step_by(64) {
            let Some(stack) = Stack::named(name, (n - k).min(64) as u8) else { return };
            self.events.push(Event::Throw { pos, vel: DVec3::new(0.0, 0.2, 0.0), stack });
        }
    }
}

/// View 的方块给碰撞用。
pub struct Land<'a, V: ?Sized>(pub &'a V);

impl<V: View + ?Sized> Blocks for Land<'_, V> {
    #[inline]
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.block(IVec3::new(x, y, z))
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.loaded(x >> 4, z >> 4)
    }
    #[inline]
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
}

/// 8 格见方的格子表，每刻重排一次（两遍数组写入）。
#[derive(Default)]
struct Grid {
    head: Vec<u32>,
    next: Vec<u32>,
}

const BUCKETS: usize = 1024;

impl Grid {
    fn slot(x: i32, z: i32) -> usize {
        ((x.wrapping_mul(73_856_093) ^ z.wrapping_mul(19_349_663)) as u32 as usize) % BUCKETS
    }

    fn build(&mut self, list: &[Mob]) {
        self.head.clear();
        self.head.resize(BUCKETS, u32::MAX);
        self.next.clear();
        for (i, m) in list.iter().enumerate() {
            let h = &mut self.head[Self::slot((m.pos.x.floor() as i32) >> 3, (m.pos.z.floor() as i32) >> 3)];
            self.next.push(std::mem::replace(h, i as u32));
        }
    }

    /// 附近 r 格的格子里所有动物的下标（撞桶会带来远处的，调用方自己量距离）。
    fn near(&self, p: DVec3, r: f64, mut f: impl FnMut(usize)) {
        let c = |v: f64| (v.floor() as i32) >> 3;
        let mut done = [usize::MAX; 48];
        let mut n = 0;
        for x in c(p.x - r)..=c(p.x + r) {
            for z in c(p.z - r)..=c(p.z + r) {
                let s = Self::slot(x, z);
                if done[..n].contains(&s) {
                    continue;
                }
                if n < done.len() {
                    done[n] = s;
                    n += 1;
                }
                let mut i = self.head.get(s).copied().unwrap_or(u32::MAX);
                while i != u32::MAX {
                    f(i as usize);
                    i = self.next[i as usize];
                }
            }
        }
    }
}

enum PlayerCredit {
    Online(u32),
    Owner([i32; 4]),
}

pub struct Mobs {
    pub list: Vec<Mob>,
    pub shots: Vec<Shot>,
    shot_ids: Ids,
    ids: Ids,
    rng: u64,
    tick: u64,
    grid: Grid,
    /// 谁在哪个队（`team` 命令）。
    teams: teams::Teams,
    /// (玩家, 他打死了的生物的编号)，命令引擎每刻取走（记分准则 `totalKillCount` 等）。
    pub slain: Vec<(u32, u32)>,
    finder: path::Finder,
    boxes: Vec<Aabb>,
    /// 已经放过动物的区块。
    seen: HashSet<(i32, i32)>,
    /// 刚读档：身边的区块当作放过了。
    skip: bool,
    /// 在场玩家的编号和 UUID，拿着整局游戏的一方每刻写。
    pub people: Vec<(u32, [i32; 4])>,
    /// 隐身的玩家，拿着整局游戏的一方每刻写。
    pub invisible_players: Vec<u32>,
    /// 上一刻碰撞箱变了的格子；没有带 `Brain` 的生物时是空的（`Level::brief_mobs` 每刻交来）。
    pub(crate) shape_changes: Vec<IVec3>,
    /// 这一刻有带 `Brain` 的生物走过。
    pub(crate) minds: bool,
    /// (玩家, 他最近打的、最近打他的, 哪一刻)：狗帮主人。
    foes: Vec<(u32, u32, u64)>,
    pub out: Out,
    /// 世界的规则和难度里生物要用的（`Level::brief_mobs` 每刻抄来；默认是原版默认值）。
    pub world: crate::gamerules::ForMobs,
    /// 登记了的附魔（`Level::brief_mobs` 每刻抄来）。
    pub enchantments: Arc<Enchantments>,
    /// 每个玩家的装备，按 [`EquipmentSlot::ALL`] 排：抢夺这些打死时才看（`Game::mob_tick` 每刻抄来）。
    pub gear: HashMap<u32, [crate::item::Slot; 6]>,
    /// 正在打别的生物的那一只，见 [`Mobs::striker`]。
    striking: Option<Box<Mob>>,
    /// 世界的游戏刻（`Level::brief_mobs` 每刻抄来）。
    pub game_time: i64,
    /// 世界边界的四条边、`/forceload` 的区块（`Level::brief_mobs` 每刻抄来）。
    pub border: crate::border::Bounds,
    pub forceloads: std::collections::BTreeSet<(i32, i32)>,
    /// 在哪个维度，事件上下文用（同上，每刻抄来；默认主世界）。
    pub dimension: world::Identifier,
    seed: u64,
    /// 知道的蜂巢和里面的蜜蜂。
    pub hives: HashMap<IVec3, bee::Hive>,
    /// 兴趣点（vanilla-extra-villagers design.md D1）。单独装箱，理由同 `hs`。
    pub poi: Box<poi::PoiManager>,
    /// 地上的东西；有会捡的生物时，调 [`Self::tick_all`] 之前填（vanilla-extra-villager-mob design.md D8）。
    pub ground: Vec<ai::GroundItem>,
    /// 每个区块有人待过几刻（`InhabitedTime`，design.md D11）。
    pub inhabited: HashMap<(i32, i32), u64>,
    /// 上次有蜜蜂四处看花是哪一刻。
    sniffed: u64,
    /// 全部定住（截图检查用）。
    pub freeze: bool,
    /// 这一刻（两刻之间是上一刻）的各个玩家。
    players: Vec<Env>,
    /// 旁观者各在哪：动物不理他们、不因为他们生成（`EntitySelector.NO_SPECTATORS`），只是身边的照样动、不消失。
    /// 调 [`Self::tick_all`] 之前填，走完清空。
    pub watchers: Vec<DVec3>,
    /// 上一次 [`Self::tick_all`] 各段花了多久（openspec 变更 parallel-tick 1.1）。没走的那一刻是空的。
    pub laps: profile::Laps,
    /// 模组给动物加的行为（farmers-dislikes-mod design.md D1）。
    exts: Vec<Box<dyn animal::AnimalExt>>,
    /// 事件用的状态。单独装箱：只在有处理器时才用，放在 `Mobs` 里会把热字段的布局挤散，
    /// 自然生成慢约 1.5%（mod-registry 1.3，数字见那个变更的 bench.md）。
    hs: Box<HookState>,
    /// 有群系的世界的自然生成。单独装箱，理由同 `hs`。
    nature: Box<natural::Nature>,
}

pub(crate) const DYES: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

impl Mobs {
    pub fn new(seed: u64) -> Self {
        Self {
            list: Vec::new(),
            shots: Vec::new(),
            shot_ids: Ids::default(),
            ids: Ids::default(),
            rng: seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1,
            tick: 0,
            grid: Grid::default(),
            teams: Default::default(),
            slain: Vec::new(),
            finder: path::Finder::default(),
            boxes: Vec::new(),
            seen: HashSet::new(),
            skip: false,
            people: Vec::new(),
            invisible_players: Vec::new(),
            shape_changes: Vec::new(),
            minds: false,
            foes: Vec::new(),
            out: Out::default(),
            world: Default::default(),
            game_time: 0,
            border: Default::default(),
            dimension: world::dimension::overworld(),
            enchantments: Arc::default(),
            gear: HashMap::new(),
            striking: None,
            forceloads: Default::default(),
            seed,
            hives: HashMap::new(),
            poi: Default::default(),
            ground: Vec::new(),
            inhabited: HashMap::new(),
            sniffed: 0,
            freeze: false,
            players: Vec::new(),
            watchers: Vec::new(),
            laps: Default::default(),
            exts: Vec::new(),
            hs: Box::new(HookState {
                hooks: crate::hooks::Hooks::shared_empty(),
                hook_rng: crate::hooks::rng_seed(seed, 0xBB67_AE85_84CA_A73B),
                tally: Vec::new(),
                snap: Vec::new(),
                world: Default::default(),
            }),
            nature: Default::default(),
        }
    }

    /// 换上建好的事件总线。
    pub fn set_hooks(&mut self, hooks: std::sync::Arc<crate::hooks::Hooks>) {
        self.exts = Self::new_exts(&hooks);
        self.poi.set_hooks(&hooks);
        self.hs.hooks = hooks;
    }

    /// 有没有模组给动物加行为。
    pub fn has_exts(&self) -> bool {
        !self.exts.is_empty()
    }

    /// 装着的事件总线。
    pub fn hooks(&self) -> &crate::hooks::Hooks {
        &self.hs.hooks
    }

    /// 每种活着的生物几只，写进 `lv.census`（按 `Kind as usize`）。client 每刻开始时调用。
    pub fn take_census(&mut self, lv: &mut crate::level::Level) {
        count_alive(&self.list, &mut self.hs.snap);
        lv.census.clone_from(&self.hs.snap);
    }

    /// 玩家用刷怪蛋放一只：先触发生物生成事件（原因是刷怪蛋），被取消返回 None（client 不扣刷怪蛋）。
    /// 放出来的不会消失，怪物照样会（原版不调 `setPersistenceRequired`）。cold = 雪地里。
    pub fn spawn_egg(&mut self, v: &dyn View, env: &Env, who: &crate::hooks::Actor, kind: Kind, pos: DVec3, cold: bool) -> Option<u32> {
        self.hs.world = world_of(env, self.dimension);
        let mut ev = crate::hooks::MobSpawn { kind, pos, baby: false, why: crate::hooks::Why::Egg, health: kind.spec().hp, keep: !goes_away(kind), near: Some(who.who()), cancel: false };
        self.fire::<crate::hooks::MobSpawn>(v, &mut ev, true);
        if ev.cancel {
            return None;
        }
        let id = self.spawn(kind, pos, false, cold);
        self.finalize_spawn(id, crate::hooks::Why::Egg, &mut None);
        let hooked = self.hs.hooks.has::<crate::hooks::MobSpawn>();
        if let Some(i) = self.find(id) {
            let m = &mut self.list[i];
            m.set(flag::KEEP, ev.keep);
            if hooked && ev.health != kind.spec().hp {
                m.health = ev.health;
            }
        }
        Some(id)
    }

    /// 触发生物的事件。now = 数量按现在的列表现数（生成事件），否则用这一刻开始时的快照。
    /// 交出的命令放进 out.events（Event::Cmd），由 client 执行（方块命令交给 Edits::run）。
    #[inline]
    fn fire<E: crate::hooks::Event>(&mut self, v: &dyn View, ev: &mut E::Of<'_>, now: bool) {
        if self.hs.hooks.has::<E>() {
            self.fire_slow::<E>(v, ev, now);
        }
    }

    /// fire 的冷路径：没人订阅时调用点只剩一次判断，不内联这一大段。
    #[inline(never)]
    fn fire_slow<E: crate::hooks::Event>(&mut self, v: &dyn View, ev: &mut E::Of<'_>, now: bool) {
        if now {
            count_alive(&self.list, &mut self.hs.tally);
        }
        let census = if now { &self.hs.tally } else { &self.hs.snap };
        // 事件说的那只生物的附件读得到（mod-entity-ai design.md D7）
        let entity = E::mob(ev).and_then(|m| Some((m.id, m.attachments()?)));
        let data = crate::hooks::Sources { entity, ..Default::default() };
        let mut ctx = crate::hooks::Ctx::new(v, self.hs.world, census, self.hs.hook_rng, 1).with_data(data);
        self.hs.hooks.fire::<E>(ev, &mut ctx);
        let (rng, cmds) = ctx.finish();
        self.hs.hook_rng = rng;
        self.out.events.extend(cmds.into_iter().map(Event::Cmd));
    }

    /// 在哪个维度。事件上下文里的也马上换：没有玩家的世界不走 `tick_all` 里抄时间、天气的那一步，生物照样会受伤。
    pub(crate) fn set_dimension(&mut self, dimension: world::Identifier) {
        (self.dimension, self.hs.world.dimension) = (dimension, dimension);
    }

    /// 生物、投射物和 `other` 里的不重号。放东西进来之前调。
    pub fn share_ids(&mut self, other: &Mobs) {
        (self.ids, self.shot_ids) = (other.ids.share(), other.shot_ids.share());
    }

    /// 从存档放回来。
    pub fn restore(&mut self, list: Vec<Mob>) {
        self.skip = true;
        // 存的时候 Tie::Mob 写的是第几只。世界一个接一个读，这一批的编号是连着的
        let base = self.ids.last() + 1;
        for mut m in list {
            if let Some(Tie::Mob(k)) = &mut m.leash {
                *k += base;
            }
            // 同样是第几只 + 1
            if m.on > 0 {
                m.on += base - 1;
            }
            self.add(m);
        }
    }

    fn u64(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }
    /// 0..1
    fn f(&mut self) -> f32 {
        (self.u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// 0..n
    fn n(&mut self, n: u32) -> u32 {
        (self.u64() >> 33) as u32 % n.max(1)
    }
    /// a..=b
    fn between(&mut self, a: u32, b: u32) -> u32 {
        a + self.n(b - a + 1)
    }

    pub(crate) fn add(&mut self, mut m: Mob) -> u32 {
        let id = self.ids.next();
        m.id = id;
        m.enter_world();
        if m.health <= 0.0 {
            m.health = m.max_hp();
        }
        (m.old, m.yaw_o, m.head, m.head_o) = (m.pos, m.yaw, m.yaw, m.yaw);
        m.peck = self.between(30, 630) as u16;
        m.egg = self.between(6000, 12000) as u16;
        m.full = self.n(6000) as u16;
        self.list.push(m);
        id
    }

    /// 原样放进一只（ServerLevel.addFreshEntity，`Cmd::AddMob` 用，mod-interaction-events D11）：只换一个新编号，
    /// 别的数据（计时、朝向）照给的，不动随机数。返回新编号。
    pub(crate) fn add_fresh(&mut self, mut m: Mob) -> u32 {
        let id = self.ids.next();
        m.id = id;
        m.enter_world();
        self.list.push(m);
        id
    }

    /// 放一只。cold = 雪地里（皮毛不一样）。
    pub fn spawn(&mut self, kind: Kind, pos: DVec3, baby: bool, cold: bool) -> u32 {
        let yaw = self.f() * 360.0;
        let variant = match kind.spec().coat {
            Some(pick) => pick(cold, &mut |n| self.n(n)),
            None => self.n(kind.spec().variants as u32) as u8,
        };
        let color = match kind {
            // 原版羊毛的天然颜色
            Kind::Sheep => match (self.f() * 1000.0) as u32 {
                0..50 => 15,
                50..100 => 7,
                100..150 => 8,
                150..180 => 12,
                180..182 => 6,
                _ => 0,
            },
            _ => 14,
        };
        self.add(Mob { kind, variant, color, pos, yaw, age: if baby { -24000 } else { 0 }, ..Mob::default() })
    }

    /// 编号 → 下标。
    pub fn find(&self, id: u32) -> Option<usize> {
        self.list.binary_search_by_key(&id, |m| m.id).ok()
    }

    pub fn get(&self, id: u32) -> Option<&Mob> {
        self.find(id).map(|i| &self.list[i])
    }

    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// 准星指着谁：(下标, 距离)。
    pub fn pick(&self, from: DVec3, dir: DVec3, range: f64, skip: Option<u32>) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        let to = from + dir * range;
        for (i, m) in self.list.iter().enumerate() {
            if !m.alive() || Some(m.id) == skip || m.pos.distance_squared(from) > (range + 3.0) * (range + 3.0) {
                continue;
            }
            let b = m.bbox();
            let Some(z) = b.ray(from, to).map(|k| k * range) else { continue };
            if best.is_none_or(|b| z < b.1) {
                best = Some((i, z));
            }
        }
        best
    }

    /// 打一只。by = 谁打的（0 = 环境），from = 从哪打来的（击退方向），knock = 击退（原版平常 0.4）。
    /// v = 世界（死了以后生物掉落事件的上下文用）。原因按谁打的推，要写明的用 [`Self::hurt_from`]。
    pub fn hurt(&mut self, v: &dyn View, i: usize, damage: f32, by: u32, from: Option<DVec3>, knock: f64) -> bool {
        let cause = match by {
            0 => Cause::Generic,
            _ if is_player(by) => Cause::PlayerAttack,
            _ => self.get(by).map_or(Cause::Generic, |o| Cause::Mob(o.kind)),
        };
        self.hurt_from(v, i, damage, cause, by, from, knock)
    }

    /// `LivingEntity.isInvulnerableTo`：加上身上的附魔挡掉的。
    fn invulnerable(&mut self, i: usize, cause: Cause) -> bool {
        if self.list[i].is_invulnerable_to(cause) {
            return true;
        }
        let worn = self.worn(&self.list[i]);
        !worn.is_empty() && enchantment_helper::immune(&worn, Being::mob(&self.list[i]), &Source::of(cause), &mut || self.f())
    }

    /// 同 [`Self::hurt`]，写明伤害的原因（mod-entity-ai design.md D9）。`by` 那只正拿出来单独算的时候必须用这个。
    #[allow(clippy::too_many_arguments)]
    pub fn hurt_from(&mut self, v: &dyn View, i: usize, damage: f32, cause: Cause, by: u32, from: Option<DVec3>, knock: f64) -> bool {
        let damage = crate::hooks::damage::sane(damage);
        if !self.list[i].alive() || damage <= 0.0 || self.invulnerable(i, cause) {
            return false;
        }
        if let Some(f) = self.list[i].kind.struck() {
            let mut m = self.take_shell(i);
            f(&mut animal::Herd::new(self, &ai::ctx::Dyn(v)), &mut m, by, cause);
            self.list[i] = m;
            return false;
        }
        if self.list[i].is_sleeping() {
            let mut m = self.take_shell(i);
            self.stop_sleeping(v, &mut m);
            self.list[i] = m;
        }
        if !self.class_incoming_at(v, i, cause) {
            return false;
        }
        let hit = self.hurt_taken(v, i, damage, cause, by, from, knock);
        self.class_after_hurt_at(v, i, cause, by);
        hit
    }

    /// [`Self::hurt_from`] 的后一半：真的受这一下。
    #[allow(clippy::too_many_arguments)]
    fn hurt_taken(&mut self, v: &dyn View, i: usize, damage: f32, cause: Cause, by: u32, from: Option<DVec3>, knock: f64) -> bool {
        let (original, mut invul) = (damage, 20);
        let mut damage = damage;
        if self.hs.hooks.has::<crate::hooks::LivingIncomingDamage>() {
            let Some(d) = self.aside(i, |s, m| s.incoming(v, m, cause, original)) else { return false };
            (damage, invul) = d;
        }
        let raw = damage;
        let m = &mut self.list[i];
        let Some((part, full)) = m.part_of(raw, cause) else { return false };
        damage = part;
        damage = if cause.bypasses_armor() { damage } else { m.after_armor(damage) };
        // 虚空不吃抗性提升（bypasses_resistance）
        if !cause.bypasses_resistance() {
            damage = m.resist(damage);
        }
        let worn = self.worn(&self.list[i]);
        if !worn.is_empty() {
            damage = enchantment_helper::after_protection(&worn, Being::mob(&self.list[i]), &Source::of(cause), &mut || self.f(), damage);
        }
        if damage <= 0.0 {
            return false;
        }
        self.list[i].last_hurt = raw;
        if self.hs.hooks.has::<crate::hooks::LivingDamagePre>() {
            damage = self.aside(i, |s, m| s.damage_pre(v, m, cause, original, damage));
        }
        self.strike(v, i, damage, full.then_some(invul), cause, by, from, knock);
        self.class_hurt(v, i, cause, by);
        if is_player(by) {
            self.out.note(Trigger::PlayerHurtEntity, &[self.list[i].id], Some(Hit::player(cause, raw)));
        }
        if damage > 0.0 &&self.hs.hooks.has::<crate::hooks::LivingDamagePost>() {
            self.aside(i, |s, m| s.damage_post(v, m, cause, original, damage));
        }
        true
    }

    fn credit_player(&self, by: u32) -> Option<PlayerCredit> {
        if is_player(by) {
            return Some(PlayerCredit::Online(by));
        }
        if by == 0 {
            return None;
        }
        let wolf = self.get(by).filter(|m| m.kind == Kind::Wolf && m.has(flag::TAME))?;
        // LivingEntity.java:1375–1388 直接记狼主人的 UUID，结算事件时才查他在不在线。
        Some(wolf.owner.map_or(PlayerCredit::Online(PLAYER), PlayerCredit::Owner))
    }

    fn remember_player(people: &[(u32, [i32; 4])], m: &mut Mob, credit: PlayerCredit) {
        let uuid = match credit {
            PlayerCredit::Owner(uuid) => uuid,
            PlayerCredit::Online(who) => {
                let Some(&(_, uuid)) = people.iter().find(|p| p.0 == who) else {
                    m.player_credit = None;
                    m.local_credit = Some((who, 100));
                    return;
                };
                uuid
            }
        };
        m.player_credit = Some((uuid, 100));
        m.local_credit = None;
    }

    fn credited(&self, m: &Mob) -> Option<u32> {
        let (uuid, _) = match m.player_credit {
            Some(c) => c,
            None => return m.local_credit.map(|c| c.0),
        };
        self.people.iter().find(|p| p.1 == uuid).map(|p| p.0)
    }

    /// [`Self::hurt_from`] 的后一半：扣掉算好的伤害，击退、叫声、还手，死了掉东西。
    /// `invul` = 以后无敌几刻；None 是无敌时间里补的差额，不变红、不击退、不叫。
    #[allow(clippy::too_many_arguments)]
    fn strike(&mut self, v: &dyn View, i: usize, damage: f32, invul: Option<u8>, cause: Cause, by: u32, from: Option<DVec3>, knock: f64) {
        let credit = self.credit_player(by);
        let m = &mut self.list[i];
        if let Some(who) = credit {
            Self::remember_player(&self.people, m, who);
        }
        if let Some(n) = invul {
            (m.hurt, m.invul) = (10, n);
        }
        m.health -= damage;
        m.wake();
        m.set(flag::SIT, false);
        m.eat = 0;
        m.remember_hurt(cause, by);
        if by != 0 {
            (m.attacker, m.attacked) = (by, 100);
        }
        // knockback：击退抗性把力气减到 0 就不动
        let left = m.knockback_left();
        let knock = knock * left;
        if let Some(f) = from.filter(|_| invul.is_some() && (left == 1.0 || knock > 0.0)) {
            let d = (m.pos - f).with_y(0.0).normalize_or(DVec3::X);
            // LivingEntity.knockback
            m.vel = DVec3::new(m.vel.x / 2.0 + d.x * knock, if m.on_ground { (m.vel.y / 2.0 + knock).min(0.4) } else { m.vel.y }, m.vel.z / 2.0 + d.z * knock);
            m.on_ground = false;
        }
        let (kind, id, pos, spec, baby) = (m.kind, m.id, m.pos, m.kind.spec(), m.baby());
        let (voice, tone) = (m.voice(), m.tone());
        if is_player(by) && !goes_away(kind) {
            m.set(flag::KEEP, true);
        }
        self.tell_exts(v, |x, h| x.hurt(h, i, by));
        let m = &mut self.list[i];
        if m.health <= 0.0 {
            m.death = 1;
            m.stop();
            let mut m = m.clone();
            let pitch = self.pitch(baby) * tone;
            if invul.is_some() {
                self.out.cry(pos, voice.death, voice.volume, pitch);
            }
            let fate = self.fate(v, &m, by);
            match fate {
                harm::Fate::Die if self.class_killed(v, i, cause, by) => {
                    self.loot(v, &mut m, by, cause);
                    // 死亡动画也不再显示已掉出的装备。
                    if self.list[i].equipped().is_some() {
                        for slot in monster::EquipmentSlot::ALL {
                            if m.item_by_slot(slot).is_none() {
                                self.list[i].set_item_slot(slot, None);
                            }
                        }
                    }
                }
                harm::Fate::Die => {}
                harm::Fate::Quiet => {}
                harm::Fate::Live(h) => (self.list[i].death, self.list[i].health) = (0, h),
            }
            // LivingEntity.die 里的 awardKillScore：死亡事件取消了的不算
            if is_player(by) && fate == harm::Fate::Die {
                self.slain.push((by, id));
                self.out.note(Trigger::PlayerKilledEntity, &[id], Some(Hit::player(cause, damage)));
            }
            return;
        }
        if !kind.wild() {
            // 跑 Goal 的模组类型逃不逃、还不还手由它的 Goal 看 remember_hurt 记下的
        } else if spec.chase > 0.0 && kind != Kind::Cat && by != 0 && !(is_player(by) && owned(&self.people, m, by)) && !baby {
            (m.target, m.grudge) = (by, 400);
        } else {
            m.scare = 100;
            m.stop();
        }
        if is_player(by) {
            self.quarrel(by, id);
        }
        // 成群还手
        if spec.pack && by != 0 {
            let (list, people) = (&mut self.list, &self.people);
            self.grid.near(pos, 16.0, |k| {
                let Some(o) = list.get_mut(k) else { return };
                if o.kind == kind && o.target == 0 && o.alive() && !o.baby() && !(is_player(by) && owned(people, o, by)) && o.id != by && o.pos.distance_squared(pos) < 256.0 {
                    (o.target, o.grudge) = (by, 400);
                    o.wake();
                }
            });
        }
        let pitch = self.pitch(baby) * tone;
        if invul.is_some() {
            self.out.cry(pos, voice.hurt, voice.volume, pitch);
        }
    }

    /// 编号是 `by` 的生物。正在走自己这一刻的，列表里是空壳，看它打人时留下的那份。
    fn striker(&self, by: u32) -> Option<&Mob> {
        self.striking.as_deref().filter(|m| m.id == by).or_else(|| self.get(by))
    }

    /// 打死生物的那一个身上的附魔。`by` 是 0 时没有。
    fn killer(&self, by: u32, cause: Cause) -> Killer {
        let gear = if is_player(by) { self.gear.get(&by) } else { self.striker(by).and_then(Mob::equipped) };
        let attacker = if is_player(by) { Some(Being::some_player()) } else { self.striker(by).map(Being::mob) };
        // 箭、炸药、药水碰死的，直接碰到它的不是人
        let thrown = matches!(cause, Cause::Typed(t) if t.ty.id == "minecraft:indirect_magic");
        let direct = !cause.is_projectile() && !cause.is_explosion() && !thrown && cause != Cause::Magic;
        let by = Source { cause, attacker, direct: attacker.filter(|_| direct) };
        let Some(gear) = gear.filter(|g| !self.enchantments.is_empty() && g.iter().flatten().any(|s| !s.comps().is_empty())) else {
            return Killer { by, worn: Vec::new(), weapon: Vec::new() };
        };
        let weapon = gear[0].as_ref().filter(|_| direct).map_or_else(Vec::new, |s| crate::enchantment::read(s, crate::enchantment::ENCHANTMENTS));
        Killer { by, worn: enchantment_helper::worn(gear, &self.enchantments), weapon }
    }

    /// 装备上起作用的附魔。
    pub fn worn(&self, m: &Mob) -> Vec<Held> {
        m.equipped().map_or_else(Vec::new, |g| enchantment_helper::worn(g, &self.enchantments))
    }

    /// 主手那件上的附魔；`matching` = 只要在主手起作用的。
    pub fn weapon(&self, m: &Mob, matching: bool) -> Vec<Held> {
        let Some(s) = m.equipped().and_then(|g| g[0].as_ref()) else { return Vec::new() };
        let of = if matching { enchantment_helper::in_slot } else { enchantment_helper::on_item };
        of(s, &self.enchantments, EquipmentSlot::MainHand)
    }

    /// 受伤自带的一下之外再推一下，见 [`Mob::pushed`]。
    pub fn push_back(&mut self, i: usize, power: f64, dir: DVec3, grounded: bool) {
        self.list[i].pushed(power, dir, grounded);
    }

    /// 附魔打中以后的事落在 `id` 那只身上；`owner` 是附魔的主人。
    pub fn suffer(&mut self, v: &dyn View, id: u32, after: &After, owner: &Owner) {
        let Some(i) = self.find(id) else { return };
        match *after {
            After::Hurt { damage, ty } => {
                let (cause, from) = owner.cause(ty);
                self.hurt_from(v, i, damage, cause, owner.id, from, 0.4);
            }
            After::Give(e) => self.give_effect(v, id, e),
            _ => {
                let (all, mut seed) = (self.enchantments.clone(), self.u64());
                self.list[i].mark(after, &all, &mut || crate::level::roll_float(&mut seed));
            }
        }
    }

    /// 同 [`Self::suffer`]，那一只正拿出来单独算。
    fn suffer_held(&mut self, v: &dyn View, m: &mut Mob, after: &After, owner: &Owner) {
        match *after {
            After::Hurt { damage, ty } => {
                let ((cause, from), health, grounded) = (owner.cause(ty), m.health, m.on_ground);
                self.wound_by(v, m, cause, damage, owner.id);
                if m.health < health {
                    if let Some(from) = from {
                        m.pushed(0.4, m.pos - from, grounded);
                    }
                }
            }
            After::Give(e) => self.add_effect(v, m, e),
            _ => {
                let (all, mut seed) = (self.enchantments.clone(), self.u64());
                m.mark(after, &all, &mut || crate::level::roll_float(&mut seed));
            }
        }
    }

    /// 装备上踩方块、每刻的附魔（[`crate::enchantment_ground`]）。
    fn ground_part(&mut self, w: &Land<impl View>, m: &mut Mob) {
        let Some(e) = m.ext.as_mut() else { return };
        if e.ground.idle() && e.gear.iter().all(Option::is_none) {
            return e.ground.stay(m.pos, m.on_ground);
        }
        let (mut ground, held) = (std::mem::take(&mut e.ground), std::mem::take(&mut e.held));
        let gear = e.gear.clone();
        let mut this = Being::mob(m);
        if !held.is_empty() {
            (this.riding, this.below) = (m.ride.is_some() || m.on != 0, Some(w.0.block((m.pos - DVec3::Y * 0.500_001).floor().as_ivec3())));
        }
        let did = ground.step(&gear, &held, m.alive(), m.pos, m.on_ground, this, &mut || self.f());
        let e = m.ext_mut();
        (e.ground, e.held) = (ground, held);
        let me = Owner { by: By::Mob(m.kind), id: m.id, pos: m.pos };
        for d in did {
            match d {
                Did::Add(a, x) => m.add_modifier(a, x, false),
                Did::Remove(a, id) => _ = m.remove_modifier(a, id),
                Did::Disk(d, level) => {
                    let at = m.pos;
                    self.out.edits.push(Box::new(move |e| d.apply(level, e, at)));
                }
                Did::Sound(name, volume, pitch) => self.out.events.push(Event::Sound { pos: m.pos, name, volume, pitch }),
                Did::Sparks(s) => {
                    let cmd = s.cmd(m.pos, [m.width(), m.height()], m.vel, &mut || self.f());
                    self.out.events.push(Event::Particles(cmd));
                }
                Did::After(after) => self.suffer_held(w.0, m, &after, &me),
            }
        }
    }

    /// [`Self::attack_knockback`] 有没有可能不是 0。
    pub fn pushes_more(&self, m: &Mob) -> bool {
        m.modified(ATTACK_KNOCKBACK) || !self.weapon(m, false).is_empty()
    }

    /// `LivingEntity.getKnockback`：`m` 手里的击退、`attack_knockback` 属性多推多少。
    pub fn attack_knockback(&mut self, m: &Mob, this: Being) -> f64 {
        let own = if m.modified(ATTACK_KNOCKBACK) { m.attribute_value(ATTACK_KNOCKBACK) as f32 } else { 0.0 };
        let weapon = self.weapon(m, false);
        if weapon.is_empty() {
            return own as f64 / 2.0;
        }
        let src = Source::melee(Cause::Mob(m.kind), Being::mob(m));
        enchantment_helper::change(&weapon, Value::Knockback, this, &src, &mut || self.f(), own) as f64 / 2.0
    }

    /// `m` 打伤了第 `j` 只，照它朝的方向多推一下（`causeExtraKnockback`）；`grounded` = 挨打之前在不在地上。
    pub(crate) fn extra_push(&mut self, m: &mut Mob, j: usize, grounded: bool) {
        let power = self.attack_knockback(m, Being::mob(&self.list[j]));
        if power > 0.0 {
            self.list[j].pushed(power, m.facing(), grounded);
            m.recoil();
        }
    }

    /// 正拿出来单独算的 `m` 打伤了第 `j` 只以后（`Mob.doHurtTarget` 的后一半）。
    pub(crate) fn after_bite(&mut self, v: &dyn View, m: &mut Mob, j: usize) {
        let (worn, weapon) = (self.worn(&self.list[j]), self.weapon(m, true));
        if worn.is_empty() && weapon.is_empty() {
            return;
        }
        let (o, src) = (&self.list[j], Source::melee(Cause::Mob(m.kind), Being::mob(m)));
        let (this, id) = (Being::mob(o), o.id);
        let owner = |m: &Mob| Owner { by: By::Mob(m.kind), id: m.id, pos: m.pos };
        let (hurt, biter) = (owner(o), owner(m));
        for f in enchantment_helper::post_attack(&worn, &weapon, this, &src, &mut || self.f()) {
            let owner = if f.owner == Target::Victim { hurt } else { biter };
            let on_victim = if matches!(f.after, After::Wear(..)) { f.owner == Target::Victim } else { f.who == Target::Victim };
            if on_victim { self.suffer(v, id, &f.after, &owner) } else { self.suffer_held(v, m, &f.after, &owner) }
        }
    }

    /// 中弹：不管刚才有没有挨过打，挨完无敌时间照旧。
    pub fn shoot(&mut self, v: &dyn View, i: usize, damage: f32, from: DVec3) -> bool {
        let old = std::mem::take(&mut self.list[i].invul);
        let hit = self.hurt(v, i, damage, PLAYER, Some(from), 0.4);
        if let Some(m) = self.list.get_mut(i) {
            m.invul = old;
        }
        hit
    }

    /// `getVoicePitch`
    pub(super) fn voice_pitch(&mut self, m: &Mob) -> f32 {
        self.pitch(m.baby()) * m.tone()
    }

    pub(crate) fn pitch(&mut self, baby: bool) -> f32 {
        let (a, b) = (self.f(), self.f());
        (a - b) * 0.2 + if baby { 1.5 } else { 1.0 }
    }

    /// 死了掉什么：战利品表，再照规则 loot.json 加减（所有对上的规则都算）。
    fn loot(&mut self, v: &dyn View, m: &mut Mob, by: u32, cause: Cause) {
        // 规则 `mob_drops` 关着：什么都不掉，掉落事件也不发（`LivingEntity.shouldDropLoot`）
        if !self.world.drops {
            return;
        }
        let from = self.out.events.len();
        let killer = self.killer(by, cause);
        self.loot_table(m, by, &killer);
        // 掉落表以后（`dropAllDeathLoot`）
        self.drop_gear(m, &killer);
        self.drop_xp(v, m, &killer);
        // 生物掉落事件：先把这只掉的东西收成列表，触发，再按列表掉出
        if self.hs.hooks.has::<crate::hooks::MobDrops>() {
            let mut drops = Vec::new();
            let mut i = from;
            while i < self.out.events.len() {
                if matches!(self.out.events[i], Event::Throw { .. }) {
                    if let Event::Throw { stack, .. } = self.out.events.remove(i) {
                        drops.push(stack);
                    }
                } else {
                    i += 1;
                }
            }
            // 还没走过刻就打死的，不知道人在哪
            let near = is_player(by).then(|| self.player(by).map_or(crate::hooks::Who { pos: DVec3::ZERO, held: None, off: None, worn: [None; 4] }, who_of));
            let mut ev = crate::hooks::MobDrops { kind: m.kind, baby: m.baby(), pos: m.pos, by_player: is_player(by), near, mob: crate::hooks::MobSnap(std::sync::Arc::new(m.clone())), drops };
            self.fire::<crate::hooks::MobDrops>(v, &mut ev, false);
            for stack in ev.drops {
                self.out.events.push(Event::Throw { pos: m.pos + DVec3::Y * 0.3, vel: DVec3::new(0.0, 0.2, 0.0), stack });
            }
        }
    }

    /// `LivingEntity.dropExperience`；规则 `mob_drops` 由 [`Self::loot`] 看过了。
    fn drop_xp(&mut self, v: &dyn View, m: &Mob, killer: &Killer) {
        let credit = m.player_credit.is_some() || m.local_credit.is_some();
        // 怪物小的也给（`Monster.shouldDropExperience`）
        if !credit || m.baby() && !monster(m.kind) {
            return;
        }
        let original = self.xp_reward(m, killer);
        let mut ev = crate::hooks::LivingExperienceDrop { entity: crate::hooks::Living::Mob(m), attacking_player: self.credited(m), original, amount: original, cancel: false };
        self.fire::<crate::hooks::LivingExperienceDrop>(v, &mut ev, false);
        if !ev.cancel && ev.amount > 0 {
            self.out.events.push(Event::Xp { pos: m.pos, amount: ev.amount });
        }
    }

    /// `LivingEntity.getExperienceReward`
    fn xp_reward(&mut self, m: &Mob, killer: &Killer) -> i32 {
        use types::MobCategory;
        let animal = |s: &mut Self| 1 + s.n(3) as i32;
        let base = match types::get(m.kind).map(|t| (t.builder.experience, t.builder.category)) {
            Some((Some(points), _)) => self.with_gear_xp(m, points(m)),
            Some((None, MobCategory::Monster)) => self.with_gear_xp(m, 5),
            Some((None, MobCategory::Ambient | MobCategory::Misc)) => 0,
            _ => animal(self),
        };
        // `EnchantmentHelper.processMobExperience`
        if killer.worn.iter().any(|h| h.enchantment.works.has(Value::MobExperience)) {
            enchantment_helper::mob_experience(&killer.worn, Being::mob(m), &mut || self.f(), base)
        } else {
            base
        }
    }

    /// `Mob.getBaseExperienceReward`
    fn with_gear_xp(&mut self, m: &Mob, points: i32) -> i32 {
        if points <= 0 || m.equipped().is_none() {
            return points;
        }
        let worn = m.gear().iter().zip(m.drop_chances().0).filter(|(s, chance)| s.is_some() && *chance <= 1.0).count();
        (0..worn).fold(points, |n, _| n.saturating_add(1 + self.n(3) as i32))
    }

    fn loot_table(&mut self, m: &Mob, by: u32, killer: &Killer) {
        for (on, n) in [(m.leash.is_some(), "lead"), (m.has(flag::SADDLE), "saddle")] {
            self.out.drop(m.pos + DVec3::Y * 0.3, n, on as u32);
        }
        // 怪物小的也掉（`Monster.shouldDropLoot`）
        if m.baby() && !monster(m.kind) {
            return;
        }
        // 模组类型按 jar 里的 entities/ 表掉；登记了不掉的不掉（mod-recipes-loot design.md D7）
        if !m.kind.is_builtin() {
            if let Some(t) = types::get(m.kind).filter(|t| t.builder.class.drop_loot.now()) {
                let path = t.builder.class.wild.and_then(|w| w.loot).map_or(t.id.path(), |f| f(m));
                self.jar_loot(m, format!("{}:entities/{path}", t.id.namespace()), None, by, killer);
            }
            return;
        }
        let from = self.out.events.len();
        self.builtin_loot(m, killer);
        // 全局修改器（mod-recipes-loot design.md D8）
        if crate::rules::rules().has_loot_modifiers() {
            let base = self.out.events.split_off(from);
            let (thrown, rest): (Vec<_>, Vec<_>) = base.into_iter().partition(|e| matches!(e, Event::Throw { .. }));
            self.out.events.extend(rest);
            let base = thrown.into_iter().filter_map(|e| if let Event::Throw { stack, .. } = e { Some(stack) } else { None }).collect();
            self.jar_loot(m, format!("minecraft:entities/{}", m.kind.spec().name), Some(base), by, killer);
        }
    }

    /// 掷 jar 里的表 `id`（`base` 是原有生物已经掷出来的），过全局修改器，掉出来。
    fn jar_loot(&mut self, m: &Mob, id: String, base: Option<Vec<Stack>>, by: u32, killer: &Killer) {
        use crate::loot::{Deaths, Seen};
        // 主手那件上的附魔
        let hand = |g: Option<&[crate::item::Slot; 6]>| g.and_then(|g| g[0].clone()).filter(|s| !s.comps().is_empty()).map_or_else(Vec::new, |s| crate::enchantment::read(&s, crate::enchantment::ENCHANTMENTS));
        let seen = |m: &Mob| Seen { id: types::get(m.kind).map_or_else(|| format!("minecraft:{}", m.kind.spec().name), |t| t.id.to_string()), baby: m.baby(), fire: m.on_fire(), size: m.cube_size().map(i64::from), weapon: hand(m.equipped()) };
        let attacker = if is_player(by) { Some(Seen { weapon: hand(self.gear.get(&by)), ..Seen::player() }) } else { self.striker(by).map(seen) };
        // 直接碰到它的不是人的（箭、药水），没有手
        let direct = attacker.clone().map(|a| Seen { weapon: killer.weapon.clone(), ..a });
        let deaths = Deaths { this: Some(seen(m)), direct, attacker, levels: killer.levels(), enchantments: Some(self.enchantments.clone()) };
        // `lastHurtByPlayerMemoryTime`：刚被玩家打过的，摔死、烧死也算玩家打死的（条件 `killed_by_player`）
        let credit = m.player_credit.is_some() || m.local_credit.is_some();
        let list = crate::rules::rules().mob_loot(id, base, credit, deaths, &mut || self.f() as f64);
        for stack in list {
            self.out.events.push(Event::Throw { pos: m.pos + DVec3::Y * 0.3, vel: DVec3::new(0.0, 0.2, 0.0), stack });
        }
    }

    fn builtin_loot(&mut self, m: &Mob, killer: &Killer) {
        let pos = m.pos + DVec3::Y * 0.3;
        // 表里的 `furnace_smelt`：着着火死的、用 `smelts_loot` 里的附魔打死的掉熟的
        let hot = m.on_fire() || killer.weapon.iter().any(|(id, _)| self.enchantments.has_tag("minecraft:smelts_loot", id));
        // `enchanted_count_increase`：抢夺每级加 0～1，合起来四舍五入
        let looting = killer.levels().iter().find(|l| l.0 == "minecraft:looting").map_or(0, |l| l.1);
        let mut give = |n: &str, a: u32, b: u32| {
            let k = self.between(a, b);
            let more = if looting > 0 { (looting as f32 * self.f() + 0.5) as u32 } else { 0 };
            self.out.drop(pos, n, k + more);
        };
        match m.kind {
            Kind::Cow => {
                give("leather", 0, 2);
                give(if hot { "cooked_beef" } else { "beef" }, 1, 3);
            }
            Kind::Pig => give(if hot { "cooked_porkchop" } else { "porkchop" }, 1, 3),
            Kind::Sheep => {
                give(if hot { "cooked_mutton" } else { "mutton" }, 1, 2);
                // 羊毛的表里没有抢夺
                if !m.has(flag::SHEARED) {
                    let k = self.between(1, 1);
                    self.out.drop(pos, &format!("{}_wool", DYES[m.color as usize & 15]), k);
                }
            }
            Kind::Chicken => {
                give("feather", 0, 2);
                give(if hot { "cooked_chicken" } else { "chicken" }, 1, 1);
            }
            // 别的不掉；模组类型在上面就返回了
            _ => {}
        }
    }

    /// 骑着的时候每刻告诉它往哪走。返回 false = 骑不了了。rod = 拿着胡萝卜钓竿（猪只听这个的）。
    pub fn steer(&mut self, id: u32, yaw: f32, side: f32, forward: f32, jump: f32, rod: bool) -> bool {
        let Some(i) = self.find(id).filter(|&i| self.list[i].alive()) else { return false };
        let m = &mut self.list[i];
        if m.kind == Kind::Pig {
            if !m.has(flag::SADDLE) {
                return false;
            }
            if rod {
                (m.yaw, m.head, m.act) = (yaw, yaw, Act::Idle);
                m.stop();
                m.ride = Some([0.0, 1.0, 0.0]);
            }
            return true;
        }
        // AbstractHorse：侧着走一半速度，后退四分之一
        m.ride = Some([side * 0.5, if forward < 0.0 { forward * 0.25 } else { forward }, jump]);
        (m.yaw, m.head, m.eat) = (yaw, yaw, 0);
        m.act = Act::Idle;
        m.stop();
        true
    }

    /// 右键胡萝卜钓竿：让猪快跑一阵（ItemBasedSteering.boost）。已经在跑就不行。
    pub fn spur(&mut self, id: u32) -> bool {
        let total = self.n(841) as u16 + 140;
        match self.find(id).map(|i| &mut self.list[i]) {
            Some(m) if m.kind == Kind::Pig && m.spur.1 == 0 => {
                m.spur = (0, total);
                true
            }
            _ => false,
        }
    }

    /// `kind`、`hatch` 见 [`Shot`]。
    fn launch(&mut self, pos: DVec3, vel: DVec3, item: BlockId, kind: Kind, hatch: bool) {
        self.shots.push(Shot { id: self.shot_ids.next(), pos, old: pos, vel, item, kind, hatch, age: 0, arrow: None });
    }

    /// 扔一个蛋（`Spec::egg` 是它的那一种的；装着农夫琐事2 时鸡蛋只有摆在干草块上才孵得出来，见 tick_shots）。
    pub fn throw_egg(&mut self, name: &str, eye: DVec3, dir: DVec3) -> bool {
        let Some(kind) = Kind::all().find(|k| k.spec().egg == Some(name)) else { return false };
        let Some(item) = reg().item(name) else { return false };
        let mut g = || (self.f() - self.f()) as f64 * 0.017_227_5;
        let vel = (dir.normalize_or_zero() + DVec3::new(g(), g(), g())) * 1.5;
        let pos = eye - DVec3::Y * 0.1;
        self.launch(pos, vel, item, kind, true);
        let pitch = 0.4 / (self.f() * 0.4 + 0.8);
        self.out.cry(pos, "entity.egg.throw", 0.5, pitch);
        true
    }

    /// 能不能把玩家当目标（`LivingEntity.canAttack`）：要是生存模式，而且难度不是和平。
    pub(crate) fn can_hit(&self, env: &Env) -> bool {
        env.prey && self.world.difficulty != crate::gamerules::Difficulty::Peaceful
    }

    /// 只有一个玩家时走一刻（[`Self::tick_all`]）。
    pub fn tick(&mut self, v: &impl View, env: &Env) {
        self.tick_all(v, std::slice::from_ref(env));
    }

    /// 是不是玩家 `who` 驯服的（`TamableAnimal.isOwnedBy`）。
    pub fn owned_by(&self, m: &Mob, who: u32) -> bool {
        owned(&self.people, m, who)
    }

    /// 玩家 `who` 和 `foe` 打起来了：他的狗帮忙（`OwnerHurtTargetGoal`、`OwnerHurtByTargetGoal`）。
    pub fn quarrel(&mut self, who: u32, foe: u32) {
        match self.foes.iter_mut().find(|f| f.0 == who) {
            Some(f) => (f.1, f.2) = (foe, self.tick),
            None => self.foes.push((who, foe, self.tick)),
        }
    }

    /// 生物 `id` 近身打伤了玩家 `who`（全挡住的不算）：狗来帮主人，蜜蜂丢了刺。
    pub fn landed(&mut self, who: u32, id: u32) {
        self.quarrel(who, id);
        if let Some(i) = self.find(id).filter(|&i| self.list[i].kind == Kind::Bee) {
            let m = &mut self.list[i];
            m.lose_sting();
            let at = m.pos;
            self.out.cry(at, "entity.bee.sting", 1.0, 1.0);
        }
    }

    /// 玩家走了：编号会给下一个进来的人用，别把旧账算到他头上。
    pub fn forget(&mut self, who: u32) {
        self.gear.remove(&who);
        for shot in &mut self.shots {
            if let Some(a) = &mut shot.arrow && a.owner == who {
                a.owner = 0;
            }
        }
        self.foes.retain(|f| f.0 != who && f.1 != who);
        self.slain.retain(|s| s.0 != who);
        // 走不到的、停着的生物不会自己发现他走了
        for m in &mut self.list {
            m.forget_player(who);
        }
    }

    /// 编号是 id 的玩家这一刻的样子。
    fn player(&self, id: u32) -> Option<&Env> {
        self.players.iter().find(|p| p.who == id)
    }

    /// 离最近的玩家的距离的平方。
    fn reach2(&self, pos: DVec3) -> f64 {
        self.players.iter().map(|p| p.pos.distance_squared(pos)).fold(f64::INFINITY, f64::min)
    }

    /// 怕人的、主动打人的看哪个玩家：打得着的里最近的（NO_CREATIVE_OR_SPECTATOR）。None = 就看它正理的那个。
    fn rival(&self, m: &Mob) -> Option<Env> {
        if self.players.len() < 2 || is_player(m.target) {
            return None;
        }
        nearest(&self.players, m.pos, |p| p.prey && p.seen).copied()
    }

    /// 世界里有这些玩家时走一刻（multi-player-sim）。做了什么写在 self.out 里，调用方取走。一个玩家都没有时什么都不走。
    pub fn tick_all(&mut self, v: &impl View, players: &[Env]) {
        self.players.clear();
        self.players.extend_from_slice(players);
        self.laps.clear();
        if players.is_empty() {
            return self.skip_tick();
        }
        self.tick_near(v, players);
    }

    /// 没有玩家、有 `/forceload` 的区块的世界走一刻：只有那些区块里的走，不生成、不放动物、不因为离玩家远而消失
    /// （`Mob.checkDespawn` 找不到最近的玩家就不管）。`world` 只用它的时间、天气、半径。
    pub fn tick_forced(&mut self, v: &impl View, world: &Env) {
        self.players.clear();
        self.laps.clear();
        // 离哪都远、谁也看不见的一个人：每只生物的 AI 总要理着一个
        let far = DVec3::new(1.0e9, 0.0, 1.0e9);
        let nobody = Env { who: 0, pos: far, eye: far, bbox: Aabb { min: far, max: far }, seen: false, prey: false, sneaking: false, held: None, off: None, worn: [None; 4], aim: None, ..*world };
        self.tick_near(v, &[nobody]);
    }

    /// `players` 不空。`self.players` 空着时里面那个是假的（[`Self::tick_forced`]）。
    fn tick_near(&mut self, v: &impl View, players: &[Env]) {
        // 时间、天气、半径每个玩家的都一样
        let world = &players[0];
        self.hs.world = world_of(world, self.dimension);
        if self.freeze {
            return self.skip_tick();
        }
        let mut laps = std::mem::take(&mut self.laps);
        let radius = (world.radius.min(RANGE) * 16) as f64;
        profile::lap!(laps, "mobs: prepare", self.prepare(v, players));
        profile::lap!(laps, "mobs: think and move", self.tick_each(v, players, radius));
        profile::lap!(laps, "mobs: rest", self.wrap_up(v, players, radius));
        // 用完才清：交来不止一次的（测试里世界和生物各交一次）都看得到
        self.shape_changes.clear();
        self.laps = laps;
    }

    /// 这一刻不走：交来的格子没有谁看，下一刻起先不记（`Level::watch_shapes`）。
    fn skip_tick(&mut self) {
        if self.minds {
            // 正走着路的，再走起来时重新找：这段时间变了哪些格子没人记
            self.list.iter_mut().for_each(Mob::recompute_later);
        }
        self.shape_changes.clear();
        self.minds = false;
    }

    /// 每只生物走之前：生成、网格、模组的。
    fn prepare(&mut self, v: &impl View, players: &[Env]) {
        self.tick += 1;
        self.finder.budget = path::BUDGET;
        self.finder.brain_budget = path::BRAIN_BUDGET;
        self.minds = false;
        if !self.players.is_empty() {
            self.inhabit(v, players);
            self.populate(v, players);
        }
        self.grid.build(&self.list);
        self.tell_exts(v, |x, h| x.level_tick(h));
    }

    /// 一只一只地想和走。
    fn tick_each(&mut self, v: &impl View, players: &[Env], radius: f64) {
        let w = Land(v);
        for i in 0..self.list.len() {
            if self.check_despawn(i) {
                self.list[i].death = GONE;
                continue;
            }
            let m = &mut self.list[i];
            let d2 = flat2(players, m.pos);
            let watched = self.watchers.iter().any(|p| flat(*p, m.pos) <= radius * radius);
            if d2 > radius * radius && !watched && !kept(&self.forceloads, m.pos) || !w.column_loaded(m.pos.x.floor() as i32, m.pos.z.floor() as i32) {
                // 冻住；这期间路上的方块变了没人告诉它，走起来重新找路
                m.recompute_later();
                m.still = true;
                (m.old, m.yaw_o, m.head_o, m.pitch_o, m.stride_o) = (m.pos, m.yaw, m.head, m.pitch, m.stride);
                // 牵着的人一下子走远了：绳子断在原地
                if matches!(m.leash, Some(Tie::Hand(_))) {
                    m.leash = None;
                    let p = m.pos;
                    self.out.drop(p, "lead", 1);
                }
                continue;
            }
            // 在打的那个玩家不在了
            if is_player(m.target) && !players.iter().any(|p| p.who == m.target) {
                m.target = 0;
            }
            // 拿出来单独算，原处留个“死的”空壳，别的照样能查
            // 这一刻里它可能咬死另一只。空壳也要认得狼的主人，攻击者的经验附魔保留到这一步结束。
            let mut shell = Mob { id: m.id, death: 1, pos: m.pos, kind: m.kind, owner: m.owner, flags: m.flags & flag::TAME, ..Mob::default() };
            if let Some(gear) = m
                .equipped()
                .filter(|g| g.iter().flatten().any(|s| !s.comps().is_empty()))
            {
                shell.ext.get_or_insert_with(Default::default).gear.clone_from(gear);
            }
            let mut m = std::mem::replace(m, shell);
            self.tick_one(&w, focus(players, &self.people, &m), &mut m, d2);
            self.list[i] = m;
        }
    }

    /// 都走完以后：牵着的、箭、蜂巢，走远的、死了的拿掉。
    fn wrap_up(&mut self, v: &impl View, players: &[Env], radius: f64) {
        let w = Land(v);
        self.follow();
        self.tick_shots(&w);
        self.tick_hives(&w, players, radius);
        let far = radius + 40.0;
        let (watchers, forced) = (std::mem::take(&mut self.watchers), std::mem::take(&mut self.forceloads));
        let near = |at: DVec3| flat2(players, at) < far * far || watchers.iter().any(|p| flat(*p, at) < far * far);
        let alone = self.players.is_empty();
        let gone = |m: &Mob| !alone && !persists(m) && !near(m.pos) && !kept(&forced, m.pos);
        for i in 0..self.list.len() {
            if self.list[i].kind == Kind::Bee && gone(&self.list[i]) {
                let m = self.list[i].clone();
                self.send_home(&m);
            }
        }
        // 掉出世界：活的每刻受 4 点（LivingEntity.onBelowWorld）
        let void = w.height().void();
        for i in 0..self.list.len() {
            let m = &mut self.list[i];
            if m.pos.y >= void || !m.alive() || (alone && !kept(&forced, m.pos)) || !w.column_loaded(m.pos.x.floor() as i32, m.pos.z.floor() as i32) {
                continue;
            }
            self.hurt_from(v, i, 4.0, Cause::Void, 0, None, 0.0);
        }
        // 和平难度：怪物分类的生物当刻消失（`Mob.checkDespawn`）
        let peaceful = self.world.difficulty == crate::gamerules::Difficulty::Peaceful;
        self.list.retain(|m| m.death < GONE && !gone(m) && !(peaceful && monster(m.kind) && (!alone || kept(&forced, m.pos))));
        self.forceloads = forced;
    }

    /// env = 它理的那个玩家，d2 = 离最近的玩家多远。
    fn tick_one(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, d2: f64) {
        // 乘客和远处低频思考的动物也要每刻扣一次。
        fn decay<T>(credit: &mut Option<(T, u16)>) {
            if let Some((_, left)) = credit {
                *left = left.saturating_sub(1);
                if *left == 0 {
                    *credit = None;
                }
            }
        }
        decay(&mut m.player_credit);
        decay(&mut m.local_credit);
        m.remember();
        let led = m.led.take();
        if let Some(from) = led {
            m.old = from;
        }
        m.still = false;
        m.gear_attributes(&self.enchantments);
        self.ground_part(w, m);
        m.hurt = m.hurt.saturating_sub(1);
        m.invul = m.invul.saturating_sub(1);
        m.glow = m.glow.saturating_sub(1);
        m.cooldown = m.cooldown.saturating_sub(1);
        m.chew = m.chew.saturating_sub(1);
        if m.alive() && m.fire > 0 {
            self.burn(w, m);
        }
        if m.alive() && types::get(m.kind).is_some_and(|t| t.builder.class.sensitive_to_water) && self.wet_or_rained(w, m) {
            self.wound(w.0, m, Cause::Drown, 1.0);
        }
        if m.alive() && !m.effects.is_empty() {
            self.tick_effects(w.0, m);
        }
        let turn = self.tick + m.id as u64;
        if m.death > 0 {
            m.death += 1;
            if m.death == GONE {
                self.class_removed(w, env, m);
                if m.effects.iter().any(|x| matches!(x.effect, crate::vitals::Effect::Mod(_))) {
                    let who = crate::effect::Removed { id: m.id, pos: m.pos, bbox: m.bbox(), player: false };
                    let effects: Vec<_> = m.effects.drain(..).map(|x| (x.effect, x.amplifier)).collect();
                    self.out.edits.push(Box::new(move |e| e.mob_removed(&who, &effects)));
                }
                // LivingEntity.makePoofParticles：左右各一个身宽、整个身高里冒白烟，客户端在这个范围里均匀地放
                let (w, h) = (m.width(), m.height());
                self.out.events.push(Event::Puff { kind: "poof", pos: m.pos + DVec3::Y * h * 0.5, spread: DVec3::new(w, h * 0.5, w), count: 20 });
            }
        } else {
            // 近的每刻想，远的少想
            let every = if d2 < 1024.0 {
                1
            } else if d2 < 4096.0 {
                2
            } else {
                8
            };
            if turn % every == 0 && m.on == 0 {
                if m.kind.wild() {
                    self.think(w, env, m, every as u16);
                }
            }
            // 跑 Goal 的模组类型每刻都想，和原版一样（mod-entity-ai design.md D2）
            if m.on == 0 && !m.kind.wild() {
                self.ai_step(w, env, m, d2);
            }
            if m.kind.spec().egg.is_some() {
                self.bird(w, m);
            }
            self.tell_exts(w.0, |x, h| x.tick(h, m));
        }
        if m.on != 0 {
            return; // 见 follow
        }
        self.pull(w, m);
        if led.is_some() {
            self.led_tick(w, m);
        } else if m.has(flag::NO_AI) && m.ride.is_none() {
            // LivingEntity.aiStep：不是 isEffectiveAi 就不 travel，只和别的互相挤
            self.jostle(m, false);
            self.inside_without_walk(w, m);
        } else if m.kind == Kind::Bee || m.has(flag::FLY) {
            self.fly(w, m);
            self.inside_without_walk(w, m);
        } else {
            self.walk(w, m, false);
        }
        self.step_on_magma(w, m);
        if !m.kind.wild() {
            self.class_ai_step(w, env, m);
        }
        if turn % 10 == 0 {
            self.hazards(w, m);
        }
        let yaw = m.follow_head();
        // 头上摞着别的生物的不转（`notCarryingMobPassengers`）
        if yaw != m.yaw && !self.list.iter().any(|o| o.on == m.id) {
            m.yaw = yaw;
        }
        let d = m.legs();
        m.moved += d * 0.6;
        if m.moved > m.next_step && m.on_ground {
            m.next_step = m.moved.floor() + 1.0;
            if d2 < 400.0 {
                let volume = types::get(m.kind).map_or(0.15, |t| t.builder.class.step_volume);
                self.out.cry(m.pos, m.kind.spec().voice.step, volume, 1.0);
            }
        }
    }

    /// 扇翅膀、啄地、下蛋。
    fn bird(&mut self, w: &Land<impl View>, m: &mut Mob) {
        m.wings();
        if !m.on_ground && m.vel.y < 0.0 {
            m.vel.y *= 0.6;
        }
        if (!m.on_ground || m.goal.is_some() || m.target != 0) && m.peck <= 61 {
            m.peck = 80;
        }
        m.peck -= 1;
        if m.peck == 0 {
            m.peck = self.between(30, 630) as u16;
        }
        if self.ask(w.0, |x, h| x.lay(h, m).then_some(())).is_none() && !m.baby() {
            m.egg -= 1;
            if m.egg == 0 {
                m.egg = self.between(6000, 12000) as u16;
                // 模组的鸟（雉鸡、火鸡）野生的到处下蛋会堆一地掉落物：只有养着的才真掉。鸡照原版（Chicken.aiStep），都掉
                if m.has(flag::KEEP) || m.kind == Kind::Chicken {
                    let pitch = if m.kind == Kind::Chicken { (self.f() - self.f()) * 0.2 + 1.0 } else { 1.0 };
                    self.out.cry(m.pos, "entity.chicken.egg", 1.0, pitch);
                    self.out.drop(m.pos, m.kind.spec().egg.unwrap(), 1);
                }
            }
        }
    }

    /// 岩浆、火、仙人掌。
    fn hazards(&mut self, w: &Land<impl View>, m: &mut Mob) {
        let c = m.cell();
        let id = w.block(c.x, c.y, c.z);
        if id == world::AIR {
            return;
        }
        let r = reg();
        // 点着多久：岩浆 15 秒（`Entity.lavaIgnite`），火 8 秒（`BaseFireBlock.entityInside`）
        // 炼药锅里的岩浆一样烫（`LavaCauldronBlock.entityInside`）
        let (cause, damage) = if r.state(id).lava() || in_cauldron(id, c, &m.bbox()) == Some(Cauldron::Lava) {
            m.ignite(300);
            (Cause::Lava, 4.0)
        } else {
            match r.block(id).name {
                "fire" => {
                    m.ignite(160);
                    (Cause::InFire, 1.0)
                }
                "cactus" => (Cause::Cactus, 1.0),
                _ => return,
            }
        };
        self.wound(w.0, m, cause, damage);
    }

    /// 环境伤害（m 正拿在手里，不在数组里）。
    pub(crate) fn wound(&mut self, v: &dyn View, m: &mut Mob, cause: Cause, damage: f32) {
        self.wound_by(v, m, cause, damage, 0);
    }

    fn wound_by(&mut self, v: &dyn View, m: &mut Mob, cause: Cause, damage: f32, by: u32) {
        let damage = crate::hooks::damage::sane(damage);
        if damage <= 0.0 || !m.alive() || m.is_invulnerable_to(cause) {
            return;
        }
        let worn = self.worn(m);
        if !worn.is_empty() && enchantment_helper::immune(&worn, Being::mob(m), &Source::of(cause), &mut || self.f()) {
            return;
        }
        if let Some(f) = m.kind.struck() {
            return f(&mut animal::Herd::new(self, &ai::ctx::Dyn(v)), m, by, cause);
        }
        self.stop_sleeping(v, m);
        if self.class_incoming(v, m, cause) {
            self.wound_taken(v, m, cause, damage, by);
            self.class_after_hurt(v, m, cause, by);
        }
    }

    /// [`Self::wound`] 的后一半：真的受这一下。
    fn wound_taken(&mut self, v: &dyn View, m: &mut Mob, cause: Cause, damage: f32, by: u32) {
        let original = damage;
        let Some((damage, invul)) = self.incoming(v, m, cause, damage) else { return };
        let raw = damage;
        let Some((damage, full)) = m.part_of(raw, cause) else { return };
        let damage = m.resist(if cause.bypasses_armor() { damage } else { m.after_armor(damage) });
        let worn = self.worn(m);
        let damage = enchantment_helper::after_protection(&worn, Being::mob(m), &Source::of(cause), &mut || self.f(), damage);
        if damage <= 0.0 {
            return;
        }
        m.last_hurt = raw;
        let damage = self.damage_pre(v, m, cause, original, damage);
        if full {
            (m.hurt, m.invul) = (10, invul);
        }
        m.scare = 100;
        m.wake();
        m.health -= damage;
        m.remember_hurt(cause, by);
        // 荆棘可能当场致死。和 strike 一样，先记归属，再算战利品与经验。
        if by != 0 && damage > 0.0 {
            if let Some(who) = self.credit_player(by) {
                Self::remember_player(&self.people, m, who);
            }
            (m.attacker, m.attacked) = (by, 100);
        }
        let voice = &m.voice();
        if full {
            self.out.cry(m.pos, if m.health <= 0.0 { voice.death } else { voice.hurt }, voice.volume, 1.0);
        }
        if m.health <= 0.0 {
            m.death = 1;
            m.stop();
            match self.fate(v, m, by) {
                harm::Fate::Die => {
                    // getKillCredit：刚被玩家打过的算玩家的
                    if is_player(m.attacker) && m.attacked > 0 {
                        self.slain.push((m.attacker, m.id));
                    }
                    // 这里是世界那一段，记下的进度都算 0 号位的，所以只记他的
                    if m.attacker == PLAYER && m.attacked > 0 {
                        self.out.note(Trigger::PlayerKilledEntity, &[m.id], Some(Hit { cause: Some(cause), damage, ..Hit::default() }));
                    }
                    self.loot(v, m, by, if by == 0 { Cause::Generic } else { cause });
                }
                harm::Fate::Quiet => {}
                harm::Fate::Live(h) => (m.death, m.health) = (0, h),
            }
        }
        if damage > 0.0 {
            self.damage_post(v, m, cause, original, damage);
        }
        self.class_hurt_taken(v, m, cause, by);
    }

    /// 和挤着它的互相推（`LivingEntity.pushEntities`），隔一刻一次。
    fn jostle(&mut self, m: &mut Mob, ridden: bool) {
        if m.alive() && !m.has(flag::SLEEP | flag::IN_BED) && (self.tick + m.id as u64) % 2 == 0 && m.kind.pushable() {
            self.crowd(m, ridden);
        }
    }

    /// 服务端每刻处理脚下的岩浆块，站着没走也要调 `stepOn`。
    fn step_on_magma(&mut self, w: &Land<impl View>, m: &mut Mob) {
        if !m.on_ground || !m.alive() || !crate::behavior::any() {
            return;
        }
        let top = m.pos.y.round();
        if (m.pos.y - top).abs() > 1.0e-6 {
            return;
        }
        let y = top as i32 - 1;
        let center = m.pos.with_y(y as f64).floor().as_ivec3();
        let is_magma = |p: IVec3| reg().block(w.block(p.x, p.y, p.z)).name == "magma_block";
        let p = if is_magma(center) {
            center
        } else {
            let bbox = m.bbox();
            let lo = (bbox.min + DVec3::splat(1.0e-6)).floor().as_ivec3();
            let hi = (bbox.max - DVec3::splat(1.0e-6)).floor().as_ivec3();
            if lo.x == hi.x && lo.z == hi.z {
                return;
            }
            if !(lo.x..=hi.x).any(|x| (lo.z..=hi.z).any(|z| (x != center.x || z != center.z) && is_magma(IVec3::new(x, y, z)))) {
                return;
            }
            // 身体跨过格子边缘时，和玩家一样找离脚中心最近的支撑。
            let feet = Aabb { min: bbox.min - DVec3::Y * 1.0e-6, max: bbox.max.with_y(bbox.min.y) };
            collide::collect(w, &feet, Ctx::default(), &mut self.boxes);
            let cell = |b: &Aabb| ((b.min + b.max) * 0.5).floor().as_ivec3();
            let dist = |p: IVec3| (p.as_dvec3() + 0.5).distance_squared(m.pos);
            let Some(p) = self.boxes.iter().map(cell).min_by(|a, b| dist(*a).total_cmp(&dist(*b))) else { return };
            p
        };
        let state = w.block(p.x, p.y, p.z);
        // 其他模组的踩踏回调沿用原来的调用范围。
        if reg().block(state).name == "magma_block" && let Some(b) = crate::behavior::of_state(state) {
            b.step_on(&mut crate::entity_inside::MobInside { mobs: self, v: w.0, m, predicting: false }, state, p);
        }
    }

    /// 对身子碰着的、按方块登记过的每一格调回调（openspec 变更 bridge-hooks，design.md D9）。
    #[inline(never)]
    fn inside_blocks(&mut self, w: &Land<impl View>, m: &mut Mob, predicting: bool) {
        let b = m.bbox();
        crate::entity_inside::run_blocks(w, &b, &mut crate::entity_inside::MobInside { mobs: self, v: w.0, m, predicting });
    }

    /// 不走 [`Self::walk`] 的（没有 AI 的、飞的）：原版 `aiStep` 里 `applyEffectsFromBlocks` 不看有没有 AI。没有模组按方块登记时不看。
    fn inside_without_walk(&mut self, w: &Land<impl View>, m: &mut Mob) {
        if crate::entity_inside::by_block() {
            self.inside_blocks(w, m, false);
        }
    }

    /// 移动一刻（LivingEntity.travel + Entity.move 的简化版）。站着没动的直接跳过。
    fn walk(&mut self, w: &Land<impl View>, m: &mut Mob, predicting: bool) {
        let turn_of = self.tick + m.id as u64;
        let ride = m.ride.take();
        self.jostle(m, ride.is_some());
        m.tick_spur();
        if ride.is_none() && self.class_travel(w, m) {
            // 原版 `travel` 以后总要查身子碰着的方块
            if crate::entity_inside::by_block() {
                self.inside_blocks(w, m, predicting);
            }
            return;
        }
        let still = m.on_ground && !m.wet && m.goal.is_none() && ride.is_none() && m.ext.as_ref().is_none_or(|e| e.strafe.is_none() && e.travel.is_none_or(|t| t == [0.0; 2])) && m.vel.x == 0.0 && m.vel.y <= 0.0 && m.vel.z == 0.0;
        if still && turn_of % 8 != 0 {
            // 站着不动也每刻碰着身子里的方块；没有模组按方块登记时不看
            if crate::entity_inside::by_block() {
                self.inside_blocks(w, m, predicting);
            }
            return;
        }
        // 往哪使劲
        let speed = m.move_speed();
        let mut push = 0.0f64;
        let mut dir = DVec3::ZERO;
        let strafe = m.ext.as_mut().and_then(|e| e.strafe.take());
        // 自己写移动控制的：速度乘输入；空中、水里和速度无关，固定推这么多（`getFlyingSpeed`、`travelInWater` 的 0.02）
        let travel = m.ext.as_mut().and_then(|e| e.travel.take()).filter(|_| m.alive());
        let mut drift = None;
        if let Some([side, forward, jump]) = ride {
            let a = m.yaw.to_radians() as f64;
            let f = DVec3::new(-a.sin(), 0.0, a.cos());
            dir = f * forward as f64 + DVec3::new(a.cos(), 0.0, a.sin()) * side as f64;
            push = speed as f64 * 0.98;
            if m.kind == Kind::Pig {
                // Pig.getRiddenSpeed
                let (t, total) = m.spur;
                push *= 0.225 * (1.0 + 1.15 * if total > 0 { (t as f64 / total as f64 * std::f64::consts::PI).sin() } else { 0.0 });
            }
            if jump > 0.0 && m.on_ground {
                m.vel.y = 0.7 * jump as f64;
                m.on_ground = false;
                if forward > 0.0 {
                    m.vel += f * 0.4 * jump as f64;
                }
                self.out.cry(m.pos, "entity.horse.jump", 0.4, 1.0);
            }
        } else if let Some([speed, forward]) = travel {
            let a = m.yaw.to_radians() as f64;
            dir = DVec3::new(-a.sin(), 0.0, a.cos());
            push = (speed * m.effect_speed()) as f64 * forward as f64 * 0.98;
            drift = Some(0.02 * forward as f64 * 0.98);
        } else if let Some([side, forward]) = strafe.filter(|_| m.alive()) {
            // MoveControl.strafe：四分之一速度，输入就是给的那两个数
            let a = m.yaw.to_radians() as f64;
            dir = DVec3::new(-a.sin(), 0.0, a.cos()) * forward as f64 + DVec3::new(a.cos(), 0.0, a.sin()) * side as f64;
            push = 0.25 * (speed * m.effect_speed()) as f64 * 0.98;
        } else if let Some(goal) = m.goal.filter(|_| m.alive()) {
            let mut to = goal;
            while let Some(&p) = m.path.last() {
                let q = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                if (q - m.pos).with_y(0.0).length_squared() > 0.35f64.max(m.width() * 0.45).powi(2) || (q.y - m.pos.y).abs() > 1.1 {
                    to = q;
                    break;
                }
                m.path.pop();
            }
            let d = (to - m.pos).with_y(0.0);
            if m.path.is_empty() && d.length_squared() < 0.3f64.max(m.width() * 0.5).powi(2) {
                m.stop();
            } else {
                let want = (-d.x).atan2(d.z).to_degrees() as f32;
                m.yaw = turn(m.yaw, want, 24.0);
                let a = m.yaw.to_radians() as f64;
                dir = DVec3::new(-a.sin(), 0.0, a.cos());
                // Mob.setSpeed 同时设了速度和输入，所以是平方
                // 缓慢 II：移动速度 −30%
                let s = (speed * m.pace * m.effect_speed()) as f64;
                push = s * s * 0.98 * if wrap(want - m.yaw).abs() > 60.0 { 0.35 } else { 1.0 };
                let sunk = m.wet && types::get(m.kind).is_some_and(|t| t.builder.class.sinks);
                if sunk {
                    // 下一步比脚高、就在跟前：往上游（`MoveControl.tick` 的跳，在水里是 `jumpInLiquid`）
                    let near = to.y - m.pos.y > m.attribute_or(crate::attribute::STEP_HEIGHT, m.kind.spec().step) && d.length_squared() < m.width().max(1.0);
                    if near || m.path.is_empty() && self.ledge(w, m, dir) {
                        m.vel.y += 0.04;
                    }
                }
                if m.has(flag::BUMP) && climbs_walls(m.kind) {
                    // 撞着墙就往上爬（`Spider.onClimbable`），不算走不动
                    m.set(flag::CLIMB, true);
                } else if m.has(flag::BUMP) && (m.on_ground || m.wet) {
                    if m.kind.spec().climbs && trunk(w, m) {
                        m.set(flag::CLIMB, true);
                    } else if m.on_ground && !sunk && jump_clears(w, m, dir) {
                        m.vel.y = 0.42;
                        m.on_ground = false;
                    }
                    // 没有路点时用当刻的水平速度估算是否贴墙滑，比例和 `PathNavigation.doStuckDetection` 一样是 1/4。
                    // 持续顶住约 100 刻才算走不动。
                    if m.vel.with_y(0.0).length() < push * 0.25 {
                        m.stuck = m.stuck.saturating_add(1);
                    }
                }
                if turn_of % 4 == 0 {
                    m.stuck = m.stuck.saturating_sub(1);
                }
                // 顶着墙走不动：换个地方。走着自己的 NavPath 的照原版另外判断（`Nav`）
                if m.stuck > 75 && m.following().is_none() {
                    m.stuck = 0;
                    m.stop();
                }
            }
        }
        if m.has(flag::CLIMB) {
            if m.has(flag::BUMP) && m.goal.is_some() {
                m.vel.y = 0.2;
                m.fall = 0.0;
            } else {
                m.set(flag::CLIMB, false);
            }
        }
        // 水
        let depth = depth(w, m);
        m.wet = depth > 0.0;
        let sinks = types::get(m.kind).is_some_and(|t| t.builder.class.sinks);
        let (drag, gravity);
        if m.wet {
            m.fall = 0.0;
            // FloatGoal：水淹过小腿就往上浮
            if !sinks && depth > 0.4f64.min(m.height() * 0.5) {
                m.vel.y += 0.04;
            }
            if push > 0.0 {
                m.vel += dir * drift.unwrap_or((push * 0.3 + 0.012).min(0.03));
                // 上岸；沉底的要高处空着、没有水才上得去（`jumpOutOfFluid`）
                if m.has(flag::BUMP) && (!sinks || can_leave_water(w, m)) {
                    m.vel.y = m.vel.y.max(0.3);
                }
            }
            (drag, gravity) = (types::get(m.kind).map_or(0.8, |t| t.builder.class.water_slow_down), 0.02);
        } else if m.on_ground {
            let b = (m.pos - DVec3::Y * 0.500_001).floor().as_ivec3();
            let f = match reg().block(w.block(b.x, b.y, b.z)).friction as f64 {
                f if f > 0.0 => f,
                _ => 0.6,
            };
            m.vel += dir * push * 0.216 / (f * f * f);
            (drag, gravity) = (f * 0.91, 0.08);
        } else {
            // 乘的先后别换：换了末几位就不一样，原有生物走的路要和以前一模一样
            m.vel += drift.map_or_else(|| dir * push * 0.2, |d| dir * d);
            (drag, gravity) = (0.91, 0.08);
        }
        // 改过重力的照比例来（水里原来就是四分之一）
        let gravity = if m.modified(crate::attribute::GRAVITY) { gravity * m.attribute_value(crate::attribute::GRAVITY) / 0.08 } else { gravity };
        // 撞
        let want = m.vel;
        let (mv, near) = self.slide(w, m, want);
        let hit = |a: DVec3| (a.x - want.x).abs() > 1e-5 || (a.z - want.z).abs() > 1e-5;
        m.pos += mv;
        m.set(flag::BUMP, hit(mv));
        if (mv.x - want.x).abs() > 1e-5 {
            m.vel.x = 0.0;
        }
        if (mv.z - want.z).abs() > 1e-5 {
            m.vel.z = 0.0;
        }
        let land = want.y < 0.0 && mv.y > want.y + 1e-9;
        if mv.y != want.y {
            m.vel.y = 0.0;
        }
        if land {
            if m.fall > m.safe_fall() {
                let d = m.fall;
                self.fall_damage(w.0, m, d, m.kind.spec().fall);
            }
            if m.fall > 0.0
                && let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.cause_fall_damage)
            {
                f(m, m.fall);
            }
            m.fall = 0.0;
        } else if mv.y < 0.0 && types::get(m.kind).is_none_or(|t| !t.builder.class.no_fall_damage) {
            m.fall -= mv.y as f32;
        }
        m.on_ground = land;
        m.vel = DVec3::new(m.vel.x * drag, (m.vel.y - gravity) * if m.wet { 0.8 } else { 0.98 }, m.vel.z * drag);
        if m.wet && sinks {
            m.vel.y = sink(mv.y, gravity * 4.0);
        }
        if near & world::blocks::flag::PASSABLE != 0 {
            let b = m.bbox();
            crate::entity_inside::run(w, &b, &mut crate::entity_inside::MobInside { mobs: self, v: w.0, m, predicting });
        } else if near & world::blocks::flag::INSIDE != 0 {
            self.inside_blocks(w, m, predicting);
        }
        if m.vel.x * m.vel.x + m.vel.z * m.vel.z < 9e-6 {
            (m.vel.x, m.vel.z) = (0.0, 0.0);
        }
    }

    /// 顶着的东西跳得上去。原版只在下一个路点比脚高时跳（`MoveControl.tick`），路点最多高 `getMobJumpHeight`；
    /// 这里走直线没有路点，抬到能踩的高处再往 `dir` 走，比不抬走得远就算。
    fn ledge(&mut self, w: &Land<impl View>, m: &Mob, dir: DVec3) -> bool {
        if !m.has(flag::BUMP) {
            return false;
        }
        let up = m.attribute_or(crate::attribute::STEP_HEIGHT, m.kind.spec().step).max(1.125);
        let (bbox, go) = (m.bbox(), dir * 0.3);
        collide::collect(w, &bbox.expand_towards(go).expand_towards(DVec3::Y * up), Ctx::default(), &mut self.boxes);
        let far = |from: &Aabb| collide::collide_with_shapes(go, from, &self.boxes).length_squared();
        let flat = far(&bbox);
        // 每个顶面各试一次，不只试最高的：两格高的门洞，高个子抬过了头会撞着门楣（`Entity.collectCandidateStepUpHeights`）
        self.boxes.iter().any(|b| {
            let h = b.max.y - bbox.min.y;
            h > 0.0 && h < up + 1e-6 && far(&bbox.offset(collide::collide_with_shapes(DVec3::Y * h, &bbox, &self.boxes))) > flat + 1e-9
        })
    }

    /// 它想挪 `want`，挡住以后能挪多少，迈得上台阶。第二个是 `collide::collect` 返回的。
    fn slide(&mut self, w: &Land<impl View>, m: &Mob, want: DVec3) -> (DVec3, u32) {
        let step = m.attribute_or(crate::attribute::STEP_HEIGHT, m.kind.spec().step);
        let bbox = m.bbox();
        let reach = bbox.expand_towards(want).expand_towards(DVec3::Y * if m.on_ground { step } else { 0.0 });
        let near = collide::collect(w, &reach, Ctx::default(), &mut self.boxes);
        self.border.walls(m.pos, &reach, &mut self.boxes);
        let mut mv = collide::collide_with_shapes(want, &bbox, &self.boxes);
        let hit = |a: DVec3| (a.x - want.x).abs() > 1e-5 || (a.z - want.z).abs() > 1e-5;
        if hit(mv) && m.on_ground {
            let up = collide::collide_with_shapes(DVec3::Y * step, &bbox, &self.boxes).y;
            let raised = bbox.offset(DVec3::Y * up);
            let flat = collide::collide_with_shapes(want.with_y(0.0), &raised, &self.boxes);
            let down = collide::collide_with_shapes(DVec3::Y * (want.y.min(0.0) - up), &raised.offset(flat), &self.boxes);
            let s = flat + DVec3::Y * (up + down.y);
            if s.with_y(0.0).length_squared() > mv.with_y(0.0).length_squared() + 1e-9 {
                mv = s;
            }
        }
        (mv, near)
    }

    /// 摔了 `distance` 格，伤害乘 `k`（LivingEntity.causeFallDamage）。
    pub(crate) fn fall_damage(&mut self, v: &dyn View, m: &mut Mob, distance: f32, k: f32) {
        let k = k * m.attribute_or(crate::attribute::FALL_DAMAGE_MULTIPLIER, 1.0) as f32;
        self.wound(v, m, Cause::Fall, ((distance - m.safe_fall()) * k).ceil());
    }

    /// 走过的刻数；整群按住、世界停着的时候不变。
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// 互相挤开（Entity.push）。
    fn crowd(&mut self, m: &mut Mob, ridden: bool) {
        let b = m.bbox();
        let shove = |d: DVec3| {
            let d = d.with_y(0.0);
            let l = d.x.abs().max(d.z.abs());
            if l < 0.01 { DVec3::ZERO } else { d / l.sqrt() * (1.0 / l.sqrt()).min(1.0) * 0.05 }
        };
        let mut v = DVec3::ZERO;
        let list = &self.list;
        self.grid.near(m.pos, b.max.x - b.min.x, |j| {
            let o = &list[j];
            if o.alive() && o.kind.pushable() && o.bbox().intersects(&b) && self.teams.pushes(m.id, o.id) {
                v += shove(m.pos - o.pos);
            }
        });
        for p in self.players.iter().filter(|p| p.seen && !ridden && p.bbox.intersects(&b) && self.teams.pushes(m.id, p.who)) {
            let d = shove(m.pos - p.pos);
            v += d * 2.0;
            self.out.push.push((p.who, -d * 2.0));
        }
        if v.length_squared() > 1e-6 && !m.has(flag::SIT) {
            m.vel += v.clamp_length_max(0.12);
        }
    }

    fn tick_shots(&mut self, w: &Land<impl View>) {
        let mut k = 0;
        while k < self.shots.len() {
            let mut s = self.shots[k].clone();
            // 没有玩家时只有强制加载的区块里的抛射物走刻。
            if self.players.is_empty() && (!kept(&self.forceloads, s.pos) || !w.column_loaded(s.pos.x.floor() as i32, s.pos.z.floor() as i32)) {
                k += 1;
                continue;
            }
            s.age += 1;
            if s.arrow.is_some() {
                if self.tick_arrow(w, &mut s) {
                    self.shots.swap_remove(k);
                } else {
                    self.shots[k] = s;
                    k += 1;
                }
                continue;
            }
            let wall = s.fly(w, &self.border);
            let mut gone = wall || s.age > 400 || s.old.y < w.height().void();
            let mut struck = None;
            self.grid.near(s.old, 4.0, |j| {
                if struck.is_none() && s.age > 2 && self.list.get(j).is_some_and(|m| m.alive() && (s.hatch || m.kind != s.kind) && m.bbox().inflate(DVec3::splat(0.3)).intersects_segment(s.old, s.pos)) {
                    struck = Some(j);
                }
            });
            if let Some(j) = struck {
                gone = true;
                if !s.hatch {
                    // 刨起来的土块
                    self.hurt_from(w.0, j, 1.0, Cause::Mob(s.kind), 0, Some(s.old), 0.2);
                }
            } else if !s.hatch
                && let Some(p) = nearest(&self.players, s.old, |p| p.prey && p.bbox.inflate(DVec3::splat(0.2)).intersects_segment(s.old, s.pos))
            {
                gone = true;
                self.out.hits.push((s.kind, 1.0, s.old, p.who));
            }
            if gone {
                // ThrownEgg：八分之一孵一只，其中三十二分之一孵四只
                if s.hatch && self.exts.iter().all(|x| x.hatches(s.kind)) && self.n(8) == 0 {
                    for _ in 0..if self.n(32) == 0 { 4 } else { 1 } {
                        self.spawn(s.kind, s.old, true, false);
                        self.list.last_mut().unwrap().set(flag::KEEP, true);
                    }
                }
                self.out.events.push(Event::Bits { id: s.item, pos: s.pos, count: 8 });
                self.shots.swap_remove(k);
            } else {
                self.shots[k] = s;
                k += 1;
            }
        }
    }

    /// 往刚进入范围的区块里放动物。一块地放什么由种子决定，走了再回来还是那群。
    fn populate(&mut self, v: &impl View, players: &[Env]) {
        let r = players[0].radius.min(RANGE);
        let at = |p: &Env| ((p.pos.x.floor() as i32) >> 4, (p.pos.z.floor() as i32) >> 4);
        if self.tick % 100 == 1 {
            self.seen.retain(|&(x, z)| players.iter().map(at).any(|(px, pz)| (x - px).abs() <= r + 2 && (z - pz).abs() <= r + 2));
        }
        // 有群系的世界照原版的名单和做法（vanilla-biome-spawns），没有的照气候带
        let biomes = self.biome_spawns(v);
        for env in players {
            let (px, pz) = at(env);
            let mut left = 6;
            for dx in -r..=r {
                for dz in -r..=r {
                    let c = (px + dx, pz + dz);
                    if left == 0 || dx * dx + dz * dz > r * r || self.seen.contains(&c) || !v.loaded(c.0, c.1) {
                        continue;
                    }
                    self.seen.insert(c);
                    self.settle_nests(v, c);
                    self.poi.check_consistency(v, c);
                    self.note_boxes(v, c);
                    // 规则 `spawn_mobs` 关着时不放新的
                    if !self.skip && self.world.spawn {
                        left -= 1;
                        match &biomes {
                            Some(s) => self.spawn_original(v, c, s, players),
                            None => self.herd(v, c, env),
                        }
                    }
                }
            }
        }
        if self.skip && self.tick == 200 {
            self.skip = false;
        }
        if let Some(s) = biomes {
            if !self.skip && self.world.spawn {
                self.spawn_natural(v, players, &s);
            }
            return;
        }
        // 一直待在一个地方：少了慢慢补，只在远处补。几个玩家时各数各周围的（LocalMobCapCalculator）
        if self.tick % 400 != 0 || self.skip || !self.world.spawn || r < 5 {
            return;
        }
        let far = (r * 16) as f64 + 40.0;
        for env in players {
            let wild = |m: &&Mob| !m.has(flag::KEEP) && m.kind != Kind::Bee && (players.len() == 1 || env.flat2(m.pos) < far * far);
            if self.list.iter().filter(wild).count() >= FEW {
                continue;
            }
            let (px, pz) = at(env);
            let a = self.f() * std::f32::consts::TAU;
            let d = 4.5 + self.f() * (r as f32 - 4.5);
            let c = (px + (a.cos() * d) as i32, pz + (a.sin() * d) as i32);
            // 别补在另一个玩家眼前
            let clear = players.iter().map(at).all(|(x, z)| (c.0 - x).pow(2) + (c.1 - z).pow(2) >= 16) || players.len() == 1;
            if clear && v.loaded(c.0, c.1) {
                self.group(v, c, env);
            }
        }
    }

    /// 一成的区块有一群；同一块地结果一样。
    fn herd(&mut self, v: &impl View, c: (i32, i32), env: &Env) {
        let mut h = self.seed ^ (c.0 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (c.1 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        h = (h ^ h >> 31).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        h ^= h >> 32;
        if h % 100 < 10 {
            let keep = std::mem::replace(&mut self.rng, h | 1);
            self.group(v, c, env);
            self.rng = keep;
        }
    }

    /// 在一个区块里放一群。
    fn group(&mut self, v: &impl View, c: (i32, i32), env: &Env) {
        for _ in 0..4 {
            self.u64();
        }
        let (x, z) = (c.0 * 16 + self.n(16) as i32, c.1 * 16 + self.n(16) as i32);
        let climate = v.climate(x, z);
        let list = kind::locals(&climate, v.roof(x, z));
        // 模组把这个气候带的名单删空了（neoforge:remove_spawns）：不生成
        let total = list.iter().map(|l| l.1).sum();
        if total == 0 {
            return;
        }
        let mut k = self.n(total);
        let mut kind = list[0].0;
        for &(n, weight) in list {
            if k < weight {
                kind = n;
                break;
            }
            k -= weight;
        }
        self.spawn_group(v, kind, x, z, env);
    }

    /// 在 (x, z) 附近放一群 `kind`（自然生成）：一群几只照 `Spec.herd`，模组类型照追加它的生成项；
    /// 每只要过落脚检查、类型登记的生成位置规则（design.md D11）和生物生成事件。
    pub fn spawn_group(&mut self, v: &impl View, kind: Kind, x: i32, z: i32, env: &Env) {
        // 怪物分类的：规则 `spawn_monsters` 关着或和平难度时不生成
        if monster(kind) && !self.world.spawns_monsters() {
            return;
        }
        let climate = v.climate(x, z);
        let herd = types::spawns().and_then(|t| t.herd(kind)).unwrap_or(kind.spec().herd);
        let rule = types::get(kind).and_then(|t| t.placement);
        let n = self.between(herd[0] as u32, herd[1] as u32);
        let variant = self.n(5) as u8;
        let mut group = None;
        for i in 0..n {
            let (x, z) = (x + self.n(11) as i32 - 5, z + self.n(11) as i32 - 5);
            // 要整个区块都在世界边界里（`ServerLevel.canSpawnEntitiesInChunk`）
            if !v.loaded(x >> 4, z >> 4) || !self.border.has_column(x >> 4, z >> 4) {
                continue;
            }
            let y = v.roof(x, z);
            let (ground, at) = (v.block(IVec3::new(x, y - 1, z)), v.block(IVec3::new(x, y, z)));
            let soil = matches!(reg().block(ground).name, "grass_block" | "dirt" | "coarse_dirt" | "podzol" | "snow_block" | "sand" | "red_sand" | "mycelium" | "moss_block");
            if !soil || reg().state(at).fluid != 0 || reg().collision(at).iter().any(|b| b[4] > 0.6) {
                continue;
            }
            if let Some(rule) = rule {
                let mut c = types::SpawnCtx::new(kind, IVec3::new(x, y, z), v).seeded(self.rng);
                (c.night, c.sky_darken, c.thundering) = (env.night(), self.sky_darken(), env.thunder);
                (c.seed, c.clock) = (self.seed as i64, env.clock);
                if !rule(&c) {
                    continue;
                }
            }
            let baby = i > 0 && !finalizes(kind) &&self.f() < if kind.spec().rears { 0.6 } else { 0.1 };
            let pos = DVec3::new(x as f64 + 0.5, y as f64, z as f64 + 0.5);
            let near = Some(who_of(env));
            let mut ev = crate::hooks::MobSpawn { kind, pos, baby, why: crate::hooks::Why::Natural, health: kind.spec().hp, keep: false, near, cancel: false };
            self.fire::<crate::hooks::MobSpawn>(v, &mut ev, true);
            if ev.cancel {
                continue;
            }
            let hooked = self.hs.hooks.has::<crate::hooks::MobSpawn>();
            let id = self.spawn(kind, pos, baby, climate.cold(y));
            self.finalize_spawn(id, crate::hooks::Why::Natural, &mut group);
            if let Some(k) = self.find(id) {
                let m = &mut self.list[k];
                if hooked && ev.health != kind.spec().hp {
                    m.health = ev.health;
                }
                if hooked && ev.keep {
                    m.set(flag::KEEP, true);
                }
            }
            // 有的一群是同一种（瞪羚）；别的各长各的
            if kind.spec().alike {
                self.list.last_mut().unwrap().variant = variant;
            }
        }
    }
}

/// 这种生物是不是怪物分类（`MobCategory.MONSTER`）；内置的种类都不是。
pub fn monster(kind: Kind) -> bool {
    types::get(kind).is_some_and(|t| matches!(t.builder.category, types::MobCategory::Monster))
}

/// 不消失的：留下的（`isPersistenceRequired`），或者实体类自己说的（`requiresCustomPersistence`）。
fn persists(m: &Mob) -> bool {
    m.has(flag::KEEP) || types::get(m.kind).and_then(|t| t.builder.class.custom_persistence).is_some_and(|f| f(m))
}

/// 离人远了会消失的（`removeWhenFarAway`）：怪物和蝙蝠。
pub fn goes_away(kind: Kind) -> bool {
    use types::MobCategory::{Ambient, Monster, UndergroundWaterCreature, WaterAmbient, WaterCreature};
    types::get(kind).is_some_and(|t| matches!(t.builder.category, Monster | Ambient | WaterAmbient | WaterCreature | UndergroundWaterCreature))
}

/// 实体类自己写了 `finalizeSpawn`。
fn finalizes(kind: Kind) -> bool {
    types::get(kind).is_some_and(|t| t.builder.class.finalize_spawn.is_some())
}

/// `Mobs` 里事件用的状态（见 `Mobs::hs`）。
struct HookState {
    /// 事件总线（默认空的）。
    hooks: std::sync::Arc<crate::hooks::Hooks>,
    /// 处理器用的随机数，和 `rng` 分开（mod-event-bus design.md D12；不存档）。
    hook_rng: u64,
    /// 生物生成事件现数的数量（攒着不每次分配）。
    tally: Vec<u32>,
    /// 这一刻开始时的数量（`take_census` 写；生物掉落事件用）。
    snap: Vec<u32>,
    /// 时间和天气（每刻从 Env 拿；事件上下文用）。
    world: crate::hooks::World,
}

/// 每种活着的生物几只（按 `Kind::index`）。
fn count_alive(list: &[Mob], out: &mut Vec<u32>) {
    out.clear();
    out.resize(Kind::count(), 0);
    for m in list.iter().filter(|m| m.alive()) {
        out[m.kind.index()] += 1;
    }
}

fn who_of(env: &Env) -> crate::hooks::Who {
    crate::hooks::Who { pos: env.pos, held: env.held, off: env.off, worn: env.worn }
}

fn world_of(env: &Env, dimension: world::Identifier) -> crate::hooks::World {
    crate::hooks::World { clock: env.clock, rain: env.rain, thunder: env.thunder, time: env.time, dimension }
}

/// 会爬墙的模组类型（`EntityClass::on_climbable`）。
fn climbs_walls(k: Kind) -> bool {
    types::get(k).is_some_and(|t| t.builder.class.on_climbable)
}

/// 顶着的东西迈不上去、跳一下过得去。原版只在下一个路点比迈得上的高时才跳（`MoveControl.tick`），走直线的没有路点，
/// 就看顶着的东西；高墙、栅栏跳了也过不去，贴着走不跳。两个方向分开看：贴着侧墙时照样上得了前面的台阶。
fn jump_clears(w: &Land<impl View>, m: &Mob, dir: DVec3) -> bool {
    let step = m.attribute_or(crate::attribute::STEP_HEIGHT, m.kind.spec().step);
    // 收一点：挨着侧墙的，坐标的舍入会让它碰进墙里一点点
    let b = m.bbox().deflate(1e-7);
    let free = |d: DVec3, up: f64| collide::no_collision(w, &b.offset(d * 0.3 + DVec3::Y * up), Ctx::default());
    [dir.with_z(0.0), dir.with_x(0.0)].into_iter().any(|d| !free(d, step) && (free(d, 1.0) || free(d, 1.2)))
}

/// 面前是不是树干。
fn trunk(w: &Land<impl View>, m: &Mob) -> bool {
    let a = m.yaw.to_radians() as f64;
    let p = (m.pos + DVec3::new(-a.sin() * 0.6, 0.2, a.cos() * 0.6)).floor().as_ivec3();
    reg().tag(w.block(p.x, p.y, p.z), "logs")
}

pub(crate) fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// 从 a 往 b 转，最多 max 度。
pub(crate) fn turn(a: f32, b: f32, max: f32) -> f32 {
    a + wrap(b - a).clamp(-max, max)
}

#[cfg(test)]
mod tests;
