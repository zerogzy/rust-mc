//! 走桥的物品（compat-bridge-2 design.md D7）：模组重写了的 `Item` 方法由引擎回调 Java，没重写的不进 JVM。

use crate::block::{TO_JAVA, result};
use crate::context::{self, Frame, HoldWorld};
use crate::handle::{self, Pending};
use crate::vm;
use jni::objects::{GlobalRef, JClass, JObjectArray, JValue, JValueOwned};
use sim::behavior::{BlockCtx, Hit, InteractionResult};
use sim::item::{Slot, Stack};
use sim::item_behavior::ItemBehaviour;
use sim::item_use::{FinishUse, HoverText, ItemUse, ReleaseUse};
use sim::level::Level;
use sim::mob::Mob;
use sim::player::Player;
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// 重写了哪几个方法，位置和 `rmc.bridge.Commit.ITEM_CALLED` 一一对应。
pub mod over {
    pub const FINISH: u32 = 1;
    pub const USE: u32 = 1 << 1;
    pub const USE_ON: u32 = 1 << 2;
    pub const INTERACT: u32 = 1 << 3;
    pub const HOVER: u32 = 1 << 4;
    pub const USE_TICK: u32 = 1 << 5;
    pub const RELEASE: u32 = 1 << 6;
    pub const NAME: u32 = 1 << 7;
}

thread_local! {
    /// 正在进行的吃完回调里，默认结算做过没有：抛了异常时靠它决定要不要补做。
    static CONSUMED: Cell<bool> = const { Cell::new(false) };
}

/// `super.finishUsingItem` 做过默认结算了。
pub fn consumed() {
    CONSUMED.set(true);
}

pub struct JavaItem {
    /// 完整 id，日志用。
    pub id: String,
    pub overrides: u32,
    /// 已经写过出错日志的方法。
    pub failed: AtomicU32,
}

fn class(vm: &vm::Vm) -> Result<&'static GlobalRef, String> {
    static C: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(c) = C.get() {
        return Ok(c);
    }
    let c = vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Callbacks")?;
        env.new_global_ref(&c)
    })?;
    Ok(C.get_or_init(|| c))
}

/// 调 `Callbacks` 的一个方法；`frame` 是 None 时不在世界的回调里。
pub fn call<R>(frame: Option<Frame>, f: impl FnOnce(&mut jni::JNIEnv, &JClass) -> jni::errors::Result<R>) -> Result<R, String> {
    let vm = vm::get().ok_or("JVM 没有启动")?;
    let c = class(vm)?;
    let _held = crate::people::sync(vm)?;
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    let _in = context::enter(frame.unwrap_or(Frame::Blank));
    // SAFETY：这个全局引用就是一个类，一直有效
    vm.run(|env| f(env, &unsafe { JClass::from_raw(c.as_obj().as_raw()) }))
}

/// 先查方法，免得把找不到方法时的异常当成模组抛的。进了 Java 就算抛错也由 Java 归还。
pub(crate) fn dispatch<'local>(
    env: &mut jni::JNIEnv<'local>,
    class: &JClass,
    name: &str,
    sig: &str,
    args: &[JValue],
    pending: Pending,
) -> jni::errors::Result<JValueOwned<'local>> {
    env.get_static_method_id(class, name, sig)?;
    let result = env.call_static_method(class, name, sig, args);
    if matches!(&result, Ok(_) | Err(jni::errors::Error::JavaException)) {
        pending.handoff();
    }
    result
}

fn call_int(frame: Frame, name: &str, sig: &str, args: &[JValue]) -> Result<InteractionResult, String> {
    call(Some(frame), |env, c| env.call_static_method(c, name, sig, args)?.i()).map(result)
}

impl JavaItem {
    fn has(&self, bit: u32) -> bool {
        self.overrides & bit != 0
    }

    /// 出错：一个物品的一个方法只写一次日志，之后按没重写处理。
    fn ok<T>(&self, bit: u32, name: &str, r: Result<T, String>) -> Option<T> {
        r.map_err(|e| {
            if self.failed.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
                world::log::error(format!("物品 {} 的 {name} 出错，这次按没有重写处理（同样的错以后不再写）：{e}", self.id));
            }
        })
        .ok()
    }
}

impl ItemBehaviour for JavaItem {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        if !self.has(over::FINISH) {
            f.consume();
            return f.stack();
        }
        let [yaw, pitch] = [f.player().y_rot, f.player().x_rot];
        let outer = CONSUMED.replace(false);
        let r = call(Some(Frame::finish(f)), |env, c| env.call_static_method(c, "itemFinish", "(FF)V", &[JValue::Float(yaw), JValue::Float(pitch)])?.v());
        let settled = CONSUMED.replace(outer);
        // 出错时已经做过的事不撤，默认结算没做过就补上
        if self.ok(over::FINISH, "finishUsingItem", r).is_none() && !settled {
            f.consume();
        }
        f.stack()
    }

    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        if !self.has(over::USE) {
            return u.start_consuming();
        }
        let args = [JValue::Int(u.offhand() as i32), JValue::Float(u.player().y_rot), JValue::Float(u.player().x_rot)];
        let r = call_int(Frame::using(c, u), "itemUse", "(IFF)I", &args);
        self.ok(over::USE, "use", r).unwrap_or_else(|| u.start_consuming())
    }

    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        if !self.has(over::USE_ON) {
            return InteractionResult::Pass;
        }
        let args = [
            JValue::Int(u.offhand() as i32),
            JValue::Int(hit.pos.x),
            JValue::Int(hit.pos.y),
            JValue::Int(hit.pos.z),
            JValue::Int(TO_JAVA[hit.face]),
            JValue::Double(hit.point.x),
            JValue::Double(hit.point.y),
            JValue::Double(hit.point.z),
            JValue::Bool(hit.inside as u8),
            JValue::Float(u.player().y_rot),
            JValue::Float(u.player().x_rot),
        ];
        let r = call_int(Frame::using(c, u), "itemUseOn", "(IIIIIDDDZFF)I", &args);
        self.ok(over::USE_ON, "useOn", r).unwrap_or(InteractionResult::Pass)
    }

    fn interact_living_entity(&self, c: &mut BlockCtx, u: &mut ItemUse, target: &mut Mob) -> InteractionResult {
        if !self.has(over::INTERACT) {
            return InteractionResult::Pass;
        }
        let (off, yaw, pitch) = (u.offhand() as i32, u.player().y_rot, u.player().x_rot);
        let r = call(Some(Frame::using(c, u)), |env, c| {
            let kind = env.new_string(target.kind.spec().name)?;
            let args = [
                JValue::Int(off),
                JValue::Int(target.id as i32),
                JValue::Object(&kind),
                JValue::Double(target.pos.x),
                JValue::Double(target.pos.y),
                JValue::Double(target.pos.z),
                JValue::Float(target.health),
                JValue::Float(yaw),
                JValue::Float(pitch),
            ];
            env.call_static_method(c, "itemInteract", "(IILjava/lang/String;DDDFFF)I", &args)?.i()
        })
        .map(result);
        self.ok(over::INTERACT, "interactLivingEntity", r).unwrap_or(InteractionResult::Pass)
    }

    fn on_use_tick(&self, s: &Stack, p: &Player, lv: &mut Level, left: u32) {
        if !self.has(over::USE_TICK) {
            return;
        }
        let mut pending = Pending::default();
        let r = handle::held(Some(s), &mut pending).and_then(|n| {
            let [id, count, damage, data] = n.map(JValue::Int);
            let args = [id, count, damage, data, JValue::Int(left as i32), JValue::Float(p.y_rot), JValue::Float(p.x_rot)];
            let mut h = HoldWorld { player: p, lv, stack: Some(s.clone()) };
            call(Some(Frame::hold(&mut h)), |env, c| {
                dispatch(env, c, "itemUseTick", "(IIIIIFF)V", &args, pending)?.v()
            })
        });
        self.ok(over::USE_TICK, "onUseTick", r);
    }

    /// 用满了的是 `finishUsingItem`，提前松手的是 `releaseUsing`；Java 那边按 `getUseDuration` 分（design.md D4）。
    fn release_using(&self, r: &mut ReleaseUse) {
        if !self.has(over::RELEASE | over::FINISH) {
            return;
        }
        let args = [JValue::Int(r.used() as i32), JValue::Float(r.player().y_rot), JValue::Float(r.player().x_rot)];
        let out = call(Some(Frame::release(r)), |env, c| env.call_static_method(c, "itemRelease", "(IFF)V", &args)?.v());
        self.ok(over::RELEASE, "releaseUsing", out);
    }

    fn name(&self, s: &Stack) -> Option<String> {
        if !self.has(over::NAME) {
            return None;
        }
        let mut pending = Pending::default();
        let r = handle::held(Some(s), &mut pending).and_then(|n| {
            let args = n.map(JValue::Int);
            call(None, |env, c| {
                let o = dispatch(env, c, "itemName", "(IIII)Ljava/lang/String;", &args, pending)?.l()?;
                if o.is_null() { Ok(None) } else { Ok(Some(String::from(env.get_string(&o.into())?))) }
            })
        });
        self.ok(over::NAME, "getName", r).flatten()
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        if !self.has(over::HOVER) {
            return;
        }
        let r = call(None, |env, c| {
            let args = [JValue::Int(s.id as i32), JValue::Int(s.count as i32), JValue::Int(s.damage as i32), JValue::Bool(t.shift() as u8)];
            let a: JObjectArray = env.call_static_method(c, "itemHover", "(IIIZ)[Ljava/lang/String;", &args)?.l()?.into();
            vm::strings(env, &a)
        });
        for l in lines(&self.ok(over::HOVER, "appendHoverText", r).unwrap_or_default()) {
            match l.key {
                true => t.translatable_args(l.text, &l.args, l.color),
                false => t.literal(l.text, l.color),
            }
        }
    }
}

struct Line<'a> {
    /// 文字是翻译键。
    key: bool,
    color: u32,
    text: &'a str,
    args: Vec<&'a str>,
}

/// Java 给的一串文字：每行是 "k" 或 "t"、颜色（十进制 ARGB）、文字、参数个数、各个参数。
fn lines(v: &[String]) -> Vec<Line<'_>> {
    let (mut out, mut rest) = (Vec::new(), v);
    while let [kind, color, text, n, tail @ ..] = rest {
        let n = n.parse::<usize>().unwrap_or(0).min(tail.len());
        out.push(Line { key: kind == "k", color: color.parse::<i32>().unwrap_or(-1) as u32, text, args: tail[..n].iter().map(String::as_str).collect() });
        rest = &tail[n..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_lines_split() {
        let v = ["k", "-1", "a.b", "2", "x", "y", "t", "-5592406", "字", "0"].map(String::from);
        let l = lines(&v);
        assert_eq!(l.len(), 2);
        assert!(l[0].key && l[0].args == ["x", "y"] && l[0].color == 0xFFFF_FFFF);
        assert!(!l[1].key && l[1].text == "字" && l[1].args.is_empty() && l[1].color == sim::item_use::GRAY);
    }
}
