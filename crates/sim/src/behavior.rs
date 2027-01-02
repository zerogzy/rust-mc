// 移植 Horizon 833aa39ae crates/horizon-world/src/level/hooks.rs 的间接形状入口。
// 改动：用本地 BlockCtx、状态编号和无符号标志，开放给方块行为。
//! 模组方块的行为（openspec 变更 mod-registry，design.md D6）。
//!
//! 照 26.3 `BlockBehaviour` / `Block` 的同名方法（snake_case），默认返回值也照它。模组注册方块时给一个实现了
//! [`BlockBehaviour`] 的值：形状方法在建注册表时对每个状态调一次，结果写进形状表，冻结以后网格化、物理、光照只查表；
//! 其余方法在游戏里到点时调（右键、放置、邻居变化、放下和移除、随机刻、计划刻）。
//!
//! 派发：`level.rs` 的 [`crate::level::Kind::Mod`] 是模组方块的类，各派发点多一个 `Kind::Mod =>` 分支查 [`of`]。

use crate::item::{Slot, Stack};
use crate::level::View;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use std::sync::OnceLock;
use world::BlockId;
use world::id::Identifier;
pub use crate::turn::{Mirror, Rotation};
pub use world::blocks::{Box6, Shapes, StateView};

// ---------------- setBlock 的标志位（26.3 `Block`） ----------------

/// 邻居收到邻居变化（`neighbor_changed`）。
pub const UPDATE_NEIGHBORS: u32 = 1;
/// 通知客户端重画（这里没有服务端和客户端之分，只是照抄常量）。
pub const UPDATE_CLIENTS: u32 = 2;
pub const UPDATE_INVISIBLE: u32 = 4;
pub const UPDATE_IMMEDIATE: u32 = 8;
/// 有它时邻居不收形状更新（`update_shape`）。
pub const UPDATE_KNOWN_SHAPE: u32 = 16;
pub const UPDATE_SUPPRESS_DROPS: u32 = 32;
pub const UPDATE_MOVE_BY_PISTON: u32 = 64;
pub const UPDATE_SKIP_SHAPE_UPDATE_ON_WIRE: u32 = 128;
/// 26.3 Block.UPDATE_LIMIT，独立于连锁通知的总数上限。
pub const UPDATE_LIMIT: u32 = 512;
/// 不调新方块的 `on_place`。
pub const UPDATE_SKIP_ON_PLACE: u32 = 512;
/// `setBlockAndUpdate`：1 | 2。
pub const UPDATE_ALL: u32 = 3;

/// 26.3 `InteractionResult`：`Success`（含 `SUCCESS`、`SUCCESS_SERVER`、`CONSUME` 三个常量，这里分成 `Success` 和
/// `Consume`）、`Fail`、`Pass`、`TryEmptyHandInteraction`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionResult {
    /// 处理了，手臂挥一下。
    Success,
    /// 处理了，不挥手。
    Consume,
    /// 没成。照 26.3：不算"已处理"，这只手接着走物品自己的使用。
    Fail,
    /// 没处理，交给后面的（物品自己的使用）。
    Pass,
    /// `use_item_on` 专用：交给空手处理（主手时接着调 `use_without_item`）。
    TryEmptyHand,
}

impl InteractionResult {
    /// 算不算"已处理"（26.3 `consumesAction`：只有 `Success` 覆盖成 true，`Fail` 用接口默认的 false）：是的话手里的
    /// 物品不再被使用。
    pub fn consumes_action(self) -> bool {
        matches!(self, Self::Success | Self::Consume)
    }
}

/// 右键点到的地方（26.3 `BlockHitResult`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// 点到的格子。
    pub pos: IVec3,
    /// 点到的面（`sim::place` 的方向编号：E W UP DOWN S N）。
    pub face: usize,
    /// 点到的点（世界坐标）。
    pub point: DVec3,
    /// 准星在方块里面（`isInside`）。
    pub inside: bool,
}

/// 做这件事的玩家（26.3 `Player`，右键的两个方法用）。现在只有用到的。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Player {
    /// 蹲着（`isCrouching`）：右键时按着潜行。
    pub crouching: bool,
}

/// 只读的世界（`update_shape` 用，26.3 `LevelReader`）：先看这批还没写回的改动。
pub struct BlockView<'e> {
    pub(crate) v: &'e Edits<'e>,
}

impl BlockView<'_> {
    pub fn get(&self, p: IVec3) -> BlockId {
        self.v.block(p)
    }

    /// 有没有红石信号（`hasNeighborSignal`）。
    pub fn has_neighbor_signal(&self, p: IVec3) -> bool {
        self.v.powered(p)
    }

    /// 世界走过的刻数（`getGameTime`）。
    pub fn game_time(&self) -> u64 {
        self.v.lv.time
    }

    /// 在哪个维度（`Level.dimension()`）。
    pub fn dimension(&self) -> Identifier {
        self.v.lv.dimension
    }

    /// 露天而且在下雨（`isRainingAt`）。
    pub fn is_raining_at(&self, p: IVec3) -> bool {
        self.v.raining_at(p)
    }

    /// 正上方有没有在滴的钟乳石（`PointedDripstoneBlock.findStalactiteTipAboveCauldron`）：Some(滴的是岩浆)。
    pub fn drip_into(&self, p: IVec3) -> Option<bool> {
        self.v.drip_into(p)
    }

    /// 不算天黑的亮度（`getRawBrightness(pos, 0)`）。
    pub fn raw_brightness(&self, p: IVec3) -> u8 {
        self.v.raw_light(p)
    }

    /// 看得见天（`canSeeSky`）：天光是满的。
    pub fn can_see_sky(&self, p: IVec3) -> bool {
        self.v.world.light(p)[0] >= 15
    }

    /// 这一格的 `dir` 面撑不撑得住（`isFaceSturdy`）。
    pub fn is_face_sturdy(&self, p: IVec3, dir: usize, support: world::blocks::Support) -> bool {
        self.v.sturdy(p, dir, support)
    }

    /// 这个状态放在这一格站不站得住（`BlockState.canSurvive`）。
    pub fn can_survive(&self, state: BlockId, p: IVec3) -> bool {
        self.v.survives(state, p)
    }

    /// 世界最高那一格（`getMaxY`）。
    pub fn max_y(&self) -> i32 {
        self.v.height.max_y()
    }

    /// 引擎里原版类的 `updateShape`（子类里的 `super.updateShape`，compat-bridge design.md D8）；`ModBlock` 原样返回 `state`。
    pub fn vanilla_update_shape(&self, state: BlockId, p: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        if crate::level::kind(state) == crate::level::Kind::Mod { state } else { self.v.vanilla_shape(state, p, dir, neighbor) }
    }
}

// ---------------- 类链是原版类的模组方块（compat-bridge design.md D8） ----------------

/// [`BlockBehaviour::overrides`] 的位：子类重写了哪些方法。
pub mod over {
    pub const USE_ITEM_ON: u32 = 1;
    pub const USE_WITHOUT_ITEM: u32 = 2;
    pub const PLACEMENT: u32 = 4;
    pub const PLACED_BY: u32 = 8;
    pub const UPDATE_SHAPE: u32 = 16;
    pub const NEIGHBOR_CHANGED: u32 = 32;
    pub const ON_PLACE: u32 = 64;
    pub const AFTER_REMOVAL: u32 = 128;
    pub const RANDOM_TICK: u32 = 256;
    pub const TICK: u32 = 512;
    pub const CAN_SURVIVE: u32 = 1024;
    pub const FALL_ON: u32 = 2048;
    pub const PLAYER_WILL_DESTROY: u32 = 4096;
    /// `getSignal`、`getDirectSignal` 里任何一个；只对 `is_signal_source` 为真的状态问。
    pub const SIGNAL: u32 = 8192;
    pub const EXP_DROP: u32 = 16384;
    pub const INDIRECT_SHAPES: u32 = 32768;
}

/// 门、活板门、栅栏门的开关（26.3 `BlockSetType`、`WoodType` 里用到的）。声音名不写 `minecraft:`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoorSet {
    pub open: &'static str,
    pub close: &'static str,
    /// `canOpenByHand`。
    pub by_hand: bool,
}

/// 告示牌和原版不一样的地方（26.3 `AbstractSignRenderer`、`SignEditScreen` 的子类里改的）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignStyle {
    /// 写字界面的背景：`textures/gui/signs/<path>.png`，吊着的在 `gui/hanging_signs/` 里（`WoodType`）。
    pub background: Identifier,
    /// 不发光的字调暗到几成（`getDarkColor`，原版 0.4）。
    pub dim: f32,
    /// 吊着的字的大小（原版 0.0140625）。
    pub hanging_scale: f32,
    /// 立着、贴墙的字往下挪几像素。
    pub drop: f32,
    /// 新放下的字是什么颜色（染料编号，15 是黑的）：正面、背面。
    pub color: [u8; 2],
}

/// 按方块下标：类链是原版类（不是 `ModBlock`）的模组方块重写了哪些方法、开关用什么声音、告示牌什么样。别的方块是 0 和 None。
static ENGINE: OnceLock<Vec<Engine>> = OnceLock::new();
type Engine = (u32, Option<DoorSet>, Option<SignStyle>);

/// `state` 是类链为原版类的模组方块，而且重写了 `bits` 里的方法。`ModBlock` 不在这里（它们一律走 `Kind::Mod` 分支）。
#[inline]
pub(crate) fn overridden(state: BlockId, bits: u32) -> bool {
    any() && engine(state).is_some_and(|e| e.0 & bits != 0)
}

/// 方块自己带的开关声音和能不能手开；没有的按方块名字算。
pub(crate) fn door_set(state: BlockId) -> Option<DoorSet> {
    if any() { engine(state)?.1 } else { None }
}

/// 模组的告示牌自己的样子；原版的是 None。
pub fn sign_style(state: BlockId) -> Option<SignStyle> {
    if any() { engine(state)?.2 } else { None }
}

fn engine(state: BlockId) -> Option<&'static Engine> {
    ENGINE.get()?.get(world::blocks::reg().state(state).block as usize)
}

/// 正在右键模组方块的那只手（`mod_use` 期间放在 `Edits::using`）。
pub(crate) struct Using {
    u: crate::place::Use,
    held: Slot,
    offhand: bool,
    creative: bool,
    give: Vec<Stack>,
    /// 坐着、饿不饿（盘子上的东西坐着才能吃）。
    pub seated: bool,
    pub hungry: bool,
    /// 当场吃掉的（`BlockCtx::eat`）、坐在哪（`BlockCtx::sit`）。
    pub meal: Option<Stack>,
    pub sit: Option<(DVec3, Option<f32>)>,
    /// 这一下伤到右键的人（`BlockCtx::hurt`）。
    pub hurt: Option<(crate::vitals::Cause, f32)>,
}

/// 放置时的信息（26.3 `BlockPlaceContext`）。
pub struct PlaceCtx<'e> {
    /// 要放进去的格子（点到的格子能被替换时就是它，否则是点到的面外面那格）。
    pub pos: IVec3,
    /// 点到的格子和面、点。
    pub hit: Hit,
    /// 玩家的朝向（度）。
    pub yaw: f32,
    pub pitch: f32,
    /// 玩家在潜行（`isSecondaryUseActive`）。
    pub sneaking: bool,
    /// 这个方块的默认状态（`defaultBlockState()`）。
    pub default: BlockId,
    /// 放之前的世界。
    pub view: BlockView<'e>,
    /// `getNearestLookingDirections` 的结果（建的时候按点到的格子能不能替换算好）。
    pub(crate) looking: [usize; 6],
    /// 点到的格子能被替换，方块就放进那一格（`replacingClickedOnBlock`）。
    pub replacing_clicked: bool,
    /// 类链是原版类时，那个类的 `getStateForPlacement`。
    pub(crate) vanilla: Option<&'e dyn Fn() -> Option<BlockId>>,
}

impl PlaceCtx<'_> {
    /// 点到的面（`getClickedFace`）。
    pub fn clicked_face(&self) -> usize {
        self.hit.face
    }

    /// 玩家水平朝着哪边（`getHorizontalDirection`）。
    pub fn horizontal_direction(&self) -> usize {
        crate::place::from_yaw(self.yaw)
    }

    /// 只看视线、不管点的是哪一面（`getNearestLookingDirection`，单数的那个）。
    pub fn nearest_looking_direction(&self) -> usize {
        crate::place::nearest(self.yaw, self.pitch)[0]
    }

    /// 玩家看的方向，从最近到最远；点的方块不能替换时，点到的那一面排最前（`getNearestLookingDirections`）。
    pub fn nearest_looking_directions(&self) -> [usize; 6] {
        self.looking
    }

    /// `super.getStateForPlacement`：引擎里原版类的结果；`ModBlock` 是默认状态。
    pub fn vanilla(&self) -> Option<BlockId> {
        self.vanilla.map_or(Some(self.default), |f| f())
    }

    /// 点到的点（`getClickLocation`）。
    pub fn click_location(&self) -> DVec3 {
        self.hit.point
    }
}

/// 行为方法能动的世界（26.3 方法参数里的 `Level` / `ServerLevel`）。改动直接写进这批改动，后面读到的是改过的。
pub struct BlockCtx<'e, 'a> {
    pub(crate) e: &'e mut Edits<'a>,
}

impl<'a> BlockCtx<'_, 'a> {
    /// 这一格现在是什么。
    pub fn get(&self, p: IVec3) -> BlockId {
        self.e.get(p)
    }

    /// 这一格所在的区块加载着没有（`Level.isLoaded`）。
    pub fn loaded(&self, p: IVec3) -> bool {
        self.e.loaded_at(p)
    }

    /// 26.3 `Level.setBlock(pos, state, flags)`：标志位见本模块的 `UPDATE_*`。有 `UPDATE_NEIGHBORS` 时邻居收到
    /// 邻居变化；没有 `UPDATE_KNOWN_SHAPE` 时邻居收到形状更新。改了返回 true（原来就是这个状态返回 false）。
    pub fn set_block(&mut self, p: IVec3, state: BlockId, flags: u32) -> bool {
        self.set_block_with_limit(p, state, flags, UPDATE_LIMIT)
    }

    /// 指定形状更新剩余深度的 setBlock。
    pub fn set_block_with_limit(&mut self, p: IVec3, state: BlockId, flags: u32, limit: u32) -> bool {
        // 显式 setBlock 会重置形状深度，另限间接回调自身的嵌套和总工作量。
        if self.e.indirect_depth != 0 {
            if self.e.indirect_depth >= UPDATE_LIMIT || self.e.budget == 0 {
                return false;
            }
            self.e.budget -= 1;
        }
        let keep = std::mem::replace(&mut self.e.set_flags, flags);
        let changed = self.e.set_with_limit(p, state, limit);
        self.e.set_flags = keep;
        changed
    }

    /// 26.3 `setBlockAndUpdate`：`set_block(p, state, UPDATE_ALL)`。
    pub fn set(&mut self, p: IVec3, state: BlockId) -> bool {
        self.set_block(p, state, UPDATE_ALL)
    }

    /// 排一个计划刻（26.3 `scheduleTick(pos, block, delay)`）：`delay` 刻以后这一格还是同一个方块时调它的 `tick`。随存档。
    pub fn schedule(&mut self, p: IVec3, delay: u64) {
        let block = world::blocks::reg().state(self.e.get(p)).block;
        self.e.lv.schedule_by(p, delay, 0, false, block);
    }

    /// 在格子中心播放声音（26.3 `playSound`，声音名是完整 id，例如 `minecraft:block.wooden_door.open`）。
    pub fn sound(&mut self, p: IVec3, name: Identifier, volume: f32, pitch: f32) {
        self.e.lv.sound(p, name.as_str(), volume, pitch);
    }

    /// 在格子里扔出一叠物品（26.3 `Block.popResource`）。
    pub fn drop(&mut self, p: IVec3, stack: Stack) {
        self.e.lv.events.push(crate::level::Event::Pop { pos: p, stack });
    }

    /// 底下那批改动（引擎自己放、挖、往容器里塞走的那条路）。
    pub fn edits(&mut self) -> &mut Edits<'a> {
        self.e
    }

    /// 世界上的附件（NeoForge `level.getData(..)`），没有时先放默认值。
    pub fn level_data<T: crate::attach::AttachData>(&mut self, key: crate::attach::AttachKey<T>) -> &mut T {
        self.e.lv.attachments.get_data(key)
    }

    /// 服务器上的附件，几个世界共用；没有时先放默认值。
    pub fn server_data<T: crate::attach::AttachData>(&mut self, key: crate::attach::AttachKey<T>) -> &mut T {
        self.e.lv.shared.attachments.get_data(key)
    }

    /// 在哪个维度（`Level.dimension()`）。
    pub fn dimension(&self) -> Identifier {
        self.e.lv.dimension
    }

    /// 催一次庄稼（26.3 `BonemealableBlock.performBonemeal`）：不触发事件，没有绿点和声音。催不了返回 false。
    pub fn perform_bonemeal(&mut self, p: IVec3) -> bool {
        self.e.bone_meal_on(p)
    }

    /// 绿点、烟这类粒子（`ServerLevel.sendParticles`）。
    pub fn puff(&mut self, kind: &'static str, pos: DVec3, spread: DVec3, count: u32) {
        self.e.lv.puff(kind, pos, spread, count);
    }

    /// 世界走过的刻数（26.3 `getGameTime`）。
    pub fn game_time(&self) -> u64 {
        self.e.lv.time
    }

    /// 交出一条命令，这一刻里执行（和事件处理器交出的走同一条路，compat-bridge-2 design.md D5）。
    pub fn cmd(&mut self, c: crate::hooks::Cmd) {
        self.e.lv.events.push(crate::level::Event::Cmd(c));
    }

    /// 随机数 0..n（26.3 `RandomSource.nextInt(n)`）。
    pub fn random(&mut self, n: i32) -> i32 {
        self.e.lv.int(n)
    }

    /// 随机小数 0..1（26.3 `RandomSource.nextFloat()`）。
    pub fn random_float(&mut self) -> f32 {
        self.e.lv.float()
    }

    /// 有没有红石信号（`hasNeighborSignal`）。
    pub fn has_neighbor_signal(&self, p: IVec3) -> bool {
        self.e.powered(p)
    }

    /// 露天而且在下雨（`isRainingAt`）。
    pub fn is_raining_at(&self, p: IVec3) -> bool {
        self.e.raining_at(p)
    }

    /// 用 `tool` 挖这一格会掉什么（26.3 `Block.getDrops`），不改世界。
    pub fn drops(&mut self, p: IVec3, state: BlockId, tool: Slot) -> Vec<Stack> {
        self.e.drops(p, state, tool)
    }

    /// 这一格是能换掉的（空气、草、水这些，`BlockState.canBeReplaced()`）。
    pub fn can_be_replaced(&self, p: IVec3) -> bool {
        let id = self.e.get(p);
        id == world::AIR || world::blocks::reg().state(id).flag(world::blocks::flag::REPLACEABLE)
    }

    /// 在这一格点火：空地放火，蜡烛、营火、TNT 点着（`FlintAndSteelItem.useOn` 的那些）。点不着返回 false。
    pub fn ignite(&mut self, p: IVec3) -> bool {
        self.e.ignite(p)
    }

    /// 拆掉一格（26.3 `Level.destroyBlock(pos, dropBlock)`）：碎裂的声音和碎屑，`drop` 时按空手掉东西。空气返回 false。
    pub fn destroy_block(&mut self, p: IVec3, drop: bool) -> bool {
        let id = self.e.get(p);
        if id == world::AIR {
            return false;
        }
        self.e.destroy(p, id, None, drop);
        true
    }

    /// 方块碎裂的声音和碎屑（26.3 `levelEvent(2001, pos, Block.getId(state))`）。
    pub fn broke(&mut self, p: IVec3, id: BlockId) {
        self.e.lv.events.push(crate::level::Event::Broke { pos: p, id });
    }

    /// 在任意位置播放声音，名字是完整 id 或 `minecraft` 里的路径。
    pub fn sound_at(&mut self, pos: DVec3, name: &str, volume: f32, pitch: f32) {
        self.e.lv.sound_at(pos, name, volume, pitch);
    }

    // ---- 手里的物品（只在右键的两个方法里有，compat-bridge） ----

    /// 正在右键的那只手拿着什么：(是不是副手, 物品)；不在右键里是 None。
    pub fn held(&self) -> Option<(bool, Slot)> {
        self.e.using.as_ref().map(|u| (u.offhand, u.held.clone()))
    }

    /// 换掉正在右键的那只手里的物品（`Player.setItemInHand`）。
    pub fn set_held(&mut self, s: Slot) {
        if let Some(u) = &mut self.e.using {
            u.held = s;
        }
    }

    /// 工具磨损（`ItemStack.hurtAndBreak`），创造模式不磨。
    pub fn hurt_held(&mut self, n: u16) {
        if let Some(u) = &mut self.e.using
            && !u.creative
        {
            u.held = u.held.clone().and_then(|s| self.e.lv.wear(s, n));
        }
    }

    /// 给玩家东西，放不下的掉在脚下（`Inventory.placeItemBackInInventory`）。
    pub fn give(&mut self, s: Stack) {
        if let Some(u) = &mut self.e.using {
            u.give.push(s);
        }
    }

    /// 让右键的玩家骑上模组自己管的实体（`Entity.startRiding`），`at` 是实体的位置。只在右键方块的处理里有用，
    /// 别处返回 false。
    pub fn ride(&mut self, entity: i32, at: DVec3) -> bool {
        if self.e.using.is_some() {
            self.e.ride = Some((entity, at));
        }
        self.e.using.is_some()
    }

    /// 让右键的玩家坐在这一格上：`at` 是坐的位置，`yaw` 是脸朝哪（None = 不管）。方块要在 [`BlockBehaviour::is_seat`] 里认它，
    /// 不然下一刻就站起来。只在右键方块的处理里有用，别处返回 false。
    pub fn sit(&mut self, at: DVec3, yaw: Option<f32>) -> bool {
        if let Some(seat) = &mut self.e.fell {
            *seat = Some((at, yaw));
            return true;
        }
        let Some(u) = &mut self.e.using else { return false };
        u.sit = Some((at, yaw));
        true
    }

    /// 右键的玩家坐着。
    pub fn seated(&self) -> bool {
        self.e.using.as_ref().is_some_and(|u| u.seated)
    }

    /// 右键的玩家当场吃掉一个 `food`（不扣手里的）；不饿、又不是随时能吃的，返回 false。
    pub fn eat(&mut self, food: Stack) -> bool {
        let Some(u) = &mut self.e.using else { return false };
        let ok = crate::vitals::is_food(food.name()) && crate::vitals::food(food.name()).is_some_and(|f| u.hungry || f.always);
        if ok {
            u.meal = Some(food);
        }
        ok
    }

    /// 右键的玩家还吃得下（`Player.canEat(false)`）；没有人在右键时是 false。
    pub fn hungry(&self) -> bool {
        self.e.using.as_ref().is_some_and(|u| u.hungry)
    }

    /// 伤到右键的玩家（`player.hurt(...)`）：从烫的锅里拿东西这类，只在右键方块的处理里有用。
    pub fn hurt(&mut self, cause: crate::vitals::Cause, amount: f32) {
        if let Some(u) = &mut self.e.using {
            u.hurt = Some((cause, amount));
        }
    }

    /// 从 `from` 沿 `dir` 看 `range` 格，先碰到的是流体源头就返回那一格
    /// （`Item.getPlayerPOVHitResult(level, player, ClipContext.Fluid.SOURCE_ONLY)`）；先碰到方块是 None。
    pub fn pick_fluid(&self, from: DVec3, dir: DVec3, range: f64) -> Option<IVec3> {
        let hit = crate::collide::pick_fluid(&*self.e, from, dir, range, true)?;
        crate::fluid::fluid_of(self.e.get(hit.pos)).filter(|f| f.source).map(|_| hit.pos)
    }

    /// 把这一格的流体舀走，返回装满的桶（`BucketPickup.pickupBlock`）。
    pub fn pickup_block(&mut self, p: IVec3) -> Slot {
        self.e.scoop(p)
    }

    /// 底下空着就掉下去（`FallingBlockEntity.fall`），落地还是这个状态。
    pub fn fall(&mut self, p: IVec3) {
        self.e.start_falling(p);
    }

    /// 右键的玩家是不是创造模式。
    pub fn creative(&self) -> bool {
        self.e.using.as_ref().is_some_and(|u| u.creative)
    }

    /// 做这件事的玩家的 (yaw, pitch, 潜行)：右键、放好以后两种方法里有，别的是 None。
    pub fn player_look(&self) -> Option<(f32, f32, bool)> {
        self.e.using.as_ref().map(|u| u.u).or(self.e.placer_use).map(|u| (u.yaw, u.pitch, u.shift))
    }

    // ---- 引擎里原版类的行为：子类里的 `super.xxx`（compat-bridge design.md D8）；`ModBlock` 返回默认值 ----

    /// `super.useWithoutItem`：按当前这次右键走原版类的行为。
    pub fn vanilla_use(&mut self) -> InteractionResult {
        let Some(u) = self.e.using.as_ref().map(|u| u.u) else { return InteractionResult::Pass };
        if crate::level::kind(self.e.get(u.pos)) == crate::level::Kind::Mod {
            return InteractionResult::Pass;
        }
        // 走这条路的原版类（门、活板门、栅栏门）右键都不看手里的物品
        let mut held = None;
        let mut h = crate::uses::Hand::new(&mut held, self.creative());
        match self.e.use_vanilla(&u, &mut h) {
            crate::uses::Did::Pass => InteractionResult::Pass,
            _ => InteractionResult::Success,
        }
    }

    /// `super.neighborChanged`。
    pub fn vanilla_neighbor_changed(&mut self, p: IVec3) {
        if crate::level::kind(self.e.get(p)) != crate::level::Kind::Mod {
            self.e.vanilla_neighbor(p);
        }
    }

    /// 26.3 `Level.updateNeighborsAt(pos, block)`：六面的邻居各收到一次邻居变化。
    pub fn update_neighbors_at(&mut self, p: IVec3) {
        for d in 0..6 {
            self.e.neighbor_changed(p + crate::place::vec(d));
        }
    }

    /// `super.updateShape`，见 [`BlockView::vanilla_update_shape`]。
    pub fn view(&self) -> BlockView<'_> {
        BlockView { v: &*self.e }
    }
}

/// 站着起跳、落下弹起的一下：多大劲，放什么声音和粒子（脚下，一个）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// 起跳：跳跃力乘几；弹起：往上的速度。
    pub power: f64,
    /// 弹起时水平速度乘几。
    pub sideways: f64,
    /// (声音, 音量, 音调, 音调散开多少)。
    pub sound: (&'static str, f32, f32, f32),
    pub particle: Option<Identifier>,
}

/// 方块行为。方法名、参数、默认返回值照 26.3 `BlockBehaviour` / `Block`；方向是 `sim::place` 的方向编号。
pub trait BlockBehaviour: Send + Sync + 'static {
    /// 拿着东西右键（`useItemOn`）。默认交给空手处理。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        InteractionResult::TryEmptyHand
    }

    /// 空手右键（`useWithoutItem`），只在主手调。默认没处理。
    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, state, pos, player, hit);
        InteractionResult::Pass
    }

    /// 放成什么状态（`getStateForPlacement`）。None = 放不了。默认是默认状态。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(c.default)
    }

    /// 玩家放好以后（`setPlacedBy`）。
    fn set_placed_by(&self, c: &mut BlockCtx, pos: IVec3, state: BlockId) {
        let _ = (c, pos, state);
    }

    /// 放在这里站不站得住（`canSurvive`）：放方块时问，站不住放不下。邻居变了要不要拆由 [`update_shape`](Self::update_shape) 说了算，
    /// 那里自己问 [`BlockView::can_survive`]。
    fn can_survive(&self, c: &BlockView, state: BlockId, pos: IVec3) -> bool {
        let _ = (c, state, pos);
        true
    }
    /// 旧态在直接形状更新之前、新态在其后收到；世界里已写入新态。
    fn update_indirect_neighbor_shapes(&self, _c: &mut BlockCtx, _state: BlockId, _pos: IVec3, _flags: u32, _limit: u32) {}

    /// 邻居变了，这一格变成什么（`updateShape`）：`dir` 是邻居在哪边，`neighbor` 是邻居的新状态。返回空气就拆掉。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, pos, dir, neighbor);
        state
    }

    /// 邻居变化（`neighborChanged`）：`from` 是变的那一格。
    fn neighbor_changed(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, from: IVec3) {
        let _ = (c, state, pos, from);
    }

    /// 玩家拆掉这一格之前（`playerWillDestroy`），`creative` = 他是创造模式（不掉东西）。
    fn player_will_destroy(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, creative: bool) {
        let _ = (c, state, pos, creative);
    }

    /// 写进世界以后（`onPlace`），`old` 是这一格原来的状态。
    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        let _ = (c, state, pos, old);
    }

    /// 这一格换成别的方块以后（`affectNeighborsAfterRemoval`），`state` 是原来的状态。
    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        let _ = (c, state, pos);
    }

    /// 玩家落在它上面（`fallOn`），`distance` 是落了多高。
    fn fall_on(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, distance: f64) {
        let _ = (c, state, pos, distance);
    }

    /// 身子在这一格里时黏住，位移乘几（`makeStuckInBlock`）；None = 不黏。现在只有玩家。
    fn stuck_multiplier(&self, state: BlockId) -> Option<DVec3> {
        let _ = state;
        None
    }

    /// 踩在它上面的每一刻（`stepOn`），移动以后调；现在只有玩家。
    fn step_on(&self, entity: &mut dyn crate::entity_inside::InsideEntity, state: BlockId, pos: IVec3) {
        let _ = (entity, state, pos);
    }
    /// 被扔出去的物品砸到（`onProjectileHit`），在物品自己的 `on_projectile_hit` 之前。
    fn on_projectile_hit(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, hit: &crate::thrown::ThrownHit) {
        let _ = (c, state, pos, hit);
    }

    /// 客户端在玩家附近随机抽到它时冒点粒子、出点声（`animateTick`）。[`animates`](Self::animates) 是真的才调。
    fn animate_tick(&self, a: &mut Animate, state: BlockId, pos: IVec3) {
        let _ = (a, state, pos);
    }

    /// 用 `tool` 拆掉给几点经验（NeoForge `getExpDrop`），附魔算之前的。
    fn exp_drop(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, tool: &Slot) -> i32 {
        let _ = (c, state, pos, tool);
        0
    }

    /// 有没有 [`animate_tick`](Self::animate_tick)。
    fn animates(&self) -> bool {
        false
    }

    /// 能不能用骨粉催（`BonemealableBlock.isValidBonemealTarget`）。
    fn is_valid_bonemeal_target(&self, view: &BlockView, pos: IVec3, state: BlockId) -> bool {
        let _ = (view, pos, state);
        false
    }

    /// 催一下（`BonemealableBlock.performBonemeal`），[`is_valid_bonemeal_target`](Self::is_valid_bonemeal_target) 是真的才调。
    fn perform_bonemeal(&self, c: &mut BlockCtx, pos: IVec3, state: BlockId) {
        let _ = (c, pos, state);
    }

    /// 随机刻（`randomTick`），注册时标了 `random_ticks` 才调。
    fn random_tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        let _ = (c, state, pos);
    }

    /// 计划刻到点（`tick`）。
    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        let _ = (c, state, pos);
    }

    /// 比较器读不读这个状态（`hasAnalogOutputSignal`）。注册时每个状态调一次，写进状态表。
    fn has_analog_output_signal(&self, s: &StateView) -> bool {
        let _ = s;
        false
    }

    /// 比较器读到多少，0..=15（`getAnalogOutputSignal`），`direction` 是从这一格看比较器在哪边。只在
    /// [`Self::has_analog_output_signal`] 为真时调。
    fn get_analog_output_signal(&self, c: &crate::capability::ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        let _ = (c, state, pos, direction);
        0
    }

    /// 是不是信号源（`isSignalSource`）。注册时每个状态调一次，写进状态表。
    fn is_signal_source(&self, s: &StateView) -> bool {
        let _ = s;
        false
    }

    /// 往外给多强的弱信号，0..=15（`getSignal`）。`direction` 照原版：从问的那一格指向这一格。只在 [`Self::is_signal_source`] 为真时调。
    fn get_signal(&self, c: &crate::capability::ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        let _ = (c, state, pos, direction);
        0
    }

    /// 强信号（`getDirectSignal`），方向同 [`Self::get_signal`]。
    fn get_direct_signal(&self, c: &crate::capability::ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        let _ = (c, state, pos, direction);
        0
    }

    /// 从 `side` 那一面往外给的捆绑红石，16 位各是一种颜色（照 CC: Tweaked 的 `BundledRedstoneProvider.getBundledRedstoneOutput`；
    /// 原版没有）。
    fn get_bundled_signal(&self, c: &crate::capability::ComparatorCtx, state: BlockId, pos: IVec3, side: usize) -> u16 {
        let _ = (c, state, pos, side);
        0
    }

    /// 创造模式中键拿到什么（`getCloneItemStack`）；`entity` 是这一格的方块实体。None = 方块自己的物品，什么都不带。
    fn get_clone_item_stack(&self, state: BlockId, entity: Option<&crate::level::BlockEntity>) -> Slot {
        let _ = (state, entity);
        None
    }

    /// 轮廓（选中框，`getShape`）。默认是整格。注册时每个状态调一次。
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let _ = s;
        vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    }

    /// 碰撞形状，默认和轮廓一样（`getCollisionShape`；`noCollision` 的方块注册时另算成空）。
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape(s)
    }

    /// 遮挡形状，默认和轮廓一样（`getOcclusionShape`）。
    fn occlusion_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape(s)
    }

    /// 光照按遮挡形状逐面挡（`useShapeForLightOcclusion`）。注册时每个状态调一次，写进状态表。
    fn use_shape_for_light_occlusion(&self, s: &StateView) -> bool {
        let _ = s;
        false
    }

    /// 挡光多少（`getLightDampening`，0..=15）。None = 照 26.3 `BlockBehaviour` 的默认算法按形状和遮挡算（任务 7.4）。
    /// 注册时每个状态调一次。
    fn get_light_dampening(&self, s: &StateView) -> Option<u8> {
        let _ = s;
        None
    }

    /// 发光等级（`getLightEmission`，按状态给的 `lightLevel`）。None = 用 `BlockProps::light`。注册时每个状态调一次。
    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        let _ = s;
        None
    }

    /// 只对类链是原版类的方块（`BlockProps::engine_class`）有意义：重写了哪些方法（[`over`] 的位）。没标的走引擎里那个原版类的
    /// 行为，不调本 trait 的方法。
    fn overrides(&self) -> u32 {
        0
    }

    /// 门、活板门、栅栏门：开关的声音、能不能手开。None = 引擎按方块名字算。
    fn door_set(&self) -> Option<DoorSet> {
        None
    }

    /// 告示牌的背景、字的颜色和大小。None = 照原版。
    fn sign_style(&self) -> Option<SignStyle> {
        None
    }

    /// 这个状态里的流体（`getFluidState`）。注册时每个状态调一次，写进状态表；之后流体的流动、拆掉后留下的水、
    /// 邻居变化时排的流体计划刻都走原版泡水方块的代码（design.md D6）。默认没有。
    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        let _ = s;
        FluidState::Empty
    }

    /// 拿着物品 `item` 点它（`sneaking` = 潜行着），能不能就放在这一格里（`canBeReplaced(state, context)`）。`Some` 的说了算；
    /// `None` = 没重写，看 [`flag::REPLACEABLE`](world::blocks::flag::REPLACEABLE)，拿着同一种的不行。
    fn can_be_replaced(&self, state: BlockId, item: BlockId, sneaking: bool) -> Option<bool> {
        let _ = (state, item, sneaking);
        None
    }

    /// 能坐的方块：坐在上面的人这一格还是它就接着坐（[`BlockCtx::sit`]）。
    fn is_seat(&self, state: BlockId) -> bool {
        let _ = state;
        false
    }

    /// 站在这一格里、或者踩着它起跳时，跳跃力乘几（`getBlockJumpFactor`）。None = 用 `BlockProps::jump_factor`。
    fn jump_factor(&self, state: BlockId) -> Option<Spring> {
        let _ = state;
        None
    }

    /// 落在上面以后往上弹（`updateEntityMovementAfterFallOn`），`fall` 是落了多高；潜行时不调。None = 不弹。
    fn bounce(&self, state: BlockId, fall: f64) -> Option<Spring> {
        let _ = (state, fall);
        None
    }

    /// 摔在上面的伤害乘几（`fallOn` 传给 `causeFallDamage` 的倍数）。
    fn fall_damage(&self, state: BlockId) -> f64 {
        let _ = state;
        1.0
    }

    /// 转过去是哪个状态（`rotate`）。照 26.3 默认返回原状态：有 `facing` 也要自己写（mod-item-actions design.md D8）。
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        let _ = rotation;
        state
    }

    /// 镜像过去是哪个状态（`mirror`）。照 26.3 默认返回原状态。
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        let _ = mirror;
        state
    }
}

/// `animate_tick` 拿到的东西：客户端自己的随机数，要冒的粒子和要放的声音。
pub struct Animate<'a> {
    random: &'a mut dyn FnMut() -> f32,
    pub particles: Vec<crate::particle::ParticleCmd>,
    /// 声音、位置、音量、音高。
    pub sounds: Vec<(Identifier, DVec3, f32, f32)>,
}

impl<'a> Animate<'a> {
    pub fn new(random: &'a mut dyn FnMut() -> f32) -> Self {
        Self { random, particles: Vec::new(), sounds: Vec::new() }
    }

    /// 随机小数 0..1。
    pub fn random_float(&mut self) -> f32 {
        (self.random)()
    }

    /// `Level.addParticle`：放一个，速度参数是 `vel`。
    pub fn add_particle(&mut self, particle: Identifier, pos: DVec3, vel: DVec3) {
        self.particles.push(crate::particle::ParticleCmd { particle, color: None, scale: 1.0, thing: None, pos, count: 0, dist: vel, speed: 1.0 });
    }

    /// `Level.playLocalSound`。
    pub fn play_local_sound(&mut self, sound: Identifier, pos: DVec3, volume: f32, pitch: f32) {
        self.sounds.push((sound, pos, volume, pitch));
    }
}

/// 一个状态里的流体（26.3 `getFluidState` 的结果）。原版泡水方块用的就是静止的水源。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FluidState {
    #[default]
    Empty,
    /// 静止的水源（`Fluids.WATER.getSource(false)`）。
    Water,
    /// 静止的岩浆源。
    Lava,
}

impl FluidState {
    /// 写进 `world::blocks::State::fluid` 的值。
    pub fn bits(self) -> u8 {
        use world::blocks::fluid::{LAVA, SOURCE, WATER};
        match self {
            Self::Empty => 0,
            Self::Water => WATER | SOURCE | 8,
            Self::Lava => LAVA | SOURCE | 8,
        }
    }
}

/// 什么也不做的行为：整格方块。
pub struct Plain;

impl BlockBehaviour for Plain {}

/// 把行为的三个形状方法合成一个状态的 [`Shapes`]。
pub fn shapes_of(b: &dyn BlockBehaviour, s: &StateView) -> Shapes {
    Shapes { outline: b.shape(s), collision: b.collision_shape(s), occlusion: b.occlusion_shape(s) }
}

/// 按方块下标的行为表，随注册表一起装（design.md D6）。原版和老模块的是 None。
static BEHAVIORS: OnceLock<Vec<Option<Box<dyn BlockBehaviour>>>> = OnceLock::new();

/// 装行为表，只能一次；`hooks::Built::install` 装好注册表以后调。
pub(crate) fn install(list: Vec<Option<Box<dyn BlockBehaviour>>>) -> Result<(), String> {
    let some = list.iter().any(Option::is_some);
    let r = world::blocks::reg();
    if list.iter().zip(&r.blocks).any(|(b, d)| b.is_some() && !d.is("ModBlock")) {
        let table = list.iter().zip(&r.blocks).map(|(b, d)| match b {
            Some(b) if !d.is("ModBlock") => (b.overrides(), b.door_set(), b.sign_style()),
            _ => (0, None, None),
        });
        let _ = ENGINE.set(table.collect());
    }
    BEHAVIORS.set(list).map_err(|_| "方块行为表已经冻结：已经装过一次，不能再装".to_string())?;
    ANY.store(some, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

static ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 方块下标 `block` 的行为；不是模组方块、或者还没装时是 None。
pub fn of(block: u16) -> Option<&'static dyn BlockBehaviour> {
    BEHAVIORS.get()?.get(block as usize)?.as_deref()
}

/// 方块状态 `state` 的行为（[`of`] 按状态查）。
pub fn of_state(state: BlockId) -> Option<&'static dyn BlockBehaviour> {
    of(world::blocks::reg().state(state).block)
}

/// 装了模组方块没有（没有时各派发点的模组分支一次判断就跳过，不查表）。
#[inline]
pub fn any() -> bool {
    ANY.load(std::sync::atomic::Ordering::Relaxed)
}

// ---------------- 派发（design.md D6）：各派发点的 `Kind::Mod` 分支调到这里 ----------------

impl Edits<'_> {
    /// `Edits::update_shape` 的模组分支。
    // 不内联进 update_shape、changed：不装模组时它们在挖、放、爆炸的热路径上，要保持小
    #[inline(never)]
    pub(crate) fn mod_update_shape(&mut self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        match of_state(id) {
            Some(b) => b.update_shape(&BlockView { v: &*self }, id, p, d, n),
            None => id,
        }
    }

    /// `Edits::survives` 的模组分支；没有重写的返回 None，接着走引擎里那个原版类的。
    #[inline(never)]
    pub(crate) fn mod_survives(&self, id: BlockId, p: IVec3) -> Option<bool> {
        if crate::level::kind(id) != crate::level::Kind::Mod && !overridden(id, over::CAN_SURVIVE) {
            return None;
        }
        Some(of_state(id)?.can_survive(&BlockView { v: self }, id, p))
    }

    /// 放置的模组分支（`BlockItem.getPlacementState` → `getStateForPlacement`）。`id` 是方块的默认状态。
    pub(crate) fn mod_placement(&mut self, id: BlockId, c: &crate::place::Ctx) -> Option<BlockId> {
        let Some(b) = of_state(id) else { return Some(id) };
        let u = c.u;
        let looking = c.looking();
        let me: &Edits = self;
        let vanilla = || me.vanilla_placement(id, c);
        let engine = crate::level::kind(id) != crate::level::Kind::Mod;
        let pc = PlaceCtx {
            vanilla: if engine { Some(&vanilla) } else { None },
            replacing_clicked: c.replaces_clicked(),
            pos: c.pos,
            hit: Hit { pos: u.pos, face: u.face, point: u.point, inside: u.inside },
            yaw: u.yaw,
            pitch: u.pitch,
            sneaking: u.shift,
            default: id,
            view: BlockView { v: &*self },
            looking,
        };
        b.get_state_for_placement(&pc)
    }

    /// 玩家放好以后（`Block.setPlacedBy`）。
    pub(crate) fn mod_placed_by(&mut self, p: IVec3) {
        let state = self.get(p);
        if let Some(b) = of_state(state) {
            b.set_placed_by(&mut BlockCtx { e: self }, p, state);
        }
    }

    /// 写进一格以后（`Edits::changed` 的最后，装了模组方块时才进来）：照 26.3 `LevelChunk.setBlockState` 和
    /// `Level.setBlock` 的顺序，换了方块时先调原来方块的 `affect_neighbors_after_removal`，再调新方块的 `on_place`，
    /// 这一格仍是新状态时再让六个邻居里的模组方块按 26.3 `NeighborUpdater.UPDATE_ORDER` 收到 `neighbor_changed`（有 `UPDATE_NEIGHBORS` 时）。形状更新在 `Edits::set` 里接着做。
    /// 返回 26.3 `Level.setBlock` 里 `newState == blockState` 那一刻（`on_place` 之后、通知邻居之前）这一格还是不是 `id`：
    /// 是才接着通知邻居和做形状更新；之后邻居在通知里怎么改这一格都不影响。
    #[inline(never)]
    pub(crate) fn mod_changed(&mut self, p: IVec3, was: BlockId, id: BlockId) -> Option<bool> {
        use crate::level::{Kind, kind};
        let r = world::blocks::reg();
        let flags = self.set_flags;
        if !r.same_block(was, id)
            && flags & (UPDATE_NEIGHBORS | UPDATE_MOVE_BY_PISTON) != 0
            && (kind(was) == Kind::Mod || overridden(was, over::AFTER_REMOVAL))
            && let Some(b) = of_state(was)
        {
            b.affect_neighbors_after_removal(&mut BlockCtx { e: self }, was, p);
        }
        // 26.3 `LevelChunk.setBlockState`：这一格已经不是新方块了（被上面改掉）就返回 null，onPlace 和后面的通知都没有
        if !r.same_block(self.get(p), id) {
            return None;
        }
        if flags & UPDATE_SKIP_ON_PLACE == 0
            && (kind(id) == Kind::Mod || overridden(id, over::ON_PLACE))
            && let Some(b) = of_state(id)
        {
            b.on_place(&mut BlockCtx { e: self }, id, p, was);
        }
        // 模组给底层的方块登记的（vanilla-extra-iron-golem D3）
        if flags & UPDATE_SKIP_ON_PLACE == 0
            && !self.lv.client_side
            && !r.same_block(was, id)
            && let Some(f) = self.lv.hooks.block_calls.placed(r.state(id).block)
        {
            f(&mut BlockCtx { e: self }, id, p, was);
        }
        // 26.3 `Level.setBlock`：这一格已经不是刚写进去的状态（被 onPlace 改掉）就不通知邻居
        if self.get(p) != id {
            return Some(false);
        }
        if flags & UPDATE_NEIGHBORS != 0 {
            // 26.3 `NeighborUpdater.UPDATE_ORDER`：W E DOWN UP N S
            use crate::place::{DOWN, E, N, S, UP, W};
            for d in [W, E, DOWN, UP, N, S] {
                let n = p + crate::place::vec(d);
                let s = self.get(n);
                if kind(s) == Kind::Mod
                    && let Some(b) = of_state(s)
                {
                    b.neighbor_changed(&mut BlockCtx { e: self }, s, n, p);
                }
            }
        }
        Some(true)
    }

    /// 右键的模组分支（26.3 `ServerPlayerGameMode#useItemOn` 里方块那一段）：先 `use_item_on`；交给空手处理而且是
    /// 主手时再 `use_without_item`。"已处理"（`consumes_action`）时手里的物品不再使用。
    pub(crate) fn mod_use(&mut self, u: &crate::place::Use, h: &mut crate::uses::Hand, id: BlockId) -> crate::uses::Did {
        use crate::uses::Did;
        let Some(b) = of_state(id) else { return Did::Pass };
        let hit = Hit { pos: u.pos, face: u.face, point: u.point, inside: u.inside };
        let player = Player { crouching: u.shift };
        self.open_menu = None;
        self.ride = None;
        // 类链是原版类的，没重写的那个方法走原版类的行为（compat-bridge design.md D8）
        let engine = crate::level::kind(id) != crate::level::Kind::Mod;
        let calls = |bit| !engine || overridden(id, bit);
        let using = Using { u: *u, held: h.held.clone(), offhand: h.hotbar.is_none(), creative: h.creative, give: Vec::new(), seated: h.seated, hungry: h.hungry, meal: None, sit: None, hurt: None };
        let outer = self.using.replace(using);
        let mut c = BlockCtx { e: self };
        let mut r = if calls(over::USE_ITEM_ON) { b.use_item_on(&mut c, h.held.clone(), id, u.pos, &player, hit) } else { InteractionResult::TryEmptyHand };
        // 主手才有快捷栏（Hand::hotbar）
        if r == InteractionResult::TryEmptyHand && h.hotbar.is_some() {
            r = if calls(over::USE_WITHOUT_ITEM) { b.use_without_item(&mut c, id, u.pos, &player, hit) } else { c.vanilla_use() };
        }
        let mut sit = None;
        if let Some(done) = std::mem::replace(&mut self.using, outer) {
            *h.held = done.held;
            h.give.extend(done.give);
            sit = done.sit;
            if done.meal.is_some() {
                h.meal = done.meal;
            }
            if let Some(hurt) = done.hurt {
                h.hurt = hurt;
            }
        }
        // 行为调了 ride（Entity.startRiding）、open_container、open_menu（Player.openMenu）
        let ride = self.ride.take();
        if let Some((at, yaw)) = sit {
            return Did::Sit { pos: u.pos, at, yaw };
        }
        if let Some(m) = self.open_menu.take() {
            return Did::Open(m);
        }
        if let Some((entity, at)) = ride {
            return Did::Ride { entity, pos: u.pos, at };
        }
        if r.consumes_action() { Did::Done } else { Did::Pass }
    }

    /// 类链是原版类、重写了 `neighborChanged` 的方块收到邻居变化（原版在哪些时候调，这里就在哪些时候调）。
    /// 变的是哪一格引擎没有记，`from` 给的是它自己。
    pub(crate) fn mod_neighbor_changed(&mut self, p: IVec3, id: BlockId) {
        if let Some(b) = of_state(id) {
            b.neighbor_changed(&mut BlockCtx { e: self }, id, p, p);
        }
    }

    /// 随机刻的模组分支（注册时标了 `random_ticks` 的才有 RANDOM_TICK，才走到这里）。
    pub(crate) fn mod_random_tick(&mut self, p: IVec3, id: BlockId) {
        if let Some(b) = of_state(id) {
            b.random_tick(&mut BlockCtx { e: self }, id, p);
        }
    }

    /// 计划刻到点的模组分支。`owner` 是排刻的方块，排刻方块不是这一格的已经在 `block_tick` 里滤掉了；原版方块排的
    /// （[`crate::level::TICK_VANILLA`]，到点前这一格换成了模组方块）不调（26.3 `state.is(tick.type())`）；旧存档读进来、
    /// 不知道是谁排的（[`crate::level::TICK_UNKNOWN`]）调。
    pub(crate) fn mod_tick(&mut self, p: IVec3, id: BlockId, owner: u16) {
        if owner == crate::level::TICK_VANILLA {
            return;
        }
        let block = world::blocks::reg().state(id).block;
        if let Some(b) = of(block) {
            b.tick(&mut BlockCtx { e: self }, id, p);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 原版和老模块的方块走不到 `Kind::Mod` 分支，也查不到行为（sim 的单元测试不装模组）。
    #[test]
    fn vanilla_never_mod() {
        let r = world::blocks::reg();
        for (i, b) in r.blocks.iter().enumerate() {
            assert_ne!(crate::level::kind(b.base), crate::level::Kind::Mod, "{}", b.name);
            assert!(of(i as u16).is_none(), "{}", b.name);
        }
        assert!(!any());
    }

    /// 水源和原版泡水方块带的水一样：水、静止的源、量 8。
    #[test]
    fn fluid_state_bits() {
        use world::blocks::fluid::{LAVA, SOURCE, WATER};
        assert_eq!(FluidState::Empty.bits(), 0);
        assert_eq!(FluidState::Water.bits(), WATER | SOURCE | 8);
        assert_eq!(FluidState::Lava.bits(), LAVA | SOURCE | 8);
    }

    #[test]
    fn consumes_action_like_26_3() {
        use InteractionResult::*;
        assert!(Success.consumes_action() && Consume.consumes_action());
        assert!(!Fail.consumes_action() && !Pass.consumes_action() && !TryEmptyHand.consumes_action());
    }
}
