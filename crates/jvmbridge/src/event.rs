//! 引擎的事件交给走桥模组的监听（compat-bridge-2 design.md D2）。只订阅模组真的在听的，没人听的不进 JVM。

use crate::context::{self, EventWorld, Frame, LAST_TICK};
use crate::vm;
use glam::{DVec3, IVec3};
use jni::objects::{GlobalRef, JClass, JIntArray, JObject, JValue};
use sim::hooks::{
    Actor, AttackEntity, BlockDrops, BreakBlock, BreakSpeed, Ctx, DeathSource, EntityInteract, ItemEntityPickupPost, ItemEntityPickupPre, ItemToss, LeftClickBlock, LevelLoad, LevelSave,
    LevelUnload, Living, LivingDamagePost, LivingDeath, PlaceBlock, PlayerClone, PlayerTick, Prio, Registrar, TriState, UseItem, UseItemOn,
};
use sim::item::Stack;
use sim::mob::Mob;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use world::BlockId;

/// 事件的编号，和 `rmc.bridge.Events` 一一对应。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Kind {
    Tick,
    Break,
    Drops,
    Place,
    LeftBlock,
    RightBlock,
    RightItem,
    Interact,
    Attack,
    Speed,
    Clone,
    Damage,
    Death,
    PickPre,
    PickPost,
    Toss,
    Load,
    Save,
    Unload,
}

const KINDS: [Kind; 19] = [
    Kind::Tick,
    Kind::Break,
    Kind::Drops,
    Kind::Place,
    Kind::LeftBlock,
    Kind::RightBlock,
    Kind::RightItem,
    Kind::Interact,
    Kind::Attack,
    Kind::Speed,
    Kind::Clone,
    Kind::Damage,
    Kind::Death,
    Kind::PickPre,
    Kind::PickPost,
    Kind::Toss,
    Kind::Load,
    Kind::Save,
    Kind::Unload,
];

/// `EventPriority` 的先后。
const PRIOS: [Prio; 5] = [Prio::First, Prio::Early, Prio::Normal, Prio::Late, Prio::Last];

// ---------------- 玩家换对象（D6） ----------------

/// 重生、进世界以后还没换的玩家对象：旧玩家停在哪。下一次进 JVM 之前换，没有回调就不为它进 JVM。
static REPLACE: Mutex<Option<DVec3>> = Mutex::new(None);

fn replace_later(at: DVec3) {
    *REPLACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
}

/// 换了世界，Java 那边上一个世界的方块实体、菜单、实体还没清（compat-bridge-3 design.md D3）。
static NEW_WORLD: AtomicBool = AtomicBool::new(false);

/// 每次回调 Java 之前调。
pub fn sync_player(vm: &vm::Vm) -> Result<(), String> {
    if NEW_WORLD.swap(false, Ordering::Relaxed) {
        vm.run(|env| {
            let c = vm.class(env, "rmc.bridge.Callbacks")?;
            env.call_static_method(&c, "newWorld", "()V", &[])?;
            Ok(())
        })?;
    }
    let Some(p) = REPLACE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return Ok(()) };
    vm.run(|env| {
        let c = vm.class(env, "net.minecraft.world.entity.player.Player")?;
        env.call_static_method(&c, "rmcReplace", "(DDD)V", &[JValue::Double(p.x), JValue::Double(p.y), JValue::Double(p.z)])?;
        Ok(())
    })
}

/// 不管有没有监听都要的：记刻数、记住要换玩家对象。只在 Rust 这边，不进 JVM；第一个走桥的模组登记一次。
fn bookkeeping(r: &mut Registrar) {
    r.on::<LevelLoad>(Prio::First, |ev, _| {
        LAST_TICK.store(ev.level.time, Ordering::Relaxed);
        replace_later(DVec3::ZERO);
        NEW_WORLD.store(true, Ordering::Relaxed);
        crate::seat::clear();
    });
    crate::seat::listen(r);
    r.on::<PlayerTick>(Prio::First, |ev, _| LAST_TICK.store(ev.tick, Ordering::Relaxed));
    r.on::<PlayerClone>(Prio::First, |ev, _| replace_later(ev.original_pos));
}

// ---------------- 进 JVM ----------------

/// 一次触发要给 Java 的东西。
#[derive(Default)]
struct Args<'s> {
    ints: Vec<i32>,
    /// 朝向后面接着的数。
    nums: Vec<f64>,
    text: &'s str,
}

impl Args<'static> {
    fn ints(v: impl Into<Vec<i32>>) -> Self {
        Self { ints: v.into(), ..Default::default() }
    }
}

/// 一个模组的一档监听。
#[derive(Clone)]
struct Sub {
    id: &'static str,
    /// 模组 id 的 Java 字符串。
    name: Arc<GlobalRef>,
    kind: Kind,
    prio: i32,
}

fn class(vm: &vm::Vm) -> Result<&'static GlobalRef, String> {
    static C: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(c) = C.get() {
        return Ok(c);
    }
    let c = vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Events")?;
        env.new_global_ref(&c)
    })?;
    Ok(C.get_or_init(|| c))
}

impl Sub {
    fn enter<R>(&self, ctx: &mut Ctx, actor: Option<&Actor>, f: impl FnOnce(&mut jni::JNIEnv, &JClass, [f32; 2]) -> jni::errors::Result<R>) -> Option<R> {
        let look = actor.map_or([0.0; 2], |a| [a.player.y_rot, a.player.x_rot]);
        let mut w = EventWorld::new(ctx, actor);
        let r = vm::get().ok_or("JVM 没有启动".to_string()).and_then(|vm| {
            let c = class(vm)?;
            sync_player(vm)?;
            crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
            let _in = context::enter(Frame::event(&mut w));
            // SAFETY：这个全局引用就是一个类，一直有效
            vm.run(|env| f(env, &unsafe { JClass::from_raw(c.as_obj().as_raw()) }, look))
        });
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                // 监听自己的异常 Java 那边已经接住，到这里的是桥的问题
                static SAID: Mutex<Option<HashSet<(&str, i32)>>> = Mutex::new(None);
                if SAID.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert((self.id, self.kind as i32)) {
                    world::log::error(format!("兼容桥：给模组 {} 触发事件 {:?} 出错（以后不再写）：{e}", self.id, self.kind));
                }
                None
            }
        }
    }

    /// 触发一次；返回 Java 给的数（第一个是取消没取消），出错时是 None，事件照没人听处理。
    fn fire(&self, ctx: &mut Ctx, actor: Option<&Actor>, a: Args) -> Option<Vec<i32>> {
        self.enter(ctx, actor, |env, c, look| {
            let ints = env.new_int_array(a.ints.len() as i32)?;
            env.set_int_array_region(&ints, 0, &a.ints)?;
            let mut nums = vec![look[0] as f64, look[1] as f64];
            nums.extend(&a.nums);
            let doubles = env.new_double_array(nums.len() as i32)?;
            env.set_double_array_region(&doubles, 0, &nums)?;
            let text = env.new_string(a.text)?;
            let args = [JValue::Object(self.name.as_obj()), JValue::Int(self.kind as i32), JValue::Int(self.prio), JValue::Object(&ints), JValue::Object(&doubles), JValue::Object(&text)];
            let out: JIntArray = env.call_static_method(c, "event", "(Ljava/lang/String;II[I[DLjava/lang/String;)[I", &args)?.l()?.into();
            let mut v = vec![0; env.get_array_length(&out)? as usize];
            env.get_int_array_region(&out, 0, &mut v)?;
            Ok(v)
        })
    }

    /// 触发一次，只要知道取消没取消。
    fn cancels(&self, ctx: &mut Ctx, actor: Option<&Actor>, a: Args) -> bool {
        self.fire(ctx, actor, a).is_some_and(|v| v[0] != 0)
    }

    fn tick(&self, ctx: &mut Ctx, actor: &Actor, tick: u64) {
        self.enter(ctx, Some(actor), |env, c, look| {
            env.call_static_method(c, "tick", "(Ljava/lang/String;IFF)V", &[JValue::Object(self.name.as_obj()), JValue::Int(tick as i32), JValue::Float(look[0]), JValue::Float(look[1])])?;
            Ok(())
        });
    }
}

// ---------------- 引擎的事件 → 数字 ----------------

fn at(p: IVec3, state: BlockId) -> Vec<i32> {
    vec![p.x, p.y, p.z, state as i32]
}

fn stack(s: &Stack) -> [i32; 3] {
    [s.id as i32, s.count as i32, s.damage as i32]
}

fn mob_nums(m: &Mob) -> Vec<f64> {
    vec![m.pos.x, m.pos.y, m.pos.z, m.health as f64]
}

/// 法向 → `Direction` 的编号。
fn face(n: IVec3) -> i32 {
    match n.to_array() {
        [0, -1, 0] => 0,
        [0, 0, -1] => 2,
        [0, 0, 1] => 3,
        [-1, 0, 0] => 4,
        [1, 0, 0] => 5,
        _ => 1,
    }
}

/// Java 给回来的掉落表：每四个数一叠，原来就在表里的保留它带的别的东西（名字、内容）。
fn drops(old: &[Stack], v: &[i32]) -> Vec<Stack> {
    v.chunks_exact(4)
        .filter(|c| (1..=255).contains(&c[2]) && c[1] >= 0)
        .map(|c| {
            let base = usize::try_from(c[0]).ok().and_then(|i| old.get(i)).copied().filter(|s| s.id as i32 == c[1]);
            let base = base.unwrap_or_else(|| Stack::new(c[1] as BlockId, 1));
            Stack { count: c[2] as u8, damage: c[3].clamp(0, u16::MAX as i32) as u16, ..base }
        })
        .collect()
}

/// 问 Java 这个模组在听什么，照着订阅。在 [`crate::register::init`] 里、内容注册完以后调。
pub fn subscribe(r: &mut Registrar, id: &'static str, first: bool) -> Result<(), String> {
    if first {
        bookkeeping(r);
    }
    let vm = vm::get().ok_or("JVM 没有启动")?;
    let (name, keys) = vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Events")?;
        let s: JObject = env.new_string(id)?.into();
        let a: JIntArray = env.call_static_method(&c, "wanted", "(Ljava/lang/String;)[I", &[JValue::Object(&s)])?.l()?.into();
        let mut v = vec![0; env.get_array_length(&a)? as usize];
        env.get_int_array_region(&a, 0, &mut v)?;
        Ok((env.new_global_ref(&s)?, v))
    })?;
    let name = Arc::new(name);
    for k in keys {
        let (kind, prio) = (KINDS[k as usize / 8], k % 8);
        listen(r, Sub { id, name: name.clone(), kind, prio }, PRIOS[prio as usize]);
    }
    Ok(())
}

fn listen(r: &mut Registrar, s: Sub, prio: Prio) {
    match s.kind {
        Kind::Tick => r.on::<PlayerTick>(prio, move |ev, ctx| s.tick(ctx, ev.actor, ev.tick)),
        Kind::Break => r.on::<BreakBlock>(prio, move |ev, ctx| ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints(at(ev.pos, ev.state)))),
        Kind::Drops => r.on::<BlockDrops>(prio, move |ev, ctx| {
            let mut ints = at(ev.pos, ev.state);
            ints.push(ev.actor.is_some() as i32);
            ints.extend(ev.drops.iter().flat_map(stack));
            let Some(v) = s.fire(ctx, ev.actor, Args::ints(ints)) else { return };
            // 引擎的这个事件不能取消；取消就是什么都不掉
            ev.drops = if v[0] != 0 { Vec::new() } else { drops(&ev.drops, &v[1..]) };
        }),
        Kind::Place => r.on::<PlaceBlock>(prio, move |ev, ctx| ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints(at(ev.pos, ev.state)))),
        Kind::LeftBlock => r.on::<LeftClickBlock>(prio, move |ev, ctx| ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints(at(ev.pos, ev.state)))),
        Kind::RightBlock => r.on::<UseItemOn>(prio, move |ev, ctx| {
            let a = Args { ints: vec![ev.pos.x, ev.pos.y, ev.pos.z, face(ev.face), ev.inside as i32], nums: ev.point.to_array().to_vec(), text: "" };
            ev.cancel |= s.cancels(ctx, Some(ev.actor), a);
        }),
        Kind::RightItem => r.on::<UseItem>(prio, move |ev, ctx| ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints([ev.off as i32]))),
        Kind::Interact => r.on::<EntityInteract>(prio, move |ev, ctx| {
            ev.cancel |= s.cancels(ctx, Some(ev.actor), Args { ints: vec![ev.target.id as i32], nums: mob_nums(ev.target), text: ev.target.kind.spec().name });
        }),
        Kind::Attack => r.on::<AttackEntity>(prio, move |ev, ctx| {
            ev.cancel |= s.cancels(ctx, Some(ev.actor), Args { ints: vec![ev.target.id as i32], nums: mob_nums(ev.target), text: ev.target.kind.spec().name });
        }),
        Kind::Speed => r.on::<BreakSpeed>(prio, move |ev, ctx| {
            let mut ints = at(ev.pos, ev.state);
            ints.extend([ev.original_speed.to_bits() as i32, ev.new_speed.to_bits() as i32]);
            let Some(v) = s.fire(ctx, Some(ev.actor), Args::ints(ints)) else { return };
            ev.cancel |= v[0] != 0;
            ev.new_speed = f32::from_bits(v[1] as u32);
        }),
        Kind::Clone => r.on::<PlayerClone>(prio, move |ev, ctx| {
            s.fire(ctx, Some(ev.actor), Args::ints([ev.was_death as i32]));
        }),
        Kind::Damage => r.on::<LivingDamagePost>(prio, move |ev, ctx| {
            // 生物的样子（玩家的空着）、实际扣的、原来的；文字是伤害来源，生物的后面接种类
            let (id, mut nums, text) = match ev.entity {
                Living::Player(_) => (-1, vec![0.0; 4], ev.source.id().to_string()),
                Living::Mob(m) => (m.id as i32, mob_nums(m), format!("{} {}", ev.source.id(), m.kind.spec().name)),
            };
            nums.extend([ev.new_damage as f64, ev.original_damage as f64]);
            s.fire(ctx, ev.entity.player(), Args { ints: vec![id], nums, text: &text });
        }),
        Kind::Death => r.on::<LivingDeath>(prio, move |ev, ctx| {
            match (ev.entity, ev.source) {
                (Living::Player(a), source) => {
                    let text = if let DeathSource::Damage(c) = source { c.id() } else { "generic" };
                    s.fire(ctx, Some(a), Args { ints: vec![-1, 0], nums: Vec::new(), text });
                }
                (Living::Mob(m), source) => {
                    let by_player = matches!(source, DeathSource::Mob { by_player: true });
                    s.fire(ctx, None, Args { ints: vec![m.id as i32, by_player as i32], nums: mob_nums(m), text: m.kind.spec().name });
                }
            };
        }),
        Kind::PickPre => r.on::<ItemEntityPickupPre>(prio, move |ev, ctx| {
            const STATES: [TriState; 3] = [TriState::True, TriState::False, TriState::Default];
            let mut ints = stack(&ev.stack).to_vec();
            ints.push(STATES.iter().position(|&t| t == ev.can_pickup).unwrap_or(2) as i32);
            let Some(v) = s.fire(ctx, Some(ev.actor), Args::ints(ints)) else { return };
            ev.can_pickup = STATES[v[1] as usize];
        }),
        Kind::PickPost => r.on::<ItemEntityPickupPost>(prio, move |ev, ctx| {
            s.fire(ctx, Some(ev.actor), Args::ints([stack(&ev.original_stack), stack(&ev.current_stack)].concat()));
        }),
        Kind::Toss => r.on::<ItemToss>(prio, move |ev, ctx| ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints(stack(&ev.stack)))),
        Kind::Load => r.on::<LevelLoad>(prio, move |_, ctx| {
            s.fire(ctx, None, Args::default());
        }),
        Kind::Save => r.on::<LevelSave>(prio, move |_, ctx| {
            s.fire(ctx, None, Args::default());
        }),
        Kind::Unload => r.on::<LevelUnload>(prio, move |_, ctx| {
            s.fire(ctx, None, Args::default());
        }),
    }
}

/// 启动阶段的事件（D4），配置读完以后对全部走桥的模组做一次。
pub fn lifecycle() -> Result<(), String> {
    let vm = vm::get().ok_or("JVM 没有启动")?;
    vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.ModLoading")?;
        env.call_static_method(&c, "lifecycle", "()V", &[])?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_match_their_numbers() {
        for (i, k) in KINDS.iter().enumerate() {
            assert_eq!(*k as usize, i);
        }
    }

    /// 面的编号和方块回调用的那张表一致（那张表按引擎的方向编号）。
    #[test]
    fn faces_match_the_block_callbacks() {
        // 引擎的方向编号：E W UP DOWN S N
        let dirs = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
        assert_eq!(dirs.map(face), crate::block::TO_JAVA);
    }

    /// 掉落表：没动的一叠保留名字，改数量、加新的、去掉的都照 Java 给的。
    #[test]
    fn drops_keep_what_java_does_not_know() {
        let named = Stack { title: 7, ..Stack::new(3, 2) };
        let out = drops(&[named, Stack::new(4, 1)], &[0, 3, 5, 0, -1, 9, 1, 2]);
        assert_eq!(out, [Stack { count: 5, ..named }, Stack { damage: 2, ..Stack::new(9, 1) }]);
    }
}
