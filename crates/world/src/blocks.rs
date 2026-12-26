//! 方块注册表：每个方块状态的碰撞箱、遮挡、发光、硬度、音效等。
//!
//! 数据在 `data/blocks.bin`，由 `tools/方块导出` 从 26.3 的代码里导出（只有数字和名字，没有贴图和模型文件）。
//! 状态编号：同一个方块的状态连续，**第一个就是默认状态**；属性按顺序混合进制，最后一个属性变化最快。
//! 朝向顺序全引擎统一：0 东 1 西 2 上 3 下 4 南 5 北。

use crate::BlockId;
use crate::id::Identifier;
use std::collections::HashMap;

mod builder;
pub use builder::{BlockProps, Builder, CreativeTab, FoodProps, ItemFood, ItemProps, ModTab, Property, RegCell, Shapes, SoundType, StateInfo, StateView, TagFile, during_init, install};
/// 流体表（mod-fluids design.md D1、D2）。
mod fluids;
pub use fluids::{FIRST_MOD, FluidDef, FluidKey, FluidMover, FluidProps, FluidTypeKey, FluidTypeProps, LAVA, MoveFn, NO_FLUID, WATER};

static DATA: &[u8] = include_bytes!("../data/blocks.bin");

pub const DIR_NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
pub const DIR_VEC: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

#[inline]
pub fn opposite(d: usize) -> usize {
    d ^ 1
}

pub mod flag {
    pub const CAN_OCCLUDE: u32 = 1;
    /// 整格不透明（挡光、挡面）。
    pub const SOLID_RENDER: u32 = 2;
    /// 碰撞箱是整格。
    pub const COLLISION_FULL: u32 = 4;
    pub const SHAPE_LIGHT: u32 = 8;
    /// 直接放东西会把它替换掉（草丛、雪片）。
    pub const REPLACEABLE: u32 = 16;
    /// 平滑光照里按 0.2 亮度算。
    pub const SHADE: u32 = 32;
    pub const LIGHT_PERMEABLE: u32 = 64;
    pub const SKY_DOWN: u32 = 128;
    pub const INVISIBLE: u32 = 256;
    pub const SUFFOCATING: u32 = 512;
    pub const EMISSIVE: u32 = 1024;
    pub const RANDOM_TICK: u32 = 2048;
    /// 能导红石信号的实心方块。
    pub const CONDUCTOR: u32 = 4096;
    /// 挡水、挡东西（标签 blocks_motion）。
    pub const BLOCKS_MOTION: u32 = 8192;
    pub const LAVA_IGNITES: u32 = 16384;
    pub const SIGNAL_SOURCE: u32 = 32768;
    pub const ANALOG: u32 = 65536;
    /// 身子、掉落物、箭能穿过去：模组按标签去掉了实体碰撞的方块（`Registrar::no_collision_blocks`），没有模组时一个也没有。
    /// 碰撞箱还在：雪、水、火把照样认它。
    pub const PASSABLE: u32 = 131072;
}

/// 流体状态的各个位（State::fluid）：低 4 位是量 1..8。
pub mod fluid {
    pub const FALLING: u8 = 16;
    pub const SOURCE: u8 = 32;
    pub const WATER: u8 = 64;
    pub const LAVA: u8 = 128;
}

/// 泡在水里的方块带的水（静止的水源，量 8）。
pub(crate) const WATERLOGGED: u8 = fluid::WATER | fluid::SOURCE | 8;

/// 活塞推它会怎样（PushReaction）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Push {
    Normal,
    /// 只能推、拉不动（带釉陶瓦）。
    PushOnly,
    /// 一推就掉。
    Pop,
    Block,
    Ignore,
}

/// 不是方块的物品（工具、锭……）从这个编号开始。
pub const ITEM_BASE: BlockId = 0x0080_0000;

/// 面能不能支撑（isFaceSturdy 的三种）。
#[derive(Clone, Copy)]
pub enum Support {
    Full = 0,
    Center = 1,
    Rigid = 2,
}

#[derive(Clone)]
pub struct Prop {
    pub name: &'static str,
    /// 第一个是默认值。
    pub values: Vec<&'static str>,
    pub(crate) stride: BlockId,
}

#[derive(Clone)]
pub struct Block {
    /// 短名：原版是路径，老模块是改动前的名字，模组是完整 id（design.md D5）。按名字比较的代码都比它。
    pub name: &'static str,
    /// 完整 id：原版 `minecraft:<路径>`，老模块是原模组的 id（`legacy_ids.tsv`），模组是注册时的 id。
    pub ident: Identifier,
    /// 原版类名链，从自己到基类，用 > 隔开。
    pub class: &'static str,
    pub props: Vec<Prop>,
    pub base: BlockId,
    pub count: BlockId,
    pub hardness: f32,
    pub needs_tool: bool,
    pub friction: f32,
    pub speed: f32,
    pub jump: f32,
    pub volume: f32,
    pub pitch: f32,
    /// 破坏、踩、放、敲。
    pub sounds: [&'static str; 4],
    /// 随机偏移：0 没有 1 XZ 2 XYZ，最大水平、竖直偏移。
    pub offset: u8,
    pub max_h: f32,
    pub max_v: f32,
    pub(crate) tags: Vec<u16>,
    pub push: Push,
    /// 放在音符盒下面时的音色。
    pub instrument: &'static str,
    /// 着火、被烧掉的几率（FireBlock）。
    pub ignite: u8,
    pub burn: u8,
    /// 抗爆。
    pub resistance: f32,
}

impl Block {
    /// 是不是某个原版类（或它的子类）。
    pub fn is(&self, class: &str) -> bool {
        self.class.split('>').any(|c| c == class)
    }

    pub fn has(&self, prop: &str) -> bool {
        self.props.iter().any(|p| p.name == prop)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct State {
    pub block: u16,
    pub collision: u16,
    pub outline: u16,
    pub light: u8,
    pub dampen: u8,
    pub flags: u32,
    /// 量和下落、源这些位；`WATER`、`LAVA` 两位只有真的水和岩浆有。
    pub fluid: u8,
    /// 哪种流体：[`NO_FLUID`]、[`WATER`]、[`LAVA`]，[`FIRST_MOD`] 起是模组的（查 [`Registry::fluids`]）。
    pub liquid: u8,
    /// 六个面的遮挡形状编号（0 空，1 整面）。
    pub occ: [u8; 6],
    pub(crate) sturdy: u32,
    pub special: u16,
}

impl State {
    #[inline]
    pub fn flag(&self, f: u32) -> bool {
        self.flags & f != 0
    }

    /// 流体的量（0 = 没有）。
    #[inline]
    pub fn fluid_amount(&self) -> u8 {
        self.fluid & 15
    }

    #[inline]
    pub fn water(&self) -> bool {
        self.fluid & fluid::WATER != 0
    }

    #[inline]
    pub fn lava(&self) -> bool {
        self.fluid & fluid::LAVA != 0
    }

    pub fn sturdy(&self, dir: usize, s: Support) -> bool {
        self.sturdy >> (dir * 3 + s as usize) & 1 != 0
    }
}

pub type Box6 = [f32; 6];

/// 特殊模型（箱子、旗帜、头颅……）的一个面。
#[derive(Clone)]
pub struct SpecialQuad {
    pub tex: &'static str,
    /// 染色 RGB，-1 = 不染。
    pub tint: i32,
    /// 4 个角：位置 xyz、uv（0..1，整张贴图）。
    pub v: [[f32; 5]; 4],
    pub normal: [f32; 3],
}

#[derive(Clone)]
pub struct Item {
    /// 短名，规则同 [`Block::name`]。
    pub name: &'static str,
    /// 完整 id，规则同 [`Block::ident`]。
    pub ident: Identifier,
    /// 放下去是哪个方块；None = 不是方块（工具、锭……）。
    pub block: Option<u16>,
    /// 背包里用的编号：方块的默认状态，或 ITEM_BASE 起的编号。
    pub id: BlockId,
    /// 贴墙放时用的方块（火把、告示牌、头颅……）。
    pub wall: Option<u16>,
    /// 附着方向：false = 朝下（站在地上），true = 朝上（挂着）。
    pub hanging: bool,
    pub class: &'static str,
    pub max_stack: u8,
    /// 耐久（0 = 没有）。
    pub durability: u16,
    /// 模组物品自己带的吃法（mod-item-blockentity design.md D1）；原版和老模块的是 None（它们查 `sim::vitals::food` 的固定表）。
    pub food: Option<ItemFood>,
    /// 模组物品自己带的燃烧刻数（mod-item-actions design.md D6），0 = 不当燃料；原版和老模块的是 0（它们查 `rules.json`）。
    pub fuel: u16,
}

#[derive(Clone)]
pub struct Registry {
    pub blocks: Vec<Block>,
    pub states: Vec<State>,
    pub shapes: Vec<Vec<Box6>>,
    face_shapes: usize,
    only_first: Vec<bool>,
    covers: Vec<bool>,
    pub specials: Vec<Vec<SpecialQuad>>,
    pub items: Vec<Item>,
    /// 建筑、染色、自然、功能、红石、工具、战斗、食物、原料。
    pub tabs: Vec<Vec<u16>>,
    tags: HashMap<&'static str, u16>,
    /// `minecraft` 命名空间的标签按路径（`logs`）→ 下标：不写命名空间的查法直接查这张，不用拼 `minecraft:`。
    short_tags: HashMap<&'static str, u16>,
    /// 短名 → 方块下标：原版是路径，老模块是改动前的名字，模组是完整 id（design.md D5）。
    by_name: HashMap<&'static str, u16>,
    /// 完整 id → 方块下标（原版的不在这里，按路径查短名表）。
    by_id: HashMap<&'static str, u16>,
    /// 方块的别名：完整 id → 完整 id（NeoForge `BaseMappedRegistry#addAlias`）。
    block_alias: HashMap<&'static str, &'static str>,
    item_of: Vec<u16>,
    item_names: HashMap<&'static str, u16>,
    item_ids: HashMap<&'static str, u16>,
    item_alias: HashMap<&'static str, &'static str>,
    /// 模组注册的创造模式物品页。
    pub mod_tabs: Vec<ModTab>,
    /// ITEM_BASE 起的物品 → items 下标。
    extra: Vec<u16>,
    /// 圆枝干从哪个编号开始（branch.rs）。
    pub branch_base: BlockId,
    /// 流体，下标是 [`State::liquid`]：空、水、岩浆，后面是模组的。
    pub fluids: Vec<FluidDef>,
}

pub(crate) struct In {
    data: &'static [u8],
    at: usize,
}

impl In {
    pub(crate) fn new(data: &'static [u8]) -> Self {
        Self { data, at: 0 }
    }
    fn take(&mut self, n: usize) -> &'static [u8] {
        let s = &self.data[self.at..self.at + n];
        self.at += n;
        s
    }
    pub(crate) fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    pub(crate) fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take(2).try_into().unwrap())
    }
    pub(crate) fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    pub(crate) fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }
    pub(crate) fn str(&mut self) -> &'static str {
        let n = self.u16() as usize;
        std::str::from_utf8(self.take(n)).expect("blocks.bin 坏了")
    }
    /// 还没读的部分。
    pub(crate) fn rest(&self) -> &'static [u8] {
        &self.data[self.at..]
    }
}

/// 全局注册表（design.md D3）。[install] 之前就被取用时，自动装一份只有原版和老模块的（导出工具、不关心模组的测试照旧能用），
/// 之后再 install 就会失败。
#[inline]
pub fn reg() -> &'static Registry {
    builder::GLOBAL.get_or_default()
}

fn load() -> Registry {
    let mut r = In::new(DATA);
    assert_eq!(r.u32(), 0x4B4C4232, "blocks.bin 格式不对");
    let mut tags: HashMap<&'static str, u16> = (0..r.u16()).map(|i| (r.str(), i)).collect();
    let mut shapes: Vec<Vec<Box6>> = (0..r.u16()).map(|_| (0..r.u8()).map(|_| std::array::from_fn(|_| r.f32())).collect()).collect();
    let face_shapes = r.u16() as usize;
    let mut table = || r.take(face_shapes * face_shapes).iter().map(|&b| b != 0).collect::<Vec<bool>>();
    let (only_first, covers) = (table(), table());
    let special_count = r.u16();
    let texs: Vec<&'static str> = (0..r.u16()).map(|_| r.str()).collect();
    let specials = (0..special_count)
        .map(|_| {
            (0..r.u16())
                .map(|_| SpecialQuad {
                    tex: texs[r.u16() as usize],
                    tint: r.u32() as i32,
                    v: std::array::from_fn(|_| std::array::from_fn(|_| r.f32())),
                    normal: std::array::from_fn(|_| r.f32()),
                })
                .collect()
        })
        .collect();
    let mut blocks: Vec<Block> = (0..r.u16())
        .map(|_| {
            let name = r.str();
            let class = r.str();
            let mut props: Vec<Prop> = (0..r.u8())
                .map(|_| {
                    let name = r.str();
                    Prop { name, values: (0..r.u8()).map(|_| r.str()).collect(), stride: 1 }
                })
                .collect();
            let mut s: BlockId = 1;
            for p in props.iter_mut().rev() {
                p.stride = s;
                s = s.wrapping_mul(p.values.len() as BlockId);
            }
            Block {
                name,
                ident: Identifier::AIR,
                class,
                props,
                base: r.u16() as BlockId,
                count: r.u16() as BlockId,
                hardness: r.f32(),
                needs_tool: r.u8() != 0,
                friction: r.f32(),
                speed: r.f32(),
                jump: r.f32(),
                volume: r.f32(),
                pitch: r.f32(),
                sounds: std::array::from_fn(|_| r.str()),
                offset: r.u8(),
                max_h: r.f32(),
                max_v: r.f32(),
                tags: (0..r.u16()).map(|_| r.u16()).collect(),
                push: [Push::Normal, Push::PushOnly, Push::Pop, Push::Block, Push::Ignore][r.u8() as usize],
                instrument: r.str(),
                ignite: r.u8(),
                burn: r.u8(),
                resistance: r.f32(),
            }
        })
        .collect();
    let total = r.u32() as usize;
    let mut states = Vec::with_capacity(total);
    for (i, b) in blocks.iter().enumerate() {
        for _ in 0..b.count {
            states.push(State {
                block: i as u16,
                collision: r.u16(),
                outline: r.u16(),
                light: r.u8(),
                dampen: r.u8(),
                flags: r.u32(),
                fluid: r.u8(),
                liquid: 0,
                occ: std::array::from_fn(|_| r.u8()),
                sturdy: r.u32(),
                special: r.u16(),
            });
        }
    }
    assert_eq!(states.len(), total);
    let mut extra = Vec::new();
    let mut items: Vec<Item> = (0..r.u16())
        .map(|i| {
            let name = r.str();
            let block = Some(r.u16()).filter(|&b| b != 65535);
            let id = match block {
                Some(b) => blocks[b as usize].base,
                None => {
                    extra.push(i);
                    ITEM_BASE + extra.len() as BlockId - 1
                }
            };
            Item {
                name,
                ident: Identifier::AIR,
                block,
                id,
                wall: Some(r.u16()).filter(|&w| w != 65535),
                hanging: r.u8() != 0,
                class: r.str(),
                max_stack: r.u8(),
                durability: r.u16(),
                food: None,
                fuel: 0,
            }
        })
        .collect();
    let (branch_base, logs) = crate::branch::append(&mut blocks, &mut states, &mut shapes);
    // 没装的老模组（crate::old）不进表
    let legacy = crate::legacy::load();
    let on = crate::old::on;
    crate::farm::append(&mut blocks, &mut states, &mut shapes, &tags);
    let furniture = crate::furniture::append(&legacy, &mut blocks, &mut states, &mut shapes, &mut tags);
    let food = crate::food::append(&legacy, &mut blocks, &mut states, &mut shapes, &mut tags);
    if on("sophisticatedbackpacks") {
        crate::backpack::append(&mut blocks, &mut states, &mut shapes);
    }
    let tech = crate::tech::append(&legacy, &mut blocks, &mut states, &mut shapes, &mut tags);
    assert!(states.len() < ITEM_BASE as usize);
    let mut tabs: Vec<Vec<u16>> = (0..crate::food::FIRST_TAB + crate::food::tab_count()).map(|t| if t < 9 { (0..r.u16()).map(|_| r.u16()).collect() } else { Vec::new() }).collect();
    // 煎蛋、奶瓶的 id 归农夫乐事，这里的是农夫琐事2 自带的那份
    let owned = |name: &str| if matches!(name, "fried_egg" | "milk_bottle") { on("farmers_dislikes") } else { crate::old::keeps(crate::legacy::ident(&legacy.items, name)) };
    for &(name, max_stack, tab, ..) in crate::extra::ITEMS.iter().filter(|i| owned(i.0)) {
        if !crate::extra::hidden(name) {
            tabs[tab].push(items.len() as u16);
        }
        let durability = crate::extra::DURABLE.iter().find(|d| d.0 == name).map_or(0, |d| d.1);
        extra.push(items.len() as u16);
        items.push(Item { name, ident: Identifier::AIR, block: None, id: ITEM_BASE + extra.len() as BlockId - 1, wall: None, hanging: false, class: "Item", max_stack, durability, food: None, fuel: 0 });
    }
    for &(name, max_stack, ..) in crate::guns::ITEMS.iter().filter(|_| on("pointblank")) {
        tabs[10].push(items.len() as u16);
        extra.push(items.len() as u16);
        items.push(Item { name, ident: Identifier::AIR, block: None, id: ITEM_BASE + extra.len() as BlockId - 1, wall: None, hanging: false, class: "Item", max_stack, durability: 0, food: None, fuel: 0 });
    }
    for (name, max_stack, tab) in crate::farm::PLACED {
        let Some(b) = blocks.iter().position(|b| b.name == name) else { continue };
        tabs[tab].push(items.len() as u16);
        items.push(Item { name, ident: Identifier::AIR, block: Some(b as u16), id: blocks[b].base, wall: None, hanging: false, class: "BlockItem", max_stack, durability: 0, food: None, fuel: 0 });
    }
    for p in furniture {
        tabs[crate::furniture::TAB].push(items.len() as u16);
        let block = (!p.block.is_empty()).then(|| blocks.iter().position(|b| b.name == p.block).unwrap() as u16);
        let id = block.map_or_else(
            || {
                extra.push(items.len() as u16);
                ITEM_BASE + extra.len() as BlockId - 1
            },
            |b| blocks[b as usize].base,
        );
        items.push(Item { name: p.name, ident: Identifier::AIR, block, id, wall: None, hanging: false, class: if block.is_some() { "BlockItem" } else { "Item" }, max_stack: p.max_stack, durability: p.durability, food: None, fuel: 0 });
    }
    // 食物模组：模组自己的页签；和原版同名合并掉的物品不在这里
    let mut own = vec![false; crate::food::own_tab_count()];
    for p in food {
        own[p.tab as usize] |= crate::legacy::ident(&legacy.items, p.name).namespace() != crate::id::MINECRAFT;
        let block = (!p.block.is_empty()).then(|| blocks.iter().position(|b| b.name == p.block).unwrap() as u16);
        if let Some(k) = items.iter().position(|i| i.name == p.name) {
            // 已经有的物品（模组的方块物品指向原版物品）：只加进页签
            tabs[crate::food::FIRST_TAB + p.tab as usize].push(k as u16);
            continue;
        }
        tabs[crate::food::FIRST_TAB + p.tab as usize].push(items.len() as u16);
        let id = block.map_or_else(
            || {
                extra.push(items.len() as u16);
                ITEM_BASE + extra.len() as BlockId - 1
            },
            |b| blocks[b as usize].base,
        );
        items.push(Item { name: p.name, ident: Identifier::AIR, block, id, wall: None, hanging: false, class: if block.is_some() { "BlockItem" } else { "Item" }, max_stack: p.max_stack, durability: p.durability, food: None, fuel: 0 });
    }
    // 没装的模组，页签里可能还剩几样借来的原版物品
    for (tab, _) in own.iter().enumerate().filter(|o| !o.1) {
        tabs[crate::food::FIRST_TAB + tab].clear();
    }
    // 精妙背包：背包不是方块物品（Shift+右键才放下，client 的 backpack 管），放下的方块收回来还是背包
    let packs = on("sophisticatedbackpacks");
    for &(name, ..) in crate::backpack::TIERS.iter().filter(|_| packs) {
        tabs[crate::backpack::TAB].push(items.len() as u16);
        extra.push(items.len() as u16);
        items.push(Item { name, ident: Identifier::AIR, block: None, id: ITEM_BASE + extra.len() as BlockId - 1, wall: None, hanging: false, class: "BackpackItem", max_stack: 1, durability: 0, food: None, fuel: 0 });
    }
    for &(name, max_stack) in crate::backpack::UPGRADES.iter().filter(|_| packs) {
        tabs[crate::backpack::TAB].push(items.len() as u16);
        extra.push(items.len() as u16);
        items.push(Item { name, ident: Identifier::AIR, block: None, id: ITEM_BASE + extra.len() as BlockId - 1, wall: None, hanging: false, class: "UpgradeItem", max_stack, durability: 0, food: None, fuel: 0 });
    }
    // WarBorn：护甲是 ArmorItem（一格一件），电子战背包戴背上，望远镜按住右键看远处
    let wb = crate::warborn::PIECES.iter().map(|p| (p.name, "ArmorItem", crate::warborn::TAB));
    let wb = wb.chain(crate::warborn::REB.iter().map(|&n| (n, "Item", crate::warborn::TAB))).chain([(crate::warborn::BINOCULAR, "Item", crate::warborn::TOOL_TAB)]);
    for (name, class, tab) in wb.filter(|_| on("warbornrenewed")) {
        tabs[tab].push(items.len() as u16);
        extra.push(items.len() as u16);
        items.push(Item { name, ident: Identifier::AIR, block: None, id: ITEM_BASE + extra.len() as BlockId - 1, wall: None, hanging: false, class, max_stack: 1, durability: 0, food: None, fuel: 0 });
    }
    // 科技模组：页签接在食物模组后面
    let tech_tab = crate::food::FIRST_TAB + crate::food::own_tab_count();
    for p in tech {
        let block = (!p.block.is_empty()).then(|| blocks.iter().position(|b| b.name == p.block).unwrap() as u16);
        tabs[tech_tab + p.tab as usize].push(items.len() as u16);
        let id = block.map_or_else(
            || {
                extra.push(items.len() as u16);
                ITEM_BASE + extra.len() as BlockId - 1
            },
            |b| blocks[b as usize].base,
        );
        items.push(Item { name: p.name, ident: Identifier::AIR, block, id, wall: None, hanging: false, class: if block.is_some() { "BlockItem" } else { "Item" }, max_stack: p.max_stack, durability: p.durability, food: None, fuel: 0 });
    }
    for i in 0..items.len() as u16 {
        if !crate::extra::hidden(items[i as usize].name) && !tabs.iter().any(|t| t.contains(&i)) {
            // 刷怪蛋自己一页；别的没归类的进自然那页
            tabs[if items[i as usize].name.ends_with("_spawn_egg") { 9 } else { 2 }].push(i);
        }
    }
    let mut item_of = vec![u16::MAX; blocks.len()];
    for (i, it) in items.iter().enumerate() {
        for b in [it.block, it.wall].into_iter().flatten() {
            item_of[b as usize] = i as u16;
        }
    }
    // 下的蛋收起来还是鸡蛋
    if let Some(b) = blocks.iter().position(|b| b.name == "laid_chicken_egg") {
        item_of[b] = items.iter().position(|i| i.name == "egg").unwrap() as u16;
    }
    for (i, b) in blocks.iter().enumerate() {
        if let Some(k) = crate::furniture::item_of(b.name, &items) {
            item_of[i] = k as u16;
        }
    }
    // 森罗酒馆 getCloneItemStack：葡萄藤（野的茎、三种葡萄藤架）中键拿葡萄藤，三种葡萄都拿普通葡萄
    for (i, b) in blocks.iter().enumerate() {
        let to = match b.name {
            "wild_grapevine_plant" | "grapevine_trellis" | "ice_grapevine_trellis" | "gold_grapevine_trellis" => "grapevine",
            "grape_crop" | "ice_grape_crop" | "gold_grape_crop" => "grape",
            _ => continue,
        };
        if let Some(k) = items.iter().position(|i| i.name == to) {
            item_of[i] = k as u16;
        }
    }
    for (name, ..) in crate::backpack::TIERS {
        let Some(b) = blocks.iter().position(|b| b.name == name) else { continue };
        item_of[b] = items.iter().position(|i| i.name == name).unwrap() as u16;
    }
    for (branch, log) in logs {
        item_of[branch as usize] = item_of[log as usize];
    }
    // 完整 id、完整 id 表、别名（design.md D5）：老模块按 legacy_ids.tsv，其余是原版的 minecraft:<名字>
    for b in &mut blocks {
        b.ident = crate::legacy::ident(&legacy.blocks, b.name);
    }
    for it in &mut items {
        it.ident = crate::legacy::ident(&legacy.items, it.name);
    }
    let item_names = items.iter().enumerate().map(|(i, it)| (it.name, i as u16)).collect();
    let by_name = blocks.iter().enumerate().map(|(i, b)| (b.name, i as u16)).collect();
    // 原版的不进完整 id 表：按路径查短名表（builder.rs 的 registered_block）
    let own = |id: &Identifier| id.namespace() != crate::id::MINECRAFT;
    let by_id = blocks.iter().enumerate().filter(|(_, b)| own(&b.ident)).map(|(i, b)| (b.ident.as_str(), i as u16)).collect();
    let item_ids = items.iter().enumerate().filter(|(_, it)| own(&it.ident)).map(|(i, it)| (it.ident.as_str(), i as u16)).collect();
    let old = |table: &HashMap<&'static str, Identifier>| -> HashMap<&'static str, &'static str> {
        let mut m: HashMap<&'static str, &'static str> = table.iter().map(|(&o, id)| (Identifier::of(crate::id::MINECRAFT, o).expect("旧名字").as_str(), id.as_str())).collect();
        m.extend(crate::legacy::MERGED.iter().copied());
        m
    };
    let (block_alias, item_alias) = (old(&legacy.blocks), old(&legacy.items));
    // 标签名换成完整 id（不带命名空间的是原版的）
    let tags: HashMap<&'static str, u16> = tags.into_iter().map(|(t, i)| (crate::legacy::tag_ident(t).as_str(), i)).collect();
    let short_tags = tags.iter().filter_map(|(&t, &i)| Some((t.strip_prefix("minecraft:")?, i))).collect();
    for s in &mut states {
        s.liquid = fluids::kind_of(s.fluid);
    }
    let fluids = fluids::vanilla(
        |n| blocks.iter().find(|b| b.name == n).map(|b| b.base),
        |n| items.iter().find(|i| i.name == n).map(|i| i.id),
    );
    Registry {
        blocks,
        states,
        shapes,
        face_shapes,
        only_first,
        covers,
        specials,
        items,
        tabs,
        tags,
        short_tags,
        by_name,
        by_id,
        block_alias,
        item_of,
        item_names,
        item_ids,
        item_alias,
        mod_tabs: Vec::new(),
        extra,
        branch_base,
        fluids,
    }
}

impl Registry {
    #[inline]
    pub fn state(&self, id: BlockId) -> &State {
        &self.states[id as usize]
    }

    #[inline]
    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[self.states[id as usize].block as usize]
    }

    /// 按名字找方块：短名、完整 id（没写命名空间的当 `minecraft`）或别名（design.md D5）。
    pub fn find(&self, name: &str) -> Option<&Block> {
        self.block_index(name).map(|i| &self.blocks[i as usize])
    }

    /// 方块状态所属方块的完整 id（26.3 `BuiltInRegistries.BLOCK.getKey`）：原版是 `minecraft:<路径>`，
    /// 老模块是原模组的 id（design.md D5），模组是注册时的 id。
    pub fn block_ident(&self, state: BlockId) -> Identifier {
        self.block(state).ident
    }

    /// 物品（背包编号）的完整 id（`BuiltInRegistries.ITEM.getKey`）；不是物品时是 None。
    pub fn item_ident(&self, item: BlockId) -> Option<Identifier> {
        self.item_of(item).map(|i| i.ident)
    }

    /// 某个方块的默认状态。
    pub fn default_of(&self, name: &str) -> Option<BlockId> {
        self.find(name).map(|b| b.base)
    }

    pub fn get(&self, id: BlockId, prop: &str) -> Option<&'static str> {
        let b = self.block(id);
        let p = b.props.iter().find(|p| p.name == prop)?;
        Some(p.values[((id - b.base) / p.stride) as usize % p.values.len()])
    }

    pub fn is(&self, id: BlockId, prop: &str, value: &str) -> bool {
        self.get(id, prop) == Some(value)
    }

    /// 改一个属性；没有这个属性或这个值就原样返回。
    pub fn with(&self, id: BlockId, prop: &str, value: &str) -> BlockId {
        let b = self.block(id);
        let Some(p) = b.props.iter().find(|p| p.name == prop) else { return id };
        let Some(v) = p.values.iter().position(|x| *x == value) else { return id };
        let cur = ((id - b.base) / p.stride) % p.values.len() as BlockId;
        id - cur * p.stride + v as BlockId * p.stride
    }

    pub fn with_bool(&self, id: BlockId, prop: &str, value: bool) -> BlockId {
        self.with(id, prop, if value { "true" } else { "false" })
    }

    /// 把 `from` 里同名的属性抄到 `to`（换方块但保留朝向之类）。
    pub fn copy_props(&self, from: BlockId, to: BlockId) -> BlockId {
        let mut out = to;
        for p in &self.block(from).props {
            out = self.with(out, p.name, self.get(from, p.name).unwrap());
        }
        out
    }

    /// 方块有没有标签 `tag`：标签名写完整 id，没写命名空间的当 `minecraft`（`logs` 和 `minecraft:logs` 一样）。
    pub fn tag(&self, id: BlockId, tag: &str) -> bool {
        self.tag_index(tag).is_some_and(|t| self.block(id).tags.contains(&t))
    }

    /// 这个方块有哪些标签。
    pub fn tag_names(&self, id: BlockId) -> impl Iterator<Item = &'static str> + '_ {
        let own = &self.block(id).tags;
        self.tags.iter().filter(|t| own.contains(t.1)).map(|t| *t.0)
    }

    pub fn same_block(&self, a: BlockId, b: BlockId) -> bool {
        self.states[a as usize].block == self.states[b as usize].block
    }

    #[inline]
    pub fn collision(&self, id: BlockId) -> &[Box6] {
        &self.shapes[self.states[id as usize].collision as usize]
    }

    #[inline]
    pub fn outline(&self, id: BlockId) -> &[Box6] {
        &self.shapes[self.states[id as usize].outline as usize]
    }

    /// a 面形状里有没有 b 没盖住的部分（原版 joinIsNotEmpty ONLY_FIRST）。
    #[inline]
    pub fn sticks_out(&self, a: u8, b: u8) -> bool {
        self.only_first[a as usize * self.face_shapes + b as usize]
    }

    /// 两个面形状合起来盖满整格（挡光）。
    #[inline]
    pub fn cover_full(&self, a: u8, b: u8) -> bool {
        self.covers[a as usize * self.face_shapes + b as usize]
    }

    /// 编号对应的物品：方块（墙上的火把 → 火把）或 ITEM_BASE 起的普通物品。
    pub fn item_of(&self, id: BlockId) -> Option<&Item> {
        self.items.get(self.item_index_of(id)? as usize)
    }

    /// 编号对应的物品在 [`Self::items`] 里的下标；不是物品时是 None。
    pub fn item_index_of(&self, id: BlockId) -> Option<u16> {
        let i = if id >= ITEM_BASE { *self.extra.get((id - ITEM_BASE) as usize)? } else { *self.item_of.get(self.states.get(id as usize)?.block as usize)? };
        ((i as usize) < self.items.len()).then_some(i)
    }

    /// 物品在背包里用它方块的默认状态表示；这里把任意状态归到那个编号。
    pub fn item_id(&self, id: BlockId) -> Option<BlockId> {
        self.item_of(id).map(|i| i.id)
    }

    /// 物品名字 → 背包编号。名字的规则同 [`Self::find`]。
    pub fn item(&self, name: &str) -> Option<BlockId> {
        self.item_index(name).map(|i| self.items[i as usize].id)
    }

    /// 背包里这个编号放下去是什么方块；不是方块返回 None。
    pub fn as_block(&self, id: BlockId) -> Option<&Block> {
        (id < ITEM_BASE).then(|| self.block(id))
    }

    /// 存档用的名字：方块写 `命名空间:路径[属性=值,…]`（只写和默认值不同的属性），不是方块的物品写物品的完整 id
    /// （design.md D5，存档版本 3）。读回来用 [`Self::parse`]。
    pub fn full_id(&self, id: BlockId) -> String {
        if id as usize >= self.states.len() {
            return self.item_of(id).map_or(String::new(), |i| i.ident.as_str().into());
        }
        let short = self.full_name(id);
        let b = self.block(id);
        match short.find('[') {
            Some(i) => format!("{}{}", b.ident.as_str(), &short[i..]),
            None => b.ident.as_str().to_string(),
        }
    }
    /// 完整名字：`oak_stairs[facing=east,half=top]`，只写和默认值不同的属性。
    pub fn full_name(&self, id: BlockId) -> String {
        if id as usize >= self.states.len() {
            return self.item_of(id).map_or(String::new(), |i| i.name.into()); // 不是方块的物品
        }
        let b = self.block(id);
        let mut s = String::new();
        for p in &b.props {
            let v = ((id - b.base) / p.stride) as usize % p.values.len();
            if v != 0 {
                s.push_str(if s.is_empty() { "[" } else { "," });
                s.push_str(p.name);
                s.push('=');
                s.push_str(p.values[v]);
            }
        }
        if s.is_empty() { b.name.to_string() } else { format!("{}{s}]", b.name) }
    }

    pub fn parse(&self, name: &str) -> Option<BlockId> {
        let (n, rest) = name.split_once('[').unwrap_or((name, ""));
        let Some(mut id) = self.default_of(n) else { return self.item(n) };
        for kv in rest.trim_end_matches(']').split(',').filter(|s| !s.is_empty()) {
            let (k, v) = kv.split_once('=')?;
            id = self.with(id, k, v);
        }
        Some(id)
    }

    /// 碰撞箱、选中框跟不跟着随机偏移走（原版只有这几种方块跟着走，草丛的框不动）。
    pub fn shape_offset(&self, id: BlockId, x: i32, z: i32) -> [f32; 3] {
        let b = self.block(id);
        if b.offset == 0 || !["BambooSaplingBlock", "BambooStalkBlock", "FlowerBlock", "MangrovePropaguleBlock", "SpeleothemBlock"].iter().any(|c| b.is(c)) {
            return [0.0; 3];
        }
        self.offset(id, x, z)
    }

    /// 这个位置上的随机偏移（草丛、花）。
    pub fn offset(&self, id: BlockId, x: i32, z: i32) -> [f32; 3] {
        let b = self.block(id);
        if b.offset == 0 {
            return [0.0; 3];
        }
        let s = pos_seed(x, 0, z);
        let h = |v: i64| ((v & 15) as f32 / 15.0 - 0.5) * 0.5;
        let y = if b.offset == 2 { ((s >> 4 & 15) as f32 / 15.0 - 1.0) * b.max_v } else { 0.0 };
        [h(s).clamp(-b.max_h, b.max_h), y, h(s >> 8).clamp(-b.max_h, b.max_h)]
    }
}

/// 原版 Mth.getSeed：按位置算的随机种子。
#[inline]
pub fn pos_seed(x: i32, y: i32, z: i32) -> i64 {
    let s = (x.wrapping_mul(3129871)) as i64 ^ (z as i64).wrapping_mul(116129781) ^ y as i64;
    let s = s.wrapping_mul(s).wrapping_mul(42317861).wrapping_add(s.wrapping_mul(11));
    s >> 16
}

/// 原版的 48 位线性同余随机数（java.util.Random 同款）。
pub struct Lcg(i64);

impl Lcg {
    #[inline]
    pub fn new(seed: i64) -> Self {
        Self((seed ^ 0x5DEECE66D) & ((1 << 48) - 1))
    }
    /// next(bits)。
    #[inline]
    pub fn next_bits(&mut self, bits: u32) -> i32 {
        self.next(bits)
    }
    #[inline]
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(0x5DEECE66D).wrapping_add(11) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i32
    }
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let u = self.next(31);
            let r = u % bound;
            if u.wrapping_sub(r).wrapping_add(bound - 1) >= 0 {
                return r;
            }
        }
    }
    pub fn next_long(&mut self) -> i64 {
        ((self.next(32) as i64) << 32).wrapping_add(self.next(32) as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_ids() {
        let r = reg();
        for (id, n) in [(crate::AIR, "air"), (crate::STONE, "stone"), (crate::DIRT, "dirt"), (crate::GRASS, "grass_block"), (crate::SAND, "sand"), (crate::BEDROCK, "bedrock")] {
            assert_eq!(r.default_of(n), Some(id), "{n}");
        }
        assert!(!r.is(crate::GRASS, "snowy", "true"));
    }

    #[test]
    fn props_round_trip() {
        let r = reg();
        for id in (0..r.states.len() as u32).step_by(7) {
            let id = id as BlockId;
            assert_eq!(r.parse(&r.full_name(id)), Some(id));
        }
        // 存档名：每个状态都带命名空间、读得回来
        for id in 0..r.states.len() as BlockId {
            let n = r.full_id(id);
            assert!(n.split('[').next().unwrap().contains(':') && r.parse(&n) == Some(id), "{n}");
        }
        for i in &r.items {
            assert_eq!(r.item(i.ident.as_str()), Some(i.id), "{}", i.ident.as_str());
        }
        assert_eq!(r.full_id(r.parse("oak_log[axis=x]").unwrap()), "minecraft:oak_log[axis=x]");
        let s = r.default_of("oak_stairs").unwrap();
        let t = r.with(s, "half", "top");
        assert_ne!(s, t);
        assert_eq!(r.get(t, "half"), Some("top"));
        assert_eq!(r.get(t, "facing"), r.get(s, "facing"));
        assert_eq!(r.collision(s).len(), 2);
    }
}
