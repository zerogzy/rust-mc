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

/// 名单里的一项（`MobSpawnSettings.SpawnerData` 加权重）。`kind` 是实体类型的全名，引擎有没有它这里不管。
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnEntry {
    pub kind: String,
    pub weight: u32,
    /// 一群最少、最多几只。
    pub count: [u32; 2],
}

/// 群系的自然生成（26.3 属性 `gameplay/natural_mob_spawns`、`gameplay/creature_world_gen_spawn_probability`）。
#[derive(Clone, Debug, PartialEq)]
pub struct Spawns {
    /// (分类的名字, 名单)，次序照文件。
    pub lists: Vec<(String, Vec<SpawnEntry>)>,
    /// (实体类型, `charge`, `energy_budget`)。
    pub costs: Vec<(String, f64, f64)>,
    /// 区块生成时接着再放一群动物的概率。
    pub probability: f32,
}

impl Default for Spawns {
    fn default() -> Self {
        Self { lists: Vec::new(), costs: Vec::new(), probability: 0.1 }
    }
}

impl Spawns {
    fn parse(json: &Value) -> Result<Self, String> {
        let a = &json["attributes"];
        // 直接写值，或者 {"modifier", "argument"}；维度没有写这两个属性，修改器作用在默认值上
        let of = |name: &str| match &a[name] {
            Value::Null => Ok(None),
            Value::Object(o) if o.contains_key("argument") => match o.get("modifier").and_then(Value::as_str) {
                Some("overlay" | "override") | None => Ok(o.get("argument")),
                Some(m) => Err(format!("{name} 的 modifier {m} 不认识")),
            },
            v => Ok(Some(v)),
        };
        let mut out = Self::default();
        if let Some(p) = of("minecraft:gameplay/creature_world_gen_spawn_probability")? {
            out.probability = p.as_f64().ok_or("放动物的概率不是数字")? as f32;
        }
        let Some(s) = of("minecraft:gameplay/natural_mob_spawns")? else { return Ok(out) };
        for (category, list) in s["spawns_by_category"].as_object().ok_or("没有 spawns_by_category")? {
            let list = list.as_array().ok_or_else(|| format!("{category} 的名单不是数组"))?;
            out.lists.push((category.clone(), list.iter().map(SpawnEntry::parse).collect::<Result<_, _>>()?));
        }
        for (kind, c) in s["spawn_costs"].as_object().into_iter().flatten() {
            let n = |k: &str| c[k].as_f64().ok_or_else(|| format!("spawn_costs 里 {kind} 没有 {k}"));
            out.costs.push((full(kind), n("charge")?, n("energy_budget")?));
        }
        Ok(out)
    }
}

/// 水下的雾（26.3 属性 `visual/water_fog_*`，`WaterFogEnvironment` 读的三个）。主世界的维度和时间线都没有写它们，
/// 群系的修改器直接作用在默认值上。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterFog {
    /// sRGB 数值。
    pub color: [f32; 3],
    /// 从几格开始有雾、几格全是雾。
    pub start: f32,
    pub end: f32,
}

impl WaterFog {
    /// `EnvironmentAttributes` 里的默认值。
    pub const DEFAULT: WaterFog = WaterFog { color: [5.0 / 255.0, 5.0 / 255.0, 51.0 / 255.0], start: -8.0, end: 96.0 };

    /// 朝 `to` 走 `k`（`Mth.lerp`、`ARGB.srgbLerp`）。
    pub fn lerp(self, to: WaterFog, k: f32) -> WaterFog {
        let mix = |a: f32, b: f32| a + (b - a) * k;
        WaterFog { color: std::array::from_fn(|i| mix(self.color[i], to.color[i])), start: mix(self.start, to.start), end: mix(self.end, to.end) }
    }

    fn parse(json: &Value) -> Result<Self, String> {
        let a = &json["attributes"];
        let color = match &a["minecraft:visual/water_fog_color"] {
            Value::Null => Self::DEFAULT.color,
            v => {
                let c = color(v).ok_or_else(|| format!("水下雾色 {v} 不认识"))?;
                [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0)
            }
        };
        // 直接写值，或者 {"modifier", "argument"}（FloatModifier）
        let float = |name: &str, base: f32| {
            let v = &a[name];
            let n = |v: &Value| v.as_f64().map(|n| n as f32);
            match (v, v["modifier"].as_str()) {
                (Value::Null, _) => Some(base),
                (_, None) => n(v),
                (_, Some("override")) => n(&v["argument"]),
                (_, Some("add")) => n(&v["argument"]).map(|k| base + k),
                (_, Some("subtract")) => n(&v["argument"]).map(|k| base - k),
                (_, Some("multiply")) => n(&v["argument"]).map(|k| base * k),
                _ => None,
            }
            .ok_or_else(|| format!("{name} 的写法 {v} 不认识"))
        };
        Ok(Self {
            color,
            start: float("minecraft:visual/water_fog_start_distance", Self::DEFAULT.start)?,
            end: float("minecraft:visual/water_fog_end_distance", Self::DEFAULT.end)?.max(0.0),
        })
    }
}

/// 结构换掉名单的一条（26.3 `StructureSpawnOverride`）。
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnOverride {
    /// 分类的名字。
    pub category: String,
    /// true 看整个结构的包围盒，false 看逐片的。
    pub full: bool,
    /// 空的就是不许生成。
    pub spawns: Vec<SpawnEntry>,
}

/// 一个碰到这个区块、会换掉名单的结构。两头都含。
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnBox {
    pub overrides: std::sync::Arc<[SpawnOverride]>,
    pub bounds: [[i32; 3]; 2],
    pub pieces: Vec<[[i32; 3]; 2]>,
}

impl SpawnBox {
    /// 这一格、这个分类被它换成了什么（`ChunkGenerator.getMobsAt` 里的一个结构）。
    pub fn at(&self, p: [i32; 3], category: &str) -> Option<&[SpawnEntry]> {
        let o = self.overrides.iter().find(|o| o.category == category)?;
        let inside = |b: &[[i32; 3]; 2]| (0..3).all(|i| b[0][i] <= p[i] && p[i] <= b[1][i]);
        (if o.full { inside(&self.bounds) } else { self.pieces.iter().any(inside) }).then_some(&o.spawns)
    }
}

impl SpawnEntry {
    pub(crate) fn parse(v: &Value) -> Result<Self, String> {
        let kind = full(v["type"].as_str().ok_or("生成项没有 type")?);
        let int = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        let c = &v["count"];
        let count = match c["type"].as_str() {
            None => int(c).map(|n| [n, n]),
            Some("minecraft:constant") => int(&c["value"]).map(|n| [n, n]),
            Some("minecraft:uniform") => int(&c["min_inclusive"]).zip(int(&c["max_inclusive"])).map(|(a, b)| [a, b]),
            Some(_) => None,
        };
        let count = count.filter(|c| c[0] <= c[1]).ok_or_else(|| format!("生成项 {kind} 的 count {c} 不认识"))?;
        let weight = int(&v["weight"]).ok_or_else(|| format!("生成项 {kind} 没有 weight"))?;
        Ok(Self { kind, weight, count })
    }
}

/// NeoForge 自带的 `c:` 群系标签（`tools/生物导出/群系标签.py` 从 NeoForge 26.3 导出）。
pub fn neoforge_tags() -> Tags {
    serde_json::from_str(include_str!("../data/neoforge_biome_tags.json")).expect("neoforge_biome_tags.json")
}

/// 一个群系的数据。颜色是 0xRRGGBB。
#[derive(Clone, Debug)]
pub struct Biome {
    pub temperature: f32,
    pub downfall: f32,
    pub precipitation: bool,
    pub water: u32,
    pub water_fog: WaterFog,
    foliage: Option<u32>,
    grass: Option<u32>,
    modifier: GrassModifier,
    /// 气温随位置的变化由 `levelgen` 算。
    climate: levelgen::Biome,
    pub spawns: Spawns,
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
    fn parse(json: &Value, climate: levelgen::Biome, spawns: Spawns, water_fog: WaterFog) -> Option<Self> {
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
            water_fog,
            foliage: color(&f["foliage_color"]),
            grass: color(&f["grass_color"]),
            modifier,
            climate,
            spawns,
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
                let spawns = Spawns::parse(&json).map_err(|e| format!("{name}：{e}"))?;
                let fog = WaterFog::parse(&json).map_err(|e| format!("{name}：{e}"))?;
                map.insert(BiomeKey::of(&id), Biome::parse(&json, climate, spawns, fog).ok_or_else(|| format!("{name} 里有不认识的写法"))?);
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
        Ok(Self::with_tags(map, tags, sea_level))
    }

    /// 不经过 jar，直接给群系（名字, json 文本）和标签，海平面 63。测试用。
    pub fn from_json(biomes: &[(&str, &str)], tags: Tags) -> Result<Self, String> {
        let files: Vec<(String, &str)> = biomes.iter().map(|(n, t)| (format!("biome/{}.json", n.trim_start_matches("minecraft:")), *t)).collect();
        let data = WorldgenData::from_files(files.iter().map(|(p, t)| (p.as_str(), *t))).map_err(|e| e.0)?;
        let mut map = HashMap::new();
        for (name, text) in biomes {
            let json: Value = serde_json::from_str(text).map_err(|e| format!("{name} 不是有效的 json：{e}"))?;
            let b = Biome::parse(&json, data.biome(name).map_err(|e| e.0)?, Spawns::parse(&json)?, WaterFog::parse(&json)?);
            map.insert(BiomeKey::of(&full(name)), b.ok_or_else(|| format!("{name} 里有不认识的写法"))?);
        }
        Ok(Self::with_tags(map, tags, 63))
    }

    fn with_tags(mut map: HashMap<BiomeKey, Biome>, tags: Tags, sea_level: i32) -> Self {
        for tag in tags.keys() {
            let mut members = HashSet::new();
            expand(tag, &tags, &mut HashSet::new(), &mut members);
            for m in members {
                if let Some(b) = map.get_mut(&BiomeKey::of(&m)) {
                    b.tags.insert(tag.clone());
                }
            }
        }
        Self { map, tags: tags.into_keys().collect(), sea_level }
    }

    /// 海平面有多高（`getSeaLevel`）。
    pub fn sea_level(&self) -> i32 {
        self.sea_level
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
