//! 原版的方块表：每个方块的属性，每个状态的性质（实不实心、能不能替换、哪几面托得住东西、含什么流体）。
//! `blocks.txt` 由 `tools/地物导出` 从原版导出，格式见 `tests/data/features/README.md`。

use std::collections::HashMap;
use std::sync::LazyLock;

use structure::{Direction, Rotation};

use super::block_rules::Rule;
use crate::BlockState;

/// 方块状态，编号照原版的状态表连续排。
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct State(u16);

/// 方块（不分状态），编号照原版的登记次序。
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(u16);

struct Property {
    name: &'static str,
    values: Vec<&'static str>,
    /// 这个属性的值加一，状态编号加多少。
    stride: u16,
}

struct BlockDef {
    name: &'static str,
    first: u16,
    default: u16,
    properties: Vec<Property>,
    rule: Rule,
}

#[derive(Clone, Copy)]
struct StateInfo {
    block: u16,
    fluid: u8,
    flags: u32,
}

/// 状态里的流体（`FluidState`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fluid {
    /// 流体的登记名，没有流体是 `minecraft:empty`。
    pub name: &'static str,
    pub amount: u8,
    pub source: bool,
    pub water: bool,
    pub lava: bool,
}

impl Fluid {
    pub fn is_empty(self) -> bool {
        self.amount == 0
    }
}

struct Table {
    blocks: Vec<BlockDef>,
    states: Vec<StateInfo>,
    names: HashMap<&'static str, BlockId>,
    fluids: Vec<Fluid>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| Table::parse(include_str!("blocks.txt")));

impl Table {
    fn parse(text: &'static str) -> Self {
        let mut lines = text.lines();
        let fluids = lines.next().unwrap().split(' ').map(|f| {
            let v: Vec<&'static str> = f.split(',').collect();
            let is = |kind: &str| v[0].strip_prefix("minecraft:").is_some_and(|n| n.trim_start_matches("flowing_") == kind);
            Fluid { name: v[0], amount: v[1].parse().unwrap(), source: v[2] == "1", water: is("water"), lava: is("lava") }
        });
        let mut table = Self { fluids: fluids.collect(), blocks: Vec::new(), states: Vec::new(), names: HashMap::new() };
        for line in lines {
            let v: Vec<&'static str> = line.split('|').collect();
            let mut properties: Vec<Property> = v[1]
                .split_terminator(';')
                .map(|p| {
                    let (name, values) = p.split_once('=').unwrap();
                    Property { name, values: values.split(',').collect(), stride: 1 }
                })
                .collect();
            let mut count = 1;
            for p in properties.iter_mut().rev() {
                p.stride = count;
                count *= p.values.len() as u16;
            }
            let (block, first) = (table.blocks.len() as u16, table.states.len() as u16);
            for run in v[3].split(' ') {
                let (run, times) = run.split_once('*').map_or((run, 1), |(r, n)| (r, n.parse().unwrap()));
                let (flags, fluid) = run.split_once('.').map_or((run, 0), |(r, f)| (r, f.parse().unwrap()));
                let info = StateInfo { block, fluid, flags: u32::from_str_radix(flags, 16).unwrap() };
                table.states.extend(std::iter::repeat_n(info, times));
            }
            assert_eq!(table.states.len() as u16, first + count, "{} 的状态数不对", v[0]);
            let default = first + v[2].parse::<u16>().unwrap();
            table.names.insert(v[0], BlockId(block));
            table.blocks.push(BlockDef { name: v[0], first, default, properties, rule: Rule::of(v[0]) });
        }
        table
    }
}

impl BlockId {
    /// 要带命名空间。
    pub fn by_name(name: &str) -> Option<Self> {
        TABLE.names.get(name).copied()
    }

    /// 程序里写死的名字，不带命名空间。
    pub(crate) fn of(name: &str) -> Self {
        Self::by_name(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("方块表里没有 {name}"))
    }

    pub fn name(self) -> &'static str {
        self.def().name
    }

    pub fn default_state(self) -> State {
        State(self.def().default)
    }

    pub fn count() -> usize {
        TABLE.blocks.len()
    }

    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }

    pub(crate) fn rule(self) -> Rule {
        self.def().rule
    }

    fn def(self) -> &'static BlockDef {
        &TABLE.blocks[self.0 as usize]
    }
}

/// [`StateInfo::flags`] 里的位。
mod flag {
    pub const AIR: u32 = 1;
    pub const SOLID: u32 = 1 << 1;
    pub const SOLID_RENDER: u32 = 1 << 2;
    pub const REPLACEABLE: u32 = 1 << 3;
    pub const BLOCK_ENTITY: u32 = 1 << 4;
    pub const LIQUID: u32 = 1 << 5;
    pub const STURDY: u32 = 1 << 6;
    pub const COLLISION_FULL: u32 = 1 << 12;
    pub const CENTER_UP: u32 = 1 << 18;
    pub const COLLISION_UP: u32 = 1 << 19;
    pub const CENTER_DOWN: u32 = 1 << 20;
    pub const FLAMMABLE: u32 = 1 << 21;
}

impl State {
    pub const AIR: State = State(0);

    /// 全部状态，按编号。
    pub fn all() -> impl Iterator<Item = State> {
        (0..TABLE.states.len() as u16).map(State)
    }

    /// `minecraft:名字[属性=值,…]`，没写的属性是默认值。
    pub fn by_name(text: &str) -> Option<State> {
        let (name, properties) = match text.split_once('[') {
            Some((name, rest)) => (name, rest.strip_suffix(']')?),
            None => (text, ""),
        };
        let state = BlockId::by_name(name)?.default_state();
        properties.split_terminator(',').try_fold(state, |s, p| {
            let (name, value) = p.split_once('=')?;
            s.try_with(name, value)
        })
    }

    /// 默认状态不写属性，别的写全部属性。
    pub fn name(self) -> String {
        let def = self.block().def();
        if self.0 == def.default { def.name.into() } else { self.full_name() }
    }

    /// 总是写全部属性。对到别的方块表时用它：两边的默认值不一定一样（引擎的方块默认都不含水，原版的珊瑚默认含水）。
    pub fn full_name(self) -> String {
        let def = self.block().def();
        if def.properties.is_empty() {
            return def.name.into();
        }
        let values: Vec<String> = def.properties.iter().map(|p| format!("{}={}", p.name, self.value(p))).collect();
        format!("{}[{}]", def.name, values.join(","))
    }

    pub fn from_levelgen(state: BlockState) -> Option<State> {
        State::by_name(state.name())
    }

    pub fn to_levelgen(self) -> BlockState {
        BlockState::of(&self.name())
    }

    /// 编号，从 0 起连着排。
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }

    #[inline]
    fn info(self) -> StateInfo {
        TABLE.states[self.0 as usize]
    }

    #[inline]
    fn has_flag(self, flag: u32) -> bool {
        self.info().flags & flag != 0
    }

    #[inline]
    pub fn block(self) -> BlockId {
        BlockId(self.info().block)
    }

    #[inline]
    pub fn is(self, block: BlockId) -> bool {
        self.info().block == block.0
    }

    #[inline]
    pub fn is_air(self) -> bool {
        self.has_flag(flag::AIR)
    }

    pub fn is_solid(self) -> bool {
        self.has_flag(flag::SOLID)
    }

    pub fn is_solid_render(self) -> bool {
        self.has_flag(flag::SOLID_RENDER)
    }

    pub fn can_be_replaced(self) -> bool {
        self.has_flag(flag::REPLACEABLE)
    }

    pub fn has_block_entity(self) -> bool {
        self.has_flag(flag::BLOCK_ENTITY)
    }

    /// 本身就是一格液体（`liquid()`），不算含水的方块。
    pub fn is_liquid(self) -> bool {
        self.has_flag(flag::LIQUID)
    }

    /// `isFaceSturdy(FULL)`。
    pub fn is_face_sturdy(self, face: Direction) -> bool {
        self.has_flag(flag::STURDY << face as u32)
    }

    /// `isFaceSturdy(UP, CENTER)`。
    pub(crate) fn supports_center_up(self) -> bool {
        self.has_flag(flag::CENTER_UP)
    }

    /// `isFaceSturdy(DOWN, CENTER)`。
    pub(crate) fn supports_center_down(self) -> bool {
        self.has_flag(flag::CENTER_DOWN)
    }

    /// 能被火点着，火靠它活着。
    pub(crate) fn is_flammable(self) -> bool {
        self.has_flag(flag::FLAMMABLE)
    }

    /// 碰撞箱的顶面不是空的。
    pub(crate) fn has_collision_up(self) -> bool {
        self.has_flag(flag::COLLISION_UP)
    }

    /// 碰撞箱的这一面是满的。
    pub(crate) fn is_collision_full(self, face: Direction) -> bool {
        self.has_flag(flag::COLLISION_FULL << face as u32)
    }

    /// 用方块表里六个满碰撞面判断整格碰撞箱。
    pub(crate) fn has_full_collision(self) -> bool {
        let faces = 0b11_1111 * flag::COLLISION_FULL;
        self.info().flags & faces == faces
    }

    /// `MultifaceBlock.canAttachTo`：这一面能不能贴藤蔓、发光地衣。`toward` 是从贴的东西指向这一格的方向。
    pub(crate) fn can_attach(self, toward: Direction) -> bool {
        self.has_flag((flag::STURDY | flag::COLLISION_FULL) << toward.opposite() as u32)
    }

    #[inline]
    pub fn fluid(self) -> Fluid {
        TABLE.fluids[self.info().fluid as usize]
    }

    #[inline]
    pub fn has_fluid(self) -> bool {
        self.info().fluid != 0
    }

    #[inline]
    pub fn has_water(self) -> bool {
        self.fluid().water
    }

    fn property(self, name: &str) -> Option<&'static Property> {
        self.block().def().properties.iter().find(|p| p.name == name)
    }

    fn value(self, p: &Property) -> &'static str {
        p.values[self.value_index(p)]
    }

    fn value_index(self, p: &Property) -> usize {
        ((self.0 - self.block().def().first) / p.stride) as usize % p.values.len()
    }

    pub fn get(self, name: &str) -> Option<&'static str> {
        self.property(name).map(|p| self.value(p))
    }

    /// 属性是 `true`。
    pub(crate) fn flag(self, name: &str) -> bool {
        self.get(name) == Some("true")
    }

    pub(crate) fn int(self, name: &str) -> Option<i32> {
        self.get(name)?.parse().ok()
    }

    pub(crate) fn direction(self, name: &str) -> Option<Direction> {
        Direction::by_name(self.get(name)?)
    }

    /// 没有这个属性或这个值时是 `None`。
    pub fn try_with(self, name: &str, value: &str) -> Option<State> {
        let p = self.property(name)?;
        let to = p.values.iter().position(|v| *v == value)?;
        Some(State(self.0 - self.value_index(p) as u16 * p.stride + to as u16 * p.stride))
    }

    /// 没有这个属性或这个值时原样返回（`trySetValue`）。
    #[must_use]
    pub fn with(self, name: &str, value: &str) -> State {
        self.try_with(name, value).unwrap_or(self)
    }

    #[must_use]
    pub(crate) fn with_flag(self, name: &str, value: bool) -> State {
        self.with(name, if value { "true" } else { "false" })
    }

    #[must_use]
    pub(crate) fn with_int(self, name: &str, value: i32) -> State {
        self.with(name, &value.to_string())
    }

    /// 属性换到下一个值，到头回到第一个（`cycle`）。
    pub(crate) fn cycle(self, name: &str) -> State {
        let Some(p) = self.property(name) else { return self };
        self.with(name, p.values[(self.value_index(p) + 1) % p.values.len()])
    }

    /// 跟着模板旋转：朝向、轴、四个方向的连接。
    pub(crate) fn rotate(self, rotation: Rotation) -> State {
        if rotation == Rotation::None {
            return self;
        }
        let mut out = self;
        if let Some(d) = self.direction("facing") {
            out = out.with("facing", d.rotate(rotation).name());
        }
        if rotation != Rotation::Clockwise180 {
            out = match self.get("axis") {
                Some("x") => out.with("axis", "z"),
                Some("z") => out.with("axis", "x"),
                _ => out,
            };
        }
        if let Some(turn) = self.int("rotation") {
            out = out.with_int("rotation", (turn + rotation as i32 * 4) % 16);
        }
        Direction::HORIZONTAL.iter().fold(out, |s, d| match self.get(d.name()) {
            Some(value) => s.with(d.rotate(rotation).name(), value),
            None => s,
        })
    }

    /// 从另一个状态抄同名的属性（`withPropertiesOf`）。
    pub(crate) fn with_properties_of(self, from: State) -> State {
        from.block().def().properties.iter().fold(self, |s, p| s.with(p.name, from.value(p)))
    }
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

impl std::fmt::Debug for BlockId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// 算法里点名用到的方块。
macro_rules! known {
    ($($name:ident)*) => {
        pub(crate) struct Known { $(pub $name: BlockId),* }
        pub(crate) static B: LazyLock<Known> = LazyLock::new(|| Known { $($name: BlockId::of(stringify!($name))),* });
    };
}

known! {
    air void_air water lava bedrock ice packed_ice blue_ice snow_block snow vine bamboo podzol pale_moss_carpet pale_hanging_moss
    kelp kelp_plant cave_vines cave_vines_plant creaking_heart cocoa bee_nest big_dripleaf big_dripleaf_stem
    shelf_mushroom barrier stone dirt_path sandstone andesite granite diorite sand chest
    sculk sculk_vein sculk_catalyst sculk_sensor sculk_shrieker moving_piston
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_vanilla() {
        assert_eq!((BlockId::count(), State::all().count()), (1286, 35723));
        assert!(State::AIR.is_air() && State::AIR.name() == "minecraft:air");
        // 每个状态的名字都读得回来
        for s in State::all() {
            assert_eq!(State::by_name(&s.name()), Some(s));
        }
    }

    #[test]
    fn properties() {
        let log = State::by_name("minecraft:oak_log").unwrap();
        assert_eq!(log.get("axis"), Some("y"));
        assert_eq!(log.with("axis", "x").name(), "minecraft:oak_log[axis=x]");
        assert_eq!(log.with("axis", "w"), log);
        assert_eq!(log.with("axis", "x").cycle("axis"), log);
        let snow = B.snow.default_state();
        assert_eq!(snow.with_int("layers", 8).cycle("layers"), snow);
        assert!(State::by_name("minecraft:oak_log[a=b]").is_none());
    }

    #[test]
    fn flags() {
        let s = |n: &str| State::by_name(&format!("minecraft:{n}")).unwrap();
        assert!(s("stone").is_solid_render() && s("stone").is_face_sturdy(Direction::Up) && !s("stone").can_be_replaced());
        assert!(s("water").is_liquid() && s("water").fluid().source && s("water").can_be_replaced());
        assert!(s("kelp").has_water() && !s("kelp").is_liquid());
        assert_eq!(s("water[level=1]").fluid().amount, 7);
        // 叶子：支撑形状是空的，但碰撞箱是满的，能贴藤蔓
        assert!(!s("oak_leaves").is_face_sturdy(Direction::North) && s("oak_leaves").can_attach(Direction::South));
        assert!(s("bee_nest").has_block_entity() && s("lava").fluid().lava);
    }
}
