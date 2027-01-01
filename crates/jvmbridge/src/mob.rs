//! 走桥的生物（compat-bridge-4 design.md D2～D5）：引擎的生物是主，Java 的 `rmc.bridge.Mobs` 里每只有一个副本。
//!
//! - 注册：Java 把一种生物的类型、属性、Goal 清单一次交过来（[`register`]），这里拼成 `EntityTypeBuilder`。
//! - 副本：生物的字段里放 [`JavaMob`]，头一次进 Java 时建；最后一份掉了，编号进待清的队列，下次进 Java 时一起清。
//! - Goal：原版类只当参数用，就是引擎那条；继承原版并重写的是 [`Shell`]，重写的方法进 Java，`super` 回引擎那条；
//!   直接继承 `Goal` 的是 [`Pure`]，全进 Java。
//! - 出错只写一次日志，之后按没重写处理（compat-bridge design.md D9）。
//!
//! 本地方法的签名和 `rmc.bridge.Native` 一一对应。

use crate::context;
use crate::native::{Class, Env, err, guard, text};
use crate::register::{self, leak};
use crate::vm::{self, Vm, method, strings};
use glam::{DVec3, IVec3};
use jni::NativeMethod;
use jni::objects::{GlobalRef, JClass, JDoubleArray, JFloatArray, JIntArray, JObjectArray, JStaticMethodID, JString, JValue};
use jni::signature::{Primitive, ReturnType};
use jni::sys::{jboolean, jdouble, jfloat, jint, jvalue};
use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Goal, Interaction, MobCategory, Sounds, SpawnCtx, SpawnFinish, Used};
use sim::hooks::{Cmd, Why};
use sim::item::Slot;
use serde_json::{Map, Value};
use sim::mob::Act;
use sim::mob::ai::{Flags, GoalBehaviour, GoalCtx, WalkTarget, build_goal};
use sim::mob::ext::EntityFields;
use sim::mob::{Kind, Mob};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, TryLockError};
use world::BlockId;

/// `registerMob` 里 overrides 的位。
const AI_STEP: u32 = 1;
const WALK_TARGET: u32 = 2;
const DROP_LOOT: u32 = 4;
const SAVE: u32 = 8;
const READ: u32 = 16;
const MOB_TICK: u32 = 32;
const CUSTOM_STEP: u32 = 64;
const TRAVEL: u32 = 128;
const FINALIZE_SPAWN: u32 = 256;
const INTERACT: u32 = 512;
const SOUND_VOLUME: u32 = 1024;

/// Goal 的方法，位置就是 Java 那边 `Mobs.GOAL_METHODS` 的位置和重写位。
const CAN_USE: u8 = 0;
const CAN_CONTINUE: u8 = 1;
const START: u8 = 2;
const STOP: u8 = 3;
const TICK: u8 = 4;
const INTERRUPTABLE: u8 = 5;
const EVERY_TICK: u8 = 6;
const GOAL_METHODS: [&str; 7] = ["canUse", "canContinueToUse", "start", "stop", "tick", "isInterruptable", "requiresUpdateEveryTick"];

/// 一条 Goal 注册时记下的东西。
struct GoalInfo {
    /// Java 的类名（日志用）。
    class: &'static str,
    /// 重写了哪些方法（包壳的）。
    over: u8,
    /// `getFlags`，另有 16 = 能被换下来、32 = 每刻都 tick（在原型上问的）。
    flags: u8,
    /// 引擎那条（包壳的才有）。
    inner: Option<Goal>,
}

/// 一种走桥的生物。
struct TypeInfo {
    id: String,
    kind: Kind,
    /// `registerMob` 的 overrides。
    overrides: u32,
    goals: Vec<GoalInfo>,
    /// 写过日志的错：是什么事出的错。
    said: Mutex<HashSet<String>>,
}

impl TypeInfo {
    /// 出错：同一种生物的同一件事只写一次。
    fn failed(&self, what: &str, e: &str) {
        if self.said.lock().unwrap_or_else(|e| e.into_inner()).insert(what.to_string()) {
            world::log::error(format!("生物 {} 的 {what} 出错，这一次按没重写处理（同样的错以后不再写）：{e}", self.id));
        }
    }
}

/// 下标和 Java 的 `Mobs.DEFS` 一样。
static TYPES: RwLock<Vec<Arc<TypeInfo>>> = RwLock::new(Vec::new());

fn type_at(i: usize) -> Option<Arc<TypeInfo>> {
    TYPES.read().unwrap_or_else(|e| e.into_inner()).get(i).cloned()
}

fn type_of(kind: Kind) -> Option<(usize, Arc<TypeInfo>)> {
    let all = TYPES.read().unwrap_or_else(|e| e.into_inner());
    all.iter().position(|t| t.kind == kind).map(|i| (i, all[i].clone()))
}

/// 这个种类是不是走桥的生物。
pub fn is_bridged(kind: Kind) -> bool {
    type_of(kind).is_some()
}

/// 走桥的生物类型在桥这边的下标（渲染那边认类型用）。
pub fn index_of(id: &str) -> Option<usize> {
    TYPES.read().unwrap_or_else(|e| e.into_inner()).iter().position(|t| t.id == id)
}

// ---------------- 副本 ----------------

/// 副本的编号；最后一份掉了就进待清的队列。
#[derive(Default)]
struct Handle {
    /// 0 = 还没建，-1 = 建不出来（写过日志了）。
    id: AtomicI32,
    /// 存档里读回来的数据，建副本时交给 `readAdditionalSaveData`。
    saved: Mutex<Option<String>>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        let id = *self.id.get_mut();
        if id > 0 {
            DROPPED.lock().unwrap_or_else(|e| e.into_inner()).push(id);
        }
    }
}

/// 等着告诉 Java "这些没了" 的编号。
static DROPPED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// 生物身上指着 Java 副本的字段。克隆出来的（快照、存档用的那份）和原来的共用一个副本。
#[derive(Clone, Default)]
pub struct JavaMob(Arc<Handle>);

impl JavaMob {
    /// 副本的编号；还没建、建不出来是 None。
    pub fn handle(&self) -> Option<i32> {
        Some(self.0.id.load(Ordering::Relaxed)).filter(|&h| h > 0)
    }
}

/// 这只的副本的编号，没有就建；建不出来是 None（只写一次日志）。别的线程正在建时，`wait` 是 false 的不等，当没有。
fn ensure(m: &Mob, ti: usize, t: &TypeInfo, wait: bool) -> Option<i32> {
    let h = &m.data::<JavaMob>()?.0;
    match h.id.load(Ordering::Relaxed) {
        0 => {}
        id => return (id > 0).then_some(id),
    }
    // 建的时候一直拿着这把锁：模拟线程和渲染线程同时头一次碰这一只时，后到的等先到的建完，不会建出两个
    let mut slot = match h.saved.try_lock() {
        Ok(slot) => slot,
        Err(TryLockError::WouldBlock) if !wait => return None,
        Err(_) => h.saved.lock().unwrap_or_else(|e| e.into_inner()),
    };
    match h.id.load(Ordering::Relaxed) {
        0 => {}
        id => return (id > 0).then_some(id),
    }
    let saved = slot.take().unwrap_or_default();
    let made = upcall(Call::Create, None, |env| {
        let s = env.new_string(&saved)?;
        Ok(vec![JValue::Int(ti as i32).as_jni(), JValue::Object(&s).as_jni()])
    })
    .and_then(|v| v.i());
    match made {
        Ok(id) if id > 0 => {
            h.id.store(id, Ordering::Relaxed);
            Some(id)
        }
        Ok(id) => {
            t.failed("副本", &format!("Java 给的编号 {id} 不对"));
            h.id.store(-1, Ordering::Relaxed);
            None
        }
        Err(e) => {
            t.failed("构造函数", &e);
            h.id.store(-1, Ordering::Relaxed);
            None
        }
    }
}

/// 画这一只要用的副本：没有就建（没走过一刻的、没有任何每刻回调的生物，第一次进 Java 就是画它的时候）。
/// 不是走桥的生物、建不出来是 None；服务端正在建它时也是，这一帧不画，不等（openspec 变更 bridge-threading，design.md D9）。
pub(crate) fn copy_for_render(m: &Mob) -> Option<i32> {
    let (ti, t) = type_of(m.kind)?;
    ensure(m, ti, &t, false)
}

/// 每次进 Java 前填进副本的 14 个数：位置、上一刻的位置、朝向、俯仰、存在几刻、在不在水里、落没落地、编号、是不是幼年、生命。
fn state(m: &Mob, tick_count: u32) -> [f64; 14] {
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    [m.pos.x, m.pos.y, m.pos.z, m.old.x, m.old.y, m.old.z, m.yaw as f64, m.pitch as f64, tick_count as f64, flag(m.wet), flag(m.on_ground), m.id as f64, flag(m.baby()), m.health as f64]
}

/// `addAdditionalSaveData`：副本没建过的，把读进来还没用的那份原样写回去。
fn save(j: &JavaMob, out: &mut Map<String, Value>) {
    let text = match j.handle() {
        Some(h) => match upcall_text(Call::Save, |_| Ok(vec![JValue::Int(h).as_jni()])) {
            Ok(s) => s,
            Err(e) => {
                static SAID: OnceLock<()> = OnceLock::new();
                if SAID.set(()).is_ok() {
                    world::log::error(format!("兼容桥：生物的 addAdditionalSaveData 出错，这只自己的数据不进存档（以后不再写）：{e}"));
                }
                return;
            }
        },
        None => j.0.saved.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default(),
    };
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) {
        out.extend(map);
    }
}

/// `readAdditionalSaveData`：先记着，建副本时交给 Java。
fn read(j: &mut JavaMob, input: &Map<String, Value>) {
    *j.0.saved.lock().unwrap_or_else(|e| e.into_inner()) = Some(Value::Object(input.clone()).to_string());
}

// ---------------- 引擎 → Java ----------------

#[derive(Clone, Copy)]
enum Call {
    Create,
    Drop,
    AiStep,
    Goal,
    WalkTarget,
    ShouldDropLoot,
    Save,
    SpawnRule,
    Tick,
    CustomStep,
    Travel,
    FinalizeSpawn,
    Interact,
    SoundVolume,
}

const SIGS: [(&str, &str); 14] = [
    ("create", "(ILjava/lang/String;)I"),
    ("drop", "([I)V"),
    ("aiStep", "(I[D)V"),
    ("goal", "(I[DII)Z"),
    ("walkTarget", "(II[DIII)F"),
    ("shouldDropLoot", "(I)Z"),
    ("save", "(I)Ljava/lang/String;"),
    ("spawnRule", "(IIII)Z"),
    ("tick", "(I[D)V"),
    ("customServerAiStep", "(I[D)V"),
    ("travel", "(I[DF)Z"),
    ("finalizeSpawn", "(I[DLjava/lang/String;IF)V"),
    ("mobInteract", "(I[DFF)Z"),
    ("soundVolume", "(I[D)F"),
];

struct Methods {
    class: GlobalRef,
    ids: Vec<JStaticMethodID>,
}

static METHODS: OnceLock<Result<Methods, String>> = OnceLock::new();

fn methods_of(vm: &Vm) -> Result<&'static Methods, String> {
    METHODS
        .get_or_init(|| {
            vm.run(|env| {
                let c = vm.class(env, "rmc.bridge.Mobs")?;
                let mut ids = Vec::with_capacity(SIGS.len());
                for (name, sig) in SIGS {
                    ids.push(env.get_static_method_id(&c, name, sig)?);
                }
                Ok(Methods { class: env.new_global_ref(&c)?, ids })
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// 调一个 `rmc.bridge.Mobs` 的方法。`frame` 给了就在调用期间压着，Java 调回来的本地方法用它。
/// 返回值是基本类型的直接拿；返回字符串的走 [`upcall_text`]。
fn upcall(which: Call, frame: Option<Frame>, args: impl for<'e> FnOnce(&mut jni::JNIEnv<'e>) -> jni::errors::Result<Vec<jvalue>>) -> Result<Ret, String> {
    upcall_with(which, frame, args, |_, v| {
        Ok(match v {
            jni::objects::JValueOwned::Bool(b) => Ret(b as f32),
            jni::objects::JValueOwned::Int(i) => Ret(i as f32),
            jni::objects::JValueOwned::Float(f) => Ret(f),
            _ => Ret(0.0),
        })
    })
}

/// [`upcall`] 的返回值（编号都远小于 2²⁴，放得进 f32）。
struct Ret(f32);

impl Ret {
    fn i(self) -> Result<i32, String> {
        Ok(self.0 as i32)
    }
    fn z(self) -> Result<bool, String> {
        Ok(self.0 != 0.0)
    }
    fn f(self) -> Result<f32, String> {
        Ok(self.0)
    }
}

fn upcall_text(which: Call, args: impl for<'e> FnOnce(&mut jni::JNIEnv<'e>) -> jni::errors::Result<Vec<jvalue>>) -> Result<String, String> {
    upcall_with(which, None, args, |env, v| Ok(env.get_string(&JString::from(v.l()?))?.into()))
}

fn upcall_with<R>(
    which: Call,
    frame: Option<Frame>,
    args: impl for<'e> FnOnce(&mut jni::JNIEnv<'e>) -> jni::errors::Result<Vec<jvalue>>,
    out: impl for<'e> FnOnce(&mut jni::JNIEnv<'e>, jni::objects::JValueOwned<'e>) -> jni::errors::Result<R>,
) -> Result<R, String> {
    let vm = vm::get().ok_or("JVM 没有启动")?;
    let _held = crate::people::sync(vm)?;
    let m = methods_of(vm)?;
    if !matches!(which, Call::Drop) {
        flush(vm, m);
    }
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    // 外面可能还压着方块、事件的回调（踩着的方块伤了它，它出声）：那一项正借着，这里不能碰
    let _out = context::enter(context::Frame::Blank);
    let _in = enter(frame.unwrap_or(Frame::Blank));
    let sig = SIGS[which as usize].1;
    let ret = match sig.rsplit(')').next() {
        Some("V") => ReturnType::Primitive(Primitive::Void),
        Some("I") => ReturnType::Primitive(Primitive::Int),
        Some("Z") => ReturnType::Primitive(Primitive::Boolean),
        Some("F") => ReturnType::Primitive(Primitive::Float),
        _ => ReturnType::Object,
    };
    vm.run(|env| {
        let raw = args(env)?;
        // SAFETY：class 是 Mobs 的全局引用；方法 id 是按 SIGS 的签名查到的，参数照签名给
        let v = unsafe {
            let class = JClass::from_raw(m.class.as_obj().as_raw());
            env.call_static_method_unchecked(&class, m.ids[which as usize], ret, &raw)?
        };
        out(env, v)
    })
}

/// 把掉了的副本告诉 Java。
fn flush(vm: &Vm, m: &Methods) {
    let gone = std::mem::take(&mut *DROPPED.lock().unwrap_or_else(|e| e.into_inner()));
    if gone.is_empty() {
        return;
    }
    let done = vm.run(|env| {
        let a = env.new_int_array(gone.len() as i32)?;
        env.set_int_array_region(&a, 0, &gone)?;
        // SAFETY：同 upcall
        unsafe {
            let class = JClass::from_raw(m.class.as_obj().as_raw());
            env.call_static_method_unchecked(&class, m.ids[Call::Drop as usize], ReturnType::Primitive(Primitive::Void), &[JValue::Object(&a).as_jni()])?;
        }
        Ok(())
    });
    if let Err(e) = done {
        world::log::error(format!("兼容桥：清生物的副本出错：{e}"));
    }
}

/// 现在就把掉了的副本告诉 Java（测试用；平时跟着下一次回调走）。
pub fn flush_dropped() {
    let _held = vm::hold();
    if let Some(vm) = vm::get()
        && let Ok(m) = methods_of(vm)
    {
        flush(vm, m);
    }
}

fn doubles<'e>(env: &mut jni::JNIEnv<'e>, v: &[f64]) -> jni::errors::Result<JDoubleArray<'e>> {
    let a = env.new_double_array(v.len() as i32)?;
    env.set_double_array_region(&a, 0, v)?;
    Ok(a)
}

/// 调这只生物的一条 Java Goal 的一个方法；出错、副本建不出来是 None。
fn java_goal(ctx: &mut GoalCtx, inner: Option<&mut Box<dyn GoalBehaviour>>, ti: usize, index: usize, method: u8) -> Option<bool> {
    let t = type_at(ti)?;
    let h = ensure(ctx.mob(), ti, &t, true)?;
    let st = state(ctx.mob(), ctx.tick_count());
    let frame = Frame::Goal(std::ptr::from_mut(ctx).cast(), inner.map(|i| std::ptr::from_mut::<dyn GoalBehaviour>(&mut **i)));
    let r = upcall(Call::Goal, Some(frame), |env| {
        let a = doubles(env, &st)?;
        Ok(vec![JValue::Int(h).as_jni(), JValue::Object(&a).as_jni(), JValue::Int(index as i32).as_jni(), JValue::Int(method as i32).as_jni()])
    })
    .and_then(|v| v.z());
    match r {
        Ok(b) => Some(b),
        Err(e) => {
            let class = t.goals.get(index).map_or("?", |g| g.class);
            t.failed(&format!("{class}.{}", GOAL_METHODS[method as usize]), &e);
            None
        }
    }
}

/// 走完以后：重写的 `aiStep`，再是重写的 `tick`（bridge-hooks design.md D5）。
fn ai_step(ctx: &mut GoalCtx) {
    let Some((ti, t)) = type_of(ctx.mob().kind) else { return };
    if t.overrides & AI_STEP != 0 {
        step(ctx, ti, &t, Call::AiStep, "aiStep");
    }
    if t.overrides & MOB_TICK != 0 {
        step(ctx, ti, &t, Call::Tick, "tick");
    }
}

/// 重写的 `customServerAiStep`。
fn custom_step(ctx: &mut GoalCtx) {
    if let Some((ti, t)) = type_of(ctx.mob().kind) {
        step(ctx, ti, &t, Call::CustomStep, "customServerAiStep");
    }
}

fn step(ctx: &mut GoalCtx, ti: usize, t: &TypeInfo, which: Call, name: &str) {
    let Some(h) = ensure(ctx.mob(), ti, t, true) else { return };
    let st = state(ctx.mob(), ctx.tick_count());
    let frame = Frame::Goal(std::ptr::from_mut(ctx).cast(), None);
    let r = upcall(which, Some(frame), |env| {
        let a = doubles(env, &st)?;
        Ok(vec![JValue::Int(h).as_jni(), JValue::Object(&a).as_jni()])
    });
    if let Err(e) = r {
        t.failed(name, &e);
    }
}

/// 重写的 `travel`；返回 false 的（调了 `super.travel`、出错）这一刻照引擎的走。
fn travel(ctx: &mut GoalCtx) -> bool {
    let Some((ti, t)) = type_of(ctx.mob().kind) else { return false };
    let Some(h) = ensure(ctx.mob(), ti, &t, true) else { return false };
    let st = state(ctx.mob(), ctx.tick_count());
    let forward = if ctx.mob().goal.is_some() { ctx.attribute_value(Attribute::MovementSpeed) as f32 * ctx.mob().pace() } else { 0.0 };
    let frame = Frame::Goal(std::ptr::from_mut(ctx).cast(), None);
    let r = upcall(Call::Travel, Some(frame), |env| {
        let a = doubles(env, &st)?;
        Ok(vec![JValue::Int(h).as_jni(), JValue::Object(&a).as_jni(), JValue::Float(forward).as_jni()])
    })
    .and_then(|v| v.z());
    r.unwrap_or_else(|e| {
        t.failed("travel", &e);
        false
    })
}

/// 重写的 `finalizeSpawn`。
fn finalize_spawn(s: &mut SpawnFinish) {
    let Some((ti, t)) = type_of(s.mob().kind) else { return };
    let Some(h) = ensure(s.mob(), ti, &t, true) else { return };
    let (st, d) = (state(s.mob(), 0), s.difficulty);
    // `EntitySpawnReason` 的名字
    let reason = match s.reason {
        Why::Natural => "NATURAL",
        Why::Egg => "SPAWN_ITEM_USE",
        Why::Summoned => "MOB_SUMMONED",
        Why::Command => "COMMAND",
        Why::Reinforcement => "REINFORCEMENT",
        Why::Jockey => "JOCKEY",
        Why::Conversion => "CONVERSION",
        Why::Event => "EVENT",
        Why::Triggered => "TRIGGERED",
        Why::Structure => "STRUCTURE",
    };
    let r = upcall(Call::FinalizeSpawn, Some(Frame::Finish(std::ptr::from_mut(s).cast())), |env| {
        let (a, reason) = (doubles(env, &st)?, env.new_string(reason)?);
        Ok(vec![
            JValue::Int(h).as_jni(),
            JValue::Object(&a).as_jni(),
            JValue::Object(&reason).as_jni(),
            JValue::Int(d.difficulty().id()).as_jni(),
            JValue::Float(d.effective_difficulty()).as_jni(),
        ])
    });
    if let Err(e) = r {
        t.failed("finalizeSpawn", &e);
    }
}

/// 玩家右键它的一次；`used` 是模组对手里那一叠做了什么。
struct Touched<'x, 'a> {
    i: &'x mut Interaction<'a>,
    used: Used,
    /// 调过 `super`，引擎那一半已经做了事：模组就算再返回 `PASS` 也不能再用手里的物品。
    fed: bool,
}

/// 重写的 `mobInteract`。引擎的喂食只在它调 `super` 时做；出错的按没重写处理，引擎照旧喂。
fn mob_interact(i: &mut Interaction) -> Used {
    let Some((ti, t)) = type_of(i.mob().kind) else { return Used::Pass };
    let Some(h) = ensure(i.mob(), ti, &t, true) else { return Used::Pass };
    let (st, (yaw, pitch)) = (state(i.mob(), 0), crate::people::facing());
    let mut touched = Touched { i, used: Used::Done, fed: false };
    let r = upcall(Call::Interact, Some(Frame::Interact(std::ptr::from_mut(&mut touched).cast())), |env| {
        let a = doubles(env, &st)?;
        Ok(vec![JValue::Int(h).as_jni(), JValue::Object(&a).as_jni(), JValue::Float(yaw).as_jni(), JValue::Float(pitch).as_jni()])
    })
    .and_then(|v| v.z());
    match r {
        // 引擎那一半已经喂过的，后来返回 PASS、出了错都不能再喂一遍
        _ if touched.fed => {
            if let Err(e) = r {
                t.failed("mobInteract", &e);
            }
            touched.used
        }
        Ok(true) => touched.used,
        // 没调 super 的原版不喂，轮到手里的物品
        Ok(false) => {
            touched.i.skip_engine();
            Used::Pass
        }
        Err(e) => {
            t.failed("mobInteract", &e);
            Used::Pass
        }
    }
}

/// 重写的 `getSoundVolume`；出错照原版的 1。
fn sound_volume(m: &Mob) -> f32 {
    let Some((ti, t)) = type_of(m.kind) else { return 1.0 };
    let Some(h) = ensure(m, ti, &t, true) else { return 1.0 };
    let st = state(m, 0);
    let r = upcall(Call::SoundVolume, None, |env| {
        let a = doubles(env, &st)?;
        Ok(vec![JValue::Int(h).as_jni(), JValue::Object(&a).as_jni()])
    })
    .and_then(|v| v.f());
    r.unwrap_or_else(|e| {
        t.failed("getSoundVolume", &e);
        1.0
    })
}

/// 重写的 `getWalkTargetValue`。引擎不说是哪一只在挑，在原型上问（design.md D5）；出错照 `Animal`。
fn walk_target(w: &WalkTarget) -> f32 {
    let Some((ti, t)) = type_of(w.kind) else { return w.animal() };
    let r = upcall(Call::WalkTarget, Some(Frame::Walk(std::ptr::from_ref(w).cast())), |env| {
        let a = doubles(env, &[0.0; 14])?;
        let p = w.pos;
        Ok(vec![JValue::Int(ti as i32).as_jni(), JValue::Int(0).as_jni(), JValue::Object(&a).as_jni(), JValue::Int(p.x).as_jni(), JValue::Int(p.y).as_jni(), JValue::Int(p.z).as_jni()])
    })
    .and_then(|v| v.f());
    r.unwrap_or_else(|e| {
        t.failed("getWalkTargetValue", &e);
        w.animal()
    })
}

/// 重写的 `shouldDropLoot`；出错照原版的默认值（掉）。
fn should_drop_loot(ti: usize) -> bool {
    let r = upcall(Call::ShouldDropLoot, None, |_| Ok(vec![JValue::Int(ti as i32).as_jni()])).and_then(|v| v.z());
    r.unwrap_or_else(|e| {
        if let Some(t) = type_at(ti) {
            t.failed("shouldDropLoot", &e);
        }
        true
    })
}

/// 生成位置规则：谓词在 Java 那边；出错按不能生成算。
pub fn spawn_rule(c: &SpawnCtx) -> bool {
    let Some((ti, t)) = type_of(c.kind) else { return false };
    let r = upcall(Call::SpawnRule, Some(Frame::Spawn(std::ptr::from_ref(c).cast())), |_| {
        Ok(vec![JValue::Int(ti as i32).as_jni(), JValue::Int(c.pos.x).as_jni(), JValue::Int(c.pos.y).as_jni(), JValue::Int(c.pos.z).as_jni()])
    })
    .and_then(|v| v.z());
    r.unwrap_or_else(|e| {
        t.failed("生成位置规则", &e);
        false
    })
}

// ---------------- Goal ----------------

fn flags_of(bits: u8) -> Flags {
    [Flags::MOVE, Flags::LOOK, Flags::JUMP, Flags::TARGET].into_iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).fold(Flags::NONE, |a, (_, f)| a | f)
}

/// `Goal::CustomWith` 的那个数对应的是不是"继承原版 Goal 并重写了方法"的一条；是的话给出它包着的引擎那条
/// （和移植版对照时用：移植版把同一条写成引擎自带条件的 Goal）。
pub fn wrapped_goal(arg: u32) -> Option<Goal> {
    let (ti, index) = unpack(arg);
    type_at(ti)?.goals.get(index)?.inner
}

fn unpack(arg: u32) -> (usize, usize) {
    ((arg >> 16) as usize, (arg & 0xFFFF) as usize)
}

/// 继承原版 Goal 并重写了方法的：重写的进 Java（它的 `super` 回到 `inner`），别的直接是 `inner` 的。
struct Shell {
    ti: usize,
    index: usize,
    over: u8,
    flags: u8,
    inner: Box<dyn GoalBehaviour>,
}

impl Shell {
    fn has(&self, method: u8) -> bool {
        self.over & (1 << method) != 0
    }
}

impl GoalBehaviour for Shell {
    fn flags(&self) -> Flags {
        self.inner.flags()
    }
    fn can_use(&mut self, ctx: &mut GoalCtx) -> bool {
        if self.has(CAN_USE)
            && let Some(b) = java_goal(ctx, Some(&mut self.inner), self.ti, self.index, CAN_USE)
        {
            return b;
        }
        self.inner.can_use(ctx)
    }
    fn can_continue_to_use(&mut self, ctx: &mut GoalCtx) -> bool {
        if self.has(CAN_CONTINUE)
            && let Some(b) = java_goal(ctx, Some(&mut self.inner), self.ti, self.index, CAN_CONTINUE)
        {
            return b;
        }
        self.inner.can_continue_to_use(ctx)
    }
    fn is_interruptable(&self) -> bool {
        if self.has(INTERRUPTABLE) { self.flags & 16 != 0 } else { self.inner.is_interruptable() }
    }
    fn start(&mut self, ctx: &mut GoalCtx) {
        if !self.has(START) || java_goal(ctx, Some(&mut self.inner), self.ti, self.index, START).is_none() {
            self.inner.start(ctx);
        }
    }
    fn stop(&mut self, ctx: &mut GoalCtx) {
        if !self.has(STOP) || java_goal(ctx, Some(&mut self.inner), self.ti, self.index, STOP).is_none() {
            self.inner.stop(ctx);
        }
    }
    fn tick(&mut self, ctx: &mut GoalCtx) {
        if !self.has(TICK) || java_goal(ctx, Some(&mut self.inner), self.ti, self.index, TICK).is_none() {
            self.inner.tick(ctx);
        }
    }
    fn requires_update_every_tick(&self) -> bool {
        if self.has(EVERY_TICK) { self.flags & 32 != 0 } else { self.inner.requires_update_every_tick() }
    }
    fn act(&self) -> Act {
        self.inner.act()
    }
}

fn new_shell(arg: u32) -> Box<dyn GoalBehaviour> {
    let (ti, index) = unpack(arg);
    let made = type_at(ti).and_then(|t| {
        let g = t.goals.get(index)?;
        Some(Shell { ti, index, over: g.over, flags: g.flags, inner: build_goal(g.inner?)? })
    });
    match made {
        Some(s) => Box::new(s),
        // 引擎那条建不出来（注册时就不会走到这里）：一条什么都不做的
        None => Box::new(Pure { ti, index, flags: 0 }),
    }
}

/// 直接继承 `Goal` 的：每个方法都进 Java；出错按"不能开始、不接着跑"算。
struct Pure {
    ti: usize,
    index: usize,
    flags: u8,
}

impl GoalBehaviour for Pure {
    fn flags(&self) -> Flags {
        flags_of(self.flags)
    }
    fn can_use(&mut self, ctx: &mut GoalCtx) -> bool {
        java_goal(ctx, None, self.ti, self.index, CAN_USE).unwrap_or(false)
    }
    fn can_continue_to_use(&mut self, ctx: &mut GoalCtx) -> bool {
        java_goal(ctx, None, self.ti, self.index, CAN_CONTINUE).unwrap_or(false)
    }
    fn is_interruptable(&self) -> bool {
        self.flags & 16 != 0
    }
    fn start(&mut self, ctx: &mut GoalCtx) {
        java_goal(ctx, None, self.ti, self.index, START);
    }
    fn stop(&mut self, ctx: &mut GoalCtx) {
        java_goal(ctx, None, self.ti, self.index, STOP);
    }
    fn tick(&mut self, ctx: &mut GoalCtx) {
        java_goal(ctx, None, self.ti, self.index, TICK);
    }
    fn requires_update_every_tick(&self) -> bool {
        self.flags & 32 != 0
    }
}

fn new_pure(arg: u32) -> Box<dyn GoalBehaviour> {
    let (ti, index) = unpack(arg);
    let flags = type_at(ti).and_then(|t| t.goals.get(index).map(|g| g.flags)).unwrap_or(0);
    Box::new(Pure { ti, index, flags })
}

/// 原版 Goal 类的参数 → 引擎那条。`kind` 是 Java 那边 `rmcKind()` 给的名字；不认识的是 None。
fn engine_goal(kind: &str, n: &[f64], text: &str) -> Option<Goal> {
    let names = |t: &str| -> &'static [&'static str] { Box::leak(t.split(',').filter(|s| !s.is_empty()).map(leak).collect::<Vec<_>>().into_boxed_slice()) };
    Some(match kind {
        "Float" => Goal::Float,
        "Panic" => Goal::Panic { speed: n[0] as f32, when: None },
        "Breed" => Goal::Breed { speed: n[0] as f32 },
        "AvoidEntity" => Goal::AvoidEntity { avoid: leak(text), max_dist: n[0] as f32, walk: n[1], sprint: n[2] },
        "Tempt" => Goal::Tempt { speed: n[0] as f32, items: names(text), can_scare: n[1] != 0.0 },
        "FollowParent" => Goal::FollowParent { speed: n[0] as f32 },
        "RandomStroll" => Goal::RandomStroll { speed: n[0] as f32 },
        "LookAtPlayer" => Goal::LookAtPlayer { distance: n[0] as f32 },
        "RandomLookAround" => Goal::RandomLookAround,
        "MeleeAttack" => Goal::MeleeAttack { speed: n[0], follow_even_if_not_seen: n[1] != 0.0 },
        "NearestAttackableTarget" => Goal::NearestAttackableTarget { target: leak(text), must_see: n[0] != 0.0 },
        "HurtByTarget" => Goal::HurtByTarget { ignore: names(text), alert_others: n[0] != 0.0 },
        _ => return None,
    })
}

// ---------------- 注册 ----------------

/// `Native.registerMob` 的参数，各数组的内容见那边。
pub struct MobDef {
    pub path: String,
    pub category: String,
    pub nums: Vec<f32>,
    /// None：模组没给这个类型登记属性。
    pub attr_names: Option<Vec<String>>,
    pub attr_values: Vec<f64>,
    pub goal_ints: Vec<i32>,
    pub goal_texts: Vec<String>,
    pub goal_nums: Vec<f64>,
    pub food: Vec<String>,
    pub sounds: Vec<String>,
    pub overrides: u32,
}

thread_local! {
    /// 正在初始化的模组注册的生物类型：全名 → 键（注册刷怪蛋、生成位置规则要用）。
    static KEYS: RefCell<Vec<(usize, EntityKey)>> = const { RefCell::new(Vec::new()) };
}

/// 模组初始化完了：这次记的键不要了。
pub fn leave() {
    KEYS.take();
}

fn key_at(ti: usize) -> Option<EntityKey> {
    KEYS.with_borrow(|k| k.iter().find(|k| k.0 == ti).map(|k| k.1))
}

/// 这个模组这次注册的类型里全名是 `id` 的。
pub fn key_named(id: &str) -> Option<EntityKey> {
    KEYS.with_borrow(|k| k.iter().find(|k| k.1.id.as_str() == id).map(|k| k.1))
}

fn category(name: &str) -> Option<MobCategory> {
    Some(match name {
        "monster" => MobCategory::Monster,
        "creature" => MobCategory::Creature,
        "ambient" => MobCategory::Ambient,
        "axolotls" => MobCategory::Axolotls,
        "underground_water_creature" => MobCategory::UndergroundWaterCreature,
        "water_creature" => MobCategory::WaterCreature,
        "water_ambient" => MobCategory::WaterAmbient,
        "misc" => MobCategory::Misc,
        _ => return None,
    })
}

fn attribute(name: &str) -> Attribute {
    let id = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    Attribute::from_id(&id).unwrap_or_else(|| Attribute::Other(leak(name)))
}

/// 注册一种生物。返回它在桥这边的下标；注册不上（重名、路径不合法，错误由 `modlist` 启动时一起报）是 -1。
pub fn register(d: MobDef) -> Result<i32, String> {
    let bad = |what: &str| format!("生物 {} 的{what}不对", d.path);
    let [width, height, eye, tracking, interval, far, baby_scale, baby_eye, voice_pitch] = d.nums[..] else { return Err(bad("数值个数")) };
    let [ambient, baby_ambient, hurt, death, step] = &d.sounds[..] else { return Err(bad("声音个数")) };
    let category = category(&d.category).ok_or_else(|| bad("类别"))?;
    let n = d.goal_ints.len() / 5;
    if d.goal_ints.len() != n * 5 || d.goal_texts.len() != n * 3 || d.goal_nums.len() != n * 4 || d.attr_names.as_ref().is_some_and(|a| a.len() != d.attr_values.len()) || n > 0xFFFF {
        return Err(bad("Goal 或属性的个数"));
    }
    let ti = TYPES.read().unwrap_or_else(|e| e.into_inner()).len();
    let mut class = EntityClass::animal();
    let mut goals = Vec::with_capacity(n);
    for i in 0..n {
        let [selector, priority, mode, over, flags] = d.goal_ints[i * 5..i * 5 + 5] else { unreachable!("切出来的就是 5 个") };
        let [kind, name, text] = &d.goal_texts[i * 3..i * 3 + 3] else { unreachable!("切出来的就是 3 个") };
        let name = leak(name);
        let arg = (ti as u32) << 16 | i as u32;
        let inner = if mode == 2 { None } else { engine_goal(kind, &d.goal_nums[i * 4..i * 4 + 4], text) };
        let goal = match (mode, inner) {
            (2, _) => Goal::CustomWith { name, arg, new: new_pure },
            (0, Some(g)) => g,
            // 清单里的名字用它继承的那个原版 Goal 的（和引擎自带条件的同一条同名）；模组的类名留在 GoalInfo 里，出错时说
            (1, Some(g)) if build_goal(g).is_some() => Goal::CustomWith { name: g.name(), arg, new: new_shell },
            // 引擎没有这一条：照引擎做不了的 Goal 处理（启动时写警告）
            _ => Goal::Other(name),
        };
        goals.push(GoalInfo { class: name, over: over as u8, flags: flags as u8, inner: if mode == 1 { inner } else { None } });
        class = if selector == 0 { class.goal(priority, goal) } else { class.target_goal(priority, goal) };
    }
    let mut fields = EntityFields::of(JavaMob::default);
    if d.overrides & SAVE != 0 {
        fields = fields.save(save);
    }
    if d.overrides & READ != 0 {
        fields = fields.read(read);
    }
    class = class.fields(fields);
    // 没重写的不登记：引擎那边是 None，不进 JVM（bridge-hooks design.md D6）
    if d.overrides & (AI_STEP | MOB_TICK) != 0 {
        class = class.ai_step(ai_step);
    }
    if d.overrides & CUSTOM_STEP != 0 {
        class = class.custom_server_ai_step(custom_step);
    }
    if d.overrides & TRAVEL != 0 {
        class = class.travel(travel);
    }
    if d.overrides & FINALIZE_SPAWN != 0 {
        class = class.finalize_spawn(finalize_spawn);
    }
    if d.overrides & INTERACT != 0 {
        class = class.mob_interact(mob_interact);
    }
    if d.overrides & SOUND_VOLUME != 0 {
        class = class.sound_volume(sound_volume);
    }
    class = class.voice_pitch(voice_pitch).step_sound(leak(step));
    if d.overrides & WALK_TARGET != 0 {
        class = class.walk_target_value(walk_target);
    }
    if d.overrides & DROP_LOOT != 0 {
        class = class.should_drop_loot_by(move || should_drop_loot(ti));
    }
    let food: Vec<&'static str> = d.food.iter().map(|f| leak(f)).collect();
    class = class.food(&food).sounds(Sounds { ambient: leak(ambient), baby_ambient: leak(baby_ambient), hurt: leak(hurt), death: leak(death) });
    if baby_scale > 0.0 {
        class = class.baby_dimensions(baby_scale, baby_eye);
    }
    let mut b = EntityTypeBuilder::of(class, category).sized(width, height).eye_height(eye).client_tracking_range(tracking as i32).update_interval(interval as i32);
    if far != 0.0 {
        b = b.can_spawn_far_from_player();
    }
    let attrs = d.attr_names.as_ref().map(|names| names.iter().zip(&d.attr_values).fold(AttributeSupplier::default(), |a, (n, &v)| a.add(attribute(n), v)));
    let key = register::with(|r| {
        let key = r.entity_type(&d.path, b);
        // 没给属性的不登记：引擎建注册表时照它现有的规矩报错
        if let (true, Some(attrs)) = (key != EntityKey::NONE, attrs) {
            r.entity_attributes(key, attrs);
        }
        key
    })?;
    if key == EntityKey::NONE {
        return Ok(-1);
    }
    TYPES.write().unwrap_or_else(|e| e.into_inner()).push(Arc::new(TypeInfo { id: key.id.as_str().to_string(), kind: key.kind, overrides: d.overrides, goals, said: Mutex::new(HashSet::new()) }));
    KEYS.with_borrow_mut(|k| k.push((ti, key)));
    Ok(ti as i32)
}

/// `Native.registerSpawnPlacement`。
fn spawn_placement(ti: usize, placement: &str, heightmap: &str, operation: i32) -> Result<(), String> {
    use modapi::{Heightmap, Operation, SpawnPlacementType};
    let key = key_at(ti).ok_or_else(|| format!("生成位置规则：下标 {ti} 的生物不是这个模组这次注册的"))?;
    let placement = match placement {
        "OnGround" => SpawnPlacementType::OnGround,
        "InWater" => SpawnPlacementType::InWater,
        "InLava" => SpawnPlacementType::InLava,
        "NoRestrictions" => SpawnPlacementType::NoRestrictions,
        other => return Err(format!("生成位置类型 {other} 不认识")),
    };
    let heightmap = match heightmap {
        "WORLD_SURFACE" | "WORLD_SURFACE_WG" => Heightmap::WorldSurface,
        "MOTION_BLOCKING" => Heightmap::MotionBlocking,
        "MOTION_BLOCKING_NO_LEAVES" => Heightmap::MotionBlockingNoLeaves,
        "OCEAN_FLOOR" | "OCEAN_FLOOR_WG" => Heightmap::OceanFloor,
        other => return Err(format!("高度图 {other} 不认识")),
    };
    let op = match operation {
        0 => Operation::And,
        1 => Operation::Or,
        _ => Operation::Replace,
    };
    register::with(|r| r.spawn_placement(key, placement, heightmap, spawn_rule, op))
}

// ---------------- 回调期间 Java 能用的那只生物 ----------------

/// 栈里的一项。裸指针只在压它的那次回调期间有效（同 `context::Frame`）。
#[derive(Clone, Copy)]
enum Frame {
    /// Goal 的方法、`aiStep`：这只生物的上下文；包壳的 Goal 另有引擎那条。
    Goal(*mut GoalCtx<'static>, Option<*mut dyn GoalBehaviour>),
    /// 落脚点打分。
    Walk(*const WalkTarget<'static>),
    /// 生成位置规则。
    Spawn(*const SpawnCtx<'static>),
    /// 刚放下来（`finalizeSpawn`）。
    Finish(*mut SpawnFinish<'static>),
    /// 玩家右键它。
    Interact(*mut Touched<'static, 'static>),
    /// 引擎没给上下文的回调（`getSoundVolume`……）：挡住外面那一项，见 `context::Frame::Blank`。
    Blank,
}

thread_local! {
    static STACK: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Leave;

impl Drop for Leave {
    fn drop(&mut self) {
        STACK.with(|s| s.borrow_mut().pop());
    }
}

fn enter(f: Frame) -> Leave {
    STACK.with(|s| s.borrow_mut().push(f));
    Leave
}

/// 压一项空白的：别的回调（方块、物品、事件）进来时，外面那只生物碰不得。
pub(crate) fn shut() -> Leave {
    enter(Frame::Blank)
}

fn top() -> Option<Frame> {
    STACK.with(|s| s.borrow().last().copied()).filter(|f| !matches!(f, Frame::Blank))
}

/// 用正在回调的那只生物做一件事；不在 Goal、`aiStep` 的回调里是 None。
fn with_goal<R>(f: impl FnOnce(&mut GoalCtx, Option<&mut dyn GoalBehaviour>) -> R) -> Option<R> {
    match top()? {
        // SAFETY：指针来自正在进行的回调的参数，那边的借用在进 Java 期间不用；同一线程，嵌套的回调压自己的一项
        Frame::Goal(c, inner) => Some(f(unsafe { &mut *c.cast::<GoalCtx>() }, inner.map(|i| unsafe { &mut *i }))),
        _ => None,
    }
}

/// 生物的回调里读一格方块；不在生物的回调里是 None（调用方再去问 `context`）。
pub fn block(p: IVec3) -> Option<BlockId> {
    Some(match top()? {
        // SAFETY：同 with_goal
        Frame::Goal(c, _) => unsafe { &*c.cast::<GoalCtx>() }.block(p),
        Frame::Walk(w) => unsafe { &*w }.block(p),
        Frame::Spawn(s) => unsafe { &*s }.block(p),
        Frame::Finish(_) | Frame::Interact(_) | Frame::Blank => return None,
    })
}

/// 生物的回调里的随机数 0..n；别处是 None。落脚点打分、生成位置规则里引擎不给随机数，用备用的。
pub fn random_int(n: i32) -> Option<i32> {
    match top()? {
        Frame::Goal(..) => with_goal(|c, _| c.random_int(n)),
        _ => Some((crate::native::spare_random() as u64 * n as u64 >> 32) as i32),
    }
}

pub fn random_float() -> Option<f32> {
    match top()? {
        Frame::Goal(..) => with_goal(|c, _| c.random_float()),
        _ => Some((crate::native::spare_random() >> 8) as f32 / (1 << 24) as f32),
    }
}

/// 生物的回调里交一条命令；不在生物的回调里是 None，这种回调做不了的是 `Some(false)`。
/// 刚放下来、被右键时引擎不收命令，只有对它自己的效果和它放的声音当场做。
pub fn cmd(c: Cmd) -> Option<bool> {
    let own = |m: &mut Mob, c: Cmd| match c {
        Cmd::AddMobEffect { mob, effect } if mob == m.id => {
            m.effects.retain(|x| x.effect != effect.effect);
            m.effects.push(effect);
            true
        }
        Cmd::RemoveMobEffect { mob, effect } if mob == m.id => {
            m.effects.retain(|x| x.effect != effect);
            true
        }
        _ => false,
    };
    Some(match top()? {
        // SAFETY：同 with_goal
        Frame::Goal(p, _) => {
            unsafe { &mut *p.cast::<GoalCtx>() }.cmd(c);
            true
        }
        Frame::Finish(s) => own(unsafe { &mut *s.cast::<SpawnFinish>() }.mob_mut(), c),
        Frame::Interact(t) => {
            let i = &mut *unsafe { &mut *t.cast::<Touched>() }.i;
            match c {
                Cmd::PlaySound { name, volume, pitch, .. } => {
                    i.play_sound(leak(name.as_str().strip_prefix("minecraft:").unwrap_or(name.as_str())), volume, pitch);
                    true
                }
                c => own(i.mob_mut(), c),
            }
        }
        Frame::Walk(_) | Frame::Spawn(_) | Frame::Blank => false,
    })
}

/// `mobInteract` 里手上是什么：引擎当场给的名字说了算；`last` 是上一次记下的样子，还是这种东西时用它的数量、磨损和组件。
/// 不在 `mobInteract` 里就是 `last`。
pub fn held(last: Slot) -> Slot {
    let Some(Frame::Interact(t)) = top() else { return last };
    // SAFETY：同 with_goal
    let name = unsafe { &*t.cast::<Touched>() }.i.held?;
    let now = sim::item::Stack::named(name, 1)?;
    last.filter(|s| s.id == now.id).or(Some(now))
}

/// 模组在 `mobInteract` 里改了手里那一叠：`before` 变成 `after`。不在 `mobInteract` 里是 false。
/// 引擎只认"用掉一个、换成一个、磨损一点"，别的变法按最接近的算。
pub fn change_held(before: Slot, after: Slot) -> bool {
    let Some(Frame::Interact(t)) = top() else { return false };
    // SAFETY：同 with_goal
    let t = unsafe { &mut *t.cast::<Touched>() };
    // 原版物品用短名（同 `Interaction::held`）
    let name = |s: sim::item::Stack| world::blocks::reg().item_of(s.id).map_or("air", |i| leak(i.ident.as_str().strip_prefix("minecraft:").unwrap_or(i.ident.as_str())));
    t.used = match (before, after) {
        (a, b) if a == b => return true,
        (Some(a), Some(b)) if a.id == b.id && b.damage > a.damage => Used::Wear,
        (Some(a), Some(b)) if a.id == b.id && b.count < a.count => Used::Spend,
        (Some(_), None) => Used::Spend,
        (Some(_), Some(b)) => Used::Trade(name(b)),
        (None, Some(b)) => Used::Give(name(b)),
        (None, None) => return true,
    };
    true
}

/// 正在回调的走桥生物的速度；别处是 None。
pub fn motion() -> Option<DVec3> {
    match top()? {
        // SAFETY：同 with_goal
        Frame::Finish(s) => Some(unsafe { &*s.cast::<SpawnFinish>() }.mob().vel),
        Frame::Interact(t) => Some(unsafe { &*t.cast::<Touched>() }.i.mob().vel),
        Frame::Goal(..) => with_goal(|c, _| c.delta_movement()),
        _ => None,
    }
}

/// 改它的速度；返回改没改成。
pub fn set_motion(v: DVec3) -> bool {
    // 原版 `Entity.setDeltaMovement` 不理不是有限数的
    if !v.is_finite() {
        return active();
    }
    match top() {
        // SAFETY：同 with_goal
        Some(Frame::Finish(s)) => unsafe { &mut *s.cast::<SpawnFinish>() }.mob_mut().vel = v,
        Some(Frame::Interact(t)) => unsafe { &mut *t.cast::<Touched>() }.i.mob_mut().vel = v,
        _ => return with_goal(|c, _| c.set_delta_movement(v)).is_some(),
    }
    true
}

extern "system" fn mob_set_pos<'a>(mut env: Env<'a>, _: Class<'a>, x: jdouble, y: jdouble, z: jdouble) {
    guard(&mut env, |_| {
        let p = DVec3::new(x, y, z);
        if p.is_finite() {
            with_goal(|c, _| c.set_position(p));
        }
        Ok(())
    })
}

/// `Entity.move(SELF, d)`：挪 `d`，撞着的方向速度归零。
extern "system" fn mob_move<'a>(mut env: Env<'a>, _: Class<'a>, x: jdouble, y: jdouble, z: jdouble) -> JDoubleArray<'a> {
    crate::native::guard_obj(&mut env, |env| {
        let d = DVec3::new(x, y, z);
        let d = if d.is_finite() { d } else { DVec3::ZERO };
        let at = with_goal(|c, _| {
            let vel = c.delta_movement();
            c.set_delta_movement(d);
            c.move_self();
            let left = c.delta_movement();
            c.set_delta_movement(DVec3::select(left.cmpeq(d), vel, DVec3::ZERO));
            c.position()
        });
        match at {
            Some(p) => doubles(env, &p.to_array()).map_err(err),
            None => Ok(jni::objects::JObject::null().into()),
        }
    })
}

/// 在不在生物的回调里。
pub fn active() -> bool {
    top().is_some()
}

// ---------------- Java → 引擎 ----------------

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method(
            "registerMob",
            "(Ljava/lang/String;Ljava/lang/String;[F[Ljava/lang/String;[D[I[Ljava/lang/String;[D[Ljava/lang/String;[Ljava/lang/String;I)I",
            register_mob as *mut c_void,
        ),
        method("registerSpawnPlacement", "(ILjava/lang/String;Ljava/lang/String;I)V", register_spawn_placement as *mut c_void),
        method("itemIds", "()[I", item_ids as *mut c_void),
        method("mobSuperGoal", "(I)Z", mob_super_goal as *mut c_void),
        method("mobSuperWalk", "(I)F", mob_super_walk as *mut c_void),
        method("mobSuperInteract", "()Z", mob_super_interact as *mut c_void),
        method("mobSuperFinalizeSpawn", "()Z", mob_super_finalize_spawn as *mut c_void),
        method("mobMoveTo", "(DDDD)Z", mob_move_to as *mut c_void),
        method("mobStop", "()V", mob_stop as *mut c_void),
        method("mobNavDone", "()Z", mob_nav_done as *mut c_void),
        method("mobSpeed", "(D)V", mob_speed as *mut c_void),
        method("mobLookAt", "(DDD)V", mob_look_at as *mut c_void),
        method("mobJump", "()V", mob_jump as *mut c_void),
        method("mobHasTarget", "()Z", mob_has_target as *mut c_void),
        method("mobLight", "(III)I", mob_light as *mut c_void),
        method("mobSetPos", "(DDD)V", mob_set_pos as *mut c_void),
        method("mobMove", "(DDD)[D", mob_move as *mut c_void),
    ]
}

fn ints(env: &mut Env, a: &JIntArray) -> Result<Vec<i32>, String> {
    let mut v = vec![0; env.get_array_length(a).map_err(err)? as usize];
    env.get_int_array_region(a, 0, &mut v).map_err(err)?;
    Ok(v)
}

fn floats(env: &mut Env, a: &JFloatArray) -> Result<Vec<f32>, String> {
    let mut v = vec![0.0; env.get_array_length(a).map_err(err)? as usize];
    env.get_float_array_region(a, 0, &mut v).map_err(err)?;
    Ok(v)
}

fn double_vec(env: &mut Env, a: &JDoubleArray) -> Result<Vec<f64>, String> {
    let mut v = vec![0.0; env.get_array_length(a).map_err(err)? as usize];
    env.get_double_array_region(a, 0, &mut v).map_err(err)?;
    Ok(v)
}

#[allow(clippy::too_many_arguments)]
extern "system" fn register_mob<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    path: JString<'a>,
    category: JString<'a>,
    nums: JFloatArray<'a>,
    attr_names: JObjectArray<'a>,
    attr_values: JDoubleArray<'a>,
    goal_ints: JIntArray<'a>,
    goal_texts: JObjectArray<'a>,
    goal_nums: JDoubleArray<'a>,
    food: JObjectArray<'a>,
    sounds: JObjectArray<'a>,
    overrides: jint,
) -> jint {
    guard_or_minus(&mut env, |env| {
        register(MobDef {
            path: text(env, &path)?,
            category: text(env, &category)?,
            nums: floats(env, &nums)?,
            attr_names: if attr_names.is_null() { None } else { Some(strings(env, &attr_names).map_err(err)?) },
            attr_values: double_vec(env, &attr_values)?,
            goal_ints: ints(env, &goal_ints)?,
            goal_texts: strings(env, &goal_texts).map_err(err)?,
            goal_nums: double_vec(env, &goal_nums)?,
            food: strings(env, &food).map_err(err)?,
            sounds: strings(env, &sounds).map_err(err)?,
            overrides: overrides as u32,
        })
    })
}

/// 出错时抛 Java 异常、返回 -1。
fn guard_or_minus<'a>(env: &mut Env<'a>, f: impl FnOnce(&mut Env<'a>) -> Result<jint, String>) -> jint {
    crate::native::guard_or(env, -1, f)
}

extern "system" fn register_spawn_placement<'a>(mut env: Env<'a>, _: Class<'a>, mob: jint, placement: JString<'a>, heightmap: JString<'a>, operation: jint) {
    guard(&mut env, |env| {
        let (p, h) = (text(env, &placement)?, text(env, &heightmap)?);
        spawn_placement(usize::try_from(mob).map_err(|_| format!("生物下标 {mob} 不对"))?, &p, &h, operation)
    })
}

extern "system" fn item_ids<'a>(mut env: Env<'a>, _: Class<'a>) -> JIntArray<'a> {
    crate::native::guard_obj(&mut env, |env| {
        let ids: Vec<i32> = world::blocks::reg().items.iter().map(|i| i.id as i32).collect();
        crate::native::int_array(env, &ids)
    })
}

extern "system" fn mob_super_goal<'a>(mut env: Env<'a>, _: Class<'a>, m: jint) -> jboolean {
    guard(&mut env, |_| {
        let r = with_goal(|ctx, inner| {
            let inner = inner?;
            Some(match m as u8 {
                CAN_USE => inner.can_use(ctx),
                CAN_CONTINUE => inner.can_continue_to_use(ctx),
                START => {
                    inner.start(ctx);
                    false
                }
                STOP => {
                    inner.stop(ctx);
                    false
                }
                TICK => {
                    inner.tick(ctx);
                    false
                }
                INTERRUPTABLE => inner.is_interruptable(),
                _ => inner.requires_update_every_tick(),
            })
        });
        Ok(r.flatten().unwrap_or(false) as jboolean)
    })
}

/// 这一群已经放了几只（`AgeableMobGroupData`），桥的生物共用的那一份。
struct Herd(u32);

/// `AgeableMob.finalizeSpawn` 自己的那一半：不是一群里第一只的，5% 是小的。
extern "system" fn mob_super_finalize_spawn<'a>(mut env: Env<'a>, _: Class<'a>) -> jboolean {
    guard(&mut env, |_| {
        let Some(Frame::Finish(s)) = top() else { return Ok(false as jboolean) };
        // SAFETY：同 with_goal
        let s = unsafe { &mut *s.cast::<SpawnFinish>() };
        let before = match s.group.get_or_insert_with(|| Box::new(Herd(0))).downcast_mut::<Herd>() {
            Some(h) => {
                h.0 = h.0.saturating_add(1);
                h.0 - 1
            }
            None => 0,
        };
        if before > 0 && s.random_float() <= 0.05 {
            s.mob_mut().age = -24000;
        }
        Ok(s.mob_mut().baby() as jboolean)
    })
}

/// `super.mobInteract`：引擎的喂食那一半，返回用没用掉。
extern "system" fn mob_super_interact<'a>(mut env: Env<'a>, _: Class<'a>) -> jboolean {
    guard(&mut env, |_| {
        let Some(Frame::Interact(t)) = top() else { return Ok(0) };
        // SAFETY：同 with_goal
        let t = unsafe { &mut *t.cast::<Touched>() };
        let u = t.i.super_mob_interact();
        if matches!(u, Used::Pass) {
            return Ok(0);
        }
        // 喂食之前模组已经用掉手里的一个，引擎只是坐下、骑上的，那一个照样算
        if !matches!(u, Used::Done) {
            t.used = u;
        }
        t.fed = true;
        Ok(1)
    })
}

extern "system" fn mob_super_walk<'a>(mut env: Env<'a>, _: Class<'a>, kind: jint) -> jfloat {
    guard(&mut env, |_| {
        Ok(match top() {
            // SAFETY：同 with_goal
            Some(Frame::Walk(w)) => {
                let w = unsafe { &*w };
                if kind == 1 { w.monster() } else { w.animal() }
            }
            _ => 0.0,
        })
    })
}

extern "system" fn mob_move_to<'a>(mut env: Env<'a>, _: Class<'a>, x: jdouble, y: jdouble, z: jdouble, speed: jdouble) -> jboolean {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.move_to(DVec3::new(x, y, z), speed)).unwrap_or(false) as jboolean))
}

extern "system" fn mob_stop<'a>(mut env: Env<'a>, _: Class<'a>) {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.stop_navigation()).unwrap_or(())))
}

extern "system" fn mob_nav_done<'a>(mut env: Env<'a>, _: Class<'a>) -> jboolean {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.navigation_done()).unwrap_or(true) as jboolean))
}

extern "system" fn mob_speed<'a>(mut env: Env<'a>, _: Class<'a>, speed: jdouble) {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.set_speed(speed)).unwrap_or(())))
}

extern "system" fn mob_look_at<'a>(mut env: Env<'a>, _: Class<'a>, x: jdouble, y: jdouble, z: jdouble) {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.look_at(DVec3::new(x, y, z))).unwrap_or(())))
}

extern "system" fn mob_jump<'a>(mut env: Env<'a>, _: Class<'a>) {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.jump()).unwrap_or(())))
}

extern "system" fn mob_has_target<'a>(mut env: Env<'a>, _: Class<'a>) -> jboolean {
    guard(&mut env, |_| Ok(with_goal(|c, _| c.target().is_some()).unwrap_or(false) as jboolean))
}

extern "system" fn mob_light<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> jint {
    guard(&mut env, |_| {
        let p = IVec3::new(x, y, z);
        let [sky, block] = match top() {
            // SAFETY：同 with_goal
            Some(Frame::Walk(w)) => unsafe { &*w }.light(p),
            // 生成位置规则只给得出两种光里大的那个，当方块光交过去（skyDarkening 是 0 时结果一样）
            Some(Frame::Spawn(s)) => [0, unsafe { &*s }.light_at(p)],
            // Goal 的上下文里读不到亮度（debt.md）
            _ => [0, 0],
        };
        Ok(sky as jint * 16 + block as jint)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 空白的一项挡住外面那只正在回调的生物；弹掉以后又是它。
    #[test]
    fn blank_frame_hides_the_outer_mob() {
        assert!(!active());
        // 只看栈，不用这个指针
        let _out = enter(Frame::Goal(std::ptr::null_mut(), None));
        assert!(active());
        {
            let _in = enter(Frame::Blank);
            assert!(!active());
            assert_eq!(block(IVec3::ZERO), None);
        }
        assert!(active());
    }

    /// 生物的回调里引出事件、方块的回调：外面那只生物也挡住，返回以后又是它。
    #[test]
    fn other_callbacks_hide_the_outer_mob() {
        let _out = enter(Frame::Goal(std::ptr::null_mut(), None));
        {
            let _in = context::enter(context::Frame::View(std::ptr::null()));
            assert!(context::active() && !active());
            assert_eq!(block(IVec3::ZERO), None);
            assert!(random_float().is_none());
        }
        assert!(active());
    }
}
