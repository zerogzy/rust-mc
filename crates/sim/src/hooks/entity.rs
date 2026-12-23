//! 模组注册实体类型（openspec 变更 mod-entities，design.md D2、D3、D6、D11）。
//!
//! | 方法 | 照的原件 |
//! |---|---|
//! | [`Registrar::entity_type`] | `DeferredRegister.Entities#registerEntityType` / `EntityType.Builder.build(key)` |
//! | [`Registrar::entity_attributes`] | NeoForge `EntityAttributeCreationEvent.put` |
//! | [`Registrar::spawn_egg_item`] | `ITEMS.registerItem(name, p -> new SpawnEggItem(p.spawnEgg(type)))` |
//! | [`Registrar::creative_tab_accept`] | NeoForge `BuildCreativeModeTabContentsEvent.accept`（只接了 `minecraft:spawn_eggs`） |
//! | [`Registrar::biome_modifier_serializer`] | NeoForge `NeoForgeRegistries.Keys.BIOME_MODIFIER_SERIALIZERS` |
//! | [`Registrar::spawn_placement`] | NeoForge `RegisterSpawnPlacementsEvent.register` |

use super::{ItemKey, Registrar};
use crate::mob::types::{AttributeSupplier, BiomeModifierFn, EntityKey, EntityType, EntityTypeBuilder, Heightmap, Operation, SpawnPlacementType, SpawnRule};
use world::Identifier;
use world::blocks::ItemProps;

/// 这次初始化里注册的实体类型和相关登记，`build` 结束时检查、换算（`Registrar` 的字段）。
#[derive(Default)]
pub(super) struct Pending {
    pub(super) types: Vec<PendingType>,
    /// 加到刷怪蛋物品页末尾的物品，按登记顺序。
    pub(super) tab_eggs: Vec<ItemKey>,
    /// 群系修改器类型：(全名, 解析函数)。
    pub(super) modifiers: Vec<(Identifier, BiomeModifierFn)>,
    /// `finish` 换算好的类型表，`build_all` 交给 `Built`。
    pub(super) done: Vec<EntityType>,
}

pub(super) struct PendingType {
    pub(super) id: Identifier,
    pub(super) mod_id: &'static str,
    pub(super) builder: EntityTypeBuilder,
    /// 登记过几次属性、最后一次的值。
    pub(super) attributes: (u32, Option<AttributeSupplier>),
    pub(super) eggs: Vec<Identifier>,
    pub(super) placement: Option<SpawnRule>,
}

impl Registrar<'_> {
    /// 注册实体类型 `<模组 id>:<path>`。编号接在原有 23 种后面（design.md D2）；路径不合法、重名由 `build` 报错，
    /// 这时返回 [`EntityKey::NONE`]。
    pub fn entity_type(&mut self, path: &str, builder: EntityTypeBuilder) -> EntityKey {
        let _ = (path, builder);
        todo!("mod-entities 第 4 组")
    }

    /// 登记类型的默认属性（`EntityAttributeCreationEvent.put`）。没登记、登记两次由 `build` 报错。
    pub fn entity_attributes(&mut self, ty: EntityKey, attributes: AttributeSupplier) {
        let _ = (ty, attributes);
        todo!("mod-entities 第 4 组")
    }

    /// 注册刷怪蛋物品 `<模组 id>:<path>`，对应类型 `ty`（`new SpawnEggItem(props.spawnEgg(ty))`）。
    pub fn spawn_egg_item(&mut self, path: &str, props: ItemProps, ty: EntityKey) -> ItemKey {
        let _ = (path, props, ty);
        todo!("mod-entities 第 5 组")
    }

    /// 把物品加到原版物品页 `tab` 的末尾（`BuildCreativeModeTabContentsEvent.accept`）。只认 `minecraft:spawn_eggs`，
    /// 别的页名由 `build` 报错，报错里有页名。
    pub fn creative_tab_accept(&mut self, tab: &str, item: ItemKey) {
        let _ = (tab, item);
        todo!("mod-entities 第 5 组")
    }

    /// 登记群系修改器类型 `<模组 id>:<path>`：修改器文件的 `type` 是它的，交给 `f`（design.md D11）。
    pub fn biome_modifier_serializer(&mut self, path: &str, f: BiomeModifierFn) {
        let _ = (path, f);
        todo!("mod-entities 第 11 组")
    }

    /// 登记类型的生成位置规则（`RegisterSpawnPlacementsEvent.register`）。放置类型、高度图只存着（design.md Non-Goals 16）。
    pub fn spawn_placement(&mut self, ty: EntityKey, placement: SpawnPlacementType, heightmap: Heightmap, rule: SpawnRule, op: Operation) {
        let _ = (ty, placement, heightmap, rule, op);
        todo!("mod-entities 第 11 组")
    }
}

/// 所有模组初始化完以后（还在 `during_init` 里）：检查登记、换算成类型表的项放进 `r.entities.done`（design.md D2、D4）。
/// 出错的写进 `r.errors`。
pub(super) fn finish(r: &mut Registrar) {
    let p = &r.entities;
    if p.types.is_empty() && p.tab_eggs.is_empty() && p.modifiers.is_empty() {
        return;
    }
    todo!("mod-entities 第 4 组")
}
