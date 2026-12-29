//! 模组交给 `MinecraftServer`、`Minecraft` 的任务（openspec 变更 bridge-threading，design.md D2）。队列在 Java 里，什么时候办由
//! 引擎定；队列空着时引擎只看一个原子标志，不进 JVM。

use crate::context::{self, Frame};
use crate::native::{Class, Env, guard};
use crate::vm::{self, method};
use jni::NativeMethod;
use jni::objects::JValue;
use jni::sys::jboolean;
use sim::hooks::{TaskCx, Tasks};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// 排进过任务，还没确认办空。
static SERVER: AtomicBool = AtomicBool::new(false);
static CLIENT: AtomicBool = AtomicBool::new(false);

type Wake = Box<dyn Fn() + Send + Sync>;
static WAKE: Mutex<Option<Wake>> = Mutex::new(None);

/// `Threads.runOne` 返回的位：办了一件；还有排着的。
const RAN: i32 = 1;
const MORE: i32 = 2;

pub struct Queue;

impl Tasks for Queue {
    fn pending(&self) -> bool {
        SERVER.load(Ordering::Acquire)
    }

    fn run_one(&self, cx: &mut TaskCx, deadline: Instant) -> bool {
        // 先清掉再看队列：这之后排进来的会重新立起来，不会漏
        SERVER.store(false, Ordering::Release);
        let left = deadline.saturating_duration_since(Instant::now()).as_nanos().min(i64::MAX as u128) as i64;
        let _in = context::enter(Frame::level(cx));
        match call("runOne", "(J)I", &[JValue::Long(left)]) {
            Ok(did) => {
                if did & MORE != 0 {
                    SERVER.store(true, Ordering::Release);
                }
                did & RAN != 0
            }
            Err(e) => {
                // Java 的 Exception 那边自己写日志，到这里的是 Error：这一件已经出队，后面的照办
                world::log::error(format!("兼容桥：服务端的任务出错：{e}"));
                SERVER.store(true, Ordering::Release);
                true
            }
        }
    }

    fn waiting(&self) -> usize {
        if !self.pending() {
            return 0;
        }
        call("waiting", "()I", &[]).map_or_else(
            |e| {
                world::log::error(format!("兼容桥：问不到服务端排着几件任务：{e}"));
                0
            },
            |n| n as usize,
        )
    }

    fn stopped(&self) {
        // 客户端那边关的不是服务端的世界
        if !crate::people::ticks_world() {
            return;
        }
        if let Err(e) = call("serverGone", "()I", &[]) {
            world::log::error(format!("兼容桥：没有告诉模组服务端停了：{e}"));
        }
    }

    fn on_wake(&self, f: Wake) {
        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
}

fn call(name: &str, sig: &str, args: &[JValue]) -> Result<i32, String> {
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    let vm = vm::get().ok_or("JVM 没有启动")?;
    let _held = crate::people::sync(vm)?;
    vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Threads")?;
        env.call_static_method(&c, name, sig, args)?.i()
    })
}

/// 办掉交给客户端的任务，客户端每帧开头调。没有时只看一个标志。
pub fn run_client_tasks() {
    if !CLIENT.swap(false, Ordering::AcqRel) {
        return;
    }
    if let Err(e) = call("runClient", "()I", &[]) {
        world::log::error(format!("兼容桥：客户端的任务出错：{e}"));
        CLIENT.store(true, Ordering::Release);
    }
}

/// 断开了：排给客户端、还没办的不要了。
pub fn drop_client_tasks() {
    if CLIENT.swap(false, Ordering::AcqRel)
        && let Err(e) = call("dropClient", "()I", &[])
    {
        world::log::error(format!("兼容桥：丢不掉客户端的任务：{e}"));
    }
}

pub fn methods() -> Vec<NativeMethod> {
    vec![method("queued", "(Z)V", queued as *mut c_void)]
}

/// 哪条线程都可能调，不能碰 `vm` 的锁。
extern "system" fn queued<'a>(mut env: Env<'a>, _: Class<'a>, client: jboolean) {
    guard(&mut env, |_| {
        if client != 0 {
            CLIENT.store(true, Ordering::Release);
            return Ok(());
        }
        SERVER.store(true, Ordering::Release);
        if let Some(wake) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
            wake();
        }
        Ok(())
    })
}
