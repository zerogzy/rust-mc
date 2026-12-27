//! 现在办的是谁的事（openspec 变更 bridge-players）。Java 那边每个玩家一份玩家对象、菜单（`rmc.bridge.People`），座位记在这里。
//! 换人只在这边记一笔，下一次进 JVM 之前才告诉 Java（[`sync`]），没有回调就不为它进 JVM。

use crate::native::{Class, Env, err, guard_obj};
use crate::vm::{self, method};
use glam::DVec3;
use jni::NativeMethod;
use jni::objects::{JDoubleArray, JObject, JValue};
use jni::sys::jint;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

struct People {
    /// 现在是谁：玩家的实体编号。没人告诉过的时候是单人的那个。
    who: u32,
    /// Java 那边现在是谁。
    java: u32,
    /// 见过的人的名字，和最近一次轮到他时他在哪。
    names: Vec<(u32, String, DVec3)>,
    /// 走了、Java 那边还没收掉的。
    gone: Vec<u32>,
    /// 重生、进世界以后还没换的玩家对象：旧的停在哪。
    replace: Vec<(u32, DVec3)>,
    /// 谁坐着哪个 Java 实体。
    riding: Vec<(u32, i32)>,
    /// 换了世界，Java 那边上一个世界的方块实体、菜单、实体还没清（compat-bridge-3 design.md D3）。
    new_world: bool,
    /// 上一次走世界的一刻的是谁、哪一刻，见 [`tick`]。
    last: Option<(u32, u64)>,
    /// 现在这个人的每刻事件里要不要连世界的一起走。
    leads: bool,
}

static PEOPLE: Mutex<People> = Mutex::new(People {
    who: sim::mob::PLAYER,
    java: sim::mob::PLAYER,
    names: Vec::new(),
    gone: Vec::new(),
    replace: Vec::new(),
    riding: Vec::new(),
    new_world: false,
    last: None,
    leads: true,
});

fn people() -> MutexGuard<'static, People> {
    PEOPLE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 告诉引擎的那一个。
pub struct Bridge;

impl sim::hooks::Riders for Bridge {
    fn turn(&self, who: u32, name: &str, at: DVec3) {
        let mut p = people();
        p.who = who;
        match p.names.iter_mut().find(|n| n.0 == who) {
            Some(n) => {
                if n.1 != name {
                    n.1 = name.to_owned();
                }
                n.2 = at;
            }
            None => p.names.push((who, name.to_owned(), at)),
        }
    }

    fn left(&self, who: u32) {
        let mut p = people();
        p.names.retain(|n| n.0 != who);
        p.replace.retain(|r| r.0 != who);
        p.riding.retain(|r| r.0 != who);
        if !p.gone.contains(&who) {
            p.gone.push(who);
        }
    }

    fn set_riding(&self, entity: Option<i32>) {
        set_riding(entity);
    }

    fn riding(&self) -> Option<i32> {
        riding()
    }
}

/// 触发 `PlayerTick` 之前告诉桥：现在这个玩家坐着哪个 Java 实体。
pub fn set_riding(entity: Option<i32>) {
    let mut p = people();
    let who = p.who;
    p.riding.retain(|r| r.0 != who);
    p.riding.extend(entity.map(|e| (who, e)));
}

/// 走完这一刻现在这个玩家还坐着哪个；实体没了、不让坐了是 None。
pub fn riding() -> Option<i32> {
    let p = people();
    p.riding.iter().find(|r| r.0 == p.who).map(|r| r.1)
}

/// 换世界。现在这个人的玩家对象也换新的。
pub fn new_world() {
    let mut p = people();
    p.new_world = true;
    p.last = None;
    p.riding.clear();
    p.replace = vec![(p.who, DVec3::ZERO)];
}

/// 现在这个人重生了，旧的玩家对象停在 `at`。
pub fn replace_later(at: DVec3) {
    let mut p = people();
    let who = p.who;
    p.replace.retain(|r| r.0 != who);
    p.replace.push((who, at));
}

/// 引擎的玩家每刻事件每人一次，世界的一刻跟着这一刻里的头一个人走。
pub fn tick(tick: u64) {
    let mut p = people();
    p.leads = p.last.is_none_or(|(who, t)| t != tick || who == p.who);
    if p.leads {
        p.last = Some((p.who, tick));
    }
}

/// 现在这个人的每刻事件里要连世界的一起走。
pub fn leads() -> bool {
    people().leads
}

/// 收件人：现在这个人是 `Ok(None)`，别人是他的名字，不在场的是 `Err`。
pub fn name_of(who: u32) -> Result<Option<String>, ()> {
    let p = people();
    if who == p.who {
        return Ok(None);
    }
    p.names.iter().find(|n| n.0 == who).map(|n| Some(n.1.clone())).ok_or(())
}

pub fn methods() -> Vec<NativeMethod> {
    vec![method("playerAt", "(I)[D", player_at as *mut c_void)]
}

/// 别人在哪；不在场的是 null。
extern "system" fn player_at<'a>(mut env: Env<'a>, _: Class<'a>, who: jint) -> JDoubleArray<'a> {
    guard_obj(&mut env, |env| {
        let at = people().names.iter().find(|n| n.0 == who as u32).map(|n| n.2);
        let Some(at) = at else { return Ok(JObject::null().into()) };
        let a = env.new_double_array(3).map_err(err)?;
        env.set_double_array_region(&a, 0, &at.to_array()).map_err(err)?;
        Ok(a)
    })
}

/// 每次回调 Java 之前调。
pub fn sync(vm: &vm::Vm) -> Result<(), String> {
    let (new_world, gone, turn, replace) = {
        let mut p = people();
        let who = p.who;
        let at = p.replace.iter().position(|r| r.0 == who);
        let replace = at.map(|k| p.replace.swap_remove(k).1);
        let turn = (std::mem::replace(&mut p.java, who) != who).then_some(who);
        (std::mem::take(&mut p.new_world), std::mem::take(&mut p.gone), turn, replace)
    };
    if !new_world && gone.is_empty() && turn.is_none() && replace.is_none() {
        return Ok(());
    }
    vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.People")?;
        if new_world {
            env.call_static_method(&c, "newWorld", "()V", &[])?;
        }
        for who in gone {
            env.call_static_method(&c, "left", "(I)V", &[JValue::Int(who as i32)])?;
        }
        if let Some(who) = turn {
            env.call_static_method(&c, "turn", "(I)V", &[JValue::Int(who as i32)])?;
        }
        if let Some(at) = replace {
            env.call_static_method(&c, "replace", "(DDD)V", &[JValue::Double(at.x), JValue::Double(at.y), JValue::Double(at.z)])?;
        }
        Ok(())
    })
}
