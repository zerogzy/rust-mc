//! 麻雀的自然生成：群系修改器类型 `farmers_dislikes:climate_spawns`，按引擎的气候带各写一份名单
//! （`data/farmers_dislikes/neoforge/biome_modifier/spawns.json`）。夜里不生成。老鼠不走这里，见 [`super::pest`]。
//!
//! 原件按群系标签加；引擎的气候带里只有寒冷带分得出标签，所以直接问是哪个带。

use modapi::serde_json::Value;
use modapi::{Band, BiomeLookup, EntityKey, Heightmap, Operation, Registrar, SpawnPlacementType, SpawnerData};

/// `spawners` 里各带的名字。
fn name(b: Band) -> &'static str {
    match b {
        Band::Cold => "cold",
        Band::Dry => "dry",
        Band::Cool => "cool",
        Band::Temperate => "temperate",
        Band::Hot => "hot",
    }
}

fn climate_spawns(json: &Value, biome: &dyn BiomeLookup) -> Result<Vec<SpawnerData>, String> {
    let all = json.get("spawners").and_then(Value::as_object).ok_or("climate_spawns 没有 spawners")?;
    if let Some(k) = all.keys().find(|k| Band::ALL.iter().all(|b| name(*b) != k.as_str())) {
        return Err(format!("climate_spawns 的气候带 {k} 不认识"));
    }
    all.get(name(biome.band())).map_or(Ok(Vec::new()), |v| SpawnerData::list_from_json(v, biome))
}

pub fn register(r: &mut Registrar, sparrow: EntityKey) {
    r.biome_modifier_serializer("climate_spawns", climate_spawns);
    r.spawn_placement(sparrow, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, |c| !c.night, Operation::And);
}
