//! 建注册表（openspec 变更 mod-registry，design.md D3、D4）。
//!
//! - [`Builder`] 是纯的：从原版 `blocks.bin` 加老模块起头（编号和改动前一样），再按模组列表的顺序追加模组的方块、物品、
//!   别名、创造模式物品页，最后 [`Builder::finish`] 得到 [`Registry`]。不碰全局，「装模组不改编号」这类场景直接建两份比较。
//! - [`RegCell`] 装一次就冻结：第二次 [`RegCell::install`] 报"注册表已经冻结"（NeoForge `RegistryManager` 冻结后
//!   "Registry is already frozen"）。全局的那一个由 [`install`] 装、[`super::reg`] 取。
//! - 名字和 NeoForge / 26.3 的对照见 design.md D11：[`BlockProps`] ↔ `BlockBehaviour.Properties`，
//!   [`ItemProps`] ↔ `Item.Properties`，[`Builder::alias`] ↔ `BaseMappedRegistry#addAlias`。

use super::{Box6, Prop, Push, Registry};
use crate::id::Identifier;
use crate::BlockId;
use std::sync::OnceLock;

// ---------------- 方块属性 ----------------

/// 方块状态的一个属性（26.3 `BooleanProperty`、`IntegerProperty`、`EnumProperty`）：名字和全部取值。
///
/// 取值的顺序照 26.3 的 `getPossibleValues`（布尔是 `true`、`false`；整数从小到大；枚举按声明顺序）。
/// 默认状态里取哪个值由 [`BlockProps::default_value`] 定，没定的取第一个值（26.3 `StateDefinition#any`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    pub name: &'static str,
    pub values: Vec<&'static str>,
}

impl Property {
    /// 布尔属性：取值 `true`、`false`。
    pub fn bool(name: &'static str) -> Self {
        Self { name, values: vec!["true", "false"] }
    }

    /// 整数属性：取值 `min..=max`。
    pub fn int(name: &'static str, min: i32, max: i32) -> Self {
        let _ = (name, min, max);
        todo!()
    }

    /// 枚举属性：取值按给的顺序（写 26.3 `getSerializedName` 的小写名字）。
    pub fn of(name: &'static str, values: &[&'static str]) -> Self {
        Self { name, values: values.to_vec() }
    }
}

/// 方块的声音（26.3 `SoundType`）：破坏、踩、放、敲，音量和音调。声音名照原版写（`block.glass.break`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundType {
    pub break_sound: &'static str,
    pub step: &'static str,
    pub place: &'static str,
    pub hit: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

/// 注册方块时给的属性，照 26.3 `BlockBehaviour.Properties`（方法名 snake_case）。
#[derive(Clone, Debug)]
pub struct BlockProps {
    pub props: Vec<Property>,
    /// 默认状态里和第一个值不同的属性（26.3 `registerDefaultState`）。
    pub defaults: Vec<(&'static str, &'static str)>,
    pub hardness: f32,
    pub resistance: f32,
    pub sound: Option<SoundType>,
    /// 26.3 `MapColor` 的编号。
    pub map_color: u8,
    pub occlusion: bool,
    pub collision: bool,
    pub requires_correct_tool: bool,
    pub random_ticks: bool,
    pub push: Push,
    pub ignited_by_lava: bool,
    pub instrument: &'static str,
    pub friction: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    /// 发光等级，每个状态一样（26.3 `lightLevel` 按状态给的写法，模组要用时再加）。
    pub light: u8,
}

impl Default for BlockProps {
    /// 26.3 `Properties.of()` 的默认值：硬度 0、抗爆 0、摩擦 0.6、速度和跳跃 1、挡视线、有碰撞、推得动、音色 harp。
    fn default() -> Self {
        Self {
            props: Vec::new(),
            defaults: Vec::new(),
            hardness: 0.0,
            resistance: 0.0,
            sound: None,
            map_color: 0,
            occlusion: true,
            collision: true,
            requires_correct_tool: false,
            random_ticks: false,
            push: Push::Normal,
            ignited_by_lava: false,
            instrument: "harp",
            friction: 0.6,
            speed_factor: 1.0,
            jump_factor: 1.0,
            light: 0,
        }
    }
}

impl BlockProps {
    /// `Properties.of()`。
    pub fn of() -> Self {
        Self::default()
    }

    /// 声明一个属性（26.3 `createBlockStateDefinition` 里 `builder.add`）；按声明顺序排。
    pub fn prop(mut self, p: Property) -> Self {
        self.props.push(p);
        self
    }

    /// 默认状态里属性 `prop` 取 `value`（26.3 `registerDefaultState`）。
    pub fn default_value(mut self, prop: &'static str, value: &'static str) -> Self {
        self.defaults.push((prop, value));
        self
    }

    /// `strength(hardness, resistance)`。
    pub fn strength(mut self, hardness: f32, resistance: f32) -> Self {
        (self.hardness, self.resistance) = (hardness, resistance);
        self
    }

    pub fn sound(mut self, s: SoundType) -> Self {
        self.sound = Some(s);
        self
    }

    pub fn map_color(mut self, c: u8) -> Self {
        self.map_color = c;
        self
    }

    /// `noOcclusion()`：不挡视线、不当完整方块渲染。
    pub fn no_occlusion(mut self) -> Self {
        self.occlusion = false;
        self
    }

    /// `noCollision()`：没有碰撞，也不挡视线（26.3 里它同时清掉 `canOcclude`）。
    pub fn no_collision(mut self) -> Self {
        (self.collision, self.occlusion) = (false, false);
        self
    }

    pub fn requires_correct_tool_for_drops(mut self) -> Self {
        self.requires_correct_tool = true;
        self
    }

    pub fn random_ticks(mut self) -> Self {
        self.random_ticks = true;
        self
    }

    pub fn push_reaction(mut self, p: Push) -> Self {
        self.push = p;
        self
    }

    /// `ignitedByLava()`。
    pub fn ignited_by_lava(mut self) -> Self {
        self.ignited_by_lava = true;
        self
    }

    pub fn instrument(mut self, i: &'static str) -> Self {
        self.instrument = i;
        self
    }

    pub fn friction(mut self, f: f32) -> Self {
        self.friction = f;
        self
    }

    pub fn speed_factor(mut self, f: f32) -> Self {
        self.speed_factor = f;
        self
    }

    pub fn jump_factor(mut self, f: f32) -> Self {
        self.jump_factor = f;
        self
    }

    pub fn light_level(mut self, l: u8) -> Self {
        self.light = l;
        self
    }
}

/// 注册物品时给的属性，照 26.3 `Item.Properties`。
#[derive(Clone, Debug)]
pub struct ItemProps {
    pub max_stack: u8,
    /// 耐久，0 = 没有（`durability` 同时把堆叠数设成 1）。
    pub durability: u16,
    /// 翻译键用 `block.<命名空间>.<路径>`（`useBlockDescriptionPrefix`）；默认 `item.<命名空间>.<路径>`。
    pub block_description: bool,
}

impl Default for ItemProps {
    fn default() -> Self {
        Self { max_stack: 64, durability: 0, block_description: false }
    }
}

impl ItemProps {
    pub fn of() -> Self {
        Self::default()
    }

    /// `stacksTo`。
    pub fn stacks_to(mut self, n: u8) -> Self {
        self.max_stack = n;
        self
    }

    /// `durability`：同时堆叠数变成 1。
    pub fn durability(mut self, d: u16) -> Self {
        (self.durability, self.max_stack) = (d, 1);
        self
    }

    /// `useBlockDescriptionPrefix`。
    pub fn use_block_description_prefix(mut self) -> Self {
        self.block_description = true;
        self
    }
}

/// 创造模式物品页（26.3 `CreativeModeTab`）：标题的翻译键、图标、按顺序列出的物品（背包编号）。
#[derive(Clone, Debug)]
pub struct CreativeTab {
    pub title: String,
    pub icon: BlockId,
    pub items: Vec<BlockId>,
}

// ---------------- 状态视图 ----------------

/// 注册时看一个还没装进注册表的方块状态：按属性名取值。行为的 `shape` 之类在建表时用它（design.md D4）。
#[derive(Clone, Copy)]
pub struct StateView<'a> {
    pub(crate) props: &'a [Prop],
    /// 这个状态相对方块第一个状态的偏移。
    pub(crate) index: BlockId,
}

impl<'a> StateView<'a> {
    /// 属性 `prop` 的值；没有这个属性是 None。
    pub fn get(&self, prop: &str) -> Option<&'static str> {
        let _ = prop;
        todo!()
    }

    /// 布尔属性的值；没有这个属性时 panic，信息里写属性名。
    pub fn bool(&self, prop: &str) -> bool {
        let _ = prop;
        todo!()
    }

    /// 整数属性的值；没有这个属性时 panic，信息里写属性名。
    pub fn int(&self, prop: &str) -> i32 {
        let _ = prop;
        todo!()
    }
}

/// 一个状态的形状：轮廓（选中框）、碰撞、遮挡。都是 0..1 的方块坐标。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shapes {
    pub outline: Vec<Box6>,
    pub collision: Vec<Box6>,
    pub occlusion: Vec<Box6>,
}

// ---------------- 建表 ----------------

/// 建注册表：原版加老模块起头，再按顺序追加模组的内容。
pub struct Builder {
    reg: Registry,
    /// 别名：方块、物品各一张（NeoForge 每个注册表一张），完整 id → 完整 id。
    block_alias: std::collections::HashMap<Identifier, Identifier>,
    item_alias: std::collections::HashMap<Identifier, Identifier>,
}

impl Builder {
    /// 原版和还没迁成模组的老模块，编号和改动前一样。
    pub fn vanilla() -> Self {
        todo!()
    }

    /// 追加一个方块，返回它的默认状态。`shapes` 对每个状态调一次（参数是状态视图），结果写进形状表。
    ///
    /// id 已经有了（方块或别名之外的同名方块）时报错，报错里含有 id。
    pub fn block(&mut self, id: Identifier, props: &BlockProps, shapes: &mut dyn FnMut(&StateView) -> Shapes) -> Result<BlockId, String> {
        let _ = (id, props, shapes);
        todo!()
    }

    /// 追加一个物品，返回它在背包里的编号。`block` 给了就是方块物品（放下去是那个方块，编号是方块的默认状态）。
    ///
    /// id 已经有了时报错，报错里含有 id。
    pub fn item(&mut self, id: Identifier, props: &ItemProps, block: Option<BlockId>) -> Result<BlockId, String> {
        let _ = (id, props, block);
        todo!()
    }

    /// 登记别名 `from` → `to`，方块和物品两张表都登记，照 NeoForge `BaseMappedRegistry#addAlias`：
    /// 指向自己的不起作用；`from` 已经指向别的目标时报错；会成环时报错；报错里含有出问题的 id。
    pub fn alias(&mut self, from: Identifier, to: Identifier) -> Result<(), String> {
        let _ = (from, to);
        todo!()
    }

    /// 加一个创造模式物品页，排在已有的页后面。id 重复时报错。
    pub fn creative_tab(&mut self, id: Identifier, tab: CreativeTab) -> Result<(), String> {
        let _ = (id, tab);
        todo!()
    }

    /// 建好：补齐查找表。
    pub fn finish(self) -> Result<Registry, String> {
        todo!()
    }
}

// ---------------- 装一次就冻结 ----------------

/// 只能装一次的注册表槽。全局的那个见 [`install`]；测试可以自己建一个，验证冻结。
pub struct RegCell {
    cell: OnceLock<Registry>,
    /// 第一次没经 `install` 就被取用时（自动装了只有原版和老模块的表）记下的调用栈，`install` 失败时写进报错。
    touched: OnceLock<String>,
}

impl RegCell {
    pub const fn new() -> Self {
        Self { cell: OnceLock::new(), touched: OnceLock::new() }
    }

    /// 装上 `r`。已经装过（包括被自动装过）时报错，报错里含有"冻结"；已经装的不变。
    pub fn install(&self, r: Registry) -> Result<&Registry, String> {
        let _ = r;
        todo!()
    }

    /// 装好的注册表；还没装时是 None。
    pub fn get(&self) -> Option<&Registry> {
        self.cell.get()
    }

    /// 取注册表；还没装时自动装一份只有原版和老模块的，并记下这次调用的调用栈。
    #[inline]
    pub fn get_or_default(&self) -> &Registry {
        self.cell.get_or_init(|| {
            let _ = self.touched.set(std::backtrace::Backtrace::force_capture().to_string());
            super::load()
        })
    }
}

impl Default for RegCell {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) static GLOBAL: RegCell = RegCell::new();

/// 在 `f` 里（模组初始化期间），全局注册表还没装时，本线程的 [`super::reg`] 给一份不冻结的临时表（原版加老模块），
/// 不触发自动装（design.md D3）。
pub fn during_init<R>(f: impl FnOnce() -> R) -> R {
    let _ = f;
    todo!()
}

/// 装全局注册表，只能成功一次（design.md D3）。之前已经有代码取用过 [`super::reg`] 时也失败，
/// 报错里写明那次取用的调用栈。
pub fn install(r: Registry) -> Result<&'static Registry, String> {
    GLOBAL.install(r)
}
