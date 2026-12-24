//! 企鹅的自然生成：群系修改器类型和生成位置规则。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/PenguinSpawn.class、PenguinSpawn$PenguinBiomeModifier.class（`modify`、`makeCodec`）、
//! Waddles$Events.class（`registerSpawnPlacements`）、entity/AdeliePenguinEntity.class 的 `canPenguinSpawn`
//! 改动：群系换成引擎的气候带（mod-entities design.md D11）；生成项和标签照旧从 jar 的
//! `data/waddles/neoforge/biome_modifier/add_penguin_spawn.json`、`tags/worldgen/biome/`、`tags/block/` 读。

use modapi::serde_json;
use modapi::{in_holder_set, BiomeLookup, EntityKey, Heightmap, Operation, Registrar, SpawnCtx, SpawnPlacementType, SpawnerData};

/// `WaddlesTags.PENGUIN_SPAWNABLE_BLOCKS`。
pub const PENGUIN_SPAWNABLE_BLOCKS: &str = "waddles:penguin_spawnable_blocks";

/// `PenguinBiomeModifier.modify`：`Phase.ADD` 时，群系在 `includeBiomes` 里、不在 `excludeBiomes` 里，就 `addSpawn` 每一项。
/// 字段照 `makeCodec`：`includeBiomes`、`excludeBiomes`（`Biome.LIST_CODEC`）、`spawn`（一项或一串）。
fn penguin_biome_modifier(json: &serde_json::Value, biome: &dyn BiomeLookup) -> Result<Vec<SpawnerData>, String> {
    let field = |k: &str| json.get(k).ok_or_else(|| format!("penguin_spawn 没有 {k}"));
    let (include, exclude, spawn) = (field("includeBiomes")?, field("excludeBiomes")?, field("spawn")?);
    let spawners = SpawnerData::list_from_json(spawn, biome)?;
    if in_holder_set(biome, include) && !in_holder_set(biome, exclude) { Ok(spawners) } else { Ok(Vec::new()) }
}

/// `AdeliePenguinEntity.canPenguinSpawn`：脚下的方块在 `PENGUIN_SPAWNABLE_BLOCKS` 里，并且 `isBrightEnoughToSpawn`（亮度大于 8）。
fn can_penguin_spawn(c: &SpawnCtx) -> bool {
    c.below_is(PENGUIN_SPAWNABLE_BLOCKS) && c.light > 8
}

/// 登记群系修改器类型 `waddles:penguin_spawn` 和企鹅的生成位置规则。
pub fn register(r: &mut Registrar, penguin: EntityKey) {
    // PenguinSpawn.BIOME_MODIFIER_SERIALIZERS_DEFERRED.register("penguin_spawn", PenguinBiomeModifier::makeCodec)
    r.biome_modifier_serializer("penguin_spawn", penguin_biome_modifier);
    // Waddles$Events.registerSpawnPlacements：register(ADELIE_PENGUIN, ON_GROUND, MOTION_BLOCKING_NO_LEAVES, canPenguinSpawn, AND)
    r.spawn_placement(penguin, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, can_penguin_spawn, Operation::And);
}
