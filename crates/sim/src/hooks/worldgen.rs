//! 模组的地物：地物类型的登记，读 jar 里的地物、放置和 NeoForge 自带的群系修改器（openspec 变更 mod-worldgen，
//! design.md D1、D7）。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`Registrar::feature_type`] | `DeferredRegister.create(Registries.FEATURE_TYPE, …)` |
//! | [`table`] | 26.3 `worldgen/feature`、`worldgen/placed_feature` 两个注册表，NeoForge `BiomeModifiers.AddFeaturesBiomeModifier`、`RemoveFeaturesBiomeModifier` |
//! | [`spawns`] | NeoForge `BiomeModifiers.AddSpawnsBiomeModifier`、`RemoveSpawnsBiomeModifier` |

use super::Registrar;
use super::entity::{BandLookup, Tags};
use crate::mob::Kind;
use crate::mob::types::{self, Band, BiomeLookup, EntityKey, EntityType, SpawnTable, SpawnerData};
use serde_json::Value;
use std::sync::Arc;
use world::Identifier;
use world::worldgen::{Builder, FeatureCodec, JsonFile, STEPS, Table};

impl Registrar<'_> {
    /// 登记地物类型 `<模组 id>:<path>`：`worldgen/feature/*.json` 的 `type` 是它的，交给 `codec` 解析。
    /// 同一个 id 登记两次由 `build` 报错，报错里含有这个 id。
    pub fn feature_type(&mut self, path: &str, codec: FeatureCodec) {
        let Some(id) = self.own_id("地物类型", path) else { return };
        if self.feature_types.iter().any(|t| t.0 == id) {
            self.errors.push(format!("模组 {}：地物类型 {id} 登记了两次", self.mod_id));
            return;
        }
        self.feature_types.push((id, codec));
    }
}

/// NeoForge 自带的群系修改器类型。
pub(super) fn is_builtin(ty: &str) -> bool {
    ty.starts_with("neoforge:")
}

/// 读一个 jar 目录下的全部 json；读不了的写警告跳过。
fn read(jars: &modjar::Jars, dir: &str) -> Vec<JsonFile> {
    let parse = |f: modjar::DataFile| {
        let at = format!("data/{}/{dir}/{}.json（{}）", f.namespace, f.path, f.jar);
        match serde_json::from_slice(modjar::strip_bom(&f.bytes)) {
            Ok(json) => Some(JsonFile { id: format!("{}:{}", f.namespace, f.path), at, json }),
            Err(e) => {
                world::log::warn(format!("{at} 读不了，跳过：{e}"));
                None
            }
        }
    };
    jars.data_files(dir).into_iter().filter_map(parse).collect()
}

/// 自带修改器问群系时用：五个气候带都算在 `minecraft:is_overworld` 里（带矿石的模组几乎都写它）。不加进
/// [`Band::tags`]：`entity-types` 的规格写着别的标签哪个带都没有。
struct Overworld<'a>(BandLookup<'a>);

impl BiomeLookup for Overworld<'_> {
    fn is_in(&self, tag: &str) -> bool {
        self.0.is_in_with(tag, &["minecraft:is_overworld"])
    }
    fn band(&self) -> Band {
        self.0.band
    }
    fn entity(&self, id: &str) -> Option<EntityKey> {
        self.0.entity(id)
    }
}

/// `HolderSet`：一个 id、`#标签`，或者一串 id；标签按 `tags` 展开成 id。对象写法（`neoforge:any` 之类）引擎不支持。
fn holders(v: &Value, tags: &Tags) -> Result<Vec<String>, String> {
    let one = |v: &Value| v.as_str().map(str::to_string).ok_or_else(|| format!("{v} 这种写法引擎不支持"));
    let list = match v {
        Value::Array(a) => a.iter().map(one).collect::<Result<Vec<_>, _>>()?,
        v => vec![one(v)?],
    };
    let mut out = Vec::new();
    for s in list {
        expand(&s, tags, 0, &mut out)?;
    }
    Ok(out)
}

/// 同 [`holders`]，写法不对、标签找不到的当作空的（建气候带名单时已经写过警告）。
pub(crate) fn holder_ids(v: &Value, tags: &Tags) -> Vec<String> {
    holders(v, tags).unwrap_or_default()
}

fn expand(s: &str, tags: &Tags, depth: u32, out: &mut Vec<String>) -> Result<(), String> {
    let full = |s: &str| if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") };
    let Some(t) = s.strip_prefix('#') else {
        out.push(full(s));
        return Ok(());
    };
    let list = tags.get(&full(t)).ok_or_else(|| format!("标签 {s} 找不到"))?;
    // 引用自己的标签到 16 层为止
    if depth < 16 {
        for v in list {
            expand(v, tags, depth + 1, out)?;
        }
    }
    Ok(())
}

/// 修改器的 `biomes` 里有哪些气候带；一个都没有时写警告。
fn bands(json: &Value, at: &str, tags: &Tags, entities: &[EntityType]) -> Result<Vec<Band>, String> {
    let v = json.get("biomes").ok_or("缺 biomes")?;
    if v.is_object() {
        return Err(format!("biomes 写成 {v}，引擎不支持"));
    }
    let l: Vec<Band> = Band::ALL.into_iter().filter(|&b| types::in_holder_set(&Overworld(BandLookup { band: b, tags, types: entities }), v)).collect();
    if l.is_empty() {
        world::log::warn(format!("群系修改器 {at} 的 biomes {v} 一个气候带都没对上（真实地球没有群系，只认几个群系标签），在真实地球里不起作用"));
    }
    Ok(l)
}

/// `biomes` 里写的群系名和 `#标签`，原样给有群系的世界用（[`Builder::biome_rule`]）。
fn names_of(v: &Value) -> Vec<String> {
    let list = v.as_array().map_or(std::slice::from_ref(v), |a| a);
    list.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// `GenerationStep.Decoration` 的名字 → 序号。
fn step(v: &Value) -> Result<usize, String> {
    v.as_str().and_then(|s| STEPS.iter().position(|n| *n == s)).ok_or_else(|| format!("不认识的步骤 {v}"))
}

/// 读 jar 里的地物、放置和 `neoforge:add_features`、`neoforge:remove_features`，建地物表（`build_all_in` 在注册表建好以后调）。
pub(super) fn table(codecs: &[(Identifier, FeatureCodec)], registry: &world::blocks::Registry, jars: &modjar::Jars) -> Option<Arc<Table>> {
    for f in jars.data_files("worldgen/configured_feature") {
        world::log::warn(format!("data/{}/worldgen/configured_feature/{}.json（{}）不读：26.3 的地物在 worldgen/feature/", f.namespace, f.path, f.jar));
    }
    let (features, placed) = (read(jars, "worldgen/feature"), read(jars, "worldgen/placed_feature"));
    let mut b = Builder::new(registry, codecs, &features, &placed);
    let modifiers = read(jars, "neoforge/biome_modifier");
    if modifiers.is_empty() {
        return None;
    }
    let biomes = super::entity::read_tags(jars, "worldgen/biome");
    let names = super::entity::read_tags(jars, "worldgen/placed_feature");
    // 照 `BiomeModifier.Phase`：全部 ADD 做完再 REMOVE
    for (ty, adding) in [("neoforge:add_features", true), ("neoforge:remove_features", false)] {
        for f in modifiers.iter().filter(|f| f.json.get("type").and_then(|t| t.as_str()) == Some(ty)) {
            let mut run = || -> Result<(), String> {
                let steps: Vec<usize> = match (adding, f.json.get("steps")) {
                    (true, _) => vec![step(f.json.get("step").ok_or("缺 step")?)?],
                    (false, None) => (0..STEPS.len()).collect(),
                    (false, Some(Value::Array(a))) => a.iter().map(step).collect::<Result<_, _>>()?,
                    (false, Some(v)) => vec![step(v)?],
                };
                let list = holders(f.json.get("features").ok_or("缺 features")?, &names)?;
                let bands = bands(&f.json, &f.at, &biomes, &[])?;
                for p in &list {
                    let known = if adding { b.has(p) } else { b.knows(p) };
                    if !known {
                        world::log::warn(format!("群系修改器 {} 里的放置地物 {p} 找不到，跳过这一个", f.at));
                        continue;
                    }
                    b.biome_rule(&names_of(&f.json["biomes"]), &steps, p, adding);
                    for &band in &bands {
                        if adding { b.add(band, steps[0], p) } else { b.remove(band, &steps, p) }
                    }
                }
                Ok(())
            };
            if let Err(e) = run() {
                world::log::warn(format!("群系修改器 {} 用不了，跳过：{e}", f.at));
            }
        }
    }
    b.finish()
}

/// `neoforge:add_spawns`、`neoforge:remove_spawns`、`neoforge:none`；自带的别的类型写警告跳过。
/// 返回这个文件要加的；要删的记进 `gone`，等全部加完再删。
pub(super) fn spawns(ty: &str, json: &Value, at: &str, biomes: &Tags, entity_tags: &Tags, entities: &[EntityType], gone: &mut [Vec<Kind>; 5]) -> Result<[Vec<SpawnerData>; 5], String> {
    let mut added: [Vec<SpawnerData>; 5] = Default::default();
    match ty {
        "neoforge:add_spawns" => {
            let look = |band| Overworld(BandLookup { band, tags: biomes, types: entities });
            let list = SpawnerData::list_from_json(json.get("spawners").ok_or("缺 spawners")?, &look(Band::Cold))?;
            for b in bands(json, at, biomes, entities)? {
                added[b.index()] = list.clone();
            }
        }
        "neoforge:remove_spawns" => {
            let look = BandLookup { band: Band::Cold, tags: biomes, types: entities };
            let mut kinds = Vec::new();
            for id in holders(json.get("entity_types").ok_or("缺 entity_types")?, entity_tags)? {
                match look.entity(&id) {
                    Some(k) => kinds.push(k.kind),
                    None => world::log::warn(format!("群系修改器 {at} 里的实体类型 {id} 引擎里没有，跳过这一个")),
                }
            }
            for b in bands(json, at, biomes, entities)? {
                gone[b.index()].extend(&kinds);
            }
        }
        // 这两种由 [`table`] 做
        "neoforge:none" | "neoforge:add_features" | "neoforge:remove_features" => {}
        _ => return Err(format!("类型 {ty} 引擎还不支持")),
    }
    Ok(added)
}

/// 从建好的名单里去掉 `gone`（`BiomeModifier.Phase.REMOVE`）。
pub(super) fn remove(table: &mut SpawnTable, gone: &[Vec<Kind>; 5]) {
    for (i, g) in gone.iter().enumerate() {
        table.lists[i].retain(|l| !g.contains(&l.0));
        table.added[i].retain(|s| !g.contains(&s.ty.kind));
    }
}
