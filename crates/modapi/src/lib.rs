//! 模组的统一开发接口（openspec 变更 mod-event-bus，design.md D4）。
//!
//! **模组只依赖这个 crate**：模组的 `Cargo.toml` 不直接依赖 `sim`、`world`，共用部分也不依赖 `client`、`gfx`、`audio`
//! （服务器没有图形）。这里不够用时往这里加重新导出，不要在模组里绕过它。Cargo 检查不了这条，由审查守住。
//!
//! 现在重新导出的：
//!
//! - 模组和启动：[`ModDef`]、[`Registrar`]、[`Prio`]、[`Env`]、[`build`]、[`build_all`]、[`Built`]、[`Hooks`]
//! - 注册内容（mod-registry）：[`BlockKey`]、[`ItemKey`]、[`BlockProps`]、[`ItemProps`]、[`Property`]、[`SoundType`]、[`Push`]、[`CreativeTab`]、
//!   方块行为 [`BlockBehaviour`]（形状用 [`StateView`]、[`Box6`]、[`Shapes`]；游戏里调的方法用 [`BlockCtx`]、[`BlockView`]、[`PlaceCtx`]、[`Hit`]、[`InteractionResult`]、[`Player`]；流体 [`FluidState`]），名字 [`Identifier`]
//! - 事件：[`BreakBlock`]、[`BlockDrops`]、[`BlockBroken`]、[`PlaceBlock`]、[`LeftClickBlock`]、[`UseItemOn`]、[`UseItem`]、
//!   [`MobSpawn`]（原因 [`Why`]）、[`MobDrops`]、[`PlayerTick`]、[`LevelLoad`]、[`LevelSave`]、[`LevelUnload`]，以及 [`Event`]、[`Cancel`] 两个 trait
//! - 处理器用的：[`Ctx`]、[`World`]、[`Cmd`]、[`Actor`]、[`Who`]、[`MAX_DEPTH`]
//!
//! 另外（规则解析、匹配用）：物品 [`Stack`]、[`Slot`]，生物种类 [`Kind`]，药水效果 [`Effect`]，坐标 [`IVec3`]、[`DVec3`]，画图用的 [`Vec3`]、[`Mat4`]，方块 [`BlockId`]、[`AIR`]、按名字查方块 [`id_of`]、方块注册表 [`reg`]（名字、标签）。
//!
//! 「现在重新导出的」里事件和处理器用的来自 `sim::hooks`；注册内容的来自 `sim::hooks`、`sim::behavior`、`world::blocks`；后面这些来自 `sim` 和 `world`。

pub use sim::hooks::{
    Actor, AnyKey, AttachData, AttachKey, AttachmentSyncHandler, AttachmentType, Attachments, Holder, Shared, Sources, SyncHolder, SyncPlayer, BlockBroken, BlockDrops, BlockKey, BreakBlock, Built, Cancel, Cmd, Ctx, Env, Event, Hooks, ItemKey, LeftClickBlock, LevelLoad, LevelSave, LevelUnload, MAX_DEPTH, MobDrops, MobSpawn, ModDef, PlaceBlock, PlayerTick, Prio, Registrar, UseItem, UseItemOn, Who, Why, World,
    BlockSource, DispenseFn, OnPlaceFn, build, build_all,
};
pub use sim::behavior::{BlockBehaviour, SignStyle, BlockCtx, Spring, BlockView, Box6, Hit, FluidState, InteractionResult, PlaceCtx, Player, Shapes, StateView, UPDATE_ALL, UPDATE_CLIENTS, UPDATE_IMMEDIATE, UPDATE_INVISIBLE, UPDATE_KNOWN_SHAPE, UPDATE_LIMIT, UPDATE_MOVE_BY_PISTON, UPDATE_NEIGHBORS, UPDATE_SKIP_ON_PLACE, UPDATE_SKIP_SHAPE_UPDATE_ON_WIRE, UPDATE_SUPPRESS_DROPS};
pub use world::Identifier;
/// 主世界的维度（`Level.OVERWORLD`），和各个上下文的 `dimension()` 比。
pub use world::dimension::overworld;
pub use world::blocks::{BlockProps, CreativeTab, ItemProps, OffsetType, Property, Push, SoundType, Support};

pub use glam::{DVec3, IVec3, Mat4, Vec3};
pub use sim::item::{Slot, Stack};
/// 一个世界的附魔：服务端在 `Level::enchantments`，客户端用 [`client::GuiGraphics::enchantments`]。
pub use sim::enchantment::Enchantments;
/// 物品有没有标签 `tag`（照 `ItemStack.is(TagKey)`）；没写命名空间的当 `minecraft`。
/// 引擎的物品标签只有配方用到的和模组带的，别的看同名的方块标签；两边都没有的标签算没有。
pub fn item_tag(s: &Stack, tag: &str) -> bool {
    let tag = tag.strip_prefix("minecraft:").unwrap_or(tag);
    sim::rules::rules().tag(tag).contains(&s.id) || s.id < world::blocks::ITEM_BASE && reg().tag(s.id, tag)
}
pub use sim::mob::Kind;
pub use sim::vitals::Effect;
pub use world::blocks::reg;
pub use world::blocks::ITEM_BASE;
pub use world::{AIR, BlockId, id_of};
pub use sim::vitals::{Food, food, is_food};

/// 实体类型（mod-entities design.md D3）：`EntityType.Builder`、属性、实体类（Goal、食物、幼体、掉落、叫声）、自然生成。
pub use sim::mob::types::{
    Attribute, AttributeSupplier, BiomeLookup, BiomeModifierFn, ClientTick, EntityClass, EntityKey, EntityTypeBuilder, Goal, Heightmap, MobCategory, MobView, Operation, PanicWhen, Sounds, SpawnCtx, SpawnPlacementType, SpawnRule,
    SpawnerData, Band, SpawnTable, in_holder_set,
    DropChances, DifficultyInstance, EquipmentSlot, GroupData, SpawnFinish, check_mob_spawn_rules, check_monster_spawn_rules, check_surface_monsters_spawn_rules,
};
/// 用引擎自带的动物行为（better-animals-plus-mod design.md D1）：`EntityClass::wild`。
pub use sim::mob::kind::{Fodder, Hostile, Shy, Spec, Tame, Voice, Wild};
/// 给原有动物加行为（farmers-dislikes-mod design.md D1）：`Registrar::animal_ext`。
pub use sim::mob::animal::{AnimalExt, Brain, Herd, Moment, Struck};
pub use sim::mob::{Act, Env as Watcher, Used};
/// 一种变成另一种、右键生物时实体类自己做的事（vanilla-extra-variants design.md D2、D3）。
pub use sim::mob::convert::{ConversionTracker, Interaction};
/// 服务端的世界（[`AnimalExt::survey`] 里只读）。
pub use sim::level::Level;
/// 群系修改器的解析函数拿到的 json（[`BiomeModifierFn`]）。
pub use serde_json;
// 物品行为（mod-item-blockentity）
pub use sim::item_behavior::{DispenseConfig, ItemBehaviour, ItemCtx, StackClick, of as item_behaviour};
pub use world::blocks::{ArmorProps, FoodProps, Rarity};
pub use sim::hooks::EquipmentChange;
// 方块实体和通用容器（mod-item-blockentity，design.md D4、D7）
pub use sim::block_entity::{BlockEntityType, OpenerFn};

// mod-interaction-events：交互事件（design.md D1）
/// 种田的事件（farmers-dislikes-mod design.md D4）。
pub use sim::hooks::{BellRing, BonemealEvent, ComposterExtract, FarmlandRandomTick};
pub use sim::hooks::{AttackEntity, BreakSpeed, DeathSource, EntityInteract, ItemEntityPickupPost, ItemEntityPickupPre, ItemToss, LevelChange, NearItem, NearbyItems, PickupXp, UseItemFinish, XpChange, Living, LivingDamagePost, LivingDamagePre, LivingDeath, LivingExperienceDrop, LivingIncomingDamage, PlayerClone, TriState};
pub use sim::mob::{Mob, flag as mob_flag, kind_of};
pub use sim::damage_type::{By, DamageType, Scaling, Typed, intern as intern_damage_type};
pub use sim::vitals::Cause;
// mod-interaction-events：世界访问的命令、客户端到服务端的消息（design.md D11、D12）
pub use sim::hooks::{MobSnap, Payload};
// carryon-logic：把方块、生物带走再放回来（design.md D1～D5）
pub use sim::hooks::{BlockSnapshot, Hands};
// curios-mod：给玩家加格子（design.md D1、D2）
pub use sim::hooks::{ExtraSlots, SlotTable, SlotType};
// effortless-mod：模组自己做一批改动（design.md D4）
pub use sim::hooks::{EditCx, PlayerItems};
pub use sim::mob::Pickup;
pub use sim::hooks::{LevelTick, MobsCx};
/// 在 [`Cmd::Edit`]、每刻事件的预演里照玩家的样子选点、放、挖、用方块用得着的（effortless-mod design.md D4）：
/// 模块的分法照引擎里的，用的时候 `use modapi::building::{sim, world}`。
pub mod building {
    pub mod sim {
        pub use sim::Aabb;
        /// 自己放、自己长的方块重写引擎的哪几样（`BlockBehaviour::overrides`），门的那一组声音和材质。
        pub mod behavior {
            pub use sim::behavior::{DoorSet, over};
        }
        pub mod collide {
            pub use sim::collide::{pick_block, pick_fluid};
        }
        pub mod item {
            pub use sim::item::{Name, Slot, Stack, damage_per_block, dye_color, item_tags, max_stack, name, origin, put, weapon};
        }
        pub mod level {
            pub use sim::level::{Event, slot_count};
        }
        pub mod place {
            pub use sim::place::{Edits, Use, dir_of};
        }
        pub mod anvil {
            pub use sim::anvil::forge;
        }
        pub mod player {
            pub use sim::player::{GameMode, Player};
        }
        pub mod rules {
            pub use sim::rules::{can_harvest, mine_speed};
        }
        pub mod turn {
            pub use sim::turn::{mirror_state, rotate_state};
        }
        pub mod uses {
            pub use sim::uses::{Did, Hand};
        }
        pub mod vitals {
            pub use sim::vitals::Cause;
        }
    }
    pub mod world {
        pub use world::{AIR, BlockId, name_of};
        pub mod blocks {
            pub use world::blocks::{ITEM_BASE, flag, reg};
        }
        pub mod fast {
            pub use world::fast::{Map, Set};
        }
    }
}
/// 自己算命中用得着的（pointblank-mod）：射线、碰撞箱、生物、能写的世界。用在 [`Cmd::EditMobs`]、每刻末尾的 [`LevelTick`] 里。
pub mod combat {
    pub use sim::Aabb;
    pub use sim::collide::{BlockHit, Blocks, cast};
    pub use sim::fluid::{fluid_of, height as fluid_height};
    pub use sim::hooks::Players;
    pub use sim::mob::{Mobs, is_player};
    pub use sim::place::Edits;
}
/// 地图物品的图（`MapItemSavedData`）。
pub use sim::level::BlockEntity;
/// 这个状态带不带方块实体（`BlockState.hasBlockEntity`）。
pub use sim::level::has_entity_at as has_block_entity;
/// 方向的编号和算法（`Direction`）：0..6 是东、西、上、下、南、北。
pub mod dir {
    pub use sim::place::{DOWN, E, N, S, UP, W, ccw, cw, dir_named, dir_of, facing_of, from_yaw, vec};
    pub use world::blocks::{DIR_NAMES, opposite};
    /// 按 `facing`、`axis`、四面的属性顺时针转几个 90°，方块自己的 `rotate` 用得着时调它。
    pub use world::turn::rotate_state as turn_state;
}
// mod-effects-particles：状态效果、粒子、爆炸（design.md D2、D8、D9）
pub use sim::alchemy::{self, Potion, PotionContents};
pub use sim::item::{is_water_bottle, water_bottle};
pub use sim::effect::{EffectCtx, EffectTarget, MobEffect, MobEffectCategory, MobEffectInstance, MobEffectProps, Removed, is_instantaneous};
pub use sim::hooks::ExplosionInteraction;
pub use sim::particle::{ParticleCmd, ParticleType};
// mod-menus：菜单类型（design.md D1）
pub use sim::menu::{MenuKey, MenuLogic, MenuSlot, MenuType, MenuTypes, MoveTo, QuickMoveFn, SlotAt};
// vanilla-extra-villagers：对着生物的菜单（design.md D9）
pub use sim::entity_menu::{EntityMenu, EntityMenuCtx, MenuItems};
// vanilla-extra-cartography：对着方块的合成菜单、锁住的地图（design.md D1～D3）
pub use sim::block_menu::BlockMenu;
pub use sim::map::{MAX_SCALE as MAX_MAP_SCALE, Map, is_map};
pub use sim::rules::{LOCK as MAP_LOCK, ZOOM as MAP_ZOOM, map_id};
// mod-menus：方块实体自己的数据、每刻（D4、D5），物品能力和比较器（D7、D8）
pub use sim::block_entity::{BlockEntityData, Extra, Tag, TickerFn};
pub use sim::capability::{ComparatorCtx, HandlerCtx, HandlerView, ItemHandler, ItemProvider, ItemStacksHandler};
// vanilla-extra-villagers：兴趣点（design.md D1～D5）
pub use sim::mob::poi::{Occupancy, PoiKey, PoiManager, PoiRecord, PoiType, PoiTypes};
/// 原版的 `Brain`：记忆、感应器、行为、活动、作息（design.md D6～D8），登记用 `EntityClass::brain`。
/// 单独一个模块：这里的 `Brain`、`WalkTarget` 和上面引擎自己的重名。
pub use sim::mob::brain_ai as brain;
pub use sim::trading;
// mod-config-commands：配置和指令
pub use sim::hooks::PlayerLoggedIn;
pub use sim::hooks::command::ChatFormatting;
// ftb-essentials-mod：指令要用的服务端接口（design.md D2）
pub use sim::collide::BlockHit;
pub use sim::hooks::server::{Abilities, LevelCtx, NetworkStack, SavedStacks, ServerView, VanillaMenu};
pub use sim::player::GameMode;
pub use sim::hooks::command::{self, ArgumentType, CommandBuilder, CommandContext, CommandDispatcher, CommandError, CommandSource, PermissionLevel, PlayerRef, Text, argument, literal};
pub use sim::hooks::config::{ConfigBuilder, ConfigEnum, ConfigNumber, ConfigSetting, ConfigSpec, ConfigType, ConfigValue};
/// 往日志里写一条警告（`Logger.warn`）。
pub use world::log::warn;
// mod-item-actions：物品的使用、吃完、提示文字，方块的旋转镜像（design.md D1、D5、D6、D8）
pub use sim::item_use::{FinishUse, GRAY, HoverArg, HoverText, ItemUse, ReleaseUse};
// kaleidoscope-tavern-mod：扔出去的物品和喷溅、方块的 `animate_tick`、效果带的玩家属性
pub use sim::behavior::Animate;
pub use sim::cloud::Cloud;
pub use sim::thrown::{SplashEffect, Thrown, ThrownHit, Touch, Touched, splash};
/// 玩家的属性（效果的 [`MobEffectProps::attribute_modifier`]）；生物的是 [`Attribute`]。
pub use sim::attribute::Attribute as PlayerAttribute;
pub use sim::turn::{Mirror, Rotation};
// mod-entity-ai：Goal、实体字段、属性修饰符（design.md D1、D6、D8）
pub use sim::mob::ai::{EntityRef, EntityView, Flags, GoalBehaviour, GoalCtx, RunningGoal, TargetType, WalkTarget, reduced_tick_delay, HurtByTargetGoal, MeleeAttackGoal, NearestAttackableTargetGoal, RangedBowAttackGoal, bow_power_for_time};
/// `EntitySpawnReason`、`Difficulty`（vanilla-extra-mobs design.md D4）
pub use sim::hooks::Why as EntitySpawnReason;
pub use sim::gamerules::{Difficulty, Rule};
pub use sim::mob::attributes::{AttributeModifier, ModifierOperation};
pub use sim::mob::ext::EntityFields;
// passable-foliage-mod：按标签去掉实体碰撞、实体在方块里的回调（`Registrar::no_collision_blocks`，design.md D1、D2）
pub use sim::entity_inside::{EntityInsideFn, InsideCtx, InsideEntity};
// better-days-mod：时间走多快、睡觉怎么过夜（`Registrar::time_service`，design.md D2）
pub use sim::hooks::{TimeCtx, TimeService};
/// 玩家的移动和给玩家的扩展（parcool-mod design.md D1）：`Registrar::player_extension`。这里的 `Player` 是玩家本身，不是方块行为里那个。
pub mod player {
    pub use sim::collide;
    pub use sim::player::ext::{DynBlocks, ExtParticle, ExtSlot, PlayerExt};
    pub use sim::player::{GameMode, Keys, Options, Player, Pose, WALKING_SPEED, WIDTH};
    pub use world::blocks::flag;
}
pub use world::STONE;
// mod-worldgen：地物类型（`Registrar::feature_type`，design.md D1）
pub use world::worldgen::{Feature, FeatureCodec, FeatureLookup, RandomSource, WorldGenLevel};
/// 区块生成器和世界预设（vanilla-terrain design.md D4）：`Registrar::chunk_generator`、`world_preset`，老名字用
/// `chunk_generator_alias`、`world_preset_alias`。后面几组是写生成器用得着的现成东西（earth-mod design.md D8）。
pub mod generator {
    pub use world::climate::{Band, Climate};
    pub use world::generated::{Generated, Set as FeatureSet};
    pub use world::generator::{ChunkGenerator, DimensionType, GeneratorContext, GeneratorFactory, LevelStem, Loading, Registry as GeneratorRegistry};
    pub use world::terrain_gen::{Ground, Terrain};
    pub use world::{Column, LevelHeight};
    // 堆出一列、放矿和模组的地物
    pub use world::terrain_gen::{biome, buried, layered};
    pub use world::worldgen::bands::{BandFeatures, BandOres, write_features};
    pub use world::{SECTIONS_PER_COLUMN, WORLD_HEIGHT, idx};
    pub use world::worldgen::{Table, VEGETAL};
    // 树：形状、枝干方块、按坐标算的随机数；远景的树冠
    pub use world::lod::{Crown, TopOverrides, is_leaf};
    pub use world::{branch, trees};
    // 常用方块、方块的标志、草木颜色图
    pub use world::blocks::flag;
    pub use world::visual::visuals;
    pub use world::{DIRT, GRASS, SAND, STONE};
}
/// 把地形画成地图用得着的（diorama-mod design.md D4）：模块的分法照引擎里的，用的时候 `use modapi::mapping as world`。
pub mod mapping {
    pub use world::{AIR, BlockId, Column, GRASS, branch, idx, reg};
    pub mod blocks {
        pub use world::blocks::{Box6, DIR_VEC, flag};
    }
    pub mod fast {
        pub use world::fast::Map;
    }
    pub mod height {
        pub use world::height::uncell;
    }
    pub mod lod {
        pub use world::lod::{TopOverrides, canopy};
    }
    pub mod stream {
        pub use world::stream::{ColumnEdits, opened};
    }
    pub mod terrain_gen {
        pub use world::terrain_gen::{Ground, Terrain};
    }
    pub mod tint {
        pub use world::tint::{BIOME_TEXEL, PLAIN_WATER, biome_area};
    }
    pub mod trees {
        pub use world::trees::{Kind, STAGES, shape};
    }
    pub mod visual {
        pub use world::visual::{BIG, Look, Quad, Visuals, mflag, qflag, version, visuals};
    }
}
/// 接管树怎么长、怎么倒（trees-mod design.md D3）：`Registrar::tree_rules`。
pub mod trees {
    pub use sim::hooks::TreeRules;
    pub use sim::level::{Event, Kind as BlockKind, View, kind};
    pub use sim::place::{DOWN, Edits, vec};
    pub use sim::rules::Loot;
    pub use sim::timber::{Timber, volume};
    pub use world::fast::{Map, Set};
    pub use world::{branch, trees};
}
// mod-fluids：流体的登记（design.md D2），画面在 [`client::fluid`]
pub use world::blocks::{FluidDef, FluidKey, FluidMover, FluidProps, FluidTypeKey, FluidTypeProps};
// mod-recipes-loot：配方类型、战利品修改器、规则表
pub use sim::loot::{LootCx, LootModifier};
pub use sim::recipes::{Recipe, RecipeCx, RecipeHolder, RecipeType};
pub use sim::rules::{Ids, rules};
/// 配方表里的一条（`rules().book`）：原版的和模组 jar 的，合成和熔炼都在里面（jei-mod design.md D2）。
pub use sim::rules::Recipe as BookRecipe;
/// 物品组件（26.3 `ItemStack` 的 `DataComponentPatch`）和里面的值（sophisticatedbackpacks-mod design.md D2）。
pub mod components {
    pub use sim::commands::nbt::{Compound, Tag};
    /// `load`、`save`：补丁和存档里的 SNBT 互换。
    /// `to_nbt`、`from_nbt`：和命令的 NBT 互换。
    pub use sim::components::{Comps, Patch, apply, from_nbt, get, load, patch, save, to_nbt, unnamed};
}
/// 客户端扩展点（mod-client-ui）。
pub mod client;
pub mod plugin;
/// 模组消息（mod-payloads）。
pub mod payload;
