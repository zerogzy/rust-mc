//! 回调期间 Java 能读写的世界（compat-bridge design.md D9、compat-bridge-2 design.md D5）：线程局部的栈，回调进 Java 之前压
//! 一项，返回时弹出，`Native` 的世界方法用栈顶那一项。栈空时（不在回调里）报错。

use glam::IVec3;
use sim::behavior::{Animate, BlockCtx, BlockView, PlaceCtx};
use sim::capability::ComparatorCtx;
use sim::entity_inside::InsideEntity;
use sim::hooks::{Actor, Cmd, Ctx, TaskCx};
use sim::item::Slot;
use sim::item_use::{FinishUse, ItemUse, ReleaseUse};
use sim::level::{Event, Level};
use sim::player::{GameMode, Player};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use world::BlockId;

/// 事件处理器里拿不到世界的刻数，用最近一次每刻事件（或打开世界）带的。
pub static LAST_TICK: AtomicU64 = AtomicU64::new(0);

/// 事件回调的世界：只读的世界、交命令的地方，加上触发事件的玩家（可能没有）。
pub struct EventWorld<'x, 'w> {
    ctx: &'x mut Ctx<'w>,
    actor: Option<&'x Actor<'x>>,
    /// 这次回调里换过的格子：命令还没执行，再读时要读到新的。
    changed: Vec<(IVec3, BlockId)>,
}

impl<'x, 'w> EventWorld<'x, 'w> {
    pub fn new(ctx: &'x mut Ctx<'w>, actor: Option<&'x Actor<'x>>) -> Self {
        Self { ctx, actor, changed: Vec::new() }
    }

    fn get(&self, p: IVec3) -> BlockId {
        self.changed.iter().rev().find(|c| c.0 == p).map_or_else(|| self.ctx.block(p), |c| c.1)
    }

    /// 换一格（`Cmd::SetBlock`）；和现在一样时返回 false。
    pub fn set(&mut self, p: IVec3, state: BlockId) -> bool {
        if self.get(p) == state || !self.ctx.height().contains(p.y) {
            return false;
        }
        self.changed.push((p, state));
        self.ctx.cmd(Cmd::SetBlock(p, state));
        true
    }
}

/// 踩着、碰着一格方块的实体（`stepOn`、`entityInside`，openspec 变更 bridge-hooks，design.md D2）。引擎没给世界，只知道这一格。
pub struct TouchWorld<'x> {
    pub entity: &'x mut dyn InsideEntity,
    pub state: BlockId,
    pub pos: IVec3,
}

/// 客户端抽到的一格（`animateTick`）：放粒子、放声音，只知道这一格是什么。
pub struct AnimateWorld<'x, 'a> {
    pub a: &'x mut Animate<'a>,
    pub state: BlockId,
    pub pos: IVec3,
}

/// 正按住用的一刻（`onUseTick`）：能交命令，读写不了方块，手上这一叠改不了。
pub struct HoldWorld<'x> {
    pub player: &'x Player,
    pub lv: &'x mut Level,
    pub stack: Slot,
}

/// 栈里的一项。里面是裸指针：只在压它的那次回调期间有效，由 [`enter`] 保证。
#[derive(Clone, Copy)]
pub enum Frame {
    /// 能读能写。
    Edit(*mut BlockCtx<'static, 'static>),
    /// 只读（`updateShape`）。
    View(*const BlockView<'static>),
    /// 只读，另有放置的信息（`getStateForPlacement`）。
    Place(*const PlaceCtx<'static>),
    /// 用物品：世界能读能写，手上这一叠是 `ItemUse` 的。
    Use(*mut BlockCtx<'static, 'static>, *mut ItemUse<'static>),
    /// 吃完：能交命令、改手上这一叠，读写不了方块。
    Finish(*mut FinishUse<'static, 'static>),
    /// 事件：能读世界、交命令。
    Event(*mut EventWorld<'static, 'static>),
    /// 比较器读数：只读，看得到方块实体。
    Compare(*const ComparatorCtx<'static, 'static>),
    /// 两刻之间的任务：能读能写，看得到所有玩家（openspec 变更 bridge-threading，design.md D3）。
    Level(*mut TaskCx<'static, 'static>),
    /// 玩家拆、摔到一格：同 `Edit`。引擎没给玩家，他的样子用最近一次见到的；`Some` = 知道他是不是创造模式。
    Acted(*mut BlockCtx<'static, 'static>, Option<bool>),
    Touch(*mut TouchWorld<'static>),
    Animate(*mut AnimateWorld<'static, 'static>),
    Hold(*mut HoldWorld<'static>),
    /// 松手：能交命令、改手上这一叠，读写不了方块。
    Release(*mut ReleaseUse<'static>),
    /// 引擎没给世界的回调：挡住外面那一项。外面那次回调正借着它的世界做事（扣血、出声），这时再借一次就是两个 `&mut`。
    Blank,
}

impl Frame {
    pub fn acted(c: &mut BlockCtx, creative: Option<bool>) -> Self {
        Frame::Acted(std::ptr::from_mut(c).cast(), creative)
    }

    pub fn touch(t: &mut TouchWorld) -> Self {
        Frame::Touch(std::ptr::from_mut(t).cast())
    }

    pub fn animate(a: &mut AnimateWorld) -> Self {
        Frame::Animate(std::ptr::from_mut(a).cast())
    }

    pub fn hold(h: &mut HoldWorld) -> Self {
        Frame::Hold(std::ptr::from_mut(h).cast())
    }

    pub fn release(r: &mut ReleaseUse) -> Self {
        Frame::Release(std::ptr::from_mut(r).cast())
    }

    pub fn level(c: &mut TaskCx) -> Self {
        Frame::Level(std::ptr::from_mut(c).cast())
    }

    pub fn compare(c: &ComparatorCtx) -> Self {
        Frame::Compare(std::ptr::from_ref(c).cast())
    }

    pub fn edit(c: &mut BlockCtx) -> Self {
        Frame::Edit(std::ptr::from_mut(c).cast())
    }

    pub fn view(c: &BlockView) -> Self {
        Frame::View(std::ptr::from_ref(c).cast())
    }

    pub fn place(c: &PlaceCtx) -> Self {
        Frame::Place(std::ptr::from_ref(c).cast())
    }

    pub fn using(c: &mut BlockCtx, u: &mut ItemUse) -> Self {
        Frame::Use(std::ptr::from_mut(c).cast(), std::ptr::from_mut(u).cast())
    }

    pub fn finish(f: &mut FinishUse) -> Self {
        Frame::Finish(std::ptr::from_mut(f).cast())
    }

    pub fn event(e: &mut EventWorld) -> Self {
        Frame::Event(std::ptr::from_mut(e).cast())
    }
}

/// [`Frame`] 借出来的样子。
pub enum World<'x> {
    Edit(&'x mut BlockCtx<'static, 'static>),
    View(&'x BlockView<'static>),
    Place(&'x PlaceCtx<'static>),
    Use(&'x mut BlockCtx<'static, 'static>, &'x mut ItemUse<'static>),
    Finish(&'x mut FinishUse<'static, 'static>),
    Event(&'x mut EventWorld<'static, 'static>),
    Compare(&'x ComparatorCtx<'static, 'static>),
    Level(&'x mut TaskCx<'static, 'static>),
    Touch(&'x mut TouchWorld<'static>),
    Animate(&'x mut AnimateWorld<'static, 'static>),
    Hold(&'x mut HoldWorld<'static>),
    Release(&'x mut ReleaseUse<'static>),
}

/// 不是对玩家做的：没有人在场也要执行。
fn of_world(c: &Cmd) -> bool {
    matches!(
        c,
        Cmd::SetBlock(..)
            | Cmd::Break(_)
            | Cmd::Drop(..)
            | Cmd::PlaySound { .. }
            | Cmd::RemoveMob(_)
            | Cmd::AddMobEffect { .. }
            | Cmd::RemoveMobEffect { .. }
            | Cmd::SpawnMob { .. }
            | Cmd::Explode { .. }
            | Cmd::Particles(_)
    )
}

const NO_BLOCKS: &str = "finishUsingItem、onUseTick、releaseUsing 里读写不了方块（兼容桥还不支持）";
const COMPARE: &str = "getAnalogOutputSignal、getSignal、getDirectSignal 里还查不了红石信号和天气";
const ONE_CELL: &str = "stepOn、entityInside、animateTick 里只读得到这一格方块（兼容桥还不支持）";

/// 只知道 `at` 这一格的回调里读方块。
fn one_cell(state: BlockId, at: IVec3, p: IVec3) -> Result<BlockId, String> {
    if p == at { Ok(state) } else { Err(ONE_CELL.into()) }
}

impl World<'_> {
    pub fn get(&self, p: IVec3) -> Result<BlockId, String> {
        Ok(match self {
            World::Edit(c) | World::Use(c, _) => c.get(p),
            World::View(v) => v.get(p),
            World::Place(c) => c.view.get(p),
            World::Event(e) => e.get(p),
            World::Compare(c) => c.get(p),
            World::Level(t) => t.edits.get(p),
            World::Touch(t) => one_cell(t.state, t.pos, p)?,
            World::Animate(a) => one_cell(a.state, a.pos, p)?,
            World::Finish(_) | World::Hold(_) | World::Release(_) => return Err(NO_BLOCKS.into()),
        })
    }

    pub fn has_neighbor_signal(&self, p: IVec3) -> Result<bool, String> {
        Ok(match self {
            World::Edit(c) | World::Use(c, _) => c.has_neighbor_signal(p),
            World::View(v) => v.has_neighbor_signal(p),
            World::Place(c) => c.view.has_neighbor_signal(p),
            World::Level(t) => t.view().has_neighbor_signal(p),
            World::Event(_) => return Err("事件的监听里还查不了红石信号".into()),
            World::Compare(_) => return Err(COMPARE.into()),
            World::Touch(_) | World::Animate(_) => return Err(ONE_CELL.into()),
            World::Finish(_) | World::Hold(_) | World::Release(_) => return Err(NO_BLOCKS.into()),
        })
    }

    pub fn is_raining_at(&self, p: IVec3) -> Result<bool, String> {
        Ok(match self {
            World::Edit(c) | World::Use(c, _) => c.is_raining_at(p),
            World::View(v) => v.is_raining_at(p),
            World::Place(c) => c.view.is_raining_at(p),
            World::Level(t) => t.view().is_raining_at(p),
            // 上下文里没有气候，沙漠、雪地也算下雨（debt.md）
            World::Event(e) => e.ctx.raining() && e.ctx.sees_sky(p),
            World::Compare(_) => return Err(COMPARE.into()),
            World::Touch(_) | World::Animate(_) => return Err(ONE_CELL.into()),
            World::Finish(_) | World::Hold(_) | World::Release(_) => return Err(NO_BLOCKS.into()),
        })
    }

    pub fn game_time(&self) -> u64 {
        match self {
            World::Edit(c) | World::Use(c, _) => c.game_time(),
            World::View(v) => v.game_time(),
            World::Place(c) => c.view.game_time(),
            World::Level(t) => t.view().game_time(),
            World::Finish(f) => f.game_time(),
            World::Hold(h) => h.lv.time,
            World::Release(r) => r.lv.time,
            World::Event(_) | World::Compare(_) | World::Touch(_) | World::Animate(_) => LAST_TICK.load(Ordering::Relaxed),
        }
    }

    /// 世界的随机数 0..n；只读的回调里动不了，是 None。
    pub fn random(&mut self, n: i32) -> Option<i32> {
        Some(match self {
            World::Edit(c) | World::Use(c, _) => c.random(n),
            World::Finish(f) => f.random(n),
            World::Level(t) => t.level().random(n),
            World::Event(e) => below(e.ctx.random(), n),
            World::Animate(a) => below(a.a.random_float(), n),
            World::Hold(h) => below(h.lv.float(), n),
            World::Release(r) => below(r.lv.float(), n),
            World::View(_) | World::Place(_) | World::Compare(_) | World::Touch(_) => return None,
        })
    }

    pub fn random_float(&mut self) -> Option<f32> {
        Some(match self {
            World::Edit(c) | World::Use(c, _) => c.random_float(),
            World::Finish(f) => f.random_float(),
            World::Level(t) => t.level().random_float(),
            World::Event(e) => e.ctx.random(),
            World::Animate(a) => a.a.random_float(),
            World::Hold(h) => h.lv.float(),
            World::Release(r) => r.lv.float(),
            World::View(_) | World::Place(_) | World::Compare(_) | World::Touch(_) => return None,
        })
    }

    /// 交一条命令；只读的回调里交不了，返回 false。
    pub fn cmd(&mut self, c: Cmd) -> bool {
        match self {
            World::Edit(b) => b.cmd(c),
            World::Use(_, u) => u.cmd(c),
            World::Finish(f) => f.cmd(c),
            World::Event(e) => e.ctx.cmd(c),
            World::Level(t) if of_world(&c) => t.edits.run(vec![c]),
            World::Level(t) => t.cmds.push((crate::people::who(), c)),
            World::Hold(h) => h.lv.events.push(Event::Cmd(c)),
            World::Release(r) => r.cmd(c),
            World::Animate(a) => match c {
                Cmd::Particles(p) => a.a.particles.push(p),
                Cmd::PlaySound { name, pos, volume, pitch } => a.a.play_local_sound(name, pos, volume, pitch),
                _ => return false,
            },
            World::Touch(t) => match c {
                // 引擎的 `InsideEntity` 只能在它自己的位置出声（`Entity.playSound`）
                Cmd::PlaySound { name, volume, pitch, .. } => t.entity.play_sound(crate::register::leak(name.as_str().strip_prefix("minecraft:").unwrap_or(name.as_str())), volume, pitch),
                _ => return false,
            },
            World::View(_) | World::Place(_) | World::Compare(_) => return false,
        }
        true
    }

    /// 交一条对玩家 `who` 做的命令，同 [`Self::cmd`]：不是正在处理的那个时写上是谁，这次回调一完就办。
    pub fn cmd_to(&mut self, who: u32, c: Cmd) -> bool {
        match self {
            World::Level(t) => t.cmds.push((who, c)),
            _ if who == crate::people::who() => return self.cmd(c),
            _ => return self.cmd(Cmd::To(who, Box::new(c))),
        }
        true
    }

    /// 做这件事的玩家；方块的回调里拿不到。
    pub fn player(&self) -> Option<&Player> {
        match self {
            World::Use(_, u) => Some(u.player()),
            World::Finish(f) => Some(f.player()),
            World::Event(e) => e.actor.map(|a| a.player),
            World::Level(t) => (*t.players).get(crate::people::who()),
            World::Hold(h) => Some(h.player),
            World::Release(r) => Some(r.player()),
            World::Edit(_) | World::View(_) | World::Place(_) | World::Compare(_) | World::Touch(_) | World::Animate(_) => None,
        }
    }

    pub fn creative(&self) -> bool {
        match self {
            World::Edit(c) => c.creative(),
            _ => self.player().is_some_and(|p| p.mode == GameMode::Creative),
        }
    }

    pub fn sneaking(&self) -> bool {
        match self {
            World::Edit(c) => c.player_look().is_some_and(|l| l.2),
            World::Place(c) => c.sneaking,
            World::Use(_, u) => u.sneaking(),
            _ => self.player().is_some_and(|p| p.crouching),
        }
    }

    /// 那只手里的东西；拿不到的那只手是空的。吃完时不知道是哪只手，两只都算正在吃的这一叠。
    pub fn held(&self, offhand: bool) -> Slot {
        match self {
            World::Edit(c) => c.held().filter(|h| h.0 == offhand).and_then(|h| h.1),
            World::Use(_, u) => u.stack().filter(|_| u.offhand() == offhand),
            World::Finish(f) => f.stack(),
            World::Event(e) => e.actor.and_then(|a| if offhand { a.offhand.clone() } else { a.held.clone() }),
            World::Hold(h) => h.stack.clone(),
            World::Release(r) => r.stack(),
            World::View(_) | World::Place(_) | World::Compare(_) | World::Level(_) | World::Touch(_) | World::Animate(_) => None,
        }
    }

    /// 换掉那只手里的东西。改不了（事件、只读、不是正在用的那只手）时返回 false。
    pub fn set_held(&mut self, offhand: bool, s: Slot) -> bool {
        match self {
            World::Edit(c) if c.held().is_some_and(|h| h.0 == offhand) => c.set_held(s),
            World::Use(_, u) if u.offhand() == offhand => u.set_stack(s),
            World::Finish(f) => f.set_stack(s),
            World::Release(r) => r.set_stack(s),
            _ => return false,
        }
        true
    }
}

/// 0..1 的小数 → 0..n 的整数。
fn below(f: f32, n: i32) -> i32 {
    ((f as f64 * n as f64) as i32).min(n - 1)
}

thread_local! {
    static STACK: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

/// 丢掉时弹出。
pub struct Leave(#[allow(dead_code)] crate::mob::Leave);

impl Drop for Leave {
    fn drop(&mut self) {
        STACK.with(|s| s.borrow_mut().pop());
    }
}

/// 压一项。调用方要一直拿着返回值，直到这次回调结束，而且期间不碰 `frame` 指的东西。
/// 外面要是压着生物的回调，那一只也正借着，一起挡住。
#[must_use]
pub fn enter(frame: Frame) -> Leave {
    STACK.with(|s| s.borrow_mut().push(frame));
    Leave(crate::mob::shut())
}

/// 在不在有世界的回调里。
pub fn active() -> bool {
    STACK.with(|s| !matches!(s.borrow().last(), None | Some(Frame::Blank)))
}

/// 是不是在办两刻之间的任务：那里没有"做这件事的玩家"。
pub fn in_task() -> bool {
    STACK.with(|s| matches!(s.borrow().last(), Some(Frame::Level(_))))
}

/// 引擎调这个回调时没给玩家：他的样子只能用最近一次见到的（`people::look`）。
pub fn unseen() -> bool {
    STACK.with(|s| matches!(s.borrow().last(), Some(Frame::Acted(..) | Frame::Touch(_))))
}

/// 引擎调这个回调时说了玩家是不是创造模式。
pub fn told_creative() -> Option<bool> {
    STACK.with(|s| if let Some(Frame::Acted(_, c)) = s.borrow().last() { *c } else { None })
}

/// 用栈顶的世界做一件事。`f` 里可以再引出回调（换方块引出别的方块的 `onPlace`），那时压的是新的一项。
pub fn with<R>(f: impl FnOnce(World) -> Result<R, String>) -> Result<R, String> {
    const NONE: &str = "只能在世界的回调里读写世界";
    let top = STACK.with(|s| s.borrow().last().copied()).ok_or(NONE)?;
    // SAFETY：指针来自正在进行的回调的参数（`enter` 的约定），那边的借用在进 Java 期间不用；同一线程上嵌套的回调压自己的
    // 一项，返回之前弹掉，所以同一项同时只借出一次。生命期写成 'static 只为了放进栈里，`World` 借不出这个函数。
    f(match top {
        Frame::Edit(p) | Frame::Acted(p, _) => World::Edit(unsafe { &mut *p }),
        Frame::Touch(p) => World::Touch(unsafe { &mut *p }),
        Frame::Animate(p) => World::Animate(unsafe { &mut *p }),
        Frame::Hold(p) => World::Hold(unsafe { &mut *p }),
        Frame::Release(p) => World::Release(unsafe { &mut *p }),
        Frame::View(p) => World::View(unsafe { &*p }),
        Frame::Place(p) => World::Place(unsafe { &*p }),
        Frame::Use(c, u) => World::Use(unsafe { &mut *c }, unsafe { &mut *u }),
        Frame::Finish(p) => World::Finish(unsafe { &mut *p }),
        Frame::Event(p) => World::Event(unsafe { &mut *p }),
        Frame::Compare(p) => World::Compare(unsafe { &*p }),
        Frame::Level(p) => World::Level(unsafe { &mut *p }),
        Frame::Blank => return Err(NONE.into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_a_callback_is_an_error() {
        assert!(!active());
        assert!(with(|_| Ok(())).unwrap_err().contains("回调"));
    }

    /// 嵌套：里面的一项弹掉以后，栈顶还是外面那一项。
    #[test]
    fn nested_frames_pop_in_order() {
        let a = enter(Frame::View(std::ptr::null()));
        {
            let _b = enter(Frame::Place(std::ptr::null()));
            assert!(STACK.with(|s| matches!(s.borrow().last(), Some(Frame::Place(_)))));
        }
        assert!(STACK.with(|s| matches!(s.borrow().last(), Some(Frame::View(_)))));
        drop(a);
        assert!(!active());
    }

    /// 空白的一项挡住外面那一项：外面正借着，里面碰不到；弹掉以后又能用。
    #[test]
    fn blank_frame_hides_the_outer_world() {
        let view = |_: IVec3| world::STONE;
        let mut ctx = Ctx::new(&view, sim::hooks::World::default(), &[], 1, 1);
        let mut e = EventWorld::new(&mut ctx, None);
        let _out = enter(Frame::event(&mut e));
        {
            let _in = enter(Frame::Blank);
            assert!(!active());
            assert!(with(|w| w.get(IVec3::ZERO)).unwrap_err().contains("回调"));
        }
        assert!(active());
        assert_eq!(with(|w| w.get(IVec3::ZERO)).unwrap(), world::STONE);
    }

    /// 事件里换了方块，同一次回调里再读是新的；换成一样的不交命令。
    #[test]
    fn event_reads_its_own_writes() {
        let view = |_: IVec3| world::AIR;
        let mut ctx = Ctx::new(&view, sim::hooks::World::default(), &[], 1, 1);
        let mut e = EventWorld::new(&mut ctx, None);
        let p = IVec3::new(1, 2, 3);
        {
            let _in = enter(Frame::event(&mut e));
            with(|w| {
                let World::Event(e) = w else { panic!("栈顶不是事件") };
                assert!(e.set(p, world::STONE));
                assert!(!e.set(p, world::STONE));
                Ok(())
            })
            .unwrap();
            assert_eq!(with(|w| w.get(p)).unwrap(), world::STONE);
            assert_eq!(with(|w| w.get(IVec3::ZERO)).unwrap(), world::AIR);
        }
        assert_eq!(ctx.cmds(), [Cmd::SetBlock(p, world::STONE)]);
    }
}
