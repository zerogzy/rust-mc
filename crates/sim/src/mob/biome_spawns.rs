//! 每个群系的自然生成名单（openspec 变更 vanilla-biome-spawns，design.md D1、D2）。没有群系的世界不用它，见 [`super::kind::locals`]。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`BiomeSpawns`] | 26.3 `MobSpawnSettings`，每个群系一份 |
//! | [`SpawnModifiers`] | NeoForge 26.3 `BiomeModifiers.AddSpawnsBiomeModifier`、`RemoveSpawnsBiomeModifier`，和模组自己登记的 `BiomeModifier` |

use super::kind::Kind;
use super::types::{self, Band, BiomeLookup, BiomeModifierFn, EntityKey, EntityType, MobCategory, SpawnerData};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use world::biome::{Biomes, SpawnEntry};
use world::{BiomeKey, Identifier};

/// 名单里的一项。
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// 实体类型全名。
    pub id: String,
    /// None = 引擎没有这种生物：占着权重，抽中时什么也不放（design.md D2）。
    pub kind: Option<Kind>,
    pub weight: u32,
    /// 一群最少、最多几只。
    pub count: [u32; 2],
}

impl Entry {
    pub(super) fn new(e: &SpawnEntry, types: &[EntityType]) -> Self {
        Self { id: e.kind.clone(), kind: find_entity(types, &e.kind).map(|k| k.kind), weight: e.weight, count: e.count }
    }
}

/// 一个群系的名单。
#[derive(Clone, Debug)]
pub struct Lists {
    by: [Vec<Entry>; MobCategory::ALL.len()],
    /// (种类, `charge`, `energy_budget`)，只有引擎认识的。
    costs: Vec<(Kind, f64, f64)>,
    /// `creature_world_gen_spawn_probability`。
    pub probability: f32,
}

impl Lists {
    /// `MobSpawnSettings.getMobsToSpawn`。
    pub fn of(&self, c: MobCategory) -> &[Entry] {
        &self.by[c as usize]
    }

    /// `MobSpawnSettings.getMobSpawnCost`：(`charge`, `energy_budget`)。
    pub fn cost(&self, k: Kind) -> Option<(f64, f64)> {
        self.costs.iter().find(|c| c.0 == k).map(|c| (c.1, c.2))
    }
}

/// 全部群系的名单，连着它是由哪份群系数据建的。
pub struct BiomeSpawns {
    pub biomes: Arc<Biomes>,
    map: HashMap<BiomeKey, Lists>,
    /// 这个分类在哪个群系里都没有引擎认识的种类时是 false：整个分类不用试。
    used: [bool; MobCategory::ALL.len()],
    /// 有没有哪个群系写了 `spawn_costs`（引擎认识的种类）。
    pub has_costs: bool,
}

/// 读进来的全部群系修改器，等有了群系再逐个群系问。
#[derive(Default)]
pub struct SpawnModifiers {
    /// (出处, 内容, 模组登记的解析函数；NeoForge 自带的类型是 None)，照文件的次序。
    pub(crate) list: Vec<(String, Value, Option<BiomeModifierFn>)>,
    pub(crate) entity_tags: HashMap<String, Vec<String>>,
}

static MODIFIERS: OnceLock<SpawnModifiers> = OnceLock::new();

pub(crate) fn install(m: SpawnModifiers) -> Result<(), String> {
    MODIFIERS.set(m).map_err(|_| "群系修改器已经装过了（冻结），不能再装".to_string())
}

/// 实体类型的分类；原有的 8 种都是 `creature`。
pub fn category(k: Kind) -> MobCategory {
    types::get(k).map_or(MobCategory::Creature, |t| t.builder.category)
}

/// 实体类型全名 → 键。
pub(crate) fn find_entity(types: &[EntityType], id: &str) -> Option<EntityKey> {
    let parsed = Identifier::parse(id).ok()?;
    if let Some(t) = types.iter().find(|t| t.id == parsed) {
        return Some(EntityKey { id: parsed, kind: t.kind });
    }
    let name = id.strip_prefix("minecraft:")?;
    Kind::named(name).filter(|k| k.is_builtin()).map(|kind| EntityKey { id: parsed, kind })
}

/// 一个真正的群系回答修改器的问题。
struct RealBiome<'a> {
    biomes: &'a Biomes,
    key: BiomeKey,
    types: &'a [EntityType],
}

impl BiomeLookup for RealBiome<'_> {
    fn is_in(&self, tag: &str) -> bool {
        self.biomes.is(self.key, tag)
    }
    fn band(&self) -> Band {
        Band::of(&self.biomes.climate(self.key, 0, 0), 64)
    }
    fn entity(&self, id: &str) -> Option<EntityKey> {
        find_entity(self.types, id)
    }
}

impl BiomeSpawns {
    /// 用装上的修改器和实体类型建；同一份群系数据只建一次。
    pub fn installed(biomes: &Arc<Biomes>) -> Arc<Self> {
        static LAST: Mutex<Option<Arc<BiomeSpawns>>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = last.as_ref().filter(|s| Arc::ptr_eq(&s.biomes, biomes)) {
            return s.clone();
        }
        let none = SpawnModifiers::default();
        let s = Arc::new(Self::build(biomes, MODIFIERS.get().unwrap_or(&none), types::all()));
        *last = Some(s.clone());
        s
    }

    pub fn build(biomes: &Arc<Biomes>, modifiers: &SpawnModifiers, types: &[EntityType]) -> Self {
        let kind = |id: &str| find_entity(types, id).map(|k| k.kind);
        let category = |k: Kind| types.iter().find(|t| t.kind == k).map_or(MobCategory::Creature, |t| t.builder.category);
        let mut map = HashMap::new();
        for key in biomes.keys() {
            let raw = &biomes.get(key).expect("keys 里的群系").spawns;
            let mut lists = Lists { by: Default::default(), costs: Vec::new(), probability: raw.probability };
            for (c, list) in &raw.lists {
                let Some(c) = MobCategory::named(c) else {
                    world::log::warn(format!("群系 {} 的生成名单里有不认识的分类 {c}，跳过", key.name()));
                    continue;
                };
                lists.by[c as usize] = list.iter().map(|e| Entry::new(e, types)).collect();
            }
            lists.costs = raw.costs.iter().filter_map(|c| Some((kind(&c.0)?, c.1, c.2))).collect();
            map.insert(key, lists);
        }
        // `BiomeModifier.Phase`：全部 ADD 做完再 REMOVE
        for (at, json, parse) in &modifiers.list {
            for (&key, lists) in &mut map {
                let biome = RealBiome { biomes, key, types };
                match added(json, *parse, &biome) {
                    Ok(list) => {
                        for s in list {
                            let entry = Entry { id: s.ty.id.to_string(), kind: Some(s.ty.kind), weight: s.weight, count: [s.min_count as u32, s.max_count as u32] };
                            lists.by[category(s.ty.kind) as usize].push(entry);
                        }
                    }
                    Err(e) => {
                        world::log::warn(format!("群系修改器 {at} 解析不了，跳过：{e}"));
                        break;
                    }
                }
            }
        }
        for (_, json, _) in modifiers.list.iter().filter(|m| m.2.is_none() && m.1["type"] == "neoforge:remove_spawns") {
            let gone = crate::hooks::holder_ids(&json["entity_types"], &modifiers.entity_tags);
            for (&key, lists) in &mut map {
                if types::in_holder_set(&RealBiome { biomes, key, types }, &json["biomes"]) {
                    lists.by.iter_mut().for_each(|l| l.retain(|e| !gone.contains(&e.id)));
                }
            }
        }
        let used = std::array::from_fn(|c| map.values().any(|l| l.by[c].iter().any(|e| e.kind.is_some() && e.weight > 0)));
        let has_costs = map.values().any(|l| !l.costs.is_empty());
        Self { biomes: biomes.clone(), map, used, has_costs }
    }

    pub fn get(&self, b: BiomeKey) -> Option<&Lists> {
        self.map.get(&b)
    }

    pub fn used(&self, c: MobCategory) -> bool {
        self.used[c as usize]
    }
}

/// 一个修改器给这个群系加的（`Phase.ADD`）。
fn added(json: &Value, parse: Option<BiomeModifierFn>, biome: &dyn BiomeLookup) -> Result<Vec<SpawnerData>, String> {
    if let Some(parse) = parse {
        return parse(json, biome);
    }
    if json["type"] != "neoforge:add_spawns" || !types::in_holder_set(biome, &json["biomes"]) {
        return Ok(Vec::new());
    }
    SpawnerData::list_from_json(json.get("spawners").ok_or("缺 spawners")?, biome)
}
