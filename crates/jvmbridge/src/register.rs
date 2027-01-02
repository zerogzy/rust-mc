//! 把 Java 收集好的内容注册到模组接口（design.md D7、D8）。

use crate::be;
use crate::block::{ENTITY_INSIDE, JavaBlock, StateData};
use crate::item::JavaItem;
use crate::native::PUSH;
use crate::vm;
use jni::objects::JValue;
use sim::behavior::{DoorSet, FluidState};
use sim::block_entity::BlockEntityType;
use sim::hooks::{BlockKey, ItemKey, Registrar};
use std::cell::Cell;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;
use world::BlockId;
use world::Identifier;
use world::blocks::{BlockProps, Box6, CreativeTab, FoodProps, ItemProps, Property, Push, SoundType};

/// 引擎里有行为的原版方块类：类链里有它们的模组方块走引擎那个类的行为（design.md D8）。
pub const ENGINE_CLASSES: &[&str] = &["TrapDoorBlock", "DoorBlock", "FenceBlock", "FenceGateBlock", "StairBlock", "SlabBlock", "WallBlock", "IronBarsBlock"];

/// `Native.registerBlock` 的参数，各数组的内容见 design.md D5。
pub struct BlockDef {
    pub path: String,
    pub chain: String,
    pub overrides: u32,
    pub prop_names: Vec<String>,
    pub prop_values: Vec<Vec<String>>,
    pub defaults: Vec<i32>,
    /// 硬度、抗爆、摩擦、速度、跳跃、音量、音调。
    pub nums: Vec<f32>,
    /// 地图颜色、要对的工具、canOcclude、hasCollision、随机刻、岩浆点燃、能不能手开。
    pub flags: Vec<i32>,
    /// 音色、活塞反应、破坏声、踩声、放声、敲声、打开声、关上声。
    pub texts: Vec<String>,
    /// 按引擎的状态顺序，每个 14 个数：轮廓、碰撞、遮挡的下标、挡光或 -1、发光、流体，转 90°、180°、270° 和南北翻、东西翻后的状态，
    /// 有没有比较器读数、是不是信号源、光按不按遮挡形状算。
    pub states: Vec<i32>,
    pub shapes: Vec<Vec<Box6>>,
}

thread_local! {
    /// 正在初始化的模组的注册器，只在 [`init`] 期间有。
    static CURRENT: Cell<Option<*mut Registrar<'static>>> = const { Cell::new(None) };
    /// 这个模组注册过的方块（注册方块物品要用键）。
    static KEYS: std::cell::RefCell<Vec<BlockKey>> = const { std::cell::RefCell::new(Vec::new()) };
    /// 这个模组注册过的物品（加进物品页要用键）。
    static ITEMS: std::cell::RefCell<Vec<ItemKey>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 走桥的模组共用的 `ModDef::init`：认出是哪个模组，让 Java 把收集好的内容注册进来。
pub fn init(r: &mut Registrar) {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            CURRENT.set(None);
            KEYS.take();
            ITEMS.take();
            crate::mob::leave();
        }
    }
    let id = r.mod_id();
    r.resources_from_jar(crate::version_of(id));
    CURRENT.set(Some(std::ptr::from_mut(r).cast()));
    let _leave = Leave;
    let done = vm::get().ok_or("JVM 没有启动".to_string()).and_then(|vm| {
        vm.run(|env| {
            let c = vm.class(env, "rmc.bridge.ModLoading")?;
            let s = env.new_string(id)?;
            env.call_static_method(&c, "commit", "(Ljava/lang/String;)V", &[JValue::Object(&s)])?;
            Ok(())
        })
    });
    if let Err(e) = done {
        // 收集阶段都过了，这里出错是桥自己的问题；已经注册的留着，游戏照常启动
        world::log::error(format!("模组 {id} 注册到一半出错：{e}"));
    }
    let first = crate::is_first(id);
    if let Err(e) = crate::event::subscribe(r, id, first) {
        world::log::error(format!("模组 {id} 的事件监听装不上：{e}"));
    }
    if first {
        crate::payload::keep(r.late_payloads());
        r.on_config_dir(|_| {
            if let Err(e) = crate::event::lifecycle() {
                world::log::error(format!("兼容桥：启动阶段的事件出错：{e}"));
            }
        });
    }
}

pub fn with<R>(f: impl FnOnce(&mut Registrar) -> R) -> Result<R, String> {
    let p = CURRENT.get().ok_or("只能在注册时调")?;
    // SAFETY：`init` 期间有效，同一线程，`f` 里不会再进 Java
    Ok(f(unsafe { &mut *p }))
}

/// 引擎要 `&'static str`：同样的字只留一份。
pub(crate) fn leak(s: &str) -> &'static str {
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let set = g.get_or_insert_default();
    if let Some(&x) = set.get(s) {
        return x;
    }
    let x: &'static str = Box::leak(s.to_string().into_boxed_str());
    set.insert(x);
    x
}

/// 注册一个方块，返回 (方块下标, 第一个状态)；注册不上（重名、路径不合法，错误由 `modlist` 启动时一起报）是 None。
pub fn block(d: BlockDef) -> Result<Option<(u16, BlockId)>, String> {
    let bad = |what: &str| format!("方块 {} 的{what}不对", d.path);
    let [hardness, resistance, friction, speed, jump, volume, pitch] = d.nums[..] else { return Err(bad("数值个数")) };
    let [map_color, tool, occlude, _collide, random, lava, by_hand, replaceable] = d.flags[..] else { return Err(bad("开关个数")) };
    let [instrument, push, break_sound, step, place, hit, open, close] = &d.texts[..] else { return Err(bad("文字个数")) };

    let mut p = BlockProps::of().strength(hardness, resistance).friction(friction).speed_factor(speed).jump_factor(jump).map_color(map_color as u8).instrument(leak(instrument));
    p.push = PUSH.iter().find(|x| x.1 == push).map_or(Push::Normal, |x| x.0);
    p.sound = Some(SoundType { break_sound: leak(break_sound), step: leak(step), place: leak(place), hit: leak(hit), volume, pitch });
    (p.requires_correct_tool, p.occlusion, p.random_ticks, p.ignited_by_lava) = (tool != 0, occlude != 0, random != 0, lava != 0);
    p.replaceable = replaceable != 0;
    // 碰撞形状 Java 已经按 hasCollision 算好了，引擎不用再清
    p.collision = true;
    let engine = d.chain.split('>').any(|c| ENGINE_CLASSES.contains(&c));
    p = if engine {
        p.engine_class(leak(&d.chain))
    } else if d.chain.starts_with("Block>") || d.chain.is_empty() {
        p
    } else {
        p.extends(leak(&d.chain))
    };
    let mut count = 1;
    for ((name, values), &def) in d.prop_names.iter().zip(&d.prop_values).zip(&d.defaults) {
        let values: Vec<&'static str> = values.iter().map(|v| leak(v)).collect();
        let name = leak(name);
        let def = *values.get(def as usize).ok_or_else(|| bad("默认值"))?;
        count *= values.len();
        p = p.prop(Property::of(name, &values)).default_value(name, def);
    }
    if d.states.len() != count * 14 {
        return Err(bad("状态个数"));
    }
    let states = d
        .states
        .chunks_exact(14)
        .map(|s| {
            let shape = |i: i32| u16::try_from(i).ok().filter(|&i| (i as usize) < d.shapes.len()).ok_or_else(|| bad("形状下标"));
            let state = |i: i32| u32::try_from(i).ok().filter(|&i| (i as usize) < count).ok_or_else(|| bad("旋转、镜像后的状态"));
            Ok(StateData {
                shapes: [shape(s[0])?, shape(s[1])?, shape(s[2])?],
                dampen: (s[3] >= 0).then_some(s[3].min(15) as u8),
                light: s[4].clamp(0, 15) as u8,
                fluid: match s[5] {
                    1 => FluidState::Water,
                    2 => FluidState::Lava,
                    _ => FluidState::Empty,
                },
                turned: [state(s[6])?, state(s[7])?, state(s[8])?, state(s[9])?, state(s[10])?],
                analog: s[11] != 0,
                signal: s[12] != 0,
                shape_light: s[13] != 0,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let door = (!open.is_empty()).then(|| DoorSet { open: leak(open), close: leak(close), by_hand: by_hand != 0 });
    with(|r| {
        let b = JavaBlock { id: format!("{}:{}", r.mod_id(), d.path), overrides: d.overrides, engine, states, shapes: d.shapes, door, failed: AtomicU32::new(0) };
        let inside = b.overrides & ENTITY_INSIDE != 0;
        let key = r.block(&d.path, p, b);
        if key == BlockKey::NONE {
            return None;
        }
        if inside {
            r.entity_inside_block(key, crate::block::entity_inside);
        }
        KEYS.with_borrow_mut(|k| k.push(key));
        Some((key.block, key.default))
    })
}

/// 注册一种方块实体（compat-bridge-3 design.md D2）。`blocks` 是带它的方块注册时返回的状态编号。
pub fn block_entity(path: &str, title: &str, slots: i32, container: bool, ticker: bool, blocks: &[i32]) -> Result<(), String> {
    let slots = u8::try_from(slots).map_err(|_| format!("方块实体类型 {path} 的格子数 {slots} 不对"))?;
    let keys = KEYS.with_borrow(|all| {
        blocks
            .iter()
            .map(|&b| all.iter().find(|k| k.default as i32 == b).copied().ok_or_else(|| format!("方块实体类型 {path} 的方块 {b} 不是这个模组注册的")))
            .collect::<Result<Vec<_>, String>>()
    })?;
    let mut ty = BlockEntityType::new(keys, slots, leak(title)).data::<be::JavaData>().closed(be::closed).left(be::closed);
    ty.invalidate = Some(be::removed);
    if ticker {
        ty = ty.ticker(be::tick);
    }
    if !container {
        ty = ty.not_container();
    }
    with(|r| r.block_entity(path, ty))
}

/// `Native.registerItem` 的参数，各数的意思见那边。
pub struct ItemDef {
    pub path: String,
    pub ints: Vec<i32>,
    pub nums: Vec<f32>,
    pub converts_to: String,
    /// 刷怪蛋放出的生物的完整 id（`Native.registerSpawnEgg`）；普通物品是 None。
    pub egg: Option<String>,
}

/// 注册一个物品。返回背包编号，注册不上是 -1。
pub fn item(d: ItemDef) -> Result<i32, String> {
    let path = &d.path;
    let bad = || format!("物品 {path} 的参数个数不对");
    let [base, max_stack, durability, block_name, overrides, edible, nutrition, always, drink] = d.ints[..] else { return Err(bad()) };
    let [modifier, seconds] = d.nums[..] else { return Err(bad()) };
    let mut p = ItemProps::of().stacks_to(max_stack.clamp(1, 99) as u8);
    if durability > 0 {
        p = p.durability(durability.min(u16::MAX as i32) as u16);
    }
    if block_name != 0 {
        p = p.use_block_description_prefix();
    }
    if edible != 0 {
        let food = FoodProps::of(nutrition, modifier);
        p = p.food(if always != 0 { food.always_edible() } else { food }).consume_seconds(seconds);
        if drink != 0 {
            p = p.drink();
        }
    }
    if !d.converts_to.is_empty() {
        p.using_converts_to = Some(Identifier::parse(&d.converts_to).map_err(|e| format!("物品 {path} 吃完换成的 {} 不合法：{}", d.converts_to, e.0))?);
    }
    let block = match BlockId::try_from(base) {
        Ok(b) => Some(KEYS.with_borrow(|k| k.iter().find(|k| k.default == b).copied()).ok_or_else(|| format!("物品 {path} 的方块不是这个模组注册的"))?),
        Err(_) => None,
    };
    // 刷怪蛋：只认这个模组这次注册的走桥生物（compat-bridge-4 design.md D1）；别的类型写错误、当成普通物品
    let egg = d.egg.as_deref().and_then(|ty| {
        let key = crate::mob::key_named(ty);
        if key.is_none() {
            world::log::error(format!("刷怪蛋 {path} 放出的 {ty} 不是这个模组注册的走桥生物，兼容桥还不支持，当成普通物品"));
        }
        key
    });
    let key = with(|r| {
        let key = match (block, egg) {
            (_, Some(ty)) => r.spawn_egg_item(path, p, ty),
            (Some(k), None) => r.block_item_named(path, k, p),
            (None, None) => r.item(path, p),
        };
        if key != ItemKey::NONE {
            ITEMS.with_borrow_mut(|i| i.push(key));
        }
        if overrides != 0 {
            let id = format!("{}:{path}", r.mod_id());
            r.behave(key, JavaItem { id, overrides: overrides as u32, failed: AtomicU32::new(0) });
        }
        key
    })?;
    Ok(if key == ItemKey::NONE { -1 } else { key.item as i32 })
}

/// 往引擎已有的物品页里加这个模组这次注册的物品（`BuildCreativeModeTabContentsEvent.accept`）。
pub fn tab_accept(tab: &str, items: &[i32]) -> Result<(), String> {
    let keys = ITEMS.with_borrow(|all| {
        items.iter().map(|&i| all.iter().find(|k| k.item as i32 == i).copied().ok_or_else(|| format!("加进物品页 {tab} 的物品 {i} 不是这个模组注册的"))).collect::<Result<Vec<_>, String>>()
    })?;
    with(|r| keys.into_iter().for_each(|k| r.creative_tab_accept(tab, k)))
}

pub fn tab(path: &str, title: String, icon: BlockId, items: Vec<BlockId>) -> Result<(), String> {
    if Identifier::of("minecraft", path).is_err() {
        return Err(format!("创造模式物品页的路径 {path} 不合法"));
    }
    with(|r| r.creative_tab(path, CreativeTab { title, icon, items }))
}
