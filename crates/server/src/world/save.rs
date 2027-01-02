//! 存档（openspec 变更 level-set，design.md D7）。目录 `saves/<世界名>/`：
//! - `world.json`：整个服务器一份的：种子、地形从哪来、时间、天气、规则、命令数据、房主是谁。
//! - `players/data/<uuid>.json`：一个玩家一份（`save/players.rs`）。
//! - `dimensions/<命名空间>/<路径>/`：一个维度一份（26.3 `DimensionType.getStorageFolder`），主世界也是：
//!   - `level.json`：生物、掉落物、方块实体、计划刻这些（[`DimensionData`]）。
//!   - `region/r.X.Z.bin`：32×32 列一个文件，只放和原始地形不一样的方块；没改过的地方靠种子重新生成。
//!     格式（小端）："MCSV"、版本 u32、方块名表（u32 个数，每个 u16 长度 + UTF-8）、列数 u32、
//!     每列 cx i32、cz i32、个数 u32、（列内下标 u32 = x | z<<4 | y<<8，名表序号 u16）…，最后 CRC32。
//!     方块按名字（带属性）存，只列用到的；以后编号变了也能读，去掉了的方块当空气。
//!   - `generated.json`（超平坦世界没有）：哪些列生成过、那时有哪些模组的地物（world 的 generated.rs）。丢了时玩家改过的列
//!     当作在没有地物时生成的。
//!   - `biomes.json`：命令改过的群系，没改过时没有。
//! - `world.json` 里原版、模组地形的世界多一个 `generator`（[`GeneratorData`]）；没有它的按有没有选地分成真实地球和超平坦。
//!
//! 版本低于 [`VERSION`] 的世界不打开，什么都不写（规格 level-storage「旧格式的世界不打开」）。
//!
//! 写法：后台线程先写 `.tmp` 并落盘，再把旧文件改名成 `.bak`，最后把 `.tmp` 改名成正式文件。
//! 中途断电最多丢这一次保存：读的时候正式文件缺失或校验不过就用 `.bak`。
//! 两个都坏了会把坏文件改名留着，不会覆盖。

pub mod players;

pub use ::game::stored::{FireworkData, Item};

pub use players::{PlayerFile, UuidText};
use ::game::Drops;
use ::game::inventory::{Inventory, Slot, Stack};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use sim::cloud::Cloud;
use sim::gamerules::Difficulty;
use sim::item::MAX_CONTENTS;
use sim::level::{BlockEntity, Falling, Level, Moving, Sign, TICK_UNKNOWN, Tnt};
use sim::mob::monster::EquipmentSlot;
use sim::mob::poi::PackedPoi;
use sim::mob::{Mob, Tie, bee};
use sim::orb::Orb;
use sim::things::{Frame, Stand};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use world::Identifier;
use world::biome_edits::BiomeEdits;
use world::generated::Generated;
use world::generator::{self, DimensionType, GeneratorContext, LevelStem};
use world::stream::ColumnEdits;

/// 一个维度一个目录（openspec 变更 level-set，design.md D7）。更早的几版没有目录，都不读了。
const VERSION: u32 = 4;
const MAGIC: &[u8; 4] = b"MCSV";
/// 地形生成器的名字和版本；以后改地形时换掉，读到旧的就知道这个世界是按老地形建的。
const FLAT: &str = "flat-1";
const EARTH: &str = "earth-2";
/// 写了 `generator` 的世界（原版和模组的地形）。没有这个字段的旧版游戏读到它会报错，不会当成超平坦打开。
const GENERATED: &str = "noise-1";

/// `world.json` 的 `generator`：从哪个预设建的、主世界的维度类型和生成器，形状照 `level.dat` 的 `dimensions`
/// （openspec 变更 vanilla-terrain，design.md D10）。真实地球和超平坦的世界不写。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GeneratorData {
    pub preset: String,
    /// 维度类型的 id。高度也记下来：模组以后改了维度类型，旧世界的高度不跟着变。
    #[serde(rename = "type")]
    dimension: String,
    min_y: i32,
    height: i32,
    /// `type` 是生成器类型的 id，其余是它的设置。
    generator: serde_json::Map<String, serde_json::Value>,
}

impl GeneratorData {
    pub(super) fn new(preset: Identifier, stem: &LevelStem) -> Self {
        let mut generator = stem.settings.as_object().cloned().unwrap_or_default();
        generator.insert("type".into(), stem.generator.as_str().into());
        let d = &stem.dimension;
        Self { preset: preset.as_str().into(), dimension: d.id.as_str().into(), min_y: d.height.min_y(), height: d.height.height(), generator }
    }

    /// 用预设 `id`（名字或别名）建的新世界，`settings` 没给用预设里的。
    pub fn of_preset(id: &str, settings: Option<&serde_json::Value>) -> Result<Self, String> {
        let mut p = generator::installed().preset(id).ok_or_else(|| format!("没有世界预设 {id}"))?.clone();
        if let Some(s) = settings {
            p.overworld.settings = s.clone();
        }
        Ok(Self::new(p.id, &p.overworld))
    }

    /// 预设的名字，主世界的维度类型和生成器。
    pub(super) fn parts(&self) -> Result<(Identifier, LevelStem), String> {
        let preset = Identifier::parse(&self.preset).map_err(|e| format!("存档里的预设 {} 不合法：{}", self.preset, e.0))?;
        Ok((preset, self.stem()?))
    }

    /// 不写 `generator` 的两种世界：预设和生成器同名，都是 0 到 2047。
    fn tall(id: Identifier, settings: serde_json::Value) -> Self {
        Self::new(id, &LevelStem { dimension: DimensionType::tall(), generator: id, settings })
    }

    /// 生成器的设置（不带类型）。
    fn settings(&self) -> serde_json::Value {
        let mut s = self.generator.clone();
        s.remove("type");
        s.into()
    }

    fn stem(&self) -> Result<LevelStem, String> {
        let id = |s: &str| Identifier::parse(s).map_err(|e| format!("存档里的名字 {s} 不合法：{}", e.0));
        let mut settings = self.generator.clone();
        let ty = settings.remove("type").and_then(|t| Some(t.as_str()?.to_string())).ok_or("存档的 generator 里没有写生成器类型")?;
        Ok(LevelStem { dimension: DimensionType::new(id(&self.dimension)?, self.min_y, self.height)?, generator: id(&ty)?, settings: settings.into() })
    }

    /// 生成器类型的 id，可能是别名。
    pub(super) fn generator(&self) -> Result<Identifier, String> {
        Ok(self.stem()?.generator)
    }

    /// 能不能打开：名字、高度对不对，生成器类型有没有登记。
    fn check(&self) -> Result<(), String> {
        let id = self.stem()?.generator;
        if generator::installed().has_generator(id) {
            return Ok(());
        }
        // 老世界里没写它是哪个模组的，这里说明白
        Err(if id == old_earth() { "这是真实地球的世界，要装模组 real_earth 才能打开".into() } else { generator::missing(id) })
    }

    /// 建地形。`bare` = 不长自然植被的列，`generated` = 以前生成过的列（里面只放那时候有的模组地物，mod-worldgen design.md D6）。
    /// `packs` = 读结构的数据包和模组 jar（openspec 变更 terrain-structures，design.md D9）。`jar` = 官方 jar。
    pub fn terrain(&self, seed: i64, bare: &[Col], generated: &Generated, packs: &[std::path::PathBuf], jar: Option<&Path>) -> Result<Arc<world::terrain_gen::Terrain>, String> {
        let (preset, stem) = self.parts()?;
        terrain(preset, stem, seed, bare, generated, packs, jar)
    }
}

/// 照 `stem` 建地形，参数同 [`GeneratorData::terrain`]。`preset` 只用来记名字。
pub(super) fn terrain(preset: Identifier, stem: LevelStem, seed: i64, bare: &[Col], generated: &Generated, packs: &[PathBuf], jar: Option<&Path>) -> Result<Arc<world::terrain_gen::Terrain>, String> {
    let (settings, dimension) = (stem.settings.clone(), stem.dimension.clone());
    let ctx = GeneratorContext { seed, settings: &settings, dimension: &dimension, jar, bare, generated, table: world::worldgen::installed(), biome_tags: &Default::default(), packs };
    generator::installed().create(preset, stem, &ctx).map(Arc::new)
}

/// 真实地球搬成模组 `real_earth` 以前的名字，现在是模组登记的别名。它的世界不写 `generator`，写 `earth-2` 和选地，
/// 旧版游戏也打得开（openspec 变更 earth-mod，design.md D3）。
fn old_earth() -> Identifier {
    Identifier::of("rmc", "earth").expect("合法的名字")
}

/// `world.json` 的 `earth`：真实地球世界的选地。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct EarthData {
    lat: f64,
    lon: f64,
    /// 一格几米。
    scale: f64,
}

type Col = (i32, i32);
type Region = (i32, i32);

fn region_of(c: Col) -> Region {
    (c.0 >> 5, c.1 >> 5)
}

pub fn pack(s: Slot) -> Option<Item> {
    s.map(|s| Item { inside: inside(&s), ..alone(&s) })
}

/// 不管装着的东西。
fn alone(s: &Stack) -> Item {
    let f = (!s.firework_ref().is_plain()).then(|| s.firework());
    let firework = f.map(|f| FireworkData { flight: f.flight, bursts: f.bursts.iter().map(|b| (b.shape, b.colors.clone(), b.fade.clone(), b.trail, b.twinkle)).collect() });
    Item {
        id: item_name(s.id),
        count: s.count,
        damage: s.damage as u32,
        tag: s.tag,
        title: s.title().as_str().into(),
        firework,
        tech: sim::tech::data_text(s),
        components: sim::components::save(s.comps()),
        inside: Vec::new(),
        holds: 0,
    }
}

/// [`Item::inside`]。不递归：套得深的会用光栈。
fn inside(s: &Stack) -> Vec<Vec<Option<Item>>> {
    if s.contents().is_empty() {
        return Vec::new();
    }
    let holding = |v: &'_ Stack| !v.contents().is_empty();
    // 里面的都排好了才轮到自己，倒过来就是外面的在前
    let (mut order, mut done) = (Vec::new(), HashMap::new());
    let mut todo = vec![s];
    while let Some(&s) = todo.last() {
        if !done.contains_key(&s.contents_id()) {
            let more = todo.len();
            todo.extend(s.contents().iter().flatten().filter(|s| holding(s) && !done.contains_key(&s.contents_id())));
            if todo.len() > more {
                continue;
            }
            done.insert(s.contents_id(), order.len());
            order.push(s);
        }
        todo.pop();
    }
    let nth = |s: &Stack| if holding(s) { (order.len() - done[&s.contents_id()]) as u32 } else { 0 };
    order.iter().rev().map(|s| s.contents().iter().map(|s| s.as_ref().map(|s| Item { holds: nth(s), ..alone(s) })).collect()).collect()
}

fn firework_of(f: &FireworkData) -> sim::item::Firework {
    let bursts = f.bursts.iter().cloned().map(|(shape, colors, fade, trail, twinkle)| sim::item::Burst { shape, colors, fade, trail, twinkle }).collect();
    sim::item::Firework { flight: f.flight, bursts }
}

/// 存档里的方块名 → 编号：完整 id 或旧名字（按别名找，design.md D5）。认不得的写一条警告，返回 None。
fn block_named(name: &str, at: &str) -> Option<world::BlockId> {
    let id = world::id_of(name);
    if id.is_none() {
        world::log::warn(format!("存档（{at}）里的方块 {name} 认不得"));
    }
    id
}

/// 存档里的物品名 → 背包编号。版本 3 写的是物品的完整 id；版本 2 写的是方块状态的名字（方块物品）或物品名，
/// 先按物品找，找不到再按方块名找它的物品。认不得的写一条警告，返回 None。
pub fn item_named(name: &str) -> Option<world::BlockId> {
    let r = world::blocks::reg();
    let id = r.item(name).or_else(|| world::id_of(name).and_then(|b| r.item_id(b)));
    if id.is_none() {
        world::log::warn(format!("存档里的物品 {name} 认不得，丢掉"));
    }
    id
}

/// 物品写进存档的名字：物品的完整 id。
pub fn item_name(id: world::BlockId) -> String {
    world::blocks::reg().item_ident(id).map_or_else(|| world::name_of(id), |i| i.as_str().to_string())
}

pub fn unpack(i: &Option<Item>) -> Slot {
    let i = i.as_ref()?;
    // 从最后一份读起，里面的物品装着的那份在后面，已经读好了。每份放在一件物品里，装的时候不用抄
    let count = i.inside.len();
    let mut read: Vec<Stack> = Vec::new();
    for items in i.inside.iter().rev() {
        let slot = |i: &Option<Item>| {
            let i = i.as_ref()?;
            if i.holds == 0 {
                return unpack_alone(i);
            }
            let Some(inside) = (count.checked_sub(i.holds as usize)).filter(|&n| n < read.len()).map(|n| &read[n]) else {
                world::log::warn_once(format!("存档里的物品 {} 装着第 {} 份东西，不对，丢掉", i.id, i.holds));
                return None;
            };
            let mut s = unpack_alone(i)?;
            s.share_contents(inside);
            Some(s)
        };
        if items.len() > MAX_CONTENTS {
            world::log::warn_once(format!("存档里的物品 {} 装着 {} 格东西，多出来的丢掉", i.id, items.len()));
        }
        let slots = items.iter().take(MAX_CONTENTS).map(slot).collect();
        read.push(Stack::new(1, 1).with_contents(slots));
    }
    let mut s = unpack_alone(i)?;
    if let Some(inside) = read.last() {
        s.share_contents(inside);
    }
    Some(s)
}

/// 不管装着的东西。
fn unpack_alone(i: &Item) -> Slot {
    if i.count == 0 {
        return None;
    }
    let id = item_named(&i.id)?;
    let mut s = Stack { damage: i.damage as u16, tag: i.tag, ..Stack::new(id, i.count) }.with_title(sim::item::Name::new(&i.title)).with_comps(sim::components::load(&i.components));
    // 读不懂的科技数据丢掉
    if let Some(d) = sim::tech::data_from_text(&i.tech) {
        s = s.with_tech(d);
    }
    if let Some(f) = &i.firework {
        s = s.with_firework(&firework_of(f));
    }
    Some(s)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Drop {
    pos: [f64; 3],
    delta: [f64; 3],
    item: Item,
    age: u32,
    pickup_delay: u32,
}

/// 一朵药水云。除了药水（存那一瓶）都照 `AreaEffectCloud.addAdditionalSaveData` 的键。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase")]
struct CloudData {
    pos: [f64; 3],
    item: Item,
    age: i32,
    duration: i32,
    wait_time: i32,
    reapplication_delay: i32,
    duration_on_use: i32,
    radius_on_use: f32,
    radius_per_tick: f32,
    radius: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<UuidText>,
}

impl CloudData {
    fn of(c: &Cloud) -> Option<Self> {
        Some(Self {
            pos: c.pos.to_array(),
            item: pack(Some(c.item.clone()))?,
            age: c.age,
            duration: c.duration,
            wait_time: c.wait_time,
            reapplication_delay: c.reapplication_delay,
            duration_on_use: c.duration_on_use,
            radius_on_use: c.radius_on_use,
            radius_per_tick: c.radius_per_tick,
            radius: c.radius,
            owner: c.owner.map(Into::into),
        })
    }

    fn load(&self) -> Option<Cloud> {
        let item = unpack(&Some(self.item.clone()))?;
        // 夹到包里收得下的一半：读回来还会往上加，加到包不收，客户端就看不见它了
        const MAX: i32 = sim::cloud::MAX_TICKS / 2;
        let ticks = |n: i32| n.clamp(-MAX, MAX);
        Some(Cloud {
            // 刻数会往上加，写坏的大数不让它溢出
            age: ticks(self.age),
            duration: ticks(self.duration),
            wait_time: ticks(self.wait_time),
            reapplication_delay: ticks(self.reapplication_delay),
            duration_on_use: ticks(self.duration_on_use),
            radius_on_use: self.radius_on_use,
            radius_per_tick: self.radius_per_tick,
            radius: self.radius.clamp(0.0, 32.0),
            owner: self.owner.map(Into::into),
            ..Cloud::lingering(self.pos.into(), item, 0)
        })
    }
}

/// 一个经验球，键照 `ExperienceOrb.addAdditionalSaveData`。原版存成 short 的几个数按 i32 读：写坏的只截断，不让整个世界读不进来。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase")]
struct OrbData {
    #[serde(default, deserialize_with = "field_or_default")]
    pos: [f64; 3],
    #[serde(default, deserialize_with = "field_or_default")]
    motion: [f64; 3],
    #[serde(default = "OrbData::full", deserialize_with = "orb_health")]
    health: i32,
    #[serde(default, deserialize_with = "field_or_default")]
    age: i32,
    #[serde(default, deserialize_with = "field_or_default")]
    value: i32,
    #[serde(default = "OrbData::one", deserialize_with = "field_or_default")]
    count: i32,
    #[serde(default, deserialize_with = "field_or_default", skip_serializing_if = "OrbData::cold")]
    fire: i32,
}

// 先把字段读完再试类型，避免坏向量剩下的元素影响同一存档里的其他数据。
fn field_or_default<'de, T: serde::de::DeserializeOwned + Default, D: serde::Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

fn recipe_counts<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::collections::BTreeMap<String, i32>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_object().into_iter().flatten().filter_map(|(key, n)| {
        Some((key.clone(), i32::try_from(n.as_i64()?).ok()?))
    }).collect())
}

// 数组里混进坏记录也只跳过这一条，不让整个世界回退到备份。
fn orb_records<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<OrbData>, D::Error> {
    let serde_json::Value::Array(entries) = serde_json::Value::deserialize(d)? else {
        eprintln!("存档的经验球列表不是数组，已跳过");
        return Ok(Vec::new());
    };
    let mut orbs = Vec::new();
    for (i, entry) in entries.into_iter().enumerate() {
        if entry.is_object() && let Ok(orb) = serde_json::from_value(entry) {
            orbs.push(orb);
        } else {
            eprintln!("存档的经验球记录 {i} 损坏，已跳过");
        }
    }
    Ok(orbs)
}

fn orb_health<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_else(|_| OrbData::full()))
}

impl OrbData {
    fn full() -> i32 {
        5
    }

    fn one() -> i32 {
        1
    }

    fn cold(fire: &i32) -> bool {
        *fire == 0
    }

    fn of(o: &Orb) -> Self {
        let short = |n: i32| n as i16 as i32;
        Self { pos: o.pos.to_array(), motion: o.delta.to_array(), health: short(o.health), age: short(o.age), value: short(o.value), count: o.count, fire: short(o.fire) }
    }

    fn load(&self) -> Orb {
        // `Entity.load`：速度大过 10 的那一轴当 0
        let delta = self.motion.map(|v| if v.abs() > 10.0 { 0.0 } else { v });
        let limits = glam::DVec3::new(30_000_512.0, 20_000_000.0, 30_000_512.0);
        let pos = glam::DVec3::from(self.pos).clamp(-limits, limits);
        let mut o = Orb::new(pos, delta.into(), self.value as i16 as i32);
        [o.health, o.age, o.fire] = [self.health, self.age, self.fire].map(|n| n as i16 as i32);
        o.count = if self.count > 0 { self.count } else { 1 };
        o
    }
}

/// 世界里自己会动的东西：箱子里装的、告示牌、等着的红石、下落的沙子……
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct LevelData {
    /// 这一项和 `weather`、`maps` 是几个世界共用的：写盘前挪到 `world.json`（[`DimensionData::detach`]）。
    #[serde(skip_serializing_if = "is_default")]
    pub(super) time: u64,
    blocks: Vec<Inside>,
    /// 全部计划刻，按到点次序排好（同一刻、同一优先级的先后次序读档后不变，26.3 `LevelChunkTicks.pack`）：
    /// (还有几刻, 优先级, 位置, 是不是液体)
    ticks: Vec<(u64, i8, [i32; 3], bool)>,
    /// 记了排刻的方块（26.3 `SavedTick` 的 `type`）。旧存档没有这项（false）：`ticks` 里的方块计划刻不知道是谁排的。
    tick_types: bool,
    /// `ticks` 里模组方块排的：(下标, 排刻方块的完整 id)。没列在这里和 `tick_unknown` 里的是原版方块、老模块排的。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tick_blocks: Vec<(usize, String)>,
    /// `ticks` 里从旧存档读进来、到现在还没到点的方块计划刻（不知道是谁排的，到点时是模组方块就调）的下标。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tick_unknown: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ender: Vec<Option<Item>>,
    /// (位置, 速度, 方块, 落了几刻)
    falling: Vec<([f64; 3], [f64; 3], String, u32)>,
    tnt: Vec<([f64; 3], [f64; 3], i32)>,
    /// 点着的是不是火药桶（和 tnt 一一对应；旧档没有）。
    #[serde(default)]
    tnt_barrel: Vec<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    clouds: Vec<CloudData>,
    #[serde(default, deserialize_with = "orb_records", skip_serializing_if = "Vec::is_empty")]
    orbs: Vec<OrbData>,
    /// (位置, 方块, 方向, 推出, 活塞自己, 进度, 上一刻进度)
    moving: Vec<([i32; 3], String, usize, bool, bool, f32, f32)>,
    /// 重生点：床头、朝向。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spawn: Option<([i32; 3], f32)>,
    #[serde(skip_serializing_if = "is_default")]
    weather: WeatherData,
    /// (位置, 朝向, 荧光, 东西, 转了几下)
    frames: Vec<([i32; 3], u8, bool, Option<Item>, u8)>,
    /// (位置, 朝向, 胸口和头上)
    stands: Vec<([f64; 3], f32, Vec<Option<Item>>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    maps: Vec<MapData>,
    /// 探险地图指过的结构：(结构 id, 起点区块)。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    claimed_structures: Vec<(String, (i32, i32))>,
    /// 沉浸工程的电线。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    wires: Vec<sim::tech::wire::SavedConn>,
    /// 沉浸工程的矿脉、试过放矿脉的区块。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    veins: Vec<sim::tech::mineral::Vein>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    vein_chunks: Vec<[i32; 2]>,
    /// 沉浸原油的油藏和扫过的区块。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reservoirs: Vec<sim::tech::reservoir::Reservoir>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    res_chunks: Vec<[i32; 2]>,
    /// 模组的附件 `{ "<id>": <JSON> }`（design.md D7），只写注册时给了存档写法的；没有就不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachments: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct MapData {
    center: [i32; 2],
    scale: u8,
    /// 每个像素两位十六进制，连续重复的合成 "颜色*次数"，空格隔开。
    pixels: String,
    /// 旗帜标记：位置、颜色名、起的名字。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    banners: Vec<([i32; 3], String, String)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    locked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unlimited: bool,
}

fn squeeze(px: &[u8]) -> String {
    let mut out = String::new();
    for run in px.chunk_by(|a, b| a == b) {
        let sep = if out.is_empty() { "" } else { " " };
        out += &if run.len() > 1 { format!("{sep}{:x}*{}", run[0], run.len()) } else { format!("{sep}{:x}", run[0]) };
    }
    out
}

fn stretch(s: &str) -> Vec<u8> {
    let n = sim::map::SIZE * sim::map::SIZE;
    let mut out = Vec::with_capacity(n);
    for t in s.split(' ') {
        let (c, k) = t.split_once('*').unwrap_or((t, "1"));
        let k = k.parse::<usize>().unwrap_or(1).min(n - out.len());
        out.resize(out.len() + k, u8::from_str_radix(c, 16).unwrap_or(0));
    }
    out.resize(n, 0);
    out
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
struct WeatherData {
    raining: bool,
    thundering: bool,
    /// 还有几刻换。
    rain_time: i32,
    thunder_time: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Inside {
    pos: [i32; 3],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    items: Vec<Option<Item>>,
    #[serde(skip_serializing_if = "no_data")]
    data: [u16; 4],
    #[serde(skip_serializing_if = "no_data")]
    total: [u16; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    sign: Option<SignData>,
    #[serde(skip_serializing_if = "String::is_empty")]
    title: String,
    /// 食物模组的方块里存的东西。
    /// 科技方块的电、各自的字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tech: Option<Box<sim::tech::Tech>>,
    /// 模组的附件 `{ "<id>": <JSON> }`（design.md D7），只写注册时给了存档写法的；没有就不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachments: Option<serde_json::Map<String, serde_json::Value>>,
    /// 模组方块实体自己的数据（mod-menus design.md D4）；没有、或者是空的就不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extra: Option<sim::block_entity::Tag>,
    /// 还没装的战利品表和种子（commands-items design.md D10）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loot: Option<(String, i64)>,
    /// 熔炉一族烧成过的配方（experience-orbs design.md D7）；没有就不写。
    #[serde(rename = "RecipesUsed", default, deserialize_with = "recipe_counts", skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    used: std::collections::BTreeMap<String, i32>,
    /// 蜂箱里的蜜蜂，只有模组带着走的那份有（carryon-logic design.md D2）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hive: Option<HiveData>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct SignData {
    text: [[String; 4]; 2],
    color: [u8; 2],
    glow: [bool; 2],
    waxed: bool,
}

impl Inside {
    fn of(p: IVec3, b: &BlockEntity) -> Self {
        Inside {
            pos: p.to_array(),
            items: b.items.iter().map(|s| pack(s.clone())).collect(),
            data: b.data,
            total: b.total,
            sign: b.sign.as_ref().map(|s| SignData { text: s.text.clone(), color: s.color, glow: s.glow, waxed: s.waxed }),
            title: b.title.as_str().into(),
            tech: b.tech.clone().filter(|t| t.worth()),
            attachments: b.attachments.save(),
            extra: b.extra.save(),
            loot: b.loot.clone(),
            used: b.used.iter().map(|(id, n)| (id.as_str().to_string(), *n)).collect(),
            hive: b.hive.as_deref().map(|h| HiveData::of(p, h)),
        }
    }

    /// 附件按 `hooks` 里登记的类型认（认不得的警告后跳过）。
    fn back(&self, id: world::BlockId, hooks: &sim::hooks::Hooks) -> BlockEntity {
        let mut items: Vec<Slot> = self.items.iter().map(unpack).collect();
        // 多方块的副方块也会单独存位置数据，但只有主方块保管机器的物品。
        let n = match sim::level::kind(id) {
            sim::level::Kind::IeMultiblock | sim::level::Kind::Tech if world::blocks::reg().is(id, "multiblockslave", "true") => 0,
            _ => sim::level::slot_count(id),
        };
        items.resize(n, None);
        let sign = self.sign.clone().map(|s| Box::new(Sign { text: s.text, color: s.color, glow: s.glow, waxed: s.waxed }));
        let mut extra = sim::block_entity::fresh_extra(id);
        if let Some(m) = &self.extra {
            extra.load(m);
        }
        BlockEntity { items, data: self.data, total: self.total, sign, viewers: 0, serial: 0, title: sim::item::Name::new(&self.title), tech: self.tech.clone(), attachments: attachments(&self.attachments, hooks), extra, loot: self.loot.clone(), used: self.used.iter().map(|(id, n)| (id.clone(), *n)).collect(), hive: self.hive.as_ref().map(|h| Box::new(h.back())) }
    }
}

fn attachments(m: &Option<serde_json::Map<String, serde_json::Value>>, hooks: &sim::hooks::Hooks) -> sim::hooks::Attachments {
    m.as_ref().map_or_else(Default::default, |m| sim::hooks::Attachments::load(m, hooks))
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

fn no_data(v: &[u16; 4]) -> bool {
    *v == [0; 4]
}

impl LevelData {
    pub fn capture(lv: &Level, spawn: Option<(IVec3, f32)>) -> Self {
        Self::snapshot(lv, spawn, true)
    }

    /// 次世界只存自己这一份，不把共用的地图逐张压缩后再丢弃。
    pub(super) fn local(lv: &Level) -> Self {
        Self::snapshot(lv, None, false)
    }

    /// 只为确实有数据要存的方块保留地形，不能让整层空熔炉都变成改动。
    pub(super) fn retain_blocks(&self, lv: &Level, store: &mut world::chunks::ChunkStore) {
        for b in &self.blocks {
            store.retain_container(b.pos, lv.generated_entities.get(&IVec3::from(b.pos)).copied());
        }
    }

    fn snapshot(lv: &Level, spawn: Option<(IVec3, f32)>, shared: bool) -> Self {
        let items = |v: &[Slot]| v.iter().map(|s| pack(s.clone())).collect::<Vec<_>>();
        let waiting = lv.waiting();
        let mut blocks: Vec<Inside> = lv
            .entities
            .iter()
            // 手上工具箱开着时的临时格子不存（东西已经写回物品了）
            .filter(|(p, _)| !sim::tech::toolbox::in_hand(**p))
            .filter(|(_, b)| b.sign.is_some() || !b.title.is_empty() || b.items.iter().any(|s| s.is_some()) || !no_data(&b.data) || b.tech.as_ref().is_some_and(|t| t.worth()) || b.attachments.save().is_some() || b.extra.save().is_some() || b.loot.is_some() || !b.used.is_empty())
            .map(|(p, b)| Inside::of(*p, b))
            .collect();
        blocks.sort_by_key(|b| b.pos);
        Self {
            time: if shared { lv.time } else { 0 },
            blocks,
            ticks: waiting.iter().map(|&(d, p, at, f, _)| (d, p, at.to_array(), f)).collect(),
            tick_types: true,
            tick_blocks: waiting.iter().enumerate().filter(|(_, t)| t.4 < TICK_UNKNOWN).map(|(i, t)| (i, world::reg().blocks[t.4 as usize].ident.as_str().to_string())).collect(),
            tick_unknown: waiting.iter().enumerate().filter(|(_, t)| t.4 == TICK_UNKNOWN).map(|(i, _)| i).collect(),
            ender: if shared { items(&lv.ender) } else { Vec::new() },
            falling: {
                let logs = lv.timber.iter().flat_map(|t| t.logs()).map(|(p, id)| (p.to_array(), [0.0; 3], world::name_of(id), 0));
                lv.falling.iter().map(|f| (f.pos.to_array(), f.vel.to_array(), world::name_of(f.id), f.time)).chain(logs).collect()
            },
            tnt: lv.tnt.iter().map(|t| (t.pos.to_array(), t.vel.to_array(), t.fuse)).collect(),
            tnt_barrel: lv.tnt.iter().map(|t| t.barrel).collect(),
            clouds: lv.clouds.iter().filter_map(CloudData::of).collect(),
            orbs: lv.orbs.iter().map(OrbData::of).collect(),
            moving: lv.moving.iter().map(|(p, m)| (p.to_array(), world::name_of(m.id), m.dir, m.extending, m.source, m.progress, m.old)).collect(),
            spawn: spawn.map(|(p, y)| (p.to_array(), y)),
            weather: if shared {
                let w = &lv.weather;
                WeatherData { raining: w.raining, thundering: w.thundering, rain_time: w.rain_time, thunder_time: w.thunder_time }
            } else { WeatherData::default() },
            frames: lv.frames.iter().map(|f| (f.pos.to_array(), f.dir as u8, f.glow, pack(f.item.clone()), f.rot)).collect(),
            stands: lv.stands.iter().map(|s| (s.pos.to_array(), s.yaw, s.gear.iter().map(|g| pack(g.clone())).collect())).collect(),
            maps: lv.maps.iter().take(if shared { lv.maps.len() } else { 0 }).map(|m| MapData {
                center: m.center,
                scale: m.scale,
                pixels: squeeze(&m.pixels),
                banners: m.banners.iter().map(|b| (b.pos.into(), sim::map::COLORS16[b.color as usize & 15].to_string(), b.name.as_str().to_string())).collect(),
                locked: m.locked,
                unlimited: m.unlimited,
            }).collect(),
            claimed_structures: lv.claimed_structures.iter().cloned().collect(),
            wires: lv.wirenet.save(),
            veins: lv.veins.clone(),
            vein_chunks: { let mut v: Vec<[i32; 2]> = lv.vein_chunks.iter().map(|&(x, z)| [x, z]).collect(); v.sort(); v },
            reservoirs: lv.reservoirs.clone(),
            res_chunks: { let mut v: Vec<[i32; 2]> = lv.res_chunks.iter().map(|&(x, z)| [x, z]).collect(); v.sort(); v },
            attachments: lv.attachments.save(),
        }
    }

    /// edits = 改过的方块（不在里面的就是原始地形，不会有箱子）。模组的附件按 `lv.hooks` 认，所以先装事件总线再调。
    pub fn restore(&self, lv: &mut Level, edits: &HashMap<Col, Arc<ColumnEdits>>) {
        let hooks = lv.hooks.clone();
        lv.attachments = attachments(&self.attachments, &hooks);
        let items = |v: &[Option<Item>]| v.iter().map(unpack).collect::<Vec<_>>();
        lv.time = self.time;
        {
            // ServerLevel.prepareWeather：正在下的直接下到最大
            let (s, w) = (&self.weather, &mut lv.weather);
            (w.raining, w.thundering, w.rain_time, w.thunder_time) = (s.raining, s.thundering, s.rain_time, s.thunder_time);
            lv.prepare_weather(s.raining, s.thundering);
        }
        lv.wirenet = sim::tech::wire::Net::load(&self.wires);
        lv.veins = self.veins.clone();
        lv.vein_chunks = self.vein_chunks.iter().map(|&[x, z]| (x, z)).collect();
        lv.reservoirs = self.reservoirs.clone();
        lv.res_chunks = self.res_chunks.iter().map(|&[x, z]| (x, z)).collect();
        for (d, s) in lv.ender.iter_mut().zip(items(&self.ender)) {
            *d = s;
        }
        let at = |p: IVec3| edits.get(&(p.x >> 4, p.z >> 4)).and_then(|e| e.get(&((p.x & 15) as u32 | ((p.z & 15) as u32) << 4 | (p.y as u32) << 8)).copied());
        for b in &self.blocks {
            let p = IVec3::from(b.pos);
            let Some(id) = at(p) else { continue };
            lv.restore(p, sim::level::kind(id), b.back(id, &hooks));
            if !lv.kind.height.contains(p.y) {
                continue;
            }
            // 区块加载器：还在计时的接着强制加载（TicketController 的检查）
            if sim::tech::machine::mb_of(id) == Some(sim::tech::machine::Mb::ChunkLoader) && lv.entities.get(&p).and_then(|e| e.tech.as_ref()).is_some_and(|t| t.v[1] > 0) {
                lv.forced.insert(p, sim::tech::chunkloader::chunks(p));
            }
        }
        for (&(cx, cz), e) in edits {
            for (&k, &id) in e.iter() {
                let (x, y, z) = world::height::uncell(k);
                lv.adopt(IVec3::new(cx * 16 + x as i32, y, cz * 16 + z as i32), id);
            }
        }
        // 按存档里的次序排回去，同一刻、同一优先级的先后次序不变。排刻的方块已经没有了（删掉的模组）：这个计划刻丢掉，写一条
        // 错误（26.3 SerializableChunkData 用 resultOrPartial 读 block_ticks，认不出 type 的那几条解析失败、其余照读）
        let owners: HashMap<usize, &str> = self.tick_blocks.iter().map(|(i, n)| (*i, n.as_str())).collect();
        let unknown: std::collections::HashSet<usize> = self.tick_unknown.iter().copied().collect();
        let mut gone: std::collections::BTreeMap<&str, usize> = Default::default();
        for (i, &(d, p, at, f)) in self.ticks.iter().enumerate() {
            if lv.time.checked_add(d).is_none() {
                world::log::warn(format!("计划刻 {at:?} 的时间溢出，丢掉"));
                continue;
            }
            if !self.tick_types || (!f && unknown.contains(&i)) {
                lv.schedule_saved(at.into(), d, p, f);
            } else if let Some(&name) = owners.get(&i).filter(|_| !f) {
                match world::reg().default_of(name) {
                    Some(id) => lv.schedule_by(at.into(), d, p, false, world::reg().state(id).block),
                    None => *gone.entry(name).or_default() += 1,
                }
            } else {
                lv.schedule(at.into(), d, p, f);
            }
        }
        for (name, n) in gone {
            world::log::warn(format!("存档里 {n} 个计划刻的排刻方块 {name} 不存在，丢掉"));
        }
        for (p, v, id, t) in &self.falling {
            if let Some(id) = block_named(id, "下落方块") {
                lv.falling.push(Falling { pos: (*p).into(), old: (*p).into(), vel: (*v).into(), id, time: *t, fall: 0.0, key: 0 });
            }
        }
        for &(pos, dir, glow, ref item, rot) in &self.frames {
            lv.frames.push(Frame { pos: pos.into(), dir: dir.min(5) as usize, glow, item: unpack(item), rot: rot % 8 });
        }
        for &(pos, yaw, ref gear) in &self.stands {
            lv.stands.push(Stand { pos: pos.into(), old: pos.into(), vel: Default::default(), yaw, gear: std::array::from_fn(|i| gear.get(i).and_then(unpack)), hit: 0, on_ground: false, key: 0 });
        }
        for m in &self.maps {
            let mut x = sim::map::Map::at(m.center, m.scale);
            (x.pixels, x.locked, x.unlimited) = (stretch(&m.pixels), m.locked, m.unlimited);
            // 颜色认不出的当白的（`DyeColor.CODEC.lenientOptionalFieldOf`）
            let color = |c: &str| sim::map::COLORS16.iter().position(|n| *n == c).unwrap_or(0) as u8;
            x.banners = m.banners.iter().map(|(p, c, name)| sim::map::MapBanner { pos: (*p).into(), color: color(c), name: sim::item::Name::new(name) }).collect();
            lv.add_map(x);
        }
        lv.claimed_structures = self.claimed_structures.iter().cloned().collect();
        for (i, &(p, v, fuse)) in self.tnt.iter().enumerate() {
            let barrel = self.tnt_barrel.get(i).copied().unwrap_or(false);
            lv.tnt.push(Tnt { pos: p.into(), old: p.into(), vel: v.into(), fuse, barrel, key: 0, by: 0 });
        }
        // 药水已经不存在的（卸了模组）不要
        lv.clouds.extend(self.clouds.iter().filter_map(CloudData::load));
        for o in &self.orbs {
            let orb = o.load();
            if orb.value > 0 {
                lv.add_orb(orb);
            } else {
                eprintln!("存档的经验球点数无效，已跳过：{}", orb.value);
            }
        }
        for (p, id, dir, extending, source, progress, old) in &self.moving {
            if let Some(id) = block_named(id, "推动中的方块") {
                lv.moving.insert((*p).into(), Moving { id, dir: (*dir).min(5), extending: *extending, source: *source, progress: *progress, old: *old, born: 0, ticked: 0 });
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PlayerData {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub mode: String,
    pub flying: bool,
    selected: usize,
    /// 死亡结算后、重生之前也能退出。重连不能重复掉出经验和物品。
    #[serde(default, deserialize_with = "field_or_default", skip_serializing_if = "std::ops::Not::not")]
    death_dropped: bool,
    items: Vec<Option<Item>>,
    armor: Vec<Option<Item>>,
    offhand: Option<Item>,
    /// 模组加的格子，只写放着东西的和关掉显示的。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra: Vec<ExtraData>,
    /// 存的那一刻鼠标上拿着的、合成格里的；读回来时放进物品栏。
    loose: Vec<Item>,
    /// 老存档没有：满血满饱食。
    #[serde(default)]
    vitals: Option<VitalsData>,
    /// 骑着的坐骑（`ServerPlayer.saveParentVehicle`）：有人骑着的只写在这里，不写进世界（openspec 变更 acceptance-ride）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root_vehicle: Option<Box<MobData>>,
    /// 模组的附件 `{ "<id>": <JSON> }`（design.md D7），只写注册时给了存档写法的；没有就不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachments: Option<serde_json::Map<String, serde_json::Value>>,
}

/// 玩家身上模组加的一格（curios-mod design.md D1）：按 id 认，不按格号，模组增减时别的格子不错位。
#[derive(Serialize, Deserialize, Clone, Debug)]
struct ExtraData {
    slot: String,
    /// 同一种里的第几个。
    nth: usize,
    item: Option<Item>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct VitalsData {
    health: f32,
    absorption: f32,
    food: i32,
    saturation: f32,
    exhaustion: f32,
    food_timer: i32,
    air: i32,
    fire: i32,
    frozen: i32,
    fall: f64,
    /// (效果, 剩几刻, 等级)
    effects: Vec<(String, i32, u8)>,
    /// 关了粒子或图标的效果：(效果, 有没有粒子, 有没有图标)（mod-effects-particles D12）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effect_flags: Vec<(String, bool, bool)>,
    /// 哪些是信标这类给的（`ambient`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effect_ambient: Vec<String>,
    dead: Option<String>,
    /// 改过的属性。
    #[serde(default, skip_serializing_if = "sim::attribute::SavedAttrs::is_empty")]
    attributes: sim::attribute::SavedAttrs,
    /// 经验和分数。
    #[serde(default, skip_serializing_if = "sim::experience::Xp::is_empty")]
    xp: sim::experience::Xp,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WorldData {
    version: u32,
    /// 显示的名字；老存档没有，用目录名。
    #[serde(default)]
    pub name: String,
    /// 第几次存档，各维度的 `level.json` 里也写着（[`DimensionData`]）。
    #[serde(default)]
    saved: u64,
    /// 64 位有符号数（26.3 `WorldOptions.seed`）；以前是 0 到 2³²−1，读成同一个数。
    pub seed: i64,
    terrain: String,
    /// 真实地球的世界写它，其余看 [`Self::origin`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    earth: Option<EarthData>,
    /// 真实地球、超平坦的世界不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generator: Option<GeneratorData>,
    /// 主世界以外的维度：id 对着 `LevelStem.CODEC` 的写法（`{"type": …, "generator": …}`，原样）。没有时不写。
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub dimensions: serde_json::Map<String, serde_json::Value>,
    pub time: f64,
    /// 房主是谁（26.3 `PrimaryLevelData.singlePlayerUUID`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singleplayer_uuid: Option<UuidText>,
    /// 房主。盘上不在这里，在他自己的文件里：写之前 [`Self::split`]，读完 `adopt`，重生点、末影箱、说过的提示也是。
    /// None：他的文件丢了，或者没有房主。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerData>,
    /// 原版命令的数据：记分板、标签、存储、排期（`vanilla_commands::save`）；没有这一项的旧存档是空的。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<serde_json::Value>,
    /// 允不允许作弊；旧存档没有这一项，看 [`Self::allows_commands`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_commands: Option<bool>,
    /// 模组挂在服务器上的数据（openspec 变更 level-identity D3）；没有时不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server_data: Option<serde_json::Map<String, serde_json::Value>>,
    /// 世界出生点；没有这一项的世界（别的预设、旧存档）用原点（openspec 变更 vanilla-spawn）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_spawn: Option<[i32; 3]>,
    /// 世界出生点的朝向：偏航、俯仰；是 0、0 时不写（openspec 变更 commands-rules）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_spawn_angle: Option<[f32; 2]>,
    /// 玩家的重生点是 `spawnpoint` 定的：俯仰角；睡床定的不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawn_forced: Option<f32>,
    /// 游戏规则、难度、默认游戏模式（`sim::gamerules::save`）；没有这一项的旧存档用默认值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_rules: Option<serde_json::Value>,
    /// 几个世界共用的；内存里在 [`Self::overworld`] 的 `level` 里。
    #[serde(default)]
    shared: SharedLevel,
    /// 主世界自己的，盘上在它的 `level.json`：写之前 [`Self::detach`]。
    #[serde(skip)]
    pub overworld: DimensionData,
}

/// 一个维度自己的（`level.json`）。命令数据按生物、掉落物在这里排第几认它们，所以要和 `world.json` 是同一次存的
/// （openspec 变更 level-set，design.md D7）。
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DimensionData {
    version: u32,
    /// 第几次存档，和 [`WorldData::saved`] 对得上才是同一次写的。
    #[serde(default)]
    saved: u64,
    /// 有树和花草以前就动过的列：那里不长，免得戳穿盖好的东西。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bare: Vec<(i32, i32)>,
    #[serde(default)]
    drops: Vec<Drop>,
    #[serde(default)]
    pub level: LevelData,
    #[serde(default)]
    mobs: Vec<MobData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hives: Vec<HiveData>,
    /// 每个区块有人待过几刻（`InhabitedTime`），按区块坐标排；没有的是 0。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inhabited: Vec<([i32; 2], u64)>,
    /// 兴趣点（`PoiSection.Packed`），按位置排；这里没有的在区块进入生物范围时补上。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    poi: Vec<PoiData>,
    /// 世界边界（`sim::border::Border::save`）；是默认的时不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<serde_json::Value>,
    /// `/forceload` 强制加载的区块。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forceloads: Vec<(i32, i32)>,
    /// 读出来的和 `world.json` 不是同一次存的：命令数据里说的「第几只」对不上了。
    #[serde(skip)]
    torn: bool,
}

/// 几个世界共用、内存里在 `Level` 上的（`world.json` 的 `shared`）。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct SharedLevel {
    time: u64,
    weather: WeatherData,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    maps: Vec<MapData>,
}

impl Default for DimensionData {
    fn default() -> Self {
        Self { version: VERSION, saved: 0, bare: Vec::new(), drops: Vec::new(), level: LevelData::default(), mobs: Vec::new(), hives: Vec::new(), inhabited: Vec::new(), poi: Vec::new(), border: None, forceloads: Vec::new(), torn: false }
    }
}

impl DimensionData {
    /// 边界、强制加载的、不长植被的列另外填。
    pub fn capture(drops: &Drops, level: LevelData, mobs: &sim::mob::Mobs) -> Self {
        let alive: Vec<&Mob> = mobs.list.iter().filter(|m| m.alive()).collect();
        let tie = |t: Tie| {
            Some(match t {
                Tie::Hand(sim::mob::PLAYER) => TieData::Player,
                Tie::Hand(_) => TieData::Other,
                Tie::Post(p) => TieData::Post(p.to_array()),
                Tie::Mob(id) => TieData::Mob(alive.iter().position(|m| m.id == id)? as u32),
            })
        };
        let mut hives: Vec<HiveData> = mobs
            .hives
            .iter()
            .map(|(p, h)| HiveData::of(*p, h))
            .collect();
        hives.sort_by_key(|h| h.pos);
        let mut inhabited: Vec<([i32; 2], u64)> = mobs.inhabited.iter().map(|(&(x, z), &n)| ([x, z], n)).collect();
        inhabited.sort_unstable();
        let poi = mobs.poi.pack().into_iter().map(|p| PoiData { pos: p.pos.to_array(), ty: p.ty, free_tickets: p.free_tickets }).collect();
        let mobs = alive
            .iter()
            .map(|m| MobData { leash: m.leash.and_then(tie), on: (m.on != 0).then(|| alive.iter().position(|o| o.id == m.on)).flatten().map(|i| i as u32), ..MobData::of(m) })
            .collect();
        let drops = drops
            .list
            .iter()
            .filter(|i| i.picked.is_none())
            .filter_map(|i| {
                Some(Drop { pos: i.pos.to_array(), delta: i.delta.to_array(), item: pack(Some(i.stack.clone()))?, age: i.age, pickup_delay: i.pickup_delay })
            })
            .collect();
        Self { drops, level, mobs, hives, inhabited, poi, ..Self::default() }
    }

    /// 共用的那几项拿走，剩下的才是这个维度的 `level.json`。
    fn detach(&mut self) -> SharedLevel {
        let l = &mut self.level;
        SharedLevel { time: std::mem::take(&mut l.time), weather: std::mem::take(&mut l.weather), maps: std::mem::take(&mut l.maps) }
    }
}
/// 一个兴趣点（`PoiRecord.Packed`，字段名照原版）。
#[derive(Serialize, Deserialize, Clone, Debug)]
struct PoiData {
    pos: [i32; 3],
    #[serde(rename = "type")]
    ty: String,
    #[serde(default)]
    free_tickets: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct HiveData {
    pos: [i32; 3],
    bees: Vec<GuestData>,
}

impl HiveData {
    fn of(p: IVec3, h: &bee::Hive) -> Self {
        HiveData {
            pos: p.to_array(),
            bees: h.bees.iter().map(|g| GuestData { ticks: g.ticks, min: g.min, nectar: g.nectar, age: g.age, health: g.health, flower: g.flower.map(|f| f.to_array()) }).collect(),
        }
    }

    fn back(&self) -> bee::Hive {
        let bees = self.bees.iter().map(|g| bee::Guest {
            ticks: g.ticks.min(i32::MAX as u32),
            min: g.min.min(i32::MAX as u32),
            nectar: g.nectar,
            age: g.age,
            health: g.health,
            flower: g.flower.map(Into::into),
        }).collect();
        bee::Hive { bees }
    }
}

/// 模组附件里的一格方块（[`sim::hooks::BlockSnapshot`]，carryon-logic design.md D4）。
#[derive(Serialize, Deserialize, Clone, Debug)]
struct SnapshotData {
    state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entity: Option<Inside>,
}

/// 装上模组附件里物品、方块、生物的写法，和存档里别处的一样（烟花、枪、染色都留着，ftb-essentials-mod design.md D1、
/// carryon-logic design.md D4）。方块、生物身上的附件按 `hooks`（启动时那份总线）认。读存档之前调，进程里第一次有效。
pub fn install_codecs(hooks: &Arc<sim::hooks::Hooks>) {
    crate::stack::init();
    use sim::hooks::{BlockSnapshot, SnapshotCodec};
    static HOOKS: std::sync::OnceLock<Arc<sim::hooks::Hooks>> = std::sync::OnceLock::new();
    let _ = HOOKS.set(hooks.clone());
    fn hooks_now() -> &'static sim::hooks::Hooks {
        HOOKS.get().expect("上面刚放进去")
    }
    fn json(v: impl Serialize) -> serde_json::Value {
        serde_json::to_value(v).expect("存档的数据写得成 JSON")
    }
    sim::hooks::server::set_stack_codec((|s| pack(Some(s)).map(json), |v| unpack(&serde_json::from_value(v.clone()).ok())));
    sim::hooks::set_snapshot_codec(SnapshotCodec {
        save_block: |b| json(SnapshotData { state: world::name_of(b.state), entity: b.entity.as_deref().map(|e| Inside::of(IVec3::ZERO, e)) }),
        load_block: |v| {
            let d: SnapshotData = serde_json::from_value(v.clone()).ok()?;
            let state = block_named(&d.state, "模组带着的方块")?;
            Some(BlockSnapshot { state, entity: d.entity.map(|e| Arc::new(e.back(state, hooks_now()))) })
        },
        save_mob: |m| json(MobData::of(m)),
        load_mob: |v| MobData::back(&serde_json::from_value(v.clone()).ok()?, hooks_now()),
    });
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct GuestData {
    ticks: u32,
    min: u32,
    nectar: bool,
    age: i32,
    health: f32,
    flower: Option<[i32; 3]>,
}

/// 绳子另一头：在人手里、哪根栅栏、第几只动物。
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "snake_case")]
enum TieData {
    /// 房主牵着。
    Player,
    /// 别的玩家牵着：读回来他不在场，第一刻就断，掉一根拴绳。
    Other,
    Post([i32; 3]),
    Mob(u32),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct MobData {
    kind: String,
    pos: [f64; 3],
    yaw: f32,
    health: f32,
    age: i32,
    love: u16,
    variant: u8,
    color: u8,
    flags: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leash: Option<TieData>,
    /// 驯服它的玩家；以前的存档没有，算 0 号位的。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<UuidText>,
    /// 上次伤害它的玩家和剩余刻数。只存 UUID，免得读档后指向别人。
    #[serde(default, deserialize_with = "field_or_default", skip_serializing_if = "Option::is_none")]
    player_credit: Option<(UuidText, u16)>,
    /// 摞在第几只头上。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on: Option<u32>,
    /// 蜜蜂的巢。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hive: Option<[i32; 3]>,
    /// 身上的效果：(效果, 剩几刻, 等级, 有没有粒子, 有没有图标)（mod-effects-particles D12）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<(String, i32, u8, bool, bool)>,
    /// 哪些是信标这类给的（`ambient`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effect_ambient: Vec<String>,
    /// 模组挂的附件（id → 值）、模组实体自己的字段、永久的属性修饰符（mod-entity-ai design.md D5）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachments: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mod_data: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    modifiers: Vec<sim::mob::ext::SavedModifier>,
    /// 改过的属性基础值。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bases: Vec<(String, f64)>,
    /// `Brain` 的记忆，照原版的样子：`{"memories": {全名: {"value": …, "ttl": …}}}`（vanilla-extra-villagers design.md D10）。
    #[serde(rename = "Brain", default, skip_serializing_if = "Option::is_none")]
    brain: Option<serde_json::Value>,
    /// 躺在哪张床上（原版的 `sleeping_pos`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sleeping_pos: Option<[i32; 3]>,
    /// 还要烧几刻（原版的 `Fire`）。
    #[serde(default, skip_serializing_if = "not_burning")]
    fire: i16,
    /// 手里、身上的东西：(哪一格, 东西)（原版的 `equipment`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    equipment: Vec<(String, Item)>,
    /// 这几件死了掉出来的机会（原版的 `drop_chances`）：(哪一格, 机会)，和平常一样的不写。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    drop_chances: Vec<(String, f32)>,
}

fn not_burning(fire: &i16) -> bool {
    *fire <= 0
}

impl PlayerData {
    pub fn capture(p: &sim::player::Player, inv: &Inventory) -> Self {
        use sim::player::GameMode::*;
        Self {
            pos: p.pos.to_array(),
            yaw: p.y_rot,
            pitch: p.x_rot,
            mode: match p.mode {
                Survival => "survival",
                Creative => "creative",
                Spectator => "spectator",
            }
            .into(),
            flying: p.flying,
            selected: inv.selected,
            death_dropped: !p.alive() && inv.death_dropped,
            items: inv.items.iter().map(|s| pack(s.clone())).collect(),
            armor: inv.armor.iter().map(|s| pack(s.clone())).collect(),
            offhand: pack(inv.offhand.clone()),
            extra: {
                let at = inv.extra.table().slots().iter().zip(&inv.extra.slots).zip(&inv.extra.hidden);
                at.filter(|((_, s), h)| s.is_some() || **h).map(|((a, s), &hidden)| ExtraData { slot: a.id.to_string(), nth: a.nth, item: pack(s.clone()), hidden }).collect()
            },
            loose: std::iter::once(inv.carried.clone()).chain(inv.craft.clone()).filter_map(pack).collect(),
            // 要看世界里的生物，由 `PlayerData::of` 填
            root_vehicle: None,
            vitals: Some({
                let v = &p.vitals;
                VitalsData {
                    health: v.health,
                    absorption: v.absorption,
                    food: v.food,
                    saturation: v.saturation,
                    exhaustion: v.exhaustion,
                    food_timer: v.food_timer,
                    air: v.air,
                    fire: v.fire,
                    frozen: v.frozen,
                    fall: p.fall_distance,
                    effects: v.effects.iter().map(|&(e, t, a)| (e.name().into(), t, a)).collect(),
                    effect_flags: v.flags.iter().filter(|x| v.has(x.0)).map(|(e, f)| (e.name().into(), f.visible, f.show_icon)).collect(),
                    effect_ambient: v.flags.iter().filter(|x| v.has(x.0) && x.1.ambient).map(|x| x.0.name().into()).collect(),
                    dead: v.dead.clone(),
                    attributes: v.attrs.save(),
                    xp: p.xp.clone(),
                }
            }),
            attachments: p.attachments.save(),
        }
    }

    pub fn game_mode(&self) -> sim::player::GameMode {
        match self.mode.as_str() {
            "survival" => sim::player::GameMode::Survival,
            "spectator" => sim::player::GameMode::Spectator,
            _ => sim::player::GameMode::Creative,
        }
    }

    /// 恢复血量、饥饿这些。
    pub fn restore_vitals(&self, p: &mut sim::player::Player) {
        let Some(d) = &self.vitals else { return };
        let effect = sim::vitals::Effect::parse;
        p.fall_distance = d.fall;
        p.xp = d.xp.clone();
        p.xp.sanitize();
        p.vitals = sim::vitals::Vitals {
            health: d.health,
            absorption: d.absorption,
            food: d.food,
            saturation: d.saturation,
            exhaustion: d.exhaustion,
            food_timer: d.food_timer,
            air: d.air,
            fire: d.fire,
            frozen: d.frozen,
            effects: d.effects.iter().filter_map(|(n, t, a)| Some((effect(n)?, *t, *a))).collect(),
            flags: d.effect_flags.iter().filter_map(|(n, visible, show_icon)| Some((effect(n)?, sim::effect::EffectFlags { visible: *visible, show_icon: *show_icon, ambient: d.effect_ambient.contains(n) }))).collect(),
            dead: d.dead.clone(),
            attrs: sim::attribute::Attrs::load(&d.attributes),
            ..Default::default()
        };
    }

    /// 恢复玩家的附件：按 `hooks` 里登记的附件类型认 id，认不得的写警告后跳过（design.md D7）。
    pub fn restore_attachments(&self, p: &mut sim::player::Player, hooks: &sim::hooks::Hooks) {
        p.attachments = attachments(&self.attachments, hooks);
    }

    /// 恢复物品栏；放不下的返回出去（扔在脚边）。
    pub fn restore(&self, inv: &mut Inventory) -> Vec<Stack> {
        inv.death_dropped = self.death_dropped && self.vitals.as_ref().is_some_and(|v| v.dead.is_some());
        for (d, s) in inv.items.iter_mut().zip(&self.items) {
            *d = unpack(s);
        }
        for (d, s) in inv.armor.iter_mut().zip(&self.armor) {
            *d = unpack(s);
        }
        inv.offhand = unpack(&self.offhand);
        for e in &self.extra {
            let k = inv.extra.table().slots().iter().position(|a| a.id.as_str() == e.slot && a.nth == e.nth);
            match k {
                Some(k) => (inv.extra.slots[k], inv.extra.hidden[k]) = (unpack(&e.item), e.hidden),
                None => world::log::warn(format!("存档里玩家的格子 {} 没有模组登记，里面的东西丢掉", e.slot)),
            }
        }
        inv.selected = self.selected.min(8);
        let mut rest = Vec::new();
        for i in &self.loose {
            if let Some(s) = unpack(&Some(i.clone())) {
                let left = inv.add(s.clone(), false);
                if left > 0 {
                    rest.push(Stack { count: left, ..s });
                }
            }
        }
        rest
    }
}

impl WorldData {
    /// 地形先记成超平坦，别的由 [`Self::set_terrain`] 写。
    pub fn capture(name: &str, seed: i64, time: f64, player: PlayerData, drops: &Drops, level: LevelData, mobs: &sim::mob::Mobs) -> Self {
        let overworld = DimensionData::capture(drops, level, mobs);
        Self { version: VERSION, name: name.into(), saved: 0, seed, terrain: FLAT.into(), earth: None, generator: None, dimensions: Default::default(), time, singleplayer_uuid: None, player: Some(player), commands: None, allow_commands: None, server_data: None, world_spawn: None, world_spawn_angle: None, spawn_forced: None, game_rules: None, shared: SharedLevel::default(), overworld }
    }

    /// 主世界自己的那份拿走，剩下的才是 `world.json`。在 [`Self::split`] 之后调。
    pub(super) fn detach(&mut self) -> DimensionData {
        let mut d = std::mem::take(&mut self.overworld);
        self.shared = d.detach();
        d
    }

    /// 拼回来。
    fn attach(&mut self, mut d: DimensionData) {
        let s = std::mem::take(&mut self.shared);
        (d.level.time, d.level.weather, d.level.maps) = (s.time, s.weather, s.maps);
        self.overworld = d;
    }

    /// 记下几个世界共用的。
    pub fn set_shared(&mut self, shared: &sim::level::Shared) {
        self.server_data = shared.attachments.save();
    }

    /// 放回几个世界共用的。模组的附件按 `lv.hooks` 认，所以先装事件总线再调。
    pub fn restore_shared(&self, lv: &mut Level) {
        lv.shared.attachments = attachments(&self.server_data, &lv.hooks);
    }

    /// 允不允许作弊。没记的按玩家的游戏模式：创造允许，其余不允许（26.3 `LevelSettings.parse`）。
    pub fn allows_commands(&self) -> bool {
        self.allow_commands.unwrap_or(self.player.as_ref().is_some_and(|p| p.game_mode() == sim::player::GameMode::Creative))
    }

    /// 记下这个世界的地形从哪来：超平坦、真实地球照以前的写法，其余写 `generator`。
    pub fn set_terrain(&mut self, preset: Identifier, stem: &LevelStem) {
        let r = generator::installed();
        let is = |id| r.resolve_preset(preset) == r.resolve_preset(id) && r.resolve_generator(stem.generator) == r.resolve_generator(id) && stem.dimension == DimensionType::tall();
        let place = is(old_earth()).then(|| serde_json::from_value(stem.settings.clone()).ok()).flatten();
        let (terrain, generator) = match place {
            Some(_) => (EARTH, None),
            None if is(generator::flat_id()) => (FLAT, None),
            None => (GENERATED, Some(GeneratorData::new(preset, stem))),
        };
        (self.terrain, self.earth, self.generator) = (terrain.into(), place, generator);
    }

    /// 地形从哪来。没写 `generator` 的是真实地球（写了选地）或超平坦，换成同样的写法。
    pub fn origin(&self) -> GeneratorData {
        match (&self.generator, self.earth) {
            (Some(g), _) => g.clone(),
            (None, Some(e)) => GeneratorData::tall(old_earth(), serde_json::json!({ "lat": e.lat, "lon": e.lon, "scale": e.scale })),
            (None, None) => GeneratorData::tall(generator::flat_id(), serde_json::json!({})),
        }
    }

    /// 地形认不认得、生成器装没装。
    fn check(&self) -> Result<(), String> {
        if self.saved == u64::MAX {
            return Err("存档序号已用尽".into());
        }
        let known: &[&str] = match (&self.generator, self.earth) {
            (Some(_), _) => &[GENERATED],
            (None, Some(_)) => &[EARTH],
            (None, None) => &[FLAT],
        };
        if !known.contains(&self.terrain.as_str()) {
            return Err(format!("不认识这个世界的地形（{}）", self.terrain));
        }
        self.origin().check()
    }
}

impl DimensionData {
    /// 放回生物、蜂箱。返回存档里每只生物现在的编号；种类没注册、丢掉的，和 `world.json` 对不上的是 `u32::MAX`。
    pub fn restore_mobs(&self, mobs: &mut sim::mob::Mobs) -> Vec<u32> {
        mobs.inhabited = self.inhabited.iter().map(|&([x, z], n)| ((x, z), n)).collect();
        for h in &self.hives {
            mobs.hives.insert(h.pos.into(), h.back());
        }
        mobs.poi.unpack(self.poi.iter().map(|p| PackedPoi { pos: p.pos.into(), ty: p.ty.clone(), free_tickets: p.free_tickets }));
        let list = &self.mobs;
        // 种类名没注册的（模组卸掉了）丢掉，每个名字写一条警告（mod-entities design.md D7）
        let mut gone: Vec<(&str, u32)> = Vec::new();
        for d in list.iter().filter(|d| sim::mob::Kind::named(&d.kind).is_none()) {
            match gone.iter_mut().find(|g| g.0 == d.kind) {
                Some(g) => g.1 += 1,
                None => gone.push((&d.kind, 1)),
            }
        }
        for (name, n) in gone {
            world::log::warn(format!("存档里有 {n} 只种类是 {name} 的生物，这种生物没有注册（模组卸掉了？），丢掉"));
        }
        let back: Vec<Option<Mob>> = list.iter().map(|d| MobData::back(d, mobs.hooks())).collect();
        // 存盘的序号包括这次没有注册的生物。先换成留下来的那一批里的序号，再交给共享编号分配器。
        let mut next = 0u32;
        let kept: Vec<_> = back.iter().map(|m| m.as_ref().map(|_| {
            let i = next;
            next += 1;
            i
        })).collect();
        let remap = |i: u32| kept.get(i as usize).copied().flatten();
        let old = mobs.list.len();
        mobs.restore(back.into_iter().flatten().map(|mut m| {
            if let Some(Tie::Mob(i)) = &m.leash {
                m.leash = remap(*i).map(Tie::Mob);
            }
            m.on = m.on.checked_sub(1).and_then(remap).map_or(0, |i| i + 1);
            m
        }).collect());
        let mut ids = mobs.list[old..].iter().map(|m| m.id);
        kept.into_iter().map(|k| k.and_then(|_| ids.next()).filter(|_| !self.torn).unwrap_or(u32::MAX)).collect()
    }
}

impl MobData {
    fn of(m: &Mob) -> Self {
        let effects = m.effects.iter().map(|e| (e.effect.name().into(), e.duration, e.amplifier, e.visible, e.show_icon)).collect();
        let effect_ambient = m.effects.iter().filter(|e| e.ambient).map(|e| e.effect.name().into()).collect();
        let sim::mob::ext::SavedExt { attachments, mod_data, modifiers, bases, brain, sleeping_pos } = m.save_ext();
        let equipment = EquipmentSlot::ALL.into_iter().filter_map(|s| Some((s.name().to_string(), pack(m.item_by_slot(s))?))).collect();
        let plain = sim::mob::monster::DropChances::default();
        let drop_chances = EquipmentSlot::ALL.into_iter().zip(m.drop_chances().0).zip(plain.0).filter(|((_, c), p)| c != p).map(|((s, c), _)| (s.name().to_string(), c)).collect();
        MobData { fire: m.fire, player_credit: m.player_credit.map(|(id, n)| (id.into(), n)), equipment, drop_chances, attachments, mod_data, modifiers, bases, brain, sleeping_pos, effects, effect_ambient, leash: None, owner: m.owner.map(Into::into), on: None, hive: m.bee.hive.map(|p| p.to_array()), kind: m.kind.spec().name.into(), pos: m.pos.to_array(), yaw: m.yaw, health: m.health, age: m.age, love: m.love, variant: m.variant, color: m.color, flags: m.flags }    }

    /// 附件按 `hooks` 里登记的类型认。
    fn back(d: &MobData, hooks: &sim::hooks::Hooks) -> Option<Mob> {
        use sim::mob::Kind;
        {
            let mut m = Mob::default();
            m.kind = Kind::named(&d.kind)?;
            (m.pos, m.yaw, m.health, m.age, m.love) = (d.pos.into(), d.yaw, d.health, d.age, d.love);
            (m.variant, m.color, m.flags) = (d.variant, d.color & 15, d.flags);
            m.leash = d.leash.as_ref().map(|t| match *t {
                TieData::Player => Tie::Player,
                TieData::Other => Tie::Hand(sim::mob::player_id(u16::MAX)),
                TieData::Post(p) => Tie::Post(p.into()),
                TieData::Mob(i) => Tie::Mob(i),
            });
            m.owner = d.owner.map(Into::into);
            m.player_credit = d.player_credit.filter(|c| c.1 > 0).map(|(id, n)| (id.into(), n.min(100)));
            m.bee.hive = d.hive.map(Into::into);
            // 这次启动没有的效果跳过
            m.effects = d
                .effects
                .iter()
                .filter_map(|(n, t, a, visible, icon)| Some(sim::effect::MobEffectInstance::new(sim::vitals::Effect::parse(n)?, *t, *a).visible(*visible).show_icon(*icon).ambient(d.effect_ambient.contains(n))))
                .collect();
            // 同 leash：先放第几只 + 1，Mobs.restore 换成编号
            m.on = d.on.and_then(|i| i.checked_add(1)).unwrap_or(0);
            m.load_ext(&sim::mob::ext::SavedExt { attachments: d.attachments.clone(), mod_data: d.mod_data.clone(), modifiers: d.modifiers.clone(), bases: d.bases.clone(), brain: d.brain.clone(), sleeping_pos: d.sleeping_pos }, hooks);
            m.fire = d.fire;
            for (slot, chance) in &d.drop_chances {
                if let Some(s) = EquipmentSlot::named(slot) {
                    m.set_drop_chance(s, *chance);
                }
            }
            for (slot, item) in &d.equipment {
                if let Some(s) = EquipmentSlot::named(slot) {
                    m.set_item_slot(s, unpack(&Some(item.clone())));
                }
            }
            Some(m)
        }
    }
}

impl DimensionData {
    /// 返回存档里每个掉落物现在的编号；物品认不出来、丢掉的，和 `world.json` 对不上的是 `u32::MAX`。
    pub fn restore_drops(&self, drops: &mut Drops) -> Vec<u32> {
        let mut ids = Vec::new();
        for d in &self.drops {
            let mut id = u32::MAX;
            if let Some(s) = unpack(&Some(d.item.clone())) {
                drops.spawn_item(d.pos.into(), d.delta.into(), s, d.pickup_delay);
                if let Some(i) = drops.list.last_mut() {
                    i.age = d.age;
                    id = i.id;
                }
            }
            ids.push(if self.torn { u32::MAX } else { id });
        }
        ids
    }
}

struct Job {
    /// 只写玩家（有人离开）时是 None。
    world: Option<WorldJob>,
    players: Vec<(protocol::Uuid, PlayerFile)>,
}

struct WorldJob {
    parts: Vec<Part>,
    /// 拆掉了房主（[`WorldData::split`]）和主世界（[`WorldData::detach`]）的。
    world: WorldData,
}

/// 一个维度这次要写的（[`Save::part`]）。
pub struct Part {
    id: Identifier,
    regions: Vec<(Region, Vec<(Col, Arc<ColumnEdits>)>)>,
    /// `generated.json` 的内容；上次存档以后没变化是 None。
    generated: Option<Generated>,
    /// `biomes.json` 的内容；上次存档以后没变化是 None。
    biomes: Option<BiomeEdits>,
    data: DimensionData,
}

/// 一个维度没写成的。`level.json` 每次都整个写，不用记。
#[derive(Default)]
struct Lost {
    regions: Vec<Region>,
    generated: bool,
    biomes: bool,
}

/// 没写成的。
#[derive(Default)]
struct Failed {
    dimensions: Vec<(Identifier, Lost)>,
    players: Vec<protocol::Uuid>,
}

pub struct Save {
    pub(super) other_bare: HashMap<Identifier, Vec<Col>>,
    tx: Option<Sender<Job>>,
    /// 没写成功的，下次再写。
    failed: Receiver<Failed>,
    /// 世界目录。
    dir: PathBuf,
    /// 这次开局写过的玩家，各是最后一次的样子。
    known: HashMap<protocol::Uuid, PlayerFile>,
    /// 没写成的玩家，下次存档再写。
    owed: HashSet<protocol::Uuid>,
    /// 没写成的维度文件，等轮到那个维度时重新标记。
    lost: HashMap<Identifier, Lost>,
    /// 上一次存档是第几次（[`WorldData::saved`]）。
    saved: u64,
    /// 主世界以外的维度的写法，每次存档都写进 `world.json`（[`WorldData::dimensions`]）。
    pub(super) dimensions: serde_json::Map<String, serde_json::Value>,
    /// 数据包盖掉了主世界时，原来的预设和主世界：存档记的是它，数据包拿掉以后就回到它。
    pub(super) covered: Option<(Identifier, LevelStem)>,
    /// 上次交活以后又收到了没写成的。
    unwritten: bool,
    worker: Option<JoinHandle<()>>,
    /// 占住这个世界，另一个窗口打开时不会互相覆盖。
    _lock: fs::File,
    pub error: bool,
}

pub struct Loaded {
    pub save: Save,
    pub world: Option<WorldData>,
    /// 主世界的方块改动。
    pub edits: HashMap<Col, Arc<ColumnEdits>>,
    /// 主世界哪些列生成过（mod-worldgen design.md D6）。
    pub generated: Generated,
    pub(super) missing_generation: bool,
    /// 主世界里命令改过的群系（commands-terrain design.md D3）。
    pub biomes: BiomeEdits,
}

/// 盘上一个维度的样子。没有的文件是空的。
#[derive(Default)]
pub(super) struct Files {
    /// 没有 `level.json` 是 None。
    pub(super) data: Option<DimensionData>,
    pub(super) edits: HashMap<Col, Arc<ColumnEdits>>,
    pub(super) generated: Option<Generated>,
    pub(super) biomes: BiomeEdits,
}

/// 一个维度的目录（26.3 `DimensionType.getStorageFolder`）。`world` = 世界目录。
pub fn dimension_dir(world: &Path, id: Identifier) -> PathBuf {
    world.join("dimensions").join(id.namespace()).join(id.path())
}

/// `saved` = `world.json` 是第几次存的。
fn read_dimension(dir: &Path, saved: u64) -> Result<Files, String> {
    let rdir = dir.join("region");
    let mut edits = HashMap::new();
    let mut seen = HashSet::new();
    let names = match fs::read_dir(&rdir) {
        Ok(d) => d.collect::<Result<Vec<_>, _>>(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    };
    for e in names.map_err(|e| format!("读不了 {}：{e}", rdir.display()))? {
        let n = e.file_name().to_string_lossy().to_string();
        let Some(base) = n.strip_suffix(".bin").or_else(|| n.strip_suffix(".bin.bak")) else { continue };
        if !seen.insert(base.to_string()) {
            continue;
        }
        if let Some(cols) = read(&rdir.join(format!("{base}.bin")), decode)? {
            edits.extend(cols.into_iter().map(|(c, e)| (c, Arc::new(e))));
        }
    }
    let generated = read(&dir.join("generated.json"), |b| Generated::decode(b).map_err(Fail::Damaged)).unwrap_or_else(|e| {
        world::log::warn(format!("{e}；按没有这份记录处理：玩家改过的区块当作已经生成过"));
        None
    });
    let biomes = read(&dir.join("biomes.json"), |b| BiomeEdits::decode(b).map_err(Fail::Damaged)).unwrap_or_else(|e| {
        world::log::warn(format!("{e}；命令改过的群系没有了，照种子算"));
        None
    });
    Ok(Files { data: read_level(&dir.join("level.json"), saved)?, edits, generated, biomes: biomes.unwrap_or_default() })
}

/// 读 `level.json`，要和 `world.json` 是同一次存的：存到一半断电时它可能已经是新的一次，那就用备份。
/// 备份也对不上就照用正式文件，标成 [`DimensionData::torn`]。
fn read_level(p: &Path, saved: u64) -> Result<Option<DimensionData>, String> {
    let parse = |b: &[u8]| -> Result<DimensionData, Fail> {
        check_version(b)?;
        let mut data: DimensionData = serde_json::from_slice(b).map_err(|e| e.to_string())?;
        // 同 /forceload 的方块范围，防止后续转方块坐标、加邻居偏移时溢出。
        let valid = -1_875_000..1_875_000;
        let before = data.forceloads.len();
        data.forceloads.retain(|(x, z)| valid.contains(x) && valid.contains(z));
        if data.forceloads.len() != before {
            world::log::warn(format!("{} 有越界的强制加载区块，已跳过", p.display()));
        }
        Ok(data)
    };
    let mut now = read(p, parse)?;
    if now.as_ref().is_some_and(|d| d.saved == saved) {
        return Ok(now);
    }
    if let Some(old) = fs::read(suffix(p, ".bak")).ok().and_then(|b| parse(&b).ok()).filter(|d| d.saved == saved) {
        eprintln!("{} 是没存完的那一次，改用上一次的", p.display());
        // 挪开，免得下次保存时顶掉对得上的备份
        if p.exists() {
            let _ = fs::rename(p, suffix(p, ".unfinished"));
        }
        return Ok(Some(old));
    }
    if let Some(d) = &mut now {
        world::log::warn(format!("{} 和 world.json 不是同一次存的（第 {} 次、第 {saved} 次），生物和掉落物身上的标签、分数丢掉", p.display(), d.saved));
        d.torn = true;
    }
    Ok(now)
}

/// 盘上的世界能不能打开，只读：旧格式的、更新版本的、缺生成器的说明原因。没有世界、文件坏了都算能（坏了的另外报）。
fn openable(wpath: &Path) -> Result<(), String> {
    for p in [wpath.to_path_buf(), suffix(wpath, ".bak")] {
        match fs::read(p).map(|b| parse_world(&b)) {
            Ok(Ok(w)) => return w.check(),
            Ok(Err(Fail::Older(e) | Fail::Newer(e))) => return Err(e),
            Ok(Err(Fail::Damaged(_))) | Err(_) => {}
        }
    }
    Ok(())
}

/// 打开（或新建）一个世界。失败时说明原因，这次就不保存。
pub fn open(root: &Path, name: &str) -> Result<Loaded, String> {
    let dir = root.join(name);
    let wpath = dir.join("world.json");
    // 打不开的世界什么都不写，连 lock 也不建
    openable(&wpath)?;
    fs::create_dir_all(&dir).map_err(|e| format!("建不了存档目录 {}：{e}", dir.display()))?;
    let lock = lock(&dir.join("lock")).map_err(|_| "这个世界正被另一个窗口打开".to_string())?;

    // 占住以前可能被别人写过，再查一次
    let mut world = read(&wpath, parse_world)?;
    let saved = world.as_ref().map_or(0, |w| w.saved);
    let Files { data, edits, generated, biomes } = read_dimension(&dimension_dir(&dir, world::dimension::overworld()), saved)?;
    if let Some(w) = &mut world {
        w.check()?;
        if data.is_none() {
            world::log::warn(format!("{} 不见了，主世界里的生物、掉落物、方块实体都没了", dimension_dir(&dir, world::dimension::overworld()).join("level.json").display()));
        }
        w.attach(data.unwrap_or_default());
        if let Some(id) = w.singleplayer_uuid
            && let Some(f) = players::read_one(&dir, id.0)?
        {
            w.adopt(f);
        }
    }
    let missing_generation = generated.is_none();
    let generated = generated.unwrap_or_default();

    let (tx, rx) = channel::<Job>();
    let (ftx, failed) = channel::<Failed>();
    let home = dir.clone();
    let worker = std::thread::Builder::new()
        .name("save".into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                let bad = write_job(&dir, job);
                if let Some(f) = bad {
                    let _ = ftx.send(f);
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Loaded { save: Save { tx: Some(tx), failed, dir: home, known: HashMap::new(), owed: HashSet::new(), lost: HashMap::new(), saved, dimensions: Default::default(), other_bare: HashMap::new(), covered: None, unwritten: false, worker: Some(worker), _lock: lock, error: false }, world, edits, generated, missing_generation, biomes })
}

/// 写一件活。`world.json` 放最后，写成了才算存完；有 `level.json` 没写成时不写它，盘上还是上一次的。
/// 有没写成的就返回。
fn write_job(dir: &Path, job: Job) -> Option<Failed> {
    let mut bad = Failed::default();
    let mut whole = true;
    let world = job.world.map(|WorldJob { parts, world }| {
        let mut staged = Vec::new();
        for part in parts {
            let id = part.id;
            let home = dimension_dir(dir, id);
            let (lost, level) = write_part(&home, part);
            whole &= level;
            if level {
                staged.push(home.join("level.json"));
            }
            if !lost.regions.is_empty() || lost.generated || lost.biomes {
                bad.dimensions.push((id, lost));
            }
        }
        // 有一个维度的临时文件没写好，其他维度的正式文件和备份都留在原来那一代。
        for p in staged {
            if !whole {
                let _ = fs::remove_file(suffix(&p, ".tmp"));
            } else if let Err(e) = publish(&p) {
                eprintln!("存档失败（{}）：{e}", p.display());
                whole = false;
            }
        }
        world
    });
    for (id, f) in &job.players {
        if !whole {
            bad.players.push(*id);
        } else if let Err(e) = players::write_one(dir, *id, f) {
            eprintln!("存档失败（玩家 {id}）：{e}");
            bad.players.push(*id);
        }
    }
    if whole && let Some(world) = world {
        let ok = serde_json::to_vec_pretty(&world).map_err(|e| e.to_string()).and_then(|b| write(&dir.join("world.json"), &b).map_err(|e| e.to_string()));
        if let Err(e) = ok {
            eprintln!("存档失败（world.json）：{e}");
            whole = false;
        }
    }
    (!whole || !bad.dimensions.is_empty() || !bad.players.is_empty()).then_some(bad)
}

/// 写一个维度。返回没写成的，和 `level.json` 的临时文件写成了没有。
fn write_part(dir: &Path, part: Part) -> (Lost, bool) {
    let rdir = dir.join("region");
    // 建不了的话下面每个文件都写不成，各自报
    let _ = fs::create_dir_all(if part.regions.is_empty() { dir } else { &rdir });
    let put = |p: PathBuf, b: Vec<u8>| write(&p, &b).inspect_err(|e| eprintln!("存档失败（{}）：{e}", p.display())).is_ok();
    let generated = part.generated.is_some_and(|g| !put(dir.join("generated.json"), g.encode()));
    let biomes = part.biomes.is_some_and(|b| !put(dir.join("biomes.json"), b.encode()));
    let regions = part.regions.into_iter().filter(|(r, cols)| !put(rdir.join(format!("r.{}.{}.bin", r.0, r.1)), encode(cols))).map(|r| r.0).collect();
    let level = match serde_json::to_vec_pretty(&part.data) {
        Ok(b) => stage(&dir.join("level.json"), &b).inspect_err(|e| eprintln!("存档失败（{}/level.json）：{e}", dir.display())).is_ok(),
        Err(e) => {
            eprintln!("存档失败（{}）：{e}", dir.display());
            false
        }
    };
    (Lost { regions, generated, biomes }, level)
}

impl Save {
    pub(super) fn read_other(&self, id: Identifier) -> Result<Files, String> {
        read_dimension(&dimension_dir(&self.dir, id), self.saved)
    }

    /// 在取走脏标记以前检查；最大值是读档时拒绝的序号，不能写出去。
    pub(super) fn can_save(&mut self) -> bool {
        if self.saved < u64::MAX - 1 {
            return true;
        }
        self.error = true;
        world::log::warn("存档序号已用尽，不能再写入");
        false
    }

    /// 取好维度 `id` 这次要写的：主线程只复制引用，不等磁盘。只碰区块数据那一半。
    pub fn part(&mut self, id: Identifier, store: &mut world::chunks::ChunkStore, data: DimensionData) -> Part {
        self.collect();
        self.reclaim(id, store);
        let dirty = std::mem::take(&mut store.dirty_regions);
        let mut regions: HashMap<Region, Vec<(Col, Arc<ColumnEdits>)>> = dirty.iter().map(|&r| (r, Vec::new())).collect();
        if !dirty.is_empty() {
            for (&c, e) in store.edits() {
                if let Some(v) = regions.get_mut(&region_of(c)) {
                    v.push((c, e.clone()));
                }
            }
        }
        let generated = std::mem::take(&mut store.generated.dirty).then(|| store.generated.clone());
        let biomes = store.terrain().edited_biomes().and_then(|e| e.take_dirty());
        Part { id, regions: regions.into_iter().collect(), generated, biomes, data }
    }

    /// 交给后台线程写。`world` 是拆掉了房主和主世界的，房主和在场的别人都在 `players` 里，每个维度在 `parts` 里。
    pub fn submit(&mut self, mut world: WorldData, mut parts: Vec<Part>, mut players: Vec<(protocol::Uuid, PlayerFile)>) {
        self.collect();
        self.error = std::mem::take(&mut self.unwritten);
        if !self.can_save() {
            return;
        }
        self.saved += 1;
        world.saved = self.saved;
        for p in &mut parts {
            p.data.saved = self.saved;
        }
        self.known.extend(players.iter().cloned());
        // 上次没写成、现在已经走了的
        for id in std::mem::take(&mut self.owed) {
            if !players.iter().any(|p| p.0 == id)
                && let Some(f) = self.known.get(&id)
            {
                players.push((id, f.clone()));
            }
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job { world: Some(WorldJob { parts, world }), players });
        }
    }

    /// 收后台的写入结果。
    fn collect(&mut self) {
        while let Ok(f) = self.failed.try_recv() {
            (self.error, self.unwritten) = (true, true);
            for (id, l) in f.dimensions {
                let to = self.lost.entry(id).or_default();
                to.regions.extend(l.regions);
                to.generated |= l.generated;
                to.biomes |= l.biomes;
            }
            self.owed.extend(f.players);
        }
    }

    /// 维度 `id` 没写成的重新标记，下次再试。
    fn reclaim(&mut self, id: Identifier, store: &mut world::chunks::ChunkStore) {
        let Some(l) = self.lost.remove(&id) else { return };
        store.dirty_regions.extend(l.regions);
        store.generated.dirty |= l.generated;
        if l.biomes && let Some(e) = store.terrain().edited_biomes() {
            e.mark_dirty();
        }
    }

    /// 看看上次写成了没有（[`Self::error`]）。
    pub fn poll(&mut self) {
        self.collect();
        self.unwritten = false;
    }

    /// 等后台全部写完（退出时用）。
    pub fn finish(&mut self) {
        self.tx = None;
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// 世界列表里的一项。
pub struct Info {
    pub dir: String,
    pub name: String,
    pub seed: i64,
    /// 世界预设的 id。
    pub preset: String,
    /// 生成器的设置（“重新创建”用）；超平坦是 None。
    pub settings: Option<serde_json::Value>,
    pub mode: String,
    pub allow_commands: bool,
    pub difficulty: Difficulty,
    pub played: std::time::SystemTime,
    /// 读不了的原因。
    pub broken: Option<String>,
}

/// 列出所有世界，最近玩的在前。
pub fn list(root: &Path) -> Vec<Info> {
    let mut out = Vec::new();
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path().join("world.json");
        let f = [p.clone(), suffix(&p, ".bak")].into_iter().find(|f| f.exists());
        let Some(f) = f else { continue };
        let dir = e.file_name().to_string_lossy().to_string();
        let played = fs::metadata(&f).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        // 和 `open` 一样：更新版本、旧格式的不改读备份，直接标成读不了
        let parse = |f: &Path| fs::read(f).map_err(|e| Fail::Damaged(e.to_string())).and_then(|b| parse_world(&b));
        let got = match parse(&f) {
            Err(Fail::Damaged(e)) => parse(&suffix(&p, ".bak")).map_err(|_| e),
            Err(Fail::Newer(e) | Fail::Older(e)) => Err(e),
            Ok(w) => Ok(w),
        };
        // 缺生成器的也打不开，列表里就标出来（不然“重新创建”会换成别的预设）
        let got = got.and_then(|w| w.origin().check().map(|()| w)).map(|mut w| {
            // 玩家的文件读不了时列表里照样有这个世界，只是不知道模式
            if w.player.is_none()
                && let Some(id) = w.singleplayer_uuid
            {
                w.player = players::peek(&e.path(), id.0);
            }
            w
        });
        out.push(match got {
            Ok(w) => {
                let g = w.origin();
                let settings = (g.preset != generator::flat_id().as_str()).then(|| g.settings());
                // 别名换成登记的名字，“重新创建”按它选预设
                let preset = generator::installed().preset(&g.preset).map_or(g.preset, |p| p.id.as_str().into());
                let difficulty = w.game_rules.as_ref().and_then(|r| Difficulty::by_name(r.get("difficulty")?.as_str()?)).unwrap_or_default();
                Info { allow_commands: w.allows_commands(), difficulty, name: if w.name.is_empty() { dir.clone() } else { w.name }, dir, seed: w.seed, preset, settings, mode: w.player.map(|p| p.mode).unwrap_or_default(), played, broken: None }
            }
            Err(e) => Info { name: dir.clone(), dir, seed: 0, preset: String::new(), settings: None, mode: String::new(), allow_commands: false, difficulty: Difficulty::default(), played, broken: Some(e) },
        });
    }
    out.sort_by(|a, b| b.played.cmp(&a.played));
    out
}

/// 新世界的目录名：去掉文件名不能用的字符，重名就加 (1)、(2)…（FileUtil.findAvailableName）。
pub fn free_dir(root: &Path, name: &str) -> String {
    let mut base: String = name.trim().chars().map(|c| if c.is_control() || "./\\:*?\"<>|\n\r\t`".contains(c) { '_' } else { c }).take(60).collect();
    let up = base.to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&up.as_str()) || (up.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")));
    if base.is_empty() || reserved {
        base = format!("World{base}");
    }
    if !root.join(&base).exists() {
        return base;
    }
    (1..).map(|i| format!("{base} ({i})")).find(|n| !root.join(n).exists()).unwrap()
}

/// 种子框里的字：空 = 随机，数字 = 直接用，其他 = Java 的 String.hashCode（WorldOptions.parseSeed）。
pub fn seed_of(s: &str) -> i64 {
    world::seed::parse(s).unwrap_or_else(world::seed::random)
}

/// 世界目录：名字只能是 saves 下面的一层，别的一律不认。
fn world_dir(root: &Path, dir: &str) -> Result<PathBuf, String> {
    if dir.is_empty() || dir == "." || dir == ".." || dir.contains(['/', '\\', ':']) {
        return Err("世界目录名不对".into());
    }
    let d = root.join(dir);
    if d.join("world.json").exists() || d.join("world.json.bak").exists() { Ok(d) } else { Err("找不到这个世界".into()) }
}

const BUSY: &str = "这个世界正被另一个窗口打开";

pub fn rename(root: &Path, dir: &str, name: &str) -> Result<(), String> {
    let d = world_dir(root, dir)?;
    let _lock = lock(&d.join("lock")).map_err(|_| BUSY)?;
    let p = d.join("world.json");
    // 别的版本的存档不改：照这个版本的结构写回去会丢掉认不得的字段
    let mut w = read(&p, parse_world)?.ok_or("找不到这个世界")?;
    w.name = name.trim().into();
    write(&p, &serde_json::to_vec_pretty(&w).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

pub fn delete(root: &Path, dir: &str) -> Result<(), String> {
    let d = world_dir(root, dir)?;
    drop(lock(&d.join("lock")).map_err(|_| BUSY)?);
    fs::remove_dir_all(&d).map_err(|e| e.to_string())
}

/// 备份成 `backups/<日期>_<世界>.zip`，返回 (文件名, 字节数)。
pub fn backup(root: &Path, backups: &Path, dir: &str) -> Result<(String, u64), String> {
    let d = world_dir(root, dir)?;
    let _lock = lock(&d.join("lock")).map_err(|_| BUSY)?;
    fs::create_dir_all(backups).map_err(|e| e.to_string())?;
    let t = local_time(std::time::SystemTime::now());
    let stem = format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}_{dir}", t[0], t[1], t[2], t[3], t[4], t[5]);
    let name = (0..).map(|i| if i == 0 { format!("{stem}.zip") } else { format!("{stem}_{i}.zip") }).find(|n| !backups.join(n).exists()).unwrap();
    let path = backups.join(&name);
    let tmp = suffix(&path, ".tmp");
    let work = || -> Result<(), String> {
        let mut z = zip::ZipWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let mut todo = vec![d.clone()];
        while let Some(cur) = todo.pop() {
            for e in fs::read_dir(&cur).map_err(|e| e.to_string())? {
                let p = e.map_err(|e| e.to_string())?.path();
                if p.is_dir() {
                    todo.push(p);
                } else if p.file_name().is_some_and(|n| n != "lock") {
                    let rel = p.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                    z.start_file(rel, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
                    z.write_all(&fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                }
            }
        }
        z.finish().map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    };
    if let Err(e) = work() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok((name, fs::metadata(&path).map_or(0, |m| m.len())))
}

/// 本地时间：年 月 日 时 分 秒。
#[cfg(windows)]
pub fn local_time(t: std::time::SystemTime) -> [u16; 6] {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME：1601 年起的 100 纳秒数
    let ft = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100) + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
            local = utc;
        }
    }
    [local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond]
}

#[cfg(not(windows))]
pub fn local_time(t: std::time::SystemTime) -> [u16; 6] {
    let s = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    // civil_from_days（UTC）
    let z = s.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let d = s.rem_euclid(86400);
    [(yoe + era * 400 + (m <= 2) as i64) as u16, m as u16, (doy - (153 * mp + 2) / 5 + 1) as u16, (d / 3600) as u16, (d / 60 % 60) as u16, (d % 60) as u16]
}

#[cfg(windows)]
fn lock(p: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(p)
}

#[cfg(not(windows))]
fn lock(p: &Path) -> std::io::Result<fs::File> {
    let f = fs::OpenOptions::new().write(true).create(true).truncate(false).open(p)?;
    f.try_lock().map_err(std::io::Error::other)?;
    Ok(f)
}

fn suffix(p: &Path, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_owned();
    o.push(s);
    o.into()
}

fn write(p: &Path, data: &[u8]) -> std::io::Result<()> {
    stage(p, data)?;
    publish(p)
}

fn stage(p: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = suffix(p, ".tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()
}

fn publish(p: &Path) -> std::io::Result<()> {
    let tmp = suffix(p, ".tmp");
    if p.exists() {
        fs::rename(p, suffix(p, ".bak"))?;
    }
    fs::rename(&tmp, p)
}

/// 读文件失败的几种：文件坏了（试备份），或者是更新版本、旧格式的（不试备份、不动文件，直接拒绝）。
#[derive(Debug)]
enum Fail {
    Damaged(String),
    Newer(String),
    Older(String),
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Damaged(e)
    }
}

impl From<&str> for Fail {
    fn from(e: &str) -> Self {
        Fail::Damaged(e.into())
    }
}

/// 存档版本 `version` 这个游戏认不认得。
fn known(version: u32) -> Result<(), Fail> {
    match version.cmp(&VERSION) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Greater => Err(Fail::Newer(format!("这个存档是更新版本的游戏建的（存档版本 {version}，这个游戏只认到 {VERSION}）"))),
        std::cmp::Ordering::Less => Err(Fail::Older(format!("旧格式（版本 {version}），请新建世界"))),
    }
}

/// 先只看 JSON 里的版本号（没写的算 0），再完整解析：别的版本改了字段的结构时，不会先解析失败被当成坏文件
/// （那样会去读旧备份、把文件改名成 `.damaged`）。
fn check_version(b: &[u8]) -> Result<(), Fail> {
    #[derive(Deserialize)]
    struct V {
        #[serde(default)]
        version: u32,
    }
    serde_json::from_slice::<V>(b).map_or(Ok(()), |v| known(v.version))
}

/// 读 `world.json`。
fn parse_world(b: &[u8]) -> Result<WorldData, Fail> {
    check_version(b)?;
    Ok(serde_json::from_slice::<WorldData>(b).map_err(|e| e.to_string())?)
}

/// 先读正式文件，不行读备份。都没有 = None；有但都坏了：改名留着，报错（不覆盖）。
/// 更新版本、旧格式的直接报错，不读备份、不改名。
fn read<T>(p: &Path, parse: impl Fn(&[u8]) -> Result<T, Fail>) -> Result<Option<T>, String> {
    let bak = suffix(p, ".bak");
    let mut why = None;
    for f in [p, &bak] {
        match fs::read(f) {
            Ok(b) => match parse(&b) {
                Ok(v) => {
                    if let Some(w) = &why {
                        eprintln!("存档文件 {} 坏了（{w}），已改用备份", p.display());
                        // 把坏的挪开，免得下次保存时顶掉好的备份。
                        let _ = fs::rename(p, suffix(p, ".damaged"));
                    }
                    return Ok(Some(v));
                }
                Err(Fail::Newer(e) | Fail::Older(e)) => return Err(e),
                Err(Fail::Damaged(e)) => why = Some(e),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("读不了 {}：{e}", f.display())),
        }
    }
    match why {
        None => Ok(None),
        Some(e) => Err(format!("{} 和它的备份都坏了：{e}", p.display())),
    }
}

pub(super) fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

fn encode(cols: &[(Col, Arc<ColumnEdits>)]) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(MAGIC);
    o.extend_from_slice(&VERSION.to_le_bytes());
    // 名表只放用到的
    let mut ids: Vec<world::BlockId> = cols.iter().flat_map(|c| c.1.values().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    o.extend_from_slice(&(ids.len() as u32).to_le_bytes());
    for &id in &ids {
        let n = world::name_of(id);
        o.extend_from_slice(&(n.len() as u16).to_le_bytes());
        o.extend_from_slice(n.as_bytes());
    }
    let mut cols: Vec<_> = cols.iter().filter(|c| !c.1.is_empty()).collect();
    cols.sort_by_key(|c| c.0);
    o.extend_from_slice(&(cols.len() as u32).to_le_bytes());
    for (c, e) in cols {
        o.extend_from_slice(&c.0.to_le_bytes());
        o.extend_from_slice(&c.1.to_le_bytes());
        o.extend_from_slice(&(e.len() as u32).to_le_bytes());
        let mut v: Vec<(u32, world::BlockId)> = e.iter().map(|(&k, &id)| (k, id)).collect();
        v.sort_unstable();
        for (k, id) in v {
            o.extend_from_slice(&k.to_le_bytes());
            o.extend_from_slice(&(ids.binary_search(&id).unwrap() as u16).to_le_bytes());
        }
    }
    let c = crc32(&o);
    o.extend_from_slice(&c.to_le_bytes());
    o
}

fn decode(b: &[u8]) -> Result<Vec<(Col, ColumnEdits)>, Fail> {
    if b.len() < 20 || &b[..4] != MAGIC {
        return Err("不是存档文件".into());
    }
    let (body, tail) = b.split_at(b.len() - 4);
    if crc32(body).to_le_bytes() != tail {
        return Err("校验不对".into());
    }
    let mut at = 4usize;
    let mut take = |n: usize| -> Result<&[u8], Fail> {
        let s = body.get(at..at + n).ok_or(Fail::from("文件不完整"))?;
        at += n;
        Ok(s)
    };
    macro_rules! num {
        ($t:ty) => {
            <$t>::from_le_bytes(take(std::mem::size_of::<$t>())?.try_into().unwrap())
        };
    }
    known(num!(u32))?;
    let n = num!(u32);
    let mut ids = Vec::new();
    for _ in 0..n {
        let l = num!(u16) as usize;
        let s = String::from_utf8_lossy(take(l)?).to_string();
        // 认不得的方块（去掉了的、模组没装的）当空气，写一条警告，别让整个世界打不开
        ids.push(block_named(&s, "区域文件，当空气读").unwrap_or(world::AIR));
    }
    let mut out = Vec::new();
    for _ in 0..num!(u32) {
        let c = (num!(i32), num!(i32));
        let cnt = num!(u32);
        let mut m = ColumnEdits::default();
        for _ in 0..cnt {
            let k = num!(u32);
            let id = ids.get(num!(u16) as usize).ok_or(Fail::from("方块序号超出名表"))?;
            m.insert(k, *id);
        }
        out.push((c, m));
    }
    Ok(out)
}

/// 存档测试的公共辅助（场景测试用）：不经过 Streamer 写存档、看区域文件的方块名表。
#[cfg(any(test, feature = "testkit"))]
pub mod testkit {
    use super::*;

    /// 把方块改动和世界写进 `root/name`，和游戏里保存走同一条路（后台线程写），等写完才返回。`edits` 里的列全部写出，
    /// 方块和 `world.overworld` 都是主世界的。
    pub fn write(root: &Path, name: &str, edits: &HashMap<Col, Arc<ColumnEdits>>, mut world: WorldData) -> Result<(), String> {
        let players = world.split().into_iter().collect();
        let data = world.detach();
        let mut l = open(root, name)?;
        let mut regions: HashMap<Region, Vec<(Col, Arc<ColumnEdits>)>> = HashMap::new();
        for (&c, e) in edits {
            regions.entry(region_of(c)).or_default().push((c, e.clone()));
        }
        let part = Part { id: world::dimension::overworld(), regions: regions.into_iter().collect(), generated: None, biomes: None, data };
        l.save.submit(world, vec![part], players);
        l.save.finish();
        l.save.poll();
        if l.save.error { Err("存档没写成".into()) } else { Ok(()) }
    }

    /// `root` 下建一个数据包目录 `name`。`files` 是 `data/` 下面的路径（`t/dimension/x.json`、`t/dimension_type/y.json`）和内容。
    pub fn pack_with_dimensions(root: &Path, name: &str, files: &[(&str, serde_json::Value)]) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pack.mcmeta"), serde_json::json!({ "pack": { "description": "", "min_format": 1, "max_format": 999 } }).to_string()).unwrap();
        for (f, v) in files {
            let p = dir.join("data").join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, v.to_string()).unwrap();
        }
        dir
    }

    /// 主世界的目录。
    pub fn overworld_dir(root: &Path, name: &str) -> PathBuf {
        dimension_dir(&root.join(name), world::dimension::overworld())
    }

    /// 主世界的 `level.json`：生物、掉落物、方块实体这些。
    pub fn level_json(root: &Path, name: &str) -> serde_json::Value {
        serde_json::from_slice(&fs::read(overworld_dir(root, name).join("level.json")).expect("应有 level.json")).expect("level.json 应是 JSON")
    }

    /// 改主世界的 `level.json`，连备份也不留。
    pub fn edit_level(root: &Path, name: &str, f: impl FnOnce(&mut serde_json::Value)) {
        let (p, mut v) = (overworld_dir(root, name).join("level.json"), level_json(root, name));
        f(&mut v);
        fs::write(&p, v.to_string()).expect("写 level.json");
        let _ = fs::remove_file(suffix(&p, ".bak"));
    }

    /// `root/name` 的房主的文件，按 `world.json` 的 `singleplayer_uuid` 找。
    pub fn host_file(root: &Path, name: &str) -> PathBuf {
        let w = root.join(name);
        let v: serde_json::Value = serde_json::from_slice(&fs::read(w.join("world.json")).expect("应有 world.json")).expect("world.json 应是 JSON");
        players::path(&w, v["singleplayer_uuid"].as_str().expect("world.json 应记着房主是谁").parse().expect("应是 UUID"))
    }

    /// 房主的文件的内容。
    pub fn host_json(root: &Path, name: &str) -> serde_json::Value {
        serde_json::from_slice(&fs::read(host_file(root, name)).expect("应有房主的文件")).expect("玩家文件应是 JSON")
    }

    /// 改房主的文件，连备份也不留。
    pub fn edit_host(root: &Path, name: &str, f: impl FnOnce(&mut serde_json::Value)) {
        let (p, mut v) = (host_file(root, name), host_json(root, name));
        f(&mut v);
        fs::write(&p, v.to_string()).expect("写玩家文件");
        let _ = fs::remove_file(suffix(&p, ".bak"));
    }

    /// `root/name` 的主世界全部区域文件的方块名表（原样的字符串），按文件名排序拼起来。
    pub fn region_names(root: &Path, name: &str) -> Vec<String> {
        let mut files: Vec<PathBuf> = fs::read_dir(overworld_dir(root, name).join("region")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "bin")).collect();
        files.sort();
        let mut out = Vec::new();
        for f in files {
            let b = fs::read(&f).unwrap_or_default();
            let n = b.get(8..12).map_or(0, |s| u32::from_le_bytes(s.try_into().unwrap()));
            let mut at = 12;
            for _ in 0..n {
                let Some(l) = b.get(at..at + 2) else { break };
                let l = u16::from_le_bytes(l.try_into().unwrap()) as usize;
                out.push(String::from_utf8_lossy(&b[at + 2..at + 2 + l]).to_string());
                at += 2 + l;
            }
        }
        out
    }

    /// 区域文件头里的存档版本（取第一个区域文件）。
    pub fn region_version(root: &Path, name: &str) -> Option<u32> {
        let mut files: Vec<PathBuf> = fs::read_dir(overworld_dir(root, name).join("region")).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "bin")).collect();
        files.sort();
        let b = fs::read(files.first()?).ok()?;
        Some(u32::from_le_bytes(b.get(4..8)?.try_into().ok()?))
    }

    /// 方块改动表里 `p` 这一格的方块（没改动过的是 None）。
    pub fn block_at(edits: &HashMap<Col, Arc<ColumnEdits>>, p: IVec3) -> Option<world::BlockId> {
        edits.get(&(p.x >> 4, p.z >> 4))?.get(&((p.x & 15) as u32 | ((p.z & 15) as u32) << 4 | (p.y as u32) << 8)).copied()
    }

    /// 往方块改动表里放一格。
    pub fn put(edits: &mut HashMap<Col, Arc<ColumnEdits>>, p: IVec3, id: world::BlockId) {
        let e = edits.entry((p.x >> 4, p.z >> 4)).or_default();
        Arc::make_mut(e).insert((p.x & 15) as u32 | ((p.z & 15) as u32) << 4 | (p.y as u32) << 8, id);
    }

    /// 一个空白世界：平坦地形，种子 7，生存模式的玩家站在原点，物品栏 `inv`，方块实体等在 `level` 里。
    pub fn world(inv: &Inventory, level: LevelData) -> WorldData {
        let p = sim::player::Player::new(glam::DVec3::new(0.5, 65.0, 0.5), sim::player::GameMode::Survival);
        WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(&p, inv), &Drops::new(), level, &sim::mob::Mobs::new(7))
    }

    /// 系统临时目录下一个新的 `rmc-test-<标签>-<进程号>-<序号>` 目录（已建好，里面是空的）；用完调 `fs::remove_dir_all`。
    pub fn temp_root(tag: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("rmc-test-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// 把 `crates/client/tests/data/<sample>/` 整个复制成 `root/<name>`。
    pub fn copy_sample(sample: &str, root: &Path, name: &str) {
        fn copy(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for e in fs::read_dir(from).unwrap().flatten() {
                let t = to.join(e.file_name());
                if e.path().is_dir() { copy(&e.path(), &t) } else { fs::copy(e.path(), t).unwrap(); }
            }
        }
        copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../client/tests/data").join(sample), &root.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::level::TICK_VANILLA;

    fn sample() ->Vec<(Col, Arc<ColumnEdits>)> {
        let a: ColumnEdits = [(0, 1u32), (65535, 0), (2000 << 8 | 7, 4)].into_iter().collect();
        let b: ColumnEdits = [(12, 5u32)].into_iter().collect();
        vec![((-33, 40), Arc::new(a)), ((5, -1), Arc::new(b))]
    }

    #[test]
    fn 蜂巢计时读回时限制到原版整数范围() {
        let guest = bee::Guest { ticks: u32::MAX, min: u32::MAX, ..Default::default() };
        let hive = HiveData::of(IVec3::ZERO, &bee::Hive { bees: vec![guest] }).back();
        assert_eq!((hive.bees[0].ticks, hive.bees[0].min), (i32::MAX as u32, i32::MAX as u32));
    }

    /// 写坏的大刻数读回来，往后走很多刻也还在包收得下的范围里（`sync/object.rs`）。
    #[test]
    fn broken_cloud_ticks_leave_room() {
        let item = pack(Some(Stack::new(1, 1))).unwrap();
        for n in [i32::MAX, i32::MIN] {
            let c = CloudData { pos: [0.0; 3], item: item.clone(), age: n, duration: n, wait_time: n, reapplication_delay: n, duration_on_use: n, radius_on_use: 0.0, radius_per_tick: 0.0, radius: 3.0, owner: None };
            let c = c.load().unwrap();
            for t in [c.age, c.duration, c.wait_time] {
                assert!(t.abs() <= sim::cloud::MAX_TICKS - 1_000_000, "{n} 读成了 {t}");
            }
        }
    }

    #[test]
    fn bad_orb_record_keeps_neighbors() {
        for (records, expected) in [(r#"[{"Value":3},null,7,[],{"Value":5}]"#, vec![3, 5]), ("false", vec![])] {
            let data: LevelData = serde_json::from_str(&format!(r#"{{"tnt_barrel":[true],"orbs":{records}}}"#)).unwrap();
            assert_eq!(data.tnt_barrel, [true]);
            assert_eq!(data.orbs.iter().map(|o| o.load().value).collect::<Vec<_>>(), expected);
        }
    }

    /// 经验球：缺的键用默认、写坏的数截断，都读得进来。
    #[test]
    fn broken_orbs_still_load() {
        let load = |text: &str| serde_json::from_str::<OrbData>(text).unwrap().load();
        let o = load(r#"{"Pos":[1.5,64.0,2.5]}"#);
        assert_eq!((o.pos, o.delta, o.value, o.count, o.age, o.health, o.fire), (glam::DVec3::new(1.5, 64.0, 2.5), glam::DVec3::ZERO, 0, 1, 0, 5, 0));
        let o = load(r#"{"Pos":[0,0,0],"Motion":[11,-3,-10.5],"Health":70000,"Age":-70000,"Value":65539,"Count":-2,"Fire":40000}"#);
        assert_eq!(o.delta, glam::DVec3::new(0.0, -3.0, 0.0), "快过 10 的那一轴当 0");
        assert_eq!((o.value, o.count, o.age, o.health, o.fire), (3, 1, -4464, 4464, -25536));
    }

    #[test]
    fn malformed_field_or_defaults_are_local() {
        let text = r#"{"time":37,"orbs":[{"Value":3},{"Pos":[1,2],"Motion":[1],"Count":4294967296,"Health":-4294967296,"Value":7},{"Pos":[1,2,3],"Value":17}]}"#;
        let data: LevelData = serde_json::from_str(text).unwrap();
        assert_eq!(data.time, 37);
        assert_eq!(data.orbs.len(), 3);
        let [a, b, c] = std::array::from_fn(|i| data.orbs[i].load());
        assert_eq!((a.pos, a.value), (glam::DVec3::ZERO, 3));
        assert_eq!((b.pos, b.delta, b.health, b.count, b.value), (glam::DVec3::ZERO, glam::DVec3::ZERO, 5, 1, 7));
        assert_eq!((c.pos.to_array(), c.value), ([1.0, 2.0, 3.0], 17));
    }

    #[test]
    fn orb_coordinates_are_bounded_before_collision() {
        let o = serde_json::from_str::<OrbData>(r#"{"Pos":[1e100,-1e90,-1e80],"Value":1}"#).unwrap().load();
        assert_eq!(o.pos.to_array(), [30_000_512.0, -20_000_000.0, -30_000_512.0]);
        assert_eq!(o.old, o.pos);
    }

    /// 原版按有符号短整数存储，负的着火计时也要保留。
    #[test]
    fn orb_signed_shorts() {
        let mut orb = Orb::new(glam::DVec3::ZERO, glam::DVec3::ZERO, 65537);
        (orb.fire, orb.age, orb.health) = (-1, 65538, 65539);
        let text = serde_json::to_string(&OrbData::of(&orb)).unwrap();
        let back = serde_json::from_str::<OrbData>(&text).unwrap().load();
        assert_eq!((back.fire, back.age, back.health, back.value), (-1, 2, 3, 1));
    }

    /// 以前的存档没有经验球这一栏；有球的存了读回来一样。
    #[test]
    fn orbs_round_trip() {
        let mut j = serde_json::to_value(LevelData::default()).unwrap();
        assert!(j.as_object_mut().unwrap().remove("orbs").is_none(), "没有球就不写");
        assert!(serde_json::from_value::<LevelData>(j).unwrap().orbs.is_empty());
        let mut lv = Level::new(1);
        let mut orb = Orb::new(glam::DVec3::new(-3.25, 70.5, 8.0), glam::DVec3::new(0.1, -0.2, 0.3), 37);
        (orb.count, orb.age, orb.health, orb.fire) = (4, 5999, 3, 77);
        lv.add_orb(orb.clone());
        let text = serde_json::to_string(&LevelData::capture(&lv, None)).unwrap();
        let back = serde_json::from_str::<LevelData>(&text).unwrap().orbs[0].load();
        assert_eq!(back, orb);
    }

    /// 测试辅助自己对不对：写一个存档、读回来。
    #[test]
    fn testkit_writes_and_reads() {
        use testkit::*;
        let root = temp_root("testkit");
        let mut e = HashMap::new();
        let stone = world::blocks::reg().default_of("stone").unwrap();
        put(&mut e, IVec3::new(-1, 64, 17), stone);
        write(&root, "w", &e, world(&Inventory::default(), LevelData::default())).unwrap();
        assert_eq!(region_names(&root, "w").len(), 1);
        assert_eq!(region_version(&root, "w"), Some(VERSION));
        let l = open(&root, "w").unwrap();
        assert_eq!(block_at(&l.edits, IVec3::new(-1, 64, 17)), Some(stone));
        assert_eq!(l.world.as_ref().unwrap().seed, 7);
        drop(l);
        copy_sample("save-unknown", &root, "u");
        assert_eq!(region_names(&root, "u").len(), 3);
        fs::remove_dir_all(&root).unwrap();
    }

    // monsters / 着火 / 存档读回；monsters / 手里的东西 / 存档读回
    #[test]
    fn mob_fire_and_gear_round_trip() {
        use sim::mob::Kind;
        let mut mobs = sim::mob::Mobs::new(1);
        let id = mobs.spawn(Kind::Cow, glam::DVec3::new(0.5, 64.0, 0.5), false, false);
        let plain = serde_json::to_value(MobData::of(mobs.get(id).unwrap())).unwrap();
        assert!(plain.get("fire").is_none() && plain.get("equipment").is_none() && plain.get("drop_chances").is_none(), "平常的不写：{plain}");
        let m = mobs.get_mut(id).unwrap();
        m.ignite(100);
        m.player_credit = Some(([1, 2, 3, 4], 56));
        m.set_item_slot(EquipmentSlot::MainHand, sim::item::Stack::named("iron_sword", 1));
        m.set_drop_chance(EquipmentSlot::MainHand, 2.0);
        let text = serde_json::to_string(&MobData::of(m)).unwrap();
        let back = MobData::back(&serde_json::from_str(&text).unwrap(), mobs.hooks()).unwrap();
        assert_eq!(back.fire, 100);
        assert_eq!(back.player_credit, Some(([1, 2, 3, 4], 56)));
        assert_eq!(back.item_by_slot(EquipmentSlot::MainHand).map(|s| s.name()), Some("iron_sword"));
        assert_eq!(back.item_by_slot(EquipmentSlot::OffHand), None);
        assert_eq!(back.drop_chances().0, mobs.get(id).unwrap().drop_chances().0);
        assert_eq!(back.drop_chances().0[EquipmentSlot::MainHand as usize], 2.0);
    }

    // monsters / 区域难度 / 随存档
    #[test]
    fn inhabited_time_round_trip() {
        let save = |mobs: &sim::mob::Mobs| serde_json::to_value(DimensionData::capture(&Drops::new(), LevelData::default(), mobs)).unwrap();
        let mut mobs = sim::mob::Mobs::new(1);
        assert!(save(&mobs).get("inhabited").is_none(), "没人待过的不写");
        mobs.inhabited = [((-3, 5), 3_600_000), ((0, 0), 7)].into();
        let w: DimensionData = serde_json::from_value(save(&mobs)).unwrap();
        let mut back = sim::mob::Mobs::new(1);
        back.inhabited.insert((9, 9), 1);
        w.restore_mobs(&mut back);
        assert_eq!(back.inhabited, mobs.inhabited);
    }

    #[test]
    fn region_round_trip() {
        let d = decode(&encode(&sample())).unwrap();
        assert_eq!(d.len(), 2);
        assert!(sample().iter().all(|(c, e)| d.iter().any(|(c2, e2)| c == c2 && **e == *e2)));
    }

    #[test]
    fn worlds_list_rename_backup_delete() {
        let root = std::env::temp_dir().join(format!("mcsv-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let p = sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival);
        let w = WorldData::capture("", 7, 0.0, PlayerData::capture(&p, &Inventory::default()), &Drops::new(), LevelData::default(), &sim::mob::Mobs::new(1));
        // 老存档没有 name
        let mut v = serde_json::to_value(&w).unwrap();
        v.as_object_mut().unwrap().remove("name");
        fs::create_dir_all(root.join("旧世界")).unwrap();
        fs::write(root.join("旧世界/world.json"), v.to_string()).unwrap();
        fs::create_dir_all(root.join("不是世界")).unwrap();
        let l = list(&root);
        assert_eq!((l.len(), l[0].name.as_str(), l[0].seed), (1, "旧世界", 7));
        assert_eq!(free_dir(&root, "旧世界"), "旧世界 (1)");
        assert_eq!(free_dir(&root, "a/b:c"), "a_b_c");
        assert_eq!(free_dir(&root, ".."), "__");
        rename(&root, "旧世界", "新名字").unwrap();
        assert_eq!(list(&root)[0].name, "新名字");
        let (z, n) = backup(&root, &root.join("backups"), "旧世界").unwrap();
        assert!(n > 0 && root.join("backups").join(z).exists());
        assert!(delete(&root, "不是世界").is_err() && delete(&root, "..").is_err() && delete(&root, "").is_err());
        delete(&root, "旧世界").unwrap();
        assert!(list(&root).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn corrupt_progress_does_not_convert_to_levels() {
        let mut p = sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival);
        p.xp.progress = 1e38;
        p.xp.level = -1;
        PlayerData::capture(&p, &Inventory::default()).restore_vitals(&mut p);
        assert_eq!((p.xp.progress, p.xp.level), (0.0, 0));
        p.give_xp(7);
        assert_eq!((p.xp.progress, p.xp.level), (0.0, 1));
    }

    #[test]
    fn vitals_round_trip() {
        use sim::vitals::{Cause, Effect};
        let mut p = sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival);
        p.hurt(Cause::Cactus, 5.0);
        (p.vitals.food, p.vitals.air, p.vitals.fire, p.fall_distance) = (7, 90, 40, 2.5);
        p.vitals.effects.push((Effect::Poison, 55, 1));
        let d = PlayerData::capture(&p, &Inventory::default());
        let mut v = serde_json::to_value(&d).unwrap();
        let d: PlayerData = serde_json::from_value(v.clone()).unwrap();
        let mut q = sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival);
        d.restore_vitals(&mut q);
        assert_eq!((q.vitals.health, q.vitals.food, q.vitals.air, q.vitals.fire, q.fall_distance), (15.0, 7, 90, 40, 2.5));
        assert_eq!(q.vitals.effects, p.vitals.effects);
        // 老存档没有：满血
        v.as_object_mut().unwrap().remove("vitals");
        let mut q = sim::player::Player::new(glam::DVec3::ZERO, sim::player::GameMode::Survival);
        serde_json::from_value::<PlayerData>(v).unwrap().restore_vitals(&mut q);
        assert_eq!((q.vitals.health, q.vitals.food), (20.0, 20));
    }

    /// 没有 `server_data` 的存档打得开；没有数据时不写这一项。
    #[test]
    fn save_without_server_data() {
        let mut lv = Level::new(1);
        let mut w = testkit::world(&Inventory::default(), LevelData::capture(&lv, None));
        w.set_shared(&lv.shared);
        let v = serde_json::to_value(&w).unwrap();
        assert!(v.get("server_data").is_none(), "{v}");
        serde_json::from_value::<WorldData>(v).unwrap().restore_shared(&mut lv);
        assert!(lv.shared.attachments.save().is_none());
    }

    #[test]
    fn weatherless_restore_keeps_only_shared_weather() {
        let mut source = Level::new(1);
        source.weather.set(2, 600);
        let data = LevelData::capture(&source, None);
        for sky in [true, false] {
            let mut lv = Level::new(1);
            Arc::make_mut(&mut lv.kind).has_skylight = sky;
            data.restore(&mut lv, &HashMap::new());
            assert_eq!((lv.weather.raining, lv.weather.thundering, lv.weather.rain_time), (true, true, 600));
            assert_eq!((lv.weather.is_raining(), lv.weather.is_thundering()), (sky, sky));
        }
    }

    /// 方块状态和方块实体分别落盘，从新开的世界读回。
    fn restart_ie(blocks: &[(IVec3, world::BlockId, BlockEntity)]) -> Level {
        use testkit::*;
        let mut before = Level::new(7);
        let mut edits = HashMap::new();
        for (p, id, b) in blocks {
            put(&mut edits, *p, *id);
            before.restore(*p, sim::level::kind(*id), b.clone());
        }
        let root = temp_root("ie-inventory");
        write(&root, "w", &edits, world(&Inventory::default(), LevelData::capture(&before, None))).unwrap();
        let mut after = Level::new(7);
        {
            let loaded = open(&root, "w").unwrap();
            loaded.world.as_ref().unwrap().overworld.level.restore(&mut after, &loaded.edits);
        }
        fs::remove_dir_all(&root).unwrap();
        after
    }

    /// 沉浸工程 / 蓝图架 / 重启后两角的蓝图和中间空格保持原位。
    #[test]
    fn restart_ie_blueprint_shelf() {
        let r = world::blocks::reg();
        let p = IVec3::new(2, 65, 3);
        let shelf = r.default_of("blueprint_shelf").unwrap();
        let shelf = r.with_bool(r.with_bool(shelf, "blueprint_0", true), "blueprint_8", true);
        let mut items = vec![None; 9];
        items[0] = Some(Stack::named("blueprint", 1).unwrap());
        items[8] = Some(Stack::named("blueprint", 1).unwrap().with_title(sim::item::Name::new("备用")));
        let after = restart_ie(&[(p, shelf, BlockEntity { items: items.clone(), ..Default::default() })]);
        assert_eq!(after.entities[&p].items, items);
        assert_eq!(sim::level::slot_count(shelf), 9);
    }

    /// 沉浸工程 / 双格工作台 / 副方块即使有数据也不另开一份物品格。
    #[test]
    fn restart_ie_workstation_slaves() {
        let r = world::blocks::reg();
        for name in ["ie_workbench", "circuit_table"] {
            let p = IVec3::new(3, 65, 2);
            let id = r.with_bool(r.default_of(name).unwrap(), "multiblockslave", true);
            assert!(r.is(id, "multiblockslave", "true"), "{name}");
            let after = restart_ie(&[(p, id, BlockEntity { data: [0, 0, 1, 0], ..Default::default() })]);
            assert_eq!(after.entities[&p].data[2], 1);
            assert!(after.entities[&p].items.is_empty(), "{name} 的副方块不应有物品格");
        }
    }

    /// 沉浸工程 / 电弧炉 / 重启后只有主方块有物品格，副方块留下位置数据。
    #[test]
    fn restart_ie_arc_furnace() {
        let r = world::blocks::reg();
        let p = IVec3::new(-1, 65, 3);
        let furnace = r.default_of("arc_furnace").unwrap();
        let master = r.with_bool(furnace, "multiblockslave", false);
        let slave = r.with_bool(furnace, "multiblockslave", true);
        assert!(r.is(master, "multiblockslave", "false") && r.is(slave, "multiblockslave", "true"));
        let mut items = vec![None; 26];
        items[0] = Some(Stack::named("iron_ingot", 5).unwrap());
        items[16] = Some(Stack::named("ingot_steel", 2).unwrap());
        let after = restart_ie(&[
            (p, master, BlockEntity { items: items.clone(), ..Default::default() }),
            (p + IVec3::X, slave, BlockEntity { data: [0, 0, 2, 0], ..Default::default() }),
        ]);
        assert_eq!(after.entities[&p].items, items);
        let part = &after.entities[&(p + IVec3::X)];
        assert_eq!(part.data[2], 2);
        assert!(part.items.is_empty(), "副方块不应另开物品格");
    }

    /// 沉浸工程 / 放在世界里的木箱 / 重启后普通和加固木箱的首尾格及中间空格都还在。
    #[test]
    fn placed_ie_crates_keep_items_after_restart() {
        use testkit::*;
        let mut level = Level::new(7);
        let mut edits = HashMap::new();
        let positions = [IVec3::new(-1, 65, 17), IVec3::new(2, 65, 17)];
        for (p, name) in positions.into_iter().zip(["crate", "reinforced_crate"]) {
            let id = world::blocks::reg().default_of(name).unwrap();
            put(&mut edits, p, id);
            level.adopt(p, id);
            let slots = &mut level.entities.get_mut(&p).unwrap().items;
            assert_eq!(slots.len(), 27);
            slots[0] = Some(Stack::named("iron_ingot", 5).unwrap());
            slots[26] = Some(Stack::named("diamond", 3).unwrap());
        }
        let root = temp_root("ie-crates");
        write(&root, "w", &edits, world(&Inventory::default(), LevelData::capture(&level, None))).unwrap();
        let mut restarted = Level::new(7);
        {
            let loaded = open(&root, "w").unwrap();
            loaded.world.as_ref().unwrap().overworld.level.restore(&mut restarted, &loaded.edits);
        }
        fs::remove_dir_all(&root).unwrap();
        for p in positions {
            let slots = &restarted.entities[&p].items;
            assert_eq!(slots.len(), 27, "重启后 {p} 的木箱格数");
            assert_eq!(slots, &level.entities[&p].items);
        }
    }

    #[test]
    fn level_round_trip() {
        let mut lv = Level::new(1);
        let id = |n: &str| world::blocks::reg().default_of(n).unwrap();
        let p = IVec3::new(-3, 70, 20);
        let e: ColumnEdits = [((p.x & 15) as u32 | ((p.z & 15) as u32) << 4 | (p.y as u32) << 8, id("chest"))].into_iter().collect();
        let edits = HashMap::from([((p.x >> 4, p.z >> 4), Arc::new(e))]);
        let mut items = vec![None; 27];
        items[5] = Some(Stack { damage: 7, ..Stack::named("iron_pickaxe", 1).unwrap() });
        lv.restore(p, sim::level::kind(id("chest")), BlockEntity { items: items.clone(), ..Default::default() });
        lv.schedule(p, 9, -1, true);
        let j = serde_json::to_string(&LevelData::capture(&lv, Some((p, 90.0)))).unwrap();
        let d: LevelData = serde_json::from_str(&j).unwrap();
        let mut b = Level::new(1);
        d.restore(&mut b, &edits);
        assert_eq!(b.entities[&p].items, items);
        assert_eq!(b.waiting(), vec![(9, -1, p, true, TICK_VANILLA)]);
        assert_eq!(d.spawn, Some((p.to_array(), 90.0)));
    }

    /// 烟花、地图、展示框、盔甲架、拴绳、蜂巢。
    #[test]
    fn things_round_trip() {
        use sim::item::{Burst, Firework};
        let f = Firework { flight: 3, bursts: vec![Burst { shape: 2, colors: vec![0xff0000], fade: vec![1, 2], trail: true, twinkle: false }] };
        let rocket = Stack::named("firework_rocket", 5).unwrap().with_firework(&f);
        let i = pack(Some(rocket));
        let i: Option<Item> = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
        assert_eq!((i.as_ref().unwrap().tag, unpack(&i).unwrap().firework()), (0, &f));
        let mut lv = Level::new(1);
        let mut m = sim::map::Map::new(300.0, -20.0, 2);
        (m.pixels[0], m.pixels[5000], m.pixels[16383]) = (7, 200, 9);
        let tag = lv.add_map(m);
        let map = Stack::named("filled_map", 1).map(|s| Stack { tag, ..s });
        lv.frames.push(Frame { pos: IVec3::new(1, 2, 3), dir: 4, glow: true, item: map, rot: 3 });
        let at = glam::DVec3::new(0.5, 64.0, 0.5);
        lv.stands.push(Stand { pos: at, old: at, vel: Default::default(), yaw: 45.0, gear: [Stack::named("elytra", 1), None, None], hit: 0, on_ground: false, key: 0 });
        let d: LevelData = serde_json::from_str(&serde_json::to_string(&LevelData::capture(&lv, None)).unwrap()).unwrap();
        let mut b = Level::new(1);
        d.restore(&mut b, &HashMap::new());
        assert_eq!((&b.frames, &b.stands), (&lv.frames, &lv.stands));
        assert_eq!((b.maps[0].center, b.maps[0].scale, &b.maps[0].pixels), (lv.maps[0].center, 2, &lv.maps[0].pixels));
        // 牛拴在栅栏上，猪拴在牛身上，蜂巢里有五只蜜蜂（命令给的能超过三只）
        let mut mobs = sim::mob::Mobs::new(1);
        let (cow, post) = (mobs.spawn(sim::mob::Kind::Cow, at, false, false), IVec3::new(2, 64, 2));
        mobs.spawn(sim::mob::Kind::Pig, at, false, false);
        mobs.list[0].leash = Some(Tie::Post(post));
        mobs.list[1].leash = Some(Tie::Mob(cow));
        mobs.add_hive(post);
        mobs.hives.get_mut(&post).unwrap().bees = vec![bee::Guest { ticks: 5, min: 600, nectar: true, health: 10.0, flower: Some(post), ..Default::default() }; 5];
        let w = DimensionData::capture(&Drops::new(), LevelData::default(), &mobs);
        let w: DimensionData = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        let mut n = sim::mob::Mobs::new(1);
        n.spawn(sim::mob::Kind::Cat, at, false, false);
        n.list.clear();
        w.restore_mobs(&mut n);
        assert_eq!(n.hives, mobs.hives);
        assert_eq!((n.list[0].leash, n.list[1].leash), (Some(Tie::Post(post)), Some(Tie::Mob(n.list[0].id))));
    }

    #[test]
    fn secondary_tick_delay_cannot_wrap() {
        let mut lv = Level::new(1);
        lv.time = 1;
        let d = LevelData { time: 1, ticks: vec![(u64::MAX, 0, [0, 5, 0], false), (6, 0, [1, 5, 0], false)], ..Default::default() };
        d.restore(&mut lv, &HashMap::new());
        let ticks = lv.waiting();
        assert_eq!(ticks.len(), 1);
        assert_eq!((ticks[0].0, ticks[0].2), (6, IVec3::new(1, 5, 0)));
    }

    #[test]
    fn secondary_mob_indices_are_local() {
        use sim::mob::{Kind, Mobs};
        let mut source = Mobs::new(1);
        for kind in [Kind::Cow, Kind::Pig, Kind::Cat] {
            source.spawn(kind, glam::DVec3::ZERO, false, false);
        }
        let mut data = DimensionData::capture(&Drops::new(), LevelData::default(), &source);
        data.mobs[0].kind = "rmc_test:gone".into();
        data.mobs[1].on = Some(u32::MAX - 1);
        data.mobs[1].leash = Some(TieData::Mob(u32::MAX - 1));
        data.mobs[2].on = Some(1);
        data.mobs[2].leash = Some(TieData::Mob(1));
        let mut cave = Mobs::new(2);
        cave.share_ids(&source);
        let ids = data.restore_mobs(&mut cave);
        assert_eq!(ids, [u32::MAX, 4, 5]);
        assert_eq!((cave.list[0].on, cave.list[0].leash), (0, None));
        assert_eq!((cave.list[1].on, cave.list[1].leash), (4, Some(Tie::Mob(4))));
    }

    #[test]
    fn seeds_like_java() {
        assert_eq!(seed_of("12345"), 12345);
        assert_eq!(seed_of("-1"), -1);
        assert_eq!(seed_of("hello"), 99162322);
    }

    #[test]
    fn damaged_file_uses_backup() {
        let dir = std::env::temp_dir().join(format!("mcsv-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("r.0.0.bin");
        write(&p, &encode(&sample())).unwrap();
        write(&p, &encode(&sample()[..1])).unwrap(); // 第二次写：第一次的变成备份
        let mut b = fs::read(&p).unwrap();
        assert_eq!(read(&p, decode).unwrap().unwrap().len(), 1);
        // 写坏一个字节 → 用备份（2 列），坏文件改名留着
        b[30] ^= 0xff;
        fs::write(&p, &b).unwrap();
        assert_eq!(read(&p, decode).unwrap().unwrap().len(), 2);
        assert!(suffix(&p, ".damaged").exists());
        // 正式文件不在（改名中途断电）→ 用备份
        assert_eq!(read(&p, decode).unwrap().unwrap().len(), 2);
        // 两个都坏 → 报错而不是当成新世界
        fs::write(&p, &b).unwrap();
        fs::write(suffix(&p, ".bak"), &b[..10]).unwrap();
        assert!(read(&p, decode).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 比游戏新的 `world.json` 改了别的字段的结构（`seed` 成了字符串），旁边有能读的旧备份：照样按"更新版本"拒绝，报错里有版本号，
    /// 不改用备份、不把新文件改名（统一审查第 1 轮 C2）。
    #[test]
    fn newer_world_with_changed_fields_rejected() {
        use testkit::*;
        let root = temp_root("newer-fields");
        write(&root, "w", &HashMap::new(), world(&Inventory::default(), LevelData::default())).unwrap();
        let p = root.join("w").join("world.json");
        let old = fs::read(&p).unwrap();
        fs::write(suffix(&p, ".bak"), &old).unwrap();
        let mut j: serde_json::Value = serde_json::from_slice(&old).unwrap();
        j["version"] = (VERSION + 1).into();
        j["seed"] = "这是新版的写法".into();
        let newer = serde_json::to_vec(&j).unwrap();
        fs::write(&p, &newer).unwrap();
        let e = read(&p, parse_world).err().expect("应拒绝");
        assert!(e.contains(&(VERSION + 1).to_string()), "{e}");
        assert_eq!(fs::read(&p).unwrap(), newer, "新文件不该被动");
        assert!(!suffix(&p, ".damaged").exists(), "不该改名成 .damaged");
        // 世界列表也一样：不改读旧备份当正常世界显示，标成读不了，原因写更新版本（统一审查第 2 轮 C8）
        let l = list(&root);
        assert_eq!(l.len(), 1);
        let why = l[0].broken.as_deref().expect("列表里应标成读不了");
        assert!(why.contains(&(VERSION + 1).to_string()), "{why}");
        fs::remove_dir_all(&root).unwrap();
    }

    /// 存到一半断电（`level.json` 是第 2 次的、`world.json` 还是第 1 次的）：用备份；接着存第 3 次又断在同一处，对得上的那份
    /// 备份还在，没有被第 2 次的顶掉。
    #[test]
    fn half_saved_level_keeps_matching_backup() {
        use testkit::*;
        let root = temp_root("half-saved");
        let at = |n: i32| LevelData { frames: vec![([n, 0, 0], 0, false, None, 0)], ..Default::default() };
        let save = |n: i32| write(&root, "w", &HashMap::new(), world(&Inventory::default(), at(n))).unwrap();
        let read = || open(&root, "w").unwrap().world.unwrap();
        save(1);
        let (p, level) = (root.join("w/world.json"), overworld_dir(&root, "w").join("level.json"));
        let first = fs::read(&p).unwrap();
        let cut = || {
            fs::write(&p, &first).unwrap();
            let _ = fs::remove_file(suffix(&p, ".bak"));
        };
        save(2);
        cut();
        let w = read();
        assert_eq!((w.saved, w.overworld.saved, w.overworld.torn, &w.overworld.level.frames), (1, 1, false, &at(1).frames));
        assert!(!level.exists() && suffix(&level, ".unfinished").exists(), "没存完的那份挪开了");
        save(3);
        cut();
        let w = read();
        assert_eq!((w.overworld.torn, &w.overworld.level.frames), (false, &at(1).frames), "备份没有被没存完的顶掉");
        // 备份也没有了：照用正式文件，标成对不上
        save(4);
        cut();
        fs::remove_file(suffix(&level, ".bak")).unwrap();
        let w = read();
        assert_eq!((w.overworld.torn, &w.overworld.level.frames), (true, &at(4).frames));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn exhausted_generation_and_out_of_bounds_tickets() {
        use testkit::*;
        let root = temp_root("level-invalid");
        let mut w = world(&Inventory::default(), LevelData::default());
        w.overworld.forceloads = vec![(i32::MAX, 0), (-1_875_000, 1_874_999), (0, i32::MIN)];
        write(&root, "w", &HashMap::new(), w).unwrap();
        let got = open(&root, "w").unwrap().world.unwrap();
        assert_eq!(got.overworld.forceloads, [(-1_875_000, 1_874_999)]);
        let p = root.join("w/world.json");
        let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        data["saved"] = serde_json::json!(u64::MAX - 1);
        fs::write(&p, data.to_string()).unwrap();
        let mut last = open(&root, "w").unwrap();
        assert!(!last.save.can_save());
        drop(last);
        data["saved"] = serde_json::json!(u64::MAX);
        fs::write(&p, data.to_string()).unwrap();
        assert!(open(&root, "w").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    /// 主世界的 `level.json` 不见了：照样打得开，日志里有警告。
    #[test]
    fn missing_level_json_warns() {
        use testkit::*;
        let root = temp_root("level-gone");
        write(&root, "w", &HashMap::new(), world(&Inventory::default(), LevelData { frames: vec![([1, 0, 0], 0, false, None, 0)], ..Default::default() })).unwrap();
        let log = world::log::Capture::start();
        assert_eq!(open(&root, "w").unwrap().world.unwrap().overworld.level.frames.len(), 1);
        assert!(!log.has("level.json"), "前提：在的时候没有警告");
        fs::remove_file(overworld_dir(&root, "w").join("level.json")).unwrap();
        assert!(open(&root, "w").unwrap().world.unwrap().overworld.level.frames.is_empty());
        assert!(log.has("level.json"), "{:?}", log.lines());
        fs::remove_dir_all(&root).unwrap();
    }

    /// `level.json` 没写成时不写 `world.json`：盘上还是上一次的一对。
    #[test]
    fn world_json_waits_for_level_json() {
        use testkit::*;
        let root = temp_root("level-first");
        write(&root, "w", &HashMap::new(), world(&Inventory::default(), LevelData::default())).unwrap();
        let p = root.join("w/world.json");
        let before = fs::read(&p).unwrap();
        // 临时文件的名字被一个目录占着，写不了
        let block = suffix(&overworld_dir(&root, "w").join("level.json"), ".tmp");
        fs::create_dir(&block).unwrap();
        assert!(write(&root, "w", &HashMap::new(), world(&Inventory::default(), LevelData::default())).is_err());
        assert_eq!(fs::read(&p).unwrap(), before);
        fs::remove_dir(&block).unwrap();
        write(&root, "w", &HashMap::new(), world(&Inventory::default(), LevelData::default())).unwrap();
        let w = open(&root, "w").unwrap().world.unwrap();
        assert_eq!((w.saved, w.overworld.saved), (2, 2));
        fs::remove_dir_all(&root).unwrap();
    }
}
