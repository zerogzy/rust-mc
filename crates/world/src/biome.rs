// 颜色和气温照抄原版 26.3 net/minecraft/world/level/biome/{Biome,BiomeSpecialEffects}.java、net/minecraft/world/level/ColorMapColorUtil.java
// 改动：气温在海平面 17 格以上的起伏折进雪线高度（整数格），雨雪的分界最多差一格。

//! 原版的群系：气温、降水、颜色和标签，从官方 jar 读（openspec 变更 vanilla-terrain，design.md D7）。
//! 只有原版世界用；真实地球、超平坦还是按气候带。

use crate::climate::Climate;
use levelgen::{BiomeKey, WorldgenData};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

/// 群系标签：全名 → 里面的值（`#标签` 或名字），没有展开。
pub type Tags = HashMap<String, Vec<String>>;

const BIOMES: &str = "data/minecraft/worldgen/biome/";
const TAGS: &str = "data/minecraft/tags/worldgen/biome/";
/// 每高一格冷多少（`Biome.getHeightAdjustedTemperature`）。
const LAPSE: f32 = 0.05 / 40.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum GrassModifier {
    None,
    DarkForest,
    Swamp,
}

/// 一个群系的数据。颜色是 0xRRGGBB。
#[derive(Clone, Debug)]
pub struct Biome {
    pub temperature: f32,
    pub downfall: f32,
    pub precipitation: bool,
    pub water: u32,
    foliage: Option<u32>,
    grass: Option<u32>,
    modifier: GrassModifier,
    /// 气温随位置的变化由 `levelgen` 算。
    climate: levelgen::Biome,
    /// 在哪些标签里（全名，不带 #，嵌套的已经展开）。
    tags: HashSet<String>,
}

/// 颜色图（`textures/colormap/grass.png`、`foliage.png`），256×256，0xRRGGBB。
pub struct ColorMaps<'a> {
    pub grass: &'a [u32],
    pub foliage: &'a [u32],
}

/// 官方 jar 里的全部群系。
pub struct Biomes {
    map: HashMap<BiomeKey, Biome>,
    /// 有哪些标签，空的也在内。
    tags: HashSet<String>,
    sea_level: i32,
}

fn full(name: &str) -> String {
    if name.contains(':') { name.into() } else { format!("minecraft:{name}") }
}

fn color(v: &Value) -> Option<u32> {
    match v {
        Value::String(s) => u32::from_str_radix(s.strip_prefix('#')?, 16).ok(),
        v => v.as_i64().map(|n| n as u32 & 0xFF_FFFF),
    }
}

impl Biome {
    fn parse(json: &Value, climate: levelgen::Biome) -> Option<Self> {
        let f = &json["effects"];
        let modifier = match f["grass_color_modifier"].as_str() {
            None | Some("none") => GrassModifier::None,
            Some("dark_forest") => GrassModifier::DarkForest,
            Some("swamp") => GrassModifier::Swamp,
            Some(_) => return None,
        };
        Some(Self {
            temperature: json["temperature"].as_f64()? as f32,
            downfall: json["downfall"].as_f64()? as f32,
            precipitation: json["has_precipitation"].as_bool()?,
            water: color(&f["water_color"])?,
            foliage: color(&f["foliage_color"]),
            grass: color(&f["grass_color"]),
            modifier,
            climate,
            tags: HashSet::new(),
        })
    }

    fn mapped(&self, map: &[u32]) -> u32 {
        let (t, d) = (self.temperature.clamp(0.0, 1.0) as f64, self.downfall.clamp(0.0, 1.0) as f64);
        let (x, y) = (((1.0 - t) * 255.0) as usize, ((1.0 - d * t) * 255.0) as usize);
        map.get(y << 8 | x).copied().unwrap_or(0xFF_00FF)
    }

    /// `Biome.getGrassColor`。
    pub fn grass_color(&self, x: f64, z: f64, maps: &ColorMaps) -> u32 {
        let base = self.grass.unwrap_or_else(|| self.mapped(maps.grass));
        match self.modifier {
            GrassModifier::None => base,
            GrassModifier::DarkForest => ((base & 0xFE_FEFE) + 0x28_340A) >> 1,
            GrassModifier::Swamp => if levelgen::biome_info_noise(x * 0.0225, z * 0.0225) < -0.1 { 0x4C_763C } else { 0x6A_7039 },
        }
    }

    /// `Biome.getFoliageColor`。
    pub fn foliage_color(&self, maps: &ColorMaps) -> u32 {
        self.foliage.unwrap_or_else(|| self.mapped(maps.foliage))
    }
}

impl Biomes {
    /// 这个位置冷得能积雪、结冰（`Biome.coldEnoughToSnow`）。
    pub fn freezes(&self, b: BiomeKey, x: i32, y: i32, z: i32) -> bool {
        self.map.get(&b).is_some_and(|b| b.climate.cold_enough_to_snow(x, y, z, self.sea_level))
    }

    /// 从官方 jar 读。`extra` 是模组 jar 里的群系标签，加在原版的后面。
    pub fn open(jar: &Path, data: &WorldgenData, sea_level: i32, extra: &Tags) -> Result<Self, String> {
        let fail = |e: &dyn std::fmt::Display| format!("读不了 {}：{e}", jar.display());
        // 先整个读进内存：在磁盘上一个个跳着读慢得多
        let jar_bytes = std::fs::read(jar).map_err(|e| fail(&e))?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(jar_bytes)).map_err(|e| fail(&e))?;
        let names: Vec<String> = zip.file_names().filter(|n| n.ends_with(".json") && (n.starts_with(BIOMES) || n.starts_with(TAGS))).map(str::to_owned).collect();
        let (mut map, mut tags) = (HashMap::new(), Tags::new());
        for name in names {
            let mut text = String::new();
            zip.by_name(&name).map_err(|e| fail(&e))?.read_to_string(&mut text).map_err(|e| fail(&e))?;
            let json: Value = serde_json::from_str(&text).map_err(|e| format!("{name} 不是有效的 json：{e}"))?;
            let id = |root: &str| Some(full(name.strip_prefix(root)?.strip_suffix(".json")?));
            if let Some(id) = id(BIOMES) {
                let climate = data.biome(&id).map_err(|e| e.0)?;
                map.insert(BiomeKey::of(&id), Biome::parse(&json, climate).ok_or_else(|| format!("{name} 里有不认识的写法"))?);
            } else if let Some(id) = id(TAGS) {
                let values = json["values"].as_array().into_iter().flatten().filter_map(|v| v.as_str().or_else(|| v["id"].as_str()));
                tags.insert(id, values.map(str::to_owned).collect());
            }
        }
        if map.is_empty() {
            return Err(fail(&format!("里面没有 {BIOMES}")));
        }
        for (k, v) in extra {
            tags.entry(k.clone()).or_default().extend(v.iter().cloned());
        }
        for tag in tags.keys() {
            let mut members = HashSet::new();
            expand(tag, &tags, &mut HashSet::new(), &mut members);
            for m in members {
                if let Some(b) = map.get_mut(&BiomeKey::of(&m)) {
                    b.tags.insert(tag.clone());
                }
            }
        }
        Ok(Self { map, tags: tags.into_keys().collect(), sea_level })
    }

    pub fn keys(&self) -> impl Iterator<Item = BiomeKey> {
        self.map.keys().copied()
    }

    pub fn get(&self, key: BiomeKey) -> Option<&Biome> {
        self.map.get(&key)
    }

    /// `name` 是群系名或 `#标签`；不写命名空间的当 `minecraft`。
    pub fn is(&self, key: BiomeKey, name: &str) -> bool {
        match name.strip_prefix('#') {
            Some(tag) => self.get(key).is_some_and(|b| b.tags.contains(&full(tag))),
            None => key.name() == full(name),
        }
    }

    /// 有没有这个群系或 `#标签`（不管里面有没有东西）。
    pub fn knows(&self, name: &str) -> bool {
        match name.strip_prefix('#') {
            Some(tag) => self.tags.contains(&full(tag)),
            None => self.map.keys().any(|k| k.name() == full(name)),
        }
    }

    /// (x, z) 处的气候：气温、下不下雨雪、越高越冷。
    pub fn climate(&self, key: BiomeKey, x: i32, z: i32) -> Climate {
        let Some(b) = self.get(key) else { return Climate::PLAINS };
        // 海平面 17 格以上：t − (起伏 + 高出的格数) × LAPSE。取高处一个点反过来求出起伏
        let snow = self.sea_level + 17;
        let (low, high) = (b.climate.temperature(x, snow, z, self.sea_level), b.climate.temperature(x, snow + 64, z, self.sea_level));
        let wobble = (low - high) / LAPSE - 64.0;
        Climate { temp: low, rain: b.precipitation, lapse: LAPSE, from: snow - wobble.round() as i32 }
    }
}

fn expand<'a>(tag: &'a str, tags: &'a Tags, seen: &mut HashSet<&'a str>, out: &mut HashSet<String>) {
    let Some((tag, values)) = tags.get_key_value(tag) else { return };
    if !seen.insert(tag) {
        return;
    }
    for v in values {
        match v.strip_prefix('#') {
            Some(t) => match tags.get_key_value(&full(t)) {
                Some((t, _)) => expand(t, tags, seen, out),
                None => {}
            },
            None => _ = out.insert(full(v)),
        }
    }
}
