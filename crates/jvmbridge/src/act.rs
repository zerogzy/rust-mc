//! Java 对玩家、生物和世界做的事变成引擎的命令（compat-bridge-2 design.md D8），和 `super` 转回引擎的物品行为（D7）。
//! 本地方法都在 `rmc.bridge.Native`，签名和那边一一对应。

use crate::block::code;
use crate::context::{self, World};
use crate::native::{Class, Env, err, guard, guard_obj, guard_or, item, read_only, text};
use crate::people;
use crate::vm::method;
use glam::{DVec3, IVec3};
use jni::NativeMethod;
use jni::objects::{JDoubleArray, JIntArray, JObject, JString};
use jni::sys::{jboolean, jdouble, jfloat, jint};
use sim::effect::MobEffectInstance;
use sim::hooks::{Cmd, ExplosionInteraction};
use sim::item::Stack;
use sim::vitals::Effect;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Mutex;
use world::{BlockId, Identifier};

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("addEffect", "(ILjava/lang/String;IIZZ)Z", add_effect as *mut c_void),
        method("removeEffect", "(ILjava/lang/String;)Z", remove_effect as *mut c_void),
        method("clearEffects", "(I)Z", clear_effects as *mut c_void),
        method("effect", "(ILjava/lang/String;)[I", effect_of as *mut c_void),
        method("fire", "(II)V", fire as *mut c_void),
        method("freeze", "(II)V", freeze as *mut c_void),
        method("damage", "(IF)V", damage as *mut c_void),
        method("message", "(ILjava/lang/String;)V", message as *mut c_void),
        method("explode", "(DDDFI)V", explode as *mut c_void),
        method("particles", "(Ljava/lang/String;IDDDIDDDD)V", particles as *mut c_void),
        method("spawnMob", "(Ljava/lang/String;III)V", spawn_mob as *mut c_void),
        method("removeMob", "(I)V", remove_mob as *mut c_void),
        method("playerNums", "(I)[D", player_nums as *mut c_void),
        method("superFinish", "()Z", super_finish as *mut c_void),
        method("superUseItem", "()I", super_use_item as *mut c_void),
        method("transformHeld", "(III)V", transform_held as *mut c_void),
    ]
}

/// 交一条命令；只读的回调里不做、写一次警告。返回交没交出去。
fn send(what: &str, c: Cmd) -> Result<bool, String> {
    context::with(|mut w| {
        let ok = w.cmd(c);
        if !ok {
            read_only(what);
        }
        Ok(ok)
    })
}

/// 同 [`send`]，对玩家 `who` 做。
fn send_to(who: jint, what: &str, c: Cmd) -> Result<bool, String> {
    context::with(|mut w| {
        let ok = w.cmd_to(who as u32, c);
        if !ok {
            read_only(what);
        }
        Ok(ok)
    })
}

/// 效果的完整 id → 引擎的效果。引擎里原版效果用短名。没有的写一次警告。
fn effect(id: &str) -> Option<Effect> {
    let e = Effect::parse(id.strip_prefix("minecraft:").unwrap_or(id));
    if e.is_none() {
        static SAID: Mutex<Option<HashSet<String>>> = Mutex::new(None);
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.get_or_insert_default().insert(id.to_string()) {
            world::log::warn(format!("兼容桥：引擎里没有效果 {id}，加不上（以后不再写）"));
        }
    }
    e
}

/// `target`：负数是玩家，别的是生物，都是实体编号。
extern "system" fn add_effect<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    target: jint,
    id: JString<'a>,
    duration: jint,
    amplifier: jint,
    visible: jboolean,
    icon: jboolean,
) -> jboolean {
    guard(&mut env, |env| {
        let Some(e) = effect(&text(env, &id)?) else { return Ok(0) };
        // MobEffectInstance 的构造函数把等级夹在 0..255
        let i = MobEffectInstance::new(e, duration, amplifier.clamp(0, 255) as u8).visible(visible != 0).show_icon(icon != 0);
        let sent = if target < 0 { send_to(target, "addEffect", Cmd::AddEffect(i)) } else { send("addEffect", Cmd::AddMobEffect { mob: target as u32, effect: i }) };
        Ok(sent? as jboolean)
    })
}

extern "system" fn remove_effect<'a>(mut env: Env<'a>, _: Class<'a>, target: jint, id: JString<'a>) -> jboolean {
    guard(&mut env, |env| {
        let Some(e) = effect(&text(env, &id)?) else { return Ok(0) };
        let sent = if target < 0 { send_to(target, "removeEffect", Cmd::RemoveEffect(e)) } else { send("removeEffect", Cmd::RemoveMobEffect { mob: target as u32, effect: e }) };
        Ok(sent? as jboolean)
    })
}

/// 玩家 `who` 身上的效果：(效果, 剩几刻, 等级)。
fn effects(who: jint) -> Result<Vec<(Effect, i32, u8)>, String> {
    Ok(people::look(who as u32, |w| w.player().map(|p| p.vitals.effects.clone()), |s| s.effects.clone())?.unwrap_or_default())
}

/// `LivingEntity.removeAllEffects`：玩家身上每种效果各交一条去掉的命令。
extern "system" fn clear_effects<'a>(mut env: Env<'a>, _: Class<'a>, who: jint) -> jboolean {
    guard(&mut env, |_| {
        let all = effects(who)?;
        for e in &all {
            send_to(who, "removeAllEffects", Cmd::RemoveEffect(e.0))?;
        }
        Ok(!all.is_empty() as jboolean)
    })
}

/// 玩家身上这种效果的 [剩几刻, 等级]，没有是 null。
extern "system" fn effect_of<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, id: JString<'a>) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let Some(e) = effect(&text(env, &id)?) else { return Ok(JObject::null().into()) };
        let found = effects(who)?.iter().find(|x| x.0 == e).map(|x| [x.1, x.2 as i32]);
        let Some(v) = found else { return Ok(JObject::null().into()) };
        let a = env.new_int_array(2).map_err(err)?;
        env.set_int_array_region(&a, 0, &v).map_err(err)?;
        Ok(a)
    })
}

extern "system" fn fire<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, seconds: jint) {
    guard(&mut env, |_| send_to(who, "igniteForSeconds", Cmd::Fire(seconds)).map(drop))
}

extern "system" fn freeze<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, ticks: jint) {
    guard(&mut env, |_| send_to(who, "setTicksFrozen", Cmd::Freeze(ticks)).map(drop))
}

extern "system" fn damage<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, amount: jfloat) {
    guard(&mut env, |_| send_to(who, "hurt", Cmd::Damage(amount)).map(drop))
}

extern "system" fn message<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, s: JString<'a>) {
    guard(&mut env, |env| {
        let s = text(env, &s)?;
        send_to(who, "sendSystemMessage", Cmd::Message(s)).map(drop)
    })
}

/// `kind`：`Level.ExplosionInteraction` 的序号（NONE、BLOCK、MOB、TNT、TRIGGER）。
extern "system" fn explode<'a>(mut env: Env<'a>, _: Class<'a>, x: jdouble, y: jdouble, z: jdouble, power: jfloat, kind: jint) {
    guard(&mut env, |_| {
        use ExplosionInteraction::*;
        let interaction = *[None, Block, Mob, Tnt, Trigger].get(kind as usize).ok_or_else(|| format!("没有第 {kind} 种爆炸"))?;
        send("explode", Cmd::Explode { pos: DVec3::new(x, y, z), power, interaction }).map(drop)
    })
}

/// 照 `ServerLevel.sendParticles`；`color` 是 0xRRGGBB，-1 是没有。
#[allow(clippy::too_many_arguments)]
extern "system" fn particles<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    id: JString<'a>,
    color: jint,
    x: jdouble,
    y: jdouble,
    z: jdouble,
    count: jint,
    dx: jdouble,
    dy: jdouble,
    dz: jdouble,
    speed: jdouble,
) {
    guard(&mut env, |env| {
        let n = text(env, &id)?;
        let id = Identifier::parse(&n).map_err(|e| format!("粒子名 {n} 不合法：{}", e.0))?;
        let mut c = Cmd::send_particles(id, DVec3::new(x, y, z), count.max(0) as u32, DVec3::new(dx, dy, dz), speed);
        if let Cmd::Particles(p) = &mut c
            && color >= 0
        {
            *p = p.color(color as u32);
        }
        send("sendParticles", c).map(drop)
    })
}

/// 引擎没有这种生物时，执行命令的一方写警告、不生成。
extern "system" fn spawn_mob<'a>(mut env: Env<'a>, _: Class<'a>, id: JString<'a>, x: jint, y: jint, z: jint) {
    guard(&mut env, |env| {
        let n = text(env, &id)?;
        let entity = Identifier::parse(&n).map_err(|e| format!("生物名 {n} 不合法：{}", e.0))?;
        send("EntityType.spawn", Cmd::SpawnMob { entity, pos: IVec3::new(x, y, z) }).map(drop)
    })
}

extern "system" fn remove_mob<'a>(mut env: Env<'a>, _: Class<'a>, id: jint) {
    guard(&mut env, |_| send("discard", Cmd::RemoveMob(id as u32)).map(drop))
}

/// 见 [`people::nums`]；方块的回调里拿不到正在处理的玩家，是 null。
extern "system" fn player_nums<'a>(mut env: Env<'a>, _: Class<'a>, who: jint) -> JDoubleArray<'a> {
    guard_obj(&mut env, |env| {
        let v = people::look(who as u32, |w| w.player().map(people::nums), |s| s.nums)?;
        let Some(v) = v else { return Ok(JObject::null().into()) };
        let a = env.new_double_array(v.len() as i32).map_err(err)?;
        env.set_double_array_region(&a, 0, &v).map_err(err)?;
        Ok(a)
    })
}

// ---------------- 物品的 super（D7） ----------------

/// `super.finishUsingItem` 的默认结算；不在吃完的回调里时返回 false、什么都不做。
extern "system" fn super_finish<'a>(mut env: Env<'a>, _: Class<'a>) -> jboolean {
    guard(&mut env, |_| {
        context::with(|w| {
            let World::Finish(f) = w else { return Ok(0) };
            f.consume();
            crate::item::consumed();
            Ok(1)
        })
    })
}

/// `super.use`：食物就开始吃。
extern "system" fn super_use_item<'a>(mut env: Env<'a>, _: Class<'a>) -> jint {
    guard_or(&mut env, 0, |_| {
        context::with(|w| match w {
            World::Use(_, u) => Ok(code(u.start_consuming())),
            _ => Ok(0),
        })
    })
}

/// `InteractionResult.Success.heldItemTransformedTo`；`id` 是 -1 时换成空的。
extern "system" fn transform_held<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, count: jint, damage: jint) {
    guard(&mut env, |_| {
        let s = if id < 0 || count <= 0 {
            None
        } else {
            item(id)?;
            Some(Stack { damage: damage.clamp(0, u16::MAX as i32) as u16, ..Stack::new(id as BlockId, count.min(255) as u8) })
        };
        context::with(|w| {
            if let World::Use(_, u) = w {
                u.transform_to(s);
            }
            Ok(())
        })
    })
}
