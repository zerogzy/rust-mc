//! 走桥模组的网络包接上引擎的模组消息（openspec 变更 bridge-payloads）。两边只传内容的字节，Java 的对象在收的那一端解出来。

use crate::context::{self, EventWorld, Frame};
use crate::native::{Class, Env, err, guard, text};
use crate::vm::{self, method};
use glam::DVec3;
use jni::NativeMethod;
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jdouble, jint};
use sim::hooks::{Actor, But, Ctx, LatePayloads, Payload, PayloadFlow, PayloadTarget, PayloadType, PayloadValue};
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use world::Identifier;

/// 一条消息的内容。
struct Message {
    bytes: Vec<u8>,
    /// 网络上收来的，解码时就解出了对象；同一个进程里送的到处理时才解。
    object: Option<GlobalRef>,
}

/// 登记过的，下标就是 Java 那边的编号（`rmc.bridge.Payloads`）。
static KINDS: Mutex<Vec<Payload<Message>>> = Mutex::new(Vec::new());
static LATE: OnceLock<LatePayloads> = OnceLock::new();

fn kinds() -> MutexGuard<'static, Vec<Payload<Message>>> {
    KINDS.lock().unwrap_or_else(|e| e.into_inner())
}

/// 第一个走桥的模组注册时调：之后登记的包都进这一份消息表。
pub fn keep(late: LatePayloads) {
    let _ = LATE.set(late);
}

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("registerPayload", "(Ljava/lang/String;Ljava/lang/String;ZI)I", register as *mut c_void),
        method("sendPayload", "(III[BDDDD)V", send as *mut c_void),
    ]
}

fn class(vm: &vm::Vm) -> Result<&'static GlobalRef, String> {
    static C: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(c) = C.get() {
        return Ok(c);
    }
    let c = vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Payloads")?;
        env.new_global_ref(&c)
    })?;
    Ok(C.get_or_init(|| c))
}

/// 在 `Payloads` 类上跑一段。
fn enter<R>(f: impl FnOnce(&mut Env, &JClass) -> jni::errors::Result<R>) -> Result<R, String> {
    let vm = vm::get().ok_or("JVM 没有启动")?;
    let c = class(vm)?;
    // SAFETY：这个全局引用就是一个类，一直有效
    vm.run(|env| f(env, &unsafe { JClass::from_raw(c.as_obj().as_raw()) }))
}

fn decode(kind: i32, bytes: &[u8]) -> Result<PayloadValue, String> {
    let object = enter(|env, c| {
        let b = env.byte_array_from_slice(bytes)?;
        let o = env.call_static_method(c, "decode", "(I[B)Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload;", &[JValue::Int(kind), JValue::Object(&b)])?.l()?;
        env.new_global_ref(&o)
    })?;
    Ok(Arc::new(Message { bytes: bytes.to_vec(), object: Some(object) }))
}

/// 交给 Java 的处理器。处理器自己的异常 Java 那边写日志，到这里的是桥的问题。
fn handle(kind: i32, name: Identifier, server: bool, value: &PayloadValue, look: [f32; 2]) {
    let Some(m) = value.downcast_ref::<Message>() else { return };
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    let ready = vm::get().ok_or("JVM 没有启动".to_string()).and_then(crate::people::sync);
    let done = ready.and_then(|_held| enter(|env, c| {
        let null = JObject::null();
        let object = m.object.as_ref().map_or(&null, |o| o.as_obj());
        let bytes = env.byte_array_from_slice(&m.bytes)?;
        let args = [JValue::Int(kind), JValue::Bool(server as jboolean), JValue::Object(object), JValue::Object(&bytes), JValue::Float(look[0]), JValue::Float(look[1])];
        env.call_static_method(c, "handle", "(IZLnet/minecraft/network/protocol/common/custom/CustomPacketPayload;[BFF)V", &args)?;
        Ok(())
    }));
    if let Err(e) = done {
        world::log::error(format!("兼容桥：处理网络包 {name} 出错：{e}"));
    }
}

fn on_server(kind: i32, name: Identifier, value: &PayloadValue, actor: &Actor, ctx: &mut Ctx) {
    let mut w = EventWorld::new(ctx, Some(actor));
    let _in = context::enter(Frame::event(&mut w));
    handle(kind, name, true, value, [actor.player.y_rot, actor.player.x_rot]);
}

/// `flow`：0 发往服务端，1 发往客户端，2 两个方向。返回编号。
extern "system" fn register<'a>(mut env: Env<'a>, _: Class<'a>, name: JString<'a>, version: JString<'a>, optional: jboolean, flow: jint) -> jint {
    guard(&mut env, |env| {
        let name = Identifier::parse(&text(env, &name)?).map_err(|e| e.0.to_string())?;
        let version = text(env, &version)?;
        let late = LATE.get().ok_or("还不能登记网络包")?;
        let mut all = kinds();
        let kind = all.len() as i32;
        let flow = match flow {
            0 => PayloadFlow::ToServer,
            1 => PayloadFlow::ToClient,
            _ => PayloadFlow::Both,
        };
        let p = late.register(PayloadType {
            name,
            version,
            optional: optional != 0,
            at_once: false,
            split: false,
            supersedes: None,
            flow,
            encode: Arc::new(|v| v.downcast_ref::<Message>().map(|m| m.bytes.clone()).ok_or_else(|| "内容的类型和登记的不一样".to_string())),
            decode: Arc::new(move |b| decode(kind, b)),
            on_server: flow.to_server().then(|| Box::new(move |v: &PayloadValue, who: &Actor, ctx: &mut Ctx| on_server(kind, name, v, who, ctx)) as _),
            on_client: flow.to_client().then(|| Box::new(move |v: &PayloadValue| handle(kind, name, false, v, [0.0; 2])) as _),
        })?;
        all.push(p);
        Ok(kind)
    })
}

/// `to` 的编号和 `Payloads` 里的一致；加 8 是除了 `who`。`r` 只有附近用。
#[allow(clippy::too_many_arguments)]
extern "system" fn send<'a>(mut env: Env<'a>, _: Class<'a>, kind: jint, to: jint, who: jint, bytes: JByteArray<'a>, x: jdouble, y: jdouble, z: jdouble, r: jdouble) {
    guard(&mut env, |env| {
        // 客户端的预测里玩家对象还是 ServerPlayer，模组可能照着发；发给客户端的只有服务端能发，它还会再做一遍
        if crate::people::client_side() && to & 7 != 0 {
            return Ok(());
        }
        let bytes = env.convert_byte_array(&bytes).map_err(err)?;
        let p = usize::try_from(kind).ok().and_then(|k| kinds().get(k).cloned()).ok_or_else(|| format!("没有编号是 {kind} 的网络包"))?;
        let m = Message { bytes, object: None };
        // 不在场的人：发给他的不发，除了他的没有人要除
        let who = crate::people::name_of(who as u32);
        let but = who.clone().ok().filter(|_| to & 8 != 0).map(|n| n.map_or(But::Sender, But::Player));
        let around = |radius| PayloadTarget::Around { at: DVec3::new(x, y, z), radius, but: but.clone() };
        match to & 7 {
            0 => p.send_to_server(m),
            1 => {
                if let Ok(n) = who {
                    p.send_to(n.map_or(PayloadTarget::Sender, PayloadTarget::Player), m);
                }
            }
            2 => p.send_to_all_players(m),
            3 => p.send_to(around(Some(r)), m),
            4 => p.send_to(around(None), m),
            _ => return Err(format!("没有编号是 {to} 的收件人")),
        }
        Ok(())
    })
}
