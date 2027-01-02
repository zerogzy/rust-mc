//! 引擎的事件交给走桥模组的监听（compat-bridge-2 design.md D2）。只订阅模组真的在听的，没人听的不进 JVM。

use crate::context::{self, EventWorld, Frame, LAST_TICK};
use crate::{people, vm};
use glam::IVec3;
use jni::objects::{GlobalRef, JClass, JIntArray, JObject, JValue};
use sim::hooks::{
    Actor, AttackEntity, BlockDrops, BreakBlock, BreakSpeed, Ctx, DeathSource, EntityInteract, ItemEntityPickupPost, ItemEntityPickupPre, ItemToss, LeftClickBlock, LevelLoad, LevelSave,
    LevelUnload, Living, LivingDamagePost, LivingDamagePre, LivingDeath, LivingIncomingDamage, PlaceBlock, PlayerClone, PlayerTick, Prio, Registrar, TriState, UseItem, UseItemOn,
};
use sim::item::Stack;
use sim::mob::Mob;
use sim::vitals::Cause;
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use world::BlockId;

/// 事件的编号，和 `rmc.bridge.Events` 一一对应。每刻的在 [`crate::ticks`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Kind {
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
    Incoming,
    DamagePre,
}

const KINDS: [Kind; 20] = [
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
    Kind::Incoming,
    Kind::DamagePre,
];

/// `EventPriority` 的先后。
const PRIOS: [Prio; 5] = [Prio::First, Prio::Early, Prio::Normal, Prio::Late, Prio::Last];

/// 不管有没有监听都要的：记刻数、记住要换玩家对象（D6），世界开了、关了时告诉 Java 服务端线程是哪条。除了最后这一件都只在 Rust
/// 这边，不进 JVM；第一个走桥的模组登记一次。
fn bookkeeping(r: &mut Registrar) {
    r.riders(people::Bridge);
    r.tasks(crate::task::Queue);
    r.on::<LevelLoad>(Prio::First, |ev, _| {
        if ev.level.dimension != world::dimension::overworld() || people::following() {
            return;
        }
        LAST_TICK.store(ev.level.time, Ordering::Relaxed);
        people::new_world();
        crate::seat::clear();
        if people::ticks_world() {
            crate::ticks::new_world();
            // 以后走刻的就是这条线程：`MinecraftServer.getRunningThread()`
            tell_threads("serverHere");
        }
    });
    crate::ticks::listen(r);
    crate::seat::listen(r);
    r.on::<PlayerTick>(Prio::First, |ev, _| people::tick(ev.tick));
    r.on::<PlayerClone>(Prio::First, |ev, _| {
        if !people::following() {
            people::replace_later(ev.original_pos);
        }
    });
}

/// 调 `Threads` 里没有参数的 `what`：服务端线程开了、关了世界。
fn tell_threads(what: &str) {
    let Some(vm) = vm::get() else { return };
    let told = vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Threads")?;
        env.call_static_method(&c, what, "()V", &[])?.v()
    });
    if let Err(e) = told {
        world::log::error(format!("兼容桥记不下服务端线程（{what}）：{e}"));
    }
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
            let _held = people::sync(vm)?;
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

/// 受伤的是谁：编号（玩家 -1）、生物的样子（玩家的空着）、伤害来源（生物的后面接种类）。
fn victim(who: Living, source: Cause) -> (i32, Vec<f64>, String) {
    match who {
        Living::Player(_) => (-1, vec![0.0; 4], source.id().to_string()),
        Living::Mob(m) => (m.id as i32, mob_nums(m), format!("{} {}", source.id(), m.kind.spec().name)),
    }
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
            let base = usize::try_from(c[0]).ok().and_then(|i| old.get(i)).cloned().filter(|s| s.id as i32 == c[1]);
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
        // 挖掉、掉落、放下这三个 NeoForge 只在服务端触发
        Kind::Break => r.on::<BreakBlock>(prio, move |ev, ctx| {
            if !people::client_side() {
                ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints(at(ev.pos, ev.state)));
            }
        }),
        Kind::Drops => r.on::<BlockDrops>(prio, move |ev, ctx| {
            if people::client_side() {
                return;
            }
            let mut ints = at(ev.pos, ev.state);
            ints.push(ev.actor.is_some() as i32);
            ints.extend(ev.drops.iter().flat_map(stack));
            let Some(v) = s.fire(ctx, ev.actor, Args::ints(ints)) else { return };
            // 引擎的这个事件不能取消；取消就是什么都不掉
            if v[0] != 0 {
                ev.xp = 0;
            }
            ev.drops = if v[0] != 0 { Vec::new() } else { drops(&ev.drops, &v[1..]) };
        }),
        Kind::Place => r.on::<PlaceBlock>(prio, move |ev, ctx| {
            if !people::client_side() {
                ev.cancel |= s.cancels(ctx, Some(ev.actor), Args::ints(at(ev.pos, ev.state)));
            }
        }),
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
            // 后面接实际扣的、原来的
            let (id, mut nums, text) = victim(ev.entity, ev.source);
            nums.extend([ev.new_damage as f64, ev.original_damage as f64]);
            s.fire(ctx, ev.entity.player(), Args { ints: vec![id], nums, text: &text });
        }),
        Kind::Incoming => r.on::<LivingIncomingDamage>(prio, move |ev, ctx| {
            let (id, mut nums, text) = victim(ev.entity, ev.source);
            nums.extend([ev.amount as f64, ev.original_amount as f64]);
            let Some(v) = s.fire(ctx, ev.entity.player(), Args { ints: vec![id, ev.invulnerability_ticks.max(0)], nums, text: &text }) else { return };
            ev.cancel |= v[0] != 0;
            ev.amount = f32::from_bits(v[1] as u32);
            ev.invulnerability_ticks = v[2];
        }),
        Kind::DamagePre => r.on::<LivingDamagePre>(prio, move |ev, ctx| {
            let (id, mut nums, text) = victim(ev.entity, ev.source);
            nums.extend([ev.new_damage as f64, ev.original_damage as f64]);
            let Some(v) = s.fire(ctx, ev.entity.player(), Args { ints: vec![id], nums, text: &text }) else { return };
            ev.new_damage = f32::from_bits(v[1] as u32);
        }),
        Kind::Death => r.on::<LivingDeath>(prio, move |ev, ctx| {
            let out = match (ev.entity, ev.source) {
                (Living::Player(a), source) => {
                    let text = if let DeathSource::Damage(c) = source { c.id() } else { "generic" };
                    s.fire(ctx, Some(a), Args { ints: vec![-1, 0], nums: Vec::new(), text })
                }
                (Living::Mob(m), source) => {
                    let by_player = matches!(source, DeathSource::Mob { by_player: true });
                    s.fire(ctx, None, Args { ints: vec![m.id as i32, by_player as i32], nums: mob_nums(m), text: m.kind.spec().name })
                }
            };
            let Some(v) = out else { return };
            ev.cancel |= v[0] != 0;
            // 没给血量的是 NaN；给了 0 的照样死
            let health = f32::from_bits(v[1] as u32);
            if health > 0.0 {
                ev.set_health = Some(health);
            }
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
        Kind::Load => r.on::<LevelLoad>(prio, move |ev, ctx| {
            if ev.level.dimension == world::dimension::overworld() {
                s.fire(ctx, None, Args::default());
            }
        }),
        Kind::Save => r.on::<LevelSave>(prio, move |ev, ctx| {
            if ev.level.dimension == world::dimension::overworld() {
                s.fire(ctx, None, Args::default());
            }
        }),
        Kind::Unload => r.on::<LevelUnload>(prio, move |ev, ctx| {
            if ev.level.dimension == world::dimension::overworld() {
                s.fire(ctx, None, Args::default());
            }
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
        let named = Stack::new(3, 2).with_title(sim::item::Name::new("老伙计"));
        let out = drops(&[named.clone(), Stack::new(4, 1)], &[0, 3, 5, 0, -1, 9, 1, 2]);
        assert_eq!(out, [Stack { count: 5, ..named }, Stack { damage: 2, ..Stack::new(9, 1) }]);
    }
}
