//! 原版扩展模组（`vanilla_extra`）：底层不做的原版 26.3 内容放在这里，装上就是完整的原版
//! （openspec 变更 vanilla-extra-mobs，`docs/总纲/内容取舍.md`「原版扩展模组」）。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/EntityTypes.java、ai/attributes/DefaultAttributes.java、
//! SpawnPlacements.java、item/Items.java 里这几种的登记
//! 改动：注册写成本项目的 `Registrar`，挂在 `minecraft` 命名空间下（design.md D2）。
//!
//! 一种生物一个文件；没有照到的写在各个文件头和变更的 `debt.md`。模型、贴图、声音、战利品表运行时从官方 jar 读。

pub mod anger;
pub mod animal;
pub mod armor;
pub mod banner;
pub mod bat;
pub mod brewing;
pub mod cartography;
pub mod cave_spider;
pub mod client;
pub mod creeper;
pub mod curing;
pub mod enderman;
pub mod exploration_maps;
pub mod fish;
pub mod frosted_ice;
pub mod husk;
pub mod iron_golem;
pub mod items;
pub mod loom;
pub mod nether_wart;
pub mod polar_bear;
pub mod potions;
pub mod removed;
pub mod shield;
pub mod skeleton;
pub mod skeletons;
pub mod slime;
pub mod spider;
pub mod squid;
pub mod thrown;
pub mod trade_items;
pub mod village_night;
pub mod villager;
mod structure_blocks;
pub mod workstations;
pub mod zombie;
pub mod zombie_villager;

use modapi::{AttributeSupplier, EntityKey, EntityTypeBuilder, ItemProps, ModDef, Registrar};

/// 原版扩展模组。
pub static MOD: ModDef = ModDef { id: ID, deps: &[], init };

pub const ID: &str = "vanilla_extra";

pub fn init(r: &mut Registrar) {
    r.in_namespace("minecraft", |r| {
        r.vanilla_enchantments();
        let shield = shield::register(r);
        let turtle = armor::register(r);
        let bow = items::register(r, turtle);
        let potions = potions::register(r);
        let maps = exploration_maps::register(r);
        let banners = banner::register(r, &maps);
        // 战斗用品页的末尾是药箭（CreativeModeTabs）
        r.combat_tab_accept(potions.tipped_arrow);
        workstations::register(r);
        structure_blocks::register(r);
        trade_items::register(r);
        frosted_ice::register(r);
        // 怪物的次序照 `EntityTypes`（按名字排），动物、水里的放在最前面
        let keys = client::Keys {
            polar_bear: polar_bear::register(r),
            fish: client::fish::Keys { cod: fish::cod(r), pufferfish: fish::pufferfish(r), salmon: fish::salmon(r), tropical_fish: fish::tropical_fish(r) },
            glow_squid: squid::glow_squid(r),
            squid: squid::squid(r),
            bat: bat::register(r),
            bogged: skeletons::bogged(r),
            cave_spider: cave_spider::register(r),
            creeper: creeper::register(r),
            enderman: enderman::register(r),
            husk: husk::register(r),
            iron_golem: iron_golem::register(r),
            magma_cube: slime::magma_cube(r),
            parched: skeletons::parched(r),
            skeleton: skeleton::register(r),
            slime: slime::register(r),
            spider: spider::register(r),
            stray: skeletons::stray(r),
            villager: villager::register(r),
            zombie: zombie::register(r),
            zombie_villager: zombie_villager::register(r),
        };
        village_night::register(r);
        client::register(r, bow, &banners, &keys);
        client::potion::register(r, &potions);
        client::shield::register(r, shield);
    });
    // 官方结构集由模组点名，引擎默认不开启。
    r.enable_structure_sets(&["minecraft:villages", "minecraft:abandoned_camp", "minecraft:ancient_cities", "minecraft:shipwrecks", "minecraft:buried_treasures"]);
}

/// 类型、属性、刷怪蛋（`<名字>_spawn_egg`）一起登记。
fn mob(r: &mut Registrar, name: &str, ty: EntityTypeBuilder, attributes: AttributeSupplier) -> EntityKey {
    let key = r.entity_type(name, ty);
    r.entity_attributes(key, attributes);
    let egg = r.spawn_egg_item(&format!("{name}_spawn_egg"), ItemProps::of(), key);
    r.creative_tab_accept("minecraft:spawn_eggs", egg);
    key
}
