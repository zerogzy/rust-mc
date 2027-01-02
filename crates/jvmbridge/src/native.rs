//! `rmc.bridge.Native` 的本地方法（design.md D5）。签名和 `java/rmc/bridge/Native.java` 一一对应。

use crate::block::{FROM_JAVA, code};
use crate::context::{self, World};
use crate::{handle, people, register};
use crate::vm::{method, strings};
use glam::{DVec3, IVec3};
use jni::objects::{JClass, JFloatArray, JIntArray, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong};
use jni::{JNIEnv, NativeMethod};
use sim::alchemy::{Potion, PotionContents};
use sim::hooks::Cmd;
use sim::item::{Data, Slot, Stack};
use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use world::blocks::{Block, Push, Support, flag, reg};
use world::{BlockId, Identifier};

pub(crate) type Env<'a> = JNIEnv<'a>;
pub(crate) type Class<'a> = JClass<'a>;

/// 包住一个本地方法的身子：出错或 panic 时抛 Java 异常、返回默认值（panic 不许穿过 JVM）。
pub(crate) fn guard_or<'a, R>(env: &mut JNIEnv<'a>, default: R, f: impl FnOnce(&mut JNIEnv<'a>) -> Result<R, String>) -> R {
    let (class, msg) = match catch_unwind(AssertUnwindSafe(|| f(env))) {
        Ok(Ok(v)) => return v,
        Ok(Err(e)) => ("java/lang/IllegalStateException", e),
        Err(p) => {
            let s = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
            ("java/lang/RuntimeException", format!("Rust panic：{}", s.unwrap_or_default()))
        }
    };
    // Java 那边已经有异常时留着那一个
    if !env.exception_check().unwrap_or(true) {
        let _ = env.throw_new(class, msg);
    }
    default
}

pub(crate) fn guard<'a, R: Default>(env: &mut JNIEnv<'a>, f: impl FnOnce(&mut JNIEnv<'a>) -> Result<R, String>) -> R {
    guard_or(env, R::default(), f)
}

/// 返回对象的本地方法用：出错时返回 null。
pub(crate) fn guard_obj<'a, R: From<JObject<'a>>>(env: &mut JNIEnv<'a>, f: impl FnOnce(&mut JNIEnv<'a>) -> Result<R, String>) -> R {
    guard_or(env, JObject::null().into(), f)
}

pub(crate) fn err(e: jni::errors::Error) -> String {
    e.to_string()
}

pub(crate) fn text(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s).map(String::from).map_err(err)
}

fn ints(env: &mut JNIEnv, a: &JIntArray) -> Result<Vec<i32>, String> {
    let mut v = vec![0; env.get_array_length(a).map_err(err)? as usize];
    env.get_int_array_region(a, 0, &mut v).map_err(err)?;
    Ok(v)
}

fn floats(env: &mut JNIEnv, a: &JFloatArray) -> Result<Vec<f32>, String> {
    let mut v = vec![0.0; env.get_array_length(a).map_err(err)? as usize];
    env.get_float_array_region(a, 0, &mut v).map_err(err)?;
    Ok(v)
}

pub(crate) fn int_array<'a>(env: &mut JNIEnv<'a>, v: &[i32]) -> Result<JIntArray<'a>, String> {
    let a = env.new_int_array(v.len() as i32).map_err(err)?;
    env.set_int_array_region(&a, 0, v).map_err(err)?;
    Ok(a)
}

fn float_array<'a>(env: &mut JNIEnv<'a>, v: &[f32]) -> Result<JFloatArray<'a>, String> {
    let a = env.new_float_array(v.len() as i32).map_err(err)?;
    env.set_float_array_region(&a, 0, v).map_err(err)?;
    Ok(a)
}

fn string_array<'a>(env: &mut JNIEnv<'a>, v: &[String]) -> Result<JObjectArray<'a>, String> {
    let a = env.new_object_array(v.len() as i32, "java/lang/String", JObject::null()).map_err(err)?;
    for (i, s) in v.iter().enumerate() {
        let s = env.new_string(s).map_err(err)?;
        env.set_object_array_element(&a, i as i32, &s).map_err(err)?;
        env.delete_local_ref(s).map_err(err)?;
    }
    Ok(a)
}

fn block_at(i: jint) -> Result<&'static Block, String> {
    usize::try_from(i).ok().and_then(|i| reg().blocks.get(i)).ok_or_else(|| format!("方块下标 {i} 不存在"))
}

fn state(i: jint) -> Result<BlockId, String> {
    usize::try_from(i).ok().filter(|&i| i < reg().states.len()).map(|i| i as BlockId).ok_or_else(|| format!("状态编号 {i} 不存在"))
}

fn dir(d: jint) -> Result<usize, String> {
    usize::try_from(d).ok().and_then(|d| FROM_JAVA.get(d).copied()).ok_or_else(|| format!("方向 {d} 不存在"))
}

/// 26.3 `PushReaction` 的名字，对应 `world::blocks::Push`。
pub const PUSH: [(Push, &str); 5] =
    [(Push::Normal, "PUSH_PULL"), (Push::PushOnly, "PUSH"), (Push::Pop, "POPPED"), (Push::Block, "IMMOVEABLE"), (Push::Ignore, "IGNORE_ENTITY")];

pub fn methods() -> Vec<NativeMethod> {
    let mut all = crate::act::methods();
    all.extend(crate::config::methods());
    all.extend(crate::be::methods());
    all.extend(crate::menu::methods());
    all.extend(crate::seat::methods());
    all.extend(crate::mob::methods());
    all.extend(crate::spawn::methods());
    all.extend(crate::render::methods());
    all.extend(crate::payload::methods());
    all.extend(crate::task::methods());
    all.extend(crate::ticks::methods());
    all.extend([
        method("registerSpawnEgg", "(Ljava/lang/String;[I[FLjava/lang/String;)I", register_spawn_egg as *mut c_void),
        method("tabAccept", "(Ljava/lang/String;[I)V", tab_accept as *mut c_void),
        method("registerBlockEntity", "(Ljava/lang/String;Ljava/lang/String;IZZ[I)V", register_block_entity as *mut c_void),
        method("registerMenu", "(Ljava/lang/String;)V", register_menu as *mut c_void),
        method("log", "(ILjava/lang/String;)V", log as *mut c_void),
        method("blockByName", "(Ljava/lang/String;)I", block_by_name as *mut c_void),
        method("blockOf", "(I)I", block_of as *mut c_void),
        method("blockDef", "(I)[Ljava/lang/String;", block_def as *mut c_void),
        method("blockInts", "(I)[I", block_ints as *mut c_void),
        method("blockNums", "(I)[F", block_nums as *mut c_void),
        method("stateShape", "(II)[F", state_shape as *mut c_void),
        method("faceSturdy", "(III)Z", face_sturdy as *mut c_void),
        method("blockTag", "(ILjava/lang/String;)Z", block_tag as *mut c_void),
        method("itemByName", "(Ljava/lang/String;)I", item_by_name as *mut c_void),
        method("potion", "(II)Ljava/lang/String;", potion as *mut c_void),
        method("withPotion", "(IILjava/lang/String;)I", with_potion as *mut c_void),
        method("dropData", "(IJ)V", drop_data as *mut c_void),
        method("itemName", "(I)Ljava/lang/String;", item_name as *mut c_void),
        method("itemInts", "(I)[I", item_ints as *mut c_void),
        method("itemTag", "(ILjava/lang/String;)Z", item_tag as *mut c_void),
        method("itemOfBlock", "(I)I", item_of_block as *mut c_void),
        method(
            "registerBlock",
            "(Ljava/lang/String;Ljava/lang/String;I[Ljava/lang/String;[[Ljava/lang/String;[I[F[I[Ljava/lang/String;[I[[F)[I",
            register_block as *mut c_void,
        ),
        method("registerItem", "(Ljava/lang/String;[I[FLjava/lang/String;)I", register_item as *mut c_void),
        method("registerTab", "(Ljava/lang/String;Ljava/lang/String;I[I)V", register_tab as *mut c_void),
        method("getBlock", "(III)I", get_block as *mut c_void),
        method("setBlock", "(IIIII)Z", set_block as *mut c_void),
        method("destroyBlock", "(IIIZ)Z", destroy_block as *mut c_void),
        method("scheduleTick", "(IIII)V", schedule_tick as *mut c_void),
        method("playSound", "(DDDLjava/lang/String;FF)V", play_sound as *mut c_void),
        method("popResource", "(IIIIII)V", pop_resource as *mut c_void),
        method("hasNeighborSignal", "(III)Z", has_neighbor_signal as *mut c_void),
        method("isRainingAt", "(III)Z", is_raining_at as *mut c_void),
        method("levelEvent", "(IIIII)V", level_event as *mut c_void),
        method("clientSide", "()Z", client_side as *mut c_void),
        method("section", "(III)[I", section as *mut c_void),
        method("inside", "()Z", inside as *mut c_void),
        method("gameTime", "()J", game_time as *mut c_void),
        method("nextInt", "(I)I", next_int as *mut c_void),
        method("nextFloat", "()F", next_float as *mut c_void),
        method("held", "(II)[I", held as *mut c_void),
        method("setHeld", "(IIIII)V", set_held as *mut c_void),
        method("shrinkHeld", "(II)V", shrink_held as *mut c_void),
        method("hurtHeld", "(II)V", hurt_held as *mut c_void),
        method("give", "(IIII)V", give as *mut c_void),
        method("creative", "(I)Z", creative as *mut c_void),
        method("sneaking", "(I)Z", sneaking as *mut c_void),
        method("superUse", "(IIIIZ)I", super_use as *mut c_void),
        method("superPlacement", "(I)I", super_placement as *mut c_void),
        method("superUpdateShape", "(IIIIII)I", super_update_shape as *mut c_void),
        method("superNeighborChanged", "(IIII)V", super_neighbor_changed as *mut c_void),
        method("superOnPlace", "(IIIII)V", super_on_place as *mut c_void),
        method("superTick", "(IIII)V", super_tick as *mut c_void),
        method("superRandomTick", "(IIII)V", super_tick as *mut c_void),
    ]);
    all
}

extern "system" fn log<'a>(mut env: Env<'a>, _: Class<'a>, level: jint, msg: JString<'a>) {
    guard(&mut env, |env| {
        let m = text(env, &msg)?;
        match level {
            2 => world::log::error(m),
            1 => world::log::warn(m),
            _ => eprintln!("信息：{m}"),
        }
        Ok(())
    })
}

// ---------------- 查注册表 ----------------

extern "system" fn block_by_name<'a>(mut env: Env<'a>, _: Class<'a>, id: JString<'a>) -> jint {
    guard(&mut env, |env| {
        let r = reg();
        Ok(r.find(&text(env, &id)?).map_or(-1, |b| r.state(b.base).block as jint))
    })
}

extern "system" fn block_of<'a>(mut env: Env<'a>, _: Class<'a>, id: jint) -> jint {
    guard(&mut env, |_| Ok(reg().state(state(id)?).block as jint))
}

extern "system" fn block_def<'a>(mut env: Env<'a>, _: Class<'a>, block: jint) -> JObjectArray<'a> {
    guard_obj(&mut env, |env| {
        let b = block_at(block)?;
        let push = PUSH.iter().find(|p| p.0 == b.push).map_or("PUSH_PULL", |p| p.1);
        let mut v = vec![b.ident.as_str().to_string(), b.class.to_string(), b.instrument.to_string(), push.to_string()];
        v.extend(b.sounds.iter().map(|s| s.to_string()));
        for p in &b.props {
            v.push(p.name.to_string());
            v.push(p.values.join(","));
        }
        string_array(env, &v)
    })
}

extern "system" fn block_ints<'a>(mut env: Env<'a>, _: Class<'a>, block: jint) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let r = reg();
        let b = block_at(block)?;
        let s = r.state(b.base);
        let on = |f: u32| s.flag(f) as i32;
        // 有碰撞：有一个状态的碰撞形状不是空的
        let collides = (b.base..b.base + b.count).any(|i| !r.collision(i).is_empty());
        let v = [b.base as i32, b.count as i32, b.needs_tool as i32, on(flag::CAN_OCCLUDE), collides as i32, on(flag::RANDOM_TICK), on(flag::LAVA_IGNITES), s.light as i32, on(flag::REPLACEABLE)];
        int_array(env, &v)
    })
}

extern "system" fn block_nums<'a>(mut env: Env<'a>, _: Class<'a>, block: jint) -> JFloatArray<'a> {
    guard_obj(&mut env, |env| {
        let b = block_at(block)?;
        float_array(env, &[b.hardness, b.resistance, b.friction, b.speed, b.jump, b.volume, b.pitch])
    })
}

extern "system" fn state_shape<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, kind: jint) -> JFloatArray<'a> {
    guard_obj(&mut env, |env| {
        let (r, id) = (reg(), state(id)?);
        let s = if kind == 1 { r.collision(id) } else { r.outline(id) };
        float_array(env, s.as_flattened())
    })
}

extern "system" fn face_sturdy<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, d: jint, support: jint) -> jboolean {
    guard(&mut env, |_| {
        let s = match support {
            1 => Support::Center,
            2 => Support::Rigid,
            _ => Support::Full,
        };
        Ok(reg().state(state(id)?).sturdy(dir(d)?, s) as jboolean)
    })
}

extern "system" fn block_tag<'a>(mut env: Env<'a>, _: Class<'a>, block: jint, tag: JString<'a>) -> jboolean {
    guard(&mut env, |env| Ok(reg().tag(block_at(block)?.base, &text(env, &tag)?) as jboolean))
}

extern "system" fn item_by_name<'a>(mut env: Env<'a>, _: Class<'a>, id: JString<'a>) -> jint {
    guard(&mut env, |env| Ok(reg().item(&text(env, &id)?).map_or(-1, |i| i as jint)))
}

/// 这样东西装着什么药水：装不了药水的是 null，没有指名药水的是空串。
extern "system" fn potion<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, data: jint) -> JString<'a> {
    guard_obj(&mut env, |env| {
        let s = Stack { data: handle::data(data)?, ..Stack::new(item(id)?.id, 1) };
        match PotionContents::of(&s) {
            Some(c) => env.new_string(c.potion.map_or("", |p| p.get().id.as_str())).map_err(err),
            None => Ok(JObject::null().into()),
        }
    })
}

/// 把这样东西的药水换成 `name`，返回新的句柄（给 Java 一次）；没有这种药水是 -1。
extern "system" fn with_potion<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, data: jint, name: JString<'a>) -> jint {
    guard_or(&mut env, -1, |env| {
        let Some(p) = Potion::parse(&text(env, &name)?) else { return Ok(-1) };
        let mut s = Stack { data: handle::data(data)?, ..Stack::new(item(id)?.id, 1) };
        PotionContents { potion: Some(p), ..Default::default() }.put(&mut s);
        let mut pending = handle::Pending::default();
        let n = pending.give(&s.data)?;
        pending.handoff();
        Ok(n)
    })
}

extern "system" fn drop_data<'a>(mut env: Env<'a>, _: Class<'a>, data: jint, times: jlong) {
    guard(&mut env, |_| handle::take_back(data, times))
}

pub(crate) fn item(i: jint) -> Result<&'static world::blocks::Item, String> {
    BlockId::try_from(i).ok().and_then(|i| reg().item_of(i)).ok_or_else(|| format!("物品编号 {i} 不存在"))
}

extern "system" fn item_name<'a>(mut env: Env<'a>, _: Class<'a>, id: jint) -> JString<'a> {
    guard_obj(&mut env, |env| env.new_string(item(id)?.ident.as_str()).map_err(err))
}

extern "system" fn item_ints<'a>(mut env: Env<'a>, _: Class<'a>, id: jint) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let i = item(id)?;
        int_array(env, &[i.max_stack as i32, i.durability as i32, i.block.map_or(-1, i32::from)])
    })
}

/// 展开好的物品标签：原版的加上各个 jar 里的。引擎的规则表只留了配方用得到的那些标签，这里要全的。
/// 注册表装好以后第一次问时建。
fn item_tags() -> &'static HashMap<String, Vec<BlockId>> {
    static TAGS: OnceLock<HashMap<String, Vec<BlockId>>> = OnceLock::new();
    TAGS.get_or_init(|| {
        use world::tag::{Entry, build, parse, vanilla, vanilla_optional};
        let mut lists: HashMap<String, Vec<Entry>> = HashMap::new();
        for (path, t) in vanilla()["item"].as_object().into_iter().flatten() {
            if let Ok(f) = parse(t) {
                lists.insert(format!("minecraft:{path}"), vanilla_optional(f.values));
            }
        }
        for f in modjar::get().data_files("tags/item") {
            // 读不懂的文件引擎建规则表时已经写过警告
            let Some(file) = serde_json::from_slice(modjar::strip_bom(&f.bytes)).ok().and_then(|v| parse(&v).ok()) else { continue };
            let list = lists.entry(format!("{}:{}", f.namespace, f.path)).or_default();
            if file.replace {
                list.clear();
            }
            list.extend(vanilla_optional(file.values));
        }
        build(&lists, |id| reg().item(id), "物品标签").into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
    })
}

extern "system" fn item_tag<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, tag: JString<'a>) -> jboolean {
    guard(&mut env, |env| {
        let tag = text(env, &tag)?;
        // 注册阶段注册表还没装好，标签也没有（26.3 也是进世界时才有）
        if !world::blocks::installed() {
            return Ok(0);
        }
        Ok(item_tags().get(&tag).is_some_and(|v| v.contains(&(id as BlockId))) as jboolean)
    })
}

extern "system" fn item_of_block<'a>(mut env: Env<'a>, _: Class<'a>, block: jint) -> jint {
    guard(&mut env, |_| Ok(reg().item_id(block_at(block)?.base).map_or(-1, |i| i as jint)))
}

// ---------------- 注册 ----------------

#[allow(clippy::too_many_arguments)]
extern "system" fn register_block<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    path: JString<'a>,
    chain: JString<'a>,
    overrides: jint,
    prop_names: JObjectArray<'a>,
    prop_values: JObjectArray<'a>,
    defaults: JIntArray<'a>,
    nums: JFloatArray<'a>,
    flags: JIntArray<'a>,
    texts: JObjectArray<'a>,
    states: JIntArray<'a>,
    shapes: JObjectArray<'a>,
) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let mut values = Vec::new();
        for i in 0..env.get_array_length(&prop_values).map_err(err)? {
            let a: JObjectArray = env.get_object_array_element(&prop_values, i).map_err(err)?.into();
            values.push(strings(env, &a).map_err(err)?);
            env.delete_local_ref(a).map_err(err)?;
        }
        let mut boxes = Vec::new();
        for i in 0..env.get_array_length(&shapes).map_err(err)? {
            let a: JFloatArray = env.get_object_array_element(&shapes, i).map_err(err)?.into();
            boxes.push(floats(env, &a)?.chunks_exact(6).map(|c| c.try_into().expect("6 个一组")).collect());
            env.delete_local_ref(a).map_err(err)?;
        }
        let def = register::BlockDef {
            path: text(env, &path)?,
            chain: text(env, &chain)?,
            overrides: overrides as u32,
            prop_names: strings(env, &prop_names).map_err(err)?,
            prop_values: values,
            defaults: ints(env, &defaults)?,
            nums: floats(env, &nums)?,
            flags: ints(env, &flags)?,
            texts: strings(env, &texts).map_err(err)?,
            states: ints(env, &states)?,
            shapes: boxes,
        };
        match register::block(def)? {
            Some((block, base)) => int_array(env, &[block as i32, base as i32]),
            None => Ok(JObject::null().into()),
        }
    })
}

extern "system" fn register_item<'a>(mut env: Env<'a>, _: Class<'a>, path: JString<'a>, all: JIntArray<'a>, nums: JFloatArray<'a>, converts_to: JString<'a>) -> jint {
    guard_or(&mut env, -1, |env| {
        let d = register::ItemDef { path: text(env, &path)?, ints: ints(env, &all)?, nums: floats(env, &nums)?, converts_to: text(env, &converts_to)?, egg: None };
        register::item(d)
    })
}

extern "system" fn register_spawn_egg<'a>(mut env: Env<'a>, _: Class<'a>, path: JString<'a>, all: JIntArray<'a>, nums: JFloatArray<'a>, ty: JString<'a>) -> jint {
    guard_or(&mut env, -1, |env| {
        let d = register::ItemDef { path: text(env, &path)?, ints: ints(env, &all)?, nums: floats(env, &nums)?, converts_to: String::new(), egg: Some(text(env, &ty)?) };
        register::item(d)
    })
}

extern "system" fn tab_accept<'a>(mut env: Env<'a>, _: Class<'a>, tab: JString<'a>, items: JIntArray<'a>) {
    guard(&mut env, |env| register::tab_accept(&text(env, &tab)?, &ints(env, &items)?))
}

extern "system" fn register_tab<'a>(mut env: Env<'a>, _: Class<'a>, path: JString<'a>, title: JString<'a>, icon: jint, items: JIntArray<'a>) {
    guard(&mut env, |env| {
        let items = ints(env, &items)?.into_iter().map(|i| i as BlockId).collect();
        register::tab(&text(env, &path)?, text(env, &title)?, icon as BlockId, items)
    })
}

#[allow(clippy::too_many_arguments)]
extern "system" fn register_block_entity<'a>(
    mut env: Env<'a>,
    _: Class<'a>,
    path: JString<'a>,
    title: JString<'a>,
    slots: jint,
    container: jboolean,
    ticker: jboolean,
    blocks: JIntArray<'a>,
) {
    guard(&mut env, |env| {
        let (path, title, blocks) = (text(env, &path)?, text(env, &title)?, ints(env, &blocks)?);
        register::block_entity(&path, &title, slots, container != 0, ticker != 0, &blocks)
    })
}

extern "system" fn register_menu<'a>(mut env: Env<'a>, _: Class<'a>, path: JString<'a>) {
    guard(&mut env, |env| {
        let path = text(env, &path)?;
        register::with(|r| crate::menu::register(r, &path))
    })
}

// ---------------- 世界 ----------------

/// 只读的回调里调了要写的方法：什么都不做，写一次警告。
pub(crate) fn read_only(what: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        world::log::warn(format!("模组在只读的回调（updateShape、canSurvive、getSignal、stepOn 这些）里调了 {what}，不做（以后不再写）"));
    }
}

/// 这种回调里还做不了的事：不做，每件事写一次警告。
fn not_here(what: &str) {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.iter().any(|s| s == what) {
        said.push(what.to_string());
        world::log::warn(format!("兼容桥：在事件的监听、finishUsingItem、onUseTick 或 releaseUsing 里调的 {what} 还不支持，不做（以后不再写）"));
    }
}

/// 能写的世界里做一件事；只读时、只能交命令时警告、返回默认值。
fn edit<R: Default>(what: &str, f: impl FnOnce(&mut sim::behavior::BlockCtx) -> R) -> Result<R, String> {
    context::with(|w| match w {
        World::Edit(c) | World::Use(c, _) => Ok(f(c)),
        World::Level(t) => Ok(f(&mut t.level())),
        World::View(_) | World::Place(_) | World::Compare(_) | World::Touch(_) | World::Animate(_) => {
            read_only(what);
            Ok(R::default())
        }
        World::Finish(_) | World::Event(_) | World::Hold(_) | World::Release(_) => {
            not_here(what);
            Ok(R::default())
        }
    })
}

/// 能写的世界里直接做，只能交命令的交 `cmds`。
fn edit_or(what: &str, f: impl FnOnce(&mut sim::behavior::BlockCtx), cmds: impl FnOnce() -> Vec<Cmd>) -> Result<(), String> {
    if !context::active() && crate::mob::active() {
        for c in cmds() {
            _ = crate::act::mob_cmd(what, c);
        }
        return Ok(());
    }
    context::with(|mut w| {
        match &mut w {
            World::Edit(c) | World::Use(c, _) => f(c),
            World::Level(t) => f(&mut t.level()),
            World::View(_) | World::Place(_) | World::Compare(_) => read_only(what),
            World::Finish(_) | World::Event(_) | World::Hold(_) | World::Release(_) | World::Touch(_) | World::Animate(_) => {
                for c in cmds() {
                    w.cmd(c);
                }
            }
        }
        Ok(())
    })
}

extern "system" fn get_block<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> jint {
    guard(&mut env, |_| {
        let p = IVec3::new(x, y, z);
        // 生物的回调（Goal、落脚点打分、生成位置规则）里读它看得见的世界（compat-bridge-4 design.md D4）
        match crate::mob::block(p) {
            Some(s) => Ok(s as jint),
            None => context::with(|w| w.get(p).map(|s| s as jint)),
        }
    })
}

/// 一个区段的 4096 格，给模组自己的线程成片地读（openspec 变更 bridge-threading，design.md D4）。
extern "system" fn section<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let base = IVec3::new(x, y, z) * 16;
        let cells = context::with(|w| (0..4096).map(|i| w.get(base + IVec3::new(i & 15, i >> 8, i >> 4 & 15)).map(|s| s as i32)).collect::<Result<Vec<_>, _>>())?;
        int_array(env, &cells)
    })
}

/// 这条线程现在是不是在引擎的回调里。
extern "system" fn inside<'a>(_: Env<'a>, _: Class<'a>) -> jboolean {
    (context::active() || crate::mob::active()) as jboolean
}

extern "system" fn set_block<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, id: jint, flags: jint) -> jboolean {
    guard(&mut env, |_| {
        let (p, id) = (IVec3::new(x, y, z), state(id)?);
        // 事件里交命令，标志位不看（compat-bridge-2 design.md D5）
        let done = context::with(|w| Ok(if let World::Event(e) = w { Some(e.set(p, id) as jboolean) } else { None }))?;
        done.map_or_else(|| edit("setBlock", |c| c.set_block(p, id, flags as u32) as jboolean), Ok)
    })
}

extern "system" fn destroy_block<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, drop: jboolean) -> jboolean {
    guard(&mut env, |_| {
        let p = IVec3::new(x, y, z);
        let done = context::with(|mut w| {
            let World::Event(e) = &mut w else { return Ok(None) };
            if drop == 0 {
                return Ok(Some(e.set(p, world::AIR) as jboolean));
            }
            if w.get(p)? == world::AIR {
                return Ok(Some(0));
            }
            Ok(Some(w.cmd(Cmd::Break(p)) as jboolean))
        })?;
        done.map_or_else(|| edit("destroyBlock", |c| c.destroy_block(p, drop != 0) as jboolean), Ok)
    })
}

extern "system" fn schedule_tick<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, delay: jint) {
    guard(&mut env, |_| edit("scheduleTick", |c| c.schedule(IVec3::new(x, y, z), delay.max(0) as u64)))
}

extern "system" fn play_sound<'a>(mut env: Env<'a>, _: Class<'a>, x: jdouble, y: jdouble, z: jdouble, name: JString<'a>, volume: jfloat, pitch: jfloat) {
    guard(&mut env, |env| {
        let (n, pos) = (text(env, &name)?, DVec3::new(x, y, z));
        let id = Identifier::parse(&n).map_err(|e| format!("声音名 {n} 不合法：{}", e.0))?;
        edit_or(
            "playSound",
            |c| c.sound_at(pos, n.strip_prefix("minecraft:").unwrap_or(&n), volume, pitch),
            || vec![Cmd::PlaySound { name: id, pos, volume, pitch }],
        )
    })
}

extern "system" fn pop_resource<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint, id: jint, count: jint, data: jint) {
    guard(&mut env, |_| {
        item(id)?;
        let data = handle::data(data)?;
        let p = IVec3::new(x, y, z);
        edit_or(
            "popResource",
            |c| {
                for n in piles(id, count, &data) {
                    c.drop(p, n);
                }
            },
            || piles(id, count, &data).into_iter().map(|s| Cmd::Drop(p, s)).collect(),
        )
    })
}

/// `count` 个带着 `data` 的物品按最多叠多少拆成几叠；数量离谱时最多 64 叠。
pub(crate) fn piles(id: jint, count: jint, data: &Data) -> Vec<Stack> {
    let one = Stack { data: data.clone(), ..Stack::new(id as BlockId, 1) };
    let max = (one.max() as i32).max(1);
    let mut left = count.clamp(0, max * 64);
    let mut out = Vec::new();
    while left > 0 {
        let n = left.min(max);
        out.push(Stack { count: n as u8, ..one.clone() });
        left -= n;
    }
    out
}

extern "system" fn has_neighbor_signal<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> jboolean {
    guard(&mut env, |_| context::with(|w| w.has_neighbor_signal(IVec3::new(x, y, z)).map(|b| b as jboolean)))
}

extern "system" fn is_raining_at<'a>(mut env: Env<'a>, _: Class<'a>, x: jint, y: jint, z: jint) -> jboolean {
    guard(&mut env, |_| context::with(|w| w.is_raining_at(IVec3::new(x, y, z)).map(|b| b as jboolean)))
}

extern "system" fn level_event<'a>(mut env: Env<'a>, _: Class<'a>, kind: jint, x: jint, y: jint, z: jint, data: jint) {
    guard(&mut env, |_| {
        if kind != 2001 {
            return Ok(());
        }
        let id = state(data)?;
        edit("levelEvent", |c| c.broke(IVec3::new(x, y, z), id))
    })
}

extern "system" fn game_time<'a>(mut env: Env<'a>, _: Class<'a>) -> jlong {
    guard(&mut env, |_| context::with(|w| Ok(w.game_time() as jlong)))
}

/// 只读的回调里动不了世界的随机数，另用一个（xorshift，0..1 的 32 位）。
pub(crate) fn spare_random() -> u32 {
    static SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut s = SEED.load(Ordering::Relaxed);
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    SEED.store(s, Ordering::Relaxed);
    (s >> 32) as u32
}

extern "system" fn next_int<'a>(mut env: Env<'a>, _: Class<'a>, bound: jint) -> jint {
    guard(&mut env, |_| {
        if bound <= 0 {
            return Err(format!("nextInt 的上限要大于 0，给的是 {bound}"));
        }
        if let Some(n) = crate::mob::random_int(bound) {
            return Ok(n);
        }
        context::with(|mut w| Ok(w.random(bound).unwrap_or_else(|| (spare_random() as u64 * bound as u64 >> 32) as jint)))
    })
}

extern "system" fn next_float<'a>(mut env: Env<'a>, _: Class<'a>) -> jfloat {
    guard(&mut env, |_| match crate::mob::random_float() {
        Some(f) => Ok(f),
        None => context::with(|mut w| Ok(w.random_float().unwrap_or_else(|| (spare_random() >> 8) as f32 / (1 << 24) as f32))),
    })
}

// ---------------- 玩家 ----------------

extern "system" fn held<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, hand: jint) -> JIntArray<'a> {
    guard_obj(&mut env, |env| {
        let mut s = people::look(who as u32, |w| Some(w.held(hand == 1)), |s| s.held[(hand == 1) as usize].clone())?.flatten();
        if hand == 0 && !context::active() && who as u32 == people::who() {
            s = crate::mob::held(s);
        }
        let mut pending = handle::Pending::default();
        let a = int_array(env, &handle::held(s.as_ref(), &mut pending)?)?;
        pending.handoff();
        Ok(a)
    })
}

/// 改正在用的那只手；说的是另一只手时不做，事件里改不了、写一次警告。
fn change_held(hand: jint, what: &str, f: impl FnOnce(Slot) -> Slot) -> Result<(), String> {
    // 右键生物时手里那一叠由引擎按返回值结算（bridge-hooks design.md D6）
    if !context::active() && crate::mob::active() {
        let s = people::look(people::who(), |w| Some(w.held(hand == 1)), |s| s.held[(hand == 1) as usize].clone())?.flatten();
        let s = if hand == 1 { s } else { crate::mob::held(s) };
        if hand == 1 || !crate::mob::change_held(s.clone(), f(s)) {
            read_only(what);
        }
        return Ok(());
    }
    context::with(|mut w| {
        match w {
            World::View(_) | World::Place(_) | World::Compare(_) | World::Touch(_) | World::Animate(_) | World::Hold(_) => read_only(what),
            World::Event(_) | World::Level(_) => not_here(what),
            _ => {
                let s = w.held(hand == 1);
                w.set_held(hand == 1, f(s));
            }
        }
        Ok(())
    })
}

/// Java 那边给的一叠；空的是 None。
pub(crate) fn whole(id: jint, count: jint, damage: jint, data: jint) -> Result<Slot, String> {
    if id < 0 || count <= 0 {
        return Ok(None);
    }
    item(id)?;
    Ok(Some(Stack { damage: damage.clamp(0, u16::MAX as i32) as u16, data: handle::data(data)?, ..Stack::new(id as BlockId, count.min(255) as u8) }))
}

extern "system" fn set_held<'a>(mut env: Env<'a>, _: Class<'a>, hand: jint, id: jint, count: jint, damage: jint, data: jint) {
    guard(&mut env, |_| {
        let s = whole(id, count, damage, data)?;
        change_held(hand, "setItemInHand", |_| s)
    })
}

extern "system" fn shrink_held<'a>(mut env: Env<'a>, _: Class<'a>, hand: jint, count: jint) {
    guard(&mut env, |_| change_held(hand, "shrink", |s| s.and_then(|s| s.with((s.count as i32).saturating_sub(count).clamp(0, 255) as u8))))
}

extern "system" fn hurt_held<'a>(mut env: Env<'a>, _: Class<'a>, hand: jint, amount: jint) {
    guard(&mut env, |_| {
        let n = amount.clamp(0, 10_000) as u16;
        if !context::active() && crate::mob::active() {
            return change_held(hand, "hurtAndBreak", |s| s.map(|s| Stack { damage: s.damage.saturating_add(n), ..s }));
        }
        context::with(|w| {
            match w {
                World::Edit(c) if c.held().is_some_and(|h| h.0 == (hand == 1)) => c.hurt_held(n),
                World::Use(_, u) if u.offhand() == (hand == 1) => {
                    u.hurt_and_break(n);
                }
                World::Edit(_) | World::Use(..) => {}
                World::View(_) | World::Place(_) | World::Compare(_) | World::Touch(_) | World::Animate(_) | World::Hold(_) => read_only("hurtAndBreak"),
                World::Finish(_) | World::Event(_) | World::Level(_) | World::Release(_) => not_here("hurtAndBreak"),
            }
            Ok(())
        })
    })
}

extern "system" fn give<'a>(mut env: Env<'a>, _: Class<'a>, who: jint, id: jint, count: jint, data: jint) {
    guard(&mut env, |_| {
        item(id)?;
        let data = handle::data(data)?;
        let who = who as u32;
        context::with(|mut w| {
            for s in piles(id, count, &data) {
                match &mut w {
                    // 方块的右键走引擎原来的那条路
                    World::Edit(c) if who == people::who() => c.give(s),
                    w => {
                        if !w.cmd_to(who, Cmd::Give(s)) {
                            read_only("placeItemBackInInventory");
                        }
                    }
                }
            }
            Ok(())
        })
    })
}

extern "system" fn client_side<'a>(_: Env<'a>, _: Class<'a>) -> jboolean {
    crate::people::client_side() as jboolean
}

extern "system" fn creative<'a>(mut env: Env<'a>, _: Class<'a>, who: jint) -> jboolean {
    guard(&mut env, |_| {
        let told = context::told_creative().filter(|_| who as u32 == people::who());
        Ok(told.map_or_else(|| people::look(who as u32, |w| Some(w.creative()), |s| s.creative).map(|c| c.unwrap_or(false)), Ok)? as jboolean)
    })
}

extern "system" fn sneaking<'a>(mut env: Env<'a>, _: Class<'a>, who: jint) -> jboolean {
    guard(&mut env, |_| Ok(people::look(who as u32, |w| Some(w.sneaking()), |s| s.sneaking)?.unwrap_or(false) as jboolean))
}

// ---------------- super（design.md D8） ----------------

extern "system" fn super_use<'a>(mut env: Env<'a>, _: Class<'a>, _state: jint, _x: jint, _y: jint, _z: jint, with_item: jboolean) -> jint {
    guard(&mut env, |_| {
        // 走引擎的原版类（门、活板门、栅栏门……）都没有重写 useItemOn
        if with_item != 0 {
            return Ok(4);
        }
        edit("super.useWithoutItem", |c| code(c.vanilla_use()))
    })
}

extern "system" fn super_placement<'a>(mut env: Env<'a>, _: Class<'a>, _block: jint) -> jint {
    guard_or(&mut env, -1, |_| {
        context::with(|w| match w {
            World::Place(c) => Ok(c.vanilla().map_or(-1, |s| s as jint)),
            _ => Err("super.getStateForPlacement 只能在 getStateForPlacement 里调".into()),
        })
    })
}

extern "system" fn super_update_shape<'a>(mut env: Env<'a>, _: Class<'a>, id: jint, x: jint, y: jint, z: jint, d: jint, neighbor: jint) -> jint {
    guard(&mut env, |_| {
        let (id, d, n, p) = (state(id)?, dir(d)?, state(neighbor)?, IVec3::new(x, y, z));
        context::with(|w| {
            Ok(match w {
                World::Edit(c) | World::Use(c, _) => c.view().vanilla_update_shape(id, p, d, n),
                World::View(v) => v.vanilla_update_shape(id, p, d, n),
                World::Place(c) => c.view.vanilla_update_shape(id, p, d, n),
                World::Level(t) => t.view().vanilla_update_shape(id, p, d, n),
                _ => return Err("super.updateShape 只能在方块的回调里调".into()),
            } as jint)
        })
    })
}

extern "system" fn super_neighbor_changed<'a>(mut env: Env<'a>, _: Class<'a>, _state: jint, x: jint, y: jint, z: jint) {
    guard(&mut env, |_| edit("super.neighborChanged", |c| c.vanilla_neighbor_changed(IVec3::new(x, y, z))))
}

/// 引擎写进一格时已经做了原版类的那一份，这里什么都不用做。
extern "system" fn super_on_place<'a>(_: Env<'a>, _: Class<'a>, _state: jint, _x: jint, _y: jint, _z: jint, _old: jint) {}

/// 走引擎的原版类都没有计划刻和随机刻。
extern "system" fn super_tick<'a>(_: Env<'a>, _: Class<'a>, _state: jint, _x: jint, _y: jint, _z: jint) {}
