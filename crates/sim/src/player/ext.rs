//! 模组给玩家的扩展（openspec 变更 parcool-mod，design.md D1）：一份挂在玩家身上的状态，移动的几个关口问它。
//!
//! 原件多半是 Mixin 注入 `Player`、`LivingEntity`、`Entity`，每个方法的注释写着对应的原版方法。默认实现都照原版。
//! 改玩家的方法在调的时候 [`Player::ext`] 是空的（拿在调用者手里），所以在里面调玩家自己的方法，看不到扩展改过的值。

use super::Player;
use crate::collide::{Aabb, Blocks};
use crate::hooks::{Hooks, Registrar};
use glam::{DVec3, IVec3};
use std::any::Any;
use world::{BlockId, LevelHeight};

/// 要客户端冒的粒子。
#[derive(Clone, Copy, Debug)]
pub enum ExtParticle {
    /// 方块碎屑（`BlockParticleOption`）：位置、速度、哪个方块、方块在哪（染色用）。
    Dust { pos: DVec3, v: DVec3, id: BlockId, at: IVec3 },
    EndRod { pos: DVec3, v: DVec3 },
    /// `ParticleEngine.destroy`：这一格碎掉的样子。
    Destroy(IVec3, BlockId),
}

/// 玩家的扩展。
pub trait PlayerExt: Any + Send + Sync {
    fn clone_box(&self) -> Box<dyn PlayerExt>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    /// 这一刻的输入记进 `p.keys` 之后（`Input.tick` 之后）。
    fn input(&mut self, _p: &mut Player) {}
    /// `Player.jumpFromGround` 不跳了。
    fn cancel_jump(&self) -> bool {
        false
    }
    /// `Player.jumpFromGround` 之后。
    fn on_jump(&mut self, _p: &mut Player) {}
    /// 不从边缘掉下去（`Player.isStayingOnGroundSurface`）。
    fn stay_on_edge(&self) -> bool {
        false
    }
    /// 没踩着地也算站在地上（`Entity.onGround`）。
    fn on_ground(&self) -> bool {
        false
    }
    /// 按跳跃不张开鞘翅（`Player.tryToStartFallFlying`）。
    fn cancel_fall_flying(&self) -> bool {
        false
    }
    /// 移动速度属性加多少。
    fn speed_add(&self) -> f32 {
        0.0
    }
    /// 游泳速度属性（NeoForge `SWIM_SPEED`）。
    fn swim_speed(&self) -> f32 {
        1.0
    }
    /// 除了原版的以外，站的地方能不能爬（`LivingEntity.onClimbable`）。
    fn on_climbable(&self, _p: &Player, _w: &DynBlocks) -> bool {
        false
    }
    /// 摔下来 `distance` 格（`LivingFallEvent`）：伤害乘多少，`None` = 不受伤。
    fn fall(&mut self, _p: &mut Player, _w: &DynBlocks, _distance: f64) -> Option<f32> {
        Some(1.0)
    }
    /// 不吃挡得住的伤害（`LivingIncomingDamageEvent` 取消）。
    fn dodging(&self) -> bool {
        false
    }
    /// 在方块里不窒息（`Entity.isInWall`）。
    fn no_suffocate(&self) -> bool {
        false
    }
    /// 眼睛多高（`Entity.getEyeHeight`）。
    fn eye_height(&self) -> Option<f32> {
        None
    }
    /// 这一刻的移动定死在哪，不碰撞（`Entity.move`）。
    fn forced_position(&self) -> Option<DVec3> {
        None
    }
    /// 强制趴下（NeoForge `Player.setForcedPose(SWIMMING)`）。
    fn forced_crawl(&self) -> bool {
        false
    }
    /// 每刻的末尾（`PlayerTickEvent.Post`）。
    fn tick(&mut self, _p: &mut Player, _w: &DynBlocks) {}
    /// 每帧（`RenderFrameEvent.Pre`），`pt` 是在两刻之间的位置。
    fn frame(&mut self, _p: &mut Player, _pt: f32) {}
    /// 要冒的粒子，客户端每刻取走。
    fn take_particles(&mut self) -> Vec<ExtParticle> {
        Vec::new()
    }
}

/// `&dyn Blocks` 装成能传给 `&impl Blocks` 的。
pub struct DynBlocks<'a>(pub &'a dyn Blocks);

impl Blocks for DynBlocks<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.block(x, y, z)
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.column_loaded(x, z)
    }
    fn height(&self) -> LevelHeight {
        self.0.height()
    }
    fn ceiling(&self, x: i32, z: i32) -> Option<i32> {
        self.0.ceiling(x, z)
    }
    fn open(&self, p: DVec3) -> bool {
        self.0.open(p)
    }
    fn extra(&self, region: &Aabb, out: &mut Vec<Aabb>) {
        self.0.extra(region, out);
    }
    fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.0.solid(x, y, z)
    }
    fn collision_top(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        self.0.collision_top(x, y, z)
    }
}

/// 玩家身上放扩展的地方。
#[derive(Default)]
pub struct ExtSlot(pub Option<Box<dyn PlayerExt>>);

impl Clone for ExtSlot {
    fn clone(&self) -> Self {
        Self(self.0.as_ref().map(|e| e.clone_box()))
    }
}

impl ExtSlot {
    /// 装着的扩展是不是 `T`。
    pub fn get<T: PlayerExt>(&self) -> Option<&T> {
        self.0.as_ref()?.as_any().downcast_ref()
    }

    pub fn get_mut<T: PlayerExt>(&mut self) -> Option<&mut T> {
        self.0.as_mut()?.as_any_mut().downcast_mut()
    }
}

impl Player {
    /// 问扩展，没有时用 `none`。
    pub(crate) fn ask_ext<R>(&self, none: R, f: impl FnOnce(&dyn PlayerExt) -> R) -> R {
        self.ext.0.as_deref().map_or(none, f)
    }

    /// 让扩展改玩家：调的时候扩展拿在手里，调完放回去。
    pub(crate) fn with_ext<R>(&mut self, none: R, f: impl FnOnce(&mut dyn PlayerExt, &mut Player) -> R) -> R {
        let Some(mut e) = self.ext.0.take() else { return none };
        let r = f(&mut *e, self);
        self.ext.0 = Some(e);
        r
    }

    /// 算不算站在地上（`Entity.onGround`，问过扩展）。
    pub fn grounded(&self) -> bool {
        self.on_ground || self.ask_ext(false, |e| e.on_ground())
    }

    /// 每帧调（`RenderFrameEvent.Pre`）。
    pub fn ext_frame(&mut self, pt: f32) {
        self.with_ext((), |e, p| e.frame(p, pt));
    }

    /// 有模组登记了扩展、这个玩家身上还没有时装上。每刻开头调。
    pub fn install_ext(&mut self, hooks: &Hooks) {
        if self.ext.0.is_none()
            && let Some(f) = hooks.ext::<Factory>().and_then(|f| f.0.as_ref())
        {
            self.ext.0 = Some((f.1)());
        }
    }
}

type NewExt = Box<dyn Fn() -> Box<dyn PlayerExt> + Send + Sync>;

/// 登记的工厂和是谁的，存在事件总线的扩展槽里。
#[derive(Default)]
struct Factory(Option<(&'static str, NewExt)>);

impl Registrar<'_> {
    /// 给每个玩家装一份扩展。最多一个，登记两次时启动失败。
    pub fn player_extension(&mut self, new: impl Fn() -> Box<dyn PlayerExt> + Send + Sync + 'static) {
        let m = self.mod_id();
        let slot = self.ext::<Factory>();
        if let Some((old, _)) = &slot.0 {
            let e = format!("模组 {old} 和 {m} 都登记了玩家扩展，只能有一个");
            self.error(e);
        } else {
            slot.0 = Some((m, Box::new(new)));
        }
    }
}
