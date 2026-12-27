//! 配置 `carryon-client.toml`、`carryon-common.toml`（openspec 变更 mod-config-commands，design.md D5）。
//!
//! 照抄 Carry On 2.12.4（carryon-neoforge-26.3-2.12.4.jar）的字节码：
//! - `tschipp/carryon/common/config/CarryConfig` 和它的内部类：配置项、先后、默认值、`@Property` 注解里的说明和范围
//! - `tschipp/carryon/config/neoforge/ConfigLoaderImpl`（`buildCategory`、`buildProperty`、`initialize`）：怎么变成 `ModConfigSpec`；
//!   文件名是注解里的名字，带 `client` 的是客户端配置，别的是 `LOCAL`
//!
//! 照搬的现象：分类的说明先 `push` 再 `comment`，所以落在这个分类第一个配置项的注释最上面，分类自己没有注释。
//! 没有移植对应逻辑的配置项照样写进文件、照样校验，改了没有效果（design.md D5 的清单）。

use crate::data::{Data, State};
use crate::rules::Rules;
use modapi::{Cause, ConfigBuilder, ConfigSpec, ConfigType, ConfigValue, Ctx, LivingIncomingDamage, Prio, Registrar};
use std::sync::Arc;

/// `CarryConfig$Client`
#[derive(Clone)]
pub struct Client {
    /// 方块正面朝着玩家（箱子反过来）。
    pub face_player: ConfigValue<bool>,
    /// 搬着的动物侧过来。
    pub rotate_entities_sideways: ConfigValue<bool>,
    /// 端着的手臂姿势。
    pub render_arms: ConfigValue<bool>,
}

impl Client {
    pub fn register(r: &mut Registrar) -> Self {
        let mut b = ConfigSpec::builder();
        let c = Self {
            face_player: boolean(&mut b, "facePlayer", false, "If the front of the Tile Entities should face the player or should face outward"),
            rotate_entities_sideways: boolean(&mut b, "rotateEntitiesSideways", false, "If Entities should be rotated sideways when carried"),
            render_arms: boolean(
                &mut b,
                "renderArms",
                true,
                "Arms should render on sides when carrying. Set to false if you experience issues with mods that replace the player model (like MoBends, etc)",
            ),
        };
        strings(
            &mut b,
            "modelOverrides",
            &["minecraft:redstone_wire->(item)minecraft:redstone", "minecraft:bamboo_sapling->(block)minecraft:bamboo", "minecraft:candle_cake->(block)minecraft:cake"],
            "Model Overrides based on NBT or Meta. Advanced users only! Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Model-Override-Config",
        );
        r.register_config_as(ConfigType::Client, b, "carryon-client.toml");
        c
    }
}

/// `CarryConfig$Common$Settings` 里有效果的项。
pub struct Common {
    max_distance: ConfigValue<f64>,
    max_entity_width: ConfigValue<f64>,
    max_entity_height: ConfigValue<f64>,
    block_slowness_multiplier: ConfigValue<f64>,
    entity_slowness_multiplier: ConfigValue<f64>,
    max_entity_stack_limit: ConfigValue<i32>,
    heavy_tiles: ConfigValue<bool>,
    pickup_all_blocks: ConfigValue<bool>,
    slowness_in_creative: ConfigValue<bool>,
    heavy_entities: ConfigValue<bool>,
    pub hit_while_carrying: ConfigValue<bool>,
    stackable_entities: ConfigValue<bool>,
    entity_size_matters_stacking: ConfigValue<bool>,
    pickup_unbreakable_blocks: ConfigValue<bool>,
}

impl Common {
    /// 现在的数值（每次用时现读）。
    pub fn rules(&self) -> Rules {
        Rules {
            max_distance: *self.max_distance.get(),
            max_entity_width: *self.max_entity_width.get(),
            max_entity_height: *self.max_entity_height.get(),
            block_slowness_multiplier: *self.block_slowness_multiplier.get(),
            entity_slowness_multiplier: *self.entity_slowness_multiplier.get(),
            max_entity_stack_limit: *self.max_entity_stack_limit.get() as usize, // 范围 ≥ 1
            heavy_tiles: *self.heavy_tiles.get(),
            pickup_all_blocks: *self.pickup_all_blocks.get(),
            slowness_in_creative: *self.slowness_in_creative.get(),
            heavy_entities: *self.heavy_entities.get(),
            stackable_entities: *self.stackable_entities.get(),
            entity_size_matters_stacking: *self.entity_size_matters_stacking.get(),
            pickup_unbreakable_blocks: *self.pickup_unbreakable_blocks.get(),
        }
    }
}

/// `CarryConfig$Common`：声明整个文件；受伤时放下的那一项当场接上。
pub fn register_common(r: &mut Registrar, d: Data) -> Arc<Common> {
    let mut b = ConfigSpec::builder();
    let b = &mut b;

    // CarryConfig$Common$Settings。没有上限是注解的默认值 Double.MAX_VALUE、Integer.MAX_VALUE
    b.push("settings").comment("General Settings");
    let max_distance = double(b, "maxDistance", 2.5, f64::MAX, "Maximum distance from where Blocks and Entities can be picked up");
    boolean(b, "scaleDistance", true, "Pickup distance scales with player reach");
    let max_entity_width = double(b, "maxEntityWidth", 1.5, 10.0, "Max width of entities that can be picked up in survival mode");
    let max_entity_height = double(b, "maxEntityHeight", 2.5, 10.0, "Max height of entities that can be picked up in survival mode");
    boolean(b, "relativePlayerScale", true, "Size of entities is considered relative to player scale");
    let block_slowness_multiplier = double(b, "blockSlownessMultiplier", 1.0, f64::MAX, "Slowness multiplier for blocks");
    let entity_slowness_multiplier = double(b, "entitySlownessMultiplier", 1.0, f64::MAX, "Slowness multiplier for entities");
    let max_entity_stack_limit = b.comment("Maximum stack limit for entities").define_in_range("maxEntityStackLimit", 10, 1, i32::MAX);
    let heavy_tiles = boolean(b, "heavyTiles", true, "More complex Tile Entities slow down the player more");
    let pickup_all_blocks = boolean(b, "pickupAllBlocks", false, "Allow all blocks to be picked up, not just Tile Entites. White/Blacklist will still be respected.");
    let slowness_in_creative = boolean(b, "slownessInCreative", true, "Whether Blocks and Entities slow the creative player down when carried");
    boolean(b, "pickupHostileMobs", false, "Whether hostile mobs should be able to picked up in survival mode");
    let heavy_entities = boolean(b, "heavyEntities", true, "Larger Entities slow down the player more");
    boolean(b, "allowBabies", false, "Allow babies to be carried even when adult mob is blacklisted (or not whitelisted)");
    boolean(b, "useWhitelistBlocks", false, "Use Whitelist instead of Blacklist for Blocks");
    boolean(b, "useWhitelistEntities", false, "Use Whitelist instead of Blacklist for Entities");
    boolean(b, "useWhitelistStacking", false, "Use Whitelist instead of Blacklist for Stacking");
    let hit_while_carrying = boolean(b, "hitWhileCarrying", false, "Whether the player can hit blocks and entities while carrying or not");
    let drop_carried_when_hit = boolean(b, "dropCarriedWhenHit", false, "Whether the player drops the carried object when hit or not");
    boolean(b, "useScripts", false, "Use custom Pickup Scripts. Having this set to false, will not allow you to run scripts, but will increase your performance");
    let stackable_entities = boolean(b, "stackableEntities", true, "Allows entities to be stacked on top of each other");
    let entity_size_matters_stacking = boolean(
        b,
        "entitySizeMattersStacking",
        true,
        "Whether entities' size matters when stacking or not. This means that larger entities cannot be stacked on smaller ones",
    );
    strings(
        b,
        "placementStateExceptions",
        &[
            "minecraft:chest[type]",
            "minecraft:stone_button[face]",
            "minecraft:vine[north,east,south,west,up]",
            "minecraft:creeper_head[rotation]",
            "minecraft:glow_lichen[north,east,south,west,up,down]",
            "minecraft:oak_sign[rotation]",
            "minecraft:oak_trapdoor[half]",
        ],
        "Usually all the block state information is retained when placing a block that was picked up. But some information is changed to a modified property, like rotation or orientation. In this list, add additional properties that should NOT be saved and instead be updated when placed. Format: modid:block[propertyname]. Note: You don't need to add an entry for every subtype of a same block. For example, we only add an entry for one type of slab, but the change is applied to all slabs.",
    );
    boolean(b, "pickupPlayers", true, "Whether Players can be picked up. Creative players can't be picked up in Survival Mode");
    let pickup_unbreakable_blocks = boolean(b, "pickupUnbreakableBlocks", false, "Whether players in Survival Mode can pick up unbreakable blocks. Creative players always can.");
    b.pop();

    // CarryConfig$Common$Whitelist
    b.push("whitelist").comment("Whitelist. Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Black---and-Whitelist-Config");
    strings(b, "allowedEntities", &[], "Entities that CAN be picked up (useWhitelistEntities must be true)");
    strings(b, "allowedBlocks", &[], "Blocks that CAN be picked up (useWhitelistBlocks must be true)");
    strings(b, "allowedStacking", &[], "Entities that CAN have other entities stacked on top of them (useWhitelistStacking must be true)");
    b.pop();

    // CarryConfig$Common$Blacklist
    b.push("blacklist").comment("Blacklist. Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Black---and-Whitelist-Config");
    strings(b, "forbiddenTiles", FORBIDDEN_TILES, "Blocks that cannot be picked up");
    strings(b, "forbiddenEntities", FORBIDDEN_ENTITIES, "Entities that cannot be picked up");
    strings(b, "forbiddenStacking", &["minecraft:horse", "minecraft:ender_dragon"], "Entities that cannot have other entities stacked on top of them");
    b.pop();

    // CarryConfig$Common$CustomPickupConditions
    b.push("customPickupConditions").comment("Custom Pickup Conditions. Read about the format here: https://github.com/Tschipp/CarryOn/wiki/Custom-Pickup-Condition-Config");
    strings(b, "customPickupConditionsBlocks", &[], "Custom Pickup Conditions for Blocks");
    strings(b, "customPickupConditionsEntities", &[], "Custom Pickup Conditions for Entities");
    b.pop();

    r.register_config_as(ConfigType::Local, std::mem::take(b), "carryon-common.toml");
    r.on::<LivingIncomingDamage>(Prio::Normal, move |ev, c| player_attack(ev, c, d, *drop_carried_when_hit.get()));
    Arc::new(Common {
        max_distance,
        max_entity_width,
        max_entity_height,
        block_slowness_multiplier,
        entity_slowness_multiplier,
        max_entity_stack_limit,
        heavy_tiles,
        pickup_all_blocks,
        slowness_in_creative,
        heavy_entities,
        hit_while_carrying,
        stackable_entities,
        entity_size_matters_stacking,
        pickup_unbreakable_blocks,
    })
}

/// `CommonEvents.playerAttack`（`LivingIncomingDamageEvent`）→ `CarryOnCommon.onPlayerAttacked`：玩家受伤时，配置
/// `dropCarriedWhenHit` 开着，或者是卡在墙里，把搬着的放下（下一刻放，没搬着东西时那一刻什么也不做）。
fn player_attack(ev: &mut LivingIncomingDamage, c: &mut Ctx, d: Data, drop_carried_when_hit: bool) {
    let Some(p) = ev.entity.player() else { return };
    if drop_carried_when_hit || ev.source == Cause::InWall {
        let s = p.player.attachments.get(d.state).copied().unwrap_or_default();
        c.cmd(d.set_state(State { place: true, ..s }));
    }
}

// ConfigLoaderImpl#buildProperty 的四种

fn boolean(b: &mut ConfigBuilder, id: &str, default: bool, description: &str) -> ConfigValue<bool> {
    b.comment(description).define(id, default)
}

/// 下限都是 0。
fn double(b: &mut ConfigBuilder, id: &str, default: f64, max: f64, description: &str) -> ConfigValue<f64> {
    b.comment(description).define_in_range(id, default, 0.0, max)
}

fn strings(b: &mut ConfigBuilder, id: &str, default: &[&str], description: &str) -> ConfigValue<Vec<String>> {
    b.comment(description).define_list_allow_empty(id, default.iter().map(|s| s.to_string()).collect(), |_: &String| true)
}

/// `CarryConfig$Common$Blacklist.forbiddenTiles`（重复的几项原件里就有）。
#[rustfmt::skip]
const FORBIDDEN_TILES: &[&str] = &[
    "#forge:immovable", "#forge:relocation_not_supported", "#neoforge:immovable", "#neoforge:relocation_not_supported",
    "minecraft:end_portal", "minecraft:piston_head", "#c:relocation_not_supported", "minecraft:end_gateway",
    "minecraft:tall_grass", "minecraft:large_fern", "minecraft:peony", "minecraft:rose_bush", "minecraft:lilac",
    "minecraft:sunflower", "minecraft:*_bed", "minecraft:*_door", "minecraft:big_dripleaf_stem", "minecraft:lily_pad",
    "minecraft:cake", "minecraft:nether_portal", "minecraft:tall_seagrass", "animania:block_trough",
    "animania:block_invisiblock", "colossalchests:*", "ic2:*", "bigreactors:*", "forestry:*", "tconstruct:*", "rustic:*",
    "botania:*", "astralsorcery:*", "quark:colored_bed_*", "immersiveengineering:*", "embers:block_furnace",
    "embers:ember_bore", "embers:ember_activator", "embers:mixer", "embers:heat_coil", "embers:large_tank",
    "embers:crystal_cell", "embers:alchemy_pedestal", "embers:boiler", "embers:combustor", "embers:catalzyer",
    "embers:field_chart", "embers:inferno_forge", "storagedrawers:framingtable", "skyresources:*", "lootbags:*",
    "exsartagine:*", "aquamunda:tank", "opencomputers:*", "malisisdoors:*", "industrialforegoing:*", "minecolonies:*",
    "thaumcraft:pillar*", "thaumcraft:infernal_furnace", "thaumcraft:placeholder*", "thaumcraft:infusion_matrix",
    "thaumcraft:golem_builder", "thaumcraft:thaumatorium*", "magneticraft:oil_heater", "magneticraft:solar_panel",
    "magneticraft:steam_engine", "magneticraft:shelving_unit", "magneticraft:grinder", "magneticraft:sieve",
    "magneticraft:solar_tower", "magneticraft:solar_mirror", "magneticraft:container", "magneticraft:pumpjack",
    "magneticraft:solar_panel", "magneticraft:refinery", "magneticraft:oil_heater", "magneticraft:hydraulic_press",
    "magneticraft:multiblock_gap", "refinedstorage:*", "mcmultipart:*", "enderstorage:*", "betterstorage:*",
    "practicallogistics2:*", "wearablebackpacks:*", "rftools:screen", "rftools:creative_screen", "create:*",
    "magic_doorknob:*", "iceandfire:*", "ftbquests:*", "waystones:*", "contact:*", "framedblocks:*", "securitycraft:*",
    "forgemultipartcbe:*", "integrateddynamics:cable", "mekanismgenerators:wind_generator", "cookingforblockheads:cabinet",
    "cookingforblockheads:corner", "cookingforblockheads:counter", "cookingforblockheads:oven",
    "cookingforblockheads:toaster", "cookingforblockheads:milk_jar", "cookingforblockheads:cow_jar",
    "cookingforblockheads:fruit_basket", "cookingforblockheads:cooking_table", "cookingforblockheads:fridge",
    "cookingforblockheads:sink", "chipped:*", "irons_spellbooks:*", "create*:*", "simple_pipes:*", "libmultipart:*",
    "quark:tiny_potato", "ait:*", "vampirism:*", "extrastorage:*", "relics:researching_table", "sophisticatedstorage:*chest",
    "powah:*", "advancementtrophies:trophy", "mekanismgenerators:heat_generator", "mna:filler_block",
    "create_enchantment_industry:*", "graveyard:*", "immersivepetroleum:*", "tardis:interior_door", "cuffed:*",
    "littletiles:*", "butchersdelight:*", "irons_spellbooks:*", "extended_drawers:*", "functionalstorage:*",
    "sophisticatedstorage:*", "farmersdelight:*", "modern_industrialization:*_cable", "modern_industrialization:item_pipe",
    "modern_industrialization:*_item_pipe", "modern_industrialization:fluid_pipe", "modern_industrialization:*_fluid_pipe",
    "yigd:*", "domum_ornamentum:*", "connectiblechains:*", "cobblemon:*", "snowrealmagic:*", "forbidden_arcanus:black_hole",
    "domum_ornamentum:*", "sgjourney:*", "copycats:*", "expandedstorage:*", "replication:*", "coloreditemframes:*",
    "simulated:*", "aeronautics:*", "aeronautics_bundled:*", "offroad:*", "sable:*", "universal_graves:*",
    "reliable_backpacks:backpack", "quarryplus:*", "fastpaintings:*",
];

/// `CarryConfig$Common$Blacklist.forbiddenEntities`。
#[rustfmt::skip]
const FORBIDDEN_ENTITIES: &[&str] = &[
    "#c:capturing_not_supported", "#c:teleporting_not_supported", "minecraft:end_crystal", "minecraft:ender_dragon",
    "minecraft:ghast", "minecraft:fireball", "minecraft:small_fireball", "minecraft:wither_skull", "minecraft:shulker",
    "minecraft:leash_knot", "minecraft:armor_stand", "minecraft:dragon_fireball", "minecraft:item_frame",
    "minecraft:painting", "minecraft:shulker_bullet", "minecraft:evoker_fangs", "minecraft:glow_item_frame",
    "minecraft:tnt", "minecraft:trident", "minecraft:arrow", "minecraft:spectral_arrow", "minecraft:interaction",
    "minecraft:marker", "minecraft:block_display", "minecraft:item_display", "minecraft:text_display", "minecraft:cushion",
    "animania:hamster", "animania:ferret*", "animania:hedgehog*", "animania:cart", "animania:wagon", "mynko:*",
    "pixelmon:*", "mocreatures:*", "quark:totem", "vehicle:*", "securitycraft:*", "taterzens:npc", "easy_npc:*",
    "bodiesbodies:dead_body", "littletiles:*", "connectiblechains:*", "cobblemon:*", "create:*", "swem:*", "toms_mobs:*",
    "simulated:*", "aeronautics:*", "offroad:*", "coloreditemframes:*",
];
