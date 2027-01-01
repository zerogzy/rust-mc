//! 走桥的方块实体（compat-bridge-3 design.md D3、D4）：引擎是主，Java 的 `rmc.bridge.BlockEntities` 是副本。
//! 本地方法的签名和 `rmc.bridge.Native` 一一对应。

use crate::block::{self, Call};
use crate::context::{self, Frame, World};
use crate::handle;
use crate::native::{Class, Env, err, guard, guard_obj, int_array, item, read_only, text};
use crate::vm::method;
use glam::IVec3;
use jni::NativeMethod;
use jni::objects::{JIntArray, JObject, JString, JValue};
use jni::sys::jint;
use sim::behavior::BlockCtx;
use sim::block_entity::{BlockEntityData, Tag};
use sim::item::{Slot, Stack};
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use world::BlockId;
use world::blocks::reg;

/// 一格东西是几个数：物品编号或 -1、数量、磨损、`tag`、数据的句柄（[`handle`]）。
pub const PER_SLOT: usize = 5;

/// 方块实体上模组自己的数据：Java 的 `saveAdditional` 写出来的，引擎只存不看。
#[derive(Clone, Debug)]
pub struct JavaData {
    /// 每建一个换一个，Java 靠它认出缓存的对象是不是还在的那个。不进存档。
    number: i32,
    tag: Tag,
}

impl Default for JavaData {
    fn default() -> Self {
        static NEXT: AtomicI32 = AtomicI32::new(0);
        Self { number: NEXT.fetch_add(1, Ordering::Relaxed), tag: Tag::new() }
    }
}

impl PartialEq for JavaData {
    fn eq(&self, o: &Self) -> bool {
        self.tag == o.tag
    }
}

impl BlockEntityData for JavaData {
    fn load_additional(&mut self, input: &Tag) {
        self.tag = input.clone();
    }
    fn save_additional(&self, output: &mut Tag) {
        output.extend(self.tag.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
}

pub(crate) fn numbers(s: Option<&Stack>, pending: &mut handle::Pending) -> Result<[i32; PER_SLOT], String> {
    match s {
        Some(s) => Ok([s.id as i32, s.count as i32, s.damage as i32, s.tag as i32, pending.give(&s.data)?]),
        None => Ok([-1, 0, 0, 0, 0]),
    }
}

/// 反过来；物品编号、句柄不存在时报错，数量夹在 1..=255。
pub fn stack(n: &[i32]) -> Result<Slot, String> {
    let &[id, count, damage, tag, data] = n else { return Err(format!("一格东西要 {PER_SLOT} 个数，给了 {} 个", n.len())) };
    if id < 0 || count <= 0 {
        return Ok(None);
    }
    item(id)?;
    let damage = damage.clamp(0, u16::MAX as i32) as u16;
    Ok(Some(Stack { damage, tag: tag as u32, data: handle::data(data)?, ..Stack::new(id as BlockId, count.min(255) as u8) }))
}

// ---------------- 引擎 → Java ----------------

fn pos<'a>(p: IVec3) -> [JValue<'a, 'a>; 3] {
    [JValue::Int(p.x), JValue::Int(p.y), JValue::Int(p.z)]
}

/// 回调出错：同一种方块的同一个方法只写一次。
pub fn failed(state: BlockId, what: &str, e: &str) {
    static SAID: Mutex<Option<HashSet<(u16, String)>>> = Mutex::new(None);
    let r = reg();
    let block = r.state(state).block;
    if SAID.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert((block, what.to_string())) {
        world::log::error(format!("方块实体 {} 的 {what} 出错，跳过这一次（同样的错以后不再写）：{e}", r.blocks[block as usize].ident.as_str()));
    }
}

/// `BlockEntityTicker.tick`。
pub fn tick(c: &mut BlockCtx, p: IVec3, state: BlockId) {
    let [x, y, z] = pos(p);
    if let Err(e) = block::call(Call::BeTick, Frame::edit(c), &[JValue::Int(state as i32), x, y, z]) {
        failed(state, "tick", &e);
    }
}

/// 引擎拆方块时同时撤销 Java 副本，不能等下一次访问或扫缓存。
pub fn removed(c: &mut BlockCtx, p: IVec3, state: BlockId) {
    if let Err(e) = block::call(Call::BeRemoved, Frame::edit(c), &pos(p)) {
        failed(state, "setRemoved", &e);
    }
}

/// 最后一个开着界面的人关上了：`AbstractContainerMenu.removed`。
pub fn closed(c: &mut BlockCtx, p: IVec3) {
    let state = c.get(p);
    if let Err(e) = block::call(Call::Closed, Frame::edit(c), &pos(p)) {
        failed(state, "removed", &e);
    }
}

// ---------------- Java → 引擎 ----------------

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("beRead", "(III)[I", be_read as *mut c_void),
        method("beData", "(III)Ljava/lang/String;", be_data as *mut c_void),
        method("beSlot", "(IIIIIIIII)V", be_slot as *mut c_void),
        method("beSave", "(IIILjava/lang/String;)V", be_save as *mut c_void),
        method("beChanged", "(III)V", be_changed as *mut c_void),
        method("blockEntityName", "(III)Ljava/lang/String;", block_entity_name as *mut c_void),
        method("titleText", "(I)Ljava/lang/String;", title_text as *mut c_void),
    ]
}

/// 没有方块实体才返回 None。当前回调读不了时用调用方给的标志，不能据此清缓存。
fn read<R>(p: IVec3, unavailable: Option<R>, f: impl FnOnce(&JavaData, &[Slot]) -> R) -> Result<Option<R>, String> {
    if !context::active() {
        no_world();
        return Ok(unavailable);
    }
    context::with(|w| {
        Ok(match w {
            World::Edit(c) | World::Use(c, _) => {
                // 两样不能同时借：复制格子，不复制数据，数据可能很大
                let items = c.items(p).to_vec();
                c.data::<JavaData>(p).map(|d| f(d, &items))
            }
            World::Level(t) => {
                let mut c = t.level();
                let items = c.items(p).to_vec();
                c.data::<JavaData>(p).map(|d| f(d, &items))
            }
            World::Compare(c) => c.data::<JavaData>(p).map(|d| f(d, c.items(p))),
            _ => {
                no_world();
                unavailable
            }
        })
    })
}

fn no_world() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        world::log::warn("兼容桥：在只读的回调、事件的监听、吃完或界面里调的 getBlockEntity 还不支持，返回 null（以后不再写）".to_string());
    }
}

/// 改这一格；不能写世界时不做。
fn write(what: &str, f: impl FnOnce(&mut BlockCtx)) -> Result<(), String> {
    context::with(|w| {
        match w {
            World::Edit(c) | World::Use(c, _) => f(c),
            World::Level(t) => f(&mut t.level()),
            _ => read_only(what),
        }
        Ok(())
    })
}

extern "system" fn be_read<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let mut pending = handle::Pending::default();
        let v = read(IVec3::new(x, y, z), Some(Ok(Vec::new())), |d, items| {
            let mut v = Vec::with_capacity(1 + items.len() * PER_SLOT);
            v.push(d.number);
            for s in items {
                v.extend(numbers(s.as_ref(), &mut pending)?);
            }
            Ok::<_, String>(v)
        })?.transpose()?;
        let Some(v) = v else { return Ok(JObject::null().into()) };
        let a = int_array(env, &v)?;
        pending.handoff();
        Ok(a)
    })
}

extern "system" fn be_data<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> JString<'a> {
    guard_obj(&mut env, |env| {
        let s = read(IVec3::new(x, y, z), None, |d, _| serde_json::to_string(&d.tag))?;
        let s = s.transpose().map_err(|e| e.to_string())?.unwrap_or_else(|| "{}".into());
        env.new_string(s).map_err(err)
    })
}

#[allow(clippy::too_many_arguments)]
extern "system" fn be_slot<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, slot: jint, id: jint, count: jint, damage: jint, tag: jint, data: jint) {
    guard(&mut env, |_| {
        let s = stack(&[id, count, damage, tag, data])?;
        write("Container.setItem", |c| {
            c.set_item(IVec3::new(x, y, z), slot as usize, s);
        })
    })
}

extern "system" fn be_save<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, json: JString<'a>) {
    guard(&mut env, |env| {
        let tag: Tag = serde_json::from_str(&text(env, &json)?).map_err(|e| format!("saveAdditional 写出来的不是 json 对象：{e}"))?;
        write("setChanged", |c| {
            let p = IVec3::new(x, y, z);
            if let Some(d) = c.data::<JavaData>(p) {
                d.tag = tag;
                c.inventory_changed(p);
            }
        })
    })
}

extern "system" fn be_changed<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) {
    guard(&mut env, |_| write("updateNeighbourForOutputSignal", |c| c.inventory_changed(IVec3::new(x, y, z))))
}

extern "system" fn block_entity_name<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> JString<'a> {
    guard_obj(&mut env, |env| {
        // 画界面时没有世界：标题在打开时已经取好了
        if !context::active() {
            return Ok(JObject::null().into());
        }
        let name = context::with(|w| Ok(if let World::Edit(c) | World::Use(c, _) = w { c.custom_name(IVec3::new(x, y, z)).map(str::to_string) } else { None }))?;
        name.map_or_else(|| Ok(JObject::null().into()), |n| env.new_string(n).map_err(err))
    })
}

extern "system" fn title_text<'a>(mut env: Env<'a>, _: Class<'a>, data: jint) -> JString<'a> {
    guard_obj(&mut env, |env| {
        let s = Stack { data: handle::data(data)?, ..Stack::new(0, 1) };
        if s.title().is_empty() { Ok(JObject::null().into()) } else { env.new_string(s.title().as_str()).map_err(err) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_round_trips_and_numbers_differ() {
        let (mut a, b) = (JavaData::default(), JavaData::default());
        assert_ne!(a.number, b.number);
        assert_eq!(a, b, "编号不算数据");
        a.tag.insert("n".into(), 3.into());
        let mut out = Tag::new();
        a.save_additional(&mut out);
        let mut c = JavaData::default();
        c.load_additional(&out);
        assert_eq!(a, c);
        assert_ne!(a.number, c.number);
    }

    #[test]
    fn empty_and_bad_stacks() {
        assert_eq!(numbers(None, &mut handle::Pending::default()), Ok([-1, 0, 0, 0, 0]));
        assert_eq!(stack(&[-1, 5, 0, 0, 0]), Ok(None));
        assert_eq!(stack(&[3, 0, 0, 0, 0]), Ok(None));
        assert!(stack(&[1, 1]).is_err());
        assert!(stack(&[3, 1, 0, 0, 0, 0]).is_err(), "换成句柄以前的六个数");
        assert!(stack(&[3, 1, 0, 0, i32::MAX]).is_err(), "没有的句柄");
    }
}
