//! 模组自己的实体（compat-bridge-3 design.md D7）：对象在 Java 的 `rmc.bridge.Entities`，引擎只知道玩家坐的是哪一个。

use crate::block::{self, Call};
use crate::context::{self, EventWorld, Frame, World};
use crate::native::{Class, Env, guard};
use crate::vm::method;
use glam::DVec3;
use jni::NativeMethod;
use jni::objects::JValue;
use jni::sys::{jboolean, jdouble, jint};
use sim::hooks::{PlayerTick, Prio, Registrar};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// Java 的表里可能有实体，要每刻走。
static ANY: AtomicBool = AtomicBool::new(false);
/// 玩家坐着的实体，-1 是没坐。
static RIDING: AtomicI32 = AtomicI32::new(-1);

/// 客户端每刻在触发 `PlayerTick` 之前告诉桥：玩家坐着哪个 Java 实体。
pub fn set_riding(entity: Option<i32>) {
    RIDING.store(entity.unwrap_or(-1), Ordering::Relaxed);
}

/// 走完这一刻玩家还坐着哪个；实体没了、不让坐了是 None。
pub fn riding() -> Option<i32> {
    Some(RIDING.load(Ordering::Relaxed)).filter(|&e| e >= 0)
}

/// 换世界。
pub fn clear() {
    ANY.store(false, Ordering::Relaxed);
    set_riding(None);
}

/// 每刻走全部实体，表是空的不进 JVM。
pub fn listen(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Last, |ev, ctx| {
        if !ANY.load(Ordering::Relaxed) {
            return set_riding(None);
        }
        let look = [ev.actor.player.y_rot, ev.actor.player.x_rot];
        let mut w = EventWorld::new(ctx, Some(ev.actor));
        let args = [JValue::Int(RIDING.load(Ordering::Relaxed)), JValue::Float(look[0]), JValue::Float(look[1])];
        // 实体自己的异常 Java 那边已经接住，到这里的是桥的问题：不再走，免得每刻重来
        let bits = block::call(Call::EntitiesTick, Frame::event(&mut w), &args).unwrap_or_else(|e| {
            world::log::error(format!("兼容桥：走模组的实体出错，去掉全部：{e}"));
            0
        });
        if bits & 1 == 0 {
            set_riding(None);
        }
        ANY.store(bits & 2 != 0, Ordering::Relaxed);
    });
}

pub fn methods() -> Vec<NativeMethod> {
    vec![method("ride", "(IDDD)Z", ride as *mut c_void), method("entityAdded", "()V", entity_added as *mut c_void)]
}

extern "system" fn ride<'a>(mut env: Env<'a>, _: Class<'a>, entity: jint, x: jdouble, y: jdouble, z: jdouble) -> jboolean {
    guard(&mut env, |_| {
        context::with(|w| Ok(if let World::Edit(c) | World::Use(c, _) = w { c.ride(entity, DVec3::new(x, y, z)) as jboolean } else { 0 }))
    })
}

extern "system" fn entity_added<'a>(_: Env<'a>, _: Class<'a>) {
    ANY.store(true, Ordering::Relaxed);
}
