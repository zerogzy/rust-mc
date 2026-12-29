//! 现在办的是谁的事（openspec 变更 bridge-players）。Java 那边每个玩家一份玩家对象、菜单（`rmc.bridge.People`），座位记在这里。
//! 换人只在这边记一笔，下一次进 JVM 之前才告诉 Java（[`sync`]），没有回调就不为它进 JVM。
//!
//! 服务端和客户端可能各在一条线程上（openspec 变更 bridge-threads）：现在是谁每条线程各记各的，Java 那边只有一份，
//! 所以从 [`sync`] 到这次调用结束别的线程等着。

use crate::native::{Class, Env, err, guard_obj};
use crate::vm::{self, Held, method};
use glam::DVec3;
use jni::NativeMethod;
use jni::objects::{JDoubleArray, JObject, JValue};
use jni::sys::jint;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

/// 全部线程共用的。
struct People {
    /// Java 那边现在是谁。拿着 [`Held`] 才改。
    java: u32,
    /// 见过的人的名字，和最近一次轮到他时他在哪。
    names: Vec<(u32, String, DVec3)>,
    /// 走了、Java 那边还没收掉的。
    gone: Vec<u32>,
    /// 重生、进世界以后还没换的玩家对象：旧的停在哪。
    replace: Vec<(u32, DVec3)>,
    /// 换了世界，Java 那边上一个世界的方块实体、菜单、实体还没清（compat-bridge-3 design.md D3）。
    new_world: bool,
}

static PEOPLE: Mutex<People> = Mutex::new(People { java: sim::mob::PLAYER, names: Vec::new(), gone: Vec::new(), replace: Vec::new(), new_world: false });

/// 这条线程自己的。
struct Here {
    /// 现在是谁：玩家的实体编号。没人告诉过的时候是单人的那个。
    who: u32,
    /// 谁坐着哪个 Java 实体。
    riding: Vec<(u32, i32)>,
    /// 上一次走世界的一刻的是谁、哪一刻，见 [`tick`]。
    last: Option<(u32, u64)>,
    /// 现在这个人的每刻事件里要不要连世界的一起走。
    leads: bool,
    /// 见 [`set_role`]。
    role: Role,
    /// 见 [`predicting`]。
    predicting: bool,
}

thread_local! {
    static HERE: RefCell<Here> = const { RefCell::new(Here { who: sim::mob::PLAYER, riding: Vec::new(), last: None, leads: true, role: Role::Server, predicting: false }) };
}

fn people() -> MutexGuard<'static, People> {
    PEOPLE.lock().unwrap_or_else(|e| e.into_inner())
}

fn here<R>(f: impl FnOnce(&mut Here) -> R) -> R {
    HERE.with_borrow_mut(f)
}

/// 一条引擎线程在模组眼里是哪一种（openspec 变更 bridge-threading，design.md D1）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// 走世界的那一条：在 `SidedThreadGroups.SERVER` 里，每刻的事件、模组的实体都跟着它走。
    Server,
    /// 客户端：不发每刻的事件，不走模组的实体，不管服务端在哪。
    ///
    /// `beside` = 服务端在同一个进程的另一条线程上：换世界、重生、走人只听那一条的。不是的话这个进程里没有服务端，
    /// 谁在场由客户端自己记，不然预测里的回调找不到玩家对象。
    Client { beside: bool },
}

/// 说明这条线程是哪一种，不说的算服务端。要在它第一次进 Java 之前说：已经附着的线程换成另一种时重新附着，
/// Java 那边会是一个新的 `Thread` 对象。不能在 Java 的回调里调。
pub fn set_role(role: Role) {
    let was = here(|h| std::mem::replace(&mut h.role, role));
    if (was == Role::Server) != (role == Role::Server) {
        crate::vm::reattach();
    }
}

pub fn role() -> Role {
    here(|h| h.role)
}

/// 这条线程现在办的是谁的事。
pub fn who() -> u32 {
    here(|h| h.who)
}

/// 每刻的事件和模组的实体归不归这条线程走。
pub fn ticks_world() -> bool {
    role() == Role::Server
}

/// 谁在场归同一个进程里的另一条线程记。
pub fn following() -> bool {
    role() == Role::Client { beside: true }
}

/// 丢掉时预测结束。
pub struct Predicting {
    before: bool,
    /// 说的是这条线程，不能拿到别的线程去丢。
    _here: std::marker::PhantomData<*const ()>,
}

impl Drop for Predicting {
    fn drop(&mut self) {
        here(|h| h.predicting = self.before);
    }
}

/// 从现在到返回值丢掉，这条线程的回调是客户端先做一遍的预测：模组拿到的世界是 `ClientLevel`，`isClientSide()` 是 true，
/// 原版只在服务端调的不调。服务端还会再做一遍，算数的是那一遍。
#[must_use]
pub fn predicting() -> Predicting {
    Predicting { before: here(|h| std::mem::replace(&mut h.predicting, true)), _here: std::marker::PhantomData }
}

pub fn client_side() -> bool {
    here(|h| h.predicting)
}

/// 告诉引擎的那一个。
pub struct Bridge;

impl sim::hooks::Riders for Bridge {
    fn turn(&self, who: u32, name: &str, at: DVec3) {
        let follows = here(|h| {
            h.who = who;
            h.role == Role::Client { beside: true }
        });
        let mut p = people();
        match p.names.iter_mut().find(|n| n.0 == who) {
            // 客户端的位置是预测的
            Some(_) if follows => {}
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
        let follows = here(|h| {
            h.riding.retain(|r| r.0 != who);
            h.role == Role::Client { beside: true }
        });
        if follows {
            return;
        }
        let mut p = people();
        p.names.retain(|n| n.0 != who);
        p.replace.retain(|r| r.0 != who);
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
    here(|h| {
        let who = h.who;
        h.riding.retain(|r| r.0 != who);
        h.riding.extend(entity.map(|e| (who, e)));
    });
}

/// 走完这一刻现在这个玩家还坐着哪个；实体没了、不让坐了是 None。
pub fn riding() -> Option<i32> {
    here(|h| h.riding.iter().find(|r| r.0 == h.who).map(|r| r.1))
}

/// 换世界。现在这个人的玩家对象也换新的。
pub fn new_world() {
    let who = here(|h| {
        h.last = None;
        h.riding.clear();
        h.who
    });
    let mut p = people();
    p.new_world = true;
    p.replace = vec![(who, DVec3::ZERO)];
}

/// 现在这个人重生了，旧的玩家对象停在 `at`。
pub fn replace_later(at: DVec3) {
    let who = here(|h| h.who);
    let mut p = people();
    p.replace.retain(|r| r.0 != who);
    p.replace.push((who, at));
}

/// 引擎的玩家每刻事件每人一次，世界的一刻跟着这一刻里的头一个人走。
pub fn tick(tick: u64) {
    here(|h| {
        h.leads = h.role == Role::Server && h.last.is_none_or(|(who, t)| t != tick || who == h.who);
        if h.leads {
            h.last = Some((h.who, tick));
        }
    });
}

/// 现在这个人的每刻事件里要连世界的一起走。
pub fn leads() -> bool {
    here(|h| h.leads)
}

/// 收件人：现在这个人是 `Ok(None)`，别人是他的名字，不在场的是 `Err`。
pub fn name_of(who: u32) -> Result<Option<String>, ()> {
    if who == here(|h| h.who) {
        return Ok(None);
    }
    people().names.iter().find(|n| n.0 == who).map(|n| Some(n.1.clone())).ok_or(())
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

/// 每次回调 Java 之前调，换成这条线程现在的那个人。返回的拿到调用结束，这之前别的线程换不了人。
pub fn sync(vm: &vm::Vm) -> Result<Held, String> {
    let held = vm::hold();
    let who = here(|h| h.who);
    let (new_world, gone, turn, replace) = {
        let mut p = people();
        let at = p.replace.iter().position(|r| r.0 == who);
        let replace = at.map(|k| p.replace.swap_remove(k).1);
        let turn = (std::mem::replace(&mut p.java, who) != who).then_some(who);
        (std::mem::take(&mut p.new_world), std::mem::take(&mut p.gone), turn, replace)
    };
    if !new_world && gone.is_empty() && turn.is_none() && replace.is_none() {
        return Ok(held);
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
    })?;
    Ok(held)
}
