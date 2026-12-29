//! 内嵌的 JVM（design.md D3、D4）：装入 `jvm.dll`、建 JVM、定义类装载器。一个进程只建一次，不销毁。

use crate::classes;
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JObjectArray, JString, JThrowable, JValue};
use jni::sys::{JNI_OK, JavaVMInitArgs, JavaVMOption, jint};
use jni::{JNIEnv, JavaVM, NativeMethod};
use std::cell::Cell;
use std::ffi::{CString, c_void};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

/// JVM 要的 `jvm.dll`，相对 Java 目录。
pub const JVM_DLL: &str = if cfg!(windows) { "bin/server/jvm.dll" } else { "lib/server/libjvm.so" };

const JNI_VERSION_10: jint = 0x000a_0000;

pub struct Vm {
    vm: JavaVM,
    loader: GlobalRef,
    /// 异常转文字用的类，先装好：出异常时不用再装类。
    errors: GlobalRef,
    /// 附着线程用的线程组 `SidedThreadGroups.SERVER`；启动到一半时还没有。
    group: OnceLock<GlobalRef>,
}

static VM: OnceLock<Vm> = OnceLock::new();

/// 启动好的 JVM；没启动是 None。
pub fn get() -> Option<&'static Vm> {
    VM.get()
}

/// 谁在 Java 里，服务端、客户端各一把（[`crate::people::side`]；openspec 变更 bridge-threading，design.md D9）：Java 那边说「现在」的
/// 那些两边各有一份，同一边的线程轮着用。
static JAVA: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];

thread_local! {
    /// 这条线程拿了几层：Java 调回来、再进去的不再等。
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// 拿着的时候同一边的别的线程进不了 Java。拿着它可以等另一边，不能等同一边的。
pub struct Held {
    _lock: Option<MutexGuard<'static, ()>>,
}

impl Drop for Held {
    fn drop(&mut self) {
        DEPTH.set(DEPTH.get() - 1);
    }
}

/// 等同一边的别的线程出来。要看 `OnceLock` 里的类、方法的，先拿它再看，不然会和正在找类的线程互相等。
pub fn hold() -> Held {
    let first = DEPTH.get() == 0;
    // 拿着的时候换不了身份（见 `reattach`），所以套着的几层是同一把
    let lock = first.then(|| JAVA[crate::people::side()].lock().unwrap_or_else(|e| e.into_inner()));
    DEPTH.set(DEPTH.get() + 1);
    Held { _lock: lock }
}

/// 参数（design.md D3）：堆最多 64 MB、串行回收、只用 C1、代码缓存 16 MB、不接管控制台信号、崩溃时不写内存转储。
fn args() -> Vec<String> {
    let err = std::env::temp_dir().join("rust-mc-jvm-崩溃-%p.log");
    let mut v: Vec<String> = [
        "-Xms8m",
        "-Xmx64m",
        "-Xss512k",
        "-XX:+UseSerialGC",
        "-XX:TieredStopAtLevel=1",
        "-XX:ReservedCodeCacheSize=16m",
        "-XX:-UsePerfData",
        "-XX:+DisableAttachMechanism",
        "-XX:-CreateCoredumpOnCrash",
        "-Xrs",
        "-Xshare:auto",
        "-Dfile.encoding=UTF-8",
        "--enable-native-access=ALL-UNNAMED",
    ]
    .map(String::from)
    .to_vec();
    // 参数按系统代码页解析，临时目录里有非 ASCII 字符时就不指定（写到当前目录）
    if let Some(s) = err.parent().and_then(|p| p.to_str()).filter(|s| s.is_ascii()) {
        v.push(format!("-XX:ErrorFile={}", Path::new(s).join("rust-mc-jvm-%p.log").display()));
    }
    v
}

/// 用 `home` 里的 Java 启动。只在启动时、主线程上调一次。
pub fn start(home: &Path) -> Result<&'static Vm, String> {
    if VM.get().is_some() {
        return Err("JVM 已经启动过".into());
    }
    let dll = home.join(JVM_DLL);
    let opts: Vec<CString> = args().into_iter().map(|a| CString::new(a).expect("参数里没有 0")).collect();
    let mut raw: Vec<JavaVMOption> = opts.iter().map(|o| JavaVMOption { optionString: o.as_ptr().cast_mut(), extraInfo: std::ptr::null_mut() }).collect();
    let mut init = JavaVMInitArgs { version: JNI_VERSION_10, nOptions: raw.len() as jint, options: raw.as_mut_ptr(), ignoreUnrecognized: 0 };
    type Create = unsafe extern "system" fn(*mut *mut jni::sys::JavaVM, *mut *mut c_void, *mut c_void) -> jint;
    let mut vm: *mut jni::sys::JavaVM = std::ptr::null_mut();
    let mut env: *mut c_void = std::ptr::null_mut();
    // SAFETY：装的是 Java 目录里的 jvm.dll，签名照 jni.h 的 JNI_CreateJavaVM；参数在调用期间都活着
    let code = unsafe {
        let lib = libloading::Library::new(&dll).map_err(|e| format!("装不进 {}：{e}", dll.display()))?;
        let create = *lib.get::<Create>(b"JNI_CreateJavaVM\0").map_err(|e| format!("{} 里没有 JNI_CreateJavaVM：{e}", dll.display()))?;
        // JVM 不能卸载
        std::mem::forget(lib);
        create(&mut vm, &mut env, (&raw mut init).cast())
    };
    if code != JNI_OK {
        return Err(format!("JNI_CreateJavaVM 返回 {code}（{}）", dll.display()));
    }
    // SAFETY：刚建好的 JVM
    let vm = unsafe { JavaVM::from_raw(vm) }.map_err(|e| e.to_string())?;
    let built = (|| -> jni::errors::Result<(GlobalRef, GlobalRef)> {
        let mut env = vm.get_env()?;
        let b = classes::bytes("rmc.bridge.Loader").expect("嵌进来的桥里没有 Loader");
        let class = env.define_class("rmc/bridge/Loader", &JObject::null(), &b)?;
        env.register_native_methods(
            &class,
            &[method("bytes", "(Ljava/lang/String;)[B", loader_bytes as *mut c_void), method("resourceBytes", "(Ljava/lang/String;)[[B", loader_resources as *mut c_void)],
        )?;
        let loader = env.new_object(&class, "()V", &[])?;
        let errors = load_class(&mut env, &loader, "rmc.bridge.Errors")?;
        Ok((env.new_global_ref(&loader)?, env.new_global_ref(&errors)?))
    })();
    let (loader, errors) = built.map_err(|e| format!("建类装载器失败：{e}"))?;
    let _ = VM.set(Vm { vm, loader, errors, group: OnceLock::new() });
    let v = VM.get().expect("刚放进去");
    let group = v.run(|env| {
        let c = v.class(env, "rmc.bridge.Native")?;
        env.register_native_methods(&c, &crate::native::methods())?;
        let c = v.class(env, "net.neoforged.fml.util.thread.SidedThreadGroups")?;
        let g = env.get_static_field(&c, "SERVER", "Lnet/neoforged/fml/util/thread/SidedThreadGroup;")?.l()?;
        env.new_global_ref(&g)
    })?;
    let _ = v.group.set(group);
    // 建 JVM 的线程在 main 组里：脱离，下次用时带着组重新附着
    detach(v.vm.get_java_vm_pointer());
    Ok(v)
}

/// `register_native_methods` 的一项。
pub fn method(name: &str, sig: &str, f: *mut c_void) -> NativeMethod {
    NativeMethod { name: name.into(), sig: sig.into(), fn_ptr: f }
}

fn load_class<'a>(env: &mut JNIEnv<'a>, loader: &JObject, name: &str) -> jni::errors::Result<JClass<'a>> {
    let n = env.new_string(name)?;
    Ok(env.call_method(loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&n)])?.l()?.into())
}

extern "system" fn loader_bytes<'a>(mut env: JNIEnv<'a>, _: JClass<'a>, name: JString<'a>) -> JByteArray<'a> {
    let null = || JByteArray::from(JObject::null());
    // panic 不许穿过 JVM
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let n: String = env.get_string(&name).ok()?.into();
        env.byte_array_from_slice(&classes::bytes(&n)?).ok()
    }));
    r.ok().flatten().unwrap_or_else(null)
}

extern "system" fn loader_resources<'a>(mut env: JNIEnv<'a>, _: JClass<'a>, name: JString<'a>) -> JObjectArray<'a> {
    // panic 不许穿过 JVM；出错当没有
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let n: String = env.get_string(&name).ok()?.into();
        let all = classes::resources(&n);
        let out = env.new_object_array(all.len() as jint, "[B", JObject::null()).ok()?;
        for (i, b) in all.iter().enumerate() {
            let a = env.byte_array_from_slice(b).ok()?;
            env.set_object_array_element(&out, i as jint, &a).ok()?;
        }
        Some(out)
    }));
    r.ok().flatten().unwrap_or_else(|| JObjectArray::from(JObject::null()))
}

/// 线程的身份变了（[`crate::people::set_role`]）：附着着的先脱离，下次进 Java 时照新的身份附着。
pub fn reattach() {
    assert!(DEPTH.get() == 0, "Java 的回调里换不了线程的身份");
    ATTACHED.with(|a| drop(a.borrow_mut().take()));
}

/// 让当前线程脱离 JVM。线程上不能还有 Java 的调用。
fn detach(vm: *mut jni::sys::JavaVM) {
    // SAFETY：JVM 不销毁，指针一直有效；没附着的线程调它什么都不做
    unsafe {
        if let Some(f) = (**vm).DetachCurrentThread {
            f(vm);
        }
    }
}

/// 线程退出时脱离，不然 JVM 里一直留着这个线程。
struct Attached(*mut jni::sys::JavaVM);

impl Drop for Attached {
    fn drop(&mut self) {
        detach(self.0);
    }
}

thread_local! {
    static ATTACHED: std::cell::RefCell<Option<Attached>> = const { std::cell::RefCell::new(None) };
}

impl Vm {
    /// 把当前线程附着成守护线程，名字和线程组照它的身份（openspec 变更 bridge-threading，design.md D1）：服务端在
    /// `SidedThreadGroups.SERVER` 里，MCreator 的模组靠它判断；客户端在主线程组里，和原版的渲染线程一样。
    /// jni 库的附着函数给不了线程组，所以直接调 JNI。
    fn attach(&self) -> Result<JNIEnv<'_>, String> {
        let vm = self.vm.get_java_vm_pointer();
        let server = crate::people::ticks_world();
        // 线程组给 null 就是主线程组
        let group = self.group.get().filter(|_| server).map_or(std::ptr::null_mut(), |g| g.as_obj().as_raw());
        let name = if server { c"Server thread" } else { c"Render thread" };
        let mut args = jni::sys::JavaVMAttachArgs { version: JNI_VERSION_10, name: name.as_ptr().cast_mut(), group };
        let mut env: *mut c_void = std::ptr::null_mut();
        // SAFETY：指针来自建好的 JVM，参数照 jni.h，在调用期间都活着，名字只读；group 是全局引用或 null
        let code = unsafe {
            let f = (**vm).AttachCurrentThreadAsDaemon.ok_or("JVM 没有 AttachCurrentThreadAsDaemon")?;
            f(vm, &mut env, (&raw mut args).cast())
        };
        if code != JNI_OK {
            return Err(format!("线程附着不到 JVM：返回 {code}"));
        }
        ATTACHED.with(|a| *a.borrow_mut() = Some(Attached(vm)));
        // SAFETY：刚附着成功给的
        let mut env = unsafe { JNIEnv::from_raw(env.cast()) }.map_err(|e| format!("线程附着不到 JVM：{e}"))?;
        // 模组用 ServiceLoader.load(Class) 找实现，走的是线程的上下文类装载器（compat-bridge-4）
        let set = (|| -> jni::errors::Result<()> {
            let t = env.call_static_method("java/lang/Thread", "currentThread", "()Ljava/lang/Thread;", &[])?.l()?;
            env.call_method(&t, "setContextClassLoader", "(Ljava/lang/ClassLoader;)V", &[JValue::Object(self.loader.as_obj())])?;
            if !server {
                let c = self.class(&mut env, "rmc.bridge.Threads")?;
                env.call_static_method(&c, "client", "(Ljava/lang/Thread;)V", &[JValue::Object(&t)])?;
                env.delete_local_ref(c)?;
            }
            env.delete_local_ref(t)
        })();
        if set.is_err() {
            let _ = env.exception_clear();
            return Err("线程附着以后设不上上下文类装载器或客户端线程".into());
        }
        Ok(env)
    }

    /// 在当前线程上跑一段（没附着的先附着成守护线程，之后一直附着），局部引用用完就放。
    /// Java 抛的异常清掉，换成含类名、信息和调用栈的文字。
    pub fn run<R>(&self, f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<R>) -> Result<R, String> {
        let _held = hold();
        let mut env = match self.vm.get_env() {
            Ok(e) => e,
            Err(_) => self.attach()?,
        };
        env.with_local_frame(16, |env| {
            let r = f(env);
            Ok::<_, jni::errors::Error>(match r {
                Ok(v) if !env.exception_check()? => Ok(v),
                Ok(_) => Err(self.take_exception(env, None)),
                Err(e) => Err(self.take_exception(env, Some(e))),
            })
        })
        .unwrap_or_else(|e| Err(format!("JNI 出错：{e}")))
    }

    fn take_exception(&self, env: &mut JNIEnv, e: Option<jni::errors::Error>) -> String {
        let fallback = || e.as_ref().map_or_else(|| "Java 抛了异常".to_string(), |e| e.to_string());
        let t: JThrowable = match env.exception_occurred() {
            Ok(t) if !t.is_null() => t,
            _ => return fallback(),
        };
        let _ = env.exception_clear();
        // SAFETY：这个全局引用就是一个类
        let class = unsafe { JClass::from_raw(self.errors.as_obj().as_raw()) };
        let s = env.call_static_method(&class, "text", "(Ljava/lang/Throwable;)Ljava/lang/String;", &[JValue::Object(&t)]).and_then(|v| v.l());
        let text = s.and_then(|s| env.get_string(&JString::from(s)).map(String::from));
        if text.is_err() {
            let _ = env.exception_clear();
        }
        text.unwrap_or_else(|_| fallback())
    }

    /// 经桥的装载器装一个类（点分隔）。
    pub fn class<'a>(&self, env: &mut JNIEnv<'a>, name: &str) -> jni::errors::Result<JClass<'a>> {
        load_class(env, self.loader.as_obj(), name)
    }

    /// JVM 实际用的参数。
    pub fn info(&self) -> Result<Info, String> {
        self.run(|env| {
            let c = self.class(env, "rmc.bridge.Info")?;
            let a: JObjectArray = env.call_static_method(&c, "vm", "()[Ljava/lang/String;", &[])?.l()?.into();
            let v = strings(env, &a)?;
            Ok(Info { max_memory: v[0].parse().unwrap_or(0), collectors: v[1].split(',').map(String::from).collect(), args: v[2..].to_vec() })
        })
    }
}

/// `String[]` → `Vec<String>`。
pub fn strings(env: &mut JNIEnv, a: &JObjectArray) -> jni::errors::Result<Vec<String>> {
    let n = env.get_array_length(a)?;
    (0..n)
        .map(|i| {
            let s: JString = env.get_object_array_element(a, i)?.into();
            let v = env.get_string(&s)?.into();
            env.delete_local_ref(s)?;
            Ok(v)
        })
        .collect()
}

/// [`Vm::info`] 的结果。
#[derive(Debug, Clone)]
pub struct Info {
    /// `Runtime.maxMemory()`，字节。
    pub max_memory: u64,
    /// 垃圾回收器的名字。
    pub collectors: Vec<String>,
    /// 启动参数。
    pub args: Vec<String>,
}
