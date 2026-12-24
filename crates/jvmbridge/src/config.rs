//! 模组的 `ModConfigSpec` 对到引擎的配置（compat-bridge-2 design.md D4）。Java 先记下声明，注册时逐项重放到 [`ConfigBuilder`]；
//! 引擎读完文件以后 Java 再按编号来取值。值过边界都写成文字：整数、`Double.toString` 的双精度、`true`/`false`、原文。

use crate::native::{Class, Env, err, guard, guard_obj, text};
use crate::vm::{self, method, strings};
use jni::NativeMethod;
use jni::objects::{JObject, JObjectArray, JString, JValue};
use jni::sys::{jboolean, jint};
use sim::hooks::config::{ConfigBuilder, ConfigNumber, ConfigSetting, ConfigSpec, ConfigType, ConfigValue};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Mutex;

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("configComment", "(Ljava/lang/String;)V", comment as *mut c_void),
        method("configPush", "(Ljava/lang/String;)V", push as *mut c_void),
        method("configPop", "()V", pop as *mut c_void),
        method("configValue", "(IILjava/lang/String;[Ljava/lang/String;[Ljava/lang/String;Z)I", value as *mut c_void),
        method("configDone", "(ILjava/lang/String;)V", done as *mut c_void),
        method("configRead", "(I)[Ljava/lang/String;", read as *mut c_void),
    ]
}

thread_local! {
    /// 正在重放的声明。
    static BUILDER: RefCell<ConfigBuilder> = RefCell::new(ConfigSpec::builder());
}

type Reader = Box<dyn Fn() -> Vec<String> + Send>;

/// 每一项怎么读，下标就是给 Java 的编号。
static READERS: Mutex<Vec<Reader>> = Mutex::new(Vec::new());

fn next_index() -> i32 {
    READERS.lock().unwrap_or_else(|e| e.into_inner()).len() as i32
}

/// 能写成文字、读回来的值。
trait Text: ConfigSetting {
    fn show(&self) -> String;
    fn read(s: &str) -> Option<Self>;
}

macro_rules! text {
    ($($ty:ty: $show:expr),*) => { $(impl Text for $ty {
        fn show(&self) -> String {
            $show(self)
        }
        fn read(s: &str) -> Option<Self> {
            s.parse().ok()
        }
    })* };
}
// Rust 写的双精度是最短能读回来的十进制，Java 的 parseDouble 读得回同一个数；无穷和 NaN 两边写法不同，改成 Java 的
text!(bool: bool::to_string, i32: i32::to_string, i64: i64::to_string, String: String::clone, f64: |v: &f64| match *v {
    f64::INFINITY => "Infinity".into(),
    f64::NEG_INFINITY => "-Infinity".into(),
    v => v.to_string(),
});

/// 声明的种类，和 `ModConfigSpec` 里的常量一一对应。
mod kind {
    // 0 是没有别的限制的一项
    pub const RANGE: i32 = 1;
    pub const IN_LIST: i32 = 2;
    pub const LIST: i32 = 3;
    pub const LIST_ALLOW_EMPTY: i32 = 4;
    pub const NAMES: i32 = 5;
}

/// 问 Java 这个值过不过得了模组的校验函数。`index` 是这一项的编号。Java 出错时算不过。
fn valid(index: i32, v: &str) -> bool {
    let ask = || {
        let vm = vm::get().ok_or("JVM 没有启动")?;
        vm.run(|env| {
            let c = vm.class(env, "net.neoforged.neoforge.common.ModConfigSpec")?;
            let s = env.new_string(v)?;
            env.call_static_method(&c, "rmcTest", "(ILjava/lang/String;)Z", &[JValue::Int(index), JValue::Object(&s)])?.z()
        })
    };
    ask().unwrap_or_else(|e| {
        world::log::error(format!("兼容桥：配置的校验函数出错，这个值算不合格：{e}"));
        false
    })
}

fn keep<T: Text>(v: ConfigValue<T>) {
    READERS.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(move || vec![v.get().show()]));
}

fn keep_list<T: Text>(v: ConfigValue<Vec<T>>) {
    READERS.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(move || v.get().iter().map(Text::show).collect()));
}

/// 一项声明；`more` 看种类：范围的两头、允许的值。
struct Def<'a> {
    kind: i32,
    path: &'a str,
    default: &'a [String],
    more: &'a [String],
    checked: bool,
}

fn parse<T: Text>(d: &Def, v: &[String]) -> Result<Vec<T>, String> {
    v.iter().map(|s| T::read(s).ok_or_else(|| format!("配置项 {} 的值 {s} 读不懂", d.path))).collect()
}

fn one<T: Text>(d: &Def, v: &[String], i: usize) -> Result<T, String> {
    parse(d, v)?.into_iter().nth(i).ok_or_else(|| format!("配置项 {} 少了值", d.path))
}

fn declare<T: Text + PartialEq>(b: &mut ConfigBuilder, d: &Def) -> Result<(), String> {
    let index = next_index();
    match d.kind {
        kind::LIST | kind::LIST_ALLOW_EMPTY => {
            let default = parse::<T>(d, d.default)?;
            let checked = d.checked;
            let test = move |v: &T| !checked || valid(index, &v.show());
            keep_list(if d.kind == kind::LIST { b.define_list(d.path, default, test) } else { b.define_list_allow_empty(d.path, default, test) });
        }
        kind::IN_LIST => keep(b.define_in_list(d.path, one::<T>(d, d.default, 0)?, &parse::<T>(d, d.more)?)),
        _ if d.checked => keep(b.define_checked(d.path, one::<T>(d, d.default, 0)?, move |v| valid(index, &v.show()))),
        _ => keep(b.define(d.path, one::<T>(d, d.default, 0)?)),
    }
    Ok(())
}

fn declare_number<T: Text + ConfigNumber>(b: &mut ConfigBuilder, d: &Def) -> Result<(), String> {
    if d.kind != kind::RANGE {
        return declare::<T>(b, d);
    }
    keep(b.define_in_range(d.path, one::<T>(d, d.default, 0)?, one(d, d.more, 0)?, one(d, d.more, 1)?));
    Ok(())
}

extern "system" fn comment<'a>(mut env: Env<'a>, _: Class<'a>, s: JString<'a>) {
    guard(&mut env, |env| {
        let s = text(env, &s)?;
        BUILDER.with_borrow_mut(|b| _ = b.comment(&s));
        Ok(())
    })
}

extern "system" fn push<'a>(mut env: Env<'a>, _: Class<'a>, path: JString<'a>) {
    guard(&mut env, |env| {
        let s = text(env, &path)?;
        BUILDER.with_borrow_mut(|b| _ = b.push(&s));
        Ok(())
    })
}

extern "system" fn pop<'a>(mut env: Env<'a>, _: Class<'a>) {
    guard(&mut env, |_| {
        BUILDER.with_borrow_mut(|b| _ = b.pop());
        Ok(())
    })
}

/// `ty`：0 布尔，1 整数，2 长整数，3 双精度，4 文字。返回这一项的编号。
#[allow(clippy::too_many_arguments)]
extern "system" fn value<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    kind: jint,
    ty: jint,
    path: JString<'a>,
    default: JObjectArray<'a>,
    more: JObjectArray<'a>,
    checked: jboolean,
) -> jint {
    guard(&mut env, |env| {
        let path = text(env, &path)?;
        let (default, more) = (strings(env, &default).map_err(err)?, strings(env, &more).map_err(err)?);
        let d = Def { kind, path: &path, default: &default, more: &more, checked: checked != 0 };
        let index = next_index();
        BUILDER.with_borrow_mut(|b| match (kind, ty) {
            (kind::NAMES, _) => {
                keep(b.define_names(&path, one::<String>(&d, &default, 0)?, more.clone()));
                Ok(())
            }
            (_, 0) => declare::<bool>(b, &d),
            (_, 1) => declare_number::<i32>(b, &d),
            (_, 2) => declare_number::<i64>(b, &d),
            (_, 3) => declare_number::<f64>(b, &d),
            _ => declare::<String>(b, &d),
        })?;
        Ok(index)
    })
}

/// 一份声明重放完了：登记成配置文件。`ty` 是 `ModConfig.Type` 的序号（`STARTUP` Java 那边不交过来）。
extern "system" fn done<'a>(mut env: Env<'a>, _: Class<'a>, ty: jint, file: JString<'a>) {
    guard(&mut env, |env| {
        let file = text(env, &file)?;
        let spec = BUILDER.replace(ConfigSpec::builder());
        let ty = match ty {
            0 => ConfigType::Client,
            1 => ConfigType::Local,
            _ => ConfigType::Synced,
        };
        crate::register::with(|r| r.register_config_as(ty, spec, &file))
    })
}

/// 第 `index` 项现在的值，列表是每个元素一段。
extern "system" fn read<'a>(mut env: Env<'a>, _: Class<'a>, index: jint) -> JObjectArray<'a> {
    guard_obj(&mut env, |env| {
        let v = READERS.lock().unwrap_or_else(|e| e.into_inner()).get(index as usize).map(|f| f()).ok_or("没有这个编号的配置项")?;
        let a = env.new_object_array(v.len() as i32, "java/lang/String", JObject::null()).map_err(err)?;
        for (i, s) in v.iter().enumerate() {
            let s = env.new_string(s).map_err(err)?;
            env.set_object_array_element(&a, i as i32, &s).map_err(err)?;
            env.delete_local_ref(s).map_err(err)?;
        }
        Ok(a)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_as_java_reads_them() {
        assert_eq!(f64::INFINITY.show(), "Infinity");
        assert_eq!(<f64 as Text>::read("Infinity"), Some(f64::INFINITY));
        assert_eq!(<f64 as Text>::read("1.0E10"), Some(1e10));
        assert_eq!(0.1f64.show(), "0.1");
    }
}
