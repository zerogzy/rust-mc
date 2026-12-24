//! 流体表：水、岩浆和模组登记的流体（openspec 变更 mod-fluids，design.md D1、D2）。
//!
//! 名字、属性和默认值照 NeoForge 26.3：[`FluidTypeProps`] ↔ `FluidType.Properties`，[`FluidProps`] ↔ `BaseFlowingFluid.Properties`，
//! [`Builder::fluid_block`] ↔ `LiquidBlock`，[`Builder::bucket`] ↔ `BucketItem`。每格状态里存的是编号（[`State::liquid`]），
//! 查 [`Registry::fluids`] 得到流速、每格降级这些。

use super::builder::{BlockProps, Builder, ItemProps, Property, Shapes};
use super::{Push, Registry, State, fluid};
use crate::BlockId;
use crate::id::Identifier;
use glam::DVec3;

/// 流体编号：没有。
pub const NO_FLUID: u8 = 0;
pub const WATER: u8 = 1;
pub const LAVA: u8 = 2;
/// 模组流体从这个编号开始，按登记顺序。
pub const FIRST_MOD: u8 = 3;

/// 自己的移动（`FluidType.move`）能对玩家做的事。
pub trait FluidMover {
    fn delta(&self) -> DVec3;
    fn set_delta(&mut self, v: DVec3);
    fn sprinting(&self) -> bool;
    /// 踩着地。
    fn on_ground(&self) -> bool;
    /// `Entity.moveRelative`：按朝向把方向键的方向加进速度。
    fn move_relative(&mut self, speed: f32, input: DVec3);
    /// `Entity.move(MoverType.SELF, getDeltaMovement())`：按现在的速度走一步，会碰撞。
    fn do_move(&mut self);
}

/// `FluidType.move(entity, movementVector, gravity)`：返回真表示自己处理了移动。
pub type MoveFn = fn(&mut dyn FluidMover, DVec3, f64) -> bool;

/// 流体类型的属性（NeoForge `FluidType.Properties`）。
///
/// 现在起作用的：`is_water_like`、`can_swim`、`can_push_entity`、`motion_scale`、`movement`、`sound_fill`、`sound_empty`；
/// 其余只登记、查得到（mod-fluids 的 debt.md）。
#[derive(Clone, Debug)]
pub struct FluidTypeProps {
    pub description_id: Option<&'static str>,
    pub motion_scale: f64,
    pub can_push_entity: bool,
    pub can_swim: bool,
    pub can_drown: bool,
    pub fall_distance_modifier: f32,
    pub can_extinguish: bool,
    pub can_convert_to_source: bool,
    pub supports_boating: bool,
    pub can_hydrate: bool,
    pub light_level: i32,
    pub density: i32,
    pub temperature: i32,
    pub viscosity: i32,
    /// 走水的移动、入水声、清掉落距离（`isWaterLike`）。
    pub is_water_like: bool,
    /// 舀起来的声音（`SoundActions.BUCKET_FILL`），没有时不出声。
    pub sound_fill: Option<&'static str>,
    /// 倒出去的声音（`SoundActions.BUCKET_EMPTY`），没有时是 `item.bucket.empty`。
    pub sound_empty: Option<&'static str>,
    /// 覆盖 `FluidType.move`。没有时：像水的走水的移动，不像的在里面没有移动。
    pub movement: Option<MoveFn>,
}

impl Default for FluidTypeProps {
    fn default() -> Self {
        Self {
            description_id: None,
            motion_scale: 0.014,
            can_push_entity: true,
            can_swim: true,
            can_drown: true,
            fall_distance_modifier: 0.5,
            can_extinguish: false,
            can_convert_to_source: false,
            supports_boating: false,
            can_hydrate: false,
            light_level: 0,
            density: 1000,
            temperature: 300,
            viscosity: 1000,
            is_water_like: false,
            sound_fill: None,
            sound_empty: None,
            movement: None,
        }
    }
}

macro_rules! setters {
    ($($(#[$doc:meta])* $name:ident: $ty:ty),* $(,)?) => {
        $($(#[$doc])* pub fn $name(mut self, v: $ty) -> Self { self.$name = v; self })*
    };
}

impl FluidTypeProps {
    /// `FluidType.Properties.create()`。
    pub fn of() -> Self {
        Self::default()
    }

    setters! {
        motion_scale: f64,
        can_push_entity: bool,
        can_swim: bool,
        can_drown: bool,
        fall_distance_modifier: f32,
        can_extinguish: bool,
        can_convert_to_source: bool,
        supports_boating: bool,
        can_hydrate: bool,
        /// 0..=15；方块发不发光看方块自己的 [`BlockProps::light_level`]。
        light_level: i32,
        density: i32,
        temperature: i32,
        /// 不能是负的。
        viscosity: i32,
        is_water_like: bool,
    }

    /// 名字的语言键，默认 `fluid_type.<命名空间>.<路径>`。
    pub fn description_id(mut self, key: &'static str) -> Self {
        self.description_id = Some(key);
        self
    }

    /// `sound(SoundActions.BUCKET_FILL, …)`。
    pub fn sound_fill(mut self, name: &'static str) -> Self {
        self.sound_fill = Some(name);
        self
    }

    /// `sound(SoundActions.BUCKET_EMPTY, …)`。
    pub fn sound_empty(mut self, name: &'static str) -> Self {
        self.sound_empty = Some(name);
        self
    }

    /// 覆盖 `FluidType.move`。
    pub fn movement(mut self, f: MoveFn) -> Self {
        self.movement = Some(f);
        self
    }
}

/// 流体怎么流（NeoForge `BaseFlowingFluid.Properties`；方块和桶登记时自己接上）。
#[derive(Clone, Copy, Debug)]
pub struct FluidProps {
    pub slope_find_distance: i32,
    pub level_decrease_per_block: i32,
    pub explosion_resistance: f32,
    pub tick_rate: i32,
}

impl Default for FluidProps {
    fn default() -> Self {
        Self { slope_find_distance: 4, level_decrease_per_block: 1, explosion_resistance: 1.0, tick_rate: 5 }
    }
}

impl FluidProps {
    pub fn of() -> Self {
        Self::default()
    }

    setters! {
        /// 找坑看几格（1..=16）。
        slope_find_distance: i32,
        /// 每格降几级（1..=8）。
        level_decrease_per_block: i32,
        explosion_resistance: f32,
        /// 隔几刻流一步（至少 1）。
        tick_rate: i32,
    }
}

/// 登记好的流体类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidTypeKey(pub(crate) u16);

impl FluidTypeKey {
    /// 登记出错时给的，不能用。
    pub const NONE: Self = Self(u16::MAX);
}

/// 登记好的流体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidKey {
    /// 编号（[`State::liquid`]）；0 是登记出错的。
    pub kind: u8,
    pub id: Identifier,
}

impl FluidKey {
    pub const NONE: Self = Self { kind: NO_FLUID, id: Identifier::AIR };
}

/// 流体表里的一种流体。
#[derive(Clone, Debug)]
pub struct FluidDef {
    /// 源、流动的 id。
    pub source: Identifier,
    pub flowing: Identifier,
    /// 类型的 id 和属性。
    pub type_id: Identifier,
    pub ty: FluidTypeProps,
    pub props: FluidProps,
    /// 流体方块的第一个状态（源）；没有时倒不出来、也流不动。
    pub block: Option<BlockId>,
    /// 桶（背包编号）。
    pub bucket: Option<BlockId>,
}

impl FluidDef {
    /// 某个 `level`（0 源，1..=7 流动，8 起下落）的方块状态。
    pub fn state(&self, level: u32) -> Option<BlockId> {
        self.block.map(|b| b + level as BlockId)
    }
}

/// 状态的流体位对应的编号：只认得水和岩浆，模组流体由 [`Builder::fluid_block`] 写。
pub(crate) fn kind_of(bits: u8) -> u8 {
    if bits & fluid::WATER != 0 {
        WATER
    } else if bits & fluid::LAVA != 0 {
        LAVA
    } else {
        NO_FLUID
    }
}

/// 空的、水、岩浆这三项。
pub(crate) fn vanilla(block: impl Fn(&str) -> Option<BlockId>, item: impl Fn(&str) -> Option<BlockId>) -> Vec<FluidDef> {
    let id = |p: &str| Identifier::of(crate::id::MINECRAFT, p).expect("原版流体的名字");
    let empty = FluidTypeProps::of().description_id("block.minecraft.air").motion_scale(1.0).can_push_entity(false).can_swim(false).can_drown(false).fall_distance_modifier(1.0);
    let water = FluidTypeProps::of()
        .description_id("block.minecraft.water")
        .fall_distance_modifier(0.0)
        .can_extinguish(true)
        .can_convert_to_source(true)
        .supports_boating(true)
        .can_hydrate(true)
        .is_water_like(true)
        .sound_fill("item.bucket.fill")
        .sound_empty("item.bucket.empty");
    let lava = FluidTypeProps::of()
        .description_id("block.minecraft.lava")
        .can_swim(false)
        .can_drown(false)
        .motion_scale(0.007 / 3.0)
        .light_level(15)
        .density(3000)
        .viscosity(6000)
        .temperature(1300)
        .sound_fill("item.bucket.fill_lava")
        .sound_empty("item.bucket.empty_lava");
    let def = |name: &str, flowing: &str, ty, props, bucket: &str| FluidDef { source: id(name), flowing: id(flowing), type_id: id(name), ty, props, block: block(name), bucket: item(bucket) };
    vec![
        FluidDef { block: None, bucket: None, ..def("empty", "empty", empty, FluidProps::of(), "") },
        def("water", "flowing_water", water, FluidProps::of().explosion_resistance(100.0), "water_bucket"),
        def("lava", "flowing_lava", lava, FluidProps { slope_find_distance: 2, level_decrease_per_block: 2, explosion_resistance: 100.0, tick_rate: 30 }, "lava_bucket"),
    ]
}

impl BlockProps {
    /// 流体方块的属性，照 26.3 水方块的 `Properties`：没有碰撞、硬度 100、活塞一推就没。
    pub fn liquid() -> Self {
        Self::of().no_collision().no_occlusion().strength(100.0, 100.0).push_reaction(Push::Pop)
    }
}

impl Registry {
    /// 编号对应的流体。
    #[inline]
    pub fn fluid_def(&self, kind: u8) -> &FluidDef {
        &self.fluids[kind as usize]
    }

    /// 按完整 id 找流体（源或流动的 id 都行）：编号和是不是源。
    pub fn fluid(&self, id: &str) -> Option<(u8, bool)> {
        self.fluids.iter().enumerate().skip(1).find_map(|(k, d)| (d.source.as_str() == id || d.flowing.as_str() == id).then(|| (k as u8, d.source.as_str() == id)))
    }

    /// 按桶的短名找流体（`water_bucket`、`mymod:oil_bucket`）。
    pub fn fluid_of_bucket(&self, name: &str) -> Option<u8> {
        self.fluids.iter().position(|d| d.bucket.and_then(|b| self.item_of(b)).is_some_and(|i| i.name == name)).map(|k| k as u8)
    }

    /// 是模组流体的桶时，它的编号。
    pub fn mod_bucket(&self, name: &str) -> Option<u8> {
        // 没有模组流体时不查
        if self.fluids.len() <= FIRST_MOD as usize { None } else { self.fluid_of_bucket(name).filter(|&k| k >= FIRST_MOD) }
    }
}

impl Builder {
    /// 登记流体类型。重名、亮度不在 0..=15、粘度是负的时报错，报错里含有 id。
    pub fn fluid_type(&mut self, id: Identifier, props: FluidTypeProps) -> Result<FluidTypeKey, String> {
        if self.fluid_types.iter().any(|t| t.0 == id) || self.registry().fluids.iter().any(|d| d.type_id == id) {
            return Err(format!("流体类型 {id} 重复注册"));
        }
        if !(0..=15).contains(&props.light_level) {
            return Err(format!("流体类型 {id} 的亮度 {} 不在 0..=15", props.light_level));
        }
        if props.viscosity < 0 {
            return Err(format!("流体类型 {id} 的粘度 {} 是负的", props.viscosity));
        }
        let k = u16::try_from(self.fluid_types.len()).ok().filter(|&k| k != u16::MAX).ok_or_else(|| "流体类型太多".to_string())?;
        self.fluid_types.push((id, props));
        Ok(FluidTypeKey(k))
    }

    /// 登记一种流体：源 `source`、流动 `flowing`。重名、数值不合法、超过 253 种时报错，报错里含有 id。
    pub fn fluid(&mut self, source: Identifier, flowing: Identifier, ty: FluidTypeKey, props: FluidProps) -> Result<FluidKey, String> {
        for id in [source, flowing] {
            if self.registry().fluid(id.as_str()).is_some() || source == flowing {
                return Err(format!("流体 {id} 重复注册"));
            }
        }
        let Some((type_id, ty)) = self.fluid_types.get(ty.0 as usize).cloned() else { return Err(format!("流体 {source} 的类型没有注册")) };
        let check = |ok: bool, what: &str, v: i32, range: &str| if ok { Ok(()) } else { Err(format!("流体 {source} 的{what} {v} 不在 {range}")) };
        check((1..=8).contains(&props.level_decrease_per_block), "每格降级", props.level_decrease_per_block, "1..=8")?;
        check((1..=16).contains(&props.slope_find_distance), "找坡距离", props.slope_find_distance, "1..=16")?;
        check(props.tick_rate >= 1, "流速", props.tick_rate, "1 以上")?;
        let fluids = &mut self.registry_mut().fluids;
        let kind = u8::try_from(fluids.len()).map_err(|_| format!("流体 {source}：模组流体超过 {} 种", 256 - FIRST_MOD as usize))?;
        fluids.push(FluidDef { source, flowing, type_id, ty, props, block: None, bucket: None });
        Ok(FluidKey { kind, id: source })
    }

    /// 登记流体方块（`LiquidBlock`），返回源的状态。属性 `level` 0..=15 自己加；形状、挡光、能不能被替换照水的同一个 `level`，
    /// 发光、硬度、声音这些用 `props` 的。这种流体已经有方块时报错。
    pub fn fluid_block(&mut self, id: Identifier, key: FluidKey, props: &BlockProps) -> Result<BlockId, String> {
        let k = self.own_fluid(id, "方块", key, |d| d.block.is_some())?;
        let props = BlockProps { props: vec![Property::int("level", 0, 15)], defaults: Vec::new(), ..props.clone() };
        let base = self.block_lit(id, &props, &mut |_| (Shapes::default(), None, 0))?;
        let r = self.registry_mut();
        let water = r.default_of("water").ok_or("没有水方块")?;
        for level in 0..16 {
            let w = *r.state(water + level);
            let s = &mut r.states[(base + level) as usize];
            let random = s.flags & super::flag::RANDOM_TICK;
            *s = State { block: s.block, light: s.light, flags: w.flags | random, fluid: w.fluid & !fluid::WATER, liquid: key.kind, ..w };
        }
        // 照原版的类派发：`sim` 里是 `Kind::Liquid`
        r.blocks.last_mut().expect("刚加的方块").class = "LiquidBlock";
        r.fluids[k].block = Some(base);
        Ok(base)
    }

    /// 登记桶（`BucketItem`），返回背包编号。这种流体已经有桶时报错。
    pub fn bucket(&mut self, id: Identifier, key: FluidKey, props: &ItemProps) -> Result<BlockId, String> {
        let k = self.own_fluid(id, "桶", key, |d| d.bucket.is_some())?;
        let item = self.item(id, props, None)?;
        let r = self.registry_mut();
        r.items.last_mut().expect("刚加的物品").class = "BucketItem";
        r.fluids[k].bucket = Some(item);
        Ok(item)
    }

    fn own_fluid(&self, id: Identifier, what: &str, key: FluidKey, taken: impl Fn(&FluidDef) -> bool) -> Result<usize, String> {
        let k = key.kind as usize;
        match self.registry().fluids.get(k) {
            Some(d) if key.kind >= FIRST_MOD && d.source == key.id => {
                if taken(d) {
                    return Err(format!("{what} {id}：流体 {} 已经有{what}了", d.source));
                }
                Ok(k)
            }
            _ => Err(format!("{what} {id} 的流体没有注册")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Identifier {
        Identifier::parse(s).unwrap()
    }

    #[test]
    fn liquid_block_copies_water() {
        let mut b = Builder::vanilla();
        let ty = b.fluid_type(id("t:oil"), FluidTypeProps::of()).unwrap();
        let oil = b.fluid(id("t:oil"), id("t:flowing_oil"), ty, FluidProps::of()).unwrap();
        let base = b.fluid_block(id("t:oil"), oil, &BlockProps::liquid().light_level(7)).unwrap();
        let bucket = b.bucket(id("t:oil_bucket"), oil, &ItemProps::of().stacks_to(1)).unwrap();
        let r = b.finish().unwrap();
        let water = r.default_of("water").unwrap();
        for level in 0..16 {
            let (o, w) = (r.state(base + level), r.state(water + level));
            assert_eq!((o.liquid, o.light, o.dampen, o.flags, o.outline, o.collision), (3, 7, w.dampen, w.flags, w.outline, w.collision), "level {level}");
            assert_eq!(o.fluid, w.fluid & !fluid::WATER);
            assert!(!o.water() && !o.lava() && o.fluid_amount() > 0);
            assert_eq!(r.get(base + level, "level"), Some(level.to_string().as_str()));
        }
        assert_eq!((r.mod_bucket("t:oil_bucket"), r.mod_bucket("water_bucket"), r.fluid_of_bucket("water_bucket")), (Some(3), None, Some(WATER)));
        assert_eq!((r.fluid_def(3).block, r.fluid_def(3).bucket), (Some(base), Some(bucket)));
    }

    #[test]
    fn state_did_not_grow() {
        assert_eq!(std::mem::size_of::<State>(), 28);
    }

    /// 每个带水、带岩浆的状态都有编号，别的都是 0。
    #[test]
    fn vanilla_states_have_kinds() {
        let r = Builder::vanilla().finish().unwrap();
        for s in &r.states {
            assert_eq!(s.liquid, kind_of(s.fluid));
            assert_eq!(s.liquid != 0, s.fluid != 0);
        }
        assert_eq!(r.fluid("minecraft:flowing_lava"), Some((LAVA, false)));
        assert_eq!(r.fluid_def(WATER).block, r.default_of("water"));
    }
}
