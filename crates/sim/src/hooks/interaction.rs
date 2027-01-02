//! 玩家和生物打交道的事件（openspec 变更 mod-interaction-events，design.md D1～D7）。
//!
//! 名字、字段、取消和修改的语义照 NeoForge 26.3：类型名照类名，字段名照 getter 去掉 `get` 改成蛇形。
//! 订阅还是 `Registrar::on::<E>(优先级, 处理器)`；每个触发点先看 `hooks.has::<E>()`，没人订阅就不建事件。

use super::{Actor, Attachments, Cancel, Cmd, DeathSource, Living, LivingDamagePost, LivingDeath};
use crate::commands::{Done, Hit, Trigger};
use crate::item::{Slot, Stack};
use crate::level::{Level, View};
use crate::mob::Mob;
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::BlockId;

/// 玩家右键一只生物，生物自己的反应（喂食、剪毛、骑、拴绳）之前（NeoForge `PlayerInteractEvent.EntityInteract`，
/// 在 `Player.interactOn` 开头）。主手副手只触发一次。能取消：生物不反应，照"没点到实体"往下走（物品照常可以对空用）。
pub struct EntityInteract<'a> {
    pub actor: &'a Actor<'a>,
    /// 被点的生物（只读；要留着的 `clone` 一份）。
    pub target: &'a Mob,
    pub cancel: bool,
}

/// 玩家左键打一只生物，伤害结算之前（NeoForge `AttackEntityEvent`，在 `Player.attack` 开头）。
/// 能取消：不掉血、不击退、武器不掉耐久；攻击冷却照样重置、挥手照常。
pub struct AttackEntity<'a> {
    pub actor: &'a Actor<'a>,
    pub target: &'a Mob,
    pub cancel: bool,
}

/// 生存模式玩家挖方块、每次算挖掘速度时（NeoForge `PlayerEvent.BreakSpeed`，在 `Player.getDestroySpeed` 里）。
/// 硬度是负数的方块、创造模式不触发。能改 `new_speed`；能取消：挖不动（进度不涨）。
pub struct BreakSpeed<'a> {
    pub actor: &'a Actor<'a>,
    pub state: BlockId,
    pub pos: IVec3,
    /// 算上工具、效果、水下、离地以后的速度。
    pub original_speed: f32,
    /// 一开始等于 `original_speed`；游戏用改过的值算进度。
    pub new_speed: f32,
    pub cancel: bool,
}

/// 玩家死后重生（NeoForge `PlayerEvent.Clone`）：新玩家建好、附件按"死后保留"筛过之后，最迟在重生后的第一刻结束之前。
/// 不能取消。处理器用 `Cmd::SetData` 把要留的数据写到新玩家身上。
pub struct PlayerClone<'a> {
    /// 新玩家。
    pub actor: &'a Actor<'a>,
    /// 旧玩家死时的位置。
    pub original_pos: DVec3,
    /// 旧玩家死时的全部附件（没筛过的，只读）。
    pub original: &'a Attachments,
    /// 是不是因为死亡（现在总是真）。
    pub was_death: bool,
}

/// 玩家进了世界（NeoForge `PlayerEvent.PlayerLoggedInEvent`）：打开世界后玩家走第一刻时触发一次，重生不触发。不能取消。
pub struct PlayerLoggedIn<'a> {
    pub actor: &'a Actor<'a>,
}

/// 三值（NeoForge `net.neoforged.neoforge.common.util.TriState`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TriState {
    True,
    #[default]
    Default,
    False,
}

/// 活着的玩家碰到一个掉落物的每一刻，捡之前（NeoForge `ItemEntityPickupEvent.Pre`）；捡起延迟没到时也触发。不能取消。
pub struct ItemEntityPickupPre<'a> {
    pub actor: &'a Actor<'a>,
    /// 地上的这叠。处理器可以把 `count` 改小：拿走的那些算捡到了，剩下的接着往物品栏放（照处理器直接改 `getItem()` 那叠）。
    pub stack: Stack,
    /// 捡起延迟还剩几刻（`ItemEntity.hasPickUpDelay`）。
    pub pickup_delay: u32,
    /// `False`：这一刻不捡；`True`：不看捡起延迟直接捡；`Default`：照原来的条件。一开始是 `Default`。
    pub can_pickup: TriState,
}

/// 真的捡到了（物品栏放进去至少 1 个）以后（NeoForge `ItemEntityPickupEvent.Post`）。不能取消。
pub struct ItemEntityPickupPost<'a> {
    pub actor: &'a Actor<'a>,
    /// 捡之前地上的那叠。
    pub original_stack: Stack,
    /// 捡完地上剩下的那叠（全捡完时 `count` 是 0）。
    pub current_stack: Stack,
}

/// 玩家把物品丢到世界里（丢弃键、界面里拖到外面），掉落物出现之前；这时物品已经从物品栏里拿走了
/// （NeoForge `ItemTossEvent`）。能取消：掉落物不出现，这叠物品就没了。
pub struct ItemToss<'a> {
    pub actor: &'a Actor<'a>,
    pub stack: Stack,
    pub cancel: bool,
}

/// 玩家吃完、喝完手里的东西，默认结算（饥饿值、数量、换成的容器）做完以后（NeoForge `LivingEntityUseItemEvent.Finish`）。
/// 改 `result_stack` 就是换掉手里剩下的。不能取消。
pub struct UseItemFinish<'a> {
    pub actor: &'a Actor<'a>,
    /// 吃之前手里的那叠。
    pub item: Stack,
    /// 吃完手里是什么。
    pub result_stack: Slot,
}

/// 玩家碰到经验球、就要捡的时候（NeoForge `PlayerXpEvent.PickupXp`）；离上一次捡不满 2 刻时不触发。
/// 能取消：球留着，个数不变，下一刻再问。
pub struct PickupXp<'a> {
    pub actor: &'a Actor<'a>,
    pub orb: &'a crate::orb::Orb,
    pub cancel: bool,
}

/// 玩家得到或失去经验点之前（NeoForge `PlayerXpEvent.XpChange`），可以改 `amount`，能取消。
pub struct XpChange<'a> {
    pub actor: &'a Actor<'a>,
    pub amount: i32,
    pub cancel: bool,
}

/// 玩家升降级之前（NeoForge `PlayerXpEvent.LevelChange`），可以改 `levels`，能取消。得经验点升级时每升一级触发一次。
pub struct LevelChange<'a> {
    pub actor: &'a Actor<'a>,
    pub levels: i32,
    pub cancel: bool,
}

macro_rules! cancel {
    ($($ty:ty),*) => { $(impl Cancel for $ty { fn cancelled(&self) -> bool { self.cancel } })* };
}
cancel!(EntityInteract<'_>, AttackEntity<'_>, BreakSpeed<'_>, ItemToss<'_>, PickupXp<'_>, XpChange<'_>, LevelChange<'_>);
impl Cancel for UseItemFinish<'_> {}
impl Cancel for PlayerClone<'_> {}
impl Cancel for PlayerLoggedIn<'_> {}
/// 一个玩家每刻捡东西之前，附近的掉落物（代替模组自己调 `level.getEntitiesOfClass(ItemEntity.class, aabb)`；
/// sophisticatedbackpacks-mod design.md D4）。把 `stack.count` 改小就是拿走，改成 0 掉落物就没了。不能取消。
pub struct NearbyItems<'a> {
    pub actor: &'a Actor<'a>,
    pub items: Vec<NearItem>,
}

/// [`NearbyItems`] 里的一个。
pub struct NearItem {
    pub pos: DVec3,
    pub stack: Stack,
}

impl NearbyItems<'_> {
    /// 离玩家多少格以内（每个轴）的给出来。
    pub const REACH: f64 = 16.0;
}

impl Cancel for NearbyItems<'_> {}
impl Cancel for ItemEntityPickupPre<'_> {}
impl Cancel for ItemEntityPickupPost<'_> {}

// ---------------- 受伤、死亡、重生的每刻分发（design.md D6） ----------------

/// `Player::hurt` 记的受伤表最多几条，满了丢最早的（没人取时不一直涨）。
pub const HURTS_MAX: usize = 32;

/// 持有玩家的一方（client 的 `Controller`、`modtest::Game`）每个世界一份：上一刻活没活着、刚重生时留下的旧玩家。
/// 只在内存里，不存档。
#[derive(Default)]
pub struct Life {
    /// 上一刻活着；None = 刚进世界，还没看过（这一刻只记下来，不触发）。
    was_alive: Option<bool>,
    /// 刚重生：旧玩家死时的位置和没筛过的附件，下一刻触发 `PlayerClone` 后丢掉。
    reborn: Option<(DVec3, Attachments)>,
    /// 触发过 `PlayerLoggedIn` 了。
    logged_in: bool,
}

impl Life {
    /// 重生时调（在筛附件之前）：记下旧位置和旧附件。
    pub fn respawned(&mut self, pos: DVec3, original: Attachments) {
        self.reborn = Some((pos, original));
    }
}

/// 每刻调一次，排在玩家每刻事件之前：`hurts` 是从 `Player::hurts` 取走的这一刻的受伤记录。
/// 先后是受伤（每条一次）→ 死亡（上一刻活着、这一刻不活着）→ 重生（有 `Life::respawned` 留下的旧玩家）。
/// 返回交出的命令，由调用方执行（client 的 `hooks::apply`、`modtest::Game::apply`）。没人订阅时不建事件。
pub fn life_events(lv: &mut Level, view: &dyn View, life: &mut Life, actor: &Actor, hurts: Vec<(Cause, f32, f32)>) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    if !std::mem::replace(&mut life.logged_in, true) {
        cmds.extend(lv.fire::<PlayerLoggedIn>(view, &mut PlayerLoggedIn { actor }));
    }
    // 死因：这一刻最后一次伤害的原因；没有记录（直接把血量改成 0 的路径）用魔法
    let last = hurts.last().map_or(Cause::Magic, |h| h.0);
    let dead = !actor.player.alive();
    for (i, &(cause, _, original)) in hurts.iter().enumerate() {
        // 谁打的由命令引擎找（它看得到生物）
        let done = || Done { hit: Some(Hit { cause: Some(cause), damage: original, ..Hit::default() }), ..Done::default() };
        // `ServerPlayer.die` 在 `hurtServer` 里面，比受伤先
        if dead && life.was_alive == Some(true) && i + 1 == hurts.len() && cause.mob().is_some() {
            lv.notes.add(Trigger::EntityKilledPlayer, done);
        }
        lv.notes.add(Trigger::EntityHurtPlayer, done);
    }
    if lv.hooks.has::<LivingDamagePost>() {
        for (source, new_damage, original_damage) in hurts {
            cmds.extend(lv.fire::<LivingDamagePost>(view, &mut LivingDamagePost { entity: Living::Player(actor), source, original_damage, new_damage }));
        }
    }
    let alive = actor.player.alive();
    // 上一刻活着、这一刻不活着才算死；刚进世界（None）只记下来，读进一个已经死了的存档不触发。
    // 受伤时已经当场触发过的（`Player::hurt_in`）不再触发；走到这里才触发的取消不了
    if life.was_alive == Some(true) && !alive && !actor.player.death_told {
        let mut ev = LivingDeath { entity: Living::Player(actor), source: DeathSource::Damage(last), cancel: false, set_health: None };
        cmds.extend(lv.fire::<LivingDeath>(view, &mut ev));
    }
    life.was_alive = Some(alive);
    if let Some((original_pos, original)) = life.reborn.take() {
        cmds.extend(lv.fire::<PlayerClone>(view, &mut PlayerClone { actor, original_pos, original: &original, was_death: true }));
    }
    cmds
}
