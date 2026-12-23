// 照抄 Macaw's Furniture 3.4.2（mc26.3 neoforge）com/mcwfurnitures/kikoz/init/BlockInit.java、ItemInit.java、TabInit.java、
// BlockEntityInit.java 里柜台这一族的部分
// 改动：注册调用换成表，表由字节码（javap）里的注册顺序和 Properties 调用整理出来；只留柜台的 96 个

//! 柜台方块、物品页的注册数据。
//!
//! 字节码里读到的（`BlockInit` 的 `static {}` 和各个 `lambda$static$N`）：
//! - 96 个柜台都是 `Properties.of().mapColor(..).strength(2.0F, 2.3F).setId(..)`，没有 `sound`（默认石头）；
//! - 只有 `oak_counter`、`oak_drawer_counter`、`oak_double_drawer_counter`、`oak_cupboard_counter` 多调了 `noOcclusion()`；
//! - 地图颜色：绯红木（含去皮）是 `CRIMSON_STEM`，诡异木（含去皮）是 `WARPED_STEM`，其余是 `WOOD`；
//! - `_counter` 是 `Counter`，`_drawer_counter`、`_double_drawer_counter` 是 `StorageCounter`，`_cupboard_counter` 是 `CupboardCounter`；
//! - 注册的先后：木头按 [`WOODS`] 的顺序，每种木头 4 个后缀按 [`SUFFIXES`] 的顺序。
//!
//! 照原样：`TabInit` 的物品页图标是 `oak_wardrobe`（衣柜），没有移植；这里用 `oak_counter` 代替（记进 debt）。

use crate::classes::Class;

/// 移植时对照的 jar 版本。
pub const VERSION: &str = "3.4.2";

/// `strength(2.0F, 2.3F)`。
pub const HARDNESS: f32 = 2.0;
pub const RESISTANCE: f32 = 2.3;

/// 方块实体类型 `BlockEntityInit.FURNITURE_STORAGE` 注册的名字。
pub const STORAGE_TYPE: &str = "furniture_storage";

/// 物品页（`TabInit`：`CREATIVE_TABS.register("furnitures", ..)`，标题 `itemGroup.mcwfurnitures`）。
pub const TAB: &str = "furnitures";
pub const TAB_TITLE: &str = "itemGroup.mcwfurnitures";
/// 物品页图标（原来是 `oak_wardrobe`，见文件头）。
pub const TAB_ICON: &str = "oak_counter";

/// 一种木头：名字前缀、地图颜色（26.3 `MapColor` 编号）、`noOcclusion`。
#[derive(Clone, Copy, Debug)]
pub struct Wood {
    pub name: &'static str,
    pub map_color: u8,
    pub no_occlusion: bool,
}

const WOOD: u8 = 13;
const CRIMSON_STEM: u8 = 53;
const WARPED_STEM: u8 = 56;

const fn w(name: &'static str, map_color: u8) -> Wood {
    Wood { name, map_color, no_occlusion: false }
}

/// `BlockInit` 里柜台按木头注册的先后。
pub static WOODS: [Wood; 24] = [
    Wood { name: "oak", map_color: WOOD, no_occlusion: true },
    w("birch", WOOD),
    w("spruce", WOOD),
    w("jungle", WOOD),
    w("acacia", WOOD),
    w("dark_oak", WOOD),
    w("crimson", CRIMSON_STEM),
    w("warped", WARPED_STEM),
    w("mangrove", WOOD),
    w("stripped_oak", WOOD),
    w("stripped_birch", WOOD),
    w("stripped_spruce", WOOD),
    w("stripped_jungle", WOOD),
    w("stripped_acacia", WOOD),
    w("stripped_dark_oak", WOOD),
    w("stripped_crimson", CRIMSON_STEM),
    w("stripped_warped", WARPED_STEM),
    w("stripped_mangrove", WOOD),
    w("cherry", WOOD),
    w("stripped_cherry", WOOD),
    w("pale_oak", WOOD),
    w("stripped_pale_oak", WOOD),
    w("poplar", WOOD),
    w("stripped_poplar", WOOD),
];

/// 四种后缀。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suffix {
    Counter,
    Drawer,
    DoubleDrawer,
    Cupboard,
}

/// 每种木头里后缀注册的先后。
pub const SUFFIXES: [Suffix; 4] = [Suffix::Counter, Suffix::Drawer, Suffix::DoubleDrawer, Suffix::Cupboard];

impl Suffix {
    pub fn suffix(self) -> &'static str {
        match self {
            Suffix::Counter => "_counter",
            Suffix::Drawer => "_drawer_counter",
            Suffix::DoubleDrawer => "_double_drawer_counter",
            Suffix::Cupboard => "_cupboard_counter",
        }
    }

    /// 方块类。
    pub fn class(self) -> Class {
        match self {
            Suffix::Counter => Class::Counter,
            Suffix::Drawer | Suffix::DoubleDrawer => Class::StorageCounter,
            Suffix::Cupboard => Class::CupboardCounter,
        }
    }
}

/// 96 个柜台，按注册的先后。
pub fn blocks() -> impl Iterator<Item = (Wood, Suffix)> {
    WOODS.iter().flat_map(|w| SUFFIXES.iter().map(move |s| (*w, *s)))
}

/// `TabInit` 里这 96 个柜台的先后（物品页里夹在别的家具中间，这里只留柜台）。
pub static TAB_ORDER: [&str; 96] = [
    "oak_counter", "oak_drawer_counter", "oak_double_drawer_counter", "oak_cupboard_counter",
    "birch_counter", "birch_drawer_counter", "birch_double_drawer_counter", "birch_cupboard_counter",
    "spruce_counter", "spruce_drawer_counter", "spruce_double_drawer_counter", "spruce_cupboard_counter",
    "jungle_counter", "jungle_drawer_counter", "jungle_double_drawer_counter", "jungle_cupboard_counter",
    "acacia_counter", "acacia_drawer_counter", "acacia_double_drawer_counter", "acacia_cupboard_counter",
    "dark_oak_counter", "dark_oak_drawer_counter", "dark_oak_double_drawer_counter", "dark_oak_cupboard_counter",
    "crimson_counter", "crimson_drawer_counter", "crimson_double_drawer_counter", "crimson_cupboard_counter",
    "warped_counter", "warped_drawer_counter", "warped_double_drawer_counter", "warped_cupboard_counter",
    "mangrove_counter", "mangrove_drawer_counter", "mangrove_double_drawer_counter", "mangrove_cupboard_counter",
    "cherry_counter", "cherry_drawer_counter", "cherry_double_drawer_counter", "cherry_cupboard_counter",
    "pale_oak_counter", "pale_oak_drawer_counter", "pale_oak_double_drawer_counter", "pale_oak_cupboard_counter",
    "stripped_oak_counter", "stripped_oak_drawer_counter", "stripped_oak_double_drawer_counter", "stripped_oak_cupboard_counter",
    "stripped_birch_counter", "stripped_birch_drawer_counter", "stripped_birch_double_drawer_counter", "stripped_birch_cupboard_counter",
    "stripped_spruce_counter", "stripped_spruce_drawer_counter", "stripped_spruce_double_drawer_counter", "stripped_spruce_cupboard_counter",
    "stripped_jungle_counter", "stripped_jungle_drawer_counter", "stripped_jungle_double_drawer_counter", "stripped_jungle_cupboard_counter",
    "stripped_acacia_counter", "stripped_acacia_drawer_counter", "stripped_acacia_double_drawer_counter", "stripped_acacia_cupboard_counter",
    "stripped_dark_oak_counter", "stripped_dark_oak_drawer_counter", "stripped_dark_oak_double_drawer_counter", "stripped_dark_oak_cupboard_counter",
    "stripped_crimson_counter", "stripped_crimson_drawer_counter", "stripped_crimson_double_drawer_counter", "stripped_crimson_cupboard_counter",
    "stripped_warped_counter", "stripped_warped_drawer_counter", "stripped_warped_double_drawer_counter", "stripped_warped_cupboard_counter",
    "stripped_mangrove_counter", "stripped_mangrove_drawer_counter", "stripped_mangrove_double_drawer_counter", "stripped_mangrove_cupboard_counter",
    "stripped_cherry_counter", "stripped_cherry_drawer_counter", "stripped_cherry_double_drawer_counter", "stripped_cherry_cupboard_counter",
    "stripped_pale_oak_counter", "stripped_pale_oak_drawer_counter", "stripped_pale_oak_double_drawer_counter", "stripped_pale_oak_cupboard_counter",
    "poplar_counter", "poplar_drawer_counter", "poplar_double_drawer_counter", "poplar_cupboard_counter",
    "stripped_poplar_counter", "stripped_poplar_drawer_counter", "stripped_poplar_double_drawer_counter", "stripped_poplar_cupboard_counter",
];
