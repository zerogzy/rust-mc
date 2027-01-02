//! 模组注册的实体类型（openspec 变更 mod-entities，design.md D2～D6、D11、D12）。
//!
//! 名字和语义照原版 26.3 / NeoForge 26.3：
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`EntityTypeBuilder`] | `EntityType.Builder`（`of`、`sized`、`eyeHeight`、`clientTrackingRange`、`updateInterval`、`canSpawnFarFromPlayer`、`fireImmune`） |
//! | [`MobCategory`] | `MobCategory` |
//! | [`EntityClass`] | 继承 `Animal` 的实体类里写的东西：`registerGoals`、`isFood`、`getDefaultDimensions`（幼体）、`shouldDropLoot`、叫声 |
//! | [`Goal`] | `ai/goal/*Goal` 的构造参数 |
//! | [`AttributeSupplier`]、[`Attribute`] | `AttributeSupplier.Builder`、`Attributes`；`animal()` 是 `Animal.createAnimalAttributes()` |
//! | [`SpawnerData`] | `MobSpawnSettings.SpawnerData` |
//! | [`SpawnPlacementType`]、[`Heightmap`]、[`Operation`] | `SpawnPlacementTypes`、`Heightmap.Types`、`RegisterSpawnPlacementsEvent.Operation` |
//!
//! 类型表和方块注册表一样，一个进程装一次（[`install`]），装好以后按种类编号查（编号从 8 起）。

use super::ai::{EntityRef, GoalBehaviour, GoalCtx, WalkTarget};
use super::ext::EntityFields;
use super::Mob;
use super::convert::Interaction;
use super::kind::{BUILTIN, Kind, Spec, Wild};
pub use super::monster::{DifficultyInstance, EquipmentSlot, GroupData, SpawnFinish, check_mob_spawn_rules, check_monster_spawn_rules, check_surface_monsters_spawn_rules, DropChances};
use crate::item::Stack;
use crate::vitals::{Cause, Effect};
use std::sync::OnceLock;
use world::{BlockId, Identifier};

// ---------------- 类型本身 ----------------

/// 生物分类（`MobCategory`）。引擎现在只存着。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobCategory {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
    Misc,
}

impl MobCategory {
    pub const ALL: [Self; 8] =
        [Self::Monster, Self::Creature, Self::Ambient, Self::Axolotls, Self::UndergroundWaterCreature, Self::WaterCreature, Self::WaterAmbient, Self::Misc];

    /// 群系名单里写的名字（`getSerializedName`）。
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    pub fn name(self) -> &'static str {
        ["monster", "creature", "ambient", "axolotls", "underground_water_creature", "water_creature", "water_ambient", "misc"][self as usize]
    }

    /// `getMaxInstancesPerChunk`。
    pub fn max(self) -> usize {
        match self {
            Self::Monster => 70,
            Self::Creature => 10,
            Self::Ambient => 15,
            Self::Axolotls | Self::UndergroundWaterCreature | Self::WaterCreature => 5,
            Self::WaterAmbient => 20,
            Self::Misc => 0,
        }
    }

    /// `getDespawnDistance`。
    pub fn despawn_distance(self) -> f64 {
        if self == Self::WaterAmbient { 64.0 } else { 128.0 }
    }
}

/// `EntityType.Builder`。除了尺寸，别的登记了存着、引擎不用（design.md Non-Goals 8）。
#[derive(Clone)]
pub struct EntityTypeBuilder {
    pub class: EntityClass,
    pub category: MobCategory,
    /// 宽、高；不写是 0.6×1.8（`EntityDimensions.scalable(0.6F, 1.8F)`）。
    pub size: [f32; 2],
    /// 眼高；不写是 None（原版是高度的 0.85）。
    pub eye_height: Option<f32>,
    pub client_tracking_range: i32,
    /// `spawnDimensionsScale`：生成时照几倍大看放不放得下。
    pub spawn_dimensions_scale: f64,
    pub update_interval: i32,
    pub can_spawn_far_from_player: bool,
    pub fire_immune: bool,
    /// 伤不到它的方块，方块标签（`EntityType.immuneTo`）。
    pub immune_to: Option<&'static str>,
    /// 打死给几点经验（`Mob.xpReward`）；不写按 `category`：怪物 5，动物 1 到 3（装备不加），别的没有。
    pub experience: Option<fn(&super::Mob) -> i32>,
}

impl EntityTypeBuilder {
    /// `EntityType.Builder.of(factory, category)`。追踪范围 5、更新间隔 3 照原版 `Builder` 的默认值。
    pub fn of(class: EntityClass, category: MobCategory) -> Self {
        Self { class, category, size: [0.6, 1.8], eye_height: None, client_tracking_range: 5, spawn_dimensions_scale: 1.0, update_interval: 3, can_spawn_far_from_player: false, fire_immune: false, immune_to: None, experience: None }
    }
    pub fn sized(mut self, width: f32, height: f32) -> Self {
        self.size = [width, height];
        self
    }
    pub fn eye_height(mut self, h: f32) -> Self {
        self.eye_height = Some(h);
        self
    }
    pub fn client_tracking_range(mut self, r: i32) -> Self {
        self.client_tracking_range = r;
        self
    }
    pub fn spawn_dimensions_scale(mut self, n: f64) -> Self {
        self.spawn_dimensions_scale = n;
        self
    }
    pub fn update_interval(mut self, n: i32) -> Self {
        self.update_interval = n;
        self
    }
    pub fn can_spawn_far_from_player(mut self) -> Self {
        self.can_spawn_far_from_player = true;
        self
    }
    pub fn fire_immune(mut self) -> Self {
        self.fire_immune = true;
        self
    }
    pub fn immune_to(mut self, tag: &'static str) -> Self {
        self.immune_to = Some(tag);
        self
    }
    /// 大于 0 的，身上每件装备再加 1 到 3（`Mob.getBaseExperienceReward`）。
    pub fn experience(mut self, points: fn(&super::Mob) -> i32) -> Self {
        self.experience = Some(points);
        self
    }
}

/// 注册过的实体类型：全名和种类编号。注册失败时是 [`EntityKey::NONE`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityKey {
    pub id: Identifier,
    pub kind: Kind,
}

impl EntityKey {
    /// 注册失败时返回的键（不能用来生成）。
    pub const NONE: EntityKey = EntityKey { id: Identifier::AIR, kind: Kind::from_index(u16::MAX as usize) };
}

// ---------------- 实体类 ----------------

/// 只读地看一只生物（带条件的 `PanicGoal` 用）。
pub struct MobView<'a> {
    pub(crate) mob: &'a super::Mob,
}

impl MobView<'_> {
    pub fn is_baby(&self) -> bool {
        self.mob.baby()
    }
    pub fn is_on_fire(&self) -> bool {
        self.mob.on_fire()
    }
    /// 最近一次受伤的原因在伤害类型标签 `minecraft:panic_environmental_causes` 里。
    pub fn burnt_by_surroundings(&self) -> bool {
        let last = self.mob.ext.as_ref().and_then(|e| e.last_damage).map(|d| d.0);
        matches!(last, Some(Cause::Cactus | Cause::Freeze | Cause::HotFloor | Cause::InFire | Cause::Lava | Cause::Lightning | Cause::OnFire))
    }
    pub fn health(&self) -> f32 {
        self.mob.health
    }
}

/// 带条件的逃跑：`PanicGoal` 的子类改写的 `canUse`。
pub type PanicWhen = fn(&MobView) -> bool;

/// 登记的一条 Goal（原版类名和构造参数）。每只生物照它建一份跑起来的（`mob/ai/goals.rs`，openspec 变更 mod-entity-ai）；
/// 引擎没有的写警告。实体种类写全名：`minecraft:player`、原有种类（`minecraft:cow`）、模组类型。
#[derive(Clone, Copy, Debug)]
pub enum Goal {
    /// `FloatGoal`。往上浮引擎固定有，这里只占住跳的标志。
    Float,
    /// `PanicGoal(speedModifier)`；`when` 是子类改写的条件（None = 原版的条件）。
    Panic { speed: f32, when: Option<PanicWhen> },
    /// `BreedGoal(speedModifier)`。
    Breed { speed: f32 },
    /// `AvoidEntityGoal(avoidClass, maxDist, walkSpeedModifier, sprintSpeedModifier)`。
    AvoidEntity { avoid: &'static str, max_dist: f32, walk: f64, sprint: f64 },
    /// `TemptGoal(speedModifier, items, canScare)`。
    Tempt { speed: f32, items: &'static [&'static str], can_scare: bool },
    /// `FollowParentGoal(speedModifier)`。
    FollowParent { speed: f32 },
    /// `RandomStrollGoal(speedModifier)`。
    RandomStroll { speed: f32 },
    /// `LookAtPlayerGoal(Player.class, lookDistance)`。
    LookAtPlayer { distance: f32 },
    /// `RandomLookAroundGoal`。
    RandomLookAround,
    /// `WaterAvoidingRandomStrollGoal(speedModifier)`。
    WaterAvoidingRandomStroll { speed: f64 },
    /// `RestrictSunGoal`。
    RestrictSun,
    /// `FleeSunGoal(speedModifier)`。
    FleeSun { speed: f64 },
    /// `LeapAtTargetGoal(yd)`。
    LeapAtTarget { yd: f64 },
    /// `MeleeAttackGoal(speedModifier, followingTargetEvenIfNotSeen)`。
    MeleeAttack { speed: f64, follow_even_if_not_seen: bool },
    /// `NearestAttackableTargetGoal(targetType, mustSee)`，登记到目标选择器。
    NearestAttackableTarget { target: &'static str, must_see: bool },
    /// `HurtByTargetGoal(toIgnoreDamage...)`，`alert_others` 是调了 `setAlertOthers()`。登记到目标选择器。
    HurtByTarget { ignore: &'static [&'static str], alert_others: bool },
    /// 模组自己写的 Goal：类名，和给一只生物建一份的函数（`new XxxGoal(this)`）。
    Custom { name: &'static str, new: fn() -> Box<dyn GoalBehaviour> },
    /// 和 `Custom` 一样，建的时候带一个登记时给的数（兼容桥用它分清是哪个类的第几条，compat-bridge-4 design.md D4）。
    CustomWith { name: &'static str, arg: u32, new: fn(u32) -> Box<dyn GoalBehaviour> },
    /// 别的 Goal，只有类名（引擎没有，写警告）。
    Other(&'static str),
}

impl Goal {
    /// 原版的类名（警告里用）。
    pub fn name(&self) -> &'static str {
        match self {
            Goal::Float => "FloatGoal",
            Goal::Panic { .. } => "PanicGoal",
            Goal::Breed { .. } => "BreedGoal",
            Goal::AvoidEntity { .. } => "AvoidEntityGoal",
            Goal::Tempt { .. } => "TemptGoal",
            Goal::FollowParent { .. } => "FollowParentGoal",
            Goal::RandomStroll { .. } => "RandomStrollGoal",
            Goal::LookAtPlayer { .. } => "LookAtPlayerGoal",
            Goal::RandomLookAround => "RandomLookAroundGoal",
            Goal::WaterAvoidingRandomStroll { .. } => "WaterAvoidingRandomStrollGoal",
            Goal::RestrictSun => "RestrictSunGoal",
            Goal::FleeSun { .. } => "FleeSunGoal",
            Goal::LeapAtTarget { .. } => "LeapAtTargetGoal",
            Goal::MeleeAttack { .. } => "MeleeAttackGoal",
            Goal::NearestAttackableTarget { .. } => "NearestAttackableTargetGoal",
            Goal::HurtByTarget { .. } => "HurtByTargetGoal",
            Goal::Custom { name, .. } | Goal::CustomWith { name, .. } => name,
            Goal::Other(n) => n,
        }
    }

    /// 参数里写到的实体种类（启动时检查引擎有没有）。
    pub(crate) fn entities(&self) -> &[&'static str] {
        match self {
            Goal::AvoidEntity { avoid, .. } => std::slice::from_ref(avoid),
            Goal::NearestAttackableTarget { target, .. } => std::slice::from_ref(target),
            Goal::HurtByTarget { ignore, .. } => ignore,
            _ => &[],
        }
    }
}

/// 叫声：`getAmbientSound`（成体、幼体）、`getHurtSound`、`getDeathSound`，都是 `命名空间:事件名`；空串 = 不出声。
#[derive(Clone, Copy, Debug, Default)]
pub struct Sounds {
    pub ambient: &'static str,
    pub baby_ambient: &'static str,
    pub hurt: &'static str,
    pub death: &'static str,
}

/// 客户端每刻放粒子：这只、`random.nextDouble()`、放一颗（`Level.addParticle`）。
pub type ClientTick = fn(&Mob, &mut dyn FnMut() -> f64, &mut dyn FnMut(crate::particle::ParticleCmd));

/// 实体类（Java 里继承 `Animal` 的那个类）登记的东西。
#[derive(Clone, Debug)]
pub struct EntityClass {
    pub goals: Vec<(i32, Goal)>,
    /// `isFood`：物品全名（原版物品写 `minecraft:cod`）。
    pub food: Vec<&'static str>,
    /// 幼体的尺寸倍数和眼高（`getDefaultDimensions` 里 `scale(…).withEyeHeight(…)`）；不写是 0.5、None。
    pub baby_scale: f32,
    pub baby_eye_height: Option<f32>,
    /// `shouldDropLoot`：真的按 jar 里 `loot_table/entities/` 的表掉，没有表的写警告（mod-recipes-loot design.md D7）。
    pub drop_loot: DropLoot,
    pub sounds: Sounds,
    /// 目标选择器（`targetSelector`）里的 Goal。
    pub target_goals: Vec<(i32, Goal)>,
    /// 实体类自己声明的字段。
    pub fields: Option<EntityFields>,
    /// 重写的 `aiStep`。
    pub ai_step: Option<fn(&mut GoalCtx)>,
    /// 重写的 `getWalkTargetValue`；不写照 `Animal`。
    pub walk_target_value: Option<fn(&WalkTarget) -> f32>,
    /// 走引擎自带的动物行为，不跑 Goal（better-animals-plus-mod design.md D1）。
    pub wild: Option<Wild>,
    /// 幼体的宽、高直接写死的（`BABY_DIMENSIONS = EntityDimensions.scalable(…)`），盖过 `baby_scale`。
    pub baby_size: Option<[f32; 2]>,
    /// 能有小的（`setBaby` 起作用）；没有的，刷怪蛋点在同类身上什么也不生。
    pub can_be_baby: bool,
    /// 小的移动速度多加几成（`Zombie.SPEED_MODIFIER_BABY`），0 = 不加。
    pub baby_speed: f64,
    /// 重写的 `finalizeSpawn`：自然生成、刷怪蛋、`/summon` 放下以后调一次（vanilla-extra-mobs design.md D5）。
    pub finalize_spawn: Option<fn(&mut SpawnFinish)>,
    /// 重写的 `tick`：每刻在想之前调，活着才调（design.md D13）。
    pub tick: Option<fn(&mut GoalCtx)>,
    /// 重写的 `hurtServer`：受了伤以后调，参数是原因和谁打的。
    pub hurt_server: Option<fn(&mut GoalCtx, Cause, Option<EntityRef>)>,
    /// 重写的 `doHurtTarget`；里面用 `GoalCtx::super_do_hurt_target` 打那一下。
    pub do_hurt_target: Option<fn(&mut GoalCtx, EntityRef) -> bool>,
    /// 重写的 `causeFallDamage`：落地以后调，参数是掉了多高。
    pub cause_fall_damage: Option<fn(&mut Mob, f32)>,
    /// 重写的 `thunderHit`：被雷劈了调。
    pub thunder_hit: Option<fn(&mut Mob)>,
    /// 重写的 `canBeAffected`：这种药水效果上不上得了身。
    pub can_be_affected: Option<fn(Effect) -> bool>,
    /// 重写的 `onClimbable`：撞着墙就往上爬（`Spider`）。
    pub on_climbable: bool,
    /// `getStepSound`：脚步声的全名，空的是没有。
    pub step_sound: &'static str,
    /// 脚步声多响（`playStepSound`）。
    pub step_volume: f32,
    /// 重写的 `canSpawnSprintParticle`，只在客户端问：这一刻挪了多少、`random.nextDouble()`；是真的就扬起一颗脚下方块的碎屑。
    pub sprint_particle: Option<fn(glam::DVec3, &mut dyn FnMut() -> f64) -> bool>,
    /// 重写的 `getLeashOffset`：绳子系在眼睛高度的几倍。
    pub leash_height: Option<f64>,
    /// 拿刷怪蛋点在它（前一个）身上生的小的，字段怎么来（`SpawnEggItem.spawnOffspringFromSpawnEgg` 的 `getBreedOffspring(level, this)`）。
    pub egg_offspring: Option<fn(&Mob, &mut Mob, &mut dyn FnMut(i32) -> i32)>,
    /// 重写的 `mobInteract`：玩家右键它；返回 `Pass` 的照旧往下走。
    pub mob_interact: Option<fn(&mut Interaction) -> super::Used>,
    /// `getWaterSlowDown`：水里水平方向每刻留多少。
    pub water_slow_down: f64,
    /// 没有 `FloatGoal` 的：在水里不往上浮，照 `travelInWater` 沉下去。
    pub sinks: bool,
    /// 个头随自己的字段变（`getDefaultDimensions` 里的 `scale`，史莱姆）：宽、高、眼高都乘它。
    pub dimensions_scale: Option<fn(&Mob) -> f64>,
    /// `AbstractCubeMob`：上面那个数就是它的个头，掉落表里问得到。
    pub cube_mob: bool,
    /// 重写的 `customServerAiStep`：Goal 都跑完、还没走的时候调。
    pub custom_server_ai_step: Option<fn(&mut GoalCtx)>,
    /// 重写的 `remove`：死透了、正要没的那一刻调。
    pub on_removed: Option<fn(&mut GoalCtx)>,
    /// 重写的 `readAdditionalSaveData` 里读完字段以后做的事。
    pub loaded: Option<fn(&mut Mob)>,
    /// 重写的 `getHurtSound`、`getDeathSound`：看自己的样子挑。
    pub sounds_by: Option<fn(&Mob) -> Sounds>,
    /// 重写的 `getAmbientSound`：第二个参数是 `random.nextInt(n)`，空的是这回不叫。
    pub ambient_sound: Option<fn(&Mob, &mut dyn FnMut(i32) -> i32) -> &'static str>,
    /// 重写的 `getSoundVolume`。
    pub sound_volume: Option<fn(&Mob) -> f32>,
    /// 重写的 `getVoicePitch` 在原来的上面乘多少。
    pub voice_pitch: f32,
    /// 重写的 `isPushable`、`doPush`：谁也推不动它，它也不推别人。
    pub not_pushable: bool,
    /// 重写的 `canAttack` 多出来的那一段：能不能打这种的，玩家是 None。
    pub can_attack: Option<fn(&Mob, Option<Kind>) -> bool>,
    /// 重写的 `checkFallDamage`：不记摔了多高。
    pub no_fall_damage: bool,
    /// 不是 `PathfinderMob`（直接继承 `Mob` 的）：生成时不挑亮暗。
    pub no_pathfinder: bool,
    /// 重写的 `hurtServer` 在 `super` 之前的那一段：返回 false 是这一下不算（末影人躲箭）。
    pub incoming_hurt: Option<fn(&mut GoalCtx, Cause) -> bool>,
    /// `projectileReceivesSideEffectsOnHit` 返回 `wasHurt`（末影人）：没打伤的箭不弹开，点着的火也留着。
    pub shrugs_off_arrows: bool,
    /// 重写的 `hurtServer` 里扔出来的药水伤它的那一段（末影人）：瓶里是水才伤得到，伤没伤到都调一次。
    pub potion_hurt: Option<fn(&mut GoalCtx)>,
    /// 重写的 `hurtServer` 里 `super` 之后的那一段：这一下没伤到（还在无敌时间里）也调。
    pub after_hurt: Option<fn(&mut GoalCtx, Cause, Option<EntityRef>)>,
    /// 打死别的生物时（`Entity.killedEntity`），在它掉东西之前：上下文是死的那只，后面是打的这只；返回假就不掉东西。
    pub killed_entity: Option<fn(&mut GoalCtx, EntityRef) -> bool>,
    /// 重写的 `setTarget` 在 `super` 之后的那一段。
    pub on_set_target: Option<fn(&mut GoalCtx, Option<EntityRef>)>,
    /// `isSensitiveToWater`：泡水、淋雨每刻受 1 点（溺水）。
    pub sensitive_to_water: bool,
    /// 重写的 `requiresCustomPersistence`：是真的时候离人多远也不消失。
    pub custom_persistence: Option<fn(&Mob) -> bool>,
    /// `canPickUpLoot`：肯不肯捡东西。发射器只给肯捡的穿；没给的不肯。
    pub can_pick_up_loot: Option<fn(&Mob) -> bool>,
    /// `aiStep` 里只在客户端做的那一段：每刻放的粒子。
    pub client_tick: Option<ClientTick>,
    /// `createNavigation` 给 `WaterBoundPathNavigation`：只在水里找路。
    pub water_bound: bool,
    /// 自己的 `MoveControl.tick`：参数是下一个路点和速度倍数，没有要去的地方是 None。
    pub move_control: Option<MoveControlFn>,
    /// 重写的 `travel`：自己挪；返回 false 的这一刻照引擎的走。
    pub travel: Option<fn(&mut GoalCtx) -> bool>,
    /// `getMaxSpawnClusterSize`
    pub max_spawn_cluster: i32,
    /// `canBeLeashed`
    pub can_be_leashed: bool,
    /// 重写的 `wantsToPickUp`：地上的这一件捡不捡。
    pub wants_to_pick_up: Option<fn(&GoalCtx, &Stack) -> bool>,
    /// `canPickUpLoot` 的才登记。重写的 `pickUpItem`：放进自己的格子，返回拿了几个。
    pub pick_up_item: Option<fn(&mut GoalCtx, Stack) -> u8>,
    /// `brainProvider`：有原版那种 `Brain` 的，在 `custom_server_ai_step` 之前走一刻（vanilla-extra-villagers design.md D6）。
    pub brain: Option<super::brain_ai::BrainProvider>,
    /// `Player.openMenu(entity)`：对着这只生物能开的菜单（vanilla-extra-villagers design.md D9），右键处理里用
    /// [`Interaction::open_menu`] 打开。
    pub menus: Vec<crate::entity_menu::EntityMenuEntry>,
    /// 重写的 `get(DataComponentType)`：这只身上写成一个 id 的组件（`minecraft:villager/variant`），实体谓词里问得到。
    pub component: Option<fn(&Mob, &str) -> Option<String>>,
}

/// 见 [`EntityClass::move_control`]。
pub type MoveControlFn = fn(&mut GoalCtx, Option<(glam::DVec3, f64)>);

/// `shouldDropLoot` 的返回值：写死的，或者每次问（比如模组的配置，mod-config-commands design.md D4）。
#[derive(Clone)]
pub enum DropLoot {
    Always(bool),
    By(std::sync::Arc<dyn Fn() -> bool + Send + Sync>),
}

impl DropLoot {
    /// 现在掉不掉。
    pub(crate) fn now(&self) -> bool {
        match self {
            Self::Always(b) => *b,
            Self::By(f) => f(),
        }
    }
}

impl std::fmt::Debug for DropLoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Always(b) => write!(f, "Always({b})"),
            Self::By(_) => f.write_str("By(..)"),
        }
    }
}

impl EntityClass {
    /// 继承 `Animal` 的类，什么都还没写。
    pub fn animal() -> Self {
        Self {
            goals: Vec::new(),
            food: Vec::new(),
            baby_scale: 0.5,
            baby_eye_height: None,
            drop_loot: DropLoot::Always(true),
            sounds: Sounds::default(),
            target_goals: Vec::new(),
            fields: None,
            ai_step: None,
            walk_target_value: None,
            wild: None,
            baby_size: None,
            can_be_baby: true,
            baby_speed: 0.0,
            finalize_spawn: None,
            tick: None,
            hurt_server: None,
            do_hurt_target: None,
            cause_fall_damage: None,
            thunder_hit: None,
            can_be_affected: None,
            on_climbable: false,
            step_sound: "",
            step_volume: 0.15,
            sprint_particle: None,
            leash_height: None,
            egg_offspring: None,
            mob_interact: None,
            sinks: false,
            dimensions_scale: None,
            cube_mob: false,
            custom_server_ai_step: None,
            on_removed: None,
            loaded: None,
            sounds_by: None,
            ambient_sound: None,
            sound_volume: None,
            voice_pitch: 1.0,
            not_pushable: false,
            can_attack: None,
            no_fall_damage: false,
            no_pathfinder: false,
            incoming_hurt: None,
            shrugs_off_arrows: false,
            potion_hurt: None,
            after_hurt: None,
            killed_entity: None,
            on_set_target: None,
            sensitive_to_water: false,
            custom_persistence: None,
            can_pick_up_loot: None,
            client_tick: None,
            water_bound: false,
            move_control: None,
            travel: None,
            max_spawn_cluster: 4,
            can_be_leashed: true,
            wants_to_pick_up: None,
            pick_up_item: None,
            brain: None,
            menus: Vec::new(),
            component: None,
            water_slow_down: 0.8,
        }
    }
    /// 重写 `get(DataComponentType)`。
    pub fn component(mut self, f: fn(&Mob, &str) -> Option<String>) -> Self {
        self.component = Some(f);
        self
    }
    /// 重写 `getWaterSlowDown`。
    pub fn water_slow_down(mut self, k: f64) -> Self {
        self.water_slow_down = k;
        self
    }
    /// 只在水里找路。
    pub fn water_bound(mut self) -> Self {
        self.water_bound = true;
        self
    }
    /// 自己的移动控制。
    pub fn move_control(mut self, f: MoveControlFn) -> Self {
        self.move_control = Some(f);
        self
    }
    /// 重写 `travel`。
    pub fn travel(mut self, f: fn(&mut GoalCtx) -> bool) -> Self {
        self.travel = Some(f);
        self
    }
    /// 重写 `getMaxSpawnClusterSize`。
    pub fn max_spawn_cluster(mut self, n: i32) -> Self {
        self.max_spawn_cluster = n;
        self
    }
    /// 重写 `canBeLeashed`：拴不住。
    pub fn not_leashable(mut self) -> Self {
        self.can_be_leashed = false;
        self
    }
    /// 重写 `finalizeSpawn`。登记了的类型小的由它自己定，引擎不再随机挑几只小的。
    pub fn finalize_spawn(mut self, f: fn(&mut SpawnFinish)) -> Self {
        self.finalize_spawn = Some(f);
        self
    }
    /// 重写 `tick`。
    pub fn tick(mut self, f: fn(&mut GoalCtx)) -> Self {
        self.tick = Some(f);
        self
    }
    /// 重写 `hurtServer`，在真的受了伤以后。
    pub fn hurt_server(mut self, f: fn(&mut GoalCtx, Cause, Option<EntityRef>)) -> Self {
        self.hurt_server = Some(f);
        self
    }
    /// 重写 `doHurtTarget`。
    pub fn do_hurt_target(mut self, f: fn(&mut GoalCtx, EntityRef) -> bool) -> Self {
        self.do_hurt_target = Some(f);
        self
    }
    /// 重写 `causeFallDamage`，在算完摔伤以后。
    pub fn cause_fall_damage(mut self, f: fn(&mut Mob, f32)) -> Self {
        self.cause_fall_damage = Some(f);
        self
    }
    /// 重写 `thunderHit`。
    pub fn thunder_hit(mut self, f: fn(&mut Mob)) -> Self {
        self.thunder_hit = Some(f);
        self
    }
    /// 重写 `canBeAffected`。
    pub fn can_be_affected(mut self, f: fn(Effect) -> bool) -> Self {
        self.can_be_affected = Some(f);
        self
    }
    /// 撞着墙就往上爬。
    pub fn climbs_walls(mut self) -> Self {
        self.on_climbable = true;
        self
    }
    /// 原版没给它登记 `FloatGoal`：在水里沉下去。引擎默认都往上浮。
    pub fn sinks(mut self) -> Self {
        self.sinks = true;
        self
    }
    /// 个头随自己的字段变：宽、高、眼高都乘 `f`。
    pub fn dimensions_scale(mut self, f: fn(&Mob) -> f64) -> Self {
        self.dimensions_scale = Some(f);
        self
    }
    /// 是 `AbstractCubeMob`：`dimensions_scale` 就是个头。
    pub fn cube_mob(mut self) -> Self {
        self.cube_mob = true;
        self
    }
    /// 会捡地上的东西（`setCanPickUpLoot(true)`）：捡哪些（`wantsToPickUp`）、怎么捡（`pickUpItem`，返回拿了几个）。
    pub fn picks_up(mut self, wants: fn(&GoalCtx, &Stack) -> bool, pick: fn(&mut GoalCtx, Stack) -> u8) -> Self {
        (self.wants_to_pick_up, self.pick_up_item) = (Some(wants), Some(pick));
        self
    }
    /// 重写 `customServerAiStep`。
    pub fn custom_server_ai_step(mut self, f: fn(&mut GoalCtx)) -> Self {
        self.custom_server_ai_step = Some(f);
        self
    }
    /// 重写 `remove`，只在死透了的时候调。
    pub fn on_removed(mut self, f: fn(&mut GoalCtx)) -> Self {
        self.on_removed = Some(f);
        self
    }
    /// 读完存档里的字段以后做的事（`readAdditionalSaveData` 里的 `setSize`）；血随后照存档里的来。
    pub fn loaded(mut self, f: fn(&mut Mob)) -> Self {
        self.loaded = Some(f);
        self
    }
    /// 重写 `getHurtSound`、`getDeathSound`。
    pub fn sounds_by(mut self, f: fn(&Mob) -> Sounds) -> Self {
        self.sounds_by = Some(f);
        self
    }
    /// 重写 `getAmbientSound`。
    pub fn ambient_sound(mut self, f: fn(&Mob, &mut dyn FnMut(i32) -> i32) -> &'static str) -> Self {
        self.ambient_sound = Some(f);
        self
    }
    /// 重写 `getSoundVolume`。
    pub fn sound_volume(mut self, f: fn(&Mob) -> f32) -> Self {
        self.sound_volume = Some(f);
        self
    }
    /// 重写 `getVoicePitch`：原来的乘 `k`。
    pub fn voice_pitch(mut self, k: f32) -> Self {
        self.voice_pitch = k;
        self
    }
    /// 重写 `isPushable`、`doPush`。
    pub fn not_pushable(mut self) -> Self {
        self.not_pushable = true;
        self
    }
    /// 不是 `PathfinderMob`。
    pub fn not_pathfinder(mut self) -> Self {
        self.no_pathfinder = true;
        self
    }
    /// 重写 `hurtServer` 里 `super` 之前的那一段。
    pub fn shrugs_off_arrows(mut self) -> Self {
        self.shrugs_off_arrows = true;
        self
    }

    pub fn incoming_hurt(mut self, f: fn(&mut GoalCtx, Cause) -> bool) -> Self {
        self.incoming_hurt = Some(f);
        self
    }
    /// 重写 `hurtServer` 里伤它的是扔出来的药水的那一段。
    pub fn potion_hurt(mut self, f: fn(&mut GoalCtx)) -> Self {
        self.potion_hurt = Some(f);
        self
    }
    /// 重写 `hurtServer` 里 `super` 之后的那一段。
    pub fn after_hurt(mut self, f: fn(&mut GoalCtx, Cause, Option<EntityRef>)) -> Self {
        self.after_hurt = Some(f);
        self
    }
    /// 重写 `killedEntity`，见 [`Self::killed_entity`]。只管亲手打死的。
    pub fn killed_entity(mut self, f: fn(&mut GoalCtx, EntityRef) -> bool) -> Self {
        self.killed_entity = Some(f);
        self
    }
    /// 重写 `setTarget`。
    pub fn on_set_target(mut self, f: fn(&mut GoalCtx, Option<EntityRef>)) -> Self {
        self.on_set_target = Some(f);
        self
    }
    /// 重写 `isSensitiveToWater`。
    pub fn sensitive_to_water(mut self) -> Self {
        self.sensitive_to_water = true;
        self
    }
    /// 重写 `requiresCustomPersistence`。
    pub fn custom_persistence(mut self, f: fn(&Mob) -> bool) -> Self {
        self.custom_persistence = Some(f);
        self
    }
    /// `canPickUpLoot`：肯不肯捡东西。
    pub fn can_pick_up_loot(mut self, f: fn(&Mob) -> bool) -> Self {
        self.can_pick_up_loot = Some(f);
        self
    }
    /// 客户端每刻放的粒子。
    pub fn client_tick(mut self, f: ClientTick) -> Self {
        self.client_tick = Some(f);
        self
    }
    /// 重写 `canAttack`：能不能打这种的（玩家是 None），原来的条件照旧先看。
    pub fn can_attack(mut self, f: fn(&Mob, Option<Kind>) -> bool) -> Self {
        self.can_attack = Some(f);
        self
    }
    /// 重写 `checkFallDamage`。
    pub fn no_fall_damage(mut self) -> Self {
        self.no_fall_damage = true;
        self
    }
    /// 见 [`Self::egg_offspring`]。
    pub fn egg_offspring(mut self, f: fn(&Mob, &mut Mob, &mut dyn FnMut(i32) -> i32)) -> Self {
        self.egg_offspring = Some(f);
        self
    }
    /// 重写 `mobInteract`。
    pub fn mob_interact(mut self, f: fn(&mut Interaction) -> super::Used) -> Self {
        self.mob_interact = Some(f);
        self
    }
    /// 登记对着它的菜单 `key`：每打开一次用 `rule` 造一份规则。
    pub fn menu(mut self, key: crate::menu::MenuKey, rule: fn() -> Box<dyn crate::entity_menu::EntityMenu>) -> Self {
        self.menus.push((key, rule));
        self
    }
    /// 脚步声的音量（重写 `playStepSound`），不写是 0.15。
    pub fn step_volume(mut self, v: f32) -> Self {
        self.step_volume = v;
        self
    }
    /// 重写 `canSpawnSprintParticle`，见 [`Self::sprint_particle`]。
    pub fn can_spawn_sprint_particle(mut self, f: fn(glam::DVec3, &mut dyn FnMut() -> f64) -> bool) -> Self {
        self.sprint_particle = Some(f);
        self
    }
    /// 绳子系在眼睛高度的 `of_eye` 倍（重写 `getLeashOffset`）。
    pub fn leash_height(mut self, of_eye: f64) -> Self {
        self.leash_height = Some(of_eye);
        self
    }
    /// `getStepSound`
    pub fn step_sound(mut self, name: &'static str) -> Self {
        self.step_sound = name;
        self
    }
    /// 幼体的宽、高、眼高（`EntityDimensions.scalable(width, height).withEyeHeight(eye_height)`）。
    pub fn baby_sized(mut self, width: f32, height: f32, eye_height: f32) -> Self {
        (self.baby_size, self.baby_eye_height) = (Some([width, height]), Some(eye_height));
        self
    }
    /// 小的跑得快：移动速度多加 `more` 成（`ADD_MULTIPLIED_BASE`）。
    pub fn baby_speed(mut self, more: f64) -> Self {
        self.baby_speed = more;
        self
    }
    /// 没有小的。
    pub fn never_baby(mut self) -> Self {
        self.can_be_baby = false;
        self
    }
    /// 用引擎自带的那套动物行为（狼、狐狸、猫用的）：怕人、打猎、成群还手、认主人、骑，都由 `w` 里的数值定。登记的 Goal 不跑。
    pub fn wild(mut self, w: Wild) -> Self {
        self.wild = Some(w);
        self
    }
    /// 继承 `Monster` 的类：挑落脚点时越暗越好（`Monster.getWalkTargetValue`），别的和 [`Self::animal`] 一样。
    pub fn monster() -> Self {
        Self::animal().walk_target_value(|t| t.monster())
    }
    /// `goalSelector.addGoal(priority, goal)`。
    pub fn goal(mut self, priority: i32, g: Goal) -> Self {
        self.goals.push((priority, g));
        self
    }
    /// `targetSelector.addGoal(priority, goal)`。
    pub fn target_goal(mut self, priority: i32, g: Goal) -> Self {
        self.target_goals.push((priority, g));
        self
    }
    /// 实体类自己声明的字段和它们的存、读方法（mod-entity-ai design.md D6）：`EntityFields::of(T::new).save(..).read(..)`。
    pub fn fields(mut self, f: impl Into<EntityFields>) -> Self {
        self.fields = Some(f.into());
        self
    }
    /// 重写 `aiStep`：每刻走完以后调（睡着、冻住的不调）。
    pub fn ai_step(mut self, f: fn(&mut GoalCtx)) -> Self {
        self.ai_step = Some(f);
        self
    }
    /// 重写 `getWalkTargetValue`：随机走动时落脚点的分数。
    pub fn walk_target_value(mut self, f: fn(&WalkTarget) -> f32) -> Self {
        self.walk_target_value = Some(f);
        self
    }
    /// `isFood` 认的物品。
    pub fn food(mut self, items: &[&'static str]) -> Self {
        self.food.extend_from_slice(items);
        self
    }
    /// 幼体的尺寸：成体尺寸乘 `scale`，眼高 `eye_height`。
    pub fn baby_dimensions(mut self, scale: f32, eye_height: f32) -> Self {
        (self.baby_scale, self.baby_eye_height) = (scale, Some(eye_height));
        self
    }
    /// `shouldDropLoot` 的返回值。
    pub fn should_drop_loot(mut self, drop: bool) -> Self {
        self.drop_loot = DropLoot::Always(drop);
        self
    }
    /// `shouldDropLoot` 读配置的：加载配置以后才问，不在注册的时候问。
    pub fn should_drop_loot_by(mut self, f: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.drop_loot = DropLoot::By(std::sync::Arc::new(f));
        self
    }
    pub fn sounds(mut self, s: Sounds) -> Self {
        self.sounds = s;
        self
    }
}

// ---------------- 属性 ----------------

/// 属性（`Attributes`）。值和修饰符的算法在 `mob/attributes.rs`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attribute {
    MaxHealth,
    MovementSpeed,
    FollowRange,
    TemptRange,
    AttackDamage,
    Armor,
    ArmorToughness,
    KnockbackResistance,
    /// 别的属性，只有名字；`minecraft:step_height` 是能迈多高，其余的登记了不用。
    Other(&'static str),
}

/// `AttributeSupplier.Builder`。
#[derive(Clone, Debug, Default)]
pub struct AttributeSupplier {
    pub values: Vec<(Attribute, f64)>,
}

impl AttributeSupplier {
    /// `Animal.createAnimalAttributes()`：最大生命 20、移动速度 0.7（`LivingEntity` 的默认值）、跟随范围 16（`Mob`）、引诱范围 10（`Animal`）。
    pub fn animal() -> Self {
        Self { values: vec![(Attribute::MaxHealth, 20.0), (Attribute::MovementSpeed, 0.7), (Attribute::FollowRange, 16.0), (Attribute::TemptRange, 10.0)] }
    }
    /// `Mob.createMobAttributes()`：最大生命 20、移动速度 0.7、跟随范围 16；没写的照各属性的默认值（护甲、击退抗性是 0）。
    pub fn mob() -> Self {
        Self { values: vec![(Attribute::MaxHealth, 20.0), (Attribute::MovementSpeed, 0.7), (Attribute::FollowRange, 16.0)] }
    }
    /// `Monster.createMonsterAttributes()`：再加攻击伤害 2。
    pub fn monster() -> Self {
        Self::mob().add(Attribute::AttackDamage, 2.0)
    }
    /// `add(attribute, value)`：已经有就改。
    pub fn add(mut self, a: Attribute, v: f64) -> Self {
        match self.values.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 = v,
            None => self.values.push((a, v)),
        }
        self
    }
    pub fn get(&self, a: Attribute) -> Option<f64> {
        self.values.iter().find(|x| x.0 == a).map(|x| x.1)
    }
}

// ---------------- 自然生成（第 11 组） ----------------

/// 一个生成项（`MobSpawnSettings.SpawnerData`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnerData {
    pub ty: EntityKey,
    pub weight: u32,
    pub min_count: u8,
    pub max_count: u8,
}

impl SpawnerData {
    /// 照 26.3 的 `Weighted.codec(MobSpawnSettings.SpawnerData.CODEC)` 读一项：
    /// `{"type": 实体类型, "count": IntProvider, "weight": 权重}`。`count` 认整数（`ConstantInt`）、
    /// `minecraft:constant`（`value`）和 `minecraft:uniform`（`min_inclusive`、`max_inclusive`）。
    pub fn from_json(v: &serde_json::Value, lookup: &dyn BiomeLookup) -> Result<Self, String> {
        let id = v.get("type").and_then(|t| t.as_str()).ok_or("生成项没有 type")?;
        let ty = lookup.entity(id).ok_or_else(|| format!("生成项的实体类型 {id} 没有注册"))?;
        let weight = v.get("weight").and_then(|n| n.as_u64()).ok_or_else(|| format!("生成项 {id} 没有 weight"))?;
        let count = v.get("count").ok_or_else(|| format!("生成项 {id} 没有 count"))?;
        let int = |o: &serde_json::Value, k: &str| o.get(k).and_then(|n| n.as_u64()).ok_or_else(|| format!("生成项 {id} 的 count 没有 {k}"));
        let (min, max) = match count.as_u64() {
            Some(n) => (n, n),
            None => match count.get("type").and_then(|t| t.as_str()) {
                Some("minecraft:constant") => {
                    let n = int(count, "value")?;
                    (n, n)
                }
                Some("minecraft:uniform") => (int(count, "min_inclusive")?, int(count, "max_inclusive")?),
                t => return Err(format!("生成项 {id} 的 count 类型 {t:?} 引擎不认识")),
            },
        };
        if min == 0 || min > max || max > u8::MAX as u64 || weight > u32::MAX as u64 {
            return Err(format!("生成项 {id} 的一群几只不对：{min}～{max}"));
        }
        Ok(Self { ty, weight: weight as u32, min_count: min as u8, max_count: max as u8 })
    }

    /// 一项或一串（`Codec.either(WeightedList.codec(...), Weighted.codec(...))`）。
    pub fn list_from_json(v: &serde_json::Value, lookup: &dyn BiomeLookup) -> Result<Vec<Self>, String> {
        match v.as_array() {
            Some(a) => a.iter().map(|s| Self::from_json(s, lookup)).collect(),
            None => Ok(vec![Self::from_json(v, lookup)?]),
        }
    }
}

/// 这个气候带在不在 `HolderSet<Biome>`（`Biome.LIST_CODEC`：`"#标签"`、一个群系名，或一串群系名）里。
pub fn in_holder_set(lookup: &dyn BiomeLookup, v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::String(s) => lookup.is_in(s),
        serde_json::Value::Array(a) => a.iter().any(|s| s.as_str().is_some_and(|s| lookup.is_in(s))),
        _ => false,
    }
}

/// 群系修改器问的"这个气候带在不在某个群系标签里"。`tag` 写 `#命名空间:路径`（标签）或 `命名空间:路径`（群系）。
pub trait BiomeLookup {
    fn is_in(&self, tag: &str) -> bool;
    /// 问的是哪个气候带。只有寒冷带分得出群系标签，要按带分开写名单的模组直接看这个（better-animals-plus-mod design.md D3）。
    fn band(&self) -> Band;
    /// 实体类型全名 → 键（原有 8 种写 `minecraft:<名字>`）；没有这个类型是 None。
    fn entity(&self, id: &str) -> Option<EntityKey>;
}

/// 引擎拿来代替群系的五个气候带（定义在 `world::climate`，地形生成也要用）。
pub use world::climate::Band;

/// 装了群系修改器以后的自然生成名单：五个带各一份"原有名单 + 追加项"（design.md D11）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpawnTable {
    pub(crate) lists: [Vec<(Kind, u32)>; 5],
    pub(crate) added: [Vec<SpawnerData>; 5],
}

impl SpawnTable {
    /// 这个带的名单：(种类, 权重)，原有的在前，追加的按修改器文件的顺序排在后面。
    pub fn list(&self, b: Band) -> &[(Kind, u32)] {
        &self.lists[b.index()]
    }

    /// 这个带追加的生成项。
    pub fn added(&self, b: Band) -> &[SpawnerData] {
        &self.added[b.index()]
    }

    /// 模组类型一群几只（取第一个追加它的生成项）；原有种类照旧用 `Spec.herd`，这里是 None。
    pub fn herd(&self, k: Kind) -> Option<[u8; 2]> {
        if k.is_builtin() {
            return None;
        }
        self.added.iter().flatten().find(|s| s.ty.kind == k).map(|s| [s.min_count, s.max_count])
    }
}

static SPAWNS: OnceLock<SpawnTable> = OnceLock::new();

/// 装上的自然生成名单；没有模组加生成项时是 None（名单就是原有的）。
pub fn spawns() -> Option<&'static SpawnTable> {
    SPAWNS.get()
}

pub(crate) fn install_spawns(t: SpawnTable) -> Result<(), String> {
    SPAWNS.set(t).map_err(|_| "自然生成名单已经装过了（冻结），不能再装".to_string())
}

/// 群系修改器类型的解析函数：拿到修改器文件的 json 和一个气候带，回答这个带要加的生成项（`BiomeModifier.modify` 的 `Phase.ADD`）。
pub type BiomeModifierFn = fn(&serde_json::Value, &dyn BiomeLookup) -> Result<Vec<SpawnerData>, String>;

/// 生成位置规则看得到的东西。
pub struct SpawnCtx<'a> {
    /// 脚下那一格的方块。
    pub below: BlockId,
    /// 这一格的亮度（天空光、方块光取大的）。
    pub light: u8,
    /// 天黑着（引擎的动物用的那个“夜里”）。
    pub night: bool,
    /// 要生成的种类。
    pub kind: Kind,
    /// 要站的那一格。
    pub pos: glam::IVec3,
    /// 这一格的天空光、方块光。
    pub sky_light: u8,
    pub block_light: u8,
    /// 天黑了多少（`Level.getSkyDarken`）。
    pub sky_darken: u8,
    pub thundering: bool,
    /// 世界种子（`WorldGenLevel.getSeed`）。
    pub seed: i64,
    /// 累计的时刻，月相看它。
    pub clock: i64,
    pub(crate) view: &'a dyn crate::level::View,
    /// 规则自己的随机数，和引擎的分开：规则掷不掷、掷几次不影响别的生物。
    rng: std::cell::Cell<u64>,
}

impl<'a> SpawnCtx<'a> {
    /// 这一格的生成位置规则看到的东西：脚下的方块和这一格的亮度从 `view` 取，当成白天。
    pub fn new(kind: Kind, pos: glam::IVec3, view: &'a dyn crate::level::View) -> Self {
        let [sky_light, block_light] = view.light(pos);
        let below = view.block(pos - glam::IVec3::Y);
        Self { below, light: sky_light.max(block_light), night: false, kind, pos, sky_light, block_light, sky_darken: 0, thundering: false, seed: 0, clock: 0, view, rng: 1.into() }.seeded(0)
    }

    /// 换上随机数的种子（再和位置混在一起）。
    pub(crate) fn seeded(self, seed: u64) -> Self {
        let p = self.pos;
        let mut h = seed ^ (p.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (p.z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
        h = (h ^ h >> 31).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        self.rng.set((h ^ h >> 32) | 1);
        self
    }

    /// `random.nextInt(n)`：0..n。
    pub fn random_int(&self, n: i32) -> i32 {
        let mut x = self.rng.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng.set(x);
        ((x >> 33) % n.max(1) as u64) as i32
    }

    /// `random.nextFloat()`：0..1。
    pub fn random_float(&self) -> f32 {
        self.random_int(1 << 24) as f32 / (1 << 24) as f32
    }

    /// `getMaxLocalRawBrightness(pos)`：现在多亮，天黑、下雨都算。
    pub fn max_local_raw_brightness(&self) -> i32 {
        self.sky_light.saturating_sub(self.sky_darken).max(self.block_light) as i32
    }

    /// 这一格的群系是不是 `name`（群系名或 `#标签`）；没有群系的世界都不是。
    pub fn biome_is(&self, name: &str) -> bool {
        self.view.is_biome(self.pos, name) == Some(true)
    }

    /// `getSeaLevel`；没有群系的世界是 63。
    pub fn sea_level(&self) -> i32 {
        self.view.biome_data().map_or(63, |b| b.sea_level())
    }

    /// `getHeight(WORLD_SURFACE, x, z)`：这一列最高的不是空气的方块上面一格。
    pub fn world_surface(&self) -> i32 {
        let [x, z] = [self.pos.x, self.pos.z];
        self.view.height().ys().rev().find(|&y| self.view.block(glam::IVec3::new(x, y, z)) != world::AIR).map_or(self.view.height().min_y(), |y| y + 1)
    }

    /// 读一格方块（`LevelReader.getBlockState`）。
    pub fn block(&self, p: glam::IVec3) -> BlockId {
        self.view.block(p)
    }

    /// 一格的亮度，天空光、方块光取大的（`getRawBrightness(pos, 0)`）。
    pub fn light_at(&self, p: glam::IVec3) -> u8 {
        let [sky, block] = self.view.light(p);
        sky.max(block)
    }

    /// `Level.canSeeSky`
    pub fn can_see_sky(&self, p: glam::IVec3) -> bool {
        super::monster::can_see_sky(self.view, p)
    }

    /// 脚下的方块在不在方块标签 `tag`（不带 `#`）里。
    pub fn below_is(&self, tag: &str) -> bool {
        world::blocks::reg().tag(self.below, tag)
    }
}

/// 生成位置规则（`SpawnPlacements.SpawnPredicate`）。
pub type SpawnRule = fn(&SpawnCtx) -> bool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnPlacementType {
    OnGround,
    InWater,
    InLava,
    NoRestrictions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heightmap {
    WorldSurface,
    MotionBlocking,
    MotionBlockingNoLeaves,
    OceanFloor,
}

/// `RegisterSpawnPlacementsEvent.Operation`；引擎只认 `And`（design.md Non-Goals 16）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Replace,
    Or,
    And,
}

// ---------------- 类型表 ----------------

/// 装进来的一个模组实体类型。
pub struct EntityType {
    pub id: Identifier,
    pub kind: Kind,
    /// 换算好的数值表（装表时 `Box::leak`，一个进程只装一次）。
    pub spec: &'static Spec,
    pub builder: EntityTypeBuilder,
    pub attributes: AttributeSupplier,
    /// 刷怪蛋物品（全名）。
    pub eggs: Vec<Identifier>,
    /// 生成位置规则。
    pub placement: Option<SpawnRule>,
    /// 和规则一起登记的放置类型、高度图，有群系的世界用（vanilla-biome-spawns design.md D5）。
    pub placed: Option<(SpawnPlacementType, Heightmap)>,
}

static TABLE: OnceLock<Box<[EntityType]>> = OnceLock::new();

/// 装进来的模组类型有几个；没装是 0。
pub fn installed_count() -> usize {
    TABLE.get().map_or(0, |t| t.len())
}

/// 模组类型（编号 ≥ 11）在表里的那一项；原有种类、没装、编号越界都是 None。
pub fn get(kind: Kind) -> Option<&'static EntityType> {
    let i = kind.index().checked_sub(BUILTIN)?;
    TABLE.get()?.get(i)
}

/// 全部装进来的模组类型，按编号。
pub fn all() -> &'static [EntityType] {
    TABLE.get().map_or(&[], |t| t)
}

/// 装类型表（冻结）。已经装过时报错，报错里含有"冻结"。
pub fn install(types: Vec<EntityType>) -> Result<(), String> {
    for (i, t) in types.iter().enumerate() {
        if t.kind.index() != BUILTIN + i {
            return Err(format!("实体类型 {} 的编号是 {}，应该是 {}", t.id, t.kind.index(), BUILTIN + i));
        }
    }
    TABLE.set(types.into_boxed_slice()).map_err(|_| "实体类型表已经装过了（冻结），不能再装".to_string())
}

/// 类型表装过没有。
pub fn is_installed() -> bool {
    TABLE.get().is_some()
}

/// 刷怪蛋物品（注册表里的名字）→ 种类（模组注册的蛋）。
pub fn of_egg(item: &str) -> Option<Kind> {
    all().iter().find(|t| t.eggs.iter().any(|e| e.short() == item)).map(|t| t.kind)
}

/// `LivingEntity.canBeAffected`：先看种类自己写的，再看三个实体标签。
pub fn can_be_affected(kind: Kind, e: Effect) -> bool {
    if get(kind).and_then(|t| t.builder.class.can_be_affected).is_some_and(|f| !f(e)) {
        return false;
    }
    let is = |tag| crate::commands::kind_in_vanilla_tag(kind, tag);
    if is("immune_to_infested") {
        e.name() != "minecraft:infested"
    } else if is("immune_to_oozing") {
        e.name() != "minecraft:oozing"
    } else {
        !matches!(e, Effect::Regeneration | Effect::Poison) || !is("ignores_poison_and_regen")
    }
}
