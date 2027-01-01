//! 走桥的菜单和界面（compat-bridge-3 design.md D5、D6）。菜单、界面的对象在 Java 的 `rmc.bridge.Menus`，服务端、客户端
//! 各有自己的，每个人一次只有一个。

use crate::be::{self, PER_SLOT};
use crate::block::{self, Call};
use crate::context::{self, Frame, World};
use crate::handle::Pending;
use crate::item;
use crate::native::{Class, Env, err, guard, guard_or, text};
use crate::vm::{method, strings};
use glam::{DVec3, IVec3};
use jni::{JNIEnv, NativeMethod};
use jni::objects::{JIntArray, JObjectArray, JString, JValue};
use jni::sys::{jboolean, jfloat, jint};
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuPainter, MenuPart, MenuScreen, MenuScreenRegistrar};
use sim::behavior::BlockCtx;
use sim::hooks::Registrar;
use sim::item::{Slot, Stack};
use sim::menu::{MenuKey, MenuLogic, MenuSlot, MenuType};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};

/// 注册过的菜单类型：完整 id → 句柄。
static KEYS: Mutex<Vec<(String, MenuKey)>> = Mutex::new(Vec::new());

/// 注册一种菜单：规则和界面都现问 Java。Java 那边没有登记界面的，在 `openMenu` 时就不打开。
pub fn register(r: &mut Registrar, path: &str) {
    let id: Arc<str> = format!("{}:{path}", r.mod_id()).into();
    let key = r.menu_type(path, MenuType::of_logic(Arc::new(JavaMenu { id: id.clone() })));
    r.menu_screen(key, MenuScreen::painted(Arc::new(JavaScreen { id: id.clone() })));
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).push((id.to_string(), key));
}

/// 出错：同一种菜单（完整 id）的同一个方法只写一次。
fn failed(id: &str, what: &str, e: &str) {
    static SAID: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let key = (id.to_string(), what.to_string());
    if !said.contains(&key) {
        world::log::error(format!("菜单 {id} 的 {what} 出错（同样的错以后不再写）：{e}"));
        said.push(key);
    }
}

/// Java 给的 int 数组；null 是 None。
fn ints(env: &mut JNIEnv, a: JIntArray) -> jni::errors::Result<Option<Vec<i32>>> {
    if a.is_null() {
        return Ok(None);
    }
    let mut v = vec![0; env.get_array_length(&a)? as usize];
    env.get_int_array_region(&a, 0, &mut v)?;
    Ok(Some(v))
}

/// 调一个拿菜单 id、返回 int 数组的 `Callbacks` 方法。
fn ask(name: &str, id: &str) -> Result<Option<Vec<i32>>, String> {
    item::call(None, |env, c| {
        let s = env.new_string(id)?;
        let a = env.call_static_method(c, name, "(Ljava/lang/String;)[I", &[JValue::Object(&s)])?.l()?;
        ints(env, a.into())
    })
}

/// 不经过方块，让 Java 那边直接打开一种登记过界面的菜单；接着像平常一样用 [`MenuType`] 和 [`MenuScreen`] 打开界面。
/// 给测试视图用：有的 jar 登记了菜单，但没有方块打开它。没有这种菜单、出错（写日志）时返回 false。
pub fn show_menu(id: &str) -> bool {
    let r = item::call(None, |env, c| {
        let s = env.new_string(id)?;
        env.call_static_method(c, "showMenu", "(Ljava/lang/String;)Z", &[JValue::Object(&s)])?.z()
    });
    r.unwrap_or_else(|e| {
        failed(id, "构造函数", &e);
        false
    })
}

/// `id` 是完整的 id：客户端按它另造一个菜单（openspec 变更 bridge-threading，design.md D9）。
struct JavaMenu {
    id: Arc<str>,
}

impl JavaMenu {
    fn accepts(&self, index: usize, s: &Stack) -> u8 {
        let mut pending = Pending::default();
        let accepted = be::numbers(Some(s), &mut pending).and_then(|n| {
            let [id, count, damage, tag, data] = n.map(JValue::Int);
            let args = [JValue::Int(index as i32), id, count, damage, tag, data];
            item::call(None, |env, c| {
                item::dispatch(env, c, "menuAccepts", "(IIIIII)I", &args, pending)?.i()
            })
        });
        accepted.unwrap_or_else(|e| {
            failed(&self.id, "mayPlace", &e);
            0
        }).clamp(0, 255) as u8
    }
}

impl MenuLogic for JavaMenu {
    fn slots(&self) -> Option<Vec<MenuSlot>> {
        match ask("menuSlots", &self.id) {
            Ok(v) => Some(v?.chunks_exact(4).map(|s| {
                let (k, x, y) = (s[1] as u8, s[2] as i16, s[3] as i16);
                if s[0] == 0 { MenuSlot::container(k, x, y) } else { MenuSlot::player(k, x, y) }
            }).collect()),
            Err(e) => {
                failed(&self.id, "slots", &e);
                None
            }
        }
    }

    fn may_place(&self, index: usize, s: &Stack) -> bool {
        self.accepts(index, s) > 0
    }

    fn max(&self, index: usize, s: &Stack) -> u8 {
        self.accepts(index, s)
    }

    fn quick_move(&self, index: usize, slots: &mut [Slot]) {
        let done = (|| {
            let mut pending = Pending::default();
            let mut before = Vec::with_capacity(slots.len() * PER_SLOT);
            for s in slots.iter() {
                before.extend(be::numbers(s.as_ref(), &mut pending)?);
            }
            let v = item::call(None, |env, c| {
                let a = env.new_int_array(before.len() as i32)?;
                env.set_int_array_region(&a, 0, &before)?;
                let args = [JValue::Int(index as i32), JValue::Object(&a)];
                let a = item::dispatch(env, c, "menuQuickMove", "(I[I)[Ljava/lang/Object;", &args, pending)?.l()?;
                let n = env.get_object_array_element(JObjectArray::from(a), 0)?;
                let Some(v) = ints(env, n.into())? else { return Ok(None) };
                // 返回的数组还引用着，句柄这时候都有效
                Ok(Some(v.chunks_exact(PER_SLOT).map(be::stack).collect::<Result<Vec<_>, _>>()))
            })?;
            let v = v.ok_or("没有返回格子")??;
            if v.len() != slots.len() {
                return Err(format!("返回了 {} 格，要 {}", v.len(), slots.len()));
            }
            Ok(v)
        })();
        match done {
            Ok(v) => slots.clone_from_slice(&v),
            // 这一下当没点
            Err(e) => failed(&self.id, "quickMoveStack", &e),
        }
    }

    fn still_valid(&self, c: &mut BlockCtx, eye: DVec3, _creative: bool) -> bool {
        let args = [JValue::Double(eye.x), JValue::Double(eye.y), JValue::Double(eye.z)];
        block::call(Call::StillValid, Frame::edit(c), &args).map_or_else(
            |e| {
                failed(&self.id, "stillValid", &e);
                false
            },
            |v| v != 0,
        )
    }
}

// ---------------- 界面 ----------------

/// 一段文字：是不是翻译键、键或文字、参数。
struct Part {
    key: bool,
    text: String,
    args: Vec<String>,
}

/// Java 画的一笔，坐标是整个窗口的。
enum Op {
    Blit { texture: String, at: [i32; 2], uv: [f32; 2], size: [i32; 2], whole: [i32; 2], color: u32 },
    Sprite { sprite: String, at: [i32; 2], size: [i32; 2], color: u32 },
    Fill([i32; 4], u32),
    Text { parts: Vec<Part>, at: [i32; 2], color: u32, shadow: bool },
}

thread_local! {
    /// 这一帧画的。
    static OPS: RefCell<Vec<Op>> = const { RefCell::new(Vec::new()) };
    /// 画到第几笔时轮到格子；Java 的界面没调基类的话一直是 None，全算格子下面的。
    static SLOTS_AT: Cell<Option<usize>> = const { Cell::new(None) };
    /// 正在画的那个 `GuiGraphics`，量字宽用；只在 [`JavaScreen::draw`] 调 Java 的期间有。
    static GFX: Cell<Option<*mut (dyn GuiGraphics + 'static)>> = const { Cell::new(None) };
}

fn say(g: &mut dyn GuiGraphics, parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| if p.key { g.translate(&p.text, &p.args.iter().map(String::as_str).collect::<Vec<_>>()) } else { p.text.clone() })
        .collect()
}

fn play(g: &mut dyn GuiGraphics, ops: &[Op]) {
    for op in ops {
        match op {
            Op::Blit { texture, at, uv, size, whole, color } => g.blit(texture, at[0], at[1], uv[0], uv[1], size[0], size[1], whole[0], whole[1], *color),
            Op::Sprite { sprite, at, size, color } => g.blit_sprite(sprite, at[0], at[1], size[0], size[1], *color),
            Op::Fill([x0, y0, x1, y1], color) => g.fill(*x0, *y0, *x1, *y1, *color),
            Op::Text { parts, at, color, shadow } => {
                let s = say(g, parts);
                g.text(&s, at[0], at[1], *color, *shadow);
            }
        }
    }
}

/// `id` 见 [`JavaMenu`]。
struct JavaScreen {
    id: Arc<str>,
}

impl MenuPainter for JavaScreen {
    fn open(&self) -> Option<(i32, i32)> {
        match ask("screenOpen", &self.id) {
            Ok(v) => v.map(|v| (v[0], v[1])),
            Err(e) => {
                failed(&self.id, "界面构造函数", &e);
                None
            }
        }
    }

    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let MenuPart::Below { mouse, partial } = part else {
            let ops = OPS.take();
            return play(g, &ops[SLOTS_AT.get().unwrap_or(ops.len())..]);
        };
        struct Leave;
        impl Drop for Leave {
            fn drop(&mut self) {
                GFX.set(None);
            }
        }
        OPS.take();
        SLOTS_AT.set(None);
        let args = [JValue::Int(g.gui_width()), JValue::Int(g.gui_height()), JValue::Int(mouse.0), JValue::Int(mouse.1), JValue::Float(partial)];
        // SAFETY：只改生命期。指针只在下面这次调用期间放着，同一线程，期间不碰 `g`
        GFX.set(Some(unsafe { std::mem::transmute::<*mut (dyn GuiGraphics + '_), *mut (dyn GuiGraphics + 'static)>(std::ptr::from_mut(g)) }));
        let r = {
            let _leave = Leave;
            block::call(Call::ScreenPaint, None, &args)
        };
        if let Err(e) = r {
            failed(&self.id, "界面", &e);
        }
        OPS.with_borrow(|ops| play(g, &ops[..SLOTS_AT.get().unwrap_or(ops.len())]));
    }

    /// 客户端的菜单跟着界面收掉；服务端的由方块实体的"关上"回调收拾（[`be::closed`]）。
    fn close(&self) {
        OPS.take();
        SLOTS_AT.set(None);
        if crate::people::ticks_world() {
            return;
        }
        if let Err(e) = item::call(None, |env, c| env.call_static_method(c, "screenClose", "()V", &[])?.v()) {
            failed(&self.id, "removed", &e);
        }
    }
}

// ---------------- Java → 引擎 ----------------

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("openContainer", "(III)Z", open_container as *mut c_void),
        method("openMenu", "(IIILjava/lang/String;)Z", open_menu as *mut c_void),
        method("guiBlit", "(Ljava/lang/String;IIFFIIIII)V", gui_blit as *mut c_void),
        method("guiSprite", "(Ljava/lang/String;IIIII)V", gui_sprite as *mut c_void),
        method("guiFill", "(IIIII)V", gui_fill as *mut c_void),
        method("guiText", "([Ljava/lang/String;IIIZ)V", gui_text as *mut c_void),
        method("guiSlots", "()V", gui_slots as *mut c_void),
        method("guiWidth", "([Ljava/lang/String;)I", gui_width as *mut c_void),
    ]
}

/// 右键的回调里打开界面；这一格没有模组方块实体、不在能写世界的回调里时返回 false。
fn open(p: IVec3, f: impl FnOnce(&mut BlockCtx)) -> Result<jboolean, String> {
    context::with(|w| {
        let (World::Edit(c) | World::Use(c, _)) = w else { return Ok(0) };
        if sim::block_entity::of_state(c.get(p)).is_none() {
            return Ok(0);
        }
        f(c);
        Ok(1)
    })
}

extern "system" fn open_container<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> jboolean {
    guard(&mut env, |_| {
        let p = IVec3::new(x, y, z);
        open(p, |c| c.open_container(p))
    })
}

extern "system" fn open_menu<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, ty: JString<'a>) -> jboolean {
    guard(&mut env, |env| {
        let (p, id) = (IVec3::new(x, y, z), text(env, &ty)?);
        let key = KEYS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.0 == id).map(|k| k.1);
        let key = key.ok_or_else(|| format!("菜单类型 {id} 没有注册到引擎"))?;
        open(p, |c| c.open_menu(p, key))
    })
}

fn push(op: Op) {
    OPS.with_borrow_mut(|o| o.push(op));
}

#[allow(clippy::too_many_arguments)]
extern "system" fn gui_blit<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    texture: JString<'a>,
    x: jint,
    y: jint,
    u: jfloat,
    v: jfloat,
    w: jint,
    h: jint,
    tw: jint,
    th: jint,
    color: jint,
) {
    guard(&mut env, |env| {
        push(Op::Blit { texture: text(env, &texture)?, at: [x, y], uv: [u, v], size: [w, h], whole: [tw, th], color: color as u32 });
        Ok(())
    })
}

#[allow(clippy::too_many_arguments)]
extern "system" fn gui_sprite<'a>(mut env: Env<'a>, _: Class<'a>, sprite: JString<'a>, x: jint, y: jint, w: jint, h: jint, color: jint) {
    guard(&mut env, |env| {
        push(Op::Sprite { sprite: text(env, &sprite)?, at: [x, y], size: [w, h], color: color as u32 });
        Ok(())
    })
}

extern "system" fn gui_fill<'a>(_: Env<'a>, _: Class<'a>, x0: jint, y0: jint, x1: jint, y1: jint, color: jint) {
    push(Op::Fill([x0, y0, x1, y1], color as u32));
}

/// `Texts.parts` 的一串：每段是 "k" 或 "t"、文字、参数个数、各个参数。
fn parts(all: Vec<String>) -> Result<Vec<Part>, String> {
    let mut it = all.into_iter();
    let mut out = Vec::new();
    while let Some(kind) = it.next() {
        let text = it.next().ok_or("文字少了内容")?;
        let n: usize = it.next().and_then(|n| n.parse().ok()).ok_or("文字少了参数个数")?;
        let args: Vec<String> = it.by_ref().take(n).collect();
        if args.len() != n {
            return Err("文字少了参数".into());
        }
        out.push(Part { key: kind == "k", text, args });
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
extern "system" fn gui_text<'a>(mut env: Env<'a>, _: Class<'a>, all: JObjectArray<'a>, x: jint, y: jint, color: jint, shadow: jboolean) {
    guard(&mut env, |env| {
        let parts = parts(strings(env, &all).map_err(err)?)?;
        push(Op::Text { parts, at: [x, y], color: color as u32, shadow: shadow != 0 });
        Ok(())
    })
}

extern "system" fn gui_slots<'a>(_: Env<'a>, _: Class<'a>) {
    SLOTS_AT.set(Some(OPS.with_borrow(Vec::len)));
}

extern "system" fn gui_width<'a>(mut env: Env<'a>, _: Class<'a>, all: JObjectArray<'a>) -> jint {
    guard_or(&mut env, -1, |env| {
        let Some(g) = GFX.get() else { return Ok(-1) };
        let parts = parts(strings(env, &all).map_err(err)?)?;
        // SAFETY：`JavaScreen::draw` 正停在这次调用上，那边的借用这期间不用；这里用完就还
        let g = unsafe { &mut *g };
        let s = say(g, &parts);
        Ok(g.text_width(&s))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_parts() {
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let p = parts(v(&["k", "a.b", "2", "x", "y", "t", "字", "0"])).unwrap();
        assert_eq!(p.len(), 2);
        assert!(p[0].key && !p[1].key);
        assert_eq!(p[0].args, ["x", "y"]);
        assert!(parts(v(&["k", "a", "3", "x"])).is_err());
        assert!(parts(v(&["k"])).is_err());
    }
}
