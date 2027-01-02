//! 右键方块时常用的几件小事，和方块实体、物品上的数据怎么存。森罗烧烤也用这里的。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::building::world::blocks::flag;
use modapi::components::{Patch, Tag as Nbt, apply, patch};
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockEntity, BlockEntityData, BlockId, BlockView, Cause, Cmd, DVec3, Extra, IVec3, Identifier, SavedStacks, Slot, Stack, Support, command::Text, item_tag, reg};
use serde::{Deserialize, Serialize};

/// 拿 serde 当存档格式。
#[macro_export]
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

fn zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 厨具除了物品（`BlockEntity::items`）和四个小数（`BlockEntity::data`）以外存的，各用其中几项。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// 正在做的配方的编号（从 1 数，0 = 没有），或者竹筛每格的两位记号。
    #[serde(skip_serializing_if = "zero")]
    pub recipe: u16,
    /// 蒸笼每格 [蒸了多久, 要蒸多久]。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cooks: Vec<[u16; 2]>,
    /// 这锅菜要盛在什么里（物品名，空 = 不用）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vessel: String,
    /// 锅里撒的调料（森罗烧烤），一份一个名字。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub season: Vec<String>,
    /// 石磨转一圈几刻、停下时的角度。
    #[serde(skip_serializing_if = "zero")]
    pub speed: u16,
    #[serde(skip_serializing_if = "zero")]
    pub angle: f32,
}

saved!(Home);

/// 这一格方块实体自己的数据，没有就放一份默认的。
pub fn data<'a, T: BlockEntityData + Default + Clone + PartialEq>(e: &'a mut Edits<'_>, p: IVec3) -> &'a mut T {
    let x = &mut e.entity(p).extra;
    if x.get::<T>().is_none() {
        *x = Extra::new(T::default());
    }
    x.get_mut().expect("刚放进去")
}

/// 这一格的方块实体。
pub fn be<'a>(c: &'a mut BlockCtx, p: IVec3) -> &'a mut BlockEntity {
    c.edits().entity(p)
}

pub fn home<'a>(c: &'a mut BlockCtx, p: IVec3) -> &'a mut Home {
    data(c.edits(), p)
}

// ---- 手 ----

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

/// 手里的用掉 `n` 个，创造模式不扣。
pub fn spend(c: &mut BlockCtx, n: u8) {
    if !c.creative()
        && let Some(s) = held(c)
    {
        c.set_held(s.with(s.count.saturating_sub(n)));
    }
}

/// `ItemUtils.createFilledResult`：用一个换一个，创造模式不换。
pub fn trade(c: &mut BlockCtx, s: Slot) {
    let Some(s) = s else { return };
    if c.creative() {
        return;
    }
    spend(c, 1);
    hand_give(c, Some(s));
}

/// 给到手上：空手直接拿着，不然进背包（`ItemUtils.getItemToLivingEntity`）。
pub fn hand_give(c: &mut BlockCtx, s: Slot) {
    let Some(s) = s else { return };
    if held(c).is_none() { c.set_held(Some(s)) } else { c.give(s) }
}

/// 快捷栏上面的话。
pub fn say(c: &mut BlockCtx, key: &'static str, args: Vec<Text>) {
    c.cmd(Cmd::Overlay(Text::with(key, args)));
}

/// 物品的名字，填进话里。
pub fn title(id: BlockId) -> Text {
    Text::ItemName(Stack::new(id, 1))
}

/// 烫手。
pub fn scald(c: &mut BlockCtx) {
    c.hurt(Cause::InFire, 1.0);
}

// ---- 方块状态 ----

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

/// 属性的最大值（几口、几份的上限各个方块不一样）。
pub fn max_num(id: BlockId, prop: &str) -> u32 {
    reg().block(id).props.iter().find(|x| x.name == prop).map_or(0, |x| x.values.iter().filter_map(|v| v.parse().ok()).max().unwrap_or(0))
}

pub fn face(id: BlockId, d: usize) -> BlockId {
    reg().with(id, "facing", DIR_NAMES[d])
}

/// 0 东西、1 上下、2 南北。
pub fn axis(d: usize) -> usize {
    d / 2
}

pub fn horizontal(d: usize) -> bool {
    axis(d) != 1
}

/// 朝着这个方向的 yaw。
pub fn yaw(d: usize) -> f32 {
    match d {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    }
}

pub fn same_block(a: BlockId, b: BlockId) -> bool {
    reg().state(a).block == reg().state(b).block
}

/// 原版的方块，默认状态。
pub fn base_vanilla(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有原版方块 {name}"))
}

/// 方块在不在标签里；自己的要写全 `kaleidoscope_cookery:…`。
pub fn tag(id: BlockId, t: &str) -> bool {
    reg().tag(id, t)
}

pub fn replaceable(id: BlockId) -> bool {
    id == AIR || reg().state(id).flag(flag::REPLACEABLE)
}

/// 下面那格的顶面是实心的。
pub fn floor(v: &BlockView, p: IVec3) -> bool {
    v.is_face_sturdy(p + vec(DOWN), UP, Support::Full)
}

/// 上面那格的底面能挂东西。
pub fn hook(v: &BlockView, p: IVec3) -> bool {
    v.is_face_sturdy(p + vec(UP), DOWN, Support::Center)
}

/// `IPot.hasHeatSource`：下面有 `lit` 的看点没点着，没有的看标签。
pub fn hot(v: &BlockView, p: IVec3) -> bool {
    hot_at(v.get(p + vec(DOWN)))
}

/// 放在这个方块上面热不热。
pub fn hot_at(b: BlockId) -> bool {
    if reg().block(b).has("lit") { on(b, "lit") } else { tag(b, "kaleidoscope_cookery:heat_source_blocks_without_lit") }
}

// ---- 物品 ----

/// 厨刀（`#kaleidoscope_cookery:kitchen_knife`）。
pub fn knife(s: Slot) -> bool {
    is(s, "kaleidoscope_cookery:kitchen_knife")
}

pub fn is(s: Slot, t: &str) -> bool {
    s.is_some_and(|s| item_tag(&s, t))
}

/// 物品的全名，空手是空串。
pub fn name_of(s: Slot) -> &'static str {
    s.map_or("", |s| s.name())
}

const DATA: &str = "minecraft:custom_data";

/// 记在物品 `custom_data` 里的一条。
pub fn note<T: serde::de::DeserializeOwned>(s: &Stack, key: &str) -> Option<T> {
    match patch(s.comps()).get(DATA)?.as_ref()?.as_compound()?.get(key)? {
        Nbt::String(v) => serde_json::from_str(v).ok(),
        _ => None,
    }
}

/// 写一条到物品上，None 是去掉；`custom_data` 里别人的不动。
pub fn with_note<T: Serialize>(mut s: Stack, key: &str, v: Option<&T>) -> Stack {
    let mut data = patch(s.comps()).get(DATA).and_then(|t| t.as_ref()?.as_compound()).cloned().unwrap_or_default();
    match v.and_then(|v| serde_json::to_string(v).ok()) {
        Some(v) => data.insert(key.into(), Nbt::String(v)),
        None => data.remove(key),
    };
    let more: Patch = [(DATA.to_string(), (!data.is_empty()).then_some(Nbt::Compound(data)))].into();
    apply(&mut s, &more);
    s
}

/// 旧存档把格子写在自定义数据里，只读旧格式。
#[derive(Default, Serialize, Deserialize)]
struct Packed(Vec<(u8, SavedStacks)>);

const ITEMS: &str = "kaleidoscope_cookery:items";

/// 物品里装的 `n` 格。
pub fn unpack(s: &Stack, n: usize) -> Vec<Slot> {
    if !s.contents().is_empty() {
        return s.contents_sized(n);
    }
    let mut out = vec![None; n];
    for (i, x) in note::<Packed>(s, ITEMS).unwrap_or_default().0 {
        if let Some(slot) = out.get_mut(i as usize) {
            *slot = x.0.first().cloned();
        }
    }
    out
}

/// 把几格东西装进物品，全空就什么也不写。
pub fn pack(s: Stack, items: &[Slot]) -> Stack {
    let s = if note::<Packed>(&s, ITEMS).is_some() { with_note::<Packed>(s, ITEMS, None) } else { s };
    s.with_contents(items.to_vec())
}

/// 物品里装着东西没有。
pub fn packed(s: &Stack) -> bool {
    !s.contents().is_empty() || note::<serde_json::Value>(s, ITEMS).is_some()
}

/// `canFitInsideContainerItems`：潜影盒、收纳袋、便当袋这些不能再装进别的。
pub fn fits(s: &Stack) -> bool {
    !(s.name().ends_with("shulker_box") || s.name().ends_with("bundle") || s.name() == "kaleidoscope_cookery:transmutation_lunch_bag")
}

// ---- 声音、粒子、抛东西 ----

/// 在格子中心响一声。
pub fn sound(c: &mut BlockCtx, p: IVec3, name: &str, volume: f32, pitch: f32) {
    c.edits().lv.sound(p, name, volume, pitch);
}

/// 两个随机数相减，-1..1。
pub fn spread(c: &mut BlockCtx) -> f32 {
    c.random_float() - c.random_float()
}

/// 从 `at` 往 `vel` 抛出一叠。
pub fn throw(c: &mut BlockCtx, at: DVec3, vel: DVec3, stack: Stack) {
    c.edits().lv.events.push(Event::Throw { pos: at, vel, stack });
}

/// 飞出这样东西的碎屑。
pub fn bits(c: &mut BlockCtx, id: BlockId, pos: DVec3, count: u32) {
    c.edits().lv.events.push(Event::Bits { id, pos, count });
}

/// 几缕白汽（CookingParticle），在 `at` 四周 `spread` 里散开。
pub fn steam(c: &mut BlockCtx, at: DVec3, spread: DVec3, n: u32) {
    for _ in 0..n {
        let mut r = || c.random_float() as f64 * 2.0 - 1.0;
        let off = DVec3::new(r(), r(), r()) * spread;
        c.cmd(Cmd::send_particles(own_id("cooking_particle"), at + off, 1, DVec3::ZERO, 0.05));
    }
}

/// 汤面上的泡（StockpotParticle）。
pub fn stew(c: &mut BlockCtx, at: DVec3, color: u32) {
    let Cmd::Particles(x) = Cmd::send_particles(own_id("stockpot_particle"), at, 2, DVec3::ZERO, 0.0) else { return };
    c.cmd(Cmd::Particles(x.color(color)));
}

fn own_id(path: &str) -> Identifier {
    Identifier::of(crate::MOD.id, path).expect("写死的名字")
}

/// 吃一口摆着的：不饿、又不是随时能吃的，返回 false。
pub fn munch(c: &mut BlockCtx, food: i32, saturation: f32, always: bool) -> bool {
    let ok = always || c.hungry();
    if ok {
        c.cmd(Cmd::Eat { food, saturation });
    }
    ok
}

/// 放下方块的声音。
pub fn placed(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    c.edits().lv.events.push(Event::Placed { pos: p, id });
}
