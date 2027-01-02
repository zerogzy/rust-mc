//! 一局里除了主世界还有哪些世界（openspec 变更 level-set，design.md D4）。
//!
//! 照 26.3 的 `WorldDimensions.bake`、`keysInOrder`、`LevelStem.CODEC`；存档里读不出来的跳过，照 NeoForge 的
//! `LenientUnboundedMapCodec`。

use modjar::pack::Pack;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use world::Identifier;
use world::dimension::overworld;
use world::generated::Generated;
use world::generator::{self, DimensionType, LevelStem};
use world::terrain_gen::Terrain;

/// 一个维度的写法（数据包的 `dimension` 文件、`world.json` 的 `dimensions`）和读出来的样子。
#[derive(Clone, Debug)]
pub struct Stem {
    pub id: Identifier,
    /// `{"type": …, "generator": …}`，原样。
    pub json: Value,
    pub stem: LevelStem,
    /// 只有存档里有：建不出来时跳过，不算错。
    pub saved: bool,
}

/// 主世界以外的一个世界：怎么写的，建好的地形。
pub struct Other {
    pub id: Identifier,
    /// 原样的写法（[`Stem::json`]）。
    pub json: Value,
    /// 维度类型在 `terrain.stem().dimension`。
    pub terrain: Arc<Terrain>,
    pub(super) files: super::save::Files,
}

/// 新世界的预设里带的，或者存档里记着的。
#[derive(Clone, Copy)]
pub enum Known<'a> {
    Preset(&'a [(Identifier, Value)]),
    Saved(&'a Map<String, Value>),
}

/// 合起来的全部维度。
pub struct Stems {
    /// 照建世界的次序。主世界只有数据包写了才在里面，排第一个；没有就照预设或存档。
    pub all: Vec<Stem>,
    /// 存进 `world.json` 的名单：和数据包合起来以前的，数据包加的、盖掉的不在里面（`MinecraftServer` 存的也是没合过的）。
    pub keep: Map<String, Value>,
}

/// 把数据包的和 `known` 合起来。`known` 里写了主世界的不看，它另有地方记。`packs` 后面的盖掉前面的。
/// 数据包、预设里的读不出来时报错；存档里的写一条日志跳过，也不再记着。没有官方 jar 时分不清是不是真的读不出来，全部记着。
pub fn stems(known: Known, packs: &[world::PackAt], jar: Option<&Path>) -> Result<Stems, String> {
    let packs: Vec<Pack> = packs
        .iter()
        .filter_map(|p| Pack::open_at(p).inspect_err(|e| world::log::warn(format!("{e}，跳过"))).ok())
        .collect();
    let types = Types { packs: &packs, jar, official: Default::default(), known: Default::default() };
    let mut files: BTreeMap<Identifier, (&Pack, String)> = BTreeMap::new();
    for p in &packs {
        for (id, file) in p.data("dimension", ".json") {
            files.insert(Identifier::parse(&id).map_err(|e| e.0)?, (p, file));
        }
    }
    let mut all = Vec::new();
    for (id, (pack, file)) in files {
        let json = parse(pack, &file).map_err(|e| format!("维度 {id}：{e}"))?;
        if json.get("neoforge:conditions").is_some_and(|c| c.as_array().is_none_or(|l| !l.is_empty())) {
            world::log::warn(format!("数据包里的维度 {id} 写了 neoforge:conditions，还不支持，跳过"));
            continue;
        }
        all.push(types.stem(id, json, false)?);
    }
    let (list, saved): (Vec<(&str, &Value)>, bool) = match known {
        Known::Preset(l) => (l.iter().map(|(id, v)| (id.as_str(), v)).collect(), false),
        Known::Saved(l) => (l.iter().map(|(name, v)| (name.as_str(), v)).collect(), true),
    };
    let mut keep = Map::new();
    for (name, json) in list {
        let read = |keep: &Map<String, Value>| {
            let id = Identifier::parse(name).map_err(|e| e.0)?;
            if id == overworld() {
                return Ok(None);
            }
            // `cave` 和 `minecraft:cave` 是同一个
            if keep.contains_key(id.as_str()) {
                return Err(format!("维度 {id} 写了两次"));
            }
            types.stem(id, json.clone(), saved).map(Some)
        };
        match read(&keep) {
            Ok(None) => {}
            Ok(Some(s)) => {
                keep.insert(s.id.as_str().into(), json.clone());
                if all.iter().all(|o| o.id != s.id) {
                    all.push(s);
                }
            }
            Err(e) if saved => skipped(&e),
            Err(e) => return Err(e),
        }
    }
    if let (Known::Saved(l), None) = (known, jar) {
        keep = l.clone();
    }
    // 主世界、下界、末地在前，其余照现在的次序（`keysInOrder`）
    all.sort_by_key(|s| ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"].iter().position(|n| *n == s.id.as_str()).unwrap_or(3));
    Ok(Stems { all, keep })
}

/// 存档里的一个维度这次没有，`why` 里有它的 id。
fn skipped(why: &str) {
    world::log::warn(format!("存档里的维度这次不开，它的文件留着：{why}"));
}

/// 给 `stems`（没有主世界）各建地形，照原来的次序。建不出来的跳过，写日志。
pub(super) fn build(stems: Vec<Stem>, preset: Identifier, seed: i64, packs: &[world::PackAt], jar: Option<&Path>, save: Option<&super::save::Save>) -> Result<Vec<Other>, String> {
    let mut out = Vec::new();
    for s in stems {
        let mut files = save.map(|sv| sv.read_other(s.id)).transpose()?.unwrap_or_default();
        let bare = files.data.as_ref().map_or(&[][..], |d| d.bare.as_slice());
        let flat = s.stem.generator == generator::flat_id();
        let generated = files.generated.get_or_insert_with(|| {
            if flat || files.edits.is_empty() { Generated::default() } else { Generated::legacy(files.edits.keys().copied()) }
        });
        match super::save::terrain(preset, s.stem, seed, bare, generated, packs, jar) {
            Ok(terrain) => {
                if !files.biomes.is_empty() {
                    terrain.generator().load_biomes(&files.biomes);
                }
                if !flat {
                    generated.set_current(terrain.feature_set());
                }
                out.push(Other { id: s.id, json: s.json, terrain, files });
            }
            Err(e) if s.saved => skipped(&format!("维度 {}：{e}", s.id)),
            Err(e) => world::log::warn(format!("维度 {} 的地形还生成不了，这次不开：{e}", s.id)),
        }
    }
    Ok(out)
}

fn parse(p: &Pack, file: &str) -> Result<Value, String> {
    let b = p.read(file).ok_or_else(|| format!("读不出 {file}"))?;
    serde_json::from_slice(&b).map_err(|e| format!("{file} 不是 JSON：{e}"))
}

/// 找维度类型的地方。
struct Types<'a> {
    packs: &'a [Pack],
    jar: Option<&'a Path>,
    official: std::cell::OnceCell<Option<Pack>>,
    known: std::cell::RefCell<BTreeMap<Identifier, DimensionType>>,
}

impl Types<'_> {
    fn stem(&self, id: Identifier, json: Value, saved: bool) -> Result<Stem, String> {
        let read = || -> Result<LevelStem, String> {
            own_folder(id)?;
            let dimension = match json.get("type").ok_or("缺字段 type")? {
                Value::String(name) => self.named(Identifier::parse(name).map_err(|e| e.0)?)?,
                v => DimensionType::from_json(id, v)?,
            };
            let mut settings = json.get("generator").and_then(Value::as_object).ok_or("缺字段 generator，或者它不是对象")?.clone();
            let ty = settings.remove("type").ok_or("generator 里缺字段 type")?;
            let generator = Identifier::parse(ty.as_str().ok_or("generator 的 type 不是名字")?).map_err(|e| e.0)?;
            if !generator::installed().has_generator(generator) {
                return Err(generator::missing(generator));
            }
            // 原版必填的；引擎的工厂没写就当默认值，存过的主世界靠这个
            let settings = Value::Object(settings);
            let need: &[&str] = match generator::installed().resolve_generator(generator).as_str() {
                "minecraft:noise" => &["/settings", "/biome_source"],
                "minecraft:flat" => &["/settings/layers"],
                _ => &[],
            };
            if let Some(p) = need.iter().find(|p| settings.pointer(p).is_none()) {
                return Err(format!("generator 里缺字段 {}", &p[1..]));
            }
            if generator::installed().resolve_generator(generator).as_str() == "minecraft:noise" {
                let source = &settings["biome_source"];
                let name = |v: &Value| v.as_str().and_then(|s| Identifier::parse(s).ok());
                let kind = name(&source["type"]).ok_or("generator 的 biome_source 缺少有效的 type")?;
                match kind.as_str() {
                    "minecraft:fixed" if name(&source["biome"]).is_none() => {
                        return Err("generator 的 biome_source 缺少有效的 biome".into());
                    }
                    "minecraft:multi_noise" if name(&source["preset"]).is_none() => {
                        let entry = |v: &Value| name(&v["biome"]).is_some() && v["parameters"].is_object();
                        if !source["biomes"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(entry)) {
                            return Err("generator 的 biome_source 缺少有效的 preset 或 biomes".into());
                        }
                    }
                    _ => {}
                }
                let noise = &settings["settings"];
                if !noise.is_object() && noise.as_str().is_none_or(|s| Identifier::parse(s).is_err()) {
                    return Err("generator 的 settings 不是噪声设置或名字".into());
                }
            }
            if generator::installed().resolve_generator(generator) == generator::flat_id() {
                world::flat::validate_layers(&settings["settings"])?;
            }
            Ok(LevelStem { dimension, generator, settings })
        };
        let stem = read().map_err(|e| format!("维度 {id}：{e}"))?;
        Ok(Stem { id, json, stem, saved })
    }

    /// 按名字找：数据包和模组 jar（后面的盖掉前面的）、官方 jar、引擎自带的。
    fn named(&self, id: Identifier) -> Result<DimensionType, String> {
        if let Some(t) = self.known.borrow().get(&id) {
            return Ok(t.clone());
        }
        let t = self.find(id)?;
        self.known.borrow_mut().insert(id, t.clone());
        Ok(t)
    }

    fn find(&self, id: Identifier) -> Result<DimensionType, String> {
        let file = format!("data/{}/dimension_type/{}.json", id.namespace(), id.path());
        let read = |b: Vec<u8>| serde_json::from_slice(&b).map_err(|e| format!("{file} 不是 JSON：{e}")).and_then(|v| DimensionType::from_json(id, &v));
        if let Some(pack) = self.packs.iter().rev().find(|p| p.has(&file)) {
            return read(pack.read(&file).ok_or_else(|| format!("{} 读不出 {file}", pack.name))?);
        }
        let official = self.official.get_or_init(|| self.jar.and_then(|j| Pack::open(j).ok()));
        if let Some(b) = official.as_ref().and_then(|j| j.read(&file)) {
            return read(b);
        }
        [DimensionType::overworld(), DimensionType::tall()].into_iter().find(|d| d.id == id).ok_or_else(|| format!("没有维度类型 {id}"))
    }
}

/// 有一段是空的、以 `.` 结尾的名字，在盘上会和别的维度是同一个目录，或者跑到存档外面去；Windows 的设备名（带后缀也算）建不了目录。
fn own_folder(id: Identifier) -> Result<(), String> {
    let device = |s: &str| {
        let s = s.split('.').next().unwrap_or(s);
        let port = s.strip_prefix("com").or_else(|| s.strip_prefix("lpt"));
        ["con", "prn", "aux", "nul"].contains(&s) || port.is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    };
    let bad = |s: &str| s.is_empty() || s.ends_with('.') || device(s);
    if bad(id.namespace()) || id.path().split('/').any(bad) {
        return Err("这个名字不能当目录名".into());
    }
    // 父维度不一定这次开着。目录也不能占住它在磁盘上的文件、备份、区域目录。
    for part in id.path().split('/').skip(1) {
        let file = ["level.json", "generated.json", "biomes.json"].iter().any(|name| {
            matches!(part.strip_prefix(*name), Some("" | ".tmp" | ".bak" | ".damaged" | ".unfinished"))
        });
        if file || part == "region" {
            return Err(format!("目录名 {part} 和上级维度的存档冲突"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::save::testkit::pack_with_dimensions as pack;
    use serde_json::json;

    fn id(s: &str) -> Identifier {
        Identifier::parse(s).unwrap()
    }

    fn flat(ty: &str) -> Value {
        json!({ "type": ty, "generator": { "type": "minecraft:flat", "settings": { "layers": [], "biome": "minecraft:plains" } } })
    }

    fn names(s: &[Stem]) -> Vec<&'static str> {
        s.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn storage_paths_cannot_be_dimension_names() {
        for name in ["overworld/level.json", "overworld/level.json.bak", "a/b/biomes.json.tmp/c", "c/region/r.0.0.bin", "a/generated.json.unfinished"] {
            assert!(own_folder(id(name)).is_err(), "{name}");
        }
        for name in ["region", "level.json", "a/level.jsons", "a/b/c"] {
            assert!(own_folder(id(name)).is_ok(), "{name}");
        }
    }

    #[test]
    fn later_pack_wins_and_order_is_vanilla() {
        let root = super::super::save::testkit::temp_root("stems");
        let a = pack(&root, "a", &[
            ("t/dimension/x.json", flat("rmc:tall")),
            ("t/dimension/b.json", flat("minecraft:overworld")),
            ("minecraft/dimension/the_end.json", flat("rmc:tall")),
        ]);
        let b = pack(&root, "b", &[("t/dimension/x.json", flat("minecraft:overworld")), ("minecraft/dimension/overworld.json", flat("rmc:tall"))]);
        let saved = json!({ "t:x": flat("rmc:tall"), "t:a": flat("rmc:tall"), "minecraft:the_nether": flat("rmc:tall") });
        let [a, b] = [a, b].map(world::PackAt::Path);
        let Stems { all: got, keep } = stems(Known::Saved(saved.as_object().unwrap()), &[a.clone(), b.clone()], None).unwrap();
        assert_eq!(Value::Object(keep), saved, "数据包加的、盖掉的不进名单");
        // 新世界的名单是预设里的，也不掺数据包的
        let preset = [(id("t:x"), flat("rmc:tall")), (id("minecraft:overworld"), flat("rmc:tall"))];
        assert_eq!(Value::Object(stems(Known::Preset(&preset), &[a, b], None).unwrap().keep), json!({ "t:x": flat("rmc:tall") }));
        assert_eq!(names(&got), ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end", "t:b", "t:x", "t:a"]);
        let x = got.iter().find(|s| s.id == id("t:x")).unwrap();
        assert_eq!((x.stem.dimension.id.as_str(), x.saved), ("minecraft:overworld", false), "后面的包盖掉前面的，包盖掉存档");
        assert!(got.iter().filter(|s| s.saved).map(|s| s.id.as_str()).eq(["minecraft:the_nether", "t:a"]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn inline_type_and_missing_parts() {
        let mut ty = json!({
            "has_skylight": false, "has_ceiling": false, "has_ender_dragon_fight": false, "coordinate_scale": 1.0,
            "min_y": 0, "height": 128, "logical_height": 128, "infiniburn": "#infiniburn_end", "ambient_light": 0,
            "monster_spawn_light_level": 0, "monster_spawn_block_light_limit": 0
        });
        let with = |ty: &Value| [(id("t:x"), json!({ "type": ty, "generator": flat("")["generator"] }))];
        let got = stems(Known::Preset(&with(&ty)), &[], None).unwrap().all;
        assert_eq!((got[0].stem.dimension.id, got[0].stem.dimension.has_skylight, got[0].stem.dimension.height.height()), (id("t:x"), false, 128));
        ty["height"] = json!(7);
        for (list, want) in [
            (with(&ty), "height"),
            ([(id("t:x"), flat("t:none"))], "t:none"),
            ([(id("t:x"), json!({ "type": "rmc:tall", "generator": { "type": "t:gen" } }))], "t:gen"),
            ([(id("t:x"), json!({ "type": "rmc:tall" }))], "generator"),
            ([(id("t:x"), json!({ "generator": {} }))], "type"),
            ([(id("t:x/../y"), flat("rmc:tall"))], "目录名"),
            ([(id("t:x//y"), flat("rmc:tall"))], "目录名"),
            ([(id("t:x."), flat("rmc:tall"))], "目录名"),
            ([(id("t:a/nul"), flat("rmc:tall"))], "目录名"),
            ([(id("com1:x"), flat("rmc:tall"))], "目录名"),
            ([(id("t:con.a"), flat("rmc:tall"))], "目录名"),
        ] {
            let e = stems(Known::Preset(&list), &[], None).err().expect(want);
            assert!(e.contains(want) && e.contains(list[0].0.as_str()), "{e}");
            // 同样的写在存档里就跳过，别的照开
            let saved: Map<String, Value> = [(list[0].0.as_str().to_string(), list[0].1.clone()), ("t:ok".into(), flat("rmc:tall"))].into_iter().collect();
            let log = world::log::Capture::start();
            assert_eq!(names(&stems(Known::Saved(&saved), &[], None).unwrap().all), ["t:ok"]);
            assert!(log.has(want), "{:?}", log.lines());
        }
    }

    /// 同一个维度写两次；`com`、`com10`、`console` 不是设备名。
    #[test]
    fn duplicates_and_near_device_names() {
        let two = [(id("t:x"), flat("rmc:tall")), (id("t:x"), flat("rmc:tall"))];
        let e = stems(Known::Preset(&two), &[], None).err().expect("预设里写了两次");
        assert!(e.contains("t:x") && e.contains("两次"), "{e}");
        let saved = json!({ "cave": flat("rmc:tall"), "minecraft:cave": flat("rmc:tall") });
        let log = world::log::Capture::start();
        let got = stems(Known::Saved(saved.as_object().unwrap()), &[], None).unwrap();
        assert_eq!(names(&got.all), ["minecraft:cave"]);
        assert!(log.has("两次"), "{:?}", log.lines());
        // 没有官方 jar：名单原样留着
        assert_eq!(Value::Object(got.keep), saved);
        for ok in ["t:com", "t:com10", "t:console", "t:com0"] {
            assert_eq!(own_folder(id(ok)), Ok(()), "{ok}");
        }
    }
}
