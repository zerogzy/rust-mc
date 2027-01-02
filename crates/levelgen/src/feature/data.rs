//! 读地物用到的数据：地物、放置配置、方块状态提供器、群系的地物清单、标签、结构模板。
//! 官方 jar 和调用方给的一批文件走同一条路，不限命名空间。

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::blocks::{BlockId, State};
use super::json::{Node, full_name};
use super::kinds::{self, Feature};
use super::placement::{PlacedFeature, PlacementModifier};
use super::state_provider::StateProvider;
use super::template::Template;
use super::{ConfiguredFeature, blocks};
use crate::biome::Biome;
use crate::{BiomeKey, Error};

/// 一组方块，记得原来的先后（随机挑一个时要按它）。
#[derive(Clone, Debug, Default)]
pub struct BlockSet {
    pub(crate) list: Vec<BlockId>,
    bits: Vec<u64>,
}

impl BlockSet {
    pub(crate) fn new(blocks: impl IntoIterator<Item = BlockId>) -> Self {
        let mut set = Self { list: Vec::new(), bits: vec![0; blocks::BlockId::count().div_ceil(64)] };
        for b in blocks {
            let (word, bit) = (b.index() / 64, 1 << (b.index() % 64));
            if set.bits[word] & bit == 0 {
                set.bits[word] |= bit;
                set.list.push(b);
            }
        }
        set
    }

    #[inline]
    pub fn has(&self, state: State) -> bool {
        let i = state.block().index();
        self.bits.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
    }
}

/// 算法和方块规则里写死用到的方块标签；数据里没有的当成空的。
macro_rules! known_tags {
    ($($name:ident)*) => {
        #[derive(Default)]
        pub(crate) struct KnownTags { $(pub $name: Arc<BlockSet>),* }
        impl KnownTags {
            fn load(data: &FeatureData) -> Result<Self, Error> {
                Ok(Self { $($name: data.known_tag(concat!("minecraft:", stringify!($name)))?),* })
            }
        }
    };
}

known_tags! {
    supports_vegetation supports_dry_vegetation supports_azalea support_override_cactus_flower supports_lily_pad
    beneath_bamboo_podzol_replaceable overrides_mushroom_light_requirement cannot_support_seagrass supports_hanging_mangrove_propagule supports_mangrove_propagule
    supports_sugar_cane supports_sugar_cane_adjacently supports_cactus supports_bamboo cannot_support_kelp cannot_support_snow_layer
    support_override_snow_layer supports_cocoa snow
    supports_small_dripleaf supports_big_dripleaf supports_wither_rose supports_crimson_roots supports_warped_roots supports_crimson_fungus
    supports_warped_fungus supports_nether_sprouts soul_fire_base_blocks
    fences wooden_fences shulker_boxes
    blocks_motion_in_heightmap blocks_motion_in_heightmap_no_leaves
    leaves logs replaceable_by_trees replaceable_by_mushrooms prevents_nearby_leaf_decay
    sculk_replaceable sculk_replaceable_world_gen sculk_growth_inhibitors fire
}

/// 群系里和装饰有关的数据。
pub(crate) struct BiomeInfo {
    pub climate: Biome,
    pub has_precipitation: bool,
    /// 每个装饰阶段的放置配置的名字。
    pub features: Vec<Vec<String>>,
    /// 清单里的放置配置的"值"的编号，见 [`FeatureData::value_id`]。
    values: HashSet<u32>,
}

#[derive(Default)]
struct Cache {
    features: HashMap<String, Arc<dyn Feature>>,
    placed: HashMap<String, Arc<PlacedFeature>>,
    providers: HashMap<String, Arc<StateProvider>>,
    undone: BTreeSet<(String, String)>,
}

struct TagEntry {
    name: String,
    tag: bool,
    required: bool,
}

/// 地物的全部数据。读进来以后不变，可以多线程共用。
pub struct FeatureData {
    /// 键是 `data/<命名空间>/worldgen/…json`。
    files: HashMap<String, Value>,
    /// 键是模板的 id。
    templates: HashMap<String, Vec<u8>>,
    /// 键是 `<文件夹>/<命名空间:名字>`，如 `block/minecraft:logs`。
    raw_tags: HashMap<String, Vec<TagEntry>>,
    pub(crate) tags: KnownTags,
    biomes: HashMap<BiomeKey, BiomeInfo>,
    /// 放置配置的名字 → 值的编号。
    values: HashMap<String, u32>,
    /// 每个状态算不算在各种高度图里，见 [`FeatureData::heightmap_bits`]。
    heightmap_bits: Vec<u8>,
    cache: Mutex<Cache>,
}

const WORLDGEN: [&str; 4] = ["feature/", "placed_feature/", "block_state_provider/", "biome/"];
const TAGS: [&str; 4] = ["block/", "fluid/", "worldgen/biome/", "worldgen/placed_feature/"];

/// `data/<命名空间>/<kind><路径><ext>` 拆成（文件夹，`命名空间:路径`）。
fn split<'a>(path: &'a str, root: &str, folders: &[&'a str], ext: &str) -> Option<(&'a str, String)> {
    let (space, rest) = path.strip_prefix("data/")?.split_once('/')?;
    let rest = rest.strip_prefix(root)?.strip_suffix(ext)?;
    let folder = *folders.iter().find(|f| rest.starts_with(**f))?;
    Some((folder, format!("{space}:{}", &rest[folder.len()..])))
}

fn is_wanted(path: &str) -> bool {
    split(path, "worldgen/", &WORLDGEN, ".json").is_some() || split(path, "tags/", &TAGS, ".json").is_some()
}

fn template_path(name: &str) -> String {
    let name = full_name(name);
    let (space, path) = name.split_once(':').unwrap();
    format!("data/{space}/structure/{path}.nbt")
}

/// 地物的 json 里点名的结构模板。
fn template_names(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            if let (Some(Value::String(kind)), Some(Value::Array(list))) = (fields.get("type"), fields.get("templates"))
                && full_name(kind) == "minecraft:template"
            {
                out.extend(list.iter().filter_map(|t| Some(full_name(t.get("data")?.get("id")?.as_str()?))));
            }
            fields.values().for_each(|v| template_names(v, out));
        }
        Value::Array(list) => list.iter().for_each(|v| template_names(v, out)),
        _ => {}
    }
}

impl FeatureData {
    /// 从官方 jar（或者同样结构的 zip）读。
    pub fn open(jar: &Path) -> Result<Self, Error> {
        let fail = |e: &dyn std::fmt::Display| Error(format!("读不了 {}：{e}", jar.display()));
        // 要一千多个小文件，先整个读进内存：一个个在磁盘上跳着读慢得多
        let jar_bytes = std::fs::read(jar).map_err(|e| fail(&e))?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(jar_bytes)).map_err(|e| fail(&e))?;
        let names: Vec<String> = zip.file_names().filter(|n| is_wanted(n)).map(str::to_owned).collect();
        let mut read = |name: &str| -> Result<Vec<u8>, Error> {
            let mut bytes = Vec::new();
            zip.by_name(name).map_err(|e| fail(&e))?.read_to_end(&mut bytes).map_err(|e| fail(&e))?;
            Ok(bytes)
        };
        if names.is_empty() {
            return Err(fail(&"里面没有地物数据"));
        }
        let mut files = Vec::new();
        let mut templates = Vec::new();
        for name in names {
            let bytes = read(&name)?;
            if name.contains("/worldgen/feature/") || name.contains("/worldgen/placed_feature/") {
                template_names(&serde_json::from_slice(&bytes).unwrap_or(Value::Null), &mut templates);
            }
            files.push((name, bytes));
        }
        templates.sort();
        templates.dedup();
        for name in templates {
            let path = template_path(&name);
            // 缺的留到用它的地物读的时候报错，那时说得出是哪个文件引用的
            if let Ok(bytes) = read(&path) {
                files.push((path, bytes));
            }
        }
        Self::from_files(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())))
    }

    /// 不经过 jar，直接给文件：（`data/<命名空间>/…` 的路径，内容）。先给的先读，同名的后来的盖掉先前的；
    /// 标签没写 `replace` 时接在后面，照数据包的规矩。用不到的文件不看。
    pub fn from_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Result<Self, Error> {
        let mut data = Self {
            files: HashMap::new(),
            templates: HashMap::new(),
            raw_tags: HashMap::new(),
            tags: KnownTags::default(),
            biomes: HashMap::new(),
            values: HashMap::new(),
            heightmap_bits: Vec::new(),
            cache: Mutex::default(),
        };
        for (path, bytes) in files {
            if let Some((_, name)) = split(path, "structure/", &[""], ".nbt") {
                data.templates.insert(name, bytes.to_vec());
            } else if is_wanted(path) {
                let value: Value = serde_json::from_slice(bytes).map_err(|e| Error(format!("{path} 不是有效的 json：{e}")))?;
                match split(path, "tags/", &TAGS, ".json") {
                    Some((folder, name)) => data.add_tag(Node { value: &value, path }, format!("{folder}{name}"))?,
                    None => drop(data.files.insert(path.to_owned(), value)),
                }
            }
        }
        data.tags = KnownTags::load(&data)?;
        data.load_biomes()?;
        let bits = |s: State| {
            let (blocks, no_leaves) = (data.tags.blocks_motion_in_heightmap.has(s), data.tags.blocks_motion_in_heightmap_no_leaves.has(s));
            !s.is_air() as u8 | (blocks as u8) << 1 | ((blocks || s.has_fluid()) as u8) << 2 | ((no_leaves || s.has_fluid()) as u8) << 3
        };
        data.heightmap_bits = State::all().map(bits).collect();
        Ok(data)
    }

    /// 位 0 不是空气（WORLD_SURFACE），1 挡路（OCEAN_FLOOR），2 挡路或有流体（MOTION_BLOCKING），3 同 2 但不算树叶。
    #[inline]
    pub(crate) fn heightmap_bits(&self, state: State) -> u8 {
        self.heightmap_bits[state.index()]
    }

    /// 挡不挡 `OCEAN_FLOOR` 高度图（标签 `#minecraft:blocks_motion_in_heightmap`）：树叶、原木、蘑菇方块都挡。
    #[inline]
    pub fn blocks_motion(&self, state: State) -> bool {
        self.heightmap_bits(state) & 2 != 0
    }

    fn add_tag(&mut self, node: Node, key: String) -> Result<(), Error> {
        let mut entries = Vec::new();
        for n in node.field("values")?.list()? {
            let (name, required) = match n.get("id") {
                Some(id) => (id.str()?, n.get("required").map_or(Ok(true), |r| r.bool())?),
                None => (n.str()?, true),
            };
            let (name, tag) = name.strip_prefix('#').map_or((name, false), |n| (n, true));
            entries.push(TagEntry { name: full_name(name), tag, required });
        }
        let list = self.raw_tags.entry(key).or_default();
        if node.get("replace").map_or(Ok(false), |r| r.bool())? {
            list.clear();
        }
        list.extend(entries);
        Ok(())
    }

    /// 标签展开成名字，嵌套的就地展开。`None` 是没有这个标签。
    fn tag_names(&self, folder: &str, name: &str) -> Result<Option<Vec<String>>, Error> {
        fn walk(data: &FeatureData, folder: &str, name: &str, open: &mut Vec<String>, out: &mut Vec<String>) -> Result<bool, Error> {
            let Some(entries) = data.raw_tags.get(&format!("{folder}{name}")) else { return Ok(false) };
            if open.iter().any(|n| n == name) {
                return Err(Error(format!("标签 {folder}{name} 绕着圈引用自己")));
            }
            open.push(name.to_owned());
            for e in entries {
                if !e.tag {
                    if !(folder == "block/" && !e.required && BlockId::by_name(&e.name).is_none()) {
                        out.push(e.name.clone());
                    }
                } else if !walk(data, folder, &e.name, open, out)? && e.required {
                    return Err(Error(format!("标签 {folder}{name} 引用的标签 {} 不存在", e.name)));
                }
            }
            open.pop();
            Ok(true)
        }
        let mut out = Vec::new();
        Ok(walk(self, folder, &full_name(name), &mut Vec::new(), &mut out)?.then_some(out))
    }

    /// 按名字取方块标签；没有是 `None`。
    pub fn block_tag(&self, name: &str) -> Result<Option<BlockSet>, Error> {
        let Some(names) = self.tag_names("block/", name)? else { return Ok(None) };
        let blocks = names.iter().map(|n| BlockId::by_name(n).ok_or_else(|| Error(format!("方块标签 {name} 里的 {n} 不是方块"))));
        Ok(Some(BlockSet::new(blocks.collect::<Result<Vec<_>, _>>()?)))
    }

    fn known_tag(&self, name: &str) -> Result<Arc<BlockSet>, Error> {
        Ok(Arc::new(self.block_tag(name)?.unwrap_or_default()))
    }

    fn load_biomes(&mut self) -> Result<(), Error> {
        // 名字不同、内容相同的放置配置，原版的 hasFeature 认为是同一个；json 里没有别的写法，比文本就行
        let mut texts: HashMap<String, u32> = HashMap::new();
        for (path, value) in &self.files {
            if let Some(("placed_feature/", name)) = split(path, "worldgen/", &WORLDGEN, ".json") {
                let next = texts.len() as u32;
                self.values.insert(name, *texts.entry(value.to_string()).or_insert(next));
            }
        }
        let mut biomes = HashMap::new();
        for (path, value) in &self.files {
            let Some(("biome/", name)) = split(path, "worldgen/", &WORLDGEN, ".json") else { continue };
            let node = Node { value, path };
            let frozen = match node.get("temperature_modifier").map(|n| n.str()).transpose()? {
                None | Some("none") => false,
                Some("frozen") => true,
                Some(other) => return Err(node.error(format!("不认识的 temperature_modifier {other}"))),
            };
            let features: Vec<Vec<String>> = match node.get("features") {
                Some(steps) => steps.list()?.map(|step| self.names(step, "worldgen/placed_feature/")).collect::<Result<_, _>>()?,
                None => Vec::new(),
            };
            let values = features.iter().flatten().filter_map(|n| self.values.get(n).copied()).collect();
            let climate = Biome { temperature: node.field("temperature")?.float()?, frozen };
            let has_precipitation = node.field("has_precipitation")?.bool()?;
            biomes.insert(BiomeKey::of(&name), BiomeInfo { climate, has_precipitation, features, values });
        }
        self.biomes = biomes;
        Ok(())
    }

    /// `HolderSet`：一个名字、一个 `#标签`，或者一串名字。
    fn names(&self, node: Node, folder: &str) -> Result<Vec<String>, Error> {
        match node.value {
            Value::String(s) => match s.strip_prefix('#') {
                Some(tag) => self.tag_names(folder, tag)?.ok_or_else(|| node.error(format!("引用的标签 {tag} 不存在"))),
                None => Ok(vec![full_name(s)]),
            },
            _ => node.list()?.map(|n| Ok(full_name(n.str()?))).collect(),
        }
    }

    pub(crate) fn biome(&self, key: BiomeKey) -> Option<&BiomeInfo> {
        self.biomes.get(&key)
    }

    /// 一个群系的地物清单：每个装饰阶段一串放置配置的名字。没有这个群系是 `None`。
    pub fn biome_features(&self, biome: BiomeKey) -> Option<&[Vec<String>]> {
        self.biome(biome).map(|b| b.features.as_slice())
    }

    /// `BiomeGenerationSettings.hasFeature`。
    pub(crate) fn biome_has(&self, biome: BiomeKey, value: u32) -> bool {
        self.biome(biome).is_some_and(|b| b.values.contains(&value))
    }

    /// 有哪些放置配置，按名字排。
    pub fn placed_names(&self) -> Vec<String> {
        self.file_names("placed_feature/")
    }

    /// 有哪些地物，按名字排。
    pub fn feature_names(&self) -> Vec<String> {
        self.file_names("feature/")
    }

    /// 地物 `name` 的 json。`minecraft:` 可以省。
    pub fn feature_json(&self, name: &str) -> Option<&Value> {
        let name = full_name(name);
        let (space, path) = name.split_once(':')?;
        self.files.get(&format!("data/{space}/worldgen/feature/{path}.json"))
    }

    fn file_names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> =
            self.files.keys().filter_map(|p| split(p, "worldgen/", &WORLDGEN, ".json").filter(|(f, _)| *f == folder)).map(|(_, n)| n).collect();
        names.sort();
        names
    }

    /// 解析到现在碰到的、这一版不做的地物，每个是（所在的文件，类型）。它们放的时候什么也不做。
    pub fn undone(&self) -> Vec<(String, String)> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).undone.iter().cloned().collect()
    }

    /// 按名字取一个地物。`minecraft:` 可以省。
    pub fn feature(&self, name: &str) -> Result<ConfiguredFeature, Error> {
        Loader::new(self).feature_by_name(&full_name(name), "").map(ConfiguredFeature)
    }

    /// 按名字取一个放置配置。
    pub fn placed_feature(&self, name: &str) -> Result<Arc<PlacedFeature>, Error> {
        Loader::new(self).placed_by_name(&full_name(name), "")
    }
}

/// 顺着引用读地物；`open` 是正在读的文件，用来发现绕圈的引用。
pub(crate) struct Loader<'a> {
    data: &'a FeatureData,
    open: RefCell<Vec<String>>,
}

impl<'a> Loader<'a> {
    pub fn new(data: &'a FeatureData) -> Self {
        Self { data, open: RefCell::default() }
    }

    /// 读一个被引用的文件，读过的直接用。
    fn reference<T: ?Sized>(
        &self,
        folder: &str,
        name: &str,
        from: &str,
        cache: fn(&mut Cache) -> &mut HashMap<String, Arc<T>>,
        parse: impl FnOnce(&Self, Node<'a>) -> Result<Arc<T>, Error>,
    ) -> Result<Arc<T>, Error> {
        let lock = || self.data.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = cache(&mut lock()).get(name) {
            return Ok(found.clone());
        }
        let (space, path) = name.split_once(':').unwrap();
        let path = format!("data/{space}/worldgen/{folder}{path}.json");
        let Some((path, value)) = self.data.files.get_key_value(&path) else {
            return Err(Error(if from.is_empty() { format!("没有 {path}") } else { format!("{from}：引用的 {name}（{path}）不存在") }));
        };
        if self.open.borrow().contains(path) {
            return Err(Error(format!("{path} 绕着圈引用自己")));
        }
        self.open.borrow_mut().push(path.clone());
        let parsed = parse(self, Node { value, path });
        self.open.borrow_mut().pop();
        let parsed = parsed?;
        cache(&mut lock()).insert(name.to_owned(), parsed.clone());
        Ok(parsed)
    }

    fn feature_by_name(&self, name: &str, from: &str) -> Result<Arc<dyn Feature>, Error> {
        self.reference("feature/", name, from, |c| &mut c.features, |l, n| kinds::parse(n, l))
    }

    pub fn note_undone(&self, node: Node) {
        let kind = node.value["type"].as_str().unwrap_or("").to_owned();
        self.data.cache.lock().unwrap_or_else(|e| e.into_inner()).undone.insert((node.path.to_owned(), kind));
    }

    /// 算法里写死用到的地物；数据里没有返回 `None`。
    pub fn known_feature(&self, name: &str, from: &str) -> Result<Option<Arc<dyn Feature>>, Error> {
        let (space, path) = name.split_once(':').unwrap();
        let exists = self.data.files.contains_key(&format!("data/{space}/worldgen/feature/{path}.json"));
        exists.then(|| self.feature_by_name(name, from)).transpose()
    }

    fn placed_by_name(&self, name: &str, from: &str) -> Result<Arc<PlacedFeature>, Error> {
        let value = self.data.values.get(name).copied();
        self.reference("placed_feature/", name, from, |c| &mut c.placed, |l, n| l.parse_placed(n, value))
    }

    fn parse_placed(&self, node: Node<'a>, value: Option<u32>) -> Result<Arc<PlacedFeature>, Error> {
        let feature = self.feature(node.field("feature")?)?;
        let placement = node.field("placement")?.list()?.map(|n| PlacementModifier::parse(n, self)).collect::<Result<_, _>>()?;
        Ok(Arc::new(PlacedFeature { feature, placement, value }))
    }

    /// 字符串是引用，对象是就地写的。
    pub fn feature(&self, node: Node<'a>) -> Result<Arc<dyn Feature>, Error> {
        match node.value {
            Value::String(name) => self.feature_by_name(&full_name(name), node.path),
            _ => kinds::parse(node, self),
        }
    }

    pub fn placed(&self, node: Node<'a>) -> Result<Arc<PlacedFeature>, Error> {
        match node.value {
            Value::String(name) => self.placed_by_name(&full_name(name), node.path),
            _ => self.parse_placed(node, None),
        }
    }

    /// 一组放置配置：`#标签`、一个，或者一串。
    pub fn placed_set(&self, node: Node<'a>) -> Result<Vec<Arc<PlacedFeature>>, Error> {
        match node.value {
            Value::String(_) => {
                let names = self.data.names(node, "worldgen/placed_feature/")?;
                names.iter().map(|n| self.placed_by_name(n, node.path)).collect()
            }
            Value::Array(_) => node.list()?.map(|n| self.placed(n)).collect(),
            _ => Ok(vec![self.placed(node)?]),
        }
    }

    /// 字符串是引用，对象带 `type` 是提供器，不带的是一个状态。
    pub fn provider(&self, node: Node<'a>) -> Result<Arc<StateProvider>, Error> {
        let Value::String(name) = node.value else { return StateProvider::parse(node, self).map(Arc::new) };
        let parse = |l: &Self, n: Node<'a>| StateProvider::parse(n, l).map(Arc::new);
        self.reference("block_state_provider/", &full_name(name), node.path, |c| &mut c.providers, parse)
    }

    /// 一组方块：`#标签`、一个，或者一串。
    pub fn block_set(&self, node: Node) -> Result<BlockSet, Error> {
        match node.value {
            Value::String(s) => match s.strip_prefix('#') {
                Some(tag) => self.block_tag(node, tag),
                None => Ok(BlockSet::new([node.block()?])),
            },
            _ => Ok(BlockSet::new(node.list()?.map(|n| n.block()).collect::<Result<Vec<_>, _>>()?)),
        }
    }

    pub fn block_tag(&self, node: Node, tag: &str) -> Result<BlockSet, Error> {
        self.data.block_tag(tag)?.ok_or_else(|| node.error(format!("引用的方块标签 {tag} 不存在")))
    }

    pub fn fluid_set(&self, node: Node) -> Result<Vec<String>, Error> {
        self.data.names(node, "fluid/")
    }

    pub fn biome_set(&self, node: Node) -> Result<Vec<BiomeKey>, Error> {
        Ok(self.data.names(node, "worldgen/biome/")?.iter().map(|n| BiomeKey::of(n)).collect())
    }

    pub fn template(&self, node: Node) -> Result<Template, Error> {
        let name = full_name(node.str()?);
        let bytes = self.data.templates.get(&name).ok_or_else(|| node.error(format!("引用的结构模板 {} 不存在", template_path(&name))))?;
        Template::read(bytes).map_err(|e| node.error(format!("结构模板 {name} 读不了：{e}")))
    }
}
