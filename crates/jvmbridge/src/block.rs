//! 走桥的方块：[`JavaBlock`] 把引擎的回调转给 Java 的 `rmc.bridge.Callbacks`（design.md D8、D9）。

use crate::context::{self, AnimateWorld, Frame, TouchWorld};
use crate::people::{self, client_side};
use crate::vm::{self, Vm};
use glam::IVec3;
use jni::objects::{GlobalRef, JClass, JStaticMethodID, JValue};
use jni::signature::{Primitive, ReturnType};
use jni::sys::jvalue;
use sim::behavior::{Animate, BlockBehaviour, BlockCtx, BlockView, DoorSet, FluidState, Hit, InteractionResult, Mirror, PlaceCtx, Player, Rotation, over};
use sim::capability::ComparatorCtx;
use sim::entity_inside::{InsideCtx, InsideEntity};
use sim::item::Slot;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU32, Ordering};
use world::BlockId;
use world::blocks::{Box6, StateView};

/// 引擎的方向（E W UP DOWN S N）→ 26.3 `Direction.get3DDataValue()`（DOWN UP NORTH SOUTH WEST EAST）。
pub const TO_JAVA: [i32; 6] = [5, 4, 1, 0, 3, 2];
/// 反过来。
pub const FROM_JAVA: [usize; 6] = [3, 2, 5, 4, 1, 0];

/// 一个状态在注册时算好的东西（`registerBlock` 的 `states`）。
#[derive(Clone, Copy, Debug)]
pub struct StateData {
    /// 轮廓、碰撞、遮挡在 [`JavaBlock::shapes`] 里的下标。
    pub shapes: [u16; 3],
    pub dampen: Option<u8>,
    pub light: u8,
    pub fluid: FluidState,
    /// 转 90°、180°、270°，南北翻、东西翻后的状态，从这个方块的第一个状态数起。
    pub turned: [u32; 5],
    /// `isSignalSource`。
    pub signal: bool,
    /// `useShapeForLightOcclusion`。
    pub shape_light: bool,
    /// `hasAnalogOutputSignal`。
    pub analog: bool,
}

/// 引擎认得的位（[`over`]）；别的只给桥自己看，从 16 位起，和 `Commit.EXTRA` 一一对应（openspec 变更 bridge-hooks，design.md D1）。
const ENGINE_BITS: u32 = (1 << 14) - 1;
/// 重写了四个参数的 `getAnalogOutputSignal`。
const ANALOG: u32 = 1 << 16;
const CAN_BE_REPLACED: u32 = 1 << 17;
const STEP_ON: u32 = 1 << 18;
const ANIMATE_TICK: u32 = 1 << 19;
/// `getSignal` 或者它默认去问的 `ownSignal`。
const GET_SIGNAL: u32 = 1 << 20;
const GET_DIRECT_SIGNAL: u32 = 1 << 21;
pub const ENTITY_INSIDE: u32 = 1 << 22;
/// 自己没重写 `canSurvive`，但有一个原版类重写了：引擎没有那个类的行为时也要问 Java。
const INHERITED_SURVIVE: u32 = 1 << 23;

pub struct JavaBlock {
    /// 完整 id，写日志用。
    pub id: String,
    /// 重写了哪些方法（[`over`] 的位，加上面几个桥自己的）。
    pub overrides: u32,
    /// 类链是引擎的原版类（不是 `ModBlock`）。
    pub engine: bool,
    /// 按引擎的状态顺序。
    pub states: Vec<StateData>,
    pub shapes: Vec<Vec<Box6>>,
    pub door: Option<DoorSet>,
    /// 出过错、已经写过日志的方法。
    pub failed: AtomicU32,
}

/// `Callbacks` 的方法。
#[derive(Clone, Copy)]
pub enum Call {
    Use,
    Placement,
    PlacedBy,
    UpdateShape,
    NeighborChanged,
    OnPlace,
    AfterRemoval,
    Tick,
    BeTick,
    Analog,
    Closed,
    StillValid,
    Accepts,
    ScreenPaint,
    EntitiesTick,
    CanSurvive,
    CanBeReplaced,
    PlayerWillDestroy,
    FallOn,
    Touch,
    Signal,
    AnimateTick,
}

const CALLS: usize = 22;

const SIGS: [(&str, &str); CALLS] = [
    ("use", "(IIIIZIIDDDZFF)I"),
    ("placement", "(IIIIIIIIDDDZZFFZ)I"),
    ("placedBy", "(IIIIFF)V"),
    ("updateShape", "(IIIIII)I"),
    ("neighborChanged", "(IIIII)V"),
    ("onPlace", "(IIIII)V"),
    ("afterRemoval", "(IIII)V"),
    ("tick", "(IIIIZ)V"),
    ("beTick", "(IIII)V"),
    ("analog", "(IIIII)I"),
    ("closed", "(III)V"),
    ("stillValid", "(DDD)I"),
    ("menuAccepts", "(IIIIIII)I"),
    ("screenPaint", "(IIIIF)V"),
    ("entitiesTick", "(IZFF)I"),
    ("canSurvive", "(IIII)I"),
    ("canBeReplaced", "(IIZFF)I"),
    ("playerWillDestroy", "(IIIIFF)V"),
    ("fallOn", "(IIIIDFF)V"),
    ("touch", "(IIIIZZDDDFF)V"),
    ("signal", "(IIIIIZ)I"),
    ("animateTick", "(IIII)V"),
];

struct Methods {
    class: GlobalRef,
    ids: [JStaticMethodID; CALLS],
}

/// 第一次回调时才找（在模组都注册好以后）；找不到（桥自己坏了）时记下原因，每次回调都按出错处理。
static METHODS: OnceLock<Result<Methods, String>> = OnceLock::new();

fn methods(vm: &Vm) -> Result<&'static Methods, String> {
    METHODS
        .get_or_init(|| {
            vm.run(|env| {
                let c = vm.class(env, "rmc.bridge.Callbacks")?;
                let mut ids = Vec::with_capacity(SIGS.len());
                for (name, sig) in SIGS {
                    ids.push(env.get_static_method_id(&c, name, sig)?);
                }
                Ok(Methods { class: env.new_global_ref(&c)?, ids: ids.try_into().ok().expect("个数一样") })
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// 调一个 `Callbacks` 方法，没有返回值的返回 0。`frame` 是 None 时不在世界的回调里。
pub fn call(which: Call, frame: impl Into<Option<Frame>>, args: &[JValue]) -> Result<i32, String> {
    let vm = vm::get().ok_or("JVM 没有启动")?;
    let _held = crate::people::sync(vm)?;
    let m = methods(vm)?;
    let raw: Vec<jvalue> = args.iter().map(|a| a.as_jni()).collect();
    let ret = if SIGS[which as usize].1.ends_with('V') { Primitive::Void } else { Primitive::Int };
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    let _in = context::enter(frame.into().unwrap_or(Frame::Blank));
    vm.run(|env| {
        // SAFETY：class 是 Callbacks 的全局引用；方法 id 是按 SIGS 的签名查到的，参数照签名给
        let v = unsafe {
            let class = JClass::from_raw(m.class.as_obj().as_raw());
            env.call_static_method_unchecked(&class, m.ids[which as usize], ReturnType::Primitive(ret), &raw)?
        };
        if matches!(ret, Primitive::Void) { Ok(0) } else { v.i() }
    })
}

pub fn result(code: i32) -> InteractionResult {
    match code {
        1 => InteractionResult::Success,
        2 => InteractionResult::Consume,
        3 => InteractionResult::Fail,
        4 => InteractionResult::TryEmptyHand,
        _ => InteractionResult::Pass,
    }
}

pub fn code(r: InteractionResult) -> i32 {
    match r {
        InteractionResult::Pass => 0,
        InteractionResult::Success => 1,
        InteractionResult::Consume => 2,
        InteractionResult::Fail => 3,
        InteractionResult::TryEmptyHand => 4,
    }
}

impl JavaBlock {
    fn has(&self, bit: u32) -> bool {
        self.overrides & bit != 0
    }

    /// 回调出错：一个方块的一个方法只写一次日志（design.md D9），之后按没重写处理。
    fn ok<T>(&self, bit: u32, name: &str, r: Result<T, String>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                if self.failed.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
                    world::log::error(format!("方块 {} 的 {name} 出错，这次按没有重写处理（同样的错以后不再写）：{e}", self.id));
                }
                None
            }
        }
    }

    /// [`StateData::turned`] 的第 `k` 个。
    fn turn(&self, state: BlockId, k: usize) -> BlockId {
        let base = world::blocks::reg().block(state).base;
        base + self.states[(state - base) as usize].turned[k] as BlockId
    }

    fn shape_of(&self, s: &StateView, k: usize) -> Vec<Box6> {
        self.shapes[self.states[s.index()].shapes[k] as usize].clone()
    }

    fn signal(&self, bit: u32, name: &str, c: &ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        if !self.has(bit) {
            return 0;
        }
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::Signal, Frame::compare(c), &[a, b, d, e, JValue::Int(TO_JAVA[direction]), JValue::Bool((bit == GET_DIRECT_SIGNAL) as u8)]);
        self.ok(bit, name, r).unwrap_or(0).clamp(0, 15) as u8
    }

    fn call_use(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, hit: Hit, with_item: bool) -> Result<InteractionResult, String> {
        let (yaw, pitch, _) = c.player_look().unwrap_or_default();
        let hand = c.held().is_some_and(|h| h.0) as i32;
        let args = [
            JValue::Int(state as i32),
            JValue::Int(pos.x),
            JValue::Int(pos.y),
            JValue::Int(pos.z),
            JValue::Bool(with_item as u8),
            JValue::Int(hand),
            JValue::Int(TO_JAVA[hit.face]),
            JValue::Double(hit.point.x),
            JValue::Double(hit.point.y),
            JValue::Double(hit.point.z),
            JValue::Bool(hit.inside as u8),
            JValue::Float(yaw),
            JValue::Float(pitch),
        ];
        call(Call::Use, Frame::edit(c), &args).map(result)
    }
}

fn at<'a>(state: BlockId, p: IVec3) -> [JValue<'a, 'a>; 4] {
    [JValue::Int(state as i32), JValue::Int(p.x), JValue::Int(p.y), JValue::Int(p.z)]
}

/// 实体踩着（`step`）、碰着一格。客户端自己走的一刻里算客户端，和原版一样两边都调。
fn touch(entity: &mut dyn InsideEntity, state: BlockId, pos: IVec3, step: bool) -> Result<i32, String> {
    let _client = matches!(people::role(), people::Role::Client { .. }).then(people::predicting);
    let ([a, b, d, e], p, (yaw, pitch)) = (at(state, pos), crate::act::feet(entity), people::facing());
    let player = entity.is_player();
    let args = [
        a,
        b,
        d,
        e,
        JValue::Bool(step as u8),
        JValue::Bool(player as u8),
        JValue::Double(p.x),
        JValue::Double(p.y),
        JValue::Double(p.z),
        JValue::Float(yaw),
        JValue::Float(pitch),
    ];
    call(Call::Touch, Frame::touch(&mut TouchWorld { entity, state, pos }), &args)
}

/// 重写了 `entityInside` 的方块按方块登记的回调。引擎只收函数指针，出过错的方块记在这里。
pub fn entity_inside(c: &mut InsideCtx) {
    if let Err(e) = touch(c.entity, c.state, c.pos, false) {
        static FAILED: Mutex<Vec<u16>> = Mutex::new(Vec::new());
        let r = world::blocks::reg();
        let b = r.state(c.state).block;
        let mut failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
        if !failed.contains(&b) {
            failed.push(b);
            world::log::error(format!("方块 {} 的 entityInside 出错，这次按没有重写处理（同样的错以后不再写）：{e}", r.block(c.state).ident));
        }
    }
}

/// Java 给的状态编号要在注册表里；不在时当出错。
fn valid(id: i32) -> Result<BlockId, String> {
    let n = world::blocks::reg().states.len();
    if (0..n as i64).contains(&(id as i64)) { Ok(id as BlockId) } else { Err(format!("返回的状态编号 {id} 不存在")) }
}

impl BlockBehaviour for JavaBlock {
    fn use_item_on(&self, c: &mut BlockCtx, _: Slot, state: BlockId, pos: IVec3, _: &Player, hit: Hit) -> InteractionResult {
        if !self.has(over::USE_ITEM_ON) {
            return InteractionResult::TryEmptyHand;
        }
        let r = self.call_use(c, state, pos, hit, true);
        self.ok(over::USE_ITEM_ON, "useItemOn", r).unwrap_or(InteractionResult::TryEmptyHand)
    }

    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, _: &Player, hit: Hit) -> InteractionResult {
        if !self.has(over::USE_WITHOUT_ITEM) {
            return InteractionResult::Pass;
        }
        let r = self.call_use(c, state, pos, hit, false);
        self.ok(over::USE_WITHOUT_ITEM, "useWithoutItem", r).unwrap_or_else(|| c.vanilla_use())
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        if !self.has(over::PLACEMENT) {
            return c.vanilla();
        }
        let h = &c.hit;
        let block = world::blocks::reg().state(c.default).block;
        let args = [
            JValue::Int(block as i32),
            JValue::Int(c.pos.x),
            JValue::Int(c.pos.y),
            JValue::Int(c.pos.z),
            JValue::Int(h.pos.x),
            JValue::Int(h.pos.y),
            JValue::Int(h.pos.z),
            JValue::Int(TO_JAVA[h.face]),
            JValue::Double(h.point.x),
            JValue::Double(h.point.y),
            JValue::Double(h.point.z),
            JValue::Bool(h.inside as u8),
            JValue::Bool(c.replacing_clicked as u8),
            JValue::Float(c.yaw),
            JValue::Float(c.pitch),
            JValue::Bool(c.sneaking as u8),
        ];
        let r = call(Call::Placement, Frame::place(c), &args).and_then(|v| if v == -1 { Ok(None) } else { valid(v).map(Some) });
        self.ok(over::PLACEMENT, "getStateForPlacement", r).unwrap_or_else(|| c.vanilla())
    }

    fn set_placed_by(&self, c: &mut BlockCtx, pos: IVec3, state: BlockId) {
        if !self.has(over::PLACED_BY) {
            return;
        }
        let (yaw, pitch, _) = c.player_look().unwrap_or_default();
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::PlacedBy, Frame::edit(c), &[a, b, d, e, JValue::Float(yaw), JValue::Float(pitch)]);
        self.ok(over::PLACED_BY, "setPlacedBy", r);
    }

    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        if !self.has(over::UPDATE_SHAPE) {
            return c.vanilla_update_shape(state, pos, dir, neighbor);
        }
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::UpdateShape, Frame::view(c), &[a, b, d, e, JValue::Int(TO_JAVA[dir]), JValue::Int(neighbor as i32)]).and_then(valid);
        self.ok(over::UPDATE_SHAPE, "updateShape", r).unwrap_or_else(|| c.vanilla_update_shape(state, pos, dir, neighbor))
    }

    fn neighbor_changed(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, from: IVec3) {
        // 这一个和下面四个原版只在服务端调
        if client_side() || !self.has(over::NEIGHBOR_CHANGED) {
            return;
        }
        let from = c.get(from);
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::NeighborChanged, Frame::edit(c), &[a, b, d, e, JValue::Int(from as i32)]);
        if self.ok(over::NEIGHBOR_CHANGED, "neighborChanged", r).is_none() {
            c.vanilla_neighbor_changed(pos);
        }
    }

    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        if client_side() || !self.has(over::ON_PLACE) {
            return;
        }
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::OnPlace, Frame::edit(c), &[a, b, d, e, JValue::Int(old as i32)]);
        self.ok(over::ON_PLACE, "onPlace", r);
    }

    fn affect_neighbors_after_removal(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        if client_side() || !self.has(over::AFTER_REMOVAL) {
            return;
        }
        let r = call(Call::AfterRemoval, Frame::edit(c), &at(state, pos));
        self.ok(over::AFTER_REMOVAL, "affectNeighborsAfterRemoval", r);
    }

    /// 出错时当放得下：引擎的原版类那一份在这里问不到（会再问回这里）。
    fn can_survive(&self, c: &BlockView, state: BlockId, pos: IVec3) -> bool {
        if !self.has(over::CAN_SURVIVE) && (self.engine || !self.has(INHERITED_SURVIVE)) {
            return true;
        }
        let r = call(Call::CanSurvive, Frame::view(c), &at(state, pos));
        self.ok(over::CAN_SURVIVE, "canSurvive", r).is_none_or(|v| v != 0)
    }

    fn can_be_replaced(&self, state: BlockId, item: BlockId, sneaking: bool) -> Option<bool> {
        if !self.has(CAN_BE_REPLACED) {
            return None;
        }
        let (yaw, pitch) = people::facing();
        let args = [JValue::Int(state as i32), JValue::Int(item as i32), JValue::Bool(sneaking as u8), JValue::Float(yaw), JValue::Float(pitch)];
        self.ok(CAN_BE_REPLACED, "canBeReplaced", call(Call::CanBeReplaced, Frame::Blank, &args)).map(|v| v != 0)
    }

    fn player_will_destroy(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, creative: bool) {
        if !self.has(over::PLAYER_WILL_DESTROY) {
            return;
        }
        let ([a, b, d, e], (yaw, pitch)) = (at(state, pos), people::facing());
        let r = call(Call::PlayerWillDestroy, Frame::acted(c, Some(creative)), &[a, b, d, e, JValue::Float(yaw), JValue::Float(pitch)]);
        self.ok(over::PLAYER_WILL_DESTROY, "playerWillDestroy", r);
    }

    fn fall_on(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, distance: f64) {
        if !self.has(over::FALL_ON) {
            return;
        }
        let ([a, b, d, e], (yaw, pitch)) = (at(state, pos), people::facing());
        let r = call(Call::FallOn, Frame::acted(c, None), &[a, b, d, e, JValue::Double(distance), JValue::Float(yaw), JValue::Float(pitch)]);
        self.ok(over::FALL_ON, "fallOn", r);
    }

    fn step_on(&self, entity: &mut dyn InsideEntity, state: BlockId, pos: IVec3) {
        if self.has(STEP_ON) {
            self.ok(STEP_ON, "stepOn", touch(entity, state, pos, true));
        }
    }

    fn animate_tick(&self, a: &mut Animate, state: BlockId, pos: IVec3) {
        let _client = people::predicting();
        let r = call(Call::AnimateTick, Frame::animate(&mut AnimateWorld { a, state, pos }), &at(state, pos));
        self.ok(ANIMATE_TICK, "animateTick", r);
    }

    fn animates(&self) -> bool {
        self.has(ANIMATE_TICK)
    }

    fn is_signal_source(&self, s: &StateView) -> bool {
        self.states[s.index()].signal
    }

    fn get_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        self.signal(GET_SIGNAL, "getSignal", c, state, pos, direction)
    }

    fn get_direct_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        self.signal(GET_DIRECT_SIGNAL, "getDirectSignal", c, state, pos, direction)
    }

    fn use_shape_for_light_occlusion(&self, s: &StateView) -> bool {
        self.states[s.index()].shape_light
    }

    fn random_tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        if client_side() || !self.has(over::RANDOM_TICK) {
            return;
        }
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::Tick, Frame::edit(c), &[a, b, d, e, JValue::Bool(1)]);
        self.ok(over::RANDOM_TICK, "randomTick", r);
    }

    fn tick(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3) {
        if client_side() || !self.has(over::TICK) {
            return;
        }
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::Tick, Frame::edit(c), &[a, b, d, e, JValue::Bool(0)]);
        self.ok(over::TICK, "tick", r);
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape_of(s, 0)
    }

    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape_of(s, 1)
    }

    fn occlusion_shape(&self, s: &StateView) -> Vec<Box6> {
        self.shape_of(s, 2)
    }

    fn get_light_dampening(&self, s: &StateView) -> Option<u8> {
        self.states[s.index()].dampen
    }

    fn get_light_emission(&self, s: &StateView) -> Option<u8> {
        Some(self.states[s.index()].light)
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        self.states[s.index()].fluid
    }

    fn has_analog_output_signal(&self, s: &StateView) -> bool {
        self.states[s.index()].analog
    }

    fn get_analog_output_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, direction: usize) -> u8 {
        if !self.has(ANALOG) {
            return 0;
        }
        let [a, b, d, e] = at(state, pos);
        let r = call(Call::Analog, Frame::compare(c), &[a, b, d, e, JValue::Int(TO_JAVA[direction])]);
        self.ok(ANALOG, "getAnalogOutputSignal", r).unwrap_or(0).clamp(0, 15) as u8
    }

    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        match rotation.quarters() {
            0 => state,
            q => self.turn(state, q as usize - 1),
        }
    }

    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        match mirror {
            Mirror::None => state,
            Mirror::LeftRight => self.turn(state, 3),
            Mirror::FrontBack => self.turn(state, 4),
        }
    }

    fn overrides(&self) -> u32 {
        if self.engine { self.overrides & ENGINE_BITS } else { 0 }
    }

    fn door_set(&self) -> Option<DoorSet> {
        self.door
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_round_trip() {
        for (d, &j) in TO_JAVA.iter().enumerate() {
            assert_eq!(FROM_JAVA[j as usize], d);
        }
        // 26.3 Direction：DOWN 0、UP 1、NORTH 2、SOUTH 3、WEST 4、EAST 5
        use sim::place::{DOWN, E, N, S, UP, W};
        assert_eq!(FROM_JAVA, [DOWN, UP, N, S, W, E]);
    }

    /// 重写位两边各写一份（bridge-hooks design.md D1）：Java 的和引擎的 `over`、这里的一致。
    #[test]
    fn override_bits_agree_with_java() {
        const JAVA: &str = include_str!("../java/rmc/bridge/Commit.java");
        // `NAME = 1 << n;`
        let bit = |name: &str| {
            let at = JAVA.split(&format!("private static final int {name} = 1 << ")).nth(1).unwrap_or_else(|| panic!("Commit.java 里没有 {name}"));
            1u32 << at.split(';').next().unwrap().parse::<u32>().unwrap()
        };
        let called = JAVA.split("List<String> CALLED = List.of(").nth(1).unwrap().split(");").next().unwrap();
        let called: Vec<&str> = called.split('"').skip(1).step_by(2).collect();
        let at = |m: &str| 1u32 << called.iter().position(|c| *c == m).unwrap_or_else(|| panic!("CALLED 里没有 {m}"));
        for (m, engine) in [
            ("useItemOn", over::USE_ITEM_ON),
            ("useWithoutItem", over::USE_WITHOUT_ITEM),
            ("getStateForPlacement", over::PLACEMENT),
            ("setPlacedBy", over::PLACED_BY),
            ("updateShape", over::UPDATE_SHAPE),
            ("neighborChanged", over::NEIGHBOR_CHANGED),
            ("onPlace", over::ON_PLACE),
            ("affectNeighborsAfterRemoval", over::AFTER_REMOVAL),
            ("randomTick", over::RANDOM_TICK),
            ("tick", over::TICK),
            ("canSurvive", over::CAN_SURVIVE),
            ("fallOn", over::FALL_ON),
            ("playerWillDestroy", over::PLAYER_WILL_DESTROY),
        ] {
            assert_eq!(at(m), engine, "{m}");
        }
        assert_eq!(called.len(), 13, "CALLED 多出来的要在上面对一遍");
        assert_eq!(bit("SIGNAL"), over::SIGNAL);
        for (name, here) in [
            ("ANALOG", ANALOG),
            ("CAN_BE_REPLACED", CAN_BE_REPLACED),
            ("STEP_ON", STEP_ON),
            ("ANIMATE_TICK", ANIMATE_TICK),
            ("GET_SIGNAL", GET_SIGNAL),
            ("GET_DIRECT_SIGNAL", GET_DIRECT_SIGNAL),
            ("ENTITY_INSIDE", ENTITY_INSIDE),
            ("INHERITED_SURVIVE", INHERITED_SURVIVE),
        ] {
            assert_eq!(bit(name), here, "{name}");
            assert_eq!(here & ENGINE_BITS, 0, "{name} 不该占引擎的位");
        }
    }
}
