//! 世界里会自己动的东西：计划刻、邻居更新、随机刻、箱子熔炉里的东西、下落的沙子、点燃的 TNT、正在推的活塞。
//!
//! 每个游戏刻调用一次 `Level::tick`，改动攒成一批交回去，外面一次写进区块（一刻只重建一次网格）。
//! 一次操作（放方块、拉拉杆、计划刻）内部：`Edits::set` 改方块并让形状跟着变 → 受影响的格子排进 `updates` →
//! `Edits::flush` 照原版的次序逐个处理到没有为止（见 updates.rs）。

use crate::border::Bounds;
use crate::collide::{Aabb, Blocks, Ctx, collect, collide_with_shapes};
use crate::commands::nbt::Tag;
use crate::item::{Slot, Stack};
use crate::place::{DOWN, Edits, HORIZONTAL, UP, base, facing_of, num, on, vec, with, withb};
use crate::gamerules::Rule;
use crate::rules::{Loot, rules};
use glam::{DVec3, IVec3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

use world::fast::{Map, Set};
use std::sync::{Arc, LazyLock};
use world::blocks::{fluid, flag, opposite, reg};
use world::climate::Climate;
use world::dimension::DimensionType;
use world::{AIR, BlockId, Identifier, LevelHeight};

/// 世界里现在是什么。几条线程会同时读（一刻里的并行段，openspec 变更 parallel-tick D2）。
pub trait View: Sync {
    fn block(&self, p: IVec3) -> BlockId;
    /// (天空光, 方块光)。
    fn light(&self, _p: IVec3) -> [u8; 2] {
        [15, 0]
    }
    /// 这一列（区块坐标）能不能动。
    fn loaded(&self, _cx: i32, _cz: i32) -> bool {
        true
    }
    /// 世界从哪一层到哪一层。转发别的世界的实现必须一起转发它（vanilla-terrain design.md D3）。
    fn height(&self) -> LevelHeight {
        LevelHeight::TALL
    }
    /// 这一列哪些区段里有会随机长的东西（按位，第 i 位是从最低的区段往上数第 i 个）。
    fn growing(&self, _cx: i32, _cz: i32) -> u128 {
        0
    }
    /// 同 [`Self::growing`]，细到每一格，和 [`Self::block`] 对得上。None = 没有这份，随机刻一格一格问。
    fn growing_cells(&self, _cx: i32, _cz: i32) -> Option<&world::growing::Growing> {
        None
    }
    /// 从天上往下第一个挡东西的方块（或水面）上面一格的 y。
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.height()
            .ys()
            .rev()
            .find(|&y| {
                let s = reg().state(self.block(IVec3::new(x, y, z)));
                s.flag(flag::BLOCKS_MOTION) || s.fluid != 0
            })
            .map_or(self.height().min_y(), |y| y + 1)
    }
    fn climate(&self, _x: i32, _z: i32) -> Climate {
        Climate::PLAINS
    }
    /// 这一格的群系（`LevelReader.getBiome`）。None = 这个世界按气候带，没有群系。
    fn biome_at(&self, _p: IVec3) -> Option<world::BiomeKey> {
        None
    }
    /// 这个世界的群系数据；没有群系的世界是 None。
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        None
    }
    /// 碰到这个区块、在自己的范围里换掉生成名单的结构。
    fn spawn_boxes(&self, _cx: i32, _cz: i32) -> &[world::biome::SpawnBox] {
        &[]
    }
    /// 这一格的群系是不是 `name`（群系名或 `#标签`）。None = 这个世界按气候带，没有群系。
    fn is_biome(&self, _p: IVec3, _name: &str) -> Option<bool> {
        None
    }
    /// 这一列的生物群系标签（world::terrain_gen::biome）；None = 还不知道。
    fn biomes(&self, _x: i32, _z: i32) -> Option<u16> {
        Some(world::terrain_gen::biome::CLAY_PAN)
    }
    /// 这一列天然长着的蜂巢。
    fn nests(&self, _cx: i32, _cz: i32) -> Vec<IVec3> {
        Vec::new()
    }
    /// 这一列里 `want` 要的方块状态和它们在哪（兴趣点和方块对一遍用，vanilla-extra-villagers design.md D3）。
    fn blocks_in(&self, _cx: i32, _cz: i32, _want: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)> {
        Vec::new()
    }
}

/// [`View::blocks_in`] 对一列方块的做法：调色板里没有的区段整段跳过（`PoiManager.mayHavePoi`）。
pub fn blocks_in_column(col: &world::Column, cx: i32, cz: i32, want: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)> {
    let mut out = Vec::new();
    for (i, s) in col.sections.iter().enumerate() {
        let Some(s) = s.as_ref().filter(|s| s.palette().iter().any(|&id| want(id))) else { continue };
        let y0 = col.height.section_y(i) * 16;
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let id = s[world::idx(x, y, z)];
                    if want(id) {
                        out.push((IVec3::new(cx * 16 + x as i32, y0 + y as i32, cz * 16 + z as i32), id));
                    }
                }
            }
        }
    }
    out
}

impl<F: Fn(IVec3) -> BlockId + Sync> View for F {
    fn block(&self, p: IVec3) -> BlockId {
        self(p)
    }
}

/// [`Level::random`] 走一步。
#[inline]
pub fn roll(dice: &mut u64) -> u32 {
    *dice ^= *dice << 13;
    *dice ^= *dice >> 7;
    *dice ^= *dice << 17;
    (*dice >> 32) as u32
}

/// 照 [`roll`] 掷一个 0..n。
#[inline]
pub(crate) fn roll_int(dice: &mut u64, n: i32) -> i32 {
    if n <= 1 { 0 } else { (roll(dice) as u64 * n as u64 >> 32) as i32 }
}

/// 照 [`roll`] 掷一个 0..1。
#[inline]
pub(crate) fn roll_float(dice: &mut u64) -> f32 {
    (roll(dice) >> 8) as f32 / (1u32 << 24) as f32
}

/// 方块按行为分的类。每种方块开机时算一次，运行时查表。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[rustfmt::skip]
pub enum Kind {
    Plain, Liquid, Wire, Repeater, Comparator, Torch, WallTorch, Lever, Button, Plate, Weighted, Hook, Tripwire, Observer,
    RedstoneBlock, Daylight, Target, DetectorRail, PoweredRail, TrappedChest, Sculk, Calibrated, Rod, Lamp, Bulb,
    Dispenser, Dropper, Crafter, Hopper, Piston, PistonHead, Moving, Door, Trapdoor, Gate, Tnt, Note, Bell, Shelf, BigDripleaf,
    Chest, Barrel, Shulker, EnderChest, Furnace, Campfire, Books, Sign, CraftingTable, Stonecutter, Anvil, Bed, Cake, CandleCake, Candle,
    Composter, Cauldron, Pot, Statue, RedstoneOre, Leaves, Falling, ConcretePowder, Fire, Sponge, Coral, Farmland,
    Crop, IeHemp, IePost, IeCatwalk, IeCatwalkStairs, IeSlope, Pitcher, Stem, Cane, Cactus, BambooSapling, Bamboo, Kelp, CaveVines, CaveVinesBody, Vine, Grass, Sapling, Propagule, Cocoa, Berry,
    Mushroom, Chorus, Budding, Eyeblossom, Snow, Ice, TurtleEgg, Dripstone, Lichen, Copper, Beehive, Pumpkin, Branch,
    // 沉浸工程 / 沉浸原油：成形后的多方块
    IeMultiblock,
    /// 科技方块（种类细分见 tech::Tk）。
    Tech,
    /// 模组注册的方块（openspec mod-registry，design.md D6）：行为查 `crate::behavior::of`。
    Mod,
}

static KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    use Kind::*;
    #[rustfmt::skip]
    let table: &[(&str, Kind)] = &[
        ("LiquidBlock", Liquid), ("RedstoneWireBlock", Wire), ("RepeaterBlock", Repeater), ("ComparatorBlock", Comparator),
        ("RedstoneWallTorchBlock", WallTorch), ("RedstoneTorchBlock", Torch), ("LeverBlock", Lever), ("ButtonBlock", Button),
        ("PressurePlateBlock", Plate), ("WeightedPressurePlateBlock", Weighted), ("TripWireHookBlock", Hook), ("TripWireBlock", Tripwire),
        ("ObserverBlock", Observer), ("PoweredBlock", RedstoneBlock), ("DaylightDetectorBlock", Daylight), ("TargetBlock", Target),
        ("DetectorRailBlock", DetectorRail), ("PoweredRailBlock", PoweredRail), ("TrappedChestBlock", TrappedChest),
        ("CalibratedSculkSensorBlock", Calibrated), ("SculkSensorBlock", Sculk), ("LightningRodBlock", Rod), ("RedstoneLampBlock", Lamp),
        ("CopperBulbBlock", Bulb), ("DropperBlock", Dropper), ("DispenserBlock", Dispenser), ("CrafterBlock", Crafter), ("HopperBlock", Hopper),
        ("PistonBaseBlock", Piston), ("PistonHeadBlock", PistonHead), ("MovingPistonBlock", Moving), ("DoorBlock", Door), ("TrapDoorBlock", Trapdoor),
        ("FenceGateBlock", Gate), ("TntBlock", Tnt), ("NoteBlock", Note), ("BellBlock", Bell), ("ShelfBlock", Shelf), ("BigDripleafBlock", BigDripleaf),
        ("ChestBlock", Chest), ("BarrelBlock", Barrel), ("ShulkerBoxBlock", Shulker), ("EnderChestBlock", EnderChest), ("AbstractFurnaceBlock", Furnace),
        ("CampfireBlock", Campfire), ("ChiseledBookShelfBlock", Books), ("SignBlock", Sign), ("CraftingTableBlock", CraftingTable),
        ("StonecutterBlock", Stonecutter), ("AnvilBlock", Anvil), ("AbstractBedBlock", Bed), ("CakeBlock", Cake), ("CandleCakeBlock", CandleCake),
        ("CandleBlock", Candle), ("ComposterBlock", Composter), ("AbstractCauldronBlock", Cauldron), ("FlowerPotBlock", Pot),
        ("CopperGolemStatueBlock", Statue), ("RedStoneOreBlock", RedstoneOre), ("LeavesBlock", Leaves), ("ConcretePowderBlock", ConcretePowder),
        ("FallingBlock", Falling), ("BaseFireBlock", Fire), ("SpongeBlock", Sponge), ("FarmlandBlock", Farmland),
        ("PitcherCropBlock", Pitcher), ("IeHempBlock", IeHemp), ("IePostBlock", IePost), ("IeCatwalkStairsBlock", IeCatwalkStairs), ("IeCatwalkBlock", IeCatwalk), ("IeStructuralArmBlock", IeSlope), ("CropBlock", Crop), ("StemBlock", Stem), ("SugarCaneBlock", Cane), ("CactusBlock", Cactus),
        ("BambooSaplingBlock", BambooSapling), ("BambooStalkBlock", Bamboo), ("KelpBlock", Kelp), ("CaveVinesBlock", CaveVines),
        ("CaveVinesPlantBlock", CaveVinesBody), ("VineBlock", Vine), ("SpreadingSnowyBlock", Grass), ("MangrovePropaguleBlock", Propagule),
        ("SaplingBlock", Sapling), ("CocoaBlock", Cocoa), ("SweetBerryBushBlock", Berry), ("MushroomBlock", Mushroom), ("ChorusFlowerBlock", Chorus),
        ("BuddingAmethystBlock", Budding), ("EyeblossomBlock", Eyeblossom), ("SnowLayerBlock", Snow), ("IceBlock", Ice), ("TurtleEggBlock", TurtleEgg),
        ("PointedDripstoneBlock", Dripstone), ("GlowLichenBlock", Lichen), ("BeehiveBlock", Beehive), ("PumpkinBlock", Pumpkin),
        ("WeatheringCopperFullBlock", Copper), ("BranchBlock", Branch),
        
        ("IeMultiblockPartBlock", IeMultiblock), ("ModBlock", Mod),
    ];
    reg()
        .blocks
        .iter()
        .map(|b| {
            if crate::tech::tk_named(&b.name) != crate::tech::Tk::None {
                return Tech;
            }
            if let Some(k) = b.class.split('>').find_map(|c| table.iter().find(|t| t.0 == c)) {
                return k.1;
            }
            if b.class.contains("Coral") && !b.name.starts_with("dead_") { Coral } else { Plain }
        })
        .collect()
});

/// 是不是 `IceBlock`（含模组加的，例如霜冰）。挖每一格都要问，所以先看 [`kind`]，模组的才查类名。
pub(crate) fn is_ice(id: BlockId) -> bool {
    match kind(id) {
        Kind::Ice => true,
        Kind::Mod => reg().block(id).is("IceBlock"),
        _ => false,
    }
}

#[inline]
pub fn kind(id: BlockId) -> Kind {
    KINDS[reg().state(id).block as usize]
}

/// 箱子、熔炉、告示牌……里存的东西。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockEntity {
    pub items: Vec<Slot>,
    /// 熔炉：剩余燃烧、这份燃料总共、烧了多久、要多久。漏斗：冷却。比较器：输出。营火：四格各烤了多久（总时长在 total）。
    /// 合成器：停用的格子（按位）。书架：最后动的那格 + 1。架子：东西贴着底边摆是 1（`align_items_to_bottom`）。鸡笼：饱几分、血 ×2；还有多久饿、掉血、下蛋（total）。
    pub data: [u16; 4],
    pub total: [u16; 4],
    pub sign: Option<Box<Sign>>,
    /// 起过名的箱子、熔炉……（Stack::title）。
    pub title: crate::item::Name,
    /// 有几个人开着。
    pub viewers: u8,
    /// 头一次有人打开时编的号，0 = 还没编；认得出后来那一格是不是换了一个（[`Level::serial`]）。不存、不发，拷贝到别处的归零。
    pub serial: u32,
    /// 科技方块：电、各自的字段（tech::Tech）。
    pub tech: Option<Box<crate::tech::Tech>>,
    /// 模组挂在方块实体上的数据（design.md D7）；方块实体被移除时一起没了。
    pub attachments: crate::attach::Attachments,
    /// 模组方块实体自己的数据（mod-menus design.md D4）。
    pub extra: crate::block_entity::Extra,
    /// 还没装的战利品表和种子（commands-items design.md D10）：第一次打开时才掷。
    pub loot: Option<(String, i64)>,
    /// 熔炉一族：哪条配方（完整 id）烧成了几次，经验还没给（`AbstractFurnaceBlockEntity.recipesUsed`，experience-orbs design.md D7）。不发给客户端。
    pub used: Vec<(String, i32)>,
    /// 蜂箱里的蜜蜂，只在搬走的那份拷贝里有（[`crate::hooks::BlockSnapshot`]）；摆在世界里时记在 `Mobs::hives`。
    pub hive: Option<Box<crate::mob::bee::Hive>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    /// 正面、背面。
    pub text: [[String; 4]; 2],
    pub color: [u8; 2],
    pub glow: [bool; 2],
    pub waxed: bool,
}

impl Default for Sign {
    fn default() -> Self {
        Self { text: Default::default(), color: [15; 2], glow: [false; 2], waxed: false }
    }
}

/// 每种方块有几格。
pub fn slots(k: Kind) -> usize {
    match k {
        Kind::Chest | Kind::TrappedChest | Kind::Barrel | Kind::Shulker => 27,
        Kind::Dispenser | Kind::Dropper | Kind::Crafter => 9,
        Kind::Books => 6,
        Kind::Hopper => 5,
        Kind::Campfire => 4,
        Kind::Furnace | Kind::Shelf => 3,
        _ => 0,
    }
}

/// 这个方块（不只看种类）有几格：沉浸工程的多方块按机器算。
pub fn slot_count(id: BlockId) -> usize {
    match kind(id) {
        Kind::IeMultiblock => crate::tech::machine::mb_slots(id),
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Desk => crate::tech::workbench::slots(),
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::BpShelf => crate::tech::bpshelf::SLOTS,
        Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Crate { .. }) => crate::tech::crates::SLOTS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Charger => 1,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Seismic && !crate::place::on(id, "slave") => 1,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Toolbox => crate::tech::toolbox::SLOTS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::CraftTable => crate::tech::craftingtable::SLOTS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Sorter => crate::tech::sorter::FILTERS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Batcher => crate::tech::batcher::SLOTS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::LogicUnit => crate::tech::logic::UNIT_SLOTS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::CircuitTable => crate::tech::logic::TABLE_SLOTS,
        Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Cloche && !crate::place::on(id, "multiblockslave") => crate::tech::cloche::SLOTS,
        Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Conveyor(_)) => 1,
        Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Mek(_)) => crate::tech::mek::kind(id).map_or(0, crate::tech::mek::slots),
        // 模组方块按方块实体类型（mod-item-blockentity design.md D4）
        k if may_have_type(k) => crate::block_entity::slots_of(id),
        k => slots(k),
    }
}

/// 可能属于模组登记的方块实体类型的：模组方块，和引擎自己没有方块实体的原版方块（模组能给它们挂上，
/// vanilla-extra-banners design.md D1）。
fn may_have_type(k: Kind) -> bool {
    matches!(k, Kind::Mod | Kind::Plain)
}

/// 有东西要存 / 每刻要动的方块。
pub(crate) fn has_entity(k: Kind) -> bool {
    slots(k) > 0 || matches!(k, Kind::Sign | Kind::Comparator | Kind::Daylight | Kind::Tech)
}

/// 这个方块状态带不带方块实体：[`has_entity`] 按类判断，别的再查方块实体类型表（mod-item-blockentity design.md D4）。
pub fn has_entity_at(id: BlockId) -> bool {
    let k = kind(id);
    has_entity(k) || may_have_type(k) && crate::block_entity::of_state(id).is_some()
}

fn ticks(k: Kind) -> bool {
    matches!(k, Kind::Furnace | Kind::Hopper | Kind::Campfire | Kind::Daylight | Kind::Tech | Kind::IeMultiblock)
}

/// 这个方块状态的方块实体每刻要不要动：[`ticks`] 按类判断，模组方块看类型有没有每刻回调（mod-menus design.md D5）。
fn ticks_at(k: Kind, id: BlockId) -> bool {
    ticks(k) || k == Kind::Mod && crate::block_entity::ticker_of(id).is_some()
}

fn fresh(id: BlockId) -> BlockEntity {
    let k = kind(id);
    // 多方块的格子由 mb_prepare 在主方块上开
    let n = if k == Kind::IeMultiblock { 0 } else { slot_count(id) };
    let extra = if may_have_type(k) { crate::block_entity::fresh_extra(id) } else { Default::default() };
    BlockEntity { items: vec![None; n], extra, ..Default::default() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Falling {
    /// 底面中心。
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    pub id: BlockId,
    pub time: u32,
    /// 一共掉了多远。
    pub fall: f64,
    /// 见 [`crate::object`]，新建时写 0。
    pub key: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tnt {
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    pub fuse: i32,
    /// 沉浸工程的火药桶（GunpowderBarrelEntity）：画成桶，炸法是 DirectionalMiningExplosion。
    pub barrel: bool,
    /// 见 [`crate::object`]，新建时写 0。
    pub key: u32,
    /// 哪个玩家点的（实体编号，0 = 不是人点的；`PrimedTnt.getOwner`）。不存档。
    pub by: u32,
}

#[derive(Clone, Copy)]
enum BlockXp {
    None,
    Spawner,
    Ore(i32, i32),
    Mod,
}

// 同一方块的各状态共用经验范围。只缓存注册表的固定信息，模组覆盖和事件仍逐次判断。
static BLOCK_XP: LazyLock<Vec<BlockXp>> = LazyLock::new(|| {
    reg().blocks.iter().zip(KINDS.iter()).map(|(b, k)| match b.name {
        "spawner" => BlockXp::Spawner,
        name => match ore_xp(name) {
            Some((lo, hi)) => BlockXp::Ore(lo, hi),
            None if *k == Kind::Mod => BlockXp::Mod,
            None => BlockXp::None,
        },
    }).collect()
});

/// 26.3 `Blocks` 里 `DropExperienceBlock`、`RedStoneOreBlock` 和幽匿那几种的 `xpRange`，两头都算。
fn ore_xp(name: &str) -> Option<(i32, i32)> {
    Some(match name {
        "coal_ore" | "deepslate_coal_ore" => (0, 2),
        "nether_gold_ore" => (0, 1),
        "lapis_ore" | "deepslate_lapis_ore" | "nether_quartz_ore" => (2, 5),
        "diamond_ore" | "deepslate_diamond_ore" | "emerald_ore" | "deepslate_emerald_ore" => (3, 7),
        "redstone_ore" | "deepslate_redstone_ore" => (1, 5),
        "sculk" => (1, 1),
        "sculk_catalyst" | "sculk_sensor" | "calibrated_sculk_sensor" | "sculk_shrieker" => (5, 5),
        _ => return None,
    })
}

/// 落沙和 TNT 在空中每刻剩多少速度。
const DRAG: f64 = 0.98;

/// 实体的简单移动，碰箱是 0.98 见方，撞到的那个方向速度清零。返回落地了没有。
fn fall_move(w: &impl Blocks, border: &Bounds, pos: &mut DVec3, vel: &mut DVec3) -> bool {
    let bb = Aabb::at_feet(*pos, 0.98, 0.98);
    let mut boxes = Vec::new();
    let reach = bb.expand_towards(*vel);
    collect(w, &reach, Ctx::default(), &mut boxes);
    border.walls(*pos, &reach, &mut boxes);
    let m = collide_with_shapes(*vel, &bb, &boxes);
    let ground = m.y != vel.y && vel.y < 0.0;
    for a in 0..3 {
        if m[a] != vel[a] {
            vel[a] = 0.0;
        }
    }
    *pos += m;
    ground
}

/// 所在的列加载了没有，没加载的原地等着。
pub(crate) fn here(w: &impl Blocks, pos: DVec3) -> bool {
    w.column_loaded(pos.x.floor() as i32, pos.z.floor() as i32)
}

impl Falling {
    /// 掉一步，还没算空气阻力。返回落地了没有。
    fn fly(&mut self, w: &impl Blocks, border: &Bounds) -> bool {
        self.vel.y -= 0.04;
        fall_move(w, border, &mut self.pos, &mut self.vel)
    }

    /// 副本自己走一刻（openspec 变更 net-entity-pace）。落地以后变成什么由服务端说。
    pub fn replay(&mut self, w: &impl Blocks, border: &Bounds) {
        self.old = self.pos;
        if here(w, self.pos) {
            self.fly(w, border);
            self.vel *= DRAG;
        }
    }
}

impl Tnt {
    /// 掉一步，引线短一刻。
    fn fly(&mut self, w: &impl Blocks, border: &Bounds) {
        self.vel.y -= 0.04;
        let ground = fall_move(w, border, &mut self.pos, &mut self.vel);
        self.vel *= DRAG;
        if ground {
            self.vel *= DVec3::new(0.7, -0.5, 0.7);
        }
        self.fuse -= 1;
    }

    /// 副本自己走一刻。炸不炸由服务端说。
    pub fn replay(&mut self, w: &impl Blocks, border: &Bounds) {
        self.old = self.pos;
        if here(w, self.pos) {
            self.fly(w, border);
        }
    }
}

/// 正在被活塞推的一格（原版 PistonMovingBlockEntity）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    pub id: BlockId,
    /// 移动方向。
    pub dir: usize,
    /// 推出去（false = 缩回来）。
    pub extending: bool,
    /// 活塞自己的头 / 底座，不是被推的方块。
    pub source: bool,
    pub progress: f32,
    pub old: f32,
    /// 第几个开始动的：同一刻里先动的先算。
    pub born: u64,
    /// 上一次走是哪一刻。
    pub ticked: u64,
}

impl Moving {
    /// 现在画在离目的地多远的地方。
    pub fn offset(&self, pt: f32) -> DVec3 {
        let p = self.old + (self.progress - self.old) * pt;
        // 缩回的底座不动，动的是头
        vec(self.dir).as_dvec3() * (p as f64 - 1.0)
    }
}

/// 会踩压力板、被活塞推的东西。
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// 实体编号（玩家的见 `mob::player_id`）。
    pub id: u32,
    pub bbox: Aabb,
    /// 眼睛离脚底多高。
    pub eye: f64,
    pub living: bool,
    pub shift: bool,
    pub on_ground: bool,
    /// 哪种生物；玩家是 None。
    pub kind: Option<crate::mob::Kind>,
    /// 发射器能往哪几格穿：空着，而且他肯（`canUseSlot`、`canDispenserEquipIntoSlot`）。第几位是 [`crate::armor::SLOTS`] 里第几格。
    pub free: u8,
}

impl Body {
    pub fn is_player(&self) -> bool {
        crate::mob::is_player(self.id)
    }
}

/// 地上的掉落物（漏斗吸、烧掉、压力板）。
#[derive(Clone, Debug)]
pub struct Loose {
    pub pos: DVec3,
    pub stack: Slot,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// 碎了：声音和碎屑。
    Broke { pos: IVec3, id: BlockId },
    /// 给经验，拆成一个个球（[`Level::award`]）。
    Xp { pos: DVec3, amount: i32 },
    /// 一个球，不拆（[`Level::spawn_orb`]）。
    Orb { pos: DVec3, value: i32 },
    /// 掉东西（随机弹一下）。
    Pop { pos: IVec3, stack: Stack },
    /// 扔出去（投掷器……）。
    Throw { pos: DVec3, vel: DVec3, stack: Stack },
    Sound { pos: DVec3, name: String, volume: f32, pitch: f32 },
    /// 动物的声音。
    Cry { pos: DVec3, name: &'static str, volume: f32, pitch: f32 },
    /// 物品的碎渣（蛋摔碎）。
    Bits { id: BlockId, pos: DVec3, count: u32 },
    /// 放下的声音（下落方块落地、脚手架……）。
    Placed { pos: IVec3, id: BlockId },
    /// 粒子：(种类, 中心, 散开多大, 几个)。
    Puff { kind: &'static str, pos: DVec3, spread: DVec3, count: u32 },
    /// 处理器的命令、生物身上的效果放的粒子（mod-effects-particles design.md D9）。
    Particles(crate::particle::ParticleCmd),
    /// 地震勘测仪开了一枪（烟一圈；离得近的玩家晃一下）。dist = 玩家离多远。
    Survey { pos: IVec3, dist: f32 },
    /// 活塞推到了第几个 Body。
    Push { body: usize, delta: DVec3, launch: Option<usize> },
    /// seen = 各个玩家有多少露在爆炸面前（0..1），次序和 `Level::bodies` 开头的玩家一样。
    /// by = 哪个玩家弄炸的（实体编号，0 = 不是人弄的，或者不知道）。
    /// own = 有实体弄炸它（TNT、苦力怕、人）；没有的，举着盾牌也挡不住。
    Explode { pos: DVec3, power: f32, seen: Vec<f32>, loud: f32, by: u32, own: bool },
    /// 火药桶的定向采矿爆炸（DirectionalMiningExplosion）：intensity = 冲击波 / 8，伤害、击退照它的 damageEntities。
    Mine { pos: DVec3, intensity: f32 },
    /// 铁砧砸到了第几个 Body（只算玩家）。
    Squash { body: usize, damage: f32 },
    /// 闪电劈到了第几个 Body。
    Zap { body: usize },
    /// 倒下的树砸到了第几个 Body。
    Crush { body: usize, damage: f32 },
    /// 树砸到地上：枝干、树叶各在哪（方块中心）。
    Crash { wood: Vec<(DVec3, BlockId)>, leaves: Vec<(DVec3, BlockId)> },
    /// 箱子、潜影盒的盖子该开还是该关。
    Lid { pos: IVec3, open: bool },
    /// 钟敲响了，往 dir 摆。
    Ring { pos: IVec3, dir: usize },
    /// 烟花火箭屁股后面的火花。
    Trail { pos: DVec3, vel: DVec3 },
    /// 烟花炸开，带着它的配方。
    Firework { pos: DVec3, vel: DVec3, firework: crate::item::FireworkRef },
    /// 掏了蜂巢，又没有烟熏着。
    Rouse { pos: IVec3 },
    /// 物品栏上面的一行字（语言文件里的键；参数以 @ 开头的也是键）。
    Note { key: &'static str, args: Vec<String> },
    /// 烟花炸到了第几个 Body；`at` 是烟花在哪炸的。
    Burst { body: usize, damage: f32, at: DVec3 },
    /// 冲走这一块里的掉落物（家具模组的马桶）。
    Swallow { min: DVec3, max: DVec3 },
    /// 末影人传送走了（`levelEvent(2018)`）：从哪一格到哪一格撒一路粒子。
    TeleportTrail { from: IVec3, to: IVec3 },
    /// 对一个玩家做的事（[`Level::touch`]）。
    Touch(crate::thrown::Touched),
    /// 风爆推人，不伤人（[`crate::wind`]）；`seen` 和 `Level::bodies` 一样排，`by` 自己不推。
    WindBurst { pos: DVec3, power: f32, seen: Vec<f32>, by: u32 },
    /// 发给附近的客户端（`Level.levelEvent`）；编号见 `LevelEventHandler`。
    LevelEvent { event: u32, pos: IVec3, data: u32 },
    /// 喷溅的药水碎了（[`Level::splash`]）：效果按离多远打折；direct = 正砸在哪个实体身上。
    Splash { pos: DVec3, color: u32, effects: Vec<crate::thrown::SplashEffect>, direct: Option<u32> },
    /// 焚油烟囱烧到了第几个 Body（点着 15 刻 + 伤害）。
    Flare { body: usize, damage: f32 },
    /// 别的方块伤到了第几个 Body（聚变反应堆里面、激光……）。
    Harm { body: usize, cause: crate::vitals::Cause, damage: f32 },
    /// 事件处理器交出的命令：玩家命令（持有玩家数据的一方执行），或者 `Mobs` 里交出的方块命令（交给 `Edits::run`）。
    Cmd(crate::hooks::Cmd),
    /// 玩家死的那一刻物品栏里的一叠东西撒出去（`Inventory.dropAll` → `Player.drop(stack, true, false)`）：
    /// 从 `pos`（死的那一刻玩家眼睛下 0.3 处）往随机水平方向扔出（速度 0～0.5，竖直 0.2），40 刻后才能捡。
    /// 位置在死的时候就定下来：处理这个事件时玩家可能已经重生了。
    Scatter { pos: DVec3, stack: Stack },
    /// 处理器交出的挥手命令（`Cmd::Swing`，mod-interaction-events design.md D10）：持有玩家的一方让那只手的挥手动画从头开始。
    /// `ticks`：挥多久，平常 6（`swing` 命令能改）。
    Swing { offhand: bool, ticks: u32 },
    /// `playsound` 放的声音，写明了归哪一类（[`SOUND_SOURCES`] 里第几个）。
    Play { pos: DVec3, name: String, volume: f32, pitch: f32, source: u8 },
    /// `stopsound`：停掉这一类的、这个名字的（完整 id）；没写的不限。
    StopSound { source: Option<u8>, name: Option<String> },
    /// 发射器给玩家或生物 `who`（实体编号）穿上的一件，穿在 [`crate::armor::SLOTS`] 第几格；`at` = 发射器前面那一格。
    Equip { who: u32, slot: usize, stack: Stack, at: IVec3 },
}

/// 计划刻的排刻方块（[`Tick::owner`]）：原版方块和老模块排的（不记是哪个方块）。
pub const TICK_VANILLA: u16 = u16::MAX;
/// 计划刻的排刻方块：从不记排刻方块的旧存档读进来的方块计划刻，不知道是谁排的，到点时是模组方块就调。
pub const TICK_UNKNOWN: u16 = u16::MAX - 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tick {
    pub at: u64,
    pub prio: i8,
    pub seq: u64,
    pub pos: IVec3,
    pub fluid: bool,
    /// 排刻的方块（下标，26.3 `ScheduledTick.type`）：到点时这一格不是这个方块就不调；或者 [`TICK_VANILLA`]、[`TICK_UNKNOWN`]。
    pub owner: u16,
}

impl Ord for Tick {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        (self.at, self.prio, self.seq).cmp(&(o.at, o.prio, o.seq))
    }
}

impl PartialOrd for Tick {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

pub struct Level {
    /// 登记了的附魔；持有命令引擎的一方每刻放进来。
    pub enchantments: Arc<crate::enchantment::Enchantments>,
    /// 实体标签，和附魔一起放进来。
    pub entity_tags: crate::commands::EntityTags,
    /// 游戏刻。
    pub time: u64,
    /// 一天里的时刻 0..24000。
    pub day: f64,
    rng: u64,
    pub(crate) seq: u64,
    /// 上一个发出去的方块实体编号（[`Level::serial`]）。
    last_serial: u32,
    heap: BinaryHeap<Reverse<Tick>>,
    /// 排着的计划刻（位置, 流体, 排刻方块）：同一格同一个排刻方块只排一个（26.3 `LevelTicks` 按位置和 type 去重）。
    pending: Set<(IVec3, bool, u16)>,
    /// `pending` 里排刻方块是 [`TICK_UNKNOWN`] 的有几个（没有时排刻不用多查一次）。
    unknown_ticks: usize,
    /// 到点了但那一列没加载的。
    asleep: Vec<Tick>,
    /// 出口还没加载的流体。按邻列归组，加载时按固定顺序唤醒，等待期间不反复算水流。
    pub(crate) fluid_edges: std::collections::BTreeMap<(i32, i32), std::collections::BTreeSet<[i32; 3]>>,
    pub entities: Map<IVec3, BlockEntity>,
    /// 地形自带、首次取用时才建数据的方块。存盘前列可能已经卸载，记住当时的方块状态。
    pub generated_entities: Map<IVec3, BlockId>,
    pub(crate) tickers: Set<IVec3>,
    /// 通用机械多方块：每格属于哪个主方块（multi.rs；不存档，读档后主方块重新成形）。
    pub mek_parts: std::collections::HashMap<IVec3, IVec3>,
    pub(crate) sensors: Set<IVec3>,
    pub(crate) rods: Set<IVec3>,
    pub weather: crate::weather::Weather,
    pub bolts: Vec<crate::weather::Bolt>,
    /// 区块加载器强制加载的区块：主方块 → [x0, x1) × [z0, z1)。
    pub forced: HashMap<IVec3, [i32; 4]>,
    /// `/forceload` 强制加载的区块；里面随机刻、降水、生物也照常走（区块加载器的不走）。
    pub forceloads: std::collections::BTreeSet<(i32, i32)>,
    /// 世界边界。
    pub border: crate::border::Border,
    /// 无线电塔登记表（WirelessRedstoneHandler）：发射点 → 主方块。不存档，塔走刻时自己登记。
    pub radios: HashMap<IVec3, IVec3>,
    /// 这一刻传送带带过的实体。不存档。
    pub(crate) conveyed: crate::tech::conveyor::Handled,
    /// 哪些格子换成画别的方块了（穿墙接线器的中间那格）；`None` = 照自己的画。画面一侧收区块变化之前取走。
    pub cover_changes: Map<IVec3, Option<BlockId>>,
    pub ender: Vec<Slot>,
    pub maps: Vec<crate::map::Map>,
    /// 探险地图指过的结构：(结构 id, 起点区块)（26.3 `StructureStart.references`，最多 1）。
    pub claimed_structures: std::collections::BTreeSet<(String, (i32, i32))>,
    pub moving: Map<IVec3, Moving>,
    pub falling: Vec<Falling>,
    pub tnt: Vec<Tnt>,
    pub rockets: Vec<crate::firework::Rocket>,
    /// 扔出去的酒瓶、燃烧瓶。
    pub thrown: Vec<crate::thrown::Thrown>,
    /// 滞留药水留下的云。
    pub clouds: Vec<crate::cloud::Cloud>,
    /// 经验球。
    pub orbs: Vec<crate::orb::Orb>,
    /// 这一刻谁碰了哪个球，告诉客户端用（声音、飞向玩家的那一下）；下一刻开头清空。
    pub orb_takes: Vec<crate::orb::Take>,
    /// 这一刻通了电的刀片刺网那一片（insertEnergy 的范围；客户端拿去电身子碰到的活物，用完清空）。
    pub razor_shocks: Vec<crate::collide::Aabb>,
    /// 这一刻吸东西的电磁铁（客户端拿去拉掉落物，用完清空）。
    pub magnets: Vec<crate::tech::magnet::Magnet>,
    /// 多方块机器上次的比较器读数（主方块 → 各口，ComparatorManager.lastValue；不存档）。
    pub(crate) mb_cmp: Map<IVec3, Vec<u8>>,
    pub frames: Vec<crate::things::Frame>,
    pub stands: Vec<crate::things::Stand>,
    /// 正在倒的树，由登记了 [`crate::hooks::TreeRules`] 的模组加、推进。
    pub timber: Vec<crate::timber::Timber>,
    pub next_timber: u32,
    /// 刚断掉的枝干；没有模组管树时不记。
    pub cut: Vec<IVec3>,
    /// 树苗长成的树从哪读（打开世界时换成有 jar 的；不存档）。
    pub plants: std::sync::Arc<world::vanilla::Plants>,
    /// 展示框、落沙这些的编号（同步给玩家用）。
    pub objects: crate::object::Keys,
    /// 漏斗碰到的、还没装的战利品箱；拆掉了的（位置、表、种子）。下一刻由命令引擎掷（commands-items design.md D10）。
    pub(crate) loot_wanted: Vec<IVec3>,
    pub(crate) loot_spill: Vec<(IVec3, (String, i64))>,
    /// 玩家做了什么，等命令引擎拿去看进度的条件（advancements design.md D1）。
    pub notes: crate::commands::Notes,
    pub events: Vec<Event>,
    /// 玩家在前、动物在后。
    pub bodies: Vec<Body>,
    /// 死亡动画结束后仍在线的非旁观玩家。没有碰撞体，经验球仍能看见。
    pub dead_orb_targets: Vec<crate::orb::Near>,
    /// [`Edits::bodies`] 用的，留着地方不用每刻重新要。
    body_cells: Vec<(IVec3, usize)>,
    pub loose: Vec<Loose>,
    /// 排着的邻居更新。
    pub(crate) updates: crate::updates::Updates,
    /// 排着的方块事件（活塞），这一刻的计划刻、随机刻以后做。
    pub(crate) block_events: VecDeque<crate::updates::BlockEvent>,
    /// 正在做计划刻到方块事件这一段（`ServerLevel.isHandlingTick`）。
    pub(crate) handling: bool,
    /// 最近 60 刻里灭过的红石火把。
    pub(crate) toggles: Vec<(IVec3, u64)>,
    pub(crate) wires_off: bool,
    /// 沉浸工程的电线（全世界一张）。
    pub wirenet: crate::tech::wire::Net,
    /// 沉浸工程的矿脉，和已经试过放矿脉的区块。
    pub veins: Vec<crate::tech::mineral::Vein>,
    pub vein_chunks: Set<(i32, i32)>,
    /// 世界种子（沉浸原油的油藏噪声用）。
    pub seed: u64,
    /// 是不是超平坦（`ServerLevel.isFlat`）：主世界的生成器是 `minecraft:flat`。画面用，不存档，开世界时照地形设。
    pub flat: bool,
    /// 沉浸原油的地下油藏，和已经扫过的区块（tech::reservoir）。
    pub reservoirs: Vec<crate::tech::reservoir::Reservoir>,
    pub res_chunks: Set<(i32, i32)>,
    pub(crate) res_noise: std::sync::OnceLock<crate::tech::mineral::Simplex>,
    /// 模组挂在世界上的数据（design.md D7）。
    pub attachments: crate::attach::Attachments,
    /// 连着服务器的客户端自己的那一份（`Level.isClientSide`）。
    pub client_side: bool,
    /// 扫过了还是没有油藏的列（不存档）。
    pub(crate) res_none: Set<(i32, i32)>,
    /// 液体管道网：从某根管子能送到的接口（indirectConnections，管道一变就清空）。
    pub(crate) pipe_nets: HashMap<IVec3, std::sync::Arc<Vec<crate::tech::pipes::Out>>>,
    /// 探照灯还没放 / 拆完的假光源。不存档。
    pub(crate) flood: crate::tech::lights::FloodPending,
    /// 泵、放液器找液体 / 空位时的进度（不存档）。
    pub(crate) fluid_search: HashMap<IVec3, crate::tech::pipes::Search>,
    /// 通用机械的传输网络（不存档，各段存自己那份）。
    pub mek_nets: crate::tech::mek::net::Nets,
    /// 物流管道往各箱子“在路上”的东西（TransporterManager.flowingStacks）：(编号, 东西, 进哪面)。不存档。
    pub mek_flow: std::collections::HashMap<IVec3, Vec<(u64, crate::item::Stack, usize)>>,
    pub mek_flow_uid: u64,
    /// 存档目录（`ServerLevel.getServer().getWorldPath(LevelResource.ROOT)`），模组在里面放自己的文件；不存档的世界和客户端没有。
    pub save_dir: Option<std::path::PathBuf>,
    /// 不取余的 dayTime（事件上下文的时刻和天数，客户端每刻填）。
    pub clock: i64,
    /// 时刻一刻走多少，停着是 0（`time pause`、`time rate`；命令引擎每刻写）。
    pub clock_rate: f64,
    /// 事件总线（建好以后冻结；默认是空的）。
    pub hooks: std::sync::Arc<crate::hooks::Hooks>,
    /// 方块状态是哪种兴趣点；没有模组登记时是 None（vanilla-extra-villagers design.md D1）。
    pub(crate) poi: Option<std::sync::Arc<crate::mob::poi::States>>,
    /// 上次 [`Self::brief_mobs`] 以后兴趣点变了的格子：位置、原来的、现在的。
    pub(crate) poi_changes: Vec<(IVec3, Option<crate::mob::poi::PoiKey>, Option<crate::mob::poi::PoiKey>)>,
    /// 人附近的蜂巢里有谁（`Mobs::lend_hives` 每刻抄来）；连蜜蜂搬走的、从物品放下来的（`Mobs::take_hives` 拿走）。
    pub(crate) hives: Vec<(IVec3, crate::mob::bee::Hive)>,
    pub(crate) hives_taken: Vec<IVec3>,
    pub(crate) hives_placed: Vec<(IVec3, crate::mob::bee::Hive)>,
    /// 有带 `Brain` 的生物时，记下碰撞箱变了的格子给它们重新找路（`ServerLevel.sendBlockUpdated`）。
    pub(crate) watch_shapes: bool,
    pub(crate) shape_changes: Vec<IVec3>,
    /// 看世界时分给几条线程（openspec 变更 parallel-tick）。None = 都在走刻的这条线程上，结果一样。
    pub threads: Option<crate::sweep::Threads>,
    /// 这一刻开始时每种活着的生物几只（按 `mob::Kind as usize`；客户端每刻用 `take_census` 写）。
    pub census: Vec<u32>,
    /// 处理器用的随机数，和 `rng` 分开（design.md D12；不存档）。
    pub hook_rng: u64,
    /// 处理器交出、还没执行的生物命令（`Cmd::RemoveMob`、`Cmd::AddMob`）：执行命令的地方手里没有 `Mobs`，先放这里，
    /// 由 `Mobs::run_level_cmds` 在下一次生物更新之前取走执行（mod-interaction-events design.md D11）。只在内存里，不存档。
    pub mob_cmds: Vec<crate::hooks::Cmd>,
    /// 对生物做的事（[`Level::touch`]），下一次生物更新之前做（`Mobs::run_effect_cmds`）。
    pub touched: Vec<crate::thrown::Touched>,
    /// 发射器射出去的箭：(从哪, 速度, 哪一支)，在生物下一次更新之前放进去。
    pub(crate) dispensed_arrows: Vec<(DVec3, DVec3, crate::item::Stack)>,
    /// 这一刻被拿走的死了的玩家，和身上的效果；等下一次 `tick_world` 让效果起作用。
    pub removed: Vec<(crate::effect::Removed, Vec<(crate::vitals::Effect, u8)>)>,
    /// 延后执行的命令：(还剩几刻, 命令)，按交出的先后（mod-effects-particles design.md D6）。只在内存里，不存档。
    later: Vec<(i32, crate::hooks::Cmd)>,
    /// 模组要传送玩家、要开菜单（`Cmd::Teleport`、`Cmd::OpenMenu`）：由拿着整局游戏的一方在执行完命令以后取走
    /// （ftb-essentials-mod design.md D2）。不存档。
    pub asks: Vec<crate::hooks::Cmd>,
    /// `Cmd::Edit` 里模组要打开的界面（`BlockCtx::open_menu`、`open_container`），和 `asks` 一起取走。不存档。
    pub open: Option<crate::uses::Menu>,
    /// 游戏规则（`gamerules.rs`，openspec 变更 commands-rules）。
    pub game_rules: crate::gamerules::GameRules,
    pub difficulty: crate::gamerules::Difficulty,
    /// 难度锁上了：界面上不能再改（`/difficulty` 不看它）。
    pub difficulty_locked: bool,
    /// 世界的默认游戏模式（`WorldData.getGameType`）：新来的玩家用它。
    pub default_mode: crate::player::GameMode,
    /// 刻速、冻结、冲刺（不存档）。
    pub tick: crate::tickrate::TickRate,
    /// 不是旁观的玩家各在哪（`Level::brief` 每刻填）；None = 没人填过。火的蔓延半径用。
    pub players: Option<Vec<DVec3>>,
    /// 上一次 [`Self::tick_world`] 各段花了多久（openspec 变更 parallel-tick 1.1）。
    pub laps: profile::Laps,
    /// 整个服务器共用的，跟着正在走的那个世界（level-identity design.md D3）。单独装箱：换世界时只换指针。
    pub shared: Box<Shared>,
    /// 是哪个维度（26.3 `Level.dimension()`）。
    pub dimension: Identifier,
    /// 是哪种维度类型（`Level.dimensionType()`），打开世界时照世界预设的设。
    pub kind: std::sync::Arc<DimensionType>,
}

/// 几个世界共用的一份（26.3 里挂在 `MinecraftServer` 上的）。
#[derive(Default)]
pub struct Shared {
    /// 模组挂在服务器上的数据。
    pub attachments: crate::attach::Attachments,
}

/// 延后的命令最多排这么多条，满了丢掉新的。
const MAX_LATER: usize = 100_000;

/// 新建的世界先当成主世界。
static OVERWORLD: std::sync::OnceLock<std::sync::Arc<DimensionType>> = std::sync::OnceLock::new();

/// 延后执行（mod-effects-particles design.md D6）。
impl Level {
    /// `area` 里有几只 `kind`，`but` 不算；命令里说好要放、还没放出来的也算。
    pub fn mobs_in(&self, kind: crate::mob::Kind, area: &Aabb, but: u32) -> usize {
        let there = self.bodies.iter().filter(|b| b.kind == Some(kind) && b.id != but && b.bbox.intersects(area)).count();
        let cmds = self.events.iter().filter_map(|e| if let Event::Cmd(c) = e { Some(c) } else { None }).chain(&self.mob_cmds);
        there + cmds.filter(|c| matches!(c, crate::hooks::Cmd::AddMob { mob, .. } if mob.0.kind == kind && mob.0.bbox().intersects(area))).count()
    }

    /// 过 `ticks` 刻再执行（`Cmd::After`）。
    pub fn run_later(&mut self, ticks: i32, cmds: Vec<crate::hooks::Cmd>) {
        for c in cmds {
            if self.later.len() >= MAX_LATER {
                return world::log::warn_once(format!("延后执行的命令超过 {MAX_LATER} 条，后面的丢掉了"));
            }
            self.later.push((ticks.max(0), c));
        }
    }

    /// 这一刻到时间的命令，按交出的先后；其余的少一刻。持有 `Level` 的一方每刻在世界走完以后调一次，拿到的马上执行。
    pub fn release_later(&mut self) -> Vec<crate::hooks::Cmd> {
        if self.later.is_empty() {
            return Vec::new();
        }
        let (due, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.later).into_iter().partition(|x| x.0 <= 0);
        rest.iter_mut().for_each(|x| x.0 -= 1);
        self.later = rest;
        due.into_iter().map(|x| x.1).collect()
    }

    /// 玩家重生：排着队的玩家命令丢掉（原模组的闭包拿着旧的实体），世界命令留着。
    pub fn forget_player_cmds(&mut self) {
        fn world_only(c: crate::hooks::Cmd) -> Option<crate::hooks::Cmd> {
            use crate::hooks::Cmd;
            match c {
                Cmd::After { ticks, cmds } => Some(Cmd::After { ticks, cmds: cmds.into_iter().filter_map(world_only).collect() }),
                c => (!c.for_player()).then_some(c),
            }
        }
        self.later = std::mem::take(&mut self.later).into_iter().filter_map(|(n, c)| Some((n, world_only(c)?))).collect();
    }
}

impl Level {
    pub fn new(seed: u64) -> Self {
        Self {
            enchantments: Arc::default(),
            entity_tags: Default::default(),
            time: 0,
            day: 6000.0,
            rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            seq: 0,
            last_serial: 0,
            heap: BinaryHeap::new(),
            pending: Default::default(),
            unknown_ticks: 0,
            asleep: Vec::new(),
            fluid_edges: Default::default(),
            entities: Default::default(),
            generated_entities: Default::default(),
            tickers: Default::default(),
            mek_parts: Default::default(),
            sensors: Default::default(),
            rods: Default::default(),
            weather: Default::default(),
            bolts: Vec::new(),
            forced: HashMap::new(),
            forceloads: Default::default(),
            border: Default::default(),
            radios: HashMap::new(),
            conveyed: Default::default(),
            cover_changes: Default::default(),
            ender: vec![None; 27],
            maps: Vec::new(),
            moving: Default::default(),
            falling: Vec::new(),
            tnt: Vec::new(),
            rockets: Vec::new(),
            thrown: Vec::new(),
            clouds: Vec::new(),
            orbs: Vec::new(),
            orb_takes: Vec::new(),
            razor_shocks: Vec::new(),
            magnets: Vec::new(),
            mb_cmp: Default::default(),
            frames: Vec::new(),
            stands: Vec::new(),
            timber: Vec::new(),
            objects: Default::default(),
            next_timber: 0,
            cut: Vec::new(),
            plants: Default::default(),
            loot_wanted: Vec::new(),
            loot_spill: Vec::new(),
            notes: Default::default(),
            events: Vec::new(),
            bodies: Vec::new(),
            dead_orb_targets: Vec::new(),
            body_cells: Vec::new(),
            loose: Vec::new(),
            updates: Default::default(),
            block_events: VecDeque::new(),
            handling: false,
            toggles: Vec::new(),
            wires_off: false,
            wirenet: Default::default(),
            veins: Vec::new(),
            pipe_nets: HashMap::new(),
            flood: HashMap::new(),
            fluid_search: HashMap::new(),
            mek_nets: Default::default(),
            mek_flow: Default::default(),
            mek_flow_uid: 0,
            vein_chunks: Default::default(),
            claimed_structures: Default::default(),
            seed,
            flat: false,
            reservoirs: Vec::new(),
            res_chunks: Default::default(),
            res_noise: Default::default(),
            attachments: Default::default(),
            client_side: false,
            poi: None,
            poi_changes: Vec::new(),
            hives: Vec::new(),
            hives_taken: Vec::new(),
            hives_placed: Vec::new(),
            watch_shapes: false,
            shape_changes: Vec::new(),
            res_none: Default::default(),
            save_dir: None,
            clock: 6000,
            clock_rate: 1.0,
            hooks: crate::hooks::Hooks::shared_empty(),
            census: Vec::new(),
            threads: None,
            hook_rng: crate::hooks::rng_seed(seed, 0x6A09_E667_F3BC_C909),
            mob_cmds: Vec::new(),
            touched: Vec::new(),
            dispensed_arrows: Vec::new(),
            removed: Vec::new(),
            later: Vec::new(),
            asks: Vec::new(),
            open: None,
            game_rules: Default::default(),
            difficulty: Default::default(),
            difficulty_locked: false,
            default_mode: crate::player::GameMode::Survival,
            tick: Default::default(),
            players: None,
            laps: Default::default(),
            shared: Default::default(),
            dimension: world::dimension::overworld(),
            // 事件里试放方块也临时建一个 Level，不每次新建
            kind: OVERWORLD.get_or_init(|| std::sync::Arc::new(DimensionType::overworld())).clone(),
        }
    }

    /// 轮到 `to` 走：把几个世界共用的那份交给它（openspec 变更 level-set D2）。换走以后自己手里的是旧的。
    pub fn pass_shared(&mut self, to: &mut Level) {
        use std::mem::swap;
        swap(&mut self.shared, &mut to.shared);
        swap(&mut self.time, &mut to.time);
        swap(&mut self.day, &mut to.day);
        swap(&mut self.clock, &mut to.clock);
        swap(&mut self.clock_rate, &mut to.clock_rate);
        swap(&mut self.tick, &mut to.tick);
        swap(&mut self.game_rules, &mut to.game_rules);
        swap(&mut self.difficulty, &mut to.difficulty);
        swap(&mut self.difficulty_locked, &mut to.difficulty_locked);
        swap(&mut self.default_mode, &mut to.default_mode);
        swap(&mut self.maps, &mut to.maps);
        swap(&mut self.ender, &mut to.ender);
        // 监听条件跟着命令引擎走，待结算的进度事件留给原世界的玩家。
        swap(&mut self.notes.on, &mut to.notes.on);
        self.weather.pass_shared(&mut to.weather);
    }

    /// 换上建好的事件总线。
    pub fn set_hooks(&mut self, hooks: std::sync::Arc<crate::hooks::Hooks>) {
        self.poi = hooks.poi_types().and_then(|t| t.states()).cloned();
        self.hooks = hooks;
    }

    /// 时间和天气（事件上下文用）。
    pub fn world_info(&self) -> crate::hooks::World {
        crate::hooks::World { clock: self.clock, rain: self.weather.is_raining(), thunder: self.weather.is_thundering(), time: self.time, dimension: self.dimension }
    }

    /// 事件上下文能读的附件：服务器的、世界的、方块实体的、做这件事的玩家的（design.md D7）。
    pub(crate) fn sources<'a>(&'a self, actor: Option<&'a crate::hooks::Actor<'a>>) -> crate::hooks::Sources<'a> {
        crate::hooks::Sources { server: Some(&self.shared.attachments), level: Some(&self.attachments), player: actor.map(|a| &a.player.attachments), entities: Some(&self.entities), entity: None, mobs: None, client_side: self.client_side }
    }

    /// 触发带着整个世界的事件（`LevelLoad`、`LevelSave`、`LevelUnload`）：`make` 用 `&Level` 建事件，上下文能读世界和方块实体的附件。
    /// 返回交出的命令，由调用方执行（或丢掉）。没有处理器时什么也不做、不分配。
    pub fn fire_world<E: crate::hooks::Event>(&mut self, view: &dyn View, make: impl for<'a> FnOnce(&'a Level) -> E::Of<'a>) -> Vec<crate::hooks::Cmd> {
        if !self.hooks.has::<E>() {
            return Vec::new();
        }
        let hooks = self.hooks.clone();
        let (rng, cmds) = {
            let mut ev = make(self);
            let mut ctx = crate::hooks::Ctx::new(view, self.world_info(), &self.census, self.hook_rng, 1).with_data(self.sources(None));
            hooks.fire::<E>(&mut ev, &mut ctx);
            ctx.finish()
        };
        self.hook_rng = rng;
        cmds
    }

    /// 在 sim 之外（client）触发事件：用 `view` 看世界，世界信息、生物数量、随机数从这里拿。返回交出的命令，由调用方执行
    /// （方块命令交给 `Edits::run`，玩家命令自己执行）。没有处理器时什么也不做、不分配。
    pub fn fire<E: crate::hooks::Event>(&mut self, view: &dyn View, ev: &mut E::Of<'_>) -> Vec<crate::hooks::Cmd> {
        self.fire_near::<E>(view, None, ev)
    }

    /// 同 [`Self::fire`]，处理器还能看世界里的生物（`Ctx::entities`，carryon-logic design.md D1）。
    pub fn fire_near<E: crate::hooks::Event>(&mut self, view: &dyn View, mobs: Option<&crate::mob::Mobs>, ev: &mut E::Of<'_>) -> Vec<crate::hooks::Cmd> {
        if !self.hooks.has::<E>() {
            return Vec::new();
        }
        let data = crate::hooks::Sources { mobs, ..self.sources(E::actor(ev)) };
        let mut ctx = crate::hooks::Ctx::new(view, self.world_info(), &self.census, self.hook_rng, 1).with_data(data);
        self.hooks.fire::<E>(ev, &mut ctx);
        let (rng, cmds) = ctx.finish();
        self.hook_rng = rng;
        cmds
    }

    /// 给 `f` 一个事件上下文（执行模组指令用，mod-config-commands design.md D8），返回它的结果和交出的命令，命令由调用方执行。
    /// `actor` 是 None 时读不到玩家身上的附件，都是默认值。
    pub fn with_ctx<'a, R>(&mut self, view: &dyn View, actor: impl Into<Option<&'a crate::hooks::Actor<'a>>>, f: impl FnOnce(&mut crate::hooks::Ctx) -> R) -> (R, Vec<crate::hooks::Cmd>) {
        let mut ctx = crate::hooks::Ctx::new(view, self.world_info(), &self.census, self.hook_rng, 1).with_data(self.sources(actor.into()));
        let out = f(&mut ctx);
        let (rng, cmds) = ctx.finish();
        self.hook_rng = rng;
        (out, cmds)
    }

    pub fn random(&mut self) -> u32 {
        roll(&mut self.rng)
    }

    /// 随机数现在的状态：走一趟时每列换上自己的（[`crate::place::Edits::sweep`]），走完换回来。
    pub(crate) fn dice(&mut self) -> &mut u64 {
        &mut self.rng
    }

    pub fn float(&mut self) -> f32 {
        roll_float(&mut self.rng)
    }

    /// 0..n。
    pub fn int(&mut self, n: i32) -> i32 {
        roll_int(&mut self.rng, n)
    }

    /// 拿 `weapon` 射一次用掉几个 `ammo`；0 = 不用（无限）。
    pub fn ammo_use(&mut self, weapon: &Stack, ammo: &Stack) -> u16 {
        crate::enchantment_helper::ammo_use(weapon, &self.enchantments, ammo, &mut || roll_float(&mut self.rng), 1)
    }

    /// 掉 `n` 点耐久（`ItemStack.hurtAndBreak`），附魔算进去；用坏了是 None。创造模式的不掉，由调用方管。
    pub fn wear(&mut self, s: Stack, n: u16) -> Slot {
        s.clone().wear(crate::enchantment_helper::durability_change(&s, &self.enchantments, &mut || roll_float(&mut self.rng), n))
    }

    /// 天黑了多少（Level.getSkyDarken）。
    pub fn sky_darken(&self) -> u8 {
        let t = (self.day / 24000.0 - 0.25).rem_euclid(1.0);
        let t = t + ((0.5 - (t * std::f64::consts::PI).cos() / 2.0) - t) / 3.0;
        let b = ((t * std::f64::consts::TAU).cos() * 2.0 + 0.2).clamp(0.0, 1.0);
        (15.0 - self.dim(15.0 - (1.0 - b as f32) * 11.0)) as u8
    }

    pub fn is_night(&self) -> bool {
        self.sky_darken() >= 4
    }

    /// 原版方块和老模块排计划刻（排刻方块记成 [`TICK_VANILLA`]）。
    pub fn schedule(&mut self, pos: IVec3, delay: u64, prio: i8, fluid: bool) {
        self.schedule_by(pos, delay, prio, fluid, TICK_VANILLA);
    }

    /// 排一个计划刻，排刻方块是 `owner`（方块下标，或者 [`TICK_VANILLA`]、[`TICK_UNKNOWN`]）。这一格已经排着同一个排刻方块的
    /// 就不再排（26.3 `LevelTicks.schedule`）。旧存档读进来、不知道是谁排的方块计划刻（[`TICK_UNKNOWN`]）当作和这一格新排的
    /// 方块计划刻是同一个（26.3 存档记的 type 几乎总是这一格自己的方块；design.md D6）。
    pub fn schedule_by(&mut self, pos: IVec3, delay: u64, prio: i8, fluid: bool, owner: u16) {
        self.schedule_at(pos, self.time.saturating_add(delay), prio, fluid, owner);
    }

    /// LevelTicks.copyAreaFrom：保留已经到期的绝对时刻，按原来加入的先后重新编号。
    pub(crate) fn block_ticks_in(&self, lo: IVec3, hi: IVec3) -> Vec<Tick> {
        let mut ticks: Vec<_> = self.heap.iter().map(|t| &t.0).chain(&self.asleep)
            .filter(|t| !t.fluid && t.pos.cmpge(lo).all() && t.pos.cmple(hi).all()).copied().collect();
        ticks.sort_unstable_by_key(|t| t.seq);
        ticks
    }

    pub(crate) fn schedule_at(&mut self, pos: IVec3, at: u64, prio: i8, fluid: bool, owner: u16) {
        if !fluid && owner != TICK_UNKNOWN && self.unknown_ticks > 0 && self.pending.contains(&(pos, false, TICK_UNKNOWN)) {
            return;
        }
        if self.pending.insert((pos, fluid, owner)) {
            self.unknown_ticks += (owner == TICK_UNKNOWN) as usize;
            self.seq += 1;
            self.heap.push(Reverse(Tick { at, prio, seq: self.seq, pos, fluid, owner }));
        }
    }

    /// 这一格有没有原版方块排的计划刻（不是流体的）。
    pub(crate) fn scheduled(&self, pos: IVec3) -> bool {
        self.pending.contains(&(pos, false, TICK_VANILLA))
    }

    /// 从不记排刻方块的旧存档恢复一个计划刻：方块计划刻记成 [`TICK_UNKNOWN`]。
    pub fn schedule_saved(&mut self, pos: IVec3, delay: u64, prio: i8, fluid: bool) {
        self.schedule_by(pos, delay, prio, fluid, if fluid { TICK_VANILLA } else { TICK_UNKNOWN });
    }

    /// 还没到点的（存档用）：(还差几刻, 优先级, 位置, 流体, 排刻方块)。
    pub fn waiting(&self) -> Vec<(u64, i8, IVec3, bool, u16)> {
        let mut v: Vec<Tick> = self.heap.iter().map(|t| t.0).chain(self.asleep.iter().copied()).collect();
        v.sort();
        let mut out: Vec<_> = v.iter().map(|t| (t.at.saturating_sub(self.time), t.prio, t.pos, t.fluid, t.owner)).collect();
        // 存成到期的流体刻，读档后重新检查出口。角落里同一格可能在等两列。
        let edges: std::collections::BTreeSet<_> = self.fluid_edges.values().flatten().copied().collect();
        for p in edges.into_iter().map(IVec3::from) {
            if !self.pending.contains(&(p, true, TICK_VANILLA)) {
                out.push((0, 0, p, true, TICK_VANILLA));
            }
        }
        out
    }

    /// 这一格的方块实体的编号，还没有就编一个；没有方块实体是 0。
    pub fn serial(&mut self, pos: IVec3) -> u32 {
        let Some(b) = self.entities.get_mut(&pos) else { return 0 };
        if b.serial == 0 {
            self.last_serial += 1;
            b.serial = self.last_serial;
        }
        b.serial
    }

    /// 读档放回一个方块实体。
    pub fn restore(&mut self, pos: IVec3, k: Kind, be: BlockEntity) {
        if ticks(k) {
            self.tickers.insert(pos);
        }
        self.entities.insert(pos, be);
    }

    /// 读档：这一格是什么方块，要不要登记（潜声传感器，或者老存档里没有方块实体的漏斗、熔炉）。
    pub fn adopt(&mut self, pos: IVec3, id: BlockId) {
        let k = kind(id);
        if matches!(k, Kind::Sculk | Kind::Calibrated) {
            self.sensors.insert(pos);
        }
        if k == Kind::Rod {
            self.rods.insert(pos);
        }
        // 穿墙接线器的中间那格：网格化时画被穿过的方块
        if k == Kind::Tech
            && let Some(c) = crate::tech::feedthrough::cover(id, self.entities.get(&pos).and_then(|b| b.tech.as_deref()))
        {
            self.cover_changes.insert(pos, Some(c));
        }
        if has_entity_at(id) && !self.entities.contains_key(&pos) {
            self.restore(pos, k, fresh(id));
        } else if ticks(k) && !(k == Kind::IeMultiblock && reg().is(id, "multiblockslave", "true")) {
            self.tickers.insert(pos);
        }
        if k == Kind::Mod && ticks_at(k, id) {
            self.tickers.insert(pos);
        }
    }

    /// 让 `p` 这一格看一眼周围（`Level.neighborChanged`）。
    pub fn mark(&mut self, p: IVec3) {
        self.updates.one(p);
    }

    pub fn sound(&mut self, p: IVec3, name: impl Into<String>, volume: f32, pitch: f32) {
        self.events.push(Event::Sound { pos: p.as_dvec3() + 0.5, name: name.into(), volume, pitch });
    }

    /// 声音的类别（`SoundSource`），次序照原版；客户端音量设置的编号就是它。
    pub const SOUND_SOURCES: [&'static str; 11] = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];

    /// 在 `pos` 放一个声音，`source` 是哪一类（[`Self::SOUND_SOURCES`] 里的名字）。
    pub fn play_sound(&mut self, pos: DVec3, name: &str, source: &str, volume: f32, pitch: f32) {
        let source = Self::SOUND_SOURCES.iter().position(|s| *s == source).unwrap_or(4) as u8;
        self.events.push(Event::Play { pos, name: name.into(), volume, pitch, source });
    }

    /// 照 26.3 `Level.levelEvent`；客户端认得哪些看 `fx.rs`。
    pub fn level_event(&mut self, event: u32, pos: IVec3, data: u32) {
        self.events.push(Event::LevelEvent { event, pos, data });
    }

    /// 正在处理的那个玩家拿走了酿好的 `s`（`CriteriaTriggers.BREWED_POTION`）；不是药水的不算。
    pub fn brewed_potion(&mut self, s: &crate::item::Stack) {
        use crate::commands::{Done, Trigger};
        if crate::alchemy::PotionContents::of(s).is_some() {
            self.notes.add(Trigger::BrewedPotion, || Done { item: Some(s.clone()), ..Done::default() });
        }
    }

    pub fn sound_at(&mut self, pos: DVec3, name: impl Into<String>, volume: f32, pitch: f32) {
        self.events.push(Event::Sound { pos, name: name.into(), volume, pitch });
    }

    pub fn puff(&mut self, kind: &'static str, pos: DVec3, spread: DVec3, count: u32) {
        self.events.push(Event::Puff { kind, pos, spread, count });
    }


    /// 要一直加载的列：区块加载器的和 `/forceload` 的。
    pub fn forced_columns(&self) -> std::collections::HashSet<(i32, i32)> {
        let loaders = self.forced.values().flat_map(|&[x0, x1, z0, z1]| (x0..x1).flat_map(move |x| (z0..z1).map(move |z| (x, z))));
        loaders.chain(self.forceloads.iter().copied()).collect()
    }

    /// 只有一个玩家时走一刻（[`Self::tick_all`]）。
    pub fn tick(&mut self, view: &dyn View, center: IVec3, radius: i32) -> Vec<([i32; 3], BlockId)> {
        self.tick_all(view, &[center], radius)
    }

    /// 走一刻。`centers` = 各个玩家所在的格子（随机刻、降水在它们周围 `radius` 个区块里）。返回这一刻的全部改动。
    pub fn tick_all(&mut self, view: &dyn View, centers: &[IVec3], radius: i32) -> Vec<([i32; 3], BlockId)> {
        self.begin_tick();
        self.tick_world(view, centers, radius)
    }

    /// 一刻的开头：时间加一、天气推进。到点的排期函数在这之后跑（`ServerLevel.tick`、`tickTime`）。
    pub fn begin_tick(&mut self) {
        self.time += 1;
        self.begin_beside();
    }

    /// 主世界以外的世界一刻的开头：时间只由主世界推进（`ServerLevel.tickTime` 的 `tickTime` 参数）。
    pub fn begin_beside(&mut self) {
        self.border.tick();
        self.advance_weather();
    }

    /// [`Self::begin_tick`] 以后余下的。
    pub fn tick_world(&mut self, view: &dyn View, centers: &[IVec3], radius: i32) -> Vec<([i32; 3], BlockId)> {
        self.tick_blocks(view, centers, radius, true)
    }

    /// 同 [`Self::tick_world`]。`awake` 是假的时候，实体和方块实体那一半不走：没人、没有强制加载的世界停下来以后
    /// （`ServerLevel.tick` 的 `emptyTime`），计划刻、随机刻、方块事件照走。
    pub fn tick_blocks(&mut self, view: &dyn View, centers: &[IVec3], radius: i32, awake: bool) -> Vec<([i32; 3], BlockId)> {
        use profile::lap;
        let mut laps = std::mem::take(&mut self.laps);
        laps.clear();
        let mut e = Edits::new(view, self);
        // 次序照 26.3 `ServerLevel.tick`：计划刻、随机刻、方块事件，然后才是实体、方块实体
        e.lv.handling = true;
        lap!(laps, "scheduled ticks", e.run_ticks());
        lap!(laps, "random ticks", e.random_ticks(centers, radius));
        lap!(laps, "precipitation", e.precipitation(centers, radius));
        lap!(laps, "block events", e.run_block_events());
        e.lv.handling = false;
        if awake {
            lap!(laps, "bodies", e.bodies());
            lap!(laps, "lightning", e.tick_bolts());
            lap!(laps, "block entities", e.block_entities());
            lap!(laps, "wires", e.tick_wires());
            lap!(laps, "mek networks", e.tick_mek_nets());
            lap!(laps, "pistons", e.move_pistons());
            lap!(laps, "falling blocks", e.tick_falling());
            lap!(laps, "tnt", e.tick_tnt());
            lap!(laps, "rockets", e.tick_rockets());
            for (who, effects) in std::mem::take(&mut e.lv.removed) {
                e.mob_removed(&who, &effects);
            }
            lap!(laps, "clouds", e.tick_clouds());
            lap!(laps, "orbs", e.tick_orbs());
            lap!(laps, "thrown", e.tick_thrown());
            lap!(laps, "things", e.tick_things());
            if !e.lv.timber.is_empty() {
                let hooks = e.lv.hooks.clone();
                if let Some(t) = hooks.tree_rules() {
                    lap!(laps, "timber", t.tick(&mut e));
                }
            }
        }
        let changes = lap!(laps, "finish", {
            e.flush();
            e.finish()
        });
        self.laps = laps;
        changes
    }
}

impl Blocks for Edits<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.get(IVec3::new(x, y, z))
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.world.loaded(x >> 4, z >> 4)
    }
    fn height(&self) -> LevelHeight {
        self.height
    }
}

impl Edits<'_> {
    /// 0 到 n-1 里随机一个（`RandomSource.nextInt`）。
    pub fn int(&mut self, n: i32) -> i32 {
        self.lv.int(n)
    }

    pub fn float(&mut self) -> f32 {
        self.lv.float()
    }

    pub fn loaded_at(&self, p: IVec3) -> bool {
        self.world.loaded(p.x >> 4, p.z >> 4)
    }

    /// getRawBrightness(pos, 0)。
    pub fn raw_light(&self, p: IVec3) -> u8 {
        let [s, b] = self.world.light(p);
        s.max(b)
    }

    /// getMaxLocalRawBrightness：算上天黑。
    pub fn light(&self, p: IVec3) -> u8 {
        let [s, b] = self.world.light(p);
        s.saturating_sub(self.lv.sky_darken()).max(b)
    }

    pub fn fluid_at(&self, p: IVec3) -> u8 {
        reg().state(self.get(p)).fluid
    }

    pub fn water_at(&self, p: IVec3) -> bool {
        self.fluid_at(p) & fluid::WATER != 0
    }

    /// 方块没了以后那一格剩下什么（含水的留下水）。
    pub fn leftover(&self, id: BlockId) -> BlockId {
        let f = reg().state(id).fluid;
        if f & fluid::WATER != 0 && kind(id) != Kind::Liquid { base("water") } else { AIR }
    }

    pub(crate) fn invalidate_entity(&mut self, p: IVec3, was: BlockId) {
        if kind(was) == Kind::Mod
            && let Some(f) = crate::block_entity::of_state(was).and_then(|t| t.ty.invalidate)
        {
            f(&mut crate::behavior::BlockCtx { e: self }, p, was);
        }
    }

    /// 写进一格之后的全部后果，除了形状更新（Edits::set 里接着做）。返回要不要接着做形状更新：有模组方块参与时由
    /// [`Edits::mod_changed`] 决定（26.3 `Level.setBlock` 在通知邻居之前看这一格还是不是新状态），没有时总是 true。
    pub(crate) fn changed(&mut self, p: IVec3, was: BlockId, id: BlockId) -> bool {
        self.put(p, id);
        let r = reg();
        let (a, b) = (*r.state(was), *r.state(id));
        let same = a.block == b.block;
        let k = kind(id);
        if !same {
            // MultiblockPartBlock.onRemove：多方块少了一格，整台拆回模板方块
            if kind(was) == Kind::IeMultiblock && !self.ie_undo {
                self.ie_undo = true;
                self.ie_disassemble(p, was);
                self.ie_undo = false;
            }
            // 接线的方块没了：线全拆（ConnectorBlockEntityHelper.remove）；变压器、电流表的其余格子一起没（breakDummies）
            if kind(was) == Kind::Tech {
                // FluidPipeBlockEntity.setRemovedIE：管网重算
                if crate::tech::tk(was) == crate::tech::Tk::Pipe {
                    self.lv.pipe_nets.clear();
                }
                // FeedthroughBlock.onRemove：另外两格先还原、线先挪走（在方块实体拆线之前）
                if crate::tech::tk(was) == crate::tech::Tk::Feedthrough && !self.ie_undo {
                    self.ie_undo = true;
                    self.feedthrough_removed(p, was);
                    self.ie_undo = false;
                }
                if crate::tech::connectable(was) {
                    self.ie_removed(p, was);
                }
                if let crate::tech::Tk::Mek(_) = crate::tech::tk(was) {
                    self.mek_removed(p, was);
                }
                if crate::tech::tk(was) == crate::tech::Tk::Floodlight {
                    let ext = self.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or_else(Vec::new, |t| t.ext.clone());
                    self.floodlight_removed(p, &ext);
                }
                if !self.ie_undo {
                    self.ie_undo = true;
                    self.ie_break_dummies(p, was);
                    self.ie_undo = false;
                }
                self.lv.wirenet.touch();
            }
            if kind(was) == Kind::Mod
                && let Some(f) = crate::block_entity::of_state(was).and_then(|t| t.ty.pre_remove)
            {
                f(&mut crate::behavior::BlockCtx { e: self }, p, was);
            }
            self.invalidate_entity(p, was);
            self.lv.generated_entities.remove(&p);
            if let Some(be) = self.lv.entities.remove(&p) {
                self.lv.tickers.remove(&p);
                if let Some(t) = be.loot {
                    // 没打开过的战利品箱：掷出来再撒
                    self.lv.loot_spill.push((p, t));
                }
                // AbstractFurnaceBlockEntity.preRemoveSideEffects；不看规则 block_drops
                for (id, n) in &be.used {
                    if let Some(amount) = self.lv.smelt_xp(id, *n) {
                        self.award(p.as_dvec3() + 0.5, amount);
                    }
                }
                let mut items = be.items;
                match kind(was) {
                    // 工程师工作台：蓝图能做的那些格子只是显示
                    Kind::Tech if crate::tech::tk(was) == crate::tech::Tk::Desk => items.truncate(crate::tech::workbench::INPUTS),
                    // 电路台的产物格只是显示；逻辑单元的板记在掉的方块上
                    Kind::Tech if crate::tech::tk(was) == crate::tech::Tk::CircuitTable => items.truncate(crate::tech::logic::TABLE_OUT),
                    // 工作台的产物格只是显示（getDroppedItems：合成格 + 存的）
                    Kind::Tech if crate::tech::tk(was) == crate::tech::Tk::CraftTable => items.truncate(crate::tech::craftingtable::OUT),
                    Kind::Tech if crate::tech::tk(was) == crate::tech::Tk::LogicUnit => items.clear(),
                    // 分拣器的过滤格、计量分配器的过滤格只是样子
                    Kind::Tech if crate::tech::tk(was) == crate::tech::Tk::Sorter => items.clear(),
                    Kind::Tech if crate::tech::tk(was) == crate::tech::Tk::Batcher => {
                        items.drain(..9.min(items.len()));
                    }
                    _ => {}
                }
                if kind(was) != Kind::Shulker {
                    for s in items.into_iter().flatten() {
                        self.lv.events.push(Event::Pop { pos: p, stack: s });
                    }
                }
            }
            if kind(was) == Kind::Moving && k != Kind::Moving {
                self.lv.moving.remove(&p);
            }
            if has_entity_at(id) {
                self.entity(p);
            }
            // 枝干断了，或者树根底下的地没了：交给管树的模组
            if k != Kind::Branch && (kind(was) == Kind::Branch || r.collision(id).is_empty() && kind(self.get(p + vec(UP))) == Kind::Branch) && self.lv.hooks.tree_rules().is_some() {
                self.lv.cut.push(p);
            }
            if matches!(k, Kind::Sculk | Kind::Calibrated) {
                self.lv.sensors.insert(p);
            }
            if k == Kind::Rod {
                self.lv.rods.insert(p);
            }
            if kind(was) == Kind::IePost && kind(id) != Kind::IePost {
                self.post_removed(p, was);
            }
            if k == Kind::Tech {
                self.lv.wirenet.touch();
            }
            // ScaffoldingBlock.onPlace
            if crate::crumble::is_scaffold(id) {
                self.lv.schedule(p, 1, 0, false);
            }
            self.lv.mark(p);
        }
        // WireCollisions.notifyBlockUpdate
        self.ie_wire_blocked(p, id);
        if b.fluid != 0 {
            self.lv.mark(p);
        }
        self.notify_before(p, was, id);
        // 没带 UPDATE_NEIGHBORS 的改动，邻居里只有靠形状更新起反应的要看
        let loud = self.set_flags & crate::behavior::UPDATE_NEIGHBORS != 0;
        if loud {
            self.lv.updates.around(p);
        } else {
            self.lv.updates.around_soft(p);
        }
        self.notify_after(p, was, id);
        if loud && (a.flags | b.flags) & flag::ANALOG != 0 {
            self.analog_changed(p);
        }
        if crate::behavior::any() || self.lv.hooks.block_calls.has_placed() {
            return self.mod_changed(p, was, id);
        }
        true
    }

    /// Level.updateNeighbourForOutputSignal：旁边（或隔一个实心方块）的比较器重算。
    pub fn analog_changed(&mut self, p: IVec3) {
        for d in HORIZONTAL {
            let n = p + vec(d);
            let id = self.get(n);
            if kind(id) == Kind::Comparator {
                self.lv.mark(n);
            } else if reg().state(id).flag(flag::CONDUCTOR) && kind(self.get(n + vec(d))) == Kind::Comparator {
                self.lv.mark(n + vec(d));
            }
        }
    }

    /// 观察者看着的那格变了。
    pub(crate) fn observe(&mut self, p: IVec3, id: BlockId, d: usize) {
        if kind(id) == Kind::Observer && facing_of(id) == d && !on(id, "powered") {
            self.lv.schedule(p, 2, 0, false);
        }
    }

    /// 取（没有就新建）这一格的方块实体。
    pub fn entity(&mut self, p: IVec3) -> &mut BlockEntity {
        let id = self.get(p);
        if ticks_at(kind(id), id) {
            self.lv.tickers.insert(p);
        }
        if !self.lv.client_side && self.edited(p).is_none() && !self.lv.entities.contains_key(&p) && has_entity_at(id) {
            self.lv.generated_entities.insert(p, id);
        }
        self.lv.entities.entry(p).or_insert_with(|| fresh(id))
    }

    /// 处理完所有受影响的格子。
    pub fn flush(&mut self) {
        loop {
            while let Some(t) = self.lv.updates.next() {
                self.turn(t);
            }
            if self.lv.cut.is_empty() {
                return;
            }
            let (cuts, hooks) = (std::mem::take(&mut self.lv.cut), self.lv.hooks.clone());
            if let Some(t) = hooks.tree_rules() {
                t.cut(self, cuts);
            }
        }
    }

    /// 这个方块现在敲掉会掉什么。
    pub fn drops(&mut self, p: IVec3, id: BlockId, tool: Slot) -> Vec<Stack> {
        let mut title = self.lv.entities.get(&p).map_or_else(Default::default, |b| b.title.clone());
        // 模组方块的名字只在类型写明时抄回物品（mod-menus design.md D6）
        if !title.is_empty() && kind(id) == Kind::Mod && !crate::block_entity::of_state(id).is_some_and(|t| t.ty.copies_name) {
            title = Default::default();
        }
        if kind(id) == Kind::Shulker {
            // 东西装进物品里，方块实体里清空（不然拆的时候又撒一地）；掉下去的蒸笼没走这里，东西直接撒出来
            let items = self.lv.entities.get_mut(&p).map(|b| std::mem::take(&mut b.items)).unwrap_or_default();
            return reg().item_id(id).map(|i| Stack::new(i, 1).with_contents(items).with_title(title)).into_iter().collect();
        }
        if crate::tech::tk(id) == crate::tech::Tk::Feedthrough {
            return self.feedthrough_drops(p, id, tool);
        }
        // MultiblockDropsLootContainer：多方块的一格掉它原来那块方块的东西
        if kind(id) == Kind::Tech
            && let Some(v) = self.ie_drop(p, id)
        {
            return v;
        }
        if kind(id) == Kind::IeMultiblock {
            return match self.ie_original(p, id) {
                Some(o) if o != AIR => self.drops(p, o, tool),
                _ => Vec::new(),
            };
        }
        if let Some(b) = world::branch::of(id) {
            let luck = self.float();
            return crate::timber::drops(id, b, luck).into_iter().collect();
        }
        let near: Vec<BlockId> = (-1..=1).map(|d| self.get(p + IVec3::new(0, d, 0))).collect();
        let radius = self.blast;
        let lv = &mut *self.lv;
        let mut out = rules().drops_exploded(Loot { block: id, tool: tool.clone(), above: &|d| near.get((d + 1) as usize).copied().unwrap_or(AIR), random: &mut || lv.float() as f64 }, radius);
        // 沉浸工程 hemp_from_grass / hemp_from_tall_grass：不用剪刀打草一成掉大麻种子
        if matches!(reg().block(id).name, "short_grass" | "tall_grass") && !tool.as_ref().is_some_and(|s| rules().tag("c:tools/shear").contains(&s.id) || s.name() == "shears") && lv.float() < 0.1 {
            out.extend(Stack::named("seed", 1));
        }
        // 表里的 `copy_components`、`copy_state`：精准采集的蜂巢、蜂箱带着蜜蜂和蜂蜜
        if kind(id) == Kind::Beehive && tool.is_some_and(|t| crate::enchantment::read(&t, crate::enchantment::ENCHANTMENTS).iter().any(|e| e.0 == "minecraft:silk_touch")) {
            let bees = self.lv.hives.iter().find(|h| h.0 == p).map(|h| h.1.clone()).unwrap_or_default().to_tag();
            let honey = Tag::Compound([("honey_level".to_string(), Tag::String(crate::place::num(id, "honey_level").to_string()))].into());
            let more = [("minecraft:bees".to_string(), Some(bees)), ("minecraft:block_state".to_string(), Some(honey))].into();
            out.iter_mut().filter(|s| Some(s.id) == reg().item_id(id)).for_each(|s| crate::components::apply(s, &more));
        }
        if !title.is_empty() {
            out.iter_mut().filter(|s| Some(s.id) == reg().item_id(id)).for_each(|s| s.set_title(title.clone()));
        }
        if may_have_type(kind(id))
            && let Some(t) = crate::block_entity::of_state(id).filter(|t| t.ty.copies_components)
            && let Some(mut full) = crate::block_entity::clone_item(id, self.lv.entities.get(&p))
        {
            if let Some(include) = t.ty.drops_components {
                let kept = crate::components::patch(full.comps()).iter().filter(|(k, _)| include.contains(&k.as_str()));
                full.set_comps(crate::components::Comps::new(kept.map(|(k, v)| (k.clone(), v.clone())).collect()));
            }
            out.iter_mut().filter(|s| s.id == full.id).for_each(|s| *s = Stack { count: s.count, ..full.clone() });
        }
        out
    }

    /// 这一格方块实体自己的数据，抄一份。
    pub(crate) fn extra_at(&self, p: IVec3) -> crate::block_entity::Extra {
        self.lv.entities.get(&p).map(|b| b.extra.clone()).unwrap_or_default()
    }

    /// Level.destroyBlock：碎掉，按需要掉东西。
    pub fn destroy(&mut self, p: IVec3, id: BlockId, tool: Slot, drop: bool) {
        self.destroy_by(p, id, tool, drop, None);
    }

    /// 同 `destroy`；who = 玩家亲手挖的（掉落事件、方块被破坏事件里带上）。
    /// 掉东西时先算出列表、触发掉落事件，再按列表掉；方块改掉以后触发方块被破坏事件。
    pub(crate) fn destroy_by(&mut self, p: IVec3, id: BlockId, tool: Slot, drop: bool, who: Option<&crate::hooks::Actor>) {
        self.drop_by(p, id, tool, drop, who);
        if kind(id) != Kind::Fire {
            self.lv.events.push(Event::Broke { pos: p, id });
        }
        let left = self.leftover(id);
        // 26.3 `Level.destroyBlock`：固定 `setBlock(pos, 流体, 3)`，不继承外面（形状更新里去掉了 UPDATE_NEIGHBORS）的标志位
        let keep = std::mem::replace(&mut self.set_flags, crate::behavior::UPDATE_ALL);
        self.set(p, left);
        self.set_flags = keep;
        self.fire::<crate::hooks::BlockBroken>(&mut crate::hooks::BlockBroken { pos: p, state: id, actor: who });
    }

    /// [`Self::destroy_by`] 里掉东西的那一段（`Block.playerDestroy`）：算掉落、过掉落事件、掉出来，方块不动。
    pub(crate) fn drop_by(&mut self, p: IVec3, id: BlockId, tool: Slot, drop: bool, who: Option<&crate::hooks::Actor>) {
        // 生存模式的玩家挖掉、工具采集不了本来不掉东西的，掉落事件也照样触发（列表为空，mod-events「掉落事件」）
        let survival = who.is_some_and(|w| !w.creative());
        if drop || survival {
            let mut list = if drop { self.drops(p, id, tool.clone()) } else { Vec::new() };
            let mut xp = if drop && !self.lv.client_side { self.block_xp(p, id, &tool) } else { 0 };
            if self.lv.hooks.has::<crate::hooks::BlockDrops>() {
                let mut ev = crate::hooks::BlockDrops { pos: p, state: id, drops: list, xp, actor: who, block_entity: self.extra_at(p) };
                self.fire::<crate::hooks::BlockDrops>(&mut ev);
                (list, xp) = (ev.drops, ev.xp);
            }
            // Block.popResource：规则 `block_drops` 关着时算出来的也不掉
            if self.lv.game_rules.on(Rule::BLOCK_DROPS) {
                for stack in list {
                    self.lv.events.push(Event::Pop { pos: p, stack });
                }
            }
            self.pop_xp(p, xp);
        }
    }

    /// 用 `tool` 拆掉 `p` 的 `id` 给几点经验（26.3 各方块的 `spawnAfterBreak`），`block_experience` 算过了。
    #[inline]
    pub(crate) fn block_xp(&mut self, p: IVec3, id: BlockId, tool: &Slot) -> i32 {
        let n = match BLOCK_XP[reg().state(id).block as usize] {
            BlockXp::None if !crate::behavior::overridden(id, crate::behavior::over::EXP_DROP) => return 0,
            // SpawnerBlock.spawnAfterBreak：直接 popExperience，不过附魔（MC-273642）
            BlockXp::Spawner => return 15 + self.int(15) + self.int(15),
            BlockXp::Ore(lo, hi) => lo + self.int(hi - lo + 1),
            BlockXp::Mod | BlockXp::None => {
                let Some(b) = crate::behavior::of_state(id) else { return 0 };
                b.exp_drop(&mut crate::behavior::BlockCtx { e: self }, id, p, tool)
            }
        };
        match tool {
            Some(s) => {
                let lv = &mut *self.lv;
                let all = lv.enchantments.clone();
                crate::enchantment_helper::block_experience(s, &all, &mut || lv.float(), n)
            }
            _ => n,
        }
    }

    /// `Block.popExperience`：规则 `block_drops` 关着时不给。
    pub(crate) fn pop_xp(&mut self, p: IVec3, amount: i32) {
        if amount > 0 && !self.lv.client_side && self.lv.game_rules.on(Rule::BLOCK_DROPS) {
            self.award(p.as_dvec3() + 0.5, amount);
        }
    }

    pub fn pop(&mut self, p: IVec3, stack: Stack) {
        self.lv.events.push(Event::Pop { pos: p, stack });
    }

    // ---------------- 计划刻 ----------------

    fn run_ticks(&mut self) {
        if !self.lv.fluid_edges.is_empty() {
            let mut ready = Vec::new();
            self.lv.fluid_edges.retain(|&(x, z), sources| {
                if !self.world.loaded(x, z) {
                    return true;
                }
                ready.extend(sources.iter().copied());
                false
            });
            for p in ready {
                self.lv.schedule(p.into(), 0, 0, true);
            }
        }
        if self.lv.time % 20 == 0 && !self.lv.asleep.is_empty() {
            for t in std::mem::take(&mut self.lv.asleep) {
                self.lv.heap.push(Reverse(t));
            }
        }
        for _ in 0..65536 {
            match self.lv.heap.peek() {
                Some(t) if t.0.at <= self.lv.time => {}
                _ => break,
            }
            let t = self.lv.heap.pop().unwrap().0;
            if !self.lv.kind.height.contains(t.pos.y) || !self.loaded_at(t.pos) {
                self.lv.asleep.push(t);
                continue;
            }
            self.lv.pending.remove(&(t.pos, t.fluid, t.owner));
            self.lv.unknown_ticks -= (t.owner == TICK_UNKNOWN) as usize;
            if t.fluid {
                self.tick_fluid(t.pos);
            } else {
                self.block_tick(t.pos, t.owner);
            }
            self.flush();
        }
    }

    // ---------------- 下落的方块 ----------------

    /// FallingBlock.isFree。
    pub(crate) fn falls_through(&self, p: IVec3) -> bool {
        let id = self.get(p);
        id == AIR || matches!(kind(id), Kind::Fire | Kind::Liquid) || reg().state(id).flag(flag::REPLACEABLE)
    }

    /// 掉得下去就变成实体。
    pub(crate) fn start_falling(&mut self, p: IVec3) {
        if p.y <= self.height.min_y() || !self.falls_through(p + vec(DOWN)) {
            return;
        }
        self.fall(p, self.get(p));
    }

    /// FallingBlockEntity.fall：这一格的方块变成下落的 `id`。
    pub(crate) fn fall(&mut self, p: IVec3, id: BlockId) {
        let left = self.leftover(id);
        self.set(p, left);
        let pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        self.lv.falling.push(Falling { pos, old: pos, vel: DVec3::ZERO, id: withb(id, "waterlogged", false), time: 0, fall: 0.0, key: 0 });
    }

    fn tick_falling(&mut self) {
        if self.lv.falling.is_empty() {
            return;
        }
        for mut f in std::mem::take(&mut self.lv.falling) {
            let cell = f.pos.floor().as_ivec3();
            f.old = f.pos;
            if !self.loaded_at(cell) {
                self.lv.falling.push(f);
                continue;
            }
            f.time += 1;
            let ground = f.fly(&*self, &self.lv.border.bounds());
            f.fall += (f.old.y - f.pos.y).max(0.0);
            let cell = (f.pos + DVec3::new(0.0, 1e-4, 0.0)).floor().as_ivec3();
            let powder = kind(f.id) == Kind::ConcretePowder;
            let wet = powder && self.water_at(cell);
            if ground || wet {
                let here = self.get(cell);
                // FallingBlockEntity.causeFallDamage：铁砧每格 2 点，最多 40；自己也可能变旧
                let n = (f.fall - 1.0).ceil();
                if ground && kind(f.id) == Kind::Anvil && n > 0.0 {
                    let bb = Aabb::at_feet(f.pos, 0.98, 0.98);
                    for (body, b) in self.lv.bodies.iter().enumerate() {
                        if b.is_player() && b.living && b.bbox.intersects(&bb) {
                            self.lv.events.push(Event::Squash { body, damage: (n as f32 * 2.0).min(40.0) });
                        }
                    }
                    if self.float() < 0.05 + n as f32 * 0.05 {
                        let next = match reg().block(f.id).name {
                            "anvil" => "chipped_anvil",
                            "chipped_anvil" => "damaged_anvil",
                            _ => {
                                self.lv.sound(cell, "block.anvil.destroy", 1.0, 1.0);
                                continue;
                            }
                        };
                        f.id = reg().default_of(next).map_or(f.id, |id| reg().copy_props(f.id, id));
                    }
                }
                if kind(here) == Kind::Moving {
                    self.lv.falling.push(f);
                    continue;
                }
                let free = here == AIR || kind(here) == Kind::Liquid || kind(here) == Kind::Fire || reg().state(here).flag(flag::REPLACEABLE);
                if free && !(self.falls_through(cell + vec(DOWN)) && !wet) && self.survives(f.id, cell) {
                    let id = if powder && (wet || self.touches_water(cell)) { concrete(f.id) } else { f.id };
                    if here != AIR && kind(here) != Kind::Liquid {
                        self.destroy(cell, here, None, true);
                    }
                    self.set(cell, id);
                    if kind(id) == Kind::Anvil {
                        self.lv.sound(cell, "block.anvil.land", 0.3, 1.0);
                    }
                } else if let Some(i) = reg().item_id(f.id).filter(|_| self.lv.game_rules.on(Rule::ENTITY_DROPS)) {
                    // 规则 `entity_drops` 关着时落不下的下落方块不变成物品
                    self.pop(cell, Stack::new(i, 1));
                }
                self.flush();
                continue;
            }
            // 掉出世界：不留东西（Entity.onBelowWorld）
            if f.pos.y < self.height.void() {
                continue;
            }
            // FallingBlockEntity.tick：掉到了世界外面，或者掉得太久
            if f.time > 100 && (cell.y <= self.height.min_y() || cell.y > self.height.max_y()) || f.time > 600 {
                if let Some(i) = reg().item_id(f.id) {
                    self.pop(cell, Stack::new(i, 1));
                }
                continue;
            }
            f.vel *= DRAG;
            self.lv.falling.push(f);
        }
    }

    /// 混凝土粉末挨着水（下面不算）。
    pub(crate) fn touches_water(&self, p: IVec3) -> bool {
        self.water_at(p) || [UP].iter().chain(&HORIZONTAL).any(|&d| self.water_at(p + vec(d)) && !reg().state(self.get(p + vec(d))).sturdy(opposite(d), world::blocks::Support::Full))
    }

    // ---------------- TNT 和爆炸 ----------------

    /// 点着：id = 原来那个方块（火药桶生成 GunpowderBarrelEntity：放在格子正中、不往上蹦）。
    /// 规则 `tnt_explodes` 关着时 TNT 点不着，返回 false（`TntBlock.prime`）；火药桶是模组的，不看这条规则。
    pub fn prime(&mut self, p: IVec3, id: BlockId, fuse: i32) -> bool {
        self.prime_by(p, id, fuse, 0)
    }

    /// 同上，`by` 是哪个玩家点的，0 = 不是人点的。
    pub fn prime_by(&mut self, p: IVec3, id: BlockId, fuse: i32, by: u32) -> bool {
        let barrel = reg().block(id).name == "gunpowder_barrel";
        if !barrel && !self.lv.game_rules.on(Rule::TNT_EXPLODES) {
            return false;
        }
        let (pos, vel) = if barrel {
            (p.as_dvec3() + 0.5, DVec3::ZERO)
        } else {
            let a = self.float() as f64 * std::f64::consts::TAU;
            (p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), DVec3::new(-a.sin() * 0.02, 0.2, -a.cos() * 0.02))
        };
        self.lv.tnt.push(Tnt { pos, old: pos, vel, fuse, barrel, key: 0, by });
        self.lv.sound(p, "entity.tnt.primed", 1.0, 1.0);
        true
    }

    fn tick_tnt(&mut self) {
        if self.lv.tnt.is_empty() {
            return;
        }
        for mut t in std::mem::take(&mut self.lv.tnt) {
            t.old = t.pos;
            if !self.loaded_at(t.pos.floor().as_ivec3()) {
                self.lv.tnt.push(t);
                continue;
            }
            if t.pos.y < self.height.void() {
                continue;
            }
            t.fly(&*self, &self.lv.border.bounds());
            if t.barrel {
                // GunpowderBarrelEntity.tick：fuse < 0 才炸，冒烟在 y + 0.5
                if t.fuse < 0 {
                    self.mining_explode(t.pos);
                    self.flush();
                } else {
                    self.lv.puff("smoke", t.pos + DVec3::new(0.0, 0.5, 0.0), DVec3::ZERO, 1);
                    self.lv.tnt.push(t);
                }
            } else if t.fuse <= 0 {
                // PrimedTnt.explode：点着以后规则关了，到点只是没了
                if self.lv.game_rules.on(Rule::TNT_EXPLODES) {
                    self.explode_by(t.pos + DVec3::new(0.0, 0.98 * 0.0625, 0.0), 4.0, 4.0, t.by);
                    self.flush();
                }
            } else {
                self.lv.puff("smoke", t.pos + DVec3::new(0.0, 1.0, 0.0), DVec3::ZERO, 1);
                self.lv.tnt.push(t);
            }
        }
    }

    /// ServerExplosion.getSeenPercent。
    pub(crate) fn seen_percent(&self, c: DVec3, b: &Aabb) -> f32 {
        let step = ((b.max - b.min) * 2.0 + 1.0).recip();
        let n = step.recip().floor();
        let off = (1.0 - n * step) / 2.0;
        let n = n.as_ivec3();
        let (mut hits, mut all) = (0, 0);
        for x in 0..=n.x {
            for y in 0..=n.y {
                for z in 0..=n.z {
                    let t = IVec3::new(x, y, z).as_dvec3() * step;
                    let p = b.min + (b.max - b.min) * t + DVec3::new(off.x, 0.0, off.z);
                    all += 1;
                    hits += crate::collide::raycast_collider(self, p, c).is_none() as i32;
                }
            }
        }
        hits as f32 / all as f32
    }

    /// ServerExplosion：从中心往 16×16×16 的外壳各打一条线，威力沿途被方块削弱。
    pub fn explode(&mut self, c: DVec3, power: f32) {
        self.explode_by(c, power, 4.0, 0);
    }

    /// loud：多响（平常 4；别的是榴弹、火箭，画面特效由枪那边放）。by：哪个玩家弄炸的，0 = 不是人弄的。
    pub fn explode_by(&mut self, c: DVec3, power: f32, loud: f32, by: u32) {
        self.explode_with(c, power, loud, crate::hooks::ExplosionInteraction::Tnt, by, true);
    }

    /// 从 `c` 往四面八方射线，打得到哪些格（`ServerExplosion.calculateExplodedPositions`），从下往上排好；`block` 是穿过这种方块去掉多少。
    pub(crate) fn blast_shell(&mut self, c: DVec3, power: f32, block: impl Fn(BlockId) -> f32) -> Vec<IVec3> {
        let mut hit: Set<IVec3> = Default::default();
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    if !([x, y, z].iter().any(|v| *v == 0 || *v == 15)) {
                        continue;
                    }
                    let dir = (DVec3::new(x as f64, y as f64, z as f64) / 15.0 * 2.0 - 1.0).normalize();
                    let mut left = power * (0.7 + self.float() * 0.6);
                    let mut q = c;
                    while left > 0.0 {
                        let p = q.floor().as_ivec3();
                        let id = self.get(p);
                        if !self.height.contains(p.y) {
                            break;
                        }
                        if id != AIR {
                            left -= block(id);
                        }
                        if left > 0.0 && id != AIR {
                            hit.insert(p);
                        }
                        q += dir * 0.3;
                        left -= 0.225_000_01;
                    }
                }
            }
        }
        let mut hit: Vec<IVec3> = hit.into_iter().collect();
        hit.sort_by_key(|p| (p.y, p.x, p.z));
        hit
    }

    /// 带对方块的影响（`Level.ExplosionInteraction`，mod-effects-particles design.md D8）。
    pub fn explode_with(&mut self, c: DVec3, power: f32, loud: f32, interaction: crate::hooks::ExplosionInteraction, by: u32, own: bool) {
        use crate::hooks::ExplosionInteraction as I;
        // 哪种爆炸掉的东西会少看规则（`ServerLevel.explode` 的 `getDestroyType`）；生物的爆炸在 `mob_griefing` 关着时不动方块
        let gr = &self.lv.game_rules;
        let keep = match interaction {
            I::None | I::Trigger => true,
            I::Mob => !gr.on(Rule::MOB_GRIEFING),
            I::Block | I::Tnt => false,
        };
        let decays = match interaction {
            I::Block => gr.on(Rule::BLOCK_EXPLOSION_DROP_DECAY),
            I::Mob => gr.on(Rule::MOB_EXPLOSION_DROP_DECAY),
            I::Tnt => gr.on(Rule::TNT_EXPLOSION_DROP_DECAY),
            I::None | I::Trigger => false,
        };
        let block_drops = gr.on(Rule::BLOCK_DROPS);
        // 26.3 只有 `DESTROY_WITH_DECAY` 带 `EXPLOSION_RADIUS`（mod-recipes-loot design.md D5）
        let radius = decays.then_some(power);
        let r = reg();
        // 不动方块的不用算打到哪些格
        let resistance = |id: BlockId| r.block(id).resistance.max(if r.state(id).fluid != 0 { 100.0 } else { 0.0 });
        let hit = if keep { Vec::new() } else { self.blast_shell(c, power, |id| (resistance(id) + 0.3) * 0.3) };
        // 玩家在前、生物在后，和 `bodies` 一样排；炸不到的不算，都是 0
        let near = |b: &Body| (b.is_player() || b.living && self.loaded_at(b.bbox.feet().floor().as_ivec3())) && crate::wind::reaches(c, power, b.bbox.feet());
        let seen = self.lv.bodies.iter().map(|b| if near(b) { self.seen_percent(c, &b.bbox) } else { 0.0 }).collect();
        self.lv.events.push(Event::Explode { pos: c, power, seen, loud, by, own });
        self.blast_things(c, power as f64 * 1.5);
        self.blast_orbs(c, power, true);
        let mut loot: Vec<(Stack, IVec3)> = Vec::new();
        for p in hit {
            let id = self.get(p);
            if id == AIR || kind(id) == Kind::Liquid {
                continue;
            }
            if kind(id) == Kind::Tnt {
                self.set(p, AIR);
                let f = self.int(20) + 10;
                self.prime_by(p, id, f, by);
                continue;
            }
            // BlockBehaviour.onExplosionHit：玩家引起的才给经验，工具是空的
            let mut xp = if crate::mob::is_player(by) { self.block_xp(p, id, &None) } else { 0 };
            self.blast = radius;
            let mut list = self.drops(p, id, None);
            self.blast = None;
            if self.lv.hooks.has::<crate::hooks::BlockDrops>() {
                let mut ev = crate::hooks::BlockDrops { pos: p, state: id, drops: list, xp, actor: None, block_entity: self.extra_at(p) };
                self.fire::<crate::hooks::BlockDrops>(&mut ev);
                (list, xp) = (ev.drops, ev.xp);
            }
            self.pop_xp(p, xp);
            // jar 的表自己写了爆炸条件，不再统一衰减一次
            let decay = radius.is_some() && !rules().has_jar_block_loot(id);
            for mut s in list {
                // ApplyExplosionDecay：每个按 1/威力 的概率留下
                if decay {
                    s.count = (0..s.count).filter(|_| self.float() <= 1.0 / power).count() as _;
                    if s.count == 0 {
                        continue;
                    }
                }
                match loot.iter_mut().find(|(l, _)| l.same(&s) && l.count + s.count <= 16.min(l.max())) {
                    Some((l, _)) => l.count += s.count,
                    None => loot.push((s, p)),
                }
            }
            let left = self.leftover(id);
            self.set(p, left);
            self.fire::<crate::hooks::BlockBroken>(&mut crate::hooks::BlockBroken { pos: p, state: id, actor: None });
        }
        // Block.popResource：规则 `block_drops` 关着时不掉
        for (s, p) in loot.into_iter().filter(|_| block_drops) {
            self.pop(p, s);
        }
    }

    // ---------------- 方块实体 ----------------

    fn block_entities(&mut self) {
        if self.lv.tickers.is_empty() {
            return;
        }
        let mut list: Vec<IVec3> = self.lv.tickers.iter().copied().collect();
        list.sort_by_key(|p| (p.y, p.x, p.z));
        let border = self.lv.border.bounds();
        for p in list {
            // 数据包临时改矮了世界时，高度外读到的空气不能把原来的方块实体清掉。
            if !self.lv.kind.height.contains(p.y) || !self.loaded_at(p) || !border.has_block(p) {
                continue;
            }
            let id = self.get(p);
            match kind(id) {
                Kind::Furnace => self.tick_furnace(p, id),
                Kind::Hopper => self.tick_hopper(p, id),
                Kind::Campfire => self.tick_campfire(p, id),
                Kind::Daylight => {
                    if self.lv.kind.has_skylight && self.lv.time % 20 == 0 {
                        self.daylight(p, id);
                    }
                }
                Kind::Tech => {
                    if !self.tick_tech(p, id) {
                        self.lv.tickers.remove(&p);
                    }
                }
                Kind::IeMultiblock => {
                    if !self.tick_mb(p, id) {
                        self.lv.tickers.remove(&p);
                    }
                }
                // 模组方块实体的每刻回调（mod-menus design.md D5）；没有回调的只是不再走刻，方块实体留着
                Kind::Mod => match crate::block_entity::ticker_of(id) {
                    Some(f) => f(&mut crate::behavior::BlockCtx { e: self }, p, id),
                    None => {
                        self.lv.tickers.remove(&p);
                    }
                },
                _ => {
                    self.lv.tickers.remove(&p);
                    // 这一轮里前面的模组回调可能刚把这一格换成箱子之类不走刻的方块，它的方块实体要留着
                    if !has_entity_at(id) {
                        self.lv.entities.remove(&p);
                    }
                }
            }
            self.flush();
        }
    }

    fn tick_furnace(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        if be.data[0] == 0 && be.data[2] == 0 && (be.items[0].is_none() || be.items[1].is_none()) {
            return;
        }
        let was_lit = be.data[0] > 0;
        let mut dirty = false;
        if was_lit {
            be.data[0] -= 1;
        }
        let out = be.items[0].clone().and_then(|s| rules().cook_in(reg().block(id).name, s.id));
        let fits = out.filter(|o| be.items[2].clone().is_none_or(|s| s.id == o.0.id && s.count as u16 + o.0.count as u16 <= s.max() as u16));
        if be.data[0] > 0 || be.items[1].is_some() && be.items[0].is_some() {
            if be.data[0] == 0 && fits.is_some() {
                let fuel = be.items[1].clone().unwrap();
                let t = rules().fuel_in(reg().block(id).name, fuel.id);
                (be.data[0], be.data[1]) = (t, t);
                if t > 0 {
                    dirty = true;
                    be.items[1] = fuel.with(fuel.count - 1).or_else(|| rules().remainder(fuel.id));
                }
            }
            match fits {
                Some((o, time)) if be.data[0] > 0 => {
                    be.data[3] = time;
                    be.data[2] += 1;
                    if be.data[2] >= time {
                        be.data[2] = 0;
                        let s = be.items[0].clone().unwrap();
                        // 湿海绵烘干时，燃料格里的空桶变成水桶
                        if s.name() == "wet_sponge" && be.items[1].clone().is_some_and(|f| f.name() == "bucket" && f.count == 1) {
                            be.items[1] = Stack::named("water_bucket", 1);
                        }
                        // setRecipeUsed
                        if let Some(id) = rules().cooked_by(reg().block(id).name, s.id) {
                            let name = id.as_str();
                            match be.used.iter_mut().find(|u| u.0 == name) {
                                Some(u) => u.1 = u.1.wrapping_add(1),
                                None => be.used.push((name.to_owned(), 1)),
                            }
                        }
                        be.items[0] = s.with(s.count - 1);
                        let n = be.items[2].clone().map_or(0, |x| x.count);
                        be.items[2] = Some(Stack { count: n + o.count, ..o });
                        dirty = true;
                    }
                }
                _ => be.data[2] = 0,
            }
        } else if be.data[2] > 0 {
            be.data[2] = be.data[2].saturating_sub(2);
        }
        let lit = be.data[0] > 0;
        if lit != was_lit {
            self.set(p, withb(id, "lit", lit));
            dirty = true;
        }
        if dirty {
            self.analog_changed(p);
        }
        // 高炉、烟熏炉的声音是它们自己的（`animate_tick`）
        if lit && reg().block(id).name == "furnace" && self.int(200) == 0 {
            self.lv.sound(p, "block.furnace.fire_crackle", 1.0, 1.0);
        }
    }

    fn tick_campfire(&mut self, p: IVec3, id: BlockId) {
        let lit = on(id, "lit");
        let mut done = Vec::new();
        let be = self.entity(p);
        for i in 0..4 {
            if let Some(s) = be.items[i].clone() {
                if lit {
                    be.data[i] += 1;
                    if be.data[i] >= be.total[i] {
                        done.push(rules().campfire_cook(s.id).map_or(s, |o| o.0));
                        be.items[i] = None;
                    }
                } else {
                    be.data[i] = be.data[i].saturating_sub(2);
                }
            }
        }
        for s in done {
            self.pop(p, s);
        }
        if lit {
            let above = p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5);
            if self.float() < 0.11 {
                self.lv.puff("campfire", above, DVec3::new(0.25, 0.1, 0.25), 1);
            }
            if self.int(200) == 0 {
                self.lv.sound(p, "block.campfire.crackle", 0.8, 1.0);
            }
        }
    }

    fn daylight(&mut self, p: IVec3, id: BlockId) {
        // getEffectiveSkyBrightness × 太阳角度
        let mut v = self.world.light(p)[0].saturating_sub(self.lv.sky_darken()) as i32;
        if on(id, "inverted") {
            v = 15 - v;
        } else if v > 0 {
            let t = (self.lv.day / 24000.0 - 0.25).rem_euclid(1.0);
            let mut a = (t + ((0.5 - (t * std::f64::consts::PI).cos() / 2.0) - t) / 3.0) * std::f64::consts::TAU;
            let to = if a < std::f64::consts::PI { 0.0 } else { std::f64::consts::TAU };
            a += (to - a) * 0.2;
            v = (v as f64 * a.cos()).round() as i32;
        }
        let v = v.clamp(0, 15) as u32;
        if num(id, "power") != v {
            self.set(p, with(id, "power", &v.to_string()));
        }
    }

    // ---------------- 踩上去 ----------------

    fn bodies(&mut self) {
        let mut cells = std::mem::take(&mut self.lv.body_cells);
        for (i, b) in self.lv.bodies.iter().enumerate() {
            let (lo, hi) = ((b.bbox.min + 1e-7).floor().as_ivec3(), (b.bbox.max - 1e-7).floor().as_ivec3());
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        cells.push((IVec3::new(x, y, z), i));
                    }
                }
            }
        }
        for l in &self.lv.loose {
            if l.stack.is_some() {
                cells.push(((l.pos + DVec3::new(0.0, 0.01, 0.0)).floor().as_ivec3(), usize::MAX));
            }
        }
        // 球可能跨格，按碰撞箱列出触碰的格子。只有木压力板、测重板和绊线响应。
        for o in &self.lv.orbs {
            if !self.loaded_at(o.pos.floor().as_ivec3()) {
                continue;
            }
            for p in crate::orb::cells(&o.bbox(), 1e-7) {
                if matches!(kind(self.get(p)), Kind::Plate | Kind::Weighted | Kind::Tripwire) {
                    cells.push((p, usize::MAX));
                }
            }
        }
        for &(p, i) in &cells {
            let id = self.get(p);
            if id == AIR {
                continue;
            }
            match kind(id) {
                Kind::Plate | Kind::Weighted => self.check_plate(p, id, true),
                Kind::Tripwire if !on(id, "powered") => self.check_tripwire(p, id),
                Kind::BigDripleaf if reg().is(id, "tilt", "none") && self.lv.bodies.get(i).is_some_and(|b| b.on_ground && b.bbox.min.y > p.y as f64 + 0.6875) && !self.powered(p) => {
                    self.set(p, with(id, "tilt", "unstable"));
                    self.lv.schedule(p, 10, 0, false);
                }
                _ => {}
            }
        }
        cells.clear();
        self.lv.body_cells = cells;
        self.flush();
    }

    /// 实体从高处落到农田上踩坏（生物；掉 0.5 格以上按概率）。
    /// 模组方块可以让人坐进去（返回 Did::Sit）。
    pub fn fall_on(&mut self, p: IVec3, distance: f64) -> Option<crate::uses::Did> {
        let id = self.get(p);
        let own = crate::behavior::overridden(id, crate::behavior::over::FALL_ON);
        if (own || kind(id) == Kind::Mod)
            && let Some(b) = crate::behavior::of_state(id)
        {
            self.fell = Some(None);
            b.fall_on(&mut crate::behavior::BlockCtx { e: self }, id, p, distance);
            if let Some((at, yaw)) = self.fell.take().flatten() {
                self.flush();
                return Some(crate::uses::Did::Sit { pos: p, at, yaw });
            }
        }
        if kind(id) == Kind::Farmland && !own && (self.float() as f64) < distance - 0.5 {
            self.set(p, world::DIRT);
        }
        self.flush();
        None
    }
}

/// 混凝土粉末 → 混凝土。
pub(crate) fn concrete(id: BlockId) -> BlockId {
    base(reg().block(id).name.trim_end_matches("_powder"))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamerules::{Difficulty, Rule};
    use crate::player::GameMode;

    /// 几个世界共用的，换的时候一样不能少；每个世界自己的一样不能动（level-set D2）。
    #[test]
    fn pass_shared_moves_every_shared_field() {
        let (mut a, mut b) = (Level::new(1), Level::new(2));
        let map = || crate::map::Map::new(64.0, 64.0, 0);
        (a.time, a.day, a.clock, a.clock_rate) = (11, 12.0, 13, 14.0);
        a.tick.set_rate(33.0);
        assert!(a.game_rules.set(Rule::SPAWN_MOBS, 0));
        (a.difficulty, a.difficulty_locked, a.default_mode) = (Difficulty::Hard, true, GameMode::Spectator);
        a.maps = vec![map()];
        a.ender = vec![crate::item::Stack::named("stone", 1)];
        a.notes.on = 5;
        a.weather.set(2, 77);
        // 自己的
        a.weather.soak();
        a.forceloads.insert((3, 4));
        (a.dimension, a.seed) = (world::Identifier::parse("rmc_test:a").expect("合法的名字"), 9);
        let (fresh, rain, seed) = (Level::new(3), a.weather.levels(1.0), b.seed);
        assert_ne!((fresh.difficulty, fresh.default_mode), (a.difficulty, a.default_mode), "前提：和新建的不一样才看得出换没换");

        a.pass_shared(&mut b);

        assert_eq!((b.time, b.day, b.clock, b.clock_rate), (11, 12.0, 13, 14.0));
        assert_eq!(b.tick.rate(), 33.0);
        assert!(!b.game_rules.on(Rule::SPAWN_MOBS));
        assert_eq!((b.difficulty, b.difficulty_locked, b.default_mode), (Difficulty::Hard, true, GameMode::Spectator));
        assert_eq!((b.maps.len(), b.ender.len(), b.notes.on), (1, 1, 5));
        assert_eq!((b.weather.raining, b.weather.thundering, b.weather.rain_time, b.weather.thunder_time), (true, true, 77, 77));
        // 换走以后自己手里是对方原来的
        assert_eq!((a.time, a.tick.rate(), a.maps.len(), a.weather.raining), (fresh.time, fresh.tick.rate(), 0, false));
        // 自己的留在自己手里
        assert!(a.forceloads.contains(&(3, 4)) && b.forceloads.is_empty());
        assert_eq!((a.dimension.to_string(), b.dimension, a.seed, b.seed), ("rmc_test:a".to_string(), world::dimension::overworld(), 9, seed));
        assert_eq!((a.weather.levels(1.0), b.weather.levels(1.0)), (rain, [0.0; 2]));
    }
}
