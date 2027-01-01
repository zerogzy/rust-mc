//! 每刻的六个事件和服务端的刻数（openspec 变更 bridge-threading，design.md D6）。一个事件进一次 JVM，Java 那边按优先级给全部
//! 模组的监听，所以前一个事件全部模组都收到了才有下一个。没人听的不进 JVM。

use crate::context::{self, EventWorld, Frame};
use crate::native::{Class, Env};
use crate::people;
use crate::vm::{self, method};
use jni::NativeMethod;
use jni::objects::JValue;
use jni::sys::jint;
use sim::hooks::{Moment, PlayerTick, Prio, Registrar};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// `MinecraftServer.getTickCount()`：打开世界时是 0，每刻先加 1 再触发 `ServerTickEvent.Pre`。
static COUNT: AtomicI32 = AtomicI32::new(0);
/// 有监听的事件，一个一位，和 `rmc.bridge.Events` 的 TICKS 一致。
static WANTED: AtomicI32 = AtomicI32::new(0);

const PLAYER_PRE: i32 = 1 << 4;
const PLAYER_POST: i32 = 1 << 5;

fn bit(at: Moment) -> i32 {
    match at {
        Moment::ServerPre => 1,
        Moment::LevelPre => 1 << 1,
        Moment::LevelPost => 1 << 2,
        Moment::ServerPost => 1 << 3,
    }
}

/// 打开世界了。
pub fn new_world() {
    COUNT.store(0, Ordering::Relaxed);
}

pub fn listen(r: &mut Registrar) {
    r.on_moment(|at, cx| {
        // Java 目前只有主世界一个对象，次维度的事件等 level-mods 分开对象后再给。
        if !people::ticks_world() || cx.edits.lv.dimension != world::dimension::overworld() {
            return;
        }
        // 事件里问不到世界，`getGameTime` 用它；世界走的时候才加 1
        context::LAST_TICK.store(cx.edits.lv.time, Ordering::Relaxed);
        if at == Moment::ServerPre {
            COUNT.fetch_add(1, Ordering::Relaxed);
        }
        let bit = bit(at);
        if WANTED.load(Ordering::Relaxed) & bit != 0 {
            call(Frame::level(cx), "moment", "(I)V", &[JValue::Int(bit)]);
        }
    });
    // 每刻的事件只在服务端发；客户端的线程再发一次，模组一刻就收到两次
    r.on::<PlayerTick>(Prio::Normal, |ev, ctx| {
        if people::ticks_world() && WANTED.load(Ordering::Relaxed) & (PLAYER_PRE | PLAYER_POST) != 0 {
            let look = [JValue::Float(ev.actor.player.y_rot), JValue::Float(ev.actor.player.x_rot)];
            let mut w = EventWorld::new(ctx, Some(ev.actor));
            call(Frame::event(&mut w), "playerTick", "(FF)V", &look);
        }
    });
}

fn call(frame: Frame, name: &str, sig: &str, args: &[JValue]) {
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    let done = vm::get().ok_or("JVM 没有启动".to_string()).and_then(|vm| {
        let _held = people::sync(vm)?;
        let _in = context::enter(frame);
        vm.run(|env| {
            let c = vm.class(env, "rmc.bridge.Events")?;
            env.call_static_method(&c, name, sig, args)?.v()
        })
    });
    if let Err(e) = done {
        // 监听自己的异常 Java 那边已经接住，到这里的是桥的问题
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            world::log::error(format!("兼容桥：触发每刻事件（{name}）出错（以后不再写）：{e}"));
        }
    }
}

pub fn methods() -> Vec<NativeMethod> {
    vec![method("tickWanted", "(I)V", tick_wanted as *mut c_void), method("serverTicks", "()I", server_ticks as *mut c_void)]
}

extern "system" fn tick_wanted<'a>(_: Env<'a>, _: Class<'a>, bit: jint) {
    WANTED.fetch_or(bit, Ordering::Relaxed);
}

/// 哪条线程都能调。
extern "system" fn server_ticks<'a>(_: Env<'a>, _: Class<'a>) -> jint {
    COUNT.load(Ordering::Relaxed)
}
