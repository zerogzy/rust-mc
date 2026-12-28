//! 右键方块时常用的几件小事，和方块实体自己的数据怎么存。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::{BlockCtx, BlockEntityData, BlockId, Cmd, DVec3, Extra, IVec3, Slot, Stack, command::Text, reg};

/// 拿 serde 当存档格式。
macro_rules! saved {
    ($t:ty) => {
        impl modapi::BlockEntityData for $t {
            fn load_additional(&mut self, t: &modapi::Tag) {
                *self = serde_json::from_value(serde_json::Value::Object(t.clone())).unwrap_or_default();
            }
            fn save_additional(&self, out: &mut modapi::Tag) {
                if let Ok(serde_json::Value::Object(m)) = serde_json::to_value(self) {
                    out.extend(m);
                }
            }
        }
    };
}
pub(crate) use saved;

/// 这一格方块实体自己的数据，没有就放一份默认的。
pub fn data<'a, T: BlockEntityData + Default + Clone + PartialEq>(e: &'a mut Edits<'_>, p: IVec3) -> &'a mut T {
    let x = &mut e.entity(p).extra;
    if x.get::<T>().is_none() {
        *x = Extra::new(T::default());
    }
    x.get_mut().expect("刚放进去")
}

pub fn held(c: &BlockCtx) -> Slot {
    c.held().and_then(|h| h.1)
}

pub fn offhand(c: &BlockCtx) -> bool {
    c.held().is_some_and(|h| h.0)
}

/// 右键时按着潜行。
pub fn shift(c: &BlockCtx) -> bool {
    c.player_look().is_some_and(|l| l.2)
}

/// 手里的用掉一个，创造模式不扣。
pub fn spend(c: &mut BlockCtx) {
    if !c.creative()
        && let Some(s) = held(c)
    {
        c.set_held(s.with(s.count - 1));
    }
}

/// 快捷栏上面的话。
pub fn say(c: &mut BlockCtx, key: &'static str) {
    c.cmd(Cmd::Overlay(Text::translatable(key, &[])));
}

pub fn on(id: BlockId, prop: &str) -> bool {
    reg().is(id, prop, "true")
}

pub fn with(id: BlockId, prop: &str, v: &str) -> BlockId {
    reg().with(id, prop, v)
}

pub fn withb(id: BlockId, prop: &str, v: bool) -> BlockId {
    reg().with(id, prop, if v { "true" } else { "false" })
}

pub fn num(id: BlockId, prop: &str) -> u32 {
    reg().get(id, prop).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn set_num(id: BlockId, prop: &str, v: u32) -> BlockId {
    reg().with(id, prop, &v.to_string())
}

pub fn face(id: BlockId, d: usize) -> BlockId {
    reg().with(id, "facing", modapi::dir::DIR_NAMES[d])
}

pub fn half(id: BlockId, v: &str) -> bool {
    reg().is(id, "half", v)
}

/// 0 东西、1 上下、2 南北。
pub fn axis(d: usize) -> usize {
    d / 2
}

pub fn horizontal(d: usize) -> bool {
    axis(d) != 1
}

/// 原版的方块，默认状态。
pub fn base_vanilla(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有原版方块 {name}"))
}

/// 方块在不在标签里；自己的要写全 `farmersdelight:…`。
pub fn tag(id: BlockId, t: &str) -> bool {
    reg().tag(id, t)
}

/// 拿的是刀（`#farmersdelight:tools/knives`）。
pub fn knife(s: Slot) -> bool {
    s.is_some_and(|s| modapi::item_tag(&s, "farmersdelight:tools/knives"))
}

pub fn shears(s: Slot) -> bool {
    s.is_some_and(|s| s.name() == "shears" || modapi::item_tag(&s, "c:tools/shear"))
}

/// 自己的声音，在格子中心响。
pub fn sound(e: &mut Edits, p: IVec3, name: &'static str, volume: f32, pitch: f32) {
    e.lv.sound(p, name, volume, pitch);
}

/// 从 `at` 往 `vel` 抛出一叠。
pub fn throw(e: &mut Edits, at: DVec3, vel: DVec3, stack: Stack) {
    e.lv.events.push(Event::Throw { pos: at, vel, stack });
}
