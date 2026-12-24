//! Macaw 的家具（`mcwfurnitures`）里柜台这一族：照 26.3 NeoForge 版 3.4.2 的 jar 移植（openspec 变更 mod-item-blockentity，
//! design.md D9，`specs/mcwfurnitures`）。
//!
//! 只移植 `Counter`、`StorageCounter`、`CupboardCounter` 三个类和它们共用的 `StorageTileEntity`：24 种木头 × 4 种后缀 = 96 个
//! 方块，其中 72 个带 27 格的储物。注册的先后照 jar 里 `BlockInit` 的顺序，数据在 [`table`]；方块类在 [`classes`]。
//! 贴图、模型、语言文件、战利品表、标签从 `run/mods/` 里的 jar 读（mod-resources），不在这里。

pub mod classes;
pub mod menu;
pub mod table;

use modapi::{BlockKey, BlockProps, CreativeTab, ItemKey, ItemProps, ModDef, Registrar};

/// 家具模组（只有柜台）。
pub static MOD: ModDef = ModDef { id: "mcwfurnitures", deps: &[], init };

/// 注册 96 个柜台方块和同名的方块物品、方块实体类型 `mcwfurnitures:furniture_storage`（72 个带储物的柜台）、
/// 创造模式物品页 `mcwfurnitures:furnitures`（标题 `itemGroup.mcwfurnitures`）。
pub fn init(r: &mut Registrar) {
    // 资源和数据从 run/mods/ 里的 jar 读，移植时对照的是 3.4.2
    r.resources_from_jar(table::VERSION);
    let mut blocks: Vec<(String, BlockKey)> = Vec::with_capacity(96);
    let mut storage = Vec::with_capacity(72);
    for (wood, suffix) in table::blocks() {
        let name = format!("{}{}", wood.name, suffix.suffix());
        // BlockInit：Properties.of()[.noOcclusion()].mapColor(..).strength(2.0F, 2.3F)，没有 sound（默认石头）
        let mut p = BlockProps::of().map_color(wood.map_color).strength(table::HARDNESS, table::RESISTANCE);
        if wood.no_occlusion {
            p = p.no_occlusion();
        }
        let key = classes::register(r, &name, p, suffix.class());
        if suffix.class() != classes::Class::Counter {
            storage.push(key);
        }
        blocks.push((name, key));
    }
    // ItemInit：new ItemBlock(block, new Item.Properties().setId(..))，没有别的属性；先后同方块
    let items: Vec<(String, ItemKey)> = blocks.into_iter().map(|(n, b)| (n, r.block_item(b, ItemProps::of()))).collect();
    r.block_entity(table::STORAGE_TYPE, classes::storage_type(storage));
    r.item_handler_block_entity(&format!("mcwfurnitures:{}", table::STORAGE_TYPE), |_, _| Some(&modapi::ItemStacksHandler));
    menu::register(r);
    let inv = |name: &str| items.iter().find(|(n, _)| n == name).map_or(modapi::AIR, |(_, k)| k.item);
    r.creative_tab(table::TAB, CreativeTab { title: table::TAB_TITLE.into(), icon: inv(table::TAB_ICON), items: table::TAB_ORDER.iter().map(|n| inv(n)).collect() });
}
