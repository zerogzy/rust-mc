//! 建注册表（openspec 变更 mod-registry，design.md D3、D4）。
//!
//! - [`Builder`] 是纯的：从原版 `blocks.bin` 加老模块起头（编号和改动前一样），再按模组列表的顺序追加模组的方块、物品、
//!   别名、创造模式物品页，最后 [`Builder::finish`] 得到 [`Registry`]。不碰全局，「装模组不改编号」这类场景直接建两份比较。
//! - [`RegCell`] 装一次就冻结：第二次 [`RegCell::install`] 报"注册表已经冻结"（NeoForge `RegistryManager` 冻结后
//!   "Registry is already frozen"）。全局的那一个由 [`install`] 装、[`super::reg`] 取。
//! - 名字和 NeoForge / 26.3 的对照见 design.md D11：[`BlockProps`] ↔ `BlockBehaviour.Properties`，
//!   [`ItemProps`] ↔ `Item.Properties`，[`Builder::alias`] ↔ `BaseMappedRegistry#addAlias`。

use super::{Block, Box6, Item, Prop, Push, Registry, State, flag};
use std::collections::HashMap;
use crate::fast::Map;
use crate::id::Identifier;
use crate::tag::Entry;
use crate::BlockId;
use std::sync::OnceLock;

// ---------------- 方块属性 ----------------

/// 随机偏移（26.3 `BlockBehaviour.OffsetType`）：水平最多 0.25 格，`Xyz` 再往下最多 0.2 格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OffsetType {
    #[default]
    None,
    Xz,
    Xyz,
}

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
        // 取值要 &'static str：建表一次只建几个整数属性，留着不放
        Self { name, values: (min..=max).map(|i| &*Box::leak(i.to_string().into_boxed_str())).collect() }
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

impl SoundType {
    /// 26.3 `SoundType.STONE`（`Properties.of()` 的默认声音）。
    pub const STONE: SoundType = SoundType { break_sound: "block.stone.break", step: "block.stone.step", place: "block.stone.place", hit: "block.stone.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.NETHER_WART`。
    pub const NETHER_WART: SoundType = SoundType { break_sound: "block.nether_wart.break", step: "block.stone.step", place: "item.nether_wart.plant", hit: "block.stone.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.SOUL_SAND`。
    pub const SOUL_SAND: SoundType = SoundType { break_sound: "block.soul_sand.break", step: "block.soul_sand.step", place: "block.soul_sand.place", hit: "block.soul_sand.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.SOUL_SOIL`。
    pub const SOUL_SOIL: SoundType = SoundType { break_sound: "block.soul_soil.break", step: "block.soul_soil.step", place: "block.soul_soil.place", hit: "block.soul_soil.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.WOOD`。
    pub const WOOD: SoundType = SoundType { break_sound: "block.wood.break", step: "block.wood.step", place: "block.wood.place", hit: "block.wood.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.METAL`。
    pub const METAL: SoundType = SoundType { break_sound: "block.metal.break", step: "block.metal.step", place: "block.metal.place", hit: "block.metal.hit", volume: 1.0, pitch: 1.5 };
    /// 26.3 `SoundType.GLASS`。
    pub const GLASS: SoundType = SoundType { break_sound: "block.glass.break", step: "block.glass.step", place: "block.glass.place", hit: "block.glass.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.WOOL`。
    pub const WOOL: SoundType = SoundType { break_sound: "block.wool.break", step: "block.wool.step", place: "block.wool.place", hit: "block.wool.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.DEEPSLATE`。
    pub const DEEPSLATE: SoundType = SoundType { break_sound: "block.deepslate.break", step: "block.deepslate.step", place: "block.deepslate.place", hit: "block.deepslate.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.NETHER_WOOD`。
    pub const NETHER_WOOD: SoundType = SoundType { break_sound: "block.nether_wood.break", step: "block.nether_wood.step", place: "block.nether_wood.place", hit: "block.nether_wood.hit", volume: 1.0, pitch: 1.0 };
    /// 26.3 `SoundType.CHERRY_WOOD`。
    pub const CHERRY_WOOD: SoundType = SoundType { break_sound: "block.cherry_wood.break", step: "block.cherry_wood.step", place: "block.cherry_wood.place", hit: "block.cherry_wood.hit", volume: 1.0, pitch: 1.0 };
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
    /// 碰撞是整格的传不传红石；不写的照默认，传（26.3 `isRedstoneConductor`）。
    pub conductor: bool,
    pub requires_correct_tool: bool,
    pub random_ticks: bool,
    pub push: Push,
    pub ignited_by_lava: bool,
    /// `replaceable()`：放东西直接替换掉它。
    pub replaceable: bool,
    /// `offsetType(..)`。
    pub offset: OffsetType,
    /// 着火、被烧掉的几率（NeoForge `getFireSpreadSpeed`、`getFlammability`）。
    pub fire: [u8; 2],
    /// 跟着群系的草色（`BlockColors` 里用 `BiomeColors.getAverageGrassColor` 登记的）。
    pub grass_tint: bool,
    pub instrument: &'static str,
    pub friction: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    pub full_support: bool,
    /// 发光等级，每个状态一样（26.3 `lightLevel` 按状态给的写法，模组要用时再加）。
    pub light: u8,
    /// 模组的类继承的原版类链（`StainedGlassPaneBlock>IronBarsBlock>…`），接在 `ModBlock` 后面；空的是直接继承 `Block`。
    pub extends: &'static str,
    /// 类名就是 `extends`，不加 `ModBlock`：引擎按这个原版类派发（见 [`BlockProps::engine_class`]）。
    pub engine: bool,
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
            conductor: true,
            requires_correct_tool: false,
            random_ticks: false,
            push: Push::Normal,
            ignited_by_lava: false,
            replaceable: false,
            offset: OffsetType::None,
            fire: [0, 0],
            grass_tint: false,
            instrument: "harp",
            friction: 0.6,
            speed_factor: 1.0,
            jump_factor: 1.0,
            full_support: false,
            light: 0,
            extends: "",
            engine: false,
        }
    }
}

impl BlockProps {
    /// `Properties.of()`。
    pub fn of() -> Self {
        Self::default()
    }

    /// 模组的类继承了原版类 `chain`（写法同原版导出的类链，如 `StainedGlassBlock>TransparentBlock>HalfTransparentBlock>Block>BlockBehaviour`）：
    /// 方块的类名成了 `ModBlock>chain`，原版按类判断的地方（[`super::Block::is`]，相当于 `instanceof`）认得到它，派发仍走模组的行为
    /// （design.md D4）。
    pub fn extends(mut self, chain: &'static str) -> Self {
        self.extends = chain;
        self
    }

    /// 方块就是原版类 `chain` 的一个实例（`new TrapDoorBlock(...)`），或者它的子类：放置、右键、形状更新、红石走引擎里这个类现有的
    /// 行为，子类重写了的方法由 `BlockBehaviour::overrides` 说明（openspec 变更 compat-bridge，design.md D8）。
    pub fn engine_class(mut self, chain: &'static str) -> Self {
        (self.extends, self.engine) = (chain, true);
        self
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

    /// `isRedstoneConductor(Blocks::never)`：碰撞是整格也不传红石，压在箱子上也开得了。
    pub fn never_conducts(mut self) -> Self {
        self.conductor = false;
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

    /// `replaceable()`。
    pub fn replaceable(mut self) -> Self {
        self.replaceable = true;
        self
    }

    /// `offsetType(..)`。
    pub fn offset_type(mut self, t: OffsetType) -> Self {
        self.offset = t;
        self
    }

    /// 着火的几率、烧掉的几率（NeoForge `getFireSpreadSpeed`、`getFlammability`）。
    pub fn flammable(mut self, ignite: u8, burn: u8) -> Self {
        self.fire = [ignite, burn];
        self
    }

    /// 贴图里带 tintindex 的面跟着群系的草色（`BlockColors` 里草、蕨那一类）。
    pub fn grass_tint(mut self) -> Self {
        self.grass_tint = true;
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

    /// 六面都撑得住东西、导红石信号、画阴影、闷人、挡水。碰撞箱不是整格的要写（灵魂沙：`getBlockSupportShape` 是整格、
    /// `isRedstoneConductor` 和 `isSuffocating` 恒真、`getShadeBrightness` 0.2）；是整格的，闷人、挡水也只有写了才有（灵魂土）。
    pub fn full_support(mut self) -> Self {
        self.full_support = true;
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
    /// 防火（`fireResistant`），抗 `#minecraft:is_fire` 里的伤害。
    pub fire_resistant: bool,
    /// 附魔值（`enchantable`），写了就得是正数。
    pub enchantable: Option<i32>,
    /// 铁砧上用什么修（`repairable`）。
    pub repairable: Option<RepairItems>,
    /// 翻译键用 `block.<命名空间>.<路径>`（`useBlockDescriptionPrefix`）；默认 `item.<命名空间>.<路径>`。
    pub block_description: bool,
    /// 食物数值（`food`，mod-item-blockentity design.md D1）；None = 不能吃。
    pub food: Option<FoodProps>,
    /// 吃多少秒（`Consumable.consumeSeconds`），默认 1.6。
    pub consume_seconds: f32,
    /// 喝的（`ItemUseAnimation.DRINK`）：喝的声音、没有碎屑；默认是吃的。
    pub drink: bool,
    /// 用的时候手不动、没声音、没碎屑（`Consumable` 的 `ItemUseAnimation.NONE`、没有 `sound`、`hasConsumeParticles(false)`）。
    pub still: bool,
    /// 吃完换成的物品（`usingConvertsTo`），完整 id；所有模组注册完以后解析，解析不到时启动失败。
    pub using_converts_to: Option<Identifier>,
    /// 合成时用掉它以后留在格子里的物品（`craftRemainder`），完整 id；和 `using_converts_to` 一样最后解析。
    pub craft_remainder: Option<Identifier>,
    /// 当燃料烧多少刻（`cooking_fuel`），0 = 不当燃料。
    pub fuel: u16,
    /// 堆肥的机会（`compostable`），百分之几，0 = 不能堆肥。
    pub compost: u8,
    /// 护甲（`humanoidArmor`，warbornrenewed-mod D2）；None = 不是护甲。
    pub armor: Option<ArmorProps>,
    /// 右键一直举着看（`ItemUseAnimation.SPYGLASS`，warbornrenewed-mod D4）。
    pub spyglass: bool,
    /// 已填地图那样的（26.3 物品类 `MapItem`）：编号指着一张地图。
    pub map: bool,
    /// 稀有度（`rarity`，warbornrenewed-mod）：名字的颜色。
    pub rarity: Rarity,
    /// 拿在主手里打一下多疼、每秒能打几下（`attributes` 里的攻击伤害、攻击速度，加好了空手的 1 和 4）；None = 和空手一样。
    pub weapon: Option<(f32, f32)>,
    /// 挖掉一个方块、打中一下各掉几点耐久。
    pub damage_per_block: u8,
    pub damage_per_attack: u8,
}

/// 修理材料是一种物品或一个物品标签。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepairItems {
    Item(Identifier),
    Tag(Identifier),
}

/// 照 26.3 `Rarity`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rarity {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    /// 名字的颜色（`Rarity.color`，ARGB）：白、黄、青、粉。
    pub fn color(self) -> u32 {
        match self {
            Self::Common => 0xFFFF_FFFF,
            Self::Uncommon => 0xFFFF_FF55,
            Self::Rare => 0xFF55_FFFF,
            Self::Epic => 0xFFFF_55FF,
        }
    }
}

/// 护甲的数值，照 26.3 `ArmorMaterial.humanoidProperties`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorProps {
    /// 穿在第几个盔甲格：0 脚、1 腿、2 胸、3 头。
    pub slot: usize,
    pub defense: f32,
    pub toughness: f32,
    pub knockback_resistance: f32,
    /// 穿上的声音，没有是不出声。
    pub equip_sound: Option<&'static str>,
}

/// 食物数值，照 26.3 `FoodProperties`（`FoodProperties.Builder` 的 `nutrition`、`saturationModifier`、`alwaysEdible`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodProps {
    pub nutrition: i32,
    pub saturation_modifier: f32,
    pub can_always_eat: bool,
}

impl FoodProps {
    /// 营养和饱和系数，饿了才能吃。
    pub const fn of(nutrition: i32, saturation_modifier: f32) -> Self {
        Self { nutrition, saturation_modifier, can_always_eat: false }
    }

    /// `alwaysEdible`。
    pub const fn always_edible(mut self) -> Self {
        self.can_always_eat = true;
        self
    }
}

/// 物品自己带的吃法（[`Item::food`]）：食物数值、吃多少刻、吃完换成的物品（背包编号）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemFood {
    pub food: FoodProps,
    /// 刻数 = 秒数 × 20 取整（`Consumable.consumeTicks`）。
    pub ticks: u32,
    /// 喝的。
    pub drink: bool,
    /// 手不动、没声音、没碎屑。
    pub still: bool,
    pub converts_to: Option<BlockId>,
}

impl Default for ItemProps {
    fn default() -> Self {
        Self { max_stack: 64, durability: 0, fire_resistant: false, enchantable: None, repairable: None, block_description: false, food: None, consume_seconds: 1.6, drink: false, still: false, using_converts_to: None, craft_remainder: None, fuel: 0, compost: 0, armor: None, spyglass: false, map: false, rarity: Rarity::Common, weapon: None, damage_per_block: 0, damage_per_attack: 0 }
    }
}

impl ItemProps {
    /// 已填地图那样的（`MapItem::new`）：能拿着看、挂进展示框，拿在手里接着画。
    pub fn map(mut self) -> Self {
        self.map = true;
        self
    }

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

    /// `fireResistant`：防火。
    pub fn fire_resistant(mut self) -> Self {
        self.fire_resistant = true;
        self
    }

    /// `enchantable`：附魔值。
    pub fn enchantable(mut self, n: i32) -> Self {
        self.enchantable = Some(n);
        self
    }

    /// `repairable`：写物品的完整 id，或在标签的完整 id 前加 #。
    pub fn repairable(mut self, what: &str) -> Self {
        let tag = what.strip_prefix('#');
        let name = tag.unwrap_or(what);
        assert!(name.split_once(':').is_some_and(|(ns, path)| !ns.is_empty() && !path.is_empty()),
            "repairable 的修理材料 “{what}” 必须写完整 id");
        let id = Identifier::parse(name).unwrap_or_else(|e| panic!("repairable 的修理材料 “{what}” 不合法：{}", e.0));
        self.repairable = Some(if tag.is_some() { RepairItems::Tag(id) } else { RepairItems::Item(id) });
        self
    }

    /// `useBlockDescriptionPrefix`。
    pub fn use_block_description_prefix(mut self) -> Self {
        self.block_description = true;
        self
    }

    /// `food`：有了食物数值就能吃。
    pub fn food(mut self, f: FoodProps) -> Self {
        self.food = Some(f);
        self
    }

    /// `Consumable.Builder.consumeSeconds`。
    pub fn consume_seconds(mut self, s: f32) -> Self {
        self.consume_seconds = s;
        self
    }

    /// `Consumable.Builder.animation(ItemUseAnimation.DRINK)`：喝的。
    pub fn drink(mut self) -> Self {
        self.drink = true;
        self
    }

    /// `Consumable.Builder.animation(ItemUseAnimation.NONE)`，也不出声、不掉碎屑：要动静的自己在
    /// `ItemBehaviour::on_use_tick` 里做。
    pub fn no_use_animation(mut self) -> Self {
        self.still = true;
        self
    }

    /// `usingConvertsTo`：完整 id（`minecraft:bowl`）。id 写法不对时 panic（模组代码里写死的常量）。
    pub fn using_converts_to(mut self, item: &str) -> Self {
        self.using_converts_to = Some(Identifier::parse(item).unwrap_or_else(|e| panic!("usingConvertsTo 的物品 id “{item}” 不合法：{}", e.0)));
        self
    }

    /// `craftRemainder`：完整 id。id 写法不对时 panic（模组代码里写死的常量）。
    pub fn craft_remainder(mut self, item: &str) -> Self {
        self.craft_remainder = Some(Identifier::parse(item).unwrap_or_else(|e| panic!("craftRemainder 的物品 id “{item}” 不合法：{}", e.0)));
        self
    }

    /// `cookingFuel`（数据组件 `COOKING_FUEL` 的 `burnTime`）：在熔炉里烧 `ticks` 刻。26.3 没有 `getBurnTime` 了，
    /// 当不当燃料只看这个组件（mod-item-actions design.md D6）。
    pub fn cooking_fuel(mut self, ticks: u16) -> Self {
        self.fuel = ticks;
        self
    }

    /// 能堆肥，`chance` 是长一层的机会（NeoForge 数据表 `neoforge:compostables`）。
    pub fn compostable(mut self, chance: f32) -> Self {
        self.compost = (chance * 100.0).round() as u8;
        self
    }

    /// `ItemUseAnimation.SPYGLASS`：按住右键一直举着，走路变慢，第一人称不画手里的它；堆叠数变成 1。
    /// 拉近、镜框由模组自己做（`ComputeFov`、整屏效果）。
    pub fn spyglass(mut self) -> Self {
        (self.spyglass, self.max_stack) = (true, 1);
        self
    }

    pub fn rarity(mut self, rarity: Rarity) -> Self {
        self.rarity = rarity;
        self
    }

    /// 有 `tool` 组件，挖掉一个方块掉几点耐久（`Tool.damagePerBlock`）。没说的挖方块不掉。
    pub fn damage_per_block(mut self, n: u8) -> Self {
        self.damage_per_block = n;
        self
    }

    /// 有 `weapon` 组件，打中一下掉几点耐久（`Weapon.itemDamagePerAttack`）。没说的打人不掉。
    pub fn damage_per_attack(mut self, n: u8) -> Self {
        self.damage_per_attack = n;
        self
    }

    /// `attributes`（26.3 `ItemAttributeModifiers` 里主手的两条 `ADD_VALUE`）：攻击伤害加 `damage`、攻击速度加 `speed`，加在空手的 1、4 上。
    /// 打人掉不掉耐久另外说，见 [`ItemProps::damage_per_attack`]。
    pub fn attributes(mut self, damage: f32, speed: f32) -> Self {
        self.weapon = Some((1.0 + damage, 4.0 + speed));
        self
    }

    /// `humanoidArmor`：能穿的，同时堆叠数变成 1。
    pub fn armor(mut self, a: ArmorProps) -> Self {
        assert!(a.slot < 4, "盔甲格只有 0～3：{}", a.slot);
        (self.armor, self.max_stack) = (Some(a), 1);
        self
    }
}

/// 一个方块标签文件（26.3 `TagFile`）：`data/<ns>/tags/block/<路径>.json` 的原样内容。
#[derive(Clone, Debug)]
pub struct TagFile {
    /// 标签 id（`minecraft:walls`）。
    pub id: Identifier,
    /// 从哪来（jar 文件名），报错里用。
    pub source: String,
    /// json 原文（可以带 UTF-8 BOM）。
    pub json: Vec<u8>,
}

/// 创造模式物品页（26.3 `CreativeModeTab`）：标题的翻译键、图标、按顺序列出的物品（背包编号）。
#[derive(Clone, Debug)]
pub struct CreativeTab {
    pub title: String,
    pub icon: BlockId,
    pub items: Vec<BlockId>,
}

// ---------------- 标签 ----------------

fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)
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
    /// 相对方块第一个状态的偏移（0 是默认状态）。
    pub fn index(&self) -> usize {
        self.index as usize
    }

    /// 属性 `prop` 的值；没有这个属性是 None。
    pub fn get(&self, prop: &str) -> Option<&'static str> {
        let p = self.props.iter().find(|p| p.name == prop)?;
        Some(p.values[(self.index / p.stride) as usize % p.values.len()])
    }

    /// 布尔属性的值；没有这个属性时 panic，信息里写属性名。
    pub fn bool(&self, prop: &str) -> bool {
        self.get(prop).unwrap_or_else(|| panic!("方块没有属性 {prop}")) == "true"
    }

    /// 整数属性的值；没有这个属性时 panic，信息里写属性名。
    pub fn int(&self, prop: &str) -> i32 {
        let v = self.get(prop).unwrap_or_else(|| panic!("方块没有属性 {prop}"));
        v.parse().unwrap_or_else(|_| panic!("属性 {prop} 不是整数：{v}"))
    }
}

/// 一个状态的形状：轮廓（选中框）、碰撞、遮挡。都是 0..1 的方块坐标。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shapes {
    pub outline: Vec<Box6>,
    pub collision: Vec<Box6>,
    pub occlusion: Vec<Box6>,
}

/// 注册时一个状态的全部内容（[`Builder::block_with`]）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StateInfo {
    pub shapes: Shapes,
    /// 挡光多少，None = 按形状算（见 [`Builder::block_lit`]）。
    pub dampen: Option<u8>,
    /// 发光等级。
    pub light: u8,
    /// 流体，写法同 [`State::fluid`]。
    pub fluid: u8,
}

#[cfg(test)]
const FULL: Box6 = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
const EPS: f32 = 1e-5;

/// 形状是不是整格（26.3 `Block.isShapeFullBlock`：和整格一模一样）：没有伸出这一格的部分，按 1/16 的格子看里面全满。
fn is_full(s: &[Box6]) -> bool {
    s.iter().all(|b| (0..3).all(|i| b[i] >= -EPS && b[i + 3] <= 1.0 + EPS))
        && (0..16).all(|x| {
        (0..16).all(|y| {
            (0..16).all(|z| {
                let c = [(x as f32 + 0.5) / 16.0, (y as f32 + 0.5) / 16.0, (z as f32 + 0.5) / 16.0];
                s.iter().any(|b| (0..3).all(|i| b[i] <= c[i] && c[i] <= b[i + 3]))
            })
        })
    })
}

/// 形状在方向 `d`（E W UP DOWN S N）那个面上盖住了哪些格（按 1/16 分 16×16，只算贴着这个面的盒子）。
/// 下标：UP/DOWN 是 (x, z)，E/W 是 (z, y)，S/N 是 (x, y)。
fn face(s: &[Box6], d: usize) -> [[bool; 16]; 16] {
    // 法线轴、面上的两个轴
    let (axis, max, a, b) = match d {
        0 => (0, true, 2, 1),
        1 => (0, false, 2, 1),
        2 => (1, true, 0, 2),
        3 => (1, false, 0, 2),
        4 => (2, true, 0, 1),
        _ => (2, false, 0, 1),
    };
    let mut out = [[false; 16]; 16];
    for bx in s {
        let touches = if max { bx[axis + 3] >= 1.0 - EPS } else { bx[axis] <= EPS };
        if !touches {
            continue;
        }
        for (u, row) in out.iter_mut().enumerate() {
            for (v, cell) in row.iter_mut().enumerate() {
                let (cu, cv) = ((u as f32 + 0.5) / 16.0, (v as f32 + 0.5) / 16.0);
                if bx[a] <= cu && cu <= bx[a + 3] && bx[b] <= cv && cv <= bx[b + 3] {
                    *cell = true;
                }
            }
        }
    }
    out
}

/// 这个面整面都盖住了（26.3 `Block.isFaceFull`）。
fn face_full(s: &[Box6], d: usize) -> bool {
    face(s, d).iter().all(|r| r.iter().all(|&c| c))
}

// ---------------- 建表 ----------------

/// 建注册表：原版加老模块起头，再按顺序追加模组的内容。
pub struct Builder {
    reg: Registry,
    /// 形状 → 形状表下标，第一次追加模组方块时才建（只看原版的不用）。
    shape_index: Option<HashMap<Vec<[u32; 6]>, u16>>,
    /// 还没解析的 `usingConvertsTo`：(物品下标, 换成的物品 id)，[`Builder::finish`] 时解析。
    converts: Vec<(usize, Identifier)>,
    /// 还没解析的 `craftRemainder`，同上。
    remainders: Vec<(usize, Identifier)>,
    /// 单个修理物品等所有模组登记完再解析，标签可以没有成员。
    repairs: Vec<(usize, Identifier)>,
    /// 登记过的流体类型（mod-fluids）。
    pub(super) fluid_types: Vec<(Identifier, super::fluids::FluidTypeProps)>,
}

/// 形状按位比较的键（f32 不能直接当键）。
fn shape_key(s: &[Box6]) -> Vec<[u32; 6]> {
    s.iter().map(|b| b.map(f32::to_bits)).collect()
}

impl Builder {
    /// 原版和还没迁成模组的老模块，编号和改动前一样。初始化期间的临时表已经有了时复制它，不再解析一遍。
    pub fn vanilla() -> Self {
        let reg = match GLOBAL.provisional.get() {
            Some(r) => r.clone(),
            None => super::load(),
        };
        Self { reg, shape_index: None, converts: Vec::new(), remainders: Vec::new(), repairs: Vec::new(), fluid_types: Vec::new() }
    }

    pub(super) fn registry_mut(&mut self) -> &mut Registry {
        &mut self.reg
    }

    fn shape(&mut self, s: &[Box6]) -> Result<u16, String> {
        let shapes = &mut self.reg.shapes;
        let map = self.shape_index.get_or_insert_with(|| shapes.iter().enumerate().map(|(i, s)| (shape_key(s), i as u16)).rev().collect());
        let key = shape_key(s);
        if let Some(&i) = map.get(&key) {
            return Ok(i);
        }
        let i = u16::try_from(shapes.len()).map_err(|_| "形状表超过 65536 种".to_string())?;
        shapes.push(s.to_vec());
        map.insert(key, i);
        Ok(i)
    }

    /// 追加一个方块，返回它的默认状态。`shapes` 对每个状态调一次（参数是状态视图），结果写进形状表。
    ///
    /// id 已经有了（方块或别名之外的同名方块）时报错，报错里含有 id。
    pub fn block(&mut self, id: Identifier, props: &BlockProps, shapes: &mut dyn FnMut(&StateView) -> Shapes) -> Result<BlockId, String> {
        self.block_lit(id, props, &mut |s| (shapes(s), None, 0))
    }

    /// 给刚追加的方块（`block` 是它的默认状态）里 `on` 返回真的状态加上标志 `flags`（[`flag`] 里的位）。
    pub fn flag_states(&mut self, block: BlockId, flags: u32, on: &mut dyn FnMut(&StateView) -> bool) {
        let b = &self.reg.blocks[self.reg.states[block as usize].block as usize];
        for index in 0..b.count {
            if on(&StateView { props: &b.props, index }) {
                self.reg.states[(b.base + index) as usize].flags |= flags;
            }
        }
    }

    /// 同 [`Self::block`]，另外每个状态给出挡光多少（26.3 `getLightDampening`）和流体（26.3 `getFluidState`，写法同
    /// [`State::fluid`]，0 = 没有）。挡光 None 照 26.3 的默认算法：遮挡形状是整格（`isSolidRender`）挡 15，否则轮廓
    /// 不是整格又没有流体（`propagatesSkylightDown`）挡 0，再否则挡 1。
    pub fn block_lit(&mut self, id: Identifier, props: &BlockProps, shapes: &mut dyn FnMut(&StateView) -> (Shapes, Option<u8>, u8)) -> Result<BlockId, String> {
        self.block_with(id, props, &mut |s| {
            let (shapes, dampen, fluid) = shapes(s);
            StateInfo { shapes, dampen, light: props.light, fluid }
        })
    }

    /// 同 [`Self::block_lit`]，发光也按状态给（26.3 `lightLevel(ToIntFunction<BlockState>)`），不看 `props.light`。
    pub fn block_with(&mut self, id: Identifier, props: &BlockProps, info: &mut dyn FnMut(&StateView) -> StateInfo) -> Result<BlockId, String> {
        if self.reg.registered_block(id.as_str()).is_some() {
            return Err(format!("方块 {id} 重复注册"));
        }
        // 属性：默认值排到第一个（本项目的约定：第一个值是默认值，见 Prop），其余按 26.3 的顺序
        let mut list: Vec<Prop> = Vec::with_capacity(props.props.len());
        for p in &props.props {
            if p.values.is_empty() || list.iter().any(|q| q.name == p.name) {
                return Err(format!("方块 {id} 的属性 {} 没有取值或重复", p.name));
            }
            list.push(Prop { name: p.name, values: p.values.clone(), stride: 1 });
        }
        for &(name, value) in &props.defaults {
            let Some(p) = list.iter_mut().find(|p| p.name == name) else { return Err(format!("方块 {id} 的默认状态写了没有的属性 {name}")) };
            let Some(k) = p.values.iter().position(|v| *v == value) else { return Err(format!("方块 {id} 的属性 {name} 没有取值 {value}")) };
            let v = p.values.remove(k);
            p.values.insert(0, v);
        }
        let mut count: BlockId = 1;
        for p in list.iter_mut().rev() {
            p.stride = count;
            count = count.checked_mul(p.values.len() as BlockId).ok_or_else(|| format!("方块 {id} 的状态太多"))?;
        }
        let at = u16::try_from(self.reg.blocks.len()).map_err(|_| "方块超过 65536 种".to_string())?;
        let base = self.reg.states.len() as BlockId;
        if base as u64 + count as u64 >= super::ITEM_BASE as u64 {
            return Err(format!("方块 {id}：方块状态超过上限 {}", super::ITEM_BASE));
        }
        // 形状对每个状态算一次（design.md D4）；遮挡、挡光、支撑面照 26.3 BlockStateBase.initCache 的默认算法算好
        let mut states = Vec::with_capacity(count as usize);
        for i in 0..count {
            let StateInfo { shapes: s, dampen, light, fluid } = info(&StateView { props: &list, index: i });
            let collision: &[Box6] = if props.collision { &s.collision } else { &[] };
            let mut flags = 0;
            // canOcclude 为假时遮挡形状是空的
            let occlusion: &[Box6] = if props.occlusion { &s.occlusion } else { &[] };
            if props.occlusion {
                flags |= flag::CAN_OCCLUDE;
            }
            let collision_full = is_full(collision);
            let solid = is_full(occlusion);
            if collision_full {
                // isCollisionShapeFullBlock；getShadeBrightness 0.2；isRedstoneConductor 的默认
                flags |= flag::COLLISION_FULL | flag::SHADE | if props.conductor { flag::CONDUCTOR } else { 0 };
            }
            if props.full_support {
                flags |= flag::SHADE | flag::CONDUCTOR | flag::SUFFOCATING | flag::BLOCKS_MOTION;
            }
            if solid {
                flags |= flag::SOLID_RENDER;
            }
            // propagatesSkylightDown：轮廓不是整格，而且没有流体
            let sky_down = !is_full(&s.outline) && fluid == 0;
            if sky_down {
                flags |= flag::SKY_DOWN;
            }
            let dampen = dampen.unwrap_or(if solid { 15 } else if sky_down { 0 } else { 1 }).min(15);
            // isLightPermeable
            if !solid || dampen == 0 {
                flags |= flag::LIGHT_PERMEABLE;
            }
            // 遮挡面：整面的记 1；不是整面的记 0（不剔除邻居）。原版的局部面形状只导出了两两比较的表、没有形状本身，
            // 算不出和它们的比较，所以局部的面按"不遮挡"算：多画几个面，不会少画。
            let occ: [u8; 6] = std::array::from_fn(|d| face_full(occlusion, d) as u8);
            // isFaceSturdy：支撑形状（默认就是碰撞形状）的面，FULL 整面、CENTER 中间那一小块、RIGID 边上一圈
            let mut sturdy = 0u32;
            for d in 0..6 {
                let f = face(if props.full_support { &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] } else { collision }, d);
                let ok = |cell: &dyn Fn(usize, usize) -> bool| (0..16).all(|u| (0..16).all(|v| !cell(u, v) || f[u][v]));
                let full = ok(&|_, _| true);
                let center = ok(&|u, v| if d == 2 || d == 3 { (7..9).contains(&u) && (7..9).contains(&v) } else { (7..9).contains(&u) && v < 10 });
                let rigid = if d == 2 || d == 3 { ok(&|u, v| !((2..14).contains(&u) && (2..14).contains(&v))) } else { full };
                for (k, on) in [full, center, rigid].into_iter().enumerate() {
                    if on {
                        sturdy |= 1 << (d * 3 + k);
                    }
                }
            }
            if props.random_ticks {
                flags |= flag::RANDOM_TICK;
            }
            if props.ignited_by_lava {
                flags |= flag::LAVA_IGNITES;
            }
            if props.replaceable {
                flags |= flag::REPLACEABLE;
            }
            if props.grass_tint {
                flags |= flag::GRASS_TINT;
            }
            let (collision, outline) = (self.shape(collision)?, self.shape(&s.outline)?);
            states.push(State { block: at, collision, outline, light, dampen, flags, fluid, liquid: super::fluids::kind_of(fluid), occ, sturdy, special: 0 });
        }
        self.reg.states.extend(states);
        let s = props.sound.unwrap_or(SoundType::STONE);
        self.reg.blocks.push(Block {
            name: id.short(),
            ident: id,
            class: if props.engine { props.extends } else if props.extends.is_empty() { "ModBlock" } else { Box::leak(format!("ModBlock>{}", props.extends).into_boxed_str()) },
            props: list,
            base,
            count,
            hardness: props.hardness,
            needs_tool: props.requires_correct_tool,
            friction: props.friction,
            speed: props.speed_factor,
            jump: props.jump_factor,
            volume: s.volume,
            pitch: s.pitch,
            sounds: [s.break_sound, s.step, s.place, s.hit],
            offset: props.offset as u8,
            max_h: if props.offset == OffsetType::None { 0.0 } else { 0.25 },
            max_v: if props.offset == OffsetType::Xyz { 0.2 } else { 0.0 },
            tags: Vec::new(),
            push: props.push,
            instrument: props.instrument,
            ignite: props.fire[0],
            burn: props.fire[1],
            resistance: props.resistance,
        });
        self.reg.item_of.push(u16::MAX);
        self.reg.by_name.insert(id.short(), at);
        self.reg.by_id.insert(id.as_str(), at);
        Ok(base)
    }

    /// 重建方块标签（design.md D9）：原版标签的原样写法（`data/vanilla_tags.json`）+ 老模块的标签（成员表）+ `files`
    /// （按顺序，模组 jar 里的），合在一起照 26.3 `TagLoader` 展开：`replace` 为假时加条目、为真时换掉之前的条目；条目是 id
    /// 或 `#标签`；`required: false` 的条目找不到就跳过；必需的条目找不到时整个标签不加载，写一条含标签名和缺的条目的错误。
    /// 结果写回每个方块的标签表。
    pub fn tags(&mut self, files: &[TagFile]) {
        let r = &mut self.reg;
        let by_index: HashMap<u16, &'static str> = r.tags.iter().map(|(&n, &i)| (i, n)).collect();
        // 每个标签的条目（26.3 TagLoader.load）：先是原版的原样写法
        let mut builders: HashMap<String, Vec<Entry>> = HashMap::new();
        let vanilla_optional = crate::tag::vanilla_optional;
        for (path, t) in crate::tag::vanilla()["block"].as_object().into_iter().flatten() {
            let f = crate::tag::parse(t).unwrap_or_else(|e| panic!("vanilla_tags.json 的标签 {path} 坏了：{e}"));
            builders.insert(format!("minecraft:{path}"), vanilla_optional(f.values));
        }
        // 再是现有的成员表（老模块的）：原版没有的标签（老模块自己的）当作直接成员参与展开；原版有的标签里老模块加进去的方块
        // 展开以后原样并回去（`late`），不顺着别的原版标签的 `#引用` 传开——和改动前 blocks.bin 的成员表一样，不改老模块的行为
        let mut members: HashMap<&'static str, Vec<u16>> = HashMap::new();
        for (i, b) in r.blocks.iter().enumerate() {
            for t in &b.tags {
                members.entry(by_index[t]).or_default().push(i as u16);
            }
        }
        let mut late: Vec<(&'static str, u16)> = Vec::new();
        for (tag, list) in members {
            if builders.contains_key(tag) {
                late.extend(list.into_iter().filter(|&b| r.blocks[b as usize].ident.namespace() != crate::id::MINECRAFT).map(|b| (tag, b)));
            } else {
                builders.insert(tag.to_string(), list.into_iter().map(|b| Entry { id: r.blocks[b as usize].ident.as_str().to_string(), tag: false, required: true }).collect());
            }
        }
        // 最后是模组 jar 里的，按顺序；replace 为真时清掉之前的
        for f in files {
            let v: serde_json::Value = match serde_json::from_slice(strip_bom(&f.json)) {
                Ok(v) => v,
                Err(e) => {
                    crate::log::warn(format!("标签 {} 读不出来（{}）：{e}", f.id, f.source));
                    continue;
                }
            };
            // 26.3 TagLoader.load：json 读出来以后先建这个标签的条目表（computeIfAbsent），再解析格式；格式不对只跳过这一个
            // 文件，replace 也不生效，但标签照样有（可能是空的）
            let list = builders.entry(f.id.as_str().to_string()).or_default();
            let file = match crate::tag::parse(&v) {
                Ok(file) => file,
                Err(e) => {
                    crate::log::warn(format!("标签 {} 读不出来（{}）：{e}", f.id, f.source));
                    continue;
                }
            };
            if file.replace {
                list.clear();
            }
            list.extend(vanilla_optional(file.values));
        }
        // 展开（TagLoader.build）：按依赖的顺序，引用的标签先建；缺了必需条目的整个不加载
        let mut built = crate::tag::build(&builders, |id| r.registered_block(id), "标签");
        // 写回：标签名 → 下标（原有的下标不变，新的接在后面），每个方块的标签表重建
        for b in r.blocks.iter_mut() {
            b.tags.clear();
        }
        for (tag, b) in late {
            if let Some(Some(v)) = built.get_mut(tag)
                && !v.contains(&b)
            {
                v.push(b);
            }
        }
        let mut done: Vec<(&String, &Vec<u16>)> = built.iter().filter_map(|(n, v)| v.as_ref().map(|v| (n, v))).collect();
        done.sort();
        for (name, blocks) in done {
            let i = match r.tags.get(name.as_str()) {
                Some(&i) => i,
                None => {
                    let i = r.tags.len() as u16;
                    let full: &'static str = Box::leak(name.clone().into_boxed_str());
                    r.tags.insert(full, i);
                    if let Some(path) = full.strip_prefix("minecraft:") {
                        r.short_tags.insert(path, i);
                    }
                    i
                }
            };
            for &b in blocks {
                let t = &mut r.blocks[b as usize].tags;
                if !t.contains(&i) {
                    t.push(i);
                }
            }
        }
    }

    /// 追加一个物品，返回它在背包里的编号。

    /// 追加一个物品，返回它在背包里的编号。`block` 给了就是方块物品（放下去是那个方块，编号是方块的默认状态）。
    ///
    /// id 已经有了时报错，报错里含有 id。
    pub fn item(&mut self, id: Identifier, props: &ItemProps, block: Option<BlockId>) -> Result<BlockId, String> {
        if self.reg.registered_item(id.as_str()).is_some() {
            return Err(format!("物品 {id} 重复注册"));
        }
        if let Some(n) = props.enchantable && n <= 0 {
            return Err(format!("物品 {id} 的附魔值 {n} 必须是正数"));
        }
        let r = &mut self.reg;
        let k = u16::try_from(r.items.len()).map_err(|_| "物品超过 65536 种".to_string())?;
        let block = match block {
            Some(b) if (b as usize) < r.states.len() => Some(r.states[b as usize].block),
            Some(b) => return Err(format!("物品 {id} 的方块编号 {b} 不存在")),
            None => None,
        };
        let inv = match block {
            // 一种方块的第一样物品用方块的编号，再有别的（米和野生稻都种出水稻）各给一个自己的编号
            Some(b) if r.item_of[b as usize] == u16::MAX => {
                r.item_of[b as usize] = k;
                r.blocks[b as usize].base
            }
            _ => {
                r.extra.push(k);
                super::ITEM_BASE + r.extra.len() as BlockId - 1
            }
        };
        let class = if block.is_some() { "BlockItem" } else { "Item" };
        let food = props.food.map(|food| ItemFood { food, ticks: (props.consume_seconds * 20.0) as u32, drink: props.drink, still: props.still, converts_to: None });
        if let Some(to) = props.using_converts_to {
            self.converts.push((r.items.len(), to));
        }
        if let Some(to) = props.craft_remainder {
            self.remainders.push((r.items.len(), to));
        }
        if let Some(RepairItems::Item(material)) = props.repairable {
            self.repairs.push((r.items.len(), material));
        }
        r.items.push(Item { name: id.short(), ident: id, block, id: inv, wall: None, hanging: false, class, max_stack: props.max_stack, durability: props.durability, fire_resistant: props.fire_resistant, enchantable: props.enchantable, repairable: props.repairable, food, craft_remainder: None, fuel: props.fuel, compost: props.compost, armor: props.armor, spyglass: props.spyglass, map: props.map, rarity: props.rarity, weapon: props.weapon, damage_per_block: props.damage_per_block, damage_per_attack: props.damage_per_attack });
        r.item_names.insert(id.short(), k);
        r.item_ids.insert(id.as_str(), k);
        Ok(inv)
    }

    /// 方块物品 `item` 贴墙时放的是 `wall`。
    pub fn wall_of(&mut self, item: BlockId, wall: u16, hanging: bool) {
        let r = &mut self.reg;
        let Some(k) = r.item_index_of(item) else { return };
        (r.items[k as usize].wall, r.items[k as usize].hanging) = (Some(wall), hanging);
        if r.item_of[wall as usize] == u16::MAX {
            r.item_of[wall as usize] = k as u16;
        }
    }

    /// 登记别名 `from` → `to`，方块和物品两张表都登记，照 NeoForge `BaseMappedRegistry#addAlias`：
    /// 指向自己的不起作用；`from` 已经指向别的目标时报错；会成环时报错；报错里含有出问题的 id。
    pub fn alias(&mut self, from: Identifier, to: Identifier) -> Result<(), String> {
        if from == to {
            return Ok(());
        }
        let (f, t) = (from.as_str(), to.as_str());
        for items in [false, true] {
            let (map, resolved) = if items {
                (&self.reg.item_alias, self.reg.resolve_id(t, |r, s| r.registered_item(s).is_some(), &self.reg.item_alias))
            } else {
                (&self.reg.block_alias, self.reg.resolve_id(t, |r, s| r.registered_block(s).is_some(), &self.reg.block_alias))
            };
            if let Some(old) = map.get(f)
                && *old != t
            {
                return Err(format!("别名 {from} 已经指向 {old}，又要指向 {to}"));
            }
            if resolved == f {
                return Err(format!("别名成环：{from} → {to}"));
            }
        }
        self.reg.block_alias.insert(f, t);
        self.reg.item_alias.insert(f, t);
        Ok(())
    }

    /// 加一个创造模式物品页，排在已有的页后面。id 重复时报错。
    pub fn creative_tab(&mut self, id: Identifier, tab: CreativeTab) -> Result<(), String> {
        if self.reg.mod_tabs.iter().any(|t| t.id == id) {
            return Err(format!("创造模式物品页 {id} 重复注册"));
        }
        let r = &self.reg;
        let index = |inv: BlockId| -> Result<u16, String> {
            let k = if inv >= super::ITEM_BASE { r.extra.get((inv - super::ITEM_BASE) as usize).copied() } else { r.states.get(inv as usize).map(|s| r.item_of[s.block as usize]) };
            k.filter(|&k| k != u16::MAX).ok_or_else(|| format!("创造模式物品页 {id} 里的编号 {inv} 不是物品"))
        };
        let items = tab.items.iter().map(|&i| index(i)).collect::<Result<Vec<u16>, String>>()?;
        index(tab.icon)?;
        let at = self.reg.tabs.len();
        self.reg.tabs.push(items);
        self.reg.mod_tabs.push(ModTab { id, title: tab.title, icon: tab.icon, index: at });
        Ok(())
    }

    /// 往已有的物品页 `tab`（`Registry::tabs` 的下标）末尾加一个物品（NeoForge `BuildCreativeModeTabContentsEvent.accept`，
    /// mod-entities design.md D6）。页不存在、编号不是物品时报错。
    pub fn append_to_tab(&mut self, tab: usize, item: BlockId) -> Result<(), String> {
        self.insert_in_tab(tab, item, None)
    }

    /// 同 [`Self::append_to_tab`]，`before` 有的话插在它前面（NeoForge `insertBefore`）；页里没有它时报错。
    pub fn insert_in_tab(&mut self, tab: usize, item: BlockId, before: Option<&str>) -> Result<(), String> {
        let r = &self.reg;
        let k = if item >= super::ITEM_BASE { r.extra.get((item - super::ITEM_BASE) as usize).copied() } else { r.states.get(item as usize).map(|s| r.item_of[s.block as usize]) };
        let k = k.filter(|&k| k != u16::MAX).ok_or_else(|| format!("编号 {item} 不是物品，加不进物品页"))?;
        let t = self.reg.tabs.get_mut(tab).ok_or_else(|| format!("没有第 {tab} 个物品页"))?;
        let at = match before {
            Some(n) => t.iter().position(|&i| self.reg.items[i as usize].ident.as_str() == n).ok_or_else(|| format!("第 {tab} 个物品页里没有 {n}"))?,
            None => t.len(),
        };
        t.insert(at, k);
        Ok(())
    }

    /// 建到一半的注册表（原版、老模块和已经追加的模组内容都查得到）。
    pub fn registry(&self) -> &Registry {
        &self.reg
    }

    /// 建好。
    pub fn finish(mut self) -> Result<Registry, String> {
        // usingConvertsTo：所有模组注册完才解析，换成后面模组的物品也行（mod-item-blockentity design.md D1）
        for (i, to) in std::mem::take(&mut self.converts) {
            let Some(inv) = self.reg.item(to.as_str()) else {
                return Err(format!("物品 {} 吃完换成的物品 {to} 没有注册", self.reg.items[i].ident));
            };
            if let Some(f) = self.reg.items[i].food.as_mut() {
                f.converts_to = Some(inv);
            }
        }
        for (i, to) in std::mem::take(&mut self.remainders) {
            let Some(inv) = self.reg.item(to.as_str()) else {
                return Err(format!("物品 {} 合成时留下的物品 {to} 没有注册", self.reg.items[i].ident));
            };
            self.reg.items[i].craft_remainder = Some(inv);
        }
        for (i, material) in self.repairs {
            let Some(k) = self.reg.item_index(material.as_str()) else {
                return Err(format!("物品 {} 的修理材料 {material} 没有注册", self.reg.items[i].ident));
            };
            self.reg.items[i].repairable = Some(RepairItems::Item(self.reg.items[k as usize].ident));
        }
        Ok(self.reg)
    }
}

/// 模组注册的创造模式物品页：`tabs[index]` 是它的物品。
#[derive(Clone, Debug)]
pub struct ModTab {
    pub id: Identifier,
    pub title: String,
    pub icon: BlockId,
    pub index: usize,
}

// ---------------- 查找（design.md D5：不分配内存） ----------------

/// 把 `ns:path` 拼进栈上的缓冲区；太长时退回堆上。
enum Joined {
    Stack([u8; 160], usize),
    Heap(String),
}

impl Joined {
    fn new(ns: &str, path: &str) -> Self {
        let n = ns.len() + 1 + path.len();
        if n <= 160 {
            let mut b = [0u8; 160];
            b[..ns.len()].copy_from_slice(ns.as_bytes());
            b[ns.len()] = b':';
            b[ns.len() + 1..n].copy_from_slice(path.as_bytes());
            Joined::Stack(b, n)
        } else {
            Joined::Heap(format!("{ns}:{path}"))
        }
    }

    fn as_str(&self) -> &str {
        match self {
            // 两段都是 &str，中间一个 ':'，拼起来还是合法的 UTF-8
            Joined::Stack(b, n) => std::str::from_utf8(&b[..*n]).unwrap_or(""),
            Joined::Heap(s) => s,
        }
    }
}

/// 照 `Identifier` 的规则切开：第一个 `:` 处断开，没有 `:` 或 `:` 在开头时命名空间是 `minecraft`。
fn split(name: &str) -> (&str, &str) {
    match name.split_once(':') {
        Some(("", p)) => ("minecraft", p),
        Some((ns, p)) => (ns, p),
        None => ("minecraft", name),
    }
}

impl Registry {
    /// 完整 id（`ns:path` 写全的）注册过的方块下标：完整 id 表，或者命名空间是 `minecraft` 时按路径查短名表。
    fn registered_block(&self, full: &str) -> Option<u16> {
        if let Some(&i) = self.by_id.get(full) {
            return Some(i);
        }
        match full.split_once(':') {
            Some(("minecraft", p)) if !p.contains(':') => self.by_name.get(p).copied(),
            _ => None,
        }
    }

    fn registered_item(&self, full: &str) -> Option<u16> {
        if let Some(&i) = self.item_ids.get(full) {
            return Some(i);
        }
        match full.split_once(':') {
            Some(("minecraft", p)) if !p.contains(':') => self.item_names.get(p).copied(),
            _ => None,
        }
    }

    /// NeoForge `resolve`：注册过的就是它自己，否则顺着别名找，找不下去时是最后那个名字。
    fn resolve_id<'a>(&'a self, mut full: &'a str, registered: impl Fn(&Self, &str) -> bool, alias: &'a Map<&'static str, &'static str>) -> &'a str {
        loop {
            if registered(self, full) {
                return full;
            }
            match alias.get(full) {
                Some(&next) => full = next,
                None => return full,
            }
        }
    }

    /// 按名字找：先查短名表；没查到、写了 `:` 的查完整 id；都没有就按 `Identifier` 的规则补全后走别名链。
    /// 短名表里带 `:` 的只有模组的名字（短名就是完整 id，完整 id 表里也有），先查它和先查完整 id 结果一样；
    /// 先查是为了挖方块、掉落这些热路径上的短名不用先扫一遍有没有 `:`（mod-registry bench.md 第 4 节）。
    fn lookup(&self, name: &str, short: &Map<&'static str, u16>, registered: impl Fn(&Self, &str) -> Option<u16>, alias: &Map<&'static str, &'static str>) -> Option<u16> {
        if let Some(&i) = short.get(name) {
            return Some(i);
        }
        if name.contains(':') {
            if let Some(i) = registered(self, name) {
                return Some(i);
            }
        }
        if alias.is_empty() {
            return None;
        }
        let (ns, path) = split(name);
        let j = Joined::new(ns, path);
        let mut full = j.as_str();
        // 成环在登记时就挡掉了，这里一定走得完
        loop {
            if let Some(i) = registered(self, full) {
                return Some(i);
            }
            full = alias.get(full)?;
        }
    }

    /// 标签名 → 标签下标；没写命名空间的当 `minecraft`，不分配内存。
    pub(crate) fn tag_index(&self, tag: &str) -> Option<u16> {
        // 按路径的表里的键都不带 `:`，先直接查（热路径上的标签名都不写命名空间，不用先扫一遍有没有 `:`）
        if let Some(&i) = self.short_tags.get(tag) {
            return Some(i);
        }
        if !tag.contains(':') {
            return None;
        }
        let (ns, path) = split(tag);
        if ns != crate::id::MINECRAFT || tag.starts_with("minecraft:") {
            return self.tags.get(tag).copied();
        }
        // ":logs"
        self.short_tags.get(path).copied()
    }

    /// 有没有这个方块标签。
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tag_index(tag).is_some()
    }

    /// 名字 → 方块下标。名字可以是短名（原版路径、老模块的旧名字）、完整 id 或别名。
    pub(crate) fn block_index(&self, name: &str) -> Option<u16> {
        self.lookup(name, &self.by_name, |r, s| r.registered_block(s), &self.block_alias)
    }

    /// 名字 → 物品下标，规则同 [`Self::block_index`]。
    pub(crate) fn item_index(&self, name: &str) -> Option<u16> {
        self.lookup(name, &self.item_names, |r, s| r.registered_item(s), &self.item_alias)
    }
}

// ---------------- 装一次就冻结 ----------------

/// 只能装一次的注册表槽。全局的那个见 [`install`]；测试可以自己建一个，验证冻结。
pub struct RegCell {
    cell: OnceLock<Registry>,
    /// 第一次没经 `install` 就被取用时（自动装了只有原版和老模块的表）记下的调用栈，`install` 失败时写进报错。
    touched: OnceLock<String>,
    /// 模组初始化期间给的临时表（不冻结），见 [`during_init`]。
    provisional: OnceLock<Registry>,
}

thread_local! {
    /// 本线程在不在模组初始化里（嵌套的层数）。
    static IN_INIT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl RegCell {
    pub const fn new() -> Self {
        Self { cell: OnceLock::new(), touched: OnceLock::new(), provisional: OnceLock::new() }
    }

    /// 装上 `r`。已经装过（包括被自动装过）时报错，报错里含有"冻结"；已经装的不变。
    pub fn install(&self, r: Registry) -> Result<&Registry, String> {
        let mut slot = Some(r);
        let got = self.cell.get_or_init(|| slot.take().expect("只取一次"));
        if slot.is_none() {
            return Ok(got);
        }
        Err(match self.touched.get() {
            Some(bt) => format!("注册表已经冻结：模组初始化之前就有代码取用了注册表，自动装了只有原版和老模块的表。那次取用的调用栈：\n{bt}"),
            None => "注册表已经冻结：已经装过一次，不能再装".into(),
        })
    }

    /// 装好的注册表；还没装时是 None。
    pub fn get(&self) -> Option<&Registry> {
        self.cell.get()
    }

    /// 取注册表；还没装时自动装一份只有原版和老模块的，并记下这次调用的调用栈。
    /// 模组初始化期间（[`during_init`]）不自动装，给不冻结的临时表。
    #[inline]
    pub fn get_or_default(&self) -> &Registry {
        match self.cell.get() {
            Some(r) => r,
            None => self.first_touch(),
        }
    }

    #[cold]
    fn first_touch(&self) -> &Registry {
        if IN_INIT.with(|c| c.get()) > 0 {
            return self.provisional.get_or_init(super::load);
        }
        self.cell.get_or_init(|| {
            let _ = self.touched.set(std::backtrace::Backtrace::force_capture().to_string());
            match self.provisional.get() {
                Some(r) => r.clone(),
                None => super::load(),
            }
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
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            IN_INIT.with(|c| c.set(c.get() - 1));
        }
    }
    IN_INIT.with(|c| c.set(c.get() + 1));
    let _leave = Leave;
    f()
}

/// 全局注册表装好了没有；不碰它，不会触发自动装。
pub fn installed() -> bool {
    GLOBAL.get().is_some()
}

/// 装全局注册表，只能成功一次（design.md D3）。之前已经有代码取用过 [`super::reg`] 时也失败，
/// 报错里写明那次取用的调用栈。
pub fn install(r: Registry) -> Result<&'static Registry, String> {
    GLOBAL.install(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// 不装模组时（没有 jar 里的标签文件），按原版原样写法加老模块成员表展开的结果，和 blocks.bin 里的成员表逐个标签一样。
    #[test]
    fn tags_without_mods_match_blocks_bin() {
        let before = Builder::vanilla().reg;
        let mut b = Builder::vanilla();
        b.tags(&[]);
        let after = b.reg;
        let members = |r: &Registry, t: &str| -> Vec<&'static str> {
            let i = r.tags[t];
            let mut v: Vec<&'static str> = r.blocks.iter().filter(|b| b.tags.contains(&i)).map(|b| b.ident.as_str()).collect();
            v.sort();
            v
        };
        let mut names: Vec<&&'static str> = before.tags.keys().collect();
        names.sort();
        for t in names {
            assert!(after.tags.contains_key(*t), "展开后少了标签 {t}");
            assert_eq!(members(&after, t), members(&before, t), "标签 {t} 的成员和 blocks.bin 不一样");
        }
    }

    // ---------- 数分配：只数本线程的 ----------

    struct Counting;
    thread_local! {
        static ALLOCS: Cell<usize> = const { Cell::new(0) };
    }
    unsafe impl std::alloc::GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
            unsafe { std::alloc::System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
            unsafe { std::alloc::System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static COUNTING: Counting = Counting;

    fn id(s: &str) -> Identifier {
        Identifier::parse(s).unwrap()
    }

    fn full(_: &StateView) -> Shapes {
        Shapes { outline: vec![FULL], collision: vec![FULL], occlusion: vec![FULL] }
    }

    /// 原版加一个模组方块 `rmc_test_a:widget`（带方块物品）。
    fn with_widget() -> Builder {
        let mut b = Builder::vanilla();
        let w = b.block(id("rmc_test_a:widget"), &BlockProps::of(), &mut full).unwrap();
        b.item(id("rmc_test_a:widget"), &ItemProps::of(), Some(w)).unwrap();
        b
    }

    #[test]
    fn ids_same_as_before() {
        // 改动前（main 86e9f11）导出的全部方块状态名和物品名，按编号逐个查
        let r = Builder::vanilla().finish().unwrap();
        let data = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/names-v2.tsv")).unwrap();
        let (mut blocks, mut items) = (0, 0);
        for line in data.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let n: BlockId = f[1].parse().unwrap();
            match f[0] {
                "b" => {
                    assert_eq!(r.parse(f[2]), Some(n), "方块状态 {}", f[2]);
                    blocks += 1;
                }
                "i" => {
                    assert_eq!(r.item(f[2]), Some(n), "物品 {}", f[2]);
                    items += 1;
                }
                k => panic!("names-v2.tsv 里认不得的行 {k}"),
            }
        }
        assert_eq!(blocks, r.states.len(), "方块状态数");
        assert_eq!(items, r.items.len(), "物品数");
    }

    #[test]
    fn mod_blocks_after_vanilla() {
        let n = Builder::vanilla().finish().unwrap().states.len() as BlockId;
        let mut b = Builder::vanilla();
        let p = BlockProps::of().prop(Property::bool("open")).prop(Property::of("facing", &["north", "south", "west", "east"])).default_value("open", "false");
        let a = b.block(id("rmc_test_a:door"), &p, &mut full).unwrap();
        let c = b.block(id("rmc_test_b:gadget"), &BlockProps::of(), &mut full).unwrap();
        let r = b.finish().unwrap();
        assert_eq!(a, n, "模组方块排在原版和老模块后面");
        assert_eq!(c, n + 8);
        assert_eq!(r.default_of("rmc_test_a:door"), Some(a));
        assert_eq!(r.get(a, "open"), Some("false"), "默认状态照 default_value");
        assert_eq!(r.get(a, "facing"), Some("north"), "没写的取第一个值");
        assert_eq!(r.full_name(a), "rmc_test_a:door");
        let s = r.parse("rmc_test_a:door[open=true,facing=east]").unwrap();
        assert_eq!((r.get(s, "open"), r.get(s, "facing")), (Some("true"), Some("east")));
        assert_eq!(r.default_of("door"), None);
        assert_eq!(r.default_of("minecraft:door").is_some(), Builder::vanilla().finish().unwrap().default_of("door").is_some());
    }

    /// 继承原版类的模组方块：类名是 `ModBlock>` 接原版类链，`is` 认得到链上每个原版类；没写的只有 `ModBlock`。
    #[test]
    fn mod_block_extends_vanilla_class() {
        let mut b = Builder::vanilla();
        let pane = b.block(id("rmc_test_a:pane"), &BlockProps::of().extends("StainedGlassPaneBlock>IronBarsBlock>CrossCollisionBlock>Block>BlockBehaviour"), &mut full).unwrap();
        let plain = b.block(id("rmc_test_a:plain"), &BlockProps::of(), &mut full).unwrap();
        let r = b.finish().unwrap();
        let pane = r.block(pane);
        assert_eq!(pane.class, "ModBlock>StainedGlassPaneBlock>IronBarsBlock>CrossCollisionBlock>Block>BlockBehaviour");
        assert!(pane.is("ModBlock") && pane.is("IronBarsBlock") && pane.is("CrossCollisionBlock"));
        assert!(!pane.is("HalfTransparentBlock"));
        assert_eq!(r.block(plain).class, "ModBlock");
        assert!(!r.block(plain).is("IronBarsBlock"));
    }

    #[test]
    fn shapes_once_per_state() {
        let mut b = Builder::vanilla();
        let mut seen = Vec::new();
        let p = BlockProps::of().prop(Property::int("level", 0, 3));
        let base = b
            .block(id("rmc_test_a:slab"), &p, &mut |s| {
                let h = (s.int("level") + 1) as f32 / 4.0;
                seen.push(s.int("level"));
                Shapes { outline: vec![[0.0, 0.0, 0.0, 1.0, h, 1.0]], collision: vec![[0.0, 0.0, 0.0, 1.0, h, 1.0]], occlusion: vec![] }
            })
            .unwrap();
        assert_eq!(seen, [0, 1, 2, 3]);
        let r = b.finish().unwrap();
        assert_eq!(r.outline(base + 1), [[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]);
        assert!(r.state(base + 3).flag(flag::COLLISION_FULL));
        assert!(!r.state(base).flag(flag::COLLISION_FULL));
        // 和原版同样的形状共用一项
        let stone = r.default_of("stone").unwrap();
        assert_eq!(r.state(base + 3).outline, r.state(stone).outline);
    }

    #[test]
    fn no_collision_clears_collision() {
        let mut b = Builder::vanilla();
        let x = b.block(id("rmc_test_a:ghost"), &BlockProps::of().no_collision(), &mut full).unwrap();
        let r = b.finish().unwrap();
        assert!(r.collision(x).is_empty());
        assert_eq!(r.outline(x), [FULL]);
        assert!(!r.state(x).flag(flag::CAN_OCCLUDE));
    }

    #[test]
    fn duplicates_rejected() {
        let mut b = with_widget();
        let e = b.block(id("rmc_test_a:widget"), &BlockProps::of(), &mut full).unwrap_err();
        assert!(e.contains("rmc_test_a:widget"), "{e}");
        let e = b.item(id("rmc_test_a:widget"), &ItemProps::of(), None).unwrap_err();
        assert!(e.contains("rmc_test_a:widget"), "{e}");
        let e = b.block(id("minecraft:stone"), &BlockProps::of(), &mut full).unwrap_err();
        assert!(e.contains("minecraft:stone"), "{e}");
    }

    #[test]
    fn block_item_places_block() {
        let r = with_widget().finish().unwrap();
        let w = r.default_of("rmc_test_a:widget").unwrap();
        assert_eq!(r.item("rmc_test_a:widget"), Some(w));
        assert_eq!(r.item_of(w).map(|i| i.name), Some("rmc_test_a:widget"));
        assert_eq!(r.item_of(w).and_then(|i| i.block), Some(r.state(w).block));
    }

    #[test]
    fn repair_material_kind() {
        assert_eq!(ItemProps::of().repairable("#a:b").repairable, Some(RepairItems::Tag(id("a:b"))));
        assert_eq!(ItemProps::of().repairable("a:b").repairable, Some(RepairItems::Item(id("a:b"))));
    }

    #[test]
    fn invalid_repair_material_panics() {
        for name in ["a:B", "#a:B", "b", "#a:", ":b", "##a:b"] {
            assert!(std::panic::catch_unwind(|| ItemProps::of().repairable(name)).is_err(), "{name}");
        }
    }

    #[test]
    fn repair_material_resolves_alias() {
        let mut b = Builder::vanilla();
        let blade = b.item(id("a:blade"), &ItemProps::of().repairable("a:old"), None).unwrap();
        b.alias(id("a:old"), id("a:ingot")).unwrap();
        b.item(id("a:ingot"), &ItemProps::of(), None).unwrap();
        let r = b.finish().unwrap();
        assert_eq!(r.item_of(blade).unwrap().repairable, Some(RepairItems::Item(id("a:ingot"))));
    }

    #[test]
    fn alias_chain() {
        let mut b = with_widget();
        b.alias(id("rmc_test_a:x"), id("rmc_test_a:y")).unwrap();
        b.alias(id("rmc_test_a:y"), id("rmc_test_a:widget")).unwrap();
        b.alias(id("rmc_test_a:x"), id("rmc_test_a:y")).unwrap(); // 同一个目标再登记一次：不报错
        b.alias(id("rmc_test_a:z"), id("rmc_test_a:z")).unwrap(); // 指向自己：不起作用
        b.alias(id("old_stone"), id("stone")).unwrap(); // 没写命名空间的当 minecraft
        let e = b.alias(id("rmc_test_a:x"), id("rmc_test_a:widget")).unwrap_err();
        assert!(e.contains("rmc_test_a:x"), "{e}");
        let e = b.alias(id("rmc_test_a:q"), id("rmc_test_a:x")).map(|_| b.alias(id("rmc_test_a:y"), id("rmc_test_a:q")));
        // q → x → y → widget，widget 注册过，y → q 不成环（resolve(q) 停在 widget）……但 y 已经指向 widget，是一个别名两个目标
        assert!(e.unwrap().unwrap_err().contains("rmc_test_a:y"));
        let r = b.finish().unwrap();
        let w = r.default_of("rmc_test_a:widget");
        assert!(w.is_some());
        assert_eq!(r.default_of("rmc_test_a:x"), w);
        assert_eq!(r.item("rmc_test_a:x"), w, "物品表也登记了");
        assert_eq!(r.default_of("rmc_test_a:z"), None);
        assert_eq!(r.default_of("old_stone"), r.default_of("stone"));
        assert_eq!(r.default_of("minecraft:old_stone"), r.default_of("stone"));
    }

    #[test]
    fn alias_loop_rejected() {
        let mut b = Builder::vanilla();
        b.alias(id("rmc_test_a:x"), id("rmc_test_a:y")).unwrap();
        let e = b.alias(id("rmc_test_a:y"), id("rmc_test_a:x")).unwrap_err();
        assert!(e.contains("rmc_test_a:y") || e.contains("rmc_test_a:x"), "{e}");
    }

    #[test]
    fn registered_wins_over_alias() {
        let mut b = with_widget();
        b.block(id("rmc_test_a:other"), &BlockProps::of(), &mut full).unwrap();
        b.alias(id("rmc_test_a:widget"), id("rmc_test_a:other")).unwrap();
        let r = b.finish().unwrap();
        assert_ne!(r.default_of("rmc_test_a:widget"), r.default_of("rmc_test_a:other"));
        assert_eq!(r.find("rmc_test_a:widget").map(|b| b.name), Some("rmc_test_a:widget"));
    }

    #[test]
    fn lookups_do_not_allocate() {
        let mut b = with_widget();
        b.alias(id("rmc_test_a:old_widget"), id("rmc_test_a:widget")).unwrap();
        let r = b.finish().unwrap();
        let names = ["stone", "minecraft:stone", ":stone", "rmc_test_a:widget", "rmc_test_a:old_widget", "not_a_block", "minecraft:not_a_block", "oak_log[axis=x]", "rmc_test_a:old_widget[]"];
        let before = ALLOCS.with(Cell::get);
        let mut found = 0;
        for n in names {
            found += r.parse(n).is_some() as u32;
            found += r.find(n).is_some() as u32;
            found += r.item(n).is_some() as u32;
        }
        assert_eq!(ALLOCS.with(Cell::get), before, "查找分配了内存");
        assert!(found >= 12);
    }

    /// `lookup`、`tag_index` 先直接查短名表才和先查完整 id 结果一样，靠的是这几张表的键：短名表里带 `:` 的
    /// （模组的名字）在完整 id 表里也有、指向同一个下标；按路径的标签表的键都不带 `:`。
    #[test]
    fn short_tables_agree_with_full_ids() {
        let mut b = with_widget();
        let json = br#"{"values": ["rmc_test_a:widget", "minecraft:stone"]}"#.to_vec();
        b.tags(&[
            TagFile { id: id("rmc_test_a:shiny"), source: "测试".into(), json: json.clone() },
            TagFile { id: id("minecraft:rmc_test_shiny"), source: "测试".into(), json },
        ]);
        let r = b.finish().unwrap();
        let colon = r.by_name.iter().filter(|(n, _)| n.contains(':')).collect::<Vec<_>>();
        assert!(!colon.is_empty(), "要有模组的方块名，测试才有意义");
        for (n, i) in colon {
            assert_eq!(r.by_id.get(n), Some(i), "方块 {n}");
        }
        let colon = r.item_names.iter().filter(|(n, _)| n.contains(':')).collect::<Vec<_>>();
        assert!(!colon.is_empty(), "要有模组的物品名，测试才有意义");
        for (n, i) in colon {
            assert_eq!(r.item_ids.get(n), Some(i), "物品 {n}");
        }
        assert!(r.short_tags.contains_key("rmc_test_shiny") && r.tags.contains_key("rmc_test_a:shiny"));
        assert!(r.short_tags.keys().all(|t| !t.contains(':')));
    }

    #[test]
    fn install_freezes() {
        let cell = RegCell::new();
        let a = with_widget().finish().unwrap();
        assert!(cell.install(a).is_ok());
        let mut b = Builder::vanilla();
        b.block(id("rmc_test_b:gadget"), &BlockProps::of(), &mut full).unwrap();
        let e = cell.install(b.finish().unwrap()).err().expect("第二次应报错");
        assert!(e.contains("冻结"), "{e}");
        let r = cell.get().unwrap();
        assert!(r.find("rmc_test_a:widget").is_some());
        assert!(r.find("rmc_test_b:gadget").is_none());
    }

    #[test]
    fn touched_before_install() {
        let cell = RegCell::new();
        // 模组初始化期间取用：给临时表，不冻结
        let n = during_init(|| cell.get_or_default().states.len());
        assert!(n > 0);
        assert!(cell.get().is_none());
        assert!(cell.install(with_widget().finish().unwrap()).is_ok());
        // 初始化以外先取用：自动装上，之后 install 报错，报错里有那次取用的调用栈
        let cell = RegCell::new();
        cell.get_or_default();
        let e = cell.install(with_widget().finish().unwrap()).err().expect("应报错");
        assert!(e.contains("冻结") && e.contains("touched_before_install"), "{e}");
    }

    /// 注册时算的挡光、遮挡面、支撑面照 26.3 的默认算法（任务 7.4）。
    #[test]
    fn light_faces_and_support_like_26_3() {
        use crate::blocks::Support;
        let mut b = Builder::vanilla();
        let slab = [0.0, 0.0, 0.0, 1.0, 0.5, 1.0];
        let shapes = |s: Box6| Shapes { outline: vec![s], collision: vec![s], occlusion: vec![s] };
        let cube = b.block(id("rmc_test_a:cube"), &BlockProps::of(), &mut |_| shapes(FULL)).unwrap();
        let half = b.block(id("rmc_test_a:half"), &BlockProps::of(), &mut |_| shapes(slab)).unwrap();
        let clear = b.block(id("rmc_test_a:clear"), &BlockProps::of().no_occlusion(), &mut |_| shapes(FULL)).unwrap();
        let tall = b.block(id("rmc_test_a:tall"), &BlockProps::of(), &mut |_| shapes([0.0, 0.0, 0.0, 1.0, 1.5, 1.0])).unwrap();
        let lit = b.block_lit(id("rmc_test_a:lit"), &BlockProps::of().no_occlusion(), &mut |_| (shapes(FULL), Some(3), 0)).unwrap();
        let wet = b.block_lit(id("rmc_test_a:wet"), &BlockProps::of().no_occlusion(), &mut |_| (shapes(slab), None, crate::blocks::WATERLOGGED)).unwrap();
        let r = b.finish().unwrap();
        let s = |id: BlockId| *r.state(id);
        // 整格不透明：挡 15，六面遮挡，六面都能支撑
        assert_eq!((s(cube).dampen, s(cube).occ), (15, [1; 6]));
        assert!(s(cube).flag(flag::SOLID_RENDER) && s(cube).flag(flag::COLLISION_FULL) && !s(cube).flag(flag::SKY_DOWN));
        assert!((0..6).all(|d| s(cube).sturdy(d, Support::Full) && s(cube).sturdy(d, Support::Center) && s(cube).sturdy(d, Support::Rigid)));
        // 下半砖：天光透下去、挡 0；只有底面遮挡；顶面不能支撑，底面整面能
        assert_eq!((s(half).dampen, s(half).occ), (0, [0, 0, 0, 1, 0, 0]));
        assert!(s(half).flag(flag::SKY_DOWN) && !s(half).flag(flag::SOLID_RENDER));
        assert!(!s(half).sturdy(2, Support::Center) && s(half).sturdy(3, Support::Full));
        // 侧面只有下半截：CENTER 要 0..10/16 高，盖不住
        assert!(!s(half).sturdy(0, Support::Center));
        // 不遮挡的整格：不剔除邻居，轮廓是整格所以天光不透、挡 1
        assert_eq!((s(clear).dampen, s(clear).occ), (1, [0; 6]));
        // 高出一格的碰撞不算整格
        assert!(!s(tall).flag(flag::COLLISION_FULL));
        // 注册时给了挡光的照给的
        assert_eq!(s(lit).dampen, 3);
        // 给了流体的写进状态；有流体时天光不再直透（propagatesSkylightDown 要求没有流体），挡 1
        assert!(s(wet).water() && s(wet).fluid_amount() == 8 && s(wet).fluid == crate::blocks::WATERLOGGED);
        assert!(!s(wet).flag(flag::SKY_DOWN));
        assert_eq!(s(wet).dampen, 1);
        assert_eq!(s(half).fluid, 0);
    }
}
