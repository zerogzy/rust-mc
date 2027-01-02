//! 兼容桥第 2 层（openspec 变更 compat-bridge）：内嵌 JVM，跑 `run/mods/` 里没有 Rust 移植版的 NeoForge 模组。
//!
//! - [`load`] 在启动时最先调一次（在 `modlist` 建注册表之前）：挑出要跑 Java 的 jar（[`select`]），一个都没有就什么也不做；
//!   有就找 Java 25（[`java_home`]）、启动 JVM（[`vm`]）、让每个模组把内容注册到 Java 这边，返回能交给模组列表的
//!   [`ModDef`]。
//! - 桥的 Java 那一半在 `java/`：`rmc/bridge/` 是桥本身，`net/` 是自己写的 26.3、NeoForge 同名类。
//! - 两边只传编号（design.md D1）；Java 调 Rust 的方法都在 `rmc.bridge.Native`（[`native`]）。

mod act;
mod be;
mod block;
mod classes;
mod config;
mod context;
mod event;
mod handle;
mod item;
pub mod java_home;
mod menu;
mod mob;
mod native;
mod payload;
mod people;
mod register;
mod render;
mod seat;
mod select;
mod spawn;
mod task;
mod ticks;
mod vm;

use modjar::Jars;
use sim::hooks::ModDef;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
pub use menu::show_menu;
pub use mob::{flush_dropped, wrapped_goal};
pub use people::{Predicting, Role, client_side, predicting, riding, role, set_riding, set_role};
pub use task::{drop_client_tasks, run_client_tasks};
pub use vm::Info;

/// [`load`] 的选项。
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// 不跑 Java 模组（`--no-java`）。
    pub no_java: bool,
    /// 放 `java-home.txt`、`jre/` 的目录：客户端是游戏目录，专用服务器是 `<目录>/run`。
    pub java_dir: PathBuf,
    /// 给了就只在这些目录里找 Java 25，不看环境变量和 `run/`（测试用）。
    pub homes: Option<Vec<PathBuf>>,
    /// 专用服务器：没有客户端，碰 `Minecraft`、`RenderSystem` 的模组和在原版里一样得到 `NoClassDefFoundError`。
    pub dedicated: bool,
}

/// Rust 调进 Java 的次数。
static UPCALLS: AtomicU64 = AtomicU64::new(0);

/// 游戏里 Rust 回调 Java 的次数（注册阶段的不算）。测试用它确认热路径不进 JVM。
pub fn upcalls() -> u64 {
    UPCALLS.load(Ordering::Relaxed)
}

/// 全名是 `id` 的生物是不是走桥装上的（试玩视图用它确认看的是 jar 的生物，不是移植版）。
pub fn bridged_mob(id: &str) -> bool {
    mob::index_of(id).is_some()
}

/// JVM 启动了没有。
pub fn started() -> bool {
    vm::get().is_some()
}

/// JVM 实际用的参数；没启动是 None。
pub fn vm_info() -> Option<Info> {
    vm::get()?.info().ok()
}

/// 挑出要跑 Java 的 jar 并让它们注册，返回成功的模组，按 jar 文件名的顺序。`ported` 是本次启动的 Rust 模组的 id。
///
/// 装不了的 jar 从 `jars` 里拿掉并写一条日志（带 Mixin 的是警告，别的是错误），不返回错误：别的模组和游戏照常启动。
/// 没有要跑 Java 的 jar、或者 `no_java` 时不启动 JVM。
pub fn load(jars: &mut Jars, ported: &[&str], o: &Options) -> Vec<&'static ModDef> {
    if o.no_java {
        return Vec::new();
    }
    let mut run = Vec::new();
    jars.jars.retain(|j| {
        // 移植过的（写了几个 `[[mods]]` 的，有一个移植过就算）、自带资源的（没有文件）不归桥管
        let has_port = j.mod_ids.iter().any(|id| ported.contains(&id.as_str()));
        let Some(path) = j.path.clone().filter(|_| !has_port) else { return true };
        match select::pick(j) {
            select::Pick::NotJava => true,
            select::Pick::Mixin => {
                world::log::warn(format!("模组 jar {} 带 Mixin 配置，兼容桥跑不了，跳过", j.file_name));
                false
            }
            select::Pick::Run(entries) => {
                run.push((j.mod_id.clone(), j.file_name.clone(), path, entries));
                true
            }
        }
    });
    if run.is_empty() {
        return Vec::new();
    }
    let names = run.iter().map(|r| r.1.as_str()).collect::<Vec<_>>().join("、");
    let start = std::time::Instant::now();
    let vm = match boot(o) {
        Ok(v) => v,
        Err(e) => {
            world::log::error(format!("这些模组 jar 要 Java {} 才能跑，跳过：{names}。{e}", java_home::NEED));
            jars.jars.retain(|j| !run.iter().any(|r| r.0 == j.mod_id));
            return Vec::new();
        }
    };
    let booted = start.elapsed();
    let mut out = Vec::new();
    for (id, file, path, entries) in run {
        match prepare(vm, &id, &path, &entries) {
            Ok(()) => {
                let version = jars.by_mod(&id).map_or(String::new(), |j| j.version.clone());
                let id: &'static str = id.leak();
                MODS.lock().unwrap_or_else(|e| e.into_inner()).push((id, version.leak()));
                out.push(&*Box::leak(Box::new(ModDef { id, deps: &[], init: register::init })));
            }
            Err(e) => {
                world::log::error(format!("模组 jar {file} 装不上，跳过：{e}"));
                jars.jars.retain(|j| j.mod_id != id);
            }
        }
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    println!("兼容桥：装上 {} 个 Java 模组，启动 JVM {:.0} ms，跑模组代码和算形状 {:.0} ms", out.len(), ms(booted), ms(start.elapsed() - booted));
    out
}

/// 走桥的模组和它 jar 的版本。
static MODS: Mutex<Vec<(&str, &str)>> = Mutex::new(Vec::new());

/// 是不是第一个装上的：对全部走桥的模组只做一次的事由它登记。
fn is_first(id: &str) -> bool {
    MODS.lock().unwrap_or_else(|e| e.into_inner()).first().is_some_and(|m| m.0 == id)
}

fn version_of(id: &str) -> &'static str {
    MODS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|m| m.0 == id).map_or("", |m| m.1)
}

/// 让 Java 构造一个模组、把它登记的内容收集好、形状算好；这一步不碰引擎的注册表，失败了什么都不留下。
fn prepare(vm: &vm::Vm, id: &str, path: &Path, entries: &[String]) -> Result<(), String> {
    use jni::objects::{JObject, JString, JValue};
    classes::add_jar(path)?;
    // 查原版方块时给初始化用的临时表，不触发全局注册表冻结
    let error = world::blocks::during_init(|| {
        vm.run(|env| {
            let c = vm.class(env, "rmc.bridge.ModLoading")?;
            let names = env.new_object_array(entries.len() as i32, "java/lang/String", JObject::null())?;
            for (i, e) in entries.iter().enumerate() {
                let s = env.new_string(e)?;
                env.set_object_array_element(&names, i as i32, &s)?;
                env.delete_local_ref(s)?;
            }
            let id = env.new_string(id)?;
            let r = env.call_static_method(&c, "load", "(Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&id), JValue::Object(&names)])?.l()?;
            if r.is_null() {
                return Ok(None);
            }
            Ok(Some(String::from(env.get_string(&JString::from(r))?)))
        })
    })?;
    error.map_or(Ok(()), Err)
}

/// 找 Java、启动 JVM。
fn boot(o: &Options) -> Result<&'static vm::Vm, String> {
    if !classes::embedded() {
        return Err("这份程序编的时候没有 JDK 25，不带兼容桥的 Java 那一半；放好 JDK 25 后先 cargo clean -p jvmbridge 再重新编译".into());
    }
    let places = match &o.homes {
        Some(h) => h.iter().map(|d| java_home::Place { what: "指定的目录".into(), dir: d.clone() }).collect(),
        None => java_home::places(&o.java_dir),
    };
    classes::set_dedicated(o.dedicated);
    let home = java_home::find(&places, vm::JVM_DLL).map_err(|e| format!("没有找到能用的 Java。找过：{e}"))?;
    vm::start(&home)
}

#[cfg(test)]
mod tests {
    use super::java_home::major;

    #[test]
    fn java_version() {
        assert_eq!(major("IMPLEMENTOR=\"x\"\nJAVA_VERSION=\"25.0.5.1\"\n"), Some(25));
        assert_eq!(major("JAVA_VERSION=\"17\"\r\n"), Some(17));
        assert_eq!(major("JAVA_VERSION=\"1.8.0_402\"\n"), Some(8));
        assert_eq!(major("JAVA_VERSION=\"\"\n"), None);
        assert_eq!(major("OS_NAME=\"Windows\"\n"), None);
    }
}
