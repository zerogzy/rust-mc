//! 放置 / 破坏方块的权威一半，照原版 26.3。按键、准星在 `client::interact`，它把点击变成 [`Action`] 交过来。
//! 一刻的次序：[`Interact::begin`] → 各个动作（[`Interact::act`]，收到就处理）→ [`Interact::end`]。
//! - MultiPlayerGameMode.startDestroyBlock / continueDestroyBlock / stopDestroyBlock：
//!   创造模式点一下立即破坏、按住每 6 刻破坏一个（destroyDelay = 5）；生存按 getDestroyProgress 累加，满 1 破坏；
//! - BlockBehaviour.getDestroyProgress：玩家挖掘速度 / 硬度 / (能挖下 ? 30 : 100)，不在地上 ÷5；
//! - 交互距离：生存 4.5、创造 5（block_interaction_range + 创造模式加成）；
//! - 右键：先看点中的方块自己有没有反应（开门、拉杆……；潜行且手里有东西时跳过），没有才放方块；主手空着就用副手；
//!   怎么放、放下后邻居怎么变都在 sim::place；方块自己的反应、工具和桶在 sim::uses。
//!
//! 物品从玩家物品栏（inventory.rs）里取：生存放一个少一个，创造不减；中键选取方块。
//! 动手的事（敲击、挥手、打开界面）记进 events；方块碎了、掉东西、响声在 Level::events 里。

use crate::inventory::{Inventory, Stack};
use crate::action::{Action, Outcome, PlayerAct, Pointed};
use crate::access::{EditWorld, Sight, edit};
use crate::aftermath::{ahead, lands_on_victim, magic_crit, owner, struck_mob, suffer};
use crate::body::Seat;
use glam::{DVec3, IVec3};
use sim::attribute;
use sim::behavior::InteractionResult;
use sim::collide::{BlockHit, Blocks, pick_block, pick_fluid};
use sim::commands::{Done, EntityId, Trigger};
use sim::enchantment::{Being, Enchantments, Target, Value};
use sim::enchantment_helper::{Held, Source, change, in_slot, on_item, post_attack};
use sim::level::{Kind, Level, kind};
use sim::map::Map;
use sim::mob::Tie;
use sim::mob::monster::EquipmentSlot;
use sim::place::{Use, dir_of};
use sim::player::{GameMode, Player};
use sim::rules::{can_harvest, mine_speed};
use sim::things::frame_spot;
use sim::uses::{Did, Hand, Menu};
use sim::vitals::{Cause, Food, food};
use world::blocks::reg;
use world::{AIR, BlockId};

mod dig;
pub use dig::Dig;

/// 右键走的是哪条路（`ServerPlayerGameMode.useItemOn`、`useItem`）。
#[derive(Clone, Copy, PartialEq)]
enum Route {
    /// 方块自己有反应。
    Block,
    /// 物品用在方块上。
    Item,
    /// 对空用物品。
    Air,
}

/// 右键点方块起了作用，记给进度看。`item`、`after`：用之前、用之后手里的。
fn note_use(lv: &mut Level, w: &impl EditWorld, h: BlockHit, item: Option<Stack>, after: Option<Stack>, route: Route) {
    if route == Route::Air {
        return;
    }
    let block = Some((h.pos, at(w, h.pos)));
    // 方块自己反应、手里东西没动的，算 BlockBehaviour.useWithoutItem
    if route == Route::Block && item == after {
        lv.notes.add(Trigger::DefaultBlockUse, || Done { block, ..Done::default() });
    } else {
        lv.notes.add(Trigger::ItemUsedOnBlock, || Done { item, block, ..Done::default() });
    }
    // 原版这里传的是用过以后的那一叠
    lv.notes.add(Trigger::AnyBlockUse, || Done { item: after, block, ..Done::default() });
}

/// `BucketItem.use`：舀起来了、倒出去了。
fn note_bucket(lv: &mut Level, w: &impl EditWorld, hit: Option<BlockHit>, before: Option<Stack>, got: Option<Stack>) {
    let is = |s: Option<Stack>, f: &dyn Fn(&str) -> bool| s.is_some_and(|s| f(s.name()));
    if is(before.clone(), &|n| n == "bucket") {
        if is(got.clone(), &|n| n.ends_with("_bucket")) {
            lv.notes.add(Trigger::FilledBucket, || Done { item: got, ..Done::default() });
        }
    } else if is(before.clone(), &|n| n.ends_with("_bucket"))
        && let Some(h) = hit
    {
        // 点中的那格灌得进去就在那格，不然在旁边
        let wet = |p: IVec3| sim::fluid::fluid_of(at(w, p)).is_some();
        let pos = if wet(h.pos) { h.pos } else { h.pos + h.normal };
        lv.notes.add(Trigger::PlacedBlock, || Done { item: before, block: Some((pos, at(w, pos))), ..Done::default() });
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Placed { pos: IVec3, id: BlockId },
    /// 生存挖掘中每刻一次（敲击粒子；destroy_ticks 用来每 4 刻放一次敲击声）。
    Hit { pos: IVec3, id: BlockId, face: IVec3, destroy_ticks: u32 },
    /// 挥主手（LivingEntity.swing）。
    Swing,
    /// 挥副手。
    SwingOff,
    /// 手里的东西用成功了（player.itemUsed）：手落下再升起。
    ItemUsed,
    /// 同上，副手的。
    ItemUsedOff,
    /// 自己手上的声音（工具坏了）。
    Sound(&'static str),
    /// resetAttackStrengthTicker（挥空、停止挖掘）：换物计时清零。
    ResetSwap,
    Open(Menu),
    /// 点了床（床头）。
    Bed(IVec3),
    /// 骑上了哪只动物。
    Ride(u32),
    /// 坐下（Did::Sit）。
    Sit(Seat),
    /// 嘴边掉渣。
    Crumbs { id: BlockId, count: u32 },
    /// 拿着工具箱右键：开它的界面（None = 副手）。
    Toolbox(Option<usize>),
    /// 拿着工程师手册右键：翻开（ManualItem.use）。
    Manual,
    /// 拿着勘测结果右键：看图，图在物品的科技数据里。
    Survey(Stack),
    /// 开投影仪界面（副手的？）。
    Projector(bool),
    /// 快捷栏上面的提示（翻译键）。
    Say(&'static str, Vec<sim::uses::Arg>),
}

/// 正在吃的东西（LivingEntity.useItem / useItemRemaining）。
#[derive(Clone, Copy, Debug)]
pub struct Eating {
    pub off: bool,
    id: BlockId,
    pub left: u32,
    food: Food,
    /// 主手的：开始时选着快捷栏第几格，换了格子就停（`handleSetCarriedItem`）。
    slot: usize,
    /// 按住用到松手（`ItemUse::start_using`）：不是在吃。
    pub hold: bool,
}

impl Eating {
    /// 正在用的物品和用了几刻。
    pub fn using(&self) -> (BlockId, u32) {
        (self.id, self.food.ticks.saturating_sub(self.left))
    }
}

/// 模组物品的行为说开始按住用，最多 `ticks` 刻。
fn hold_mod(s: Option<Stack>, off: bool, ticks: u32) -> Option<Eating> {
    let food = Food { nutrition: 0, modifier: 0.0, always: true, ticks, drink: false, left: None, effects: &[] };
    let s = s?;
    Some(Eating { off, id: s.id, left: ticks, food, slot: 0, hold: true })
}

/// 模组物品的行为说开始吃：按它的食物属性吃多久。
fn eat_mod(s: Option<Stack>, off: bool) -> Option<Eating> {
    let s = s?;
    let f = food(s.name())?;
    Some(Eating { off, id: s.id, left: f.ticks, food: f, slot: 0, hold: false })
}

impl Eating {
    pub fn total(&self) -> u32 {
        self.food.ticks
    }

    /// 用的时候手不动、不出声（`ItemProps::no_use_animation`）。
    pub fn still(&self) -> bool {
        self.hold || sim::item_behavior::still(self.id)
    }
}

/// 横扫够到正中那一个身体外面多远（Player.sweepAttack）。
pub(crate) const SWEEP: DVec3 = DVec3::new(1.0, 0.25, 1.0);

/// 受伤自带的击退（`LivingEntity.dealDefaultKnockback`）；横扫沿朝向补的也是这么多。
const KNOCK: f64 = 0.4;

/// 手里那件上的附魔。
fn arms(tool: Option<Stack>, all: &Enchantments) -> Vec<Held> {
    tool.map_or_else(Vec::new, |t| on_item(&t, all, EquipmentSlot::MainHand))
}

/// 其中在主手起作用的，打中以后的效果只看它们。
fn active(weapon: &[Held], tool: Option<Stack>, all: &Enchantments) -> Vec<Held> {
    if weapon.is_empty() { Vec::new() } else { tool.map_or_else(Vec::new, |t| in_slot(&t, all, EquipmentSlot::MainHand)) }
}

/// 横扫还没算到别的玩家的那一半。
pub(crate) struct Swept {
    /// 正中那一个的身体、编号。
    at: sim::Aabb,
    id: u32,
    blow: Blow,
    tool: Option<Stack>,
}

/// 打出去的一下。
#[derive(Clone, Copy)]
pub(crate) struct Blow {
    pub damage: f32,
    /// 折算蓄力之前的伤害、蓄了几成力：附魔加的单独算。
    raw: f32,
    charge: f32,
    strong: bool,
    dash: bool,
    pub crit: bool,
}

impl Blow {
    /// 附魔多加的伤害（`Player.attack` 的 `magicBoost`）：乘蓄力，不乘暴击。
    pub fn magic(&self, weapon: &[Held], this: Being, p: &mut Player) -> f32 {
        if weapon.is_empty() {
            return 0.0;
        }
        let src = Source::melee(Cause::PlayerAttack, Being::player(p));
        self.charge * (change(weapon, Value::Damage, this, &src, &mut || p.vitals.rand(), self.raw) - self.raw)
    }

    /// 受伤自带的一下之外，再沿玩家的朝向推多少（`LivingEntity.getKnockback`，疾跑多 0.5）。
    pub fn push(&self, weapon: &[Held], this: Being, p: &mut Player) -> f64 {
        let (src, own) = (Source::melee(Cause::PlayerAttack, Being::player(p)), p.vitals.attribute(attribute::ATTACK_KNOCKBACK, 0.0, 1.0).unwrap_or(0.0) as f32);
        (change(weapon, Value::Knockback, this, &src, &mut || p.vitals.rand(), own) / 2.0 + if self.dash { 0.5 } else { 0.0 }) as f64
    }

    /// 横扫带到的那些各受多少（`Player.doSweepAttack`）。
    pub fn swept(&self, weapon: &[Held], this: Being, p: &mut Player) -> f32 {
        let ratio = p.vitals.attribute(attribute::SWEEPING_DAMAGE_RATIO, 0.0, 1.0).unwrap_or(0.0) as f32;
        let base = 1.0 + ratio * self.damage;
        let src = Source::melee(Cause::PlayerAttack, Being::player(p));
        change(weapon, Value::Damage, this, &src, &mut || p.vitals.rand(), base) * self.charge
    }

    pub fn sweeps(&self, p: &Player, name: &str) -> bool {
        self.strong && !self.crit && !self.dash && p.on_ground && name.ends_with("_sword")
    }
}

/// 玩家的手，权威一侧。
pub struct Interact {
    /// 连着别的服务器：动作不在这里办，按先后攒着发给服务器。None = 当场办（openspec 变更 remote-world）。
    pub outbox: Option<Vec<Action>>,
    /// 出生点保护（openspec 变更 server-limits D1）：(出生点, 半径)。专用服务器每刻写，管理员和不保护时是 None。
    pub guard: Option<(IVec3, i32)>,
    /// 刚对着受保护的这一格右键，要告诉他（`sendSpawnProtectionMessage`）。
    pub refused: Option<IVec3>,
    /// 刚横扫了：正中那一个的身体和编号。旁边的玩家由 [`crate::Game::act`] 接着打。
    pub(crate) swept: Option<Swept>,
    /// 左键打的别的玩家。同进程的点击直接交到这里，够不着别的玩家，由 [`crate::Game::strike_people`] 接着办。
    struck: Option<u32>,
    /// 按着哪一面在挖（None = 没按着，或者准星挪开了）。
    mining: Option<BlockHit>,
    destroy_delay: i32,
    destroying: bool,
    destroy_pos: IVec3,
    destroy_item: Option<BlockId>,
    progress: f32,
    destroy_ticks: u32,
    pub events: Vec<Event>,
    /// 一共挥过几次手、最近一次挥几刻、挥的是不是副手：别的玩家的画面照它挥（openspec 变更 player-sync）。
    pub swings: (u32, u32, bool),
    pub eating: Option<Eating>,
    /// 举着望远镜（哪只手：true = 副手）。
    pub scoping: Option<bool>,
    /// 这一刻挖方块花掉的体力。
    tired: f32,
    /// 右键按着没松（发过用东西的动作，还没收到 [`PlayerAct::ReleaseUseItem`]）。
    use_down: bool,
    /// 玩家的输入（[`Action::PlayerInput`]）：潜行、镜头不在眼睛上时从哪看。
    pub shift: bool,
    look: Option<Look>,
    /// 同一份输入里的：按住的键、准星指着哪一格（身体和世界那几步读）。
    pub keys: sim::player::Keys,
    pub aim: Option<IVec3>,
    /// 正在处理的动作指着什么：方块、动物（数组下标）、展示框这些和指在哪一点。处理完就清掉。
    hit: Option<BlockHit>,
    mob: Option<usize>,
    thing: Option<(Pointed, DVec3)>,
    /// 正在处理的动作的结果。
    out: Outcome,
    /// 攻击蓄力（attackStrengthTicker）和上次拿的东西。
    strength: u32,
    strength_item: Option<BlockId>,
    /// 快捷栏上方的提示（模组命令 Message）。
    pub note: Option<sim::hooks::command::Text>,
    /// 联机玩家的挖掘，自己这边算到哪了。
    check: dig::Check,
    /// 挖掘的每一步（[`Interact::record_digs`]）。None = 不记。
    told: Option<Vec<(Dig, IVec3, IVec3)>>,
}

/// 挥一次手几刻（`SwingAnimation.DEFAULT`）。
pub const SWING_TICKS: u32 = 6;

impl Interact {
    pub(crate) fn swung(&mut self, ticks: u32, off: bool) {
        self.swings = (self.swings.0.wrapping_add(1), ticks, off);
    }

    /// 挥用了东西的那只手。
    fn swing(&mut self, off: bool) {
        self.events.push(if off { Event::SwingOff } else { Event::Swing });
    }
}

/// 动物那边：都有谁、玩家这一刻什么样、正骑着谁。
pub struct Beasts<'a> {
    pub mobs: &'a mut sim::mob::Mobs,
    pub env: sim::mob::Env,
    pub ride: Option<u32>,
}

impl Default for Interact {
    fn default() -> Self {
        Self {
            outbox: None,
            guard: None,
            refused: None,
            mining: None,
            destroy_delay: 0,
            destroying: false,
            destroy_pos: IVec3::ZERO,
            destroy_item: None,
            progress: 0.0,
            destroy_ticks: 0,
            events: Vec::new(),
            swings: (0, 0, false),
            eating: None,
            scoping: None,
            tired: 0.0,
            use_down: false,
            shift: false,
            look: None,
            keys: Default::default(),
            aim: None,
            hit: None,
            mob: None,
            thing: None,
            out: Outcome::default(),
            swept: None,
            struck: None,
            strength: 100,
            strength_item: None,
            note: None,
            check: Default::default(),
            told: None,
        }
    }
}

/// 够得着多远的方块。
pub fn reach(p: &Player) -> f64 {
    p.block_range()
}

fn at(w: &impl Blocks, p: IVec3) -> BlockId {
    w.block(p.x, p.y, p.z)
}

/// 镜头不在眼睛上时（Real Camera）：镜头比眼睛挪了多少、朝哪。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub shift: DVec3,
    pub dir: DVec3,
}

/// 准星射出去的线：(起点, 方向, 多长)。平时从眼睛沿视线；镜头挪开了就从镜头出去，终点离眼睛仍然是 range（RaycastUtil.getFromAndTo）。
pub fn ray(p: &Player, pt: f64, range: f64, look: Option<Look>) -> (DVec3, DVec3, f64) {
    let eye = p.pos_at(pt) + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
    let own = (eye, p.look_vector().as_dvec3(), range);
    let Some(Look { shift, dir }) = look else { return own };
    // 视线上离眼睛最近的那点
    let along = shift.dot(dir);
    let foot = shift - dir * along;
    let half = range * range - foot.length_squared();
    if half <= 0.0 || along >= half.sqrt() {
        return own;
    }
    let half = half.sqrt();
    let from = along.max(-half);
    (eye + foot + dir * from, dir, half - from)
}

pub fn pick(w: &impl Blocks, p: &Player, pt: f64, look: Option<Look>) -> Option<BlockHit> {
    let (from, dir, range) = ray(p, pt, reach(p), look);
    pick_block(w, from, dir, range)
}

impl Interact {
    /// 测试用：正在挖的那格的进度（0..1）、是不是正在挖。
    #[doc(hidden)]
    pub fn digging(&self) -> (bool, f32) {
        (self.destroying, self.progress)
    }

    /// 测试用：攻击冷却蓄了几刻（打一下清 0，每刻 +1；开始时是 100，算满）。
    #[doc(hidden)]
    pub fn attack_strength(&self) -> u32 {
        self.strength
    }

    /// 连着别的服务器：手在客户端的预测里动，身体和画面要看的抄过来。
    pub(crate) fn mirror(&mut self, o: &Self) {
        (self.keys, self.aim, self.shift, self.look) = (o.keys, o.aim, o.shift, o.look);
        (self.eating, self.scoping) = (o.eating, o.scoping);
        (self.destroying, self.destroy_pos, self.progress) = (o.destroying, o.destroy_pos, o.progress);
    }

    /// 正在挖的方块和裂纹阶段 0..9（getDestroyStage）。
    pub fn crack(&self) -> Option<(IVec3, u32)> {
        if self.destroying && self.progress > 0.0 {
            Some((self.destroy_pos, ((self.progress * 10.0) as u32).min(9)))
        } else {
            None
        }
    }

    /// 这一格在出生点保护里，他不能动（`DedicatedServer.isUnderSpawnProtection`）。
    pub(crate) fn guarded(&self, p: IVec3) -> bool {
        self.guard.is_some_and(|(spawn, radius)| (p.x - spawn.x).abs().max((p.z - spawn.z).abs()) <= radius)
    }

    /// 收到一个动作，当场处理。指着的动物、展示框已经没了就什么也不做。
    #[allow(clippy::too_many_arguments)]
    pub fn act(&mut self, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> Outcome {
        self.out = Outcome::default();
        if let Some(out) = &mut self.outbox {
            out.push(a.clone());
            // 按着的键自己的身体也要用；右键照 `Minecraft.startUseItem` 隔 4 刻一次
            if let Action::PlayerInput { keys, aim, shift, look } = a {
                (self.keys, self.aim, self.shift, self.look) = (keys, aim, shift, look);
            }
            return Outcome { delay: Some(4), ..Outcome::default() };
        }
        let face =|pos: IVec3, normal: IVec3| BlockHit { pos, normal, point: pos.as_dvec3() + 0.5, inside: false };
        // 世界边界外面的方块不能挖、不能点（`Level.mayInteract`、`MultiPlayerGameMode`）
        let border = lv.border.bounds();
        match &a {
            Action::PlayerAction { action: PlayerAct::StartDestroyBlock | PlayerAct::MoveDestroyBlock, pos, .. } if !border.has_block(*pos) || self.guarded(*pos) => {
                self.mining = None;
                self.stop_destroy();
                return self.out;
            }
            Action::Dig { act, pos, .. } if *act != Dig::Abort && (!border.has_block(*pos) || self.guarded(*pos)) => return self.out,
            Action::UseItemOn { hit } if self.guarded(hit.pos) => {
                self.refused = Some(hit.pos);
                return self.out;
            }
            Action::UseItemOn { hit } if !border.has_block(hit.pos) => return self.out,
            // 挂着的东西和盔甲架打不动，右键照样能点；生物不归保护管（`skipAttackInteraction`）
            Action::Attack { entity: Pointed::Frame(i) } if lv.frames.get(*i).is_some_and(|f| self.guarded(f.pos)) => return self.out,
            Action::Attack { entity: Pointed::Stand(i) } if lv.stands.get(*i).is_some_and(|s| self.guarded(s.pos.floor().as_ivec3())) => return self.out,
            Action::Attack { entity: Pointed::Knot(p) } if self.guarded(*p) => return self.out,
            // 站在外面的生物不能打、不能点（`ServerGamePacketListenerImpl`）
            Action::Attack { entity } | Action::Interact { entity, .. } => {
                let at = match *entity {
                    Pointed::Mob(id) => b.mobs.find(id).map(|i| b.mobs.list[i].pos.floor().as_ivec3()),
                    Pointed::Frame(i) => lv.frames.get(i).map(|f| f.pos),
                    Pointed::Stand(i) => lv.stands.get(i).map(|s| s.pos.floor().as_ivec3()),
                    Pointed::Knot(p) => Some(p),
                    // 打玩家在 `Game::attack_player` 里判断
                    Pointed::Player(_) => None,
                };
                if at.is_some_and(|p| !border.has_block(p)) {
                    return self.out;
                }
            }
            _ => {}
        }
        match a {
            Action::PlayerInput { keys, aim, shift, look } => (self.keys, self.aim, self.shift, self.look) = (keys, aim, shift, look),
            Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos, direction } => {
                self.hit = Some(face(pos, direction));
                // 不管这一下做成了什么，按着的就是这一格：本地一侧以为告诉过了，不会再说
                self.mining = self.hit;
                self.out.instant = self.attack(p, inv, w, lv, b);
            }
            Action::PlayerAction { action: PlayerAct::MoveDestroyBlock, pos, direction } => self.mining = Some(face(pos, direction)),
            Action::PlayerAction { action: PlayerAct::AbortDestroyBlock, .. } => {
                self.mining = None;
                self.stop_destroy();
            }
            Action::Dig { act, pos, face } => {
                if p.mode != GameMode::Spectator {
                    self.dig(act, pos, face, p, inv, w, lv);
                }
            }
            Action::PlayerAction { action: PlayerAct::ReleaseUseItem, .. } => self.use_down = false,
            // 归 `menu` 管
            Action::PlayerAction { action: PlayerAct::DropItem | PlayerAct::DropAllItems | PlayerAct::SwapItemWithOffhand, .. } | Action::SetCarriedItem { .. } => {}
            Action::Attack { entity: Pointed::Player(id) } => (self.struck, self.out.instant) = (Some(id), true),
            Action::Attack { entity } => {
                if self.point(entity, DVec3::ZERO, lv, b) {
                    self.out.instant = self.attack(p, inv, w, lv, b);
                }
            }
            Action::Punch => {
                // 只是不接着挖，进度留着：挥空的间隔过了、准星又回到那一格，接着原来的进度
                self.mining = None;
                self.out.instant = self.attack(p, inv, w, lv, b);
            }
            Action::UseItemOn { hit } => {
                self.hit = Some(hit);
                self.start_use(p, inv, w, lv, b);
            }
            Action::UseItem => self.start_use(p, inv, w, lv, b),
            Action::Interact { entity, location } => {
                // 对着玩家右键没有事可做，接着用手里的东西（`Minecraft.startUseItem`）
                if self.point(entity, location, lv, b) || matches!(entity, Pointed::Player(_)) {
                    self.start_use(p, inv, w, lv, b);
                }
            }
            Action::PickItemFromBlock { pos } => {
                self.hit = Some(face(pos, IVec3::Y));
                self.pick_block(p, inv, w, lv);
            }
            // 世界选项的
            Action::ChangeDifficulty { .. } | Action::LockDifficulty { .. } | Action::SetGameRules { .. } => {}
            // 容器和界面的归 `menu`，[`crate::Game::act`] 先拿走了
            Action::ContainerClick { .. } | Action::ContainerClose { .. } | Action::ContainerButtonClick { .. } | Action::PlaceRecipe { .. } | Action::RenameItem { .. } | Action::ContainerSlotStateChanged { .. } | Action::SetCreativeModeSlot { .. } | Action::Ui(_) => {}
            Action::PickItemFromEntity { entity } => {
                if self.point(entity, DVec3::ZERO, lv, b) {
                    self.pick_block(p, inv, w, lv);
                }
            }
        }
        (self.hit, self.mob, self.thing) = (None, None, None);
        self.out
    }

    /// 动作指着的东西还在不在；在就记下来。
    fn point(&mut self, e: Pointed, at: DVec3, lv: &Level, b: &Beasts) -> bool {
        let there = match e {
            Pointed::Mob(id) => {
                self.mob = b.mobs.find(id);
                return self.mob.is_some();
            }
            // 打玩家由 [`crate::Game::act`] 先拿走；右键玩家没有反应
            Pointed::Player(_) => false,
            Pointed::Frame(i) => i < lv.frames.len(),
            Pointed::Stand(i) => i < lv.stands.len(),
            Pointed::Knot(_) => true,
        };
        self.thing = there.then_some((e, at));
        there
    }

    /// 一刻的开头：蓄力，接着吃手里的，喝下去的效果。返回 true = 正用着东西，这一刻别的动作都不理，也不走 [`Self::end`]。
    pub fn begin(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        self.strength += 1;
        let held = inv.selected_stack().map(|s| s.id);
        if held != self.strength_item {
            (self.strength_item, self.strength) = (held, 0);
        }
        self.eat(p, inv, w, lv, b.env.who);
        // 望远镜：松开右键、手里换了东西就放下（LivingEntity.updatingUsingItem）
        if let Some(off) = self.scoping
            && !(self.use_down && inv.hand(off).clone().is_some_and(|s| crate::wear::is_spyglass(s.id)))
        {
            self.scoping = None;
        }
        p.scoping = self.scoping.map_or(0, |off| if off { 2 } else { 1 });
        p.holding = self.eating.filter(|e| e.hold).map_or(0, |e| if e.off { 2 } else { 1 });
        p.held_for = self.eating.filter(|e| e.hold).map_or(0, |e| e.total() - e.left);
        p.mark_guarding(inv.selected_stack(), inv.offhand.clone());
        p.drawing_bow = p.holding != 0 && self.eating.is_some_and(|e| Stack::named("minecraft:bow", 1).is_some_and(|b| b.id == e.id));
        if self.scoping.is_some() {
            // 用着东西：别的键都不理，走路慢（和吃东西一样）
            p.vitals.using = true;
            return true;
        }
        // 吃着东西，别的键都不理（Minecraft.handleKeybinds）
        self.eating.is_some()
    }

    /// 一刻的结尾：按着的那格接着挖，执行事件交出的命令。
    pub fn end(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level) {
        self.check_dig(p, inv, w, lv);
        self.keep_digging(p, inv, w, lv);
        // 事件交出的玩家命令（挖、放、左右键里触发的）
        crate::bus::drain(p, inv, w, lv, &mut self.note);
        p.vitals.using = self.eating.is_some();
        p.tire(std::mem::take(&mut self.tired));
    }

    /// 左键一下。返回 true = 这一刻不接着挖。
    fn attack(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        self.start_attack(p, inv, w, lv, b)
    }

    /// 放下手里正用的：吃的、按住用的、望远镜（`LivingEntity.stopUsingItem`）。
    pub fn stop_eating(&mut self, p: &mut Player) {
        (self.eating, self.scoping) = (None, None);
        p.vitals.using = false;
    }

    /// LivingEntity.updateUsingItem / Consumable：松开、换了东西就停；每 4 刻嚼一下；吃完加饱食。
    fn eat(&mut self, p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, lv: &mut Level, who: u32) {
        let Some(mut e) = self.eating else { return };
        if !e.off && e.slot != inv.selected {
            self.stop_eating(p);
            return;
        }
        // 模组物品按住用：松手、用满了时交给行为；换了手上的东西就算了
        if e.hold {
            // 用了至少一刻，`holding` 却空了：挨打时停下的（盾牌坏了、被斧头停用）
            if e.left < e.total() && p.holding == 0 {
                self.stop_eating(p);
                return;
            }
            // 联机的客户端靠冷却知道盾牌被停用了（`BlocksAttacks.disable`）
            let Some(held) = inv.hand(e.off).clone().filter(|s| s.id == e.id && !(sim::blocking::raises(s) && p.cooldowns.is_on_cooldown(s))) else {
                self.stop_eating(p);
                return;
            };
            if self.use_down && e.left > 0 {
                // LivingEntity.updatingUsingItem：不管怎么用，每刻都算
                lv.notes.add(Trigger::UsingItem, || Done { item: Some(held.clone()), ..Done::default() });
                if let Some(b) = sim::item_behavior::of(e.id) {
                    b.on_use_tick(&held, p, lv, e.left);
                }
                e.left -= 1;
                self.eating = Some(e);
                return;
            }
            self.stop_eating(p);
            *inv.hand(e.off) = sim::item_use::release(p, who, lv, held, e.total() - e.left);
            return;
        }
        let Some(held) = inv.hand(e.off).clone().filter(|s| self.use_down && s.id == e.id) else {
            self.stop_eating(p);
            return;
        };
        let done = e.left <= 1;
        lv.notes.add(Trigger::UsingItem, || Done { item: Some(held.clone()), ..Done::default() });
        if let Some(b) = sim::item_behavior::of(e.id) {
            b.on_use_tick(&held, p, lv, e.left);
        }
        if !sim::item_behavior::still(e.id) && (done || e.total() - e.left > (e.total() as f32 * 0.21875) as u32 && e.left % 4 == 0) {
            let (a, b) = (p.vitals.rand(), p.vitals.rand());
            if !e.food.drink {
                self.events.push(Event::Crumbs { id: e.id, count: if done { 16 } else { 5 } });
                p.sound("entity.generic.eat", if a < 0.5 { 0.5 } else { 1.0 }, 1.0, 0.2);
            } else {
                let voice = if held.name() == "honey_bottle" { "item.honey_bottle.drink" } else { sim::item_behavior::of(held.id).map_or("entity.generic.drink", |b| b.drinking_sound()) };
                p.sound(voice, 0.5, 0.9 + b * 0.1, 0.0);
            }
        }
        e.left -= 1;
        self.eating = Some(e);
        if !done {
            return;
        }
        self.stop_eating(p);
        lv.notes.add(Trigger::ConsumeItem, || Done { item: Some(held.clone()), ..Done::default() });
        // 带行为的模组物品：finishUsingItem 能在默认结算前后做事、跳过它、换掉返回的物品（mod-item-actions design.md D5）
        if sim::item_behavior::of(held.id).is_some() {
            // 顺带吃掉的别的东西（便当袋里的）按它自己的食物属性算
            let own = |s: &Stack| if s.id == held.id { e.food } else { food(s.name()).unwrap_or(e.food) };
            let (out, mut cmds) = sim::item_use::finish(p, lv, held.clone(), &mut |p, _, s| eat_effects(p, w, s, &own(s)));
            let left = e.food.left.and_then(|n| Stack::named(n, 1));
            let (hand, extra) = sim::item_use::remainder(held.count, out, left, p.mode == GameMode::Creative);
            *inv.hand(e.off) = hand;
            if let Some(s) = extra
                && let Some(s) = s.clone().with(inv.add(s, false))
            {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
            }
            cmds.extend(sim::item_behavior::finish_using_stack(p, &held, lv));
            lv.events.extend(cmds.into_iter().map(sim::level::Event::Cmd));
            let hand = inv.hand(e.off).clone();
            *inv.hand(e.off) = crate::bus::use_item_finish(lv, &*w, p, inv, held, hand);
            return;
        }
        eat_effects(p, w, &held, &e.food);
        if p.mode != GameMode::Creative {
            // UseRemainder：碗、瓶子、桶
            inv.take(e.off, 1);
            if let Some(s) = e.food.left.and_then(|n| Stack::named(n, 1)) {
                let hand = inv.hand(e.off);
                if hand.is_none() {
                    *hand = Some(s);
                } else if inv.add(s.clone(), false) > 0 {
                    lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
        }
        let hand = inv.hand(e.off).clone();
        *inv.hand(e.off) = crate::bus::use_item_finish(lv, &*w, p, inv, held, hand);
    }

    fn hit_block(&self, w: &impl EditWorld) -> Option<BlockHit> {
        self.hit.filter(|h| at(w, h.pos) != AIR)
    }

    /// 右键展示框、盔甲架、绳结。
    fn use_thing(&mut self, p: &Player, shift: bool, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        let Some((t, at)) = self.thing else { return false };
        let creative = p.mode == GameMode::Creative;
        for off in [false, true] {
            let held = inv.hand(off).clone();
            let used = match t {
                Pointed::Frame(i) if i < lv.frames.len() => {
                    let (used, spent) = edit(w, lv, |e| e.use_frame(i, held));
                    if spent && !creative {
                        inv.take(off, 1);
                    }
                    used
                }
                Pointed::Stand(i) if i < lv.stands.len() => {
                    let now = edit(w, lv, |e| e.use_stand(i, held.clone(), at));
                    if let Some(now) = now {
                        *inv.hand(off) = if creative && now.is_none() { held.clone() } else { now };
                        self.swing(off);
                    }
                    // ArmorStand.interact：除了命名牌，客户端都当用掉了，放不上去的也不再往下用（盾牌举不起来）
                    if held.is_none_or(|s| s.name() != "name_tag") {
                        return true;
                    }
                    false
                }
                Pointed::Knot(k) => {
                    if held.is_some_and(|s| s.name() == "shears") { b.mobs.cut(Tie::Post(k), true) } else { b.mobs.use_knot(k, b.env.who, shift) }
                }
                _ => false,
            };
            if used {
                self.swing(off);
                return true;
            }
        }
        false
    }

    /// Player.attack：蓄力、暴击、疾跑击退、剑横扫、磨损。
    fn strike(&mut self, p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, b: &mut Beasts, i: usize) {
        let tool = inv.selected_stack();
        let name = tool.as_ref().map_or("", |t| t.name());
        let blow = self.blow(p);
        let crit = blow.crit;
        let all = b.mobs.enchantments.clone();
        let weapon = arms(tool.clone(), &all);
        // 同一刻换武器再出手，不能拿上一刻的装备给经验。
        let [feet, legs, chest, head] = inv.armor.clone();
        b.mobs.gear.insert(b.env.who, [tool.clone(), inv.offhand.clone(), feet, legs, chest, head]);
        let o = &b.mobs.list[i];
        let (id, at, this, grounded) = (o.id, o.bbox(), Being::mob(o), o.on_ground);
        let magic = blow.magic(&weapon, this, p);
        let damage = blow.damage + magic;
        if !b.mobs.hurt(&Sight(w), i, damage, b.env.who, Some(p.pos), KNOCK) {
            p.sound("entity.player.attack.nodamage", 1.0, 1.0, 0.0);
            return;
        }
        let push = blow.push(&weapon, this, p);
        self.push_off(p, push);
        b.mobs.push_back(i, push, ahead(p), grounded);
        let m = &b.mobs.list[i];
        if crit {
            let puff = sim::level::Event::Puff { kind: "crit", pos: m.pos + DVec3::Y * m.height() * 0.6, spread: DVec3::splat(m.width() * 0.5), count: 12 };
            b.mobs.out.events.push(puff);
        }
        if magic > 0.0 {
            b.mobs.out.events.push(magic_crit(&at));
        }
        if blow.sweeps(p, name) {
            self.sweep_mobs(p, inv, w, b, &at, id, &blow);
            self.swept = Some(Swept { at, id, blow, tool: tool.clone() });
        }
        struck_mob(b.env.who, p, inv, &Sight(w), b.mobs, id, &active(&weapon, tool, &all));
        self.follow_through(p, inv, &blow, name);
    }

    /// 这一下的蓄力、暴击、疾跑击退、伤害；蓄力从头来。武器的数值是上一次 [`crate::gear::Gear::tick`] 记下的，
    /// 和修饰符一起换：刚换了格子就打，算的还是原来那件（原版的属性在 `detectEquipmentUpdates` 里才换）。
    pub(crate) fn blow(&mut self, p: &Player) -> Blow {
        let own = &p.vitals;
        let (damage, speed) = own.weapon;
        let speed = own.attribute(attribute::ATTACK_SPEED, speed as f64 - 4.0, 1.0).map_or(speed, |v| v as f32);
        let k = ((self.strength as f32 + 0.5) * speed / 20.0).min(1.0);
        self.strength = 0;
        let strong = k > 0.9;
        let dash = strong && p.sprinting;
        let crit = strong && p.fall_distance > 0.0 && !p.on_ground && p.water <= 0.0 && !p.flying && !p.sprinting;
        // 力量：每级 +3（加在冷却折算之前，和武器伤害一起算）
        // 虚弱：每级 −4，最低 0（MobEffects.WEAKNESS，mod-effects-particles D14）
        let bonus = own.attack_bonus();
        let damage = own.attribute(attribute::Attribute::AttackDamage, (damage - 1.0 + bonus) as f64, 1.0).map_or((damage + bonus).max(0.0), |v| v as f32);
        let raw = damage;
        let damage = damage * (0.2 + k * k * 0.8) * if crit { 1.5 } else { 1.0 };
        Blow { damage, raw, charge: k, strong, dash, crit }
    }

    /// 横扫带到的动物。`at` = 正中那一个的身体，`id` 是它的编号。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sweep_mobs(&self, p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, b: &mut Beasts, at: &sim::Aabb, id: u32, blow: &Blow) {
        let (tool, all) = (inv.selected_stack(), b.mobs.enchantments.clone());
        let weapon = arms(tool.clone(), &all);
        let acts = active(&weapon, tool, &all);
        let near = at.inflate(SWEEP);
        for j in 0..b.mobs.list.len() {
            let o = &b.mobs.list[j];
            if o.id != id && Some(o.id) != b.ride && !o.has(sim::mob::flag::TAME) && o.pos.distance_squared(p.pos) < 9.0 && o.bbox().intersects(&near) {
                let (id, this, grounded) = (o.id, Being::mob(o), o.on_ground);
                let damage = blow.swept(&weapon, this, p);
                if b.mobs.hurt(&Sight(w), j, damage, b.env.who, Some(p.pos), KNOCK) {
                    b.mobs.push_back(j, KNOCK, ahead(p), grounded);
                    struck_mob(b.env.who, p, inv, &Sight(w), b.mobs, id, &acts);
                }
            }
        }
    }

    /// 把人推开了，自己慢下来、不再疾跑（`Player.causeExtraKnockback`）。
    fn push_off(&self, p: &mut Player, push: f64) {
        if push > 0.0 {
            p.delta.x *= 0.6;
            p.delta.z *= 0.6;
            p.sprinting = false;
        }
    }

    /// 打中以后自己这边的：疾跑停下、响声、体力、磨损。
    pub(crate) fn follow_through(&mut self, p: &mut Player, inv: &mut Inventory, blow: &Blow, name: &str) {
        let Blow { strong, dash, crit, .. } = *blow;
        let (tool, sweep) = (inv.selected_stack(), blow.sweeps(p, name));
        if dash {
            p.sound("entity.player.attack.knockback", 1.0, 1.0, 0.0);
        }
        p.sound(match (crit, sweep, strong) {
            (true, ..) => "entity.player.attack.crit",
            (_, true, _) => "entity.player.attack.sweep",
            (_, _, true) => "entity.player.attack.strong",
            _ => "entity.player.attack.weak",
        }, 1.0, 1.0, 0.0);
        p.tire(0.1);
        if p.mode != GameMode::Creative
            && let Some(t) = tool.filter(|t| t.durability() > 0)
            && let n @ 1.. = sim::item::damage_per_attack(&t)
        {
            let left = p.wear(t, n);
            if left.is_none() {
                self.events.push(Event::Sound("entity.item.break"));
            }
            *inv.hand(false) = left;
        }
    }

    /// 对动物做完一件事，手里的东西怎么变。返回 false = 没反应。
    fn settle(&mut self, p: &Player, inv: &mut Inventory, lv: &mut Level, off: bool, used: sim::mob::Used) -> bool {
        use sim::mob::Used;
        let creative = p.mode == GameMode::Creative;
        let held = inv.hand(off).clone();
        let got = match used {
            Used::Pass => return false,
            Used::Spend if !creative => {
                inv.take(off, 1);
                None
            }
            Used::Wear if !creative => {
                *inv.hand(off) = held.and_then(|t| lv.wear(t, 1));
                None
            }
            Used::Spend | Used::Wear | Used::Done | Used::Open(_) => None,
            Used::Trade(n) => {
                if !creative {
                    inv.take(off, 1);
                }
                Stack::named(n, 1)
            }
            Used::Give(n) => Stack::named(n, 1),
            Used::Ride(id) => {
                self.events.push(Event::Ride(id));
                None
            }
        };
        if let Some(s) = got {
            let hand = inv.hand(off);
            if hand.is_none() {
                *hand = Some(s);
            } else if inv.add(s.clone(), creative) > 0 {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
            }
        }
        true
    }

    /// 右键点动物。返回 true = 有反应，不再往下走。
    #[allow(clippy::too_many_arguments)]
    fn touch(&mut self, p: &mut Player, shift: bool, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts, i: usize) -> bool {
        for off in [false, true] {
            let held = inv.hand(off).clone();
            if off && held.is_none() {
                continue;
            }
            let used = b.mobs.interact(i, held.clone().map(|s| s.name()), &b.env, &|q| at(&*w, q));
            let id = b.mobs.list[i].id;
            let note = |lv: &mut Level, item| lv.notes.add(Trigger::PlayerInteracted, || Done { item, who: vec![EntityId::Mob(id)], ..Done::default() });
            if let sim::mob::Used::Open(key) = used {
                self.events.push(Event::Open(sim::uses::Menu::Entity(id, key)));
            }
            if self.settle(p, inv, lv, off, used) {
                // 骑上、让坐下这些没用到手里东西的算空手（InteractionResult.withoutItem）
                use sim::mob::Used;
                note(lv, held.filter(|_| matches!(used, Used::Spend | Used::Wear | Used::Trade(_))));
                self.swing(off);
                return true;
            }
            // 模组物品的 interactLivingEntity（mod-item-actions design.md D3）
            let mut now = held.clone();
            if let Some(x) = edit(w, lv, |e| e.mod_item_interact(&mut now, p, off, shift, &mut b.mobs.list[i])) {
                *inv.hand(off) = now;
                if x.result.consumes_action() {
                    note(lv, held);
                    if x.result == InteractionResult::Success {
                        self.swing(off);
                    }
                    if let Some(m) = x.open {
                        self.events.push(Event::Open(m));
                    }
                    return true;
                }
            }
        }
        false
    }

    /// 手里是刷怪蛋、能扔的蛋：放出来、扔出去。
    fn release(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts, off: bool, hit: Option<BlockHit>) -> bool {
        let Some(s) = inv.hand(off).clone() else { return false };
        if let Some(kind) = sim::mob::Kind::of_spawn_egg(s.name()) {
            let Some(h) = hit else { return false };
            // 点在没有碰撞的方块（草）上就放在那一格
            let c = if reg().collision(at(w, h.pos)).is_empty() { h.pos } else { h.pos + h.normal };
            let cold = w.climate(c.x, c.z).cold(c.y);
            // 生物生成事件（刷怪蛋）：取消了不放、不扣刷怪蛋
            let who = crate::bus::actor(p, inv);
            if b.mobs.spawn_egg(&Sight(&*w), &b.env, &who, kind, c.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), cold).is_none() {
                return false;
            }
        } else if let Some(k) = crate::wear::armor_slot(s.id) {
            // Equipable.swapWithEquipmentSlot：一模一样的不换；身上原来那件到手里（创造模式身上空着时手里的不少）
            if inv.armor[k].clone().is_some_and(|a| a.same(&s)) || p.mode != GameMode::Creative && crate::wear::bound(&inv.armor[k], lv) {
                return false;
            }
            let old = inv.armor[k].replace(s.with(1).unwrap_or(s));
            if old.is_some() || p.mode != GameMode::Creative {
                *inv.hand(off) = old;
            }
            self.swing(off);
            return true;
        } else if crate::wear::is_spyglass(s.id) {
            // SpyglassItem.use：startUsingItem，按住右键一直举着（UseAnim.SPYGLASS），不挥手
            self.scoping = Some(off);
            return true;
        } else if s.name() == "elytra" {
            // Equippable：右键穿上，身上原来那件换到手里；绑定诅咒的换不下来
            if p.mode != GameMode::Creative && crate::wear::bound(&inv.armor[2], lv) {
                return false;
            }
            let old = inv.wear_wings(s);
            *inv.hand(off) = old;
            p.sound("item.armor.equip_elytra", 1.0, 1.0, 0.0);
            self.swing(off);
            return true;
        } else if s.name() == "firework_rocket" {
            if p.gliding > 0 {
                lv.launch(p.pos, None, &s, b.env.who);
                // 牵着的带不上天
                b.mobs.cut(Tie::Hand(b.env.who), p.mode != GameMode::Creative);
            } else {
                let Some(h) = hit else { return false };
                lv.launch(h.point + h.normal.as_dvec3() * 0.15, None, &s, 0);
            }
        } else if matches!(s.name(), "item_frame" | "glow_item_frame" | "armor_stand") {
            let Some(h) = hit else { return false };
            let done = if s.name() == "armor_stand" {
                let c = if reg().state(at(w, h.pos)).flag(world::blocks::flag::REPLACEABLE) { h.pos } else { h.pos + h.normal };
                h.normal.y >= 0 && edit(w, lv, |e| e.put_stand(c, p.y_rot))
            } else {
                let (c, dir) = frame_spot(h.pos, h.normal);
                edit(w, lv, |e| e.hang(c, dir, s.name() == "glow_item_frame"))
            };
            if !done {
                return false;
            }
        } else if s.name() == "map" {
            let id = lv.add_map(Map::new(p.pos.x, p.pos.z, 0));
            p.sound("ui.cartography_table.take_result", 1.0, 1.0, 0.0);
            let new = Stack::named("filled_map", 1).map(|m| Stack { tag: id, ..m });
            if p.mode != GameMode::Creative {
                inv.take(off, 1);
            }
            if inv.hand(off).is_none() {
                *inv.hand(off) = new;
            } else if let Some(m) = new
                && inv.add(m.clone(), false) > 0
            {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: m });
            }
            self.swing(off);
            return true;
        } else if s.name() == "carrot_on_a_stick" {
            if !b.ride.is_some_and(|id| b.mobs.spur(id)) {
                return false;
            }
            if p.mode != GameMode::Creative {
                *inv.hand(off) = p.wear(s, 7);
                if inv.hand(off).is_none() {
                    self.events.push(Event::Sound("entity.item.break"));
                }
            }
            self.swing(off);
            return true;
        } else {
            let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
            if !b.mobs.throw_egg(s.name(), eye, p.look_vector().as_dvec3()) {
                return false;
            }
        }
        if p.mode != GameMode::Creative {
            inv.take(off, 1);
        }
        self.swing(off);
        self.events.push(if off { Event::ItemUsedOff } else { Event::ItemUsed });
        true
    }

    fn start_attack(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        if p.mode == GameMode::Spectator {
            return true;
        }
        if let Some(i) = self.mob {
            // 攻击实体事件（mod-interaction-events D4）：取消了这一下不生效，冷却照样重置（MultiPlayerGameMode.attack）
            let from = lv.events.len();
            let stopped = crate::bus::attack_entity(lv, &*w, p, inv, &b.mobs.list[i]);
            crate::bus::edits_now(from, p, inv, w, lv);
            if stopped {
                self.strength = 0;
            } else {
                // 两刻之间也能改规则再出手，致死和横扫当场算掉落，等 mob_tick 再同步就晚了。
                b.mobs.world.drops = lv.game_rules.on(sim::gamerules::Rule::MOB_DROPS);
                self.strike(p, inv, &*w, b, i);
            }
            self.events.push(Event::ResetSwap);
            self.events.push(Event::Swing);
            return true;
        }
        if let Some((t, _)) = self.thing {
            let creative = p.mode == GameMode::Creative;
            match t {
                Pointed::Frame(i) if i < lv.frames.len() => edit(w, lv, |e| e.hit_frame(i, creative)),
                Pointed::Stand(i) if i < lv.stands.len() => edit(w, lv, |e| e.hit_stand(i, creative)),
                Pointed::Knot(k) => {
                    b.mobs.cut(Tie::Post(k), !creative);
                }
                _ => {}
            }
            self.strength = 0;
            self.events.push(Event::ResetSwap);
            self.events.push(Event::Swing);
            return true;
        }
        match self.hit_block(w) {
            Some(h) => {
                self.start_destroy(p, inv, w, lv, h);
                self.events.push(Event::Swing);
                at(w, h.pos) == AIR
            }
            None => {
                self.out.missed = p.mode != GameMode::Creative;
                self.strength = 0;
                self.events.push(Event::ResetSwap);
                self.events.push(Event::Swing);
                false
            }
        }
    }

    /// `lv`、`w`、`pos` 给挖掘速度事件用（mod-interaction-events D5）。
    fn destroy_progress(&self, p: &Player, inv: &Inventory, id: BlockId, lv: &mut Level, w: &impl EditWorld, pos: IVec3) -> f32 {
        let b = reg().block(id);
        let h = world::branch::of(id).map_or(b.hardness, sim::timber::hardness);
        if h < 0.0 {
            return 0.0;
        }
        // 挖掘速度事件：生存模式、有人订阅时才算速度、触发；没人订阅时硬度 0 照旧直接返回 1
        let ask = p.mode != GameMode::Creative && lv.hooks.has::<sim::hooks::BreakSpeed>();
        if h == 0.0 && !ask {
            return 1.0;
        }
        let tool = inv.selected_stack();
        // Player.getDestroySpeed：挖掘效率只加给比空手快的工具
        let own = |a| p.vitals.attribute(a, 0.0, 1.0).map(|v| v as f32);
        let bare = mine_speed(tool.clone(), id);
        let bare = if bare > 1.0 { bare + own(attribute::MINING_EFFICIENCY).unwrap_or(0.0) } else { bare };
        let mut speed = bare * p.dig_factor() * own(attribute::BLOCK_BREAK_SPEED).unwrap_or(1.0);
        if p.eye_water {
            match own(attribute::SUBMERGED_MINING_SPEED) {
                Some(k) => speed *= k,
                None => speed /= 5.0,
            }
        }
        if !p.on_ground {
            speed /= 5.0;
        }
        if ask {
            match crate::bus::break_speed(lv, w, p, inv, id, pos, speed) {
                Some(s) => speed = s,
                None => return 0.0,
            }
            if h == 0.0 {
                return 1.0;
            }
        }
        let modifier = if can_harvest(tool, id) { 30.0 } else { 100.0 };
        speed / h / modifier
    }

    fn destroy(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, pos: IVec3) {
        let id = at(w, pos);
        if id == AIR {
            return;
        }
        let creative = p.mode == GameMode::Creative;
        let tool = inv.selected_stack();
        // 瞬间熔炼、草帽是掉落事件的处理器（sim::hooks 的遗留处理器），从 Actor 读效果和头盔格
        let who = crate::bus::actor(p, inv);
        let dug = edit(w, lv, |e| e.dig(pos, &who));
        // 破坏方块事件取消了：方块还在，不扣耐久、不加疲劳
        if !dug {
            self.stop_destroy();
            return;
        }
        if !creative && can_harvest(tool.clone(), id) {
            self.tired += 0.005;
        }
        // Item.mineBlock：工具磨损
        if !creative
            && let Some(t) = tool.filter(|t| t.durability() > 0)
            && let n @ 1.. = sim::item::damage_per_block(&t, id)
        {
            let left = lv.wear(t.clone(), n);
            if left.is_none() {
                self.events.push(Event::Sound("entity.item.break"));
            }
            *inv.hand(false) = left;
        }
    }

    fn start_destroy(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, h: BlockHit) {
        let pos = h.pos;
        let fresh = !self.destroying || !self.same_target(inv, pos);
        if p.mode == GameMode::Creative || fresh {
            if self.destroying && p.mode != GameMode::Creative {
                self.tell(Dig::Abort, self.destroy_pos, h.normal);
            }
            self.tell(Dig::Start, pos, h.normal);
        }
        // 只在刚按下、或者换了目标时
        if fresh {
            // 左键方块事件：取消了就不开始挖
            let mut ev = sim::hooks::LeftClickBlock { pos, state: at(w, pos), actor: &crate::bus::actor(p, inv), cancel: false };
            let from = lv.events.len();
            let stopped = crate::bus::fire::<sim::hooks::LeftClickBlock>(lv, w, &mut ev);
            crate::bus::edits_now(from, p, inv, w, lv);
            if stopped {
                return;
            }
        }
        if p.mode == GameMode::Creative {
            // 创造模式拿着剑不破坏方块
            if inv.selected_stack().is_some_and(|s| s.name().ends_with("_sword") || matches!(s.name(), "trident" | "mace")) {
                return;
            }
            self.destroy(p, inv, w, lv, pos);
            self.destroy_delay = 5;
        } else if !self.destroying || !self.same_target(inv, pos) {
            edit(w, lv, |e| e.attack(pos));
            let id = at(w, pos);
            if id != AIR && self.destroy_progress(p, inv, id, lv, &*w, pos) >= 1.0 {
                self.destroy(p, inv, w, lv, pos);
            } else {
                self.destroying = true;
                self.destroy_pos = pos;
                self.destroy_item = inv.selected_stack().map(|s| s.id);
                self.progress = 0.0;
                self.destroy_ticks = 0;
                // addBreakingBlockEffects（开始挖时也敲一下）
                if id != AIR {
                    self.events.push(Event::Hit { pos, id, face: h.normal, destroy_ticks: u32::MAX });
                }
            }
        }
    }

    fn same_target(&self, inv: &Inventory, pos: IVec3) -> bool {
        pos == self.destroy_pos && inv.selected_stack().map(|s| s.id) == self.destroy_item
    }

    /// 返回 true 表示这一刻有动作（原版 continueDestroyBlock 返回 true 时挥手）。
    fn continue_destroy(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, h: BlockHit) -> bool {
        let pos = h.pos;
        if self.destroy_delay > 0 {
            self.destroy_delay -= 1;
            true
        } else if p.mode == GameMode::Creative {
            self.destroy_delay = 5;
            self.tell(Dig::Start, pos, h.normal);
            self.destroy(p, inv, w, lv, pos);
            true
        } else if self.same_target(inv, pos) {
            let id = at(w, pos);
            if id == AIR {
                self.destroying = false;
                return false;
            }
            self.progress += self.destroy_progress(p, inv, id, lv, &*w, pos);
            self.events.push(Event::Hit { pos, id, face: h.normal, destroy_ticks: self.destroy_ticks });
            self.destroy_ticks += 1;
            if self.progress >= 1.0 {
                self.destroying = false;
                self.tell(Dig::Stop, pos, h.normal);
                self.destroy(p, inv, w, lv, pos);
                self.progress = 0.0;
                self.destroy_ticks = 0;
                self.destroy_delay = 5;
            }
            true
        } else {
            self.start_destroy(p, inv, w, lv, h);
            true
        }
    }

    fn stop_destroy(&mut self) {
        if self.destroying {
            self.tell(Dig::Abort, self.destroy_pos, IVec3::NEG_Y);
            self.destroying = false;
            self.progress = 0.0;
            self.events.push(Event::ResetSwap);
        }
    }

    fn start_use(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) {
        self.use_down = true;
        if self.destroying {
            return;
        }
        let shift = self.shift;
        self.out.delay = Some(4);
        if p.mode == GameMode::Spectator {
            return;
        }
        let creative = p.mode == GameMode::Creative;
        // 规则 rightclicks.json / placeevents.json
        // 右键方块事件：在主手、副手之前触发一次，取消了两只手都不处理。
        // NeoForge 的 RightClickBlock 在物品 useOn 之前，所以在扳手拉线、拴绳点栅栏之前。
        // 指着动物、展示框这些时 hit_block 是 None，不触发
        if let Some(h) = self.hit_block(w) {
            let mut ev = sim::hooks::UseItemOn { pos: h.pos, state: at(w, h.pos), face: h.normal, point: h.point, inside: h.inside, actor: &crate::bus::actor(p, inv), cancel: false };
            if crate::bus::fire_near::<sim::hooks::UseItemOn>(lv, w, Some(b.mobs), &mut ev) {
                // 当场执行，同一刻再右键看到的就是新的样子（NeoForge 的处理器是直接改世界的）
                crate::bus::drain(p, inv, w, lv, &mut self.note);
                return;
            }
        }
        // 手被模组占着：不碰方块、展示框这些；指着动物的留给下面的右键实体事件
        if inv.hands.busy && self.mob.is_none() {
            return;
        }
        let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
        // 右键实体事件（mod-interaction-events D4）：取消了生物不反应，照没点到往下走
        if let Some(i) = self.mob {
            let busy = inv.hands.busy;
            if crate::bus::entity_interact(lv, &*w, p, inv, b.mobs, i) {
                crate::bus::drain(p, inv, w, lv, &mut self.note);
                // 模组把东西拿上手、放下了，这一下就用掉了；拿走、放回的动物也当场算数
                if busy || inv.hands.busy {
                    b.mobs.run_level_cmds(lv);
                    self.mob = None;
                    return;
                }
            } else if busy || self.touch(p, shift, inv, w, lv, b, i) {
                return;
            }
        }
        if self.use_thing(p, shift, inv, w, lv, b) {
            return;
        }
        let hit = self.hit_block(w);
        // LeadItem.useOn、FenceBlock：牵着动物点栅栏
        if let Some(h) = hit
            && inv.selected_stack().is_none_or(|s| s.name() == "lead")
            && reg().tag(at(w, h.pos), "fences")
            && b.mobs.tie(h.pos, b.env.who)
        {
            self.events.push(Event::Swing);
            return;
        }
        // 使用物品事件：没指着方块、手里有东西时触发一次（主手有东西算主手，否则算副手），取消了这次不用
        let ready = |s: &Stack| !p.cooldowns.is_on_cooldown(s);
        if hit.is_none()
            && let Some((off, item)) = inv.selected_stack().filter(ready).map(|s| (false, s)).or(inv.offhand.clone().filter(ready).map(|s| (true, s)))
        {
            let mut ev = sim::hooks::UseItem { off, item, actor: &crate::bus::actor(p, inv), cancel: false };
            if crate::bus::fire::<sim::hooks::UseItem>(lv, w, &mut ev) {
                return;
            }
        }
        let (yaw, pitch, look) = (p.y_rot, p.x_rot, self.look);
        let make = |h: BlockHit| Use { pos: h.pos, face: dir_of(h.normal), point: h.point, inside: h.inside, yaw, pitch, shift };
        // MultiPlayerGameMode.performUseItemOn：潜行且手里有东西时不理会方块自己的反应
        // NeoForge：两只手的东西都 doesSneakBypassUse（空手算）就照样走方块的反应（沉浸工程的锤子、螺丝刀、勘探工具）
        let bypass = |s: Option<Stack>| s.is_none_or(|s| matches!(s.name(), "hammer" | "ie_screwdriver" | "survey_tools"));
        let skip = shift && (inv.selected_stack().is_some() || inv.offhand.is_some()) && !(bypass(inv.selected_stack()) && bypass(inv.offhand.clone()));
        for off in [false, true] {
            let before = inv.hand(off).clone();
            let mut held = before.clone();
            // 冷却中的东西等于没拿：方块自己的反应照走（ServerPlayerGameMode.useItemOn、useItem）
            let cooling = before.clone().is_some_and(|s| p.cooldowns.is_on_cooldown(&s));
            let bar: [_; 9] = std::array::from_fn(|i| inv.items[i].clone());
            let seated = p.riding && b.ride.is_none();
            let mut hand = Hand { held: &mut held, creative, hungry: p.can_eat(false), ate: None, eye, give: Vec::new(), hotbar: (!off).then_some(bar.clone()), seated, meal: None, bag: (!off).then_some(inv.items.clone()), shift, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: inv.selected, effects: Vec::new() };
            let mut placed = None;
            let mut meal = None;
            let mut open_toolbox = false;
            let mut open_manual = false;
            let mut open_survey = None;
            let mut open_projector = false;
            // 模组物品的行为（mod-item-actions design.md D2）：问过没有，最后挥不挥手
            let (mut modded, mut swing) = (false, true);
            // 放置事件在 Edits::place_as 里触发
            let who = crate::bus::actor(p, inv);
            let items = crate::bus::items_of(inv);
            let mut route = Route::Item;
            let by = b.env.who;
            let did = edit(w, lv, |e| {
                e.by = by;
                if let Some(h) = hit {
                    let u = make(h);
                    if !skip && (!off || hand.held.is_some()) {
                        let d = e.use_block(&u, &mut hand);
                        if d != Did::Pass {
                            route = Route::Block;
                            return Some(d);
                        }
                    }
                    if cooling {
                        return Some(Did::Pass);
                    }
                    // ToolboxItem.useOn：潜行放成工具箱方块（东西带进去）
                    if shift
                        && let Some(s) = hand.held.clone()
                        && s.name() == "toolbox"
                    {
                        let Some(pos) = e.toolbox_place(s, u) else { return Some(Did::Done) };
                        placed = Some((pos, e.get(pos)));
                        hand.spend();
                        return Some(Did::Done);
                    }
                    // 模组物品的 useOn：Fail 时整次右键结束，Pass 时接着往下（方块物品照常放）
                    if let Some(x) = e.mod_item_use_on(&u, hand.held, p, off) {
                        (modded, swing) = (true, x.result != InteractionResult::Consume);
                        if x.eat {
                            meal = eat_mod(hand.held.clone(), off);
                        } else if let Some(t) = x.hold {
                            meal = hold_mod(hand.held.clone(), off, t);
                        }
                        match x.result {
                            InteractionResult::Success | InteractionResult::Consume => return Some(x.open.map_or(Did::Done, Did::Open)),
                            InteractionResult::Fail => return None,
                            InteractionResult::Pass | InteractionResult::TryEmptyHand => {}
                        }
                    }
                    if hand.held.is_some() {
                        match e.use_item_on(&u, &mut hand) {
                            // FireChargeItem.useOn 点不着时返回 FAIL，不再试另一只手。
                            Did::Pass if hand.held.as_ref().is_some_and(|s| s.name() == "fire_charge") => return None,
                            Did::Pass => {}
                            d => return Some(d),
                        }
                    }
                    // BlockItemBalloon.useOn：潜行 = 高度 +1；不潜行照常放，再往上挪那么多格
                    if let Some(s) = hand.held.clone()
                        && s.name() == "balloon"
                    {
                        if shift {
                            *hand.held = Some(sim::tech::balloon::next_offset(s));
                            return Some(Did::Done);
                        }
                        placed = e.balloon_place(s.id, sim::tech::balloon::offset(&s), u, &p.bbox());
                        if placed.is_some() {
                            hand.spend();
                            return Some(Did::Done);
                        }
                        return None;
                    }
                    if let Some(s) = hand.held.clone() {
                        let powder = s.name() == "powder_snow_bucket";
                        let item = if powder { reg().default_of("powder_snow").unwrap_or(AIR) } else { s.id };
                        if (powder || reg().as_block(item).is_some()) && !matches!(s.name(), "lily_pad" | "frogspawn") {
                            placed = e.place_as(item, u, &who);
                            if let Some((pos, _)) = placed {
                                e.unpack(pos, s);
                                if powder { hand.trade(Stack::named("bucket", 1)) } else { hand.spend() }
                                return Some(Did::Done);
                            }
                            if food(s.name()).is_none() {
                                return None; // 放不下去：不轮到副手（BlockItem 返回 FAIL）
                            }
                        }
                    }
                }
                if cooling {
                    return Some(Did::Pass);
                }
                // Item.use：桶、睡莲叶，准星可以指着水
                route = Route::Air;
                let Some(s) = hand.held.clone() else { return Some(Did::Pass) };
                // 指着空处的在进来之前触发过了
                if hit.is_some() && e.post::<sim::hooks::UseItem>(&mut sim::hooks::UseItem { off, item: s.clone(), actor: &who, cancel: false }) {
                    return Some(Did::Done);
                }
                // 模组物品的 use：带行为的不再往下按名字找；没有结果时轮到另一只手
                if let Some(x) = e.mod_item_use_with(hand.held, p, b.env.who, off, shift, Some(&items)) {
                    (modded, swing) = (true, x.result != InteractionResult::Consume);
                    if x.eat {
                        meal = eat_mod(hand.held.clone(), off);
                    } else if let Some(t) = x.hold {
                        meal = hold_mod(hand.held.clone(), off, t);
                    }
                    if !x.result.consumes_action() {
                        return Some(Did::Pass);
                    }
                    return Some(x.open.map_or(Did::Done, Did::Open));
                }
                // BlockItemBalloon.use：对着空中放在眼前那格（潜行 = 高度 +1）
                if s.name() == "balloon" {
                    if shift {
                        *hand.held = Some(sim::tech::balloon::next_offset(s));
                        return Some(Did::Done);
                    }
                    if e.balloon_air(hand.eye, p.look_vector().as_dvec3(), sim::tech::balloon::offset(&s)) {
                        hand.spend();
                        return Some(Did::Done);
                    }
                    return Some(Did::Pass);
                }
                // ToolboxItem.use：开界面
                if s.name() == "toolbox" {
                    open_toolbox = true;
                    return Some(Did::Done);
                }
                // ManualItem.use：翻开工程师手册
                if s.name() == "manual" {
                    open_manual = true;
                    return Some(Did::Done);
                }
                // 沉浸原油 ProjectorItem.use
                if s.name() == "projector" {
                    open_projector = sim::tech::projector::use_air(&mut hand);
                    return Some(Did::Done);
                }
                // ItemCraftingFormula.use：潜行右键清空公式
                if s.name() == "crafting_formula" && hand.shift {
                    *hand.held = hand.held.take().map(|h| Stack { tag: 0, ..h }.without_tech());
                    return Some(Did::Done);
                }
                // SurveyResultItem.use：扫描图才开界面
                if s.name() == "survey_result" && matches!(s.tech(), Some(sim::tech::ItemData::Survey(sim::tech::reservoir::Survey::Scan { .. }))) {
                    open_survey = Some(s.clone());
                    return Some(Did::Done);
                }
                // WirecutterItem.use：剪掉准星对着的那根电线，线圈收进背包（removeInsertAndDropConnection）
                if s.name() == "wirecutter" {
                    let reach = if creative { 5.0 } else { 4.5 };
                    if let Some(c) = e.ie_cut_looked(hand.eye, p.look_vector().as_dvec3(), reach, creative) {
                        hand.give.push(c);
                        if !creative {
                            hand.wear(e.lv);
                        }
                    }
                    return Some(Did::Done);
                }
                if let Some(f) = food(s.name()).filter(|f| p.can_eat(f.always)) {
                    meal = Some(Eating { off, id: s.id, left: f.ticks, food: f, slot: 0, hold: false });
                    return Some(Did::Done);
                }
                // Item.use：带 `blocks_attacks` 的举起来，松手才放下（有行为的物品在 `ItemBehaviour::use_item` 里）
                if sim::blocking::raises(&s) {
                    meal = hold_mod(hand.held.clone(), off, sim::blocking::USE_DURATION);
                    return Some(Did::Done);
                }
                let source = match s.name() {
                    "bucket" | "glass_bottle" | "lily_pad" | "frogspawn" => {
                        let (from, dir, range) = ray(p, 1.0, reach(p), look);
                        pick_fluid(&*e, from, dir, range, true)
                    }
                    "water_bucket" | "lava_bucket" => hit,
                    n if world::reg().mod_bucket(n).is_some() => hit,
                    _ => return Some(Did::Pass),
                };
                let Some(h) = source else { return Some(Did::Pass) };
                if s.name().ends_with("bucket") || s.name() == "glass_bottle" || world::reg().mod_bucket(s.name()).is_some() {
                    // `Level.mayInteract`
                    if !e.lv.border.bounds().has_block(h.pos) || self.guarded(h.pos) {
                        return Some(Did::Pass);
                    }
                    return Some(if e.use_bucket(h.pos, h.normal, &mut hand) { Did::Done } else { Did::Pass });
                }
                let u = Use { pos: h.pos + IVec3::Y, ..make(h) };
                placed = e.place_as(s.id, u, &who);
                if placed.is_some() {
                    hand.spend();
                }
                Some(if placed.is_some() { Did::Done } else { Did::Pass })
            });
            let (give, hotbar, ate, dish) = (std::mem::take(&mut hand.give), hand.hotbar, hand.ate, hand.meal);
            if let Some((k, a)) = hand.say.take() {
                self.events.push(Event::Say(k, a));
            }
            if hand.hurt.1 > 0.0 {
                p.hurt_in(&Sight(&*w), hand.hurt.0, hand.hurt.1);
            }
            for (e, t, a) in std::mem::take(&mut hand.effects) {
                p.affect(e, t, a);
            }
            if meal.is_some() {
                if modded {
                    // 行为开始吃之前对这叠东西的改动要留下
                    *inv.hand(off) = held;
                }
                self.eating = meal.map(|e| Eating { slot: inv.selected, ..e });
                // Minecraft.startUseItem：`useItem` 成了就 `itemUsed`，手先落下去再抬起来
                if route == Route::Air {
                    self.events.push(if off { Event::ItemUsedOff } else { Event::ItemUsed });
                }
                return;
            }
            if open_toolbox {
                self.events.push(Event::Toolbox((!off).then_some(inv.selected)));
                return;
            }
            if open_manual {
                self.events.push(Event::Manual);
                return;
            }
            if open_projector {
                self.events.push(Event::Projector(off));
                return;
            }
            if let Some(s) = open_survey {
                self.events.push(Event::Survey(s));
                return;
            }
            match hotbar.filter(|b| *b != bar) {
                Some(b) => inv.items[..9].clone_from_slice(&b),
                None => *inv.hand(off) = held.clone(),
            }
            // 装满的桶：留在手里，或者放进了物品栏
            let got = held.clone().filter(|_| held != before).or(give.last().cloned());
            for s in give {
                let left = inv.add(s.clone(), creative);
                if let Some(s) = s.with(left) {
                    lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            match did {
                None => return,
                Some(Did::Pass) if !cooling && self.release(p, inv, w, lv, b, off, hit) => {
                    // SpawnEggItem.useOn
                    if let Some(h) = hit.filter(|_| before.clone().is_some_and(|s| sim::mob::Kind::of_spawn_egg(s.name()).is_some())) {
                        note_use(lv, &*w, h, before, inv.hand(off).clone(), Route::Item);
                    }
                    return;
                }
                Some(Did::Pass) => continue,
                Some(Did::Open(m)) => self.events.push(Event::Open(m)),
                Some(Did::Bed(head)) => self.events.push(Event::Bed(head)),
                Some(Did::Sit { pos, at, yaw }) => self.events.push(Event::Sit(Seat { pos, at, yaw, entity: None })),
                Some(Did::Ride { entity, pos, at }) => self.events.push(Event::Sit(Seat { pos, at, yaw: None, entity: Some(entity) })),
                Some(Did::Done) => {}
            }
            if let Some(at) = placed {
                // BlockItem.place
                lv.notes.add(Trigger::PlacedBlock, || Done { item: before.clone(), block: Some(at), ..Done::default() });
            }
            if let Some(h) = hit {
                note_use(lv, &*w, h, before.clone(), held.clone(), route);
            }
            if route == Route::Air {
                note_bucket(lv, &*w, hit, before.clone(), got);
            }
            if let Some((pos, id)) = placed {
                self.events.push(Event::Placed { pos, id });
                if kind(id) == Kind::Sign {
                    self.events.push(Event::Open(Menu::Sign(pos, false)));
                }
            }
            if let Some(f) = ate {
                p.bite(&f);
            }
            // 坐着吃盘子里的
            if let Some((s, f)) = dish.and_then(|s| Some((s.clone(), food(s.name())?))) {
                p.consume(s.name(), &f);
                p.sound("entity.generic.eat", 1.0, 1.0, 0.2);
                self.events.push(Event::Crumbs { id: s.id, count: 16 });
                if let Some(s) = f.left.and_then(|n| Stack::named(n, 1)).filter(|_| !creative)
                    && inv.add(s.clone(), false) > 0
                {
                    lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            if swing {
                self.swing(off);
            }
            if before.is_some() && (placed.is_some() || before != held) {
                self.events.push(if off { Event::ItemUsedOff } else { Event::ItemUsed });
            }
            return;
        }
    }

    /// Minecraft.pickBlockOrEntity：创造模式 addAndPickItem；生存只在物品栏里已有时把它挪到手上。
    fn pick_block(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &Level) {
        if p.mode == GameMode::Spectator {
            return;
        }
        let id = match self.thing {
            Some((Pointed::Frame(i), _)) => {
                let Some(f) = lv.frames.get(i) else { return };
                f.item.clone().map(|s| s.id).or_else(|| reg().item(if f.glow { "glow_item_frame" } else { "item_frame" }))
            }
            Some((Pointed::Stand(_), _)) => reg().item("armor_stand"),
            Some((Pointed::Knot(_), _)) => reg().item("lead"),
            Some((Pointed::Mob(_) | Pointed::Player(_), _)) => None,
            None => self.hit_block(w).and_then(|h| {
                let id = at(w, h.pos);
                reg().item_id(id)
            }),
        };
        let Some(id) = id else { return };
        if p.mode == GameMode::Creative {
            // Block.getCloneItemStack：模组的方块可以带着方块实体里的东西
            let pos = self.thing.is_none().then(|| self.hit_block(w)).flatten().map(|h| h.pos);
            let full = pos.and_then(|q| {
                sim::block_entity::clone_item(at(w, q), lv.entities.get(&q))
            });
            inv.add_and_pick(full.unwrap_or(Stack::new(id, 1)));
        } else if let Some(i) = (0..36).find(|&i| inv.items[i].clone().is_some_and(|s| s.id == id)) {
            if i < 9 {
                inv.selected = i;
            } else {
                inv.pick_slot(i);
            }
        }
    }
}

/// 吃下去以后的事：饱食、效果，紫颂果。
fn eat_effects(p: &mut Player, w: &impl EditWorld, held: &Stack, f: &Food) {
    p.consume(held.name(), f);
    if held.name() == "chorus_fruit" {
        p.teleport_randomly(w);
    }
}

impl crate::Game {
    /// 收到玩家的一个动作。任何时候都能调，不用等到一刻的开头。
    pub fn act(&mut self, a: Action, w: &mut impl EditWorld) -> Outcome {
        // 别人刚打的：换盔甲之前先写回去
        crate::gear::settle(&mut self.player, &mut self.inv);
        if let Some(out) = &mut self.hands_on.outbox
            && !matches!(a, Action::PlayerInput { .. })
        {
            // 换快捷栏自己先换（`MultiPlayerGameMode.ensureHasSentCarriedItem`）
            if let Action::SetCarriedItem { slot: slot @ 0..9 } = a {
                self.inv.selected = slot as usize;
            }
            out.push(a);
            return Outcome::default();
        }
        let out = self.act_any(a, w);
        // 不等到一刻里：先走的人会把他引起的收走
        self.own_events(w);
        out
    }

    fn act_any(&mut self, a: Action, w: &mut impl EditWorld) -> Outcome {
        if a.is_menu() {
            self.menu_action(a, w);
            // 正用着的那件不在手里了：当场停下
            let p = &mut self.player;
            if p.holding != 0 {
                let off = p.holding == 2;
                let id = |s: sim::item::Slot| s.map(|s| s.id);
                if id(self.inv.hand(off).clone()) != id(p.vitals.worn.gear()[off as usize].clone()) {
                    p.holding = 0;
                }
            }
            return Outcome::default();
        }
        // 世界选项（openspec 变更 world-options D1）
        match a {
            Action::ChangeDifficulty { difficulty } => self.change_difficulty(difficulty),
            Action::LockDifficulty { locked } => self.lv.difficulty_locked = locked,
            Action::SetGameRules { entries } => self.set_game_rules(entries),
            a => return self.act_in_world(a, w),
        }
        Outcome::default()
    }

    fn act_in_world(&mut self, a: Action, w: &mut impl EditWorld) -> Outcome {
        if let Action::Attack { entity: Pointed::Player(id) } = a {
            return self.attack_player(id, w);
        }
        let mut b = Beasts { env: self.mob_env(), mobs: &mut self.mobs, ride: self.ride };
        let out = self.hands_on.click(&mut self.cmd.engine, a, &mut self.player, &mut self.inv, w, &mut self.lv, &mut b);
        self.strike_people(w);
        out
    }

    /// 手上的动作里要碰别的玩家的：左键打的那个，横扫带到的。
    pub(crate) fn strike_people(&mut self, w: &impl EditWorld) {
        if let Some(id) = self.hands_on.struck.take() {
            self.attack_player(id, w);
        }
        if let Some(s) = self.hands_on.swept.take() {
            self.sweep_players(w, &s);
        }
    }

    /// 左键打别的玩家（Player.attack），和 [`Interact::strike`] 打动物同一套算法。
    fn attack_player(&mut self, id: u32, w: &impl EditWorld) -> Outcome {
        let mut out = Outcome::default();
        // 站在世界边界外面的打不着（`ServerGamePacketListenerImpl`）
        let border = self.lv.border.bounds();
        if id == self.id || self.body_of(id).is_none_or(|p| !border.has_block(p.pos.floor().as_ivec3())) {
            return out;
        }
        out.instant = true;
        if self.player.mode == GameMode::Spectator {
            return out;
        }
        let tool = self.inv.selected_stack();
        let name = tool.as_ref().map_or("", |s| s.name());
        let blow = self.hands_on.blow(&self.player);
        let weapon = arms(tool.clone(), &self.lv.enchantments);
        let victim = self.body_of(id).unwrap();
        let (at, this) = (victim.bbox(), Being::player(victim));
        let magic = blow.magic(&weapon, this, &mut self.player);
        let damage = blow.damage + magic;
        if self.hit_player(id, w, damage) {
            let push = blow.push(&weapon, this, &mut self.player);
            self.hands_on.push_off(&mut self.player, push);
            let dir = ahead(&self.player);
            if let Some(p) = self.body_of_mut(id) {
                crate::tick::push_back(p, dir, push);
            }
            if magic > 0.0 {
                self.lv.events.push(magic_crit(&at));
            }
            if blow.crit {
                let size = at.max - at.min;
                self.lv.events.push(sim::level::Event::Puff { kind: "crit", pos: at.min + size * DVec3::new(0.5, 0.6, 0.5), spread: DVec3::splat(size.x * 0.5), count: 12 });
            }
            if blow.sweeps(&self.player, name) {
                self.mobs.world.drops = self.lv.game_rules.on(sim::gamerules::Rule::MOB_DROPS);
                let [feet, legs, chest, head] = self.inv.armor.clone();
                self.mobs.gear.insert(self.id, [tool.clone(), self.inv.offhand.clone(), feet, legs, chest, head]);
                let mut b = Beasts { env: self.mob_env(), mobs: &mut self.mobs, ride: self.ride };
                self.hands_on.sweep_mobs(&mut self.player, &mut self.inv, w, &mut b, &at, id, &blow);
                self.sweep_players(w, &Swept { at, id, blow, tool: tool.clone() });
            }
            self.after_blow(id, w, tool);
            self.hands_on.follow_through(&mut self.player, &mut self.inv, &blow, name);
        } else {
            self.player.sound("entity.player.attack.nodamage", 1.0, 1.0, 0.0);
        }
        self.hands_on.events.extend([Event::ResetSwap, Event::Swing]);
        out
    }

    /// 打中了别的玩家没有。规则 `pvp` 关着、对方创造或旁观时打不着。
    fn hit_player(&mut self, id: u32, w: &impl EditWorld, damage: f32) -> bool {
        let mut rivals = crate::rivals::Rivals { me: self.id, name: &self.cmd.me.name, weapon: self.inv.selected_stack(), others: &mut self.others };
        rivals.hurt(id, &Sight(w), &self.lv, &mut self.mobs, self.player.pos, damage, KNOCK)
    }

    /// 横扫带到旁边的玩家（Player.sweepAttack）。
    fn sweep_players(&mut self, w: &impl EditWorld, s: &Swept) {
        let (near, from, id) = (s.at.inflate(SWEEP), self.player.pos, s.id);
        let weapon = arms(s.tool.clone(), &self.lv.enchantments);
        let hit: Vec<u32> = self.others.iter().filter(|o| o.present && o.id != id && o.player.pos.distance_squared(from) < 9.0 && o.player.bbox().intersects(&near)).map(|o| o.id).collect();
        for id in hit {
            let this = Being::player(self.body_of(id).unwrap());
            let damage = s.blow.swept(&weapon, this, &mut self.player);
            if self.hit_player(id, w, damage) {
                let dir = ahead(&self.player);
                if let Some(p) = self.body_of_mut(id) {
                    crate::tick::push_back(p, dir, KNOCK);
                }
                self.after_blow(id, w, s.tool.clone());
            }
        }
    }

    /// 打伤了玩家 `id` 以后附魔做的事（`EnchantmentHelper.doPostAttackEffects`）。
    fn after_blow(&mut self, id: u32, w: &impl EditWorld, tool: Option<Stack>) {
        let weapon = tool.map_or_else(Vec::new, |t| in_slot(&t, &self.lv.enchantments, EquipmentSlot::MainHand));
        let me = self.id;
        let Some(o) = self.others.iter_mut().find(|o| o.present && o.id == id) else { return };
        let (worn, this) = (crate::aftermath::worn(&o.player, &self.lv), Being::player(&o.player));
        if weapon.is_empty() && worn.is_empty() {
            return;
        }
        let src = Source::melee(Cause::PlayerAttack, Being::player(&self.player));
        let (theirs, mine) = (owner(id, &o.player), owner(me, &self.player));
        for f in post_attack(&worn, &weapon, this, &src, &mut || self.player.vitals.rand()) {
            let (by, name) = if f.owner == Target::Victim { (&theirs, &o.me.name) } else { (&mine, &self.cmd.me.name) };
            let (p, inv) = if lands_on_victim(&f) { (&mut o.player, &mut o.inv) } else { (&mut self.player, &mut self.inv) };
            suffer(p, inv, &Sight(w), &f.after, by);
            crate::rivals::blame(p, name);
        }
    }

    /// 见 [`Interact::begin`]。
    pub fn hands_begin(&mut self, w: &mut impl EditWorld) -> bool {
        let mut b = Beasts { env: self.mob_env(), mobs: &mut self.mobs, ride: self.ride };
        self.hands_on.begin(&mut self.player, &mut self.inv, w, &mut self.lv, &mut b)
    }

    /// 见 [`Interact::end`]。
    pub fn hands_end(&mut self, w: &mut impl EditWorld) {
        self.hands_on.end(&mut self.player, &mut self.inv, w, &mut self.lv);
    }

    /// 交互的事件里要改权威状态的：坐下、上床、骑上、放下蜂箱和食槽。别的（声音、挥手、打开界面）由本地一侧处理。
    pub fn hands_event(&mut self, e: &Event, w: &impl Blocks) {
        // 有人骑着、坐着的上不去（Entity.canAddPassenger：都只坐一个人）
        let taken = |o: &crate::Someone| match *e {
            Event::Ride(id) => o.ride == Some(id),
            Event::Sit(s) => o.seat.is_some_and(|t| t.at == s.at && t.entity == s.entity),
            _ => false,
        };
        if self.others.iter().filter(|o| o.present).any(taken) {
            return;
        }
        match *e {
            Event::Sit(s) => (self.seat, self.ride) = (Some(s), None),
            Event::Bed(head) => {
                (self.ride, self.seat) = (None, None);
                self.lie_down(head, w);
            }
            Event::Ride(id) => (self.ride, self.seat) = (Some(id), None),
            Event::Placed { pos, id } if kind(id) == Kind::Beehive => self.mobs.add_hive(pos),
            _ => {}
        }
    }
}
