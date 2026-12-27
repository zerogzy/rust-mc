//! 走桥的物品（compat-bridge-2 design.md D7）：模组重写了的 `Item` 方法由引擎回调 Java，没重写的不进 JVM。

use crate::block::{TO_JAVA, result};
use crate::context::{self, Frame};
use crate::vm;
use jni::objects::{GlobalRef, JClass, JObjectArray, JValue};
use sim::behavior::{BlockCtx, Hit, InteractionResult};
use sim::item::{Slot, Stack};
use sim::item_behavior::ItemBehaviour;
use sim::item_use::{FinishUse, HoverText, ItemUse};
use sim::mob::Mob;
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
    let _in = frame.map(context::enter);
    // SAFETY：这个全局引用就是一个类，一直有效
    vm.run(|env| f(env, &unsafe { JClass::from_raw(c.as_obj().as_raw()) }))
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
