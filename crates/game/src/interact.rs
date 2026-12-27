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
use crate::access::{EditWorld, Sight, edit, weapon};
use crate::body::Seat;
use glam::{DVec3, IVec3};
use sim::attribute;
use sim::behavior::InteractionResult;
use sim::collide::{BlockHit, Blocks, pick_block, pick_fluid};
use sim::commands::{Done, EntityId, Trigger};
use sim::haul::{self, Load};
use sim::level::{Kind, Level, kind};
use sim::map::Map;
use sim::mob::Tie;
use sim::place::{Use, dir_of};
use sim::player::{GameMode, Player};
use sim::rules::{can_harvest, mine_speed};
use sim::things::frame_spot;
use sim::uses::{Did, Hand, Menu};
use sim::vitals::{Food, food};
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
    if is(before, &|n| n == "bucket") {
        if is(got, &|n| n.ends_with("_bucket")) {
            lv.notes.add(Trigger::FilledBucket, || Done { item: got, ..Done::default() });
        }
    } else if is(before, &|n| n.ends_with("_bucket"))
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
    /// 挥手（LivingEntity.swing）。
    Swing,
    /// 手里的东西用成功了（player.itemUsed）：手落下再升起。
    ItemUsed,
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
    /// 右键背包：打开它（BackpackItem.use）。
    Backpack(crate::pack_work::Where),
    /// 拿着工具箱右键：开它的界面（None = 副手）。
    Toolbox(Option<usize>),
    /// 拿着工程师手册右键：翻开（ManualItem.use）。
    Manual,
    /// 打开口袋电脑（编号）。
    Pocket(u32),
    /// 拿着勘测结果右键：看图（tag = 物品数据）。
    Survey(u32),
    /// 开投影仪界面（副手的？）。
    Projector(bool),
    /// 身上冒绿星（摇好调料：HAPPY_VILLAGER 12 个，散 0.25 / 0.35 / 0.25）。
    Happy,
    /// 快捷栏上面的提示（翻译键）。
    Say(&'static str, Vec<sim::uses::Arg>),
}

/// 扳手指着的：接线点，或者一根电线。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire {
    Node(IVec3),
    Link(IVec3, IVec3),
}

/// 拉面团的“吃”法：按住的上限（RawDoughItem.getUseDuration）。
const DOUGH: u32 = 72000;
/// 森罗烧烤摇调料瓶（PendingSeasoningItem.getUseDuration = 80，不吃不喝）。
pub const SHAKE: u32 = 80;
/// 森罗酒馆雪克杯：按着摇（ShakerItem.getUseDuration 72000；跟拉面团分开记）。
pub const SHAKER: u32 = 71_999;
/// MolotovBlockItem：按住蓄力（72000 刻里减），松手时够 10 刻就扔。
pub const MOLOTOV: u32 = 71_998;

/// 正在吃的东西（LivingEntity.useItem / useItemRemaining）。
#[derive(Clone, Copy, Debug)]
pub struct Eating {
    pub off: bool,
    id: BlockId,
    pub left: u32,
    food: Food,
    /// 森罗烧烤的串（MultiBiteSkewerItem）：一口一口咬，够 25 刻松手也算吃完。
    pub skewer: bool,
}

/// 模组物品的行为说开始吃：按它的食物属性吃多久。
fn eat_mod(s: Option<Stack>, off: bool) -> Option<Eating> {
    let s = s?;
    let f = food(s.name())?;
    Some(Eating { off, id: s.id, left: f.ticks, food: f, skewer: false })
}

impl Eating {
    pub fn total(&self) -> u32 {
        self.food.ticks
    }

    /// 搓肥皂（UseAnim.CUSTOM：手不动）。
    pub fn soap(&self) -> bool {
        sim::item::name(self.id) == "soap"
    }
}

/// 横扫够到正中那一个身体外面多远（Player.sweepAttack）。
pub(crate) const SWEEP: DVec3 = DVec3::new(1.0, 0.25, 1.0);

/// 打出去的一下。
#[derive(Clone, Copy)]
pub(crate) struct Blow {
    pub damage: f32,
    /// 打退多少。
    pub knock: f64,
    strong: bool,
    dash: bool,
    pub crit: bool,
}

impl Blow {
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
    pub(crate) swept: Option<(sim::Aabb, u32)>,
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
    /// 一共挥过几次手、最近一次挥几刻：别的玩家的画面照它挥（openspec 变更 player-sync）。
    pub swings: (u32, u32),
    pub eating: Option<Eating>,
    /// 森罗酒馆：喝下去还没在世界里做的瞬间效果；炽热撞了几下（没穿甲时每 5 下扣 1 血）。
    tavern: Vec<sim::food::kt::Instant>,
    ardent: u32,
    /// 举着望远镜（哪只手：true = 副手）。
    pub scoping: Option<bool>,
    /// 这一刻挖方块花掉的体力。
    tired: f32,
    /// 右键按着没松（发过用东西的动作，还没收到 [`PlayerAct::ReleaseUseItem`]）。
    use_down: bool,
    /// 玩家的输入（[`Action::PlayerInput`]）：潜行、按着搬东西的键、镜头不在眼睛上时从哪看。
    pub shift: bool,
    carry: bool,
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
    /// 扳手：指着什么、正从哪个接线点往外拉线。
    pub wire: Option<Wire>,
    pub linking: Option<IVec3>,
    /// 快捷栏上方的提示（模组命令 Message）。
    pub note: Option<sim::hooks::command::Text>,
    /// 手里的面团拉到哪了、串吃到第几口（写法同 client 的 `gui::PULL`、`gui::BITE`，本地一侧抄过去给画手用）。
    pub pull: u8,
    pub bite: u32,
    /// 精妙背包工具切换：上次挖的方块（lastMinedBlock）。
    last_mined: BlockId,
    /// 联机玩家的挖掘，自己这边算到哪了。
    check: dig::Check,
    /// 挖掘的每一步（[`Interact::record_digs`]）。None = 不记。
    told: Option<Vec<(Dig, IVec3, IVec3)>>,
}

/// 挥一次手几刻（`SwingAnimation.DEFAULT`）。
pub const SWING_TICKS: u32 = 6;

impl Interact {
    pub(crate) fn swung(&mut self, ticks: u32) {
        self.swings = (self.swings.0.wrapping_add(1), ticks);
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
            swings: (0, 0),
            eating: None,
            tavern: Vec::new(),
            ardent: 0,
            scoping: None,
            tired: 0.0,
            use_down: false,
            shift: false,
            carry: false,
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
            wire: None,
            linking: None,
            note: None,
            pull: 0,
            bite: 0,
            last_mined: AIR,
            check: Default::default(),
            told: None,
        }
    }
}

/// 手里有没有扳手。
pub fn wrench(inv: &Inventory) -> bool {
    [inv.selected_stack(), inv.offhand].iter().flatten().any(|s| s.name() == "wrench")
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
        (self.keys, self.aim, self.shift, self.carry, self.look) = (o.keys, o.aim, o.shift, o.carry, o.look);
        (self.eating, self.scoping, self.pull, self.bite) = (o.eating, o.scoping, o.pull, o.bite);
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
    fn guarded(&self, p: IVec3) -> bool {
        self.guard.is_some_and(|(spawn, radius)| (p.x - spawn.x).abs().max((p.z - spawn.z).abs()) <= radius)
    }

    /// 收到一个动作，当场处理。指着的动物、展示框已经没了就什么也不做。
    #[allow(clippy::too_many_arguments)]
    pub fn act(&mut self, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> Outcome {
        self.out = Outcome::default();
        if let Some(out) = &mut self.outbox {
            out.push(a.clone());
            // 按着的键自己的身体也要用；右键照 `Minecraft.startUseItem` 隔 4 刻一次
            if let Action::PlayerInput { keys, aim, shift, carry, look } = a {
                (self.keys, self.aim, self.shift, self.carry, self.look) = (keys, aim, shift, carry, look);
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
                    Pointed::Pail(i) => b.mobs.pails.get(i).map(|p| p.pos.floor().as_ivec3()),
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
            Action::PlayerInput { keys, aim, shift, carry, look } => (self.keys, self.aim, self.shift, self.carry, self.look) = (keys, aim, shift, carry, look),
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
                self.pick_block(p, inv, w, lv, b);
            }
            // 世界选项的
            Action::ChangeDifficulty { .. } | Action::LockDifficulty { .. } | Action::SetGameRules { .. } => {}
            // 容器和界面的归 `menu`，枪的归 `guns`，成片放置的归 `effortless`，[`crate::Game::act`] 先拿走了
            Action::ContainerClick { .. } | Action::ContainerClose { .. } | Action::ContainerButtonClick { .. } | Action::PlaceRecipe { .. } | Action::RenameItem { .. } | Action::ContainerSlotStateChanged { .. } | Action::SetCreativeModeSlot { .. } | Action::Gun(_) | Action::Build(_) | Action::BuildHistory { .. } | Action::Ui(_) => {}
            Action::PickItemFromEntity { entity } => {
                if self.point(entity, DVec3::ZERO, lv, b) {
                    self.pick_block(p, inv, w, lv, b);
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
            Pointed::Pail(k) => k < b.mobs.pails.len(),
        };
        self.thing = there.then_some((e, at));
        there
    }

    /// 一刻的开头：蓄力，接着吃手里的，喝下去的效果。返回 true = 正用着东西，这一刻别的动作都不理，也不走 [`Self::end`]。
    pub fn begin(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        self.aim_wire(p, inv, lv);
        self.strength += 1;
        let held = inv.selected_stack().map(|s| s.id);
        if held != self.strength_item {
            (self.strength_item, self.strength) = (held, 0);
        }
        self.eat(p, inv, w, lv, b.env.who);
        self.tavern_effects(p, inv, w, lv, b);
        // 森罗烧烤 HotFoodExpiryHandler：每秒把凉了的菜的“热”去掉（好和凉的叠在一起）
        if lv.time % 20 == 0 {
            for s in inv.items.iter_mut().chain(std::iter::once(&mut inv.offhand)).flatten() {
                sim::food::kg::clear_expired(lv, s);
            }
        }
        // 望远镜：松开右键、手里换了东西就放下（LivingEntity.updatingUsingItem）
        if let Some(off) = self.scoping
            && !(self.use_down && inv.hand(off).is_some_and(|s| crate::wear::is_binocular(s.id)))
        {
            self.scoping = None;
        }
        p.scoping = self.scoping.map_or(0, |off| if off { 2 } else { 1 });
        p.shaking = self.eating.filter(|e| e.total() == SHAKER).map_or(0, |e| if e.off { 2 } else { 1 });
        p.throwing = self.eating.filter(|e| e.total() == MOLOTOV).map_or(0, |e| if e.off { 2 } else { 1 });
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
        let shift = self.shift;
        // TransmutationLunchBagItem.onEntitySwing：潜行挥一下，袋里的东西全倒回背包
        if shift
            && let Some(bag) = inv.selected_stack().filter(|s| s.name() == "transmutation_lunch_bag" && s.tag != 0)
        {
            let items = sim::food::kc::lunch_items(&lv.packs, bag.tag);
            if items.iter().any(|s| s.is_some()) {
                for t in items.into_iter().flatten() {
                    let left = inv.add(t, false);
                    if left > 0 {
                        lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: Stack { count: left, ..t } });
                    }
                }
                if let Some(h) = inv.items[inv.selected].as_mut() {
                    h.tag = 0;
                }
                let pitch = 0.8 + p.vitals.rand() * 0.4;
                p.sound("item.bundle.drop_contents", 0.8, pitch, 0.0);
                self.events.push(Event::Swing);
                return false;
            }
        }
        // 森罗酒馆 LeftClickEvent / ClearShakerC2SMessage：潜行挥空（没指着东西），雪克杯里的全倒掉
        if shift
            && self.mob.is_none()
            && self.thing.is_none()
            && self.hit_block(w).is_none()
            && let Some(h) = inv.items[inv.selected].as_mut().filter(|s| s.name() == "shaker" && s.tag != 0)
        {
            h.tag = 0;
            p.sound("item.bottle.fill", 1.0, 1.0, 0.0);
        }
        self.start_attack(p, inv, w, lv, b)
    }

    /// 放下手里正吃的。
    pub fn stop_eating(&mut self, p: &mut Player) {
        self.eating = None;
        (self.pull, self.bite) = (0, 0);
        p.vitals.using = false;
    }

    /// LivingEntity.updateUsingItem / Consumable：松开、换了东西就停；每 4 刻嚼一下；吃完加饱食。
    fn eat(&mut self, p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, lv: &mut Level, who: u32) {
        let Some(mut e) = self.eating else { return };
        // 拉面团：不嚼，松手结算（RawDoughItem.releaseUsing）
        if e.food.ticks == DOUGH && inv.hand(e.off).is_some_and(|s| s.id == e.id && s.name() == "raw_dough") {
            let used = DOUGH - e.left;
            if self.use_down {
                e.left -= 1;
                self.eating = Some(e);
                self.pull = ((used + 1) / 10).min(3) as u8 + 1;
                return;
            }
            self.stop_eating(p);
            if used >= 30
                && let Some(s) = *inv.hand(e.off)
            {
                *inv.hand(e.off) = Stack::named("raw_noodles", s.count);
                p.sound("cookery.item.dough_transform", 1.0, 1.0, 0.0);
            }
            return;
        }
        // ShakerItem.onUseTick / releaseUsing：每 10 刻哗啦一声，超过 110 刻自己松手；松手时按摇了多久定摇出什么
        if e.food.ticks == SHAKER && inv.hand(e.off).is_some_and(|s| s.id == e.id && s.name() == "shaker") {
            let used = SHAKER - e.left;
            if self.use_down && used <= 110 {
                if e.left % 10 == 0 {
                    let (v, pitch) = (p.vitals.rand() * 0.2 + 0.75, p.vitals.rand() * 0.2 + 0.8);
                    p.sound("tavern.item.shaker.shaking", v, pitch, 0.0);
                }
                e.left -= 1;
                self.eating = Some(e);
                return;
            }
            self.stop_eating(p);
            let s = inv.hand(e.off).unwrap();
            let mut items = sim::food::kt::shaker_items(&lv.packs, s.tag);
            if let Some(out) = sim::food::kt::shake_result(&items, used) {
                items[sim::food::kt::SHAKER_SLOTS] = Some(out);
                let tag = lv.pack(items);
                *inv.hand(e.off) = Some(Stack { tag, ..s });
            }
            if used >= 19 {
                p.sound("tavern.item.shaker.end", 1.0, 1.0, 0.0);
            }
            return;
        }
        // MolotovBlockItem.releaseUsing：够 10 刻就照着看的方向扔出去（0.8，误差 1，带上人自己的速度）
        if e.food.ticks == MOLOTOV && inv.hand(e.off).is_some_and(|s| s.id == e.id && s.name() == "molotov") {
            if self.use_down {
                e.left -= 1;
                self.eating = Some(e);
                return;
            }
            self.stop_eating(p);
            if MOLOTOV - e.left < 10 {
                return;
            }
            let s = inv.hand(e.off).unwrap();
            let look = p.look_vector().as_dvec3().normalize_or_zero();
            let mut tri = || (p.vitals.rand() - p.vitals.rand()) as f64 * 0.017_227_5;
            let dir = look + DVec3::new(tri(), tri(), tri());
            let mut vel = dir * 0.8;
            vel += DVec3::new(p.delta.x, if p.on_ground { 0.0 } else { p.delta.y }, p.delta.z);
            let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64 - 0.1, 0.0);
            lv.throw_bottle(eye, vel, s, who);
            let pitch = 0.4 / (p.vitals.rand() * 0.4 + 0.8);
            p.sound("entity.snowball.throw", 0.5, pitch, 0.0);
            if p.mode != GameMode::Creative {
                *inv.hand(e.off) = s.with(s.count - 1);
            }
            return;
        }
        // PendingSeasoningItem.finishUsingItem：摇够 80 刻变成特制调料（中途松手就算了）
        if e.food.ticks == SHAKE && inv.hand(e.off).is_some_and(|s| s.id == e.id && s.name() == "pending_seasoning") {
            if !self.use_down {
                self.stop_eating(p);
                return;
            }
            if e.left > 1 {
                e.left -= 1;
                self.eating = Some(e);
                return;
            }
            self.stop_eating(p);
            let s = inv.hand(e.off).unwrap();
            let roll = (lv.time.wrapping_mul(0x9E37_79B9) >> 7) as u32;
            if let Some(out) = sim::food::kg::finish_pending(lv, s, roll) {
                *inv.hand(e.off) = Some(out);
            }
            p.sound("grilling.action_success", 0.8, 1.0, 0.0);
            self.events.push(Event::Happy);
            return;
        }
        // 屠宰工艺 SoapItem：搓着的时候每刻冒 10 个泡（BUBBLE 出了水马上没，只看得见 BUBBLE_POP），搓完洗掉身上的血、臭味、脏手
        if inv.hand(e.off).is_some_and(|s| s.id == e.id && s.name() == "soap") {
            if !self.use_down {
                self.stop_eating(p);
                return;
            }
            lv.puff("bubble_pop", p.pos + DVec3::Y, DVec3::new(0.5, 1.0, 0.5), 10);
            if p.water > 0.0 {
                lv.puff("bubble", p.pos + DVec3::Y, DVec3::new(0.5, 1.0, 0.5), 10);
            }
            if e.left > 1 {
                e.left -= 1;
                self.eating = Some(e);
                return;
            }
            self.stop_eating(p);
            p.vitals.effects.retain(|x| !sim::food::bc::soapable(x.0));
            if p.mode != GameMode::Creative {
                let s = inv.hand(e.off).unwrap();
                *inv.hand(e.off) = s.wear(1);
            }
            return;
        }
        // 森罗烧烤 MultiBiteSkewerItem.settleIfEligible：串吃够 25 刻就算，松手也吃完
        let used = e.total() - e.left;
        let settle = e.skewer && !self.use_down && used + 1 >= 25;
        let Some(held) = inv.hand(e.off).filter(|s| (self.use_down || settle) && s.id == e.id) else {
            self.stop_eating(p);
            return;
        };
        let done = e.left <= 1 || settle;
        lv.notes.add(Trigger::UsingItem, || Done { item: Some(held), ..Done::default() });
        if e.skewer {
            // 一口一口咬：到点掉渣，手里的串换成咬过的样子（skewer_bite_stage）
            let (_, bites) = sim::food::kg::profile(held.name(), e.total() == 90).unwrap_or((90, &[]));
            let k = |t: u32| bites.iter().filter(|&&b| t as f32 / 20.0 >= b).count();
            let (was, now) = (k(used), k(used + 1));
            if now > was {
                self.events.push(Event::Crumbs { id: e.id, count: 5 });
            }
            self.bite = (held.id as u32) << 4 | now as u32;
        } else if done || e.total() - e.left > (e.total() as f32 * 0.21875) as u32 && e.left % 4 == 0 {
            let (a, b) = (p.vitals.rand(), p.vitals.rand());
            if !e.food.drink {
                self.events.push(Event::Crumbs { id: e.id, count: if done { 16 } else { 5 } });
                p.sound("entity.generic.eat", if a < 0.5 { 0.5 } else { 1.0 }, 1.0, 0.2);
            } else {
                let honey = matches!(held.name(), "honey_bottle" | "clay_pot_milk_tea");
                p.sound(if honey { "item.honey_bottle.drink" } else { "entity.generic.drink" }, 0.5, 0.9 + b * 0.1, 0.0);
            }
        }
        e.left -= 1;
        self.eating = Some(e);
        if !done {
            return;
        }
        self.stop_eating(p);
        lv.notes.add(Trigger::ConsumeItem, || Done { item: Some(held), ..Done::default() });
        if held.name() == "transmutation_lunch_bag" {
            // finishUsingItem：一格一格吃，吃到饱（20）为止；容器还给玩家
            let mut items = sim::food::kc::lunch_items(&lv.packs, held.tag);
            for slot in items.iter_mut() {
                let Some(f) = (*slot).and_then(|t| food(t.name())) else { continue };
                while let Some(t) = *slot
                    && p.vitals.food < 20
                {
                    *slot = t.with(t.count - 1);
                    p.consume(t.name(), &f);
                    if let Some(r) = f.left.and_then(|n| Stack::named(n, 1)).filter(|_| p.mode != GameMode::Creative)
                        && inv.add(r, false) > 0
                    {
                        lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: r });
                    }
                }
            }
            let tag = lv.pack(items);
            if let Some(b) = inv.hand(e.off).as_mut() {
                b.tag = tag;
            }
            return;
        }
        // SkewerPlateItem.finishUsingItem：吃掉营养最高的一串，木棍还回来；吃空了盘子也没了
        if held.name() == "skewer_plate" {
            let mut items = sim::food::kg::plate_items(&lv.packs, held.tag);
            let Some((i, f)) = plate_pick(lv, held.tag) else { return };
            let s = items.remove(i);
            self.tavern.extend(eat_effects(p, inv, w, lv, &s, &f));
            if let Some(r) = f.left.and_then(|n| Stack::named(n, 1))
                && inv.add(r, false) > 0
            {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: r });
            }
            let tag = if items.is_empty() { 0 } else { lv.pack(items.into_iter().map(Some).collect()) };
            *inv.hand(e.off) = (tag != 0).then_some(Stack { tag, ..held });
            return;
        }
        // 带行为的模组物品：finishUsingItem 能在默认结算前后做事、跳过它、换掉返回的物品（mod-item-actions design.md D5）
        if sim::item_behavior::of(held.id).is_some() {
            let tavern = &mut self.tavern;
            let (out, mut cmds) = sim::item_use::finish(p, lv, held, &mut |p, lv, s| tavern.extend(eat_effects(p, inv, w, lv, s, &e.food)));
            let left = e.food.left.and_then(|n| Stack::named(n, 1));
            let (hand, extra) = sim::item_use::remainder(held.count, out, left, p.mode == GameMode::Creative);
            *inv.hand(e.off) = hand;
            if let Some(s) = extra
                && let Some(s) = s.with(inv.add(s, false))
            {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
            }
            cmds.extend(sim::item_behavior::finish_using_item(p, held.id, lv));
            lv.events.extend(cmds.into_iter().map(sim::level::Event::Cmd));
            return;
        }
        self.tavern.extend(eat_effects(p, inv, w, lv, &held, &e.food));
        if p.mode != GameMode::Creative {
            // UseRemainder：碗、瓶子、桶
            inv.take(e.off, 1);
            if let Some(s) = e.food.left.and_then(|n| Stack::named(n, 1)) {
                let hand = inv.hand(e.off);
                if hand.is_none() {
                    *hand = Some(s);
                } else if inv.add(s, false) > 0 {
                    lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
        }
    }

    fn hit_block(&self, w: &impl EditWorld) -> Option<BlockHit> {
        self.hit.filter(|h| at(w, h.pos) != AIR)
    }

    /// 拿着扳手时指着哪个接线点、哪根线。
    fn aim_wire(&mut self, p: &Player, inv: &Inventory, lv: &Level) {
        if !wrench(inv) {
            (self.wire, self.linking) = (None, None);
            return;
        }
        use sim::furniture::power::{pick_link, pick_node};
        let (eye, dir, range) = ray(p, 1.0, reach(p), self.look);
        let wire = match pick_node(lv, eye, dir, range) {
            Some((p, _)) => Some(Wire::Node(p)),
            None if self.linking.is_none() => pick_link(lv, eye, dir, range).map(|(a, b, _)| Wire::Link(a, b)),
            None => None,
        };
        if wire != self.wire && matches!(wire, Some(Wire::Link(..))) {
            self.events.push(Event::Sound("furniture.item.wrench.hover_link"));
        }
        self.wire = wire;
        self.linking = self.linking.filter(|&q| lv.wired(q).is_some());
    }

    /// 森罗酒馆要动世界的效果：喝下去的瞬间效果（尖啸、颠倒、天顶），每刻的炽热、洞察、草丛潜行。
    fn tavern_effects(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) {
        use sim::food::kt::Instant;
        use sim::vitals::Effect;
        for i in std::mem::take(&mut self.tavern) {
            match i {
                // ShriekAttackEffect：伤害 = 自己血量 × 1.2，打看的方向 32 格内离视线 1 + 半宽以内的，往前上推一下
                Instant::Shriek => {
                    let (eye, look, _) = ray(p, 1.0, 1.0, self.look);
                    let dmg = p.vitals.health * 1.2;
                    p.sound("entity.warden.sonic_boom", 1.0, 1.0, 0.0);
                    let flat = DVec3::new(look.x, 0.0, look.z);
                    let flat = if flat.length_squared() < 0.001 { DVec3::ZERO } else { flat.normalize() };
                    for k in 0..b.mobs.list.len() {
                        let m = &b.mobs.list[k];
                        if !m.alive() || Some(m.id) == b.ride {
                            continue;
                        }
                        let c = m.pos + DVec3::Y * (m.height() / 2.0);
                        let dot = (c - eye).dot(look);
                        if !(0.0..=32.0).contains(&dot) || (eye + look * dot).distance(c) > 1.0 + m.width() / 2.0 {
                            continue;
                        }
                        if b.mobs.hurt(&Sight(&*w), k, dmg, b.env.who, None, 0.0) {
                            b.mobs.list[k].vel += DVec3::new(flat.x * 0.63, 0.28, flat.z * 0.63);
                        }
                    }
                    for n in 1..=16 {
                        p.puffs.push(("sonic_boom", eye + look * (2.0 * n as f64), DVec3::ZERO, 1));
                    }
                }
                // UpsideDownEffect：16 格内的生物都叫 Grumm（倒过来）
                Instant::UpsideDown => {
                    let area = p.bbox().inflate(DVec3::splat(16.0));
                    for m in b.mobs.list.iter_mut().filter(|m| m.alive() && m.bbox().intersects(&area)) {
                        m.flags |= sim::mob::flag::GRUMM;
                    }
                }
                Instant::Zenith => sim::food::kt::zenith(p, w),
            }
        }
        // VisionEffect：每 50 刻，6 × min(等级 + 1, 3) 格内的生物发光 3 秒；有新亮的响一声
        if let Some(&(_, left, amp)) = p.vitals.effects.iter().find(|e| e.0 == Effect::Vision)
            && left % 50 == 0
        {
            let area = p.bbox().inflate(DVec3::splat(6.0 * (amp as f64 + 1.0).min(3.0)));
            let mut fresh = false;
            for m in b.mobs.list.iter_mut().filter(|m| m.alive() && m.bbox().intersects(&area)) {
                fresh |= m.glow == 0;
                m.glow = 60;
            }
            if fresh {
                p.sound("tavern.effect.vision", 1.0, 1.0, 0.0);
            }
        }
        // GrassStealthEffect / ChangeTargetEvent：蹲在草丛里，盯着自己的都放手
        if p.hidden {
            let area = p.bbox().inflate(DVec3::splat(32.0));
            for m in b.mobs.list.iter_mut().filter(|m| m.target == b.env.who && m.bbox().intersects(&area)) {
                m.target = 0;
            }
        }
        // ArdentHeatEffect：疾跑时撞碎面前 3×3 的石头（ardent_heat_breakable，掉东西），饿 1.2；随便磨一件护甲 1 点，没穿甲每 5 下扣 1 血
        if p.vitals.has(Effect::ArdentHeat) && p.sprinting {
            let f = sim::place::from_yaw(p.y_rot);
            let c = p.pos.floor().as_ivec3() + sim::place::vec(f);
            let side = sim::place::vec(sim::place::cw(f));
            let mut broke = false;
            for dy in 0..=2 {
                for d in -1..=1 {
                    let q = c + IVec3::Y * dy + side * d;
                    let id = at(w, q);
                    if id != AIR && sim::food::btag(id, "kaleidoscope_tavern:ardent_heat_breakable") {
                        edit(w, lv, |e| e.destroy(q, id, None, true));
                        broke = true;
                    }
                }
            }
            if broke {
                p.tire(1.2);
                let worn: Vec<usize> = (0..4).filter(|&k| inv.armor[k].is_some()).collect();
                if worn.is_empty() {
                    self.ardent += 1;
                    if self.ardent >= 5 {
                        p.hurt_in(&Sight(&*w), sim::vitals::Cause::Wall, 1.0);
                        self.ardent -= 5;
                    }
                } else {
                    let k = worn[(p.vitals.rand() * worn.len() as f32) as usize % worn.len()];
                    if let Some(a) = inv.armor[k].filter(|a| a.durability() > 0) {
                        inv.armor[k] = a.wear(1);
                        if inv.armor[k].is_none() {
                            self.events.push(Event::Sound("entity.item.break"));
                        }
                    }
                }
            }
        }
    }

    /// 右键展示框、盔甲架、绳结。
    fn use_thing(&mut self, p: &Player, shift: bool, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        let Some((t, at)) = self.thing else { return false };
        let creative = p.mode == GameMode::Creative;
        for off in [false, true] {
            let held = *inv.hand(off);
            let used = match t {
                Pointed::Frame(i) if i < lv.frames.len() => {
                    let (used, spent) = edit(w, lv, |e| e.use_frame(i, held));
                    if spent && !creative {
                        inv.take(off, 1);
                    }
                    used
                }
                Pointed::Stand(i) if i < lv.stands.len() => {
                    let now = edit(w, lv, |e| e.use_stand(i, held, at));
                    if let Some(now) = now {
                        *inv.hand(off) = if creative && now.is_none() { held } else { now };
                    }
                    now.is_some()
                }
                Pointed::Knot(k) => {
                    if held.is_some_and(|s| s.name() == "shears") { b.mobs.cut(Tie::Post(k), true) } else { b.mobs.use_knot(k, b.env.who, shift) }
                }
                Pointed::Pail(k) if k < b.mobs.pails.len() => {
                    let used = b.mobs.use_pail(k, held.map_or("", |s| s.name()), shift);
                    self.settle(p, inv, lv, off, used)
                }
                _ => false,
            };
            if used {
                self.events.push(Event::Swing);
                return true;
            }
        }
        false
    }

    /// Player.attack：蓄力、暴击、疾跑击退、剑横扫、磨损。
    fn strike(&mut self, p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, b: &mut Beasts, i: usize) {
        let tool = inv.selected_stack();
        let name = tool.map_or("", |t| t.name());
        if p.mode == GameMode::Creative && b.mobs.list[i].kind == sim::mob::Kind::Scarecrow {
            return b.mobs.hit_crow(i, b.env.who, true, false);
        }
        let blow = self.blow(p, name);
        let Blow { damage, crit, .. } = blow;
        let (id, at) = (b.mobs.list[i].id, b.mobs.list[i].bbox());
        if !b.mobs.hurt(&Sight(w), i, damage, b.env.who, Some(p.pos), blow.knock) {
            p.sound("entity.player.attack.nodamage", 1.0, 1.0, 0.0);
            return;
        }
        // 森罗厨房 HinderEvent：有“阻碍”时打中的给缓慢 II 5 秒
        if p.vitals.has(sim::vitals::Effect::Hinder) {
            b.mobs.list[i].slow = 100;
        }
        // 森罗酒馆 EffectEvent.onLivingDeath：有“血腥玛丽”时打死的回它血量上限的 1/3（取整）
        if !b.mobs.list[i].alive() && p.vitals.has(sim::vitals::Effect::BloodyMary) {
            let n = (b.mobs.list[i].max_hp() / 3.0).floor();
            if n > 0.0 {
                p.vitals.heal_by(n);
            }
        }
        // 森罗厨房 VitalityEvent：有“活力”时打死成年动物（AgeableMob），原地冒出一只同种的幼崽
        let m = &b.mobs.list[i];
        if !m.alive() && !m.baby() && p.vitals.has(sim::vitals::Effect::Vitality) && !matches!(m.kind, sim::mob::Kind::Rat | sim::mob::Kind::Sparrow | sim::mob::Kind::Scarecrow) {
            let (kind, pos) = (m.kind, m.pos);
            b.mobs.spawn(kind, pos, true, false);
        }
        let m = &b.mobs.list[i];
        if crit {
            let puff = sim::level::Event::Puff { kind: "crit", pos: m.pos + DVec3::Y * m.height() * 0.6, spread: DVec3::splat(m.width() * 0.5), count: 12 };
            b.mobs.out.events.push(puff);
        }
        if blow.sweeps(p, name) {
            self.sweep_mobs(p, w, b, &at, id);
            self.swept = Some((at, id));
        }
        self.follow_through(p, inv, &blow, name);
    }

    /// 这一下的蓄力、暴击、疾跑击退、伤害；蓄力从头来。
    pub(crate) fn blow(&mut self, p: &Player, name: &str) -> Blow {
        let (damage, speed) = weapon(name);
        let own = &p.vitals;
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
        let damage = damage * (0.2 + k * k * 0.8) * if crit { 1.5 } else { 1.0 };
        // attack_knockback：每点多退 0.5（causeExtraKnockback）
        let knock = if dash { 0.9 } else { 0.4 } + 0.5 * own.attribute(attribute::ATTACK_KNOCKBACK, 0.0, 1.0).unwrap_or(0.0);
        Blow { damage, knock, strong, dash, crit }
    }

    /// 横扫带到的动物。`at` = 正中那一个的身体，`id` 是它的编号。
    pub(crate) fn sweep_mobs(&self, p: &Player, w: &impl EditWorld, b: &mut Beasts, at: &sim::Aabb, id: u32) {
        let near = at.inflate(SWEEP);
        for j in 0..b.mobs.list.len() {
            let o = &b.mobs.list[j];
            if o.id != id && Some(o.id) != b.ride && !o.has(sim::mob::flag::TAME) && o.pos.distance_squared(p.pos) < 9.0 && o.bbox().intersects(&near) {
                if b.mobs.hurt(&Sight(w), j, 1.0, b.env.who, Some(p.pos), 0.4) && p.vitals.has(sim::vitals::Effect::Hinder) {
                    b.mobs.list[j].slow = 100;
                }
            }
        }
    }

    /// 打中以后自己这边的：疾跑停下、响声、体力、磨损。
    pub(crate) fn follow_through(&mut self, p: &mut Player, inv: &mut Inventory, blow: &Blow, name: &str) {
        let Blow { strong, dash, crit, .. } = *blow;
        let (tool, sweep) = (inv.selected_stack(), blow.sweeps(p, name));
        if dash {
            p.sound("entity.player.attack.knockback", 1.0, 1.0, 0.0);
            p.sprinting = false;
            p.delta.x *= 0.6;
            p.delta.z *= 0.6;
        }
        p.sound(match (crit, sweep, strong) {
            (true, ..) => "entity.player.attack.crit",
            (_, true, _) => "entity.player.attack.sweep",
            (_, _, true) => "entity.player.attack.strong",
            _ => "entity.player.attack.weak",
        }, 1.0, 1.0, 0.0);
        p.tire(0.1);
        if p.mode != GameMode::Creative
            && let Some(t) = tool.filter(|t| t.durability() > 0 && weapon(name) != (1.0, 4.0))
        {
            let left = t.wear(if name.ends_with("_sword") { 1 } else { 2 });
            if left.is_none() {
                self.events.push(Event::Sound("entity.item.break"));
            }
            *inv.hand(false) = left;
        }
    }

    /// 对动物、桶做完一件事，手里的东西怎么变。返回 false = 没反应。
    fn settle(&mut self, p: &Player, inv: &mut Inventory, lv: &mut Level, off: bool, used: sim::mob::Used) -> bool {
        use sim::mob::Used;
        let creative = p.mode == GameMode::Creative;
        let held = *inv.hand(off);
        let got = match used {
            Used::Pass => return false,
            Used::Spend if !creative => {
                inv.take(off, 1);
                None
            }
            Used::Wear if !creative => {
                *inv.hand(off) = held.and_then(|t| t.wear(1));
                None
            }
            Used::Spend | Used::Wear | Used::Done => None,
            Used::Trade(n) => {
                if !creative {
                    inv.take(off, 1);
                }
                Stack::named(n, 1)
            }
            Used::Give(n) => Stack::named(n, 1),
            Used::Cage(tag) => {
                if !creative {
                    inv.take(off, 1);
                }
                Stack::named("chicken_cage", 1).map(|s| Stack { tag, ..s })
            }
            Used::Ride(id) => {
                self.events.push(Event::Ride(id));
                None
            }
        };
        if let Some(s) = got {
            let hand = inv.hand(off);
            if hand.is_none() {
                *hand = Some(s);
            } else if inv.add(s, creative) > 0 {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
            }
        }
        true
    }

    /// 右键点动物。返回 true = 有反应，不再往下走。
    #[allow(clippy::too_many_arguments)]
    fn touch(&mut self, p: &mut Player, shift: bool, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts, i: usize) -> bool {
        // TeapotItem.interactLivingEntity：煮着 / 煮好的茶、装着岩浆的壶往动物身上浇，烫 3 点
        for off in [false, true] {
            let Some(s) = *inv.hand(off) else { continue };
            let (status, fluid) = (s.tag & 3, s.tag >> 2 & 3);
            if s.name() != "teapot" || status == 0 && fluid != 2 {
                continue;
            }
            if status == 2 {
                *inv.hand(off) = Some(sim::food::kc::teapot_poured(s));
            } else if status == 0 && p.vitals.rand() < 0.3 {
                *inv.hand(off) = Some(Stack { tag: 0, ..s });
            }
            let m = &b.mobs.list[i];
            let at = m.pos + DVec3::Y * (m.height() * 0.85 + 0.25);
            b.mobs.hurt_from(&Sight(&*w), i, 3.0, sim::vitals::Cause::Lava, 0, None, 0.0);
            p.sound("block.fire.extinguish", 1.0, 1.0, 0.0);
            lv.puff("lava", at, DVec3::splat(0.33), 10);
            self.events.push(Event::Swing);
            return true;
        }
        for off in [false, true] {
            let held = *inv.hand(off);
            if off && held.is_none() || held.is_some_and(|s| s.name() == "chicken_cage" && s.tag != 0) {
                continue;
            }
            let used = b.mobs.interact(i, held.map(|s| s.name()), &b.env, &|q| at(&*w, q));
            let id = b.mobs.list[i].id;
            let note = |lv: &mut Level, item| lv.notes.add(Trigger::PlayerInteracted, || Done { item, who: vec![EntityId::Mob(id)], ..Done::default() });
            if self.settle(p, inv, lv, off, used) {
                // 骑上、让坐下这些没用到手里东西的算空手（InteractionResult.withoutItem）
                use sim::mob::Used;
                note(lv, held.filter(|_| matches!(used, Used::Spend | Used::Wear | Used::Trade(_) | Used::Cage(_))));
                self.events.push(Event::Swing);
                return true;
            }
            // 模组物品的 interactLivingEntity（mod-item-actions design.md D3）
            let mut now = held;
            if let Some(x) = edit(w, lv, |e| e.mod_item_interact(&mut now, p, off, shift, &mut b.mobs.list[i])) {
                *inv.hand(off) = now;
                if x.result.consumes_action() {
                    note(lv, held);
                    if x.result == InteractionResult::Success {
                        self.events.push(Event::Swing);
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
        let Some(s) = *inv.hand(off) else { return false };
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
        } else if s.name() == "scarecrow" {
            let Some(h) = hit else { return false };
            let c = if reg().collision(at(w, h.pos)).is_empty() { h.pos } else { h.pos + IVec3::Y };
            let pos = c.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            let [x, y] = sim::mob::Kind::Scarecrow.spec().size;
            let room = sim::Aabb::at_feet(pos, x, y);
            let mut near = Vec::new();
            sim::collide::collect(&*w, &room, Default::default(), &mut near);
            if near.iter().any(|b| b.intersects(&room)) {
                return false;
            }
            let id = b.mobs.spawn(sim::mob::Kind::Scarecrow, pos, false, false);
            if let Some(m) = b.mobs.find(id).map(|i| &mut b.mobs.list[i]) {
                let yaw = p.y_rot + 180.0;
                (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
                m.set(sim::mob::flag::KEEP, true);
            }
        } else if s.name() == "shepherd_staff" {
            b.mobs.toggle_herding(&b.env);
            self.out.delay = Some(20); // 按住不放不来回切
            self.events.push(Event::Swing);
            return true;
        } else if let Some(k) = crate::wear::armor_slot(s.id) {
            // Equipable.swapWithEquipmentSlot：一模一样的不换；身上原来那件到手里（创造模式身上空着时手里的不少）
            if inv.armor[k].is_some_and(|a| a.same(&s) && a.tag == s.tag) {
                return false;
            }
            let old = inv.armor[k].replace(s.with(1).unwrap_or(s));
            if old.is_some() || p.mode != GameMode::Creative {
                *inv.hand(off) = old;
            }
            self.events.push(Event::Swing);
            return true;
        } else if crate::wear::is_binocular(s.id) {
            // BinocularItem.use：startUsingItem，按住右键一直举着（UseAnim.SPYGLASS），不挥手
            self.scoping = Some(off);
            return true;
        } else if s.name() == "elytra" {
            // Equippable：右键穿上，身上原来那件换到手里
            let old = inv.wear_wings(s);
            *inv.hand(off) = old;
            p.sound("item.armor.equip_elytra", 1.0, 1.0, 0.0);
            self.events.push(Event::Swing);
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
                && inv.add(m, false) > 0
            {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: m });
            }
            self.events.push(Event::Swing);
            return true;
        } else if s.name() == "carrot_on_a_stick" {
            if !b.ride.is_some_and(|id| b.mobs.spur(id)) {
                return false;
            }
            if p.mode != GameMode::Creative {
                *inv.hand(off) = s.wear(7);
                if inv.hand(off).is_none() {
                    self.events.push(Event::Sound("entity.item.break"));
                }
            }
            self.events.push(Event::Swing);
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
        self.events.push(Event::Swing);
        if !off {
            self.events.push(Event::ItemUsed);
        }
        true
    }

    fn start_attack(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        if p.mode == GameMode::Spectator {
            return true;
        }
        if let Some(Wire::Link(a, b)) = self.wire {
            lv.unlink(a, b);
            self.wire = None;
            self.events.push(Event::Sound("furniture.item.wrench.remove_link"));
            self.events.push(Event::Swing);
            return true;
        }
        if let Some(i) = self.mob {
            // 精妙背包工具切换：拿着工具打生物换成剑
            crate::pack_work::swap_for_mob(inv, lv);
            // 攻击实体事件（mod-interaction-events D4）：取消了这一下不生效，冷却照样重置（MultiPlayerGameMode.attack）
            if crate::bus::attack_entity(lv, &*w, p, inv, &b.mobs.list[i]) {
                self.strength = 0;
            } else {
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
                Pointed::Pail(k) if k < b.mobs.pails.len() => b.mobs.hit_pail(k),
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
        let bare = mine_speed(tool, id);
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
        if !creative && can_harvest(tool, id) {
            self.tired += 0.005;
        }
        // Item.mineBlock：工具磨损（剑 2 点）
        if !creative
            && reg().block(id).hardness != 0.0
            && let Some(t) = tool.filter(|t| t.durability() > 0)
        {
            let left = t.wear(if t.name().ends_with("_sword") { 2 } else { 1 });
            if left.is_none() {
                self.events.push(Event::Sound("entity.item.break"));
            }
            *inv.hand(false) = left;
        }
    }

    fn start_destroy(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, h: BlockHit) {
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
            if crate::bus::fire::<sim::hooks::LeftClickBlock>(lv, w, &mut ev) {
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
            // 精妙背包工具切换：开始挖时换成背包里最合适的工具
            crate::pack_work::swap_for_block(p, inv, lv, id, &mut self.last_mined);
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
    fn continue_destroy(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, h: BlockHit) -> bool {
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
        if inv.carry.is_some() {
            self.out.delay = Some(6);
            self.put(p, shift, inv, w, lv, b);
            return;
        }
        // 遗留：Carry On 的逻辑迁成模组以后删（mod-client-render D7）。模组列表里没有 carryon 时搬不起来；
        // Carry On 的按键绑着时看它按着没有，解绑了看潜行（PickupHandler#canCarryGeneral 的 keyPressed）
        if self.carry && lv.hooks.has_mod("carryon") && inv.selected_stack().is_none() && inv.offhand.is_none() && !p.riding && self.lift(p, inv, w, lv, b) {
            self.out.delay = Some(6);
            return;
        }
        // 规则 rightclicks.json / placeevents.json
        // 右键方块事件：在主手、副手之前触发一次，取消了两只手都不处理。
        // NeoForge 的 RightClickBlock 在物品 useOn 之前，所以在扳手拉线、拴绳点栅栏之前；
        // Carry On 以 HIGH 优先级订阅同一事件、搬成了就取消，所以放下、抱起在它之前（搬成了不触发）。
        // 指着动物、展示框这些时 hit_block 是 None，不触发
        if let Some(h) = self.hit_block(w) {
            let mut ev = sim::hooks::UseItemOn { pos: h.pos, state: at(w, h.pos), face: h.normal, point: h.point, inside: h.inside, actor: &crate::bus::actor(p, inv), cancel: false };
            if crate::bus::fire::<sim::hooks::UseItemOn>(lv, w, &mut ev) {
                return;
            }
        }
        let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
        if let Some(Wire::Node(q)) = self.wire {
            use sim::furniture::power::Wired;
            let last = self.linking;
            match edit(w, lv, |e| e.wire_up(last, q, shift)) {
                Wired::Nothing => return,
                Wired::Picked => self.linking = Some(q),
                Wired::Linked => self.linking = shift.then_some(q),
            }
            self.events.push(Event::Swing);
            return;
        }
        // 右键实体事件（mod-interaction-events D4）：取消了生物不反应，照没点到往下走
        if let Some(i) = self.mob
            && !crate::bus::entity_interact(lv, &*w, p, inv, &b.mobs.list[i])
            && self.touch(p, shift, inv, w, lv, b, i)
        {
            return;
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
        if hit.is_none()
            && let Some((off, item)) = inv.selected_stack().map(|s| (false, s)).or(inv.offhand.map(|s| (true, s)))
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
        let bypass = |s: Option<Stack>| s.is_none_or(|s| matches!(s.name(), "hammer" | "screwdriver" | "survey_tools"));
        let skip = shift && (inv.selected_stack().is_some() || inv.offhand.is_some()) && !(bypass(inv.selected_stack()) && bypass(inv.offhand));
        let off_item = inv.offhand;
        for off in [false, true] {
            // 森罗烧烤穿串 / 拆串换掉的副手
            let mut new_off: Option<Option<Stack>> = None;
            let before = *inv.hand(off);
            let mut held = before;
            let bar: [_; 9] = std::array::from_fn(|i| inv.items[i]);
            let seated = p.riding && b.ride.is_none();
            let mut hand = Hand { held: &mut held, creative, hungry: p.can_eat(false), ate: None, eye, give: Vec::new(), hotbar: (!off).then_some(bar), seated, meal: None, bag: (!off).then_some(inv.items), shift, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: inv.selected, effects: Vec::new() };
            let mut placed = None;
            let mut meal = None;
            let mut open_pack = false;
            let mut open_toolbox = false;
            let mut open_manual = false;
            let mut open_pocket = false;
            let mut open_survey = None;
            let mut open_projector = false;
            // 模组物品的行为（mod-item-actions design.md D2）：问过没有，最后挥不挥手
            let (mut modded, mut swing) = (false, true);
            // 放置事件在 Edits::place_as 里触发
            let who = crate::bus::actor(p, inv);
            let mut route = Route::Item;
            let did = edit(w, lv, |e| {
                if let Some(h) = hit {
                    let u = make(h);
                    if !skip && (!off || hand.held.is_some()) {
                        let d = e.use_block(&u, &mut hand);
                        if d != Did::Pass {
                            route = Route::Block;
                            return Some(d);
                        }
                    }
                    // 森罗烧烤 SkewerPlatePlacement（RightClickBlock，先于方块）：潜行拿串 / 串盘点实心方块顶上，摆一个盘子
                    if shift
                        && !off
                        && let Some(s) = *hand.held
                    {
                        let list = if s.name() == "skewer_plate" {
                            sim::food::kg::plate_items(&e.lv.packs, s.tag)
                        } else if sim::food::kg::plate_skewer(s.id) {
                            vec![Stack { count: 1, ..s }]
                        } else {
                            Vec::new()
                        };
                        if !list.is_empty() && e.place_plate(u.pos, u.face, u.yaw, list) {
                            hand.spend();
                            return Some(Did::Done);
                        }
                    }
                    // SkewerRecipeBookItem.useOn：点方块侧面把串谱挂上去
                    if !off
                        && let Some(s) = *hand.held
                        && s.name() == "skewer_recipe_book"
                        && e.hang_book(u.pos, u.face, s)
                    {
                        hand.spend();
                        return Some(Did::Done);
                    }
                    // 森罗酒馆 VanillaBottlePlaceEvent：潜行拿水瓶、蜂蜜瓶点方块，摆一个酒馆的瓶子
                    if shift
                        && let Some(s) = *hand.held
                        && let Some(b) = match s.name() {
                            "water_bottle" => reg().default_of("tavern_water_bottle"),
                            "honey_bottle" => reg().default_of("tavern_honey_bottle"),
                            _ => None,
                        }
                    {
                        placed = e.place_as(b, u, &who);
                        if let Some((pos, _)) = placed {
                            e.lv.sound(pos, "block.glass.place", 1.0, 1.0);
                            hand.spend();
                            return Some(Did::Done);
                        }
                    }
                    // BackpackItem.useOn：潜行时先对着箱子存取（存放 / 补货升级），不然放下背包
                    if shift
                        && let Some(mut s) = *hand.held
                        && sim::backpack::is_backpack(s.id)
                    {
                        if e.pack_interact(u.pos, u.face, &mut s) {
                            *hand.held = Some(s);
                            return Some(Did::Done);
                        }
                        placed = reg().default_of(s.name()).and_then(|b| e.place_as(b, u, &who));
                        let (pos, _) = placed?;
                        // 创造模式手上的不少：放下的是复制的一份（getBackpackCopy）
                        if creative {
                            e.lv.copy_pack(&mut s);
                        }
                        e.unpack(pos, s);
                        hand.spend();
                        return Some(Did::Done);
                    }
                    // ToolboxItem.useOn：潜行放成工具箱方块（东西带进去）
                    if shift
                        && let Some(s) = *hand.held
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
                            meal = eat_mod(*hand.held, off);
                        }
                        match x.result {
                            InteractionResult::Success | InteractionResult::Consume => return Some(x.open.map_or(Did::Done, Did::Open)),
                            InteractionResult::Fail => return None,
                            InteractionResult::Pass | InteractionResult::TryEmptyHand => {}
                        }
                    }
                    if hand.held.is_some() {
                        match e.use_item_on(&u, &mut hand) {
                            Did::Pass => {}
                            d => return Some(d),
                        }
                    }
                    // BlockItemBalloon.useOn：潜行 = 高度 +1；不潜行照常放，再往上挪那么多格
                    if let Some(s) = *hand.held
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
                    if let Some(s) = *hand.held {
                        let powder = s.name() == "powder_snow_bucket";
                        let item = if powder { reg().default_of("powder_snow").unwrap_or(AIR) } else { s.id };
                        // TeapotItem.useOn：不潜行不放下（去舀水 / 对着杯子倒茶）
                        // TeacupItem.useOn：茶杯也是不潜行不放下（直接喝）
                        let cup = reg().default_of(s.name()).is_some_and(|b| sim::level::kind(b) == sim::level::Kind::KcTeacup);
                        // PendingSeasoningItem.useOn：待摇匀的调料也是潜行才放下（不然就是摇）
                        // 森罗酒馆 DrinkBlockItem / CocktailBlockItem.useOn：不潜行就是喝
                        let drink = reg().default_of(s.name()).is_some_and(|b| sim::level::kind(b) == sim::level::Kind::KtDrink || reg().block(b).is("KtCocktailBlock"));
                        let teapot = (s.name() == "teapot" || cup || drink || s.name() == "pending_seasoning") && !shift;
                        if (powder || reg().as_block(item).is_some()) && !matches!(s.name(), "lily_pad" | "frogspawn") && !teapot {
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
                // Item.use：桶、睡莲叶，准星可以指着水
                route = Route::Air;
                let Some(s) = *hand.held else { return Some(Did::Pass) };
                // 森罗烧烤 SkeweringHandler（RightClickItemEvent，先于 Item.use）：潜行拆副手的串；主手拿料往副手的木棍 / 串上穿
                use sim::food::kg;
                let at_feet = p.pos.floor().as_ivec3();
                if shift && let Some(o) = off_item.filter(|o| kg::can_split(e.lv, o)) {
                    if let Some(parts) = kg::split(e.lv, &o) {
                        new_off = Some(o.with(o.count - 1));
                        hand.give.extend(parts);
                        e.lv.sound(at_feet, "grilling.skewer_disassemble", 0.8, 1.0);
                    }
                    return Some(Did::Done);
                }
                // OilFillingHandler.onRightClickItem：主手油桶、副手油壶
                if !off && let Some(t) = kg::bucket_oil(s.name()) && let Some(o) = off_item.filter(|o| o.name() == "oil_pot") {
                    match kg::fill_pot_item(o, t) {
                        Some(n) => {
                            new_off = Some(Some(n));
                            let pitch = 0.8 + 0.5 * kg::oil_count(n.tag).min(64) as f32 / 64.0;
                            e.lv.sound(at_feet, if t == 3 { "item.bucket.empty_lava" } else { "item.bucket.empty" }, 0.9, pitch);
                            if !creative {
                                *hand.held = Stack::named("bucket", 1);
                            }
                        }
                        None => hand.say = Some(("message.kaleidoscope_grilling.oil_type_mismatch", vec![])),
                    }
                    return Some(Did::Done);
                }
                if !off && !shift && let Some(o) = off_item {
                    let roll = (e.lv.time.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as u8 % 6 + 4;
                    if let Some(next) = kg::thread(e.lv, o, s, roll) {
                        if o.name() == "stick" {
                            hand.give.extend(o.with(if creative { o.count } else { o.count - 1 }));
                        }
                        new_off = Some(Some(next));
                        if !creative {
                            hand.spend();
                        }
                        e.lv.sound(at_feet, "grilling.action_success", 0.7, 1.0);
                        return Some(Did::Done);
                    }
                }
                // 模组物品的 use：带行为的不再往下按名字找；没有结果时轮到另一只手
                if let Some(x) = e.mod_item_use(hand.held, p, off, shift) {
                    (modded, swing) = (true, x.result != InteractionResult::Consume);
                    if x.eat {
                        meal = eat_mod(*hand.held, off);
                    }
                    if !x.result.consumes_action() {
                        return Some(Did::Pass);
                    }
                    return Some(x.open.map_or(Did::Done, Did::Open));
                }
                // UnfinishedSkewerItem.use：潜行拆开；不潜行时穿满 3 块的变秘制串
                if s.name() == "unfinished_skewer" {
                    if shift {
                        if let Some(parts) = kg::split(e.lv, &s) {
                            hand.give.extend(parts);
                            hand.spend();
                        }
                    } else if let Some(x) = kg::finish_secret(e.lv, &s) {
                        *hand.held = Some(Stack { count: s.count, ..x });
                    }
                    return Some(Did::Done);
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
                if sim::backpack::is_backpack(s.id) {
                    open_pack = true;
                    return Some(Did::Done);
                }
                // ToolboxItem.use：开界面
                if s.name() == "toolbox" {
                    open_toolbox = true;
                    return Some(Did::Done);
                }
                // PocketComputerItem.use：开机、开界面
                if s.name() == "system_pocket_computer" {
                    open_pocket = true;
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
                    if let Some(h) = hand.held.as_mut() {
                        h.tag = 0;
                    }
                    return Some(Did::Done);
                }
                // SurveyResultItem.use：扫描图才开界面
                if s.name() == "survey_result" && matches!(sim::tech::item_data(s.tag), Some(sim::tech::ItemData::Survey(sim::tech::reservoir::Survey::Scan { .. }))) {
                    open_survey = Some(s.tag);
                    return Some(Did::Done);
                }
                // WirecutterItem.use：剪掉准星对着的那根电线，线圈收进背包（removeInsertAndDropConnection）
                if s.name() == "wirecutter" {
                    let reach = if creative { 5.0 } else { 4.5 };
                    if let Some(c) = e.ie_cut_looked(hand.eye, p.look_vector().as_dvec3(), reach, creative) {
                        hand.give.push(c);
                        if !creative {
                            hand.wear();
                        }
                    }
                    return Some(Did::Done);
                }
                // SkewerRecipeBookItem.use：副手拿木棍，照串谱从背包里找料穿一串
                if s.name() == "skewer_recipe_book"
                    && !off
                    && let Some(stick) = off_item.filter(|o| o.name() == "stick")
                    && kg::book_record(s.tag).is_some()
                    && let Some(mut bag) = hand.bag
                {
                    match kg::book_craft(e.lv, s.tag, &mut bag, hand.sel, creative) {
                        Ok(Some(out)) => {
                            hand.bag = Some(bag);
                            if !creative {
                                new_off = Some(stick.with(stick.count - 1));
                            }
                            hand.give.push(out);
                            e.lv.sound(at_feet, "grilling.action_success", 0.7, 1.0);
                            return Some(Did::Done);
                        }
                        Ok(None) => {}
                        Err(miss) => {
                            hand.say = Some(("message.kaleidoscope_grilling.skewer_book_missing", vec![sim::uses::Arg::Item(miss), sim::uses::Arg::Num(1)]));
                            return Some(Did::Pass);
                        }
                    }
                }
                // SkewerPlateItem.use：盘里有串就吃 16 刻（吃营养最高的那串）
                if s.name() == "skewer_plate" && !shift {
                    let Some((_, f)) = plate_pick(e.lv, s.tag) else { return Some(Did::Pass) };
                    meal = Some(Eating { off, id: s.id, left: 16, food: Food { ticks: 16, always: true, ..f }, skewer: false });
                    return Some(Did::Done);
                }
                // 森罗烧烤 MultiBiteSkewerItem.use：串不饿也能吃，按吃法定时长（三口的随机两种节奏）；秘制串要穿满 3 块，营养按料算
                if let Some(f) = food(s.name())
                    && let Some((ticks, bites)) = kg::profile(s.name(), e.lv.time & 1 != 0)
                {
                    let secret = s.name() == "secret_skewer";
                    if secret && kg::rec(e.lv, s.tag).ings.len() != 3 {
                        return Some(Did::Pass);
                    }
                    let f = if secret { kg::secret_food(e.lv, &s).0 } else { f };
                    meal = Some(Eating { off, id: s.id, left: ticks, food: Food { ticks, always: true, ..f }, skewer: true });
                    let n = ["one", "two", "three", "four"][bites.len().clamp(1, 4) - 1];
                    e.lv.sound(at_feet, format!("grilling.{n}_skewer_eat"), 1.0, 1.0);
                    return Some(Did::Done);
                }
                if let Some(f) = food(s.name()).filter(|f| p.can_eat(f.always)) {
                    meal = Some(Eating { off, id: s.id, left: f.ticks, food: f, skewer: false });
                    return Some(Did::Done);
                }
                // RawDoughItem.use：一直按着拉面（72000 刻，松手时够 30 刻就变面条）
                // TransmutationLunchBagItem.use：袋里有吃的就吃 32 刻
                if s.name() == "transmutation_lunch_bag" {
                    let items = sim::food::kc::lunch_items(&e.lv.packs, s.tag);
                    let Some(first) = items.iter().flatten().find_map(|t| food(t.name())) else { return Some(Did::Pass) };
                    let f = sim::vitals::Food { nutrition: 0, modifier: 0.0, always: true, ticks: 32, drink: first.drink, left: None, effects: &[] };
                    meal = Some(Eating { off, id: s.id, left: 32, food: f, skewer: false });
                    return Some(Did::Done);
                }
                // PendingSeasoningItem.use：摇 4 秒，开始时沙沙一声
                if s.name() == "pending_seasoning" {
                    let f = sim::vitals::Food { nutrition: 0, modifier: 0.0, always: true, ticks: SHAKE, drink: false, left: None, effects: &[] };
                    meal = Some(Eating { off, id: s.id, left: SHAKE, food: f, skewer: false });
                    e.lv.sound(at_feet, "grilling.shake_seasoning", 0.8, 1.0);
                    return Some(Did::Done);
                }
                // MolotovBlockItem.use：按住蓄力，像举三叉戟
                if s.name() == "molotov" {
                    let f = sim::vitals::Food { nutrition: 0, modifier: 0.0, always: true, ticks: MOLOTOV, drink: false, left: None, effects: &[] };
                    meal = Some(Eating { off, id: s.id, left: MOLOTOV, food: f, skewer: false });
                    return Some(Did::Done);
                }
                // ShakerItem.use：三格都装了、还没摇过才能摇
                if s.name() == "shaker" {
                    let items = sim::food::kt::shaker_items(&e.lv.packs, s.tag);
                    let n = items[..sim::food::kt::SHAKER_SLOTS].iter().flatten().count();
                    if items[sim::food::kt::SHAKER_SLOTS].is_some() || n == 0 {
                        return Some(Did::Pass);
                    }
                    if n < sim::food::kt::SHAKER_SLOTS {
                        hand.say = Some(("message.kaleidoscope_tavern.shaker.amount_too_low", vec![]));
                        return Some(Did::Pass);
                    }
                    let f = sim::vitals::Food { nutrition: 0, modifier: 0.0, always: true, ticks: SHAKER, drink: false, left: None, effects: &[] };
                    meal = Some(Eating { off, id: s.id, left: SHAKER, food: f, skewer: false });
                    return Some(Did::Done);
                }
                // 屠宰工艺 SoapItem.use：冒一个泡，搓 32 刻
                if s.name() == "soap" {
                    e.lv.puff("bubble_pop", p.pos + DVec3::new(0.5, 1.0, 0.5), DVec3::new(0.25, 0.5, 0.25), 1);
                    let t = sim::food::bc::SOAP_TICKS;
                    let f = sim::vitals::Food { nutrition: 0, modifier: 0.0, always: true, ticks: t, drink: false, left: None, effects: &[] };
                    meal = Some(Eating { off, id: s.id, left: t, food: f, skewer: false });
                    return Some(Did::Done);
                }
                if s.name() == "raw_dough" {
                    let f = sim::vitals::Food { nutrition: 0, modifier: 0.0, always: true, ticks: DOUGH, drink: false, left: None, effects: &[] };
                    meal = Some(Eating { off, id: s.id, left: DOUGH, food: f, skewer: false });
                    return Some(Did::Done);
                }
                let (from, dir, _) = ray(p, 1.0, 1.0, look);
                if s.name() == "television_remote" {
                    return Some(if e.remote(from, dir) { Did::Done } else { Did::Pass });
                }
                if s.name() == "package" {
                    e.open_package(p.pos, s);
                    *hand.held = s.with(s.count - 1);
                    return Some(Did::Done);
                }
                let source = match s.name() {
                    "bucket" | "glass_bottle" | "lily_pad" | "frogspawn" | "teapot" => {
                        let (from, dir, range) = ray(p, 1.0, reach(p), look);
                        pick_fluid(&*e, from, dir, range, true)
                    }
                    "water_bucket" | "lava_bucket" => hit,
                    n if world::reg().mod_bucket(n).is_some() => hit,
                    _ => return Some(Did::Pass),
                };
                let Some(h) = source else { return Some(Did::Pass) };
                if s.name() == "teapot" {
                    return Some(if e.teapot_scoop(h.pos, &mut hand) { Did::Done } else { Did::Pass });
                }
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
            // 森罗菜谱一键下料扣了背包里的料
            if let Some(b) = hand.bag.filter(|b| *b != inv.items) {
                inv.items = b;
            }
            if let Some((k, a)) = hand.say.take() {
                self.events.push(Event::Say(k, a));
            }
            if hand.hurt.1 > 0.0 {
                p.hurt_in(&Sight(&*w), hand.hurt.0, hand.hurt.1);
            }
            for (e, t, a) in std::mem::take(&mut hand.effects) {
                p.affect(e, t, a);
            }
            // 屠宰工艺 cancelEat：一身臭味（PungentReek）吃不下东西、喝不下药水和奶，反胃 5 秒
            if let Some(m) = meal
                && p.vitals.has(sim::vitals::Effect::PungentReek)
                && (food(sim::item::name(m.id)).is_some() || sim::item::name(m.id).ends_with("potion"))
            {
                p.affect(sim::vitals::Effect::Nausea, 100, 0);
                meal = None;
            }
            if meal.is_some() {
                if modded {
                    // 行为开始吃之前对这叠东西的改动要留下
                    *inv.hand(off) = held;
                }
                self.eating = meal;
                return;
            }
            if open_pack {
                self.events.push(Event::Backpack(if off { crate::pack_work::Where::Off } else { crate::pack_work::Where::Main(inv.selected) }));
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
            if open_pocket && let Some(s) = inv.hand(off).as_mut() {
                let id = lv.cc_pocket_use(s, p.pos);
                self.events.push(Event::Pocket(id));
                return;
            }
            if open_projector {
                self.events.push(Event::Projector(off));
                return;
            }
            if let Some(tag) = open_survey {
                self.events.push(Event::Survey(tag));
                return;
            }
            match hotbar.filter(|b| *b != bar) {
                Some(b) => inv.items[..9].copy_from_slice(&b),
                None => *inv.hand(off) = held,
            }
            if let Some(o) = new_off {
                inv.offhand = o;
            }
            // 装满的桶：留在手里，或者放进了物品栏
            let got = held.filter(|_| held != before).or(give.last().copied());
            for s in give {
                let left = inv.add(s, creative);
                if let Some(s) = s.with(left) {
                    lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            match did {
                None => return,
                Some(Did::Pass) if self.release(p, inv, w, lv, b, off, hit) => {
                    // SpawnEggItem.useOn
                    if let Some(h) = hit.filter(|_| before.is_some_and(|s| sim::mob::Kind::of_spawn_egg(s.name()).is_some())) {
                        note_use(lv, &*w, h, before, *inv.hand(off), Route::Item);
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
                lv.notes.add(Trigger::PlacedBlock, || Done { item: before, block: Some(at), ..Done::default() });
            }
            if let Some(h) = hit {
                note_use(lv, &*w, h, before, held, route);
            }
            if route == Route::Air {
                note_bucket(lv, &*w, hit, before, got);
            }
            if let Some((pos, id)) = placed {
                self.events.push(Event::Placed { pos, id });
                if kind(id) == Kind::Sign {
                    self.events.push(Event::Open(Menu::Sign(pos, false)));
                }
                match kind(id) {
                    Kind::Mat if before.is_some_and(|s| s.tag == 0) => self.events.push(Event::Open(Menu::Paint(pos))),
                    Kind::MailBox | Kind::Doorbell => self.events.push(Event::Open(Menu::Name(pos))),
                    _ => {}
                }
            }
            if let Some(f) = ate {
                p.bite(&f);
            }
            // 坐着吃盘子里的
            if let Some((s, f)) = dish.and_then(|s| Some((s, food(s.name())?))) {
                p.consume(s.name(), &f);
                p.sound("entity.generic.eat", 1.0, 1.0, 0.2);
                self.events.push(Event::Crumbs { id: s.id, count: 16 });
                if let Some(s) = f.left.and_then(|n| Stack::named(n, 1)).filter(|_| !creative)
                    && inv.add(s, false) > 0
                {
                    lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            if swing {
                self.events.push(Event::Swing);
            }
            if !off && before.is_some() && (placed.is_some() || before != held) {
                self.events.push(Event::ItemUsed);
            }
            return;
        }
    }

    /// Minecraft.pickBlockOrEntity：创造模式 addAndPickItem；生存只在物品栏里已有时把它挪到手上。
    /// 搬运（PickupHandler）：空手潜行右键，抱起准星指着的动物或存着东西的方块。
    fn lift(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> bool {
        let creative = p.mode == GameMode::Creative;
        if let Some(i) = self.mob {
            if b.ride == Some(b.mobs.list[i].id) || !b.mobs.liftable(i, p.pos, creative) {
                return false;
            }
            let m = b.mobs.lift(i);
            (self.mob, self.out.taken) = (None, true);
            lv.sound(m.pos.floor().as_ivec3(), "item.armor.equip_generic", 1.0, 0.5);
            inv.carry = Some(Box::new(Load::Beast(Box::new(m))));
        } else {
            let Some(h) = self.hit_block(w) else { return false };
            if p.pos.distance(h.pos.as_dvec3() + 0.5) > haul::rules(&lv.hooks).max_distance {
                return false;
            }
            let Some((id, inside)) = edit(w, lv, |e| e.lift(h.pos, creative)) else { return false };
            let hive = b.mobs.hives.remove(&h.pos);
            b.mobs.feeders.remove(&h.pos);
            lv.sound(h.pos, reg().block(id).sounds[3], 1.0, 0.5);
            inv.carry = Some(Box::new(Load::Block { id, inside, hive }));
        }
        self.events.push(Event::Swing);
        true
    }

    /// 搬运（PlacementHandler）：抱着东西右键放下；对着动物就摞上去。放不下时“噗”一声。
    fn put(&mut self, p: &Player, shift: bool, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) {
        let Some(load) = inv.carry.take() else { return };
        let hit = self.hit_block(w);
        let back = match *load {
            Load::Beast(m) => {
                if let Some(i) = self.mob.take() {
                    self.out.taken = true;
                    let at = b.mobs.list[i].pos;
                    match b.mobs.heap(*m, i) {
                        Ok(()) => {
                            lv.sound(at.floor().as_ivec3(), "entity.horse.saddle", 0.5, 1.5);
                            None
                        }
                        Err(m) => Some(Load::Beast(Box::new(m))),
                    }
                } else if let Some(h) = hit {
                    let q = if reg().state(at(w, h.pos)).flag(world::blocks::flag::REPLACEABLE) { h.pos } else { h.pos + h.normal };
                    let to = q.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                    let room = sim::Aabb::at_feet(to, m.width(), m.height());
                    if sim::collide::no_collision(&*w, &room, Default::default()) && !room.intersects(&p.bbox()) {
                        b.mobs.set_beast(*m, to);
                        None
                    } else {
                        Some(Load::Beast(m))
                    }
                } else {
                    Some(Load::Beast(m))
                }
            }
            Load::Block { id, inside, hive } => match hit {
                Some(h) => {
                    let u = Use { pos: h.pos, face: dir_of(h.normal), point: h.point, inside: h.inside, yaw: p.y_rot, pitch: p.x_rot, shift };
                    match edit(w, lv, |e| e.put_down(id, &inside, u, &p.bbox())) {
                        Some((pos, to)) => {
                            match hive {
                                Some(hv) => _ = b.mobs.hives.insert(pos, hv),
                                None if kind(to) == Kind::Beehive => b.mobs.add_hive(pos),
                                None => {}
                            }
                            if kind(to) == Kind::Feeder {
                                b.mobs.feeders.insert(pos);
                            }
                            lv.sound(pos, reg().block(to).sounds[2], 1.0, 0.5);
                            None
                        }
                        None => Some(Load::Block { id, inside, hive }),
                    }
                }
                None => Some(Load::Block { id, inside, hive }),
            },
        };
        match back {
            None => self.events.push(Event::Swing),
            Some(l) => {
                if hit.is_some() || self.mob.is_some() {
                    lv.sound(p.pos.floor().as_ivec3(), "block.lava.pop", 0.5, 0.5);
                }
                inv.carry = Some(Box::new(l));
            }
        }
    }

    fn pick_block(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &Level, b: &Beasts) {
        if p.mode == GameMode::Spectator {
            return;
        }
        let id = match self.thing {
            Some((Pointed::Frame(i), _)) => {
                let Some(f) = lv.frames.get(i) else { return };
                f.item.map(|s| s.id).or_else(|| reg().item(if f.glow { "glow_item_frame" } else { "item_frame" }))
            }
            Some((Pointed::Stand(_), _)) => reg().item("armor_stand"),
            Some((Pointed::Knot(_), _)) => reg().item("lead"),
            Some((Pointed::Mob(_) | Pointed::Player(_), _)) => None,
            Some((Pointed::Pail(k), _)) => b.mobs.pails.get(k).and_then(|p| reg().item(sim::farm::bucket_name("milk", p.milk as u32))),
            None => self.hit_block(w).and_then(|h| {
                let id = at(w, h.pos);
                reg().item_id(id).or_else(|| match sim::farm::placed(id) {
                    Some((what, n)) => reg().item(sim::farm::bucket_name(what, n)),
                    None => reg().item("egg").filter(|_| kind(id) == Kind::LaidEgg),
                })
            }),
        };
        let Some(id) = id else { return };
        if p.mode == GameMode::Creative {
            // AbstractComputerBlock.getCloneItemStack：电脑带着编号和标签
            let pos = self.thing.is_none().then(|| self.hit_block(w)).flatten().map(|h| h.pos);
            inv.add_and_pick(pos.and_then(|q| lv.cc_clone(q, at(w, q))).unwrap_or(Stack::new(id, 1)));
        } else if let Some(i) = (0..36).find(|&i| inv.items[i].is_some_and(|s| s.id == id)) {
            if i < 9 {
                inv.selected = i;
            } else {
                inv.pick_slot(i);
            }
        }
    }
}

/// SkewerPlateItem.highestNutritionIndex：盘里营养最高的那串和它的吃法（秘制串按料算）。
fn plate_pick(lv: &Level, tag: u32) -> Option<(usize, Food)> {
    let items = sim::food::kg::plate_items(&lv.packs, tag);
    let mut best: Option<(usize, Food)> = None;
    for (i, s) in items.iter().enumerate() {
        let f = if s.name() == "secret_skewer" { Some(sim::food::kg::secret_food(lv, s).0) } else { food(s.name()) };
        let Some(f) = f else { continue };
        if best.as_ref().is_none_or(|b| f.nutrition > b.1.nutrition) {
            best = Some((i, f));
        }
    }
    best
}

/// 吃下去以后的事：热食、调料、秘制串的料、金串、诅咒串、紫颂果。
fn eat_effects(p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, lv: &mut Level, held: &Stack, f: &Food) -> Vec<sim::food::kt::Instant> {
    let held = *held;
    // 森罗酒馆：酒、鸡尾酒、果汁桶（不给饱食，效果按酿造等级）
    let tavern = if matches!(f.left, Some("empty_bottle" | "empty_glassware")) || f.left == Some("bucket") && sim::food::kt::bucket_fluid(held.name()) > 2 {
        sim::food::kt::drink(p, &held, &lv.packs)
    } else {
        Vec::new()
    };
    {
        // 森罗烧烤 HotFoodHandler：热的吃下去效果时间翻倍、饱和多给，再加调料的效果
        use sim::food::kg;
        let before = kg::before_eat(p);
        let (hot, r) = (kg::is_hot(lv, &held), kg::rec(lv, held.tag));
        p.consume(held.name(), f);
        kg::after_eat(p, &before, &r, hot);
        // 屠宰工艺 dirtyHands：脏手吃完东西，三选一往下落（中毒 + 缓慢 + 饥饿 / 缓慢 + 饥饿 / 饥饿），各 30 秒
        if p.vitals.has(sim::vitals::Effect::DirtyHands) {
            use sim::vitals::Effect as E;
            let k = (p.vitals.rand() * 3.0) as u32;
            for (i, e) in [E::Poison, E::Slowness, E::Hunger].into_iter().enumerate() {
                if i as u32 >= k {
                    p.affect(e, 600, 0);
                }
            }
        }
        match held.name() {
            // SecretSkewerItem.finishFoodAndEffect：每块料的效果也吃进去（不算饱食），碗、瓶子还回来
            "secret_skewer" => {
                for i in kg::secret_food(lv, &held).1 {
                    let Some(f) = food(sim::item::name(i)) else { continue };
                    let v = &p.vitals;
                    let keep = (v.food, v.saturation, v.exhaustion);
                    p.consume(sim::item::name(i), &f);
                    (p.vitals.food, p.vitals.saturation, p.vitals.exhaustion) = keep;
                    if let Some(r) = f.left.and_then(|n| Stack::named(n, 1)).filter(|_| p.mode != GameMode::Creative)
                        && inv.add(r, false) > 0
                    {
                        lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: r });
                    }
                }
            }
            // GoldenSkewerItem.afterFoodCommitted
            "grilled_golden_skewer" => p.sound("block.beacon.power_select", 0.8, 1.15, 0.0),
            // CursedSkewerItem.afterFoodCommitted：吃了就死；有无敌的话先把无敌去掉，一半机会挡住
            "ordinary_skewer" => {
                let challenged = p.vitals.has(sim::vitals::Effect::Invincible);
                p.vitals.effects.retain(|x| x.0 != sim::vitals::Effect::Invincible);
                if challenged && p.vitals.rand() < 0.5 {
                    p.sound("item.shield.block", 1.0, 0.8, 0.0);
                    p.sound("block.amethyst_block.chime", 0.8, 1.35, 0.0);
                } else {
                    p.sound("entity.item.break", 1.0, 0.65, 0.0);
                    p.sound("entity.lightning_bolt.impact", 0.7, 0.55, 0.0);
                    p.vitals.cooldown = 0;
                    p.hurt_in(&Sight(w), sim::vitals::Cause::Magic, f32::MAX);
                }
            }
            _ => {}
        }
        if held.name() == "chorus_fruit" {
            p.teleport_randomly(w);
        }
    }
    tavern
}

impl crate::Game {
    /// 收到玩家的一个动作。任何时候都能调，不用等到一刻的开头。
    pub fn act(&mut self, a: Action, w: &mut impl EditWorld) -> Outcome {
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
        match a {
            Action::Gun(a) => {
                self.gun_act(a, w);
                return Outcome::default();
            }
            Action::Build(b) => {
                self.built = self.build(&b, w);
                return Outcome::default();
            }
            Action::BuildHistory { redo, strategy, reserved, shift } => {
                self.built = self.build_back(redo, strategy, reserved, shift, w);
                return Outcome::default();
            }
            _ => {}
        }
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
        if let Some((at, id)) = self.hands_on.swept.take() {
            self.sweep_players(w, &at, id);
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
        crate::pack_work::swap_for_mob(&mut self.inv, &mut self.lv);
        let name = self.inv.selected_stack().map_or("", |s| s.name());
        let blow = self.hands_on.blow(&self.player, name);
        let at = self.body_of(id).unwrap().bbox();
        if self.hit_player(id, w, blow.damage, blow.knock) {
            if blow.crit {
                let size = at.max - at.min;
                self.lv.events.push(sim::level::Event::Puff { kind: "crit", pos: at.min + size * DVec3::new(0.5, 0.6, 0.5), spread: DVec3::splat(size.x * 0.5), count: 12 });
            }
            if blow.sweeps(&self.player, name) {
                let mut b = Beasts { env: self.mob_env(), mobs: &mut self.mobs, ride: self.ride };
                self.hands_on.sweep_mobs(&self.player, w, &mut b, &at, id);
                self.sweep_players(w, &at, id);
            }
            self.hands_on.follow_through(&mut self.player, &mut self.inv, &blow, name);
        } else {
            self.player.sound("entity.player.attack.nodamage", 1.0, 1.0, 0.0);
        }
        self.hands_on.events.extend([Event::ResetSwap, Event::Swing]);
        out
    }

    /// 打中了别的玩家没有。规则 `pvp` 关着、对方创造或旁观时打不着。
    fn hit_player(&mut self, id: u32, w: &impl EditWorld, damage: f32, knock: f64) -> bool {
        use sim::vitals::Effect;
        let mut rivals = crate::rivals::Rivals { me: self.id, name: &self.cmd.me.name, others: &mut self.others };
        let hit = rivals.hurt(id, w, &self.lv, &mut self.mobs, self.player.pos, damage, knock);
        if hit
            && self.player.vitals.has(Effect::Hinder)
            && let Some(o) = self.others.iter_mut().find(|o| o.id == id)
        {
            o.player.affect(Effect::Slowness, 100, 1);
        }
        hit
    }

    /// 横扫带到旁边的玩家（Player.sweepAttack）。
    fn sweep_players(&mut self, w: &impl EditWorld, at: &sim::Aabb, id: u32) {
        let (near, from) = (at.inflate(SWEEP), self.player.pos);
        let hit: Vec<u32> = self.others.iter().filter(|o| o.present && o.id != id && o.player.pos.distance_squared(from) < 9.0 && o.player.bbox().intersects(&near)).map(|o| o.id).collect();
        for id in hit {
            self.hit_player(id, w, 1.0, 0.4);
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
            Event::Placed { pos, id } if kind(id) == Kind::Feeder => {
                self.mobs.feeders.insert(pos);
            }
            _ => {}
        }
    }
}
