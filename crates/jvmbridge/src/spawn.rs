//! 走桥模组的群系修改器（compat-bridge-4 design.md D7）：模组登记的 Codec 留在 Java，引擎读到这个类型的 json 时
//! 回调过去，Java 用只读的小 Codec 解出修改器、跑它的 `modify`（`Phase.ADD`），把 `addSpawn` 的项交回来。
//!
//! 本地方法的签名和 `rmc.bridge.Native` 一一对应。

use crate::native::{Class, Env, guard, text};
use crate::register;
use crate::vm::{self, method, strings};
use jni::NativeMethod;
use jni::objects::{JObjectArray, JString, JValue};
use jni::sys::jboolean;
use modapi::{BiomeLookup, SpawnerData};
use std::cell::Cell;
use std::ffi::c_void;

thread_local! {
    /// 正在算的那个气候带，只在 [`modify`] 期间有。
    static LOOKUP: Cell<Option<*const (dyn BiomeLookup + 'static)>> = const { Cell::new(None) };
}

/// 所有走桥的群系修改器类型共用的解析函数：按 json 的 `type` 找 Java 那边登记的 Codec。
fn modify(json: &serde_json::Value, biome: &dyn BiomeLookup) -> Result<Vec<SpawnerData>, String> {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            LOOKUP.set(None);
        }
    }
    let ty = json.get("type").and_then(|t| t.as_str()).ok_or("群系修改器没有 type")?;
    let vm = vm::get().ok_or("JVM 没有启动")?;
    // SAFETY：只是抹掉生命期好放进线程局部变量；`_leave` 在这个函数返回前清掉它，期间 `biome` 一直活着
    LOOKUP.set(Some(unsafe { std::mem::transmute::<*const dyn BiomeLookup, *const (dyn BiomeLookup + 'static)>(biome) }));
    let _leave = Leave;
    crate::UPCALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out = vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Mobs")?;
        let (t, j) = (env.new_string(ty)?, env.new_string(json.to_string())?);
        let sig = "(Ljava/lang/String;Ljava/lang/String;)[Ljava/lang/String;";
        let a: JObjectArray = env.call_static_method(&c, "biomeModifier", sig, &[JValue::Object(&t), JValue::Object(&j)])?.l()?.into();
        strings(env, &a)
    })?;
    out.chunks(4)
        .map(|s| {
            let [id, weight, min, max] = s else { return Err(format!("群系修改器 {ty} 交回来的生成项不是 4 个一组")) };
            let ty = biome.entity(id).ok_or_else(|| format!("生成项的实体类型 {id} 没有注册"))?;
            let n = |s: &String, what: &str| s.parse::<u32>().map_err(|_| format!("生成项 {id} 的{what} {s} 不对"));
            let (weight, min, max) = (n(weight, "权重")?, n(min, "最少几只")?, n(max, "最多几只")?);
            if min == 0 || min > max || max > u8::MAX as u32 {
                return Err(format!("生成项 {id} 的一群几只不对：{min}～{max}"));
            }
            Ok(SpawnerData { ty, weight, min_count: min as u8, max_count: max as u8 })
        })
        .collect()
}

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("registerBiomeModifier", "(Ljava/lang/String;)V", register_biome_modifier as *mut c_void),
        method("biomeIsIn", "(Ljava/lang/String;)Z", biome_is_in as *mut c_void),
    ]
}

extern "system" fn register_biome_modifier<'a>(mut env: Env<'a>, _: Class<'a>, path: JString<'a>) {
    guard(&mut env, |env| {
        let path = text(env, &path)?;
        register::with(|r| r.biome_modifier_serializer(&path, modify))
    })
}

extern "system" fn biome_is_in<'a>(mut env: Env<'a>, _: Class<'a>, tag: JString<'a>) -> jboolean {
    guard(&mut env, |env| {
        let tag = text(env, &tag)?;
        // SAFETY：指针只在 `modify` 期间放着，那时它指的东西活着；同一线程
        Ok(LOOKUP.get().is_some_and(|l| unsafe { &*l }.is_in(&tag)) as jboolean)
    })
}
