//! 从数据包读出模板池、处理器列表、结构、结构集、标签（原版的 `RegistryDataLoader`、`TagLoader`、`StructureTemplateManager`）。
//!
//! 原版一个文件坏了整个世界打不开；这里写一条警告、跳过它和引用它的（design.md D7）。

use crate::block::{BlockId, BlockTable};
use crate::coded::{CodedStructure, StructureKind};
use crate::geom::{BlockPos, Direction};
use crate::json::*;
use crate::pack::Pack;
use crate::placement::StructureSet;
use crate::pool::{StructurePoolElement, StructureTemplatePool};
use crate::processor::{StructureProcessor, StructureProcessorList, known};
use crate::structure::JigsawStructure;
use crate::template::{JigsawBlockInfo, StructureTemplate};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// 1.16 正式版。更老的方块改名太多，不做（design.md D4）。
const OLDEST_VERSION: i32 = 2566;

/// 模板的编号，拼接时不用按名字查。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) struct TemplateId(u32);

struct TemplateSlot {
    id: String,
    /// 哪个包的哪个文件；模板池引用了但没有文件的是 `None`。
    file: Option<(usize, String)>,
    loaded: OnceLock<Option<StructureTemplate>>,
}

/// `SinglePoolElement.getSettings` 固定加的几个处理器。
pub(crate) struct BuiltinProcessors {
    pub ignore_structure_block: StructureProcessor,
    pub ignore_structure_and_air: StructureProcessor,
    pub jigsaw_replacement: StructureProcessor,
    /// 贴地投影。
    pub gravity: StructureProcessor,
}

pub struct StructureData {
    blocks: BlockTable,
    packs: Vec<Pack>,
    templates: Vec<TemplateSlot>,
    template_index: HashMap<String, TemplateId>,
    empty_template: StructureTemplate,
    processor_lists: BTreeMap<String, Arc<StructureProcessorList>>,
    pub(crate) pools: Vec<StructureTemplatePool>,
    pub(crate) pool_index: BTreeMap<String, usize>,
    structures: BTreeMap<String, JigsawStructure>,
    coded: BTreeMap<String, CodedStructure>,
    structure_sets: BTreeMap<String, StructureSet>,
    /// 全部结构的 id（含类型不是 `minecraft:jigsaw` 的）和它来自 `packs` 的第几个，照原版注册表的次序（[`registry_order`]）。
    structure_order: Vec<(String, usize)>,
    /// 结构 → (生成阶段, 在这个阶段的全部结构里是第几个)，[`StructureData::placement_index`] 用。
    placement_index: HashMap<String, (u8, u32)>,
    /// 结构集，同上。
    set_order: Vec<(String, usize)>,
    /// 结构标签展开以后的内容，次序照文件。
    structure_tags: HashMap<String, Vec<Arc<str>>>,
    pub(crate) builtin: BuiltinProcessors,
    feature_jigsaw: JigsawBlockInfo,
    warnings: Mutex<Vec<String>>,
}

/// 标签展开以后的内容。
#[derive(Default)]
pub(crate) struct Tags {
    blocks: HashMap<String, Arc<HashSet<BlockId>>>,
    biomes: HashMap<String, Vec<Arc<str>>>,
}

impl Tags {
    pub fn block_tag(&self, id: &str) -> Option<Arc<HashSet<BlockId>>> {
        self.blocks.get(id).cloned()
    }
    /// `#标签`、一个方块、或方块的列表。
    pub fn block_set(&self, v: &Value, blocks: &BlockTable) -> R<Arc<HashSet<BlockId>>> {
        if let Some(tag) = v.as_str().and_then(|s| s.strip_prefix('#')) {
            let tag = id(&Value::from(tag))?;
            return self.block_tag(&tag).ok_or_else(|| format!("没有方块标签 {tag}"));
        }
        one_or_many(v).iter().map(|b| known(blocks, &id(b)?)).collect::<R<HashSet<_>>>().map(Arc::new)
    }
    pub fn biome_set(&self, v: &Value) -> R<HashSet<Arc<str>>> {
        if let Some(tag) = v.as_str().and_then(|s| s.strip_prefix('#')) {
            let tag = id(&Value::from(tag))?;
            return Ok(self.biomes.get(&tag).ok_or_else(|| format!("没有群系标签 {tag}"))?.iter().cloned().collect());
        }
        one_or_many(v).iter().map(|b| Ok(id(b)?.into())).collect()
    }
}

fn one_or_many(v: &Value) -> &[Value] {
    v.as_array().map_or(std::slice::from_ref(v), |a| a)
}

/// 读到一半的状态。
pub(crate) struct Loader {
    pub blocks: BlockTable,
    pub tags: Tags,
    templates: Vec<TemplateSlot>,
    template_index: HashMap<String, TemplateId>,
    processor_lists: BTreeMap<String, Arc<StructureProcessorList>>,
    pools: Vec<ParsedPool>,
    warnings: Vec<String>,
}

struct ParsedPool {
    elements: Vec<(Arc<StructurePoolElement>, u32)>,
    fallback: PoolRef,
}

/// 引用一个池：名字，或者就地写的（已经放进 `Loader::pools` 的第几个）。
#[derive(Clone, Debug)]
pub(crate) enum PoolRef {
    Name(String),
    Inline(usize),
}

impl Loader {
    pub fn template_id(&mut self, id: &str) -> TemplateId {
        if let Some(t) = self.template_index.get(id) {
            return *t;
        }
        self.add_template(id.to_string(), None)
    }
    fn add_template(&mut self, id: String, file: Option<(usize, String)>) -> TemplateId {
        let t = TemplateId(self.templates.len() as u32);
        self.template_index.insert(id.clone(), t);
        self.templates.push(TemplateSlot { id, file, loaded: OnceLock::new() });
        t
    }
    /// 处理器列表：名字或者就地写的。
    pub fn processors(&mut self, v: &Value) -> R<Arc<StructureProcessorList>> {
        if v.is_string() {
            let name = id(v)?;
            return self.processor_lists.get(&name).cloned().ok_or_else(|| format!("没有处理器列表 {name}"));
        }
        StructureProcessor::parse_list(v, &self.blocks, &self.tags).map(Arc::new)
    }
    pub fn pool_ref(&mut self, v: &Value) -> R<PoolRef> {
        if v.is_string() {
            return Ok(PoolRef::Name(id(v)?));
        }
        let pool = self.parse_pool(v)?;
        self.pools.push(pool);
        Ok(PoolRef::Inline(self.pools.len() - 1))
    }
    fn parse_pool(&mut self, v: &Value) -> R<ParsedPool> {
        let mut elements = Vec::new();
        for e in list(v, "elements")? {
            let weight = int_in(e, "weight", 1, 150)? as u32;
            elements.push((Arc::new(StructurePoolElement::parse(field(e, "element")?, self)?), weight));
        }
        Ok(ParsedPool { elements, fallback: self.pool_ref(field(v, "fallback")?)? })
    }
}

impl StructureData {
    /// 按次序加载，后面的包盖掉前面的。
    pub fn load(blocks: BlockTable, packs: Vec<Pack>) -> StructureData {
        let mut l = Loader {
            blocks,
            tags: Tags::default(),
            templates: Vec::new(),
            template_index: HashMap::new(),
            processor_lists: BTreeMap::new(),
            pools: Vec::new(),
            warnings: Vec::new(),
        };
        let block_tags = load_tags(&packs, "tags/block", &mut l.warnings, |id| l.blocks.block(id).is_some());
        let to_ids = |names: Vec<String>| Arc::new(names.iter().filter_map(|n| l.blocks.block(n)).collect::<HashSet<_>>());
        l.tags.blocks = block_tags.into_iter().map(|(k, v)| (k, to_ids(v))).collect();
        // 群系是谁登记的这里不知道，不查有没有
        let biome_tags = load_tags(&packs, "tags/worldgen/biome", &mut l.warnings, |_| true);
        l.tags.biomes = biome_tags.into_iter().map(|(k, v)| (k, v.into_iter().map(Arc::from).collect())).collect();

        for (id, (pack, file)) in latest(&packs, "structure", "nbt") {
            l.add_template(id, Some((pack, file.to_string())));
        }
        for (id, at, v, _) in json_files(&packs, "worldgen/processor_list", &mut l.warnings) {
            match StructureProcessor::parse_list(&v, &l.blocks, &l.tags) {
                Ok(p) => drop(l.processor_lists.insert(id, Arc::new(p))),
                Err(e) => l.warnings.push(format!("处理器列表 {id} 读不了，跳过（{at}）：{e}")),
            }
        }
        let (pools, pool_index) = load_pools(&packs, &mut l);

        // 结构里就地写的模板池要接在后面，所以结构先读成引用，最后统一定下来
        let mut parsed = Vec::new();
        // 留下来的结构（两种都算）来自第几个包
        let mut structure_order: Vec<(String, usize)> = Vec::new();
        let mut coded = BTreeMap::new();
        // 还不认识的结构 → 生成阶段
        let mut other_kinds: HashMap<String, u8> = HashMap::new();
        for (id, at, v, pack) in json_files(&packs, "worldgen/structure", &mut l.warnings) {
            if kind(&v, "type").is_ok_and(|k| k != "jigsaw") {
                match CodedStructure::parse(&id, &v, &l) {
                    Ok(None) => {}
                    Ok(Some(s)) => {
                        structure_order.push((id.clone(), pack));
                        coded.insert(id, s);
                        continue;
                    }
                    Err(e) => {
                        l.warnings.push(format!("结构 {id} 读不了，跳过（{at}）：{e}"));
                        continue;
                    }
                }
                // 只记它在哪个阶段（写错的原版整个读不进来，这里当第一个阶段）
                let step = v.get("step").and_then(Value::as_str).and_then(|s| crate::GENERATION_STEPS.iter().position(|g| *g == s)).unwrap_or(0);
                structure_order.push((id.clone(), pack));
                other_kinds.insert(id, step as u8);
                continue;
            }
            match JigsawStructure::parse(&v, &mut l) {
                Ok(s) => parsed.push((id, at, s, pack)),
                Err(e) => l.warnings.push(format!("结构 {id} 读不了，跳过（{at}）：{e}")),
            }
        }
        let mut pools = pools;
        // 结构里就地写的池，后备也可能是就地写的，都在 l.pools 里接着编号
        let inline = std::mem::take(&mut l.pools);
        let base = pools.len();
        let resolve = |r: &PoolRef| match r {
            PoolRef::Name(n) => pool_index.get(n).copied(),
            PoolRef::Inline(i) => Some(base + i),
        };
        let mut inline_ok = vec![true; inline.len()];
        for (i, p) in inline.into_iter().enumerate() {
            let fallback = resolve(&p.fallback).filter(|f| *f < base || inline_ok[*f - base]);
            inline_ok[i] = fallback.is_some();
            pools.push(StructureTemplatePool::new(p.elements, fallback.unwrap_or(base + i)));
        }
        let mut structures = BTreeMap::new();
        for (id, at, (mut s, start), pack) in parsed {
            match resolve(&start).filter(|f| *f < base || inline_ok[*f - base]) {
                Some(p) => {
                    s.id = id.as_str().into();
                    s.start_pool = p;
                    s.start_pool_name = if let PoolRef::Name(n) = start { Some(n) } else { None };
                    structure_order.push((id.clone(), pack));
                    structures.insert(id, s);
                }
                None => l.warnings.push(format!("结构 {id} 的 start_pool 用不了，跳过（{at}）：没有模板池 {start:?}")),
            }
        }
        structure_order.sort_by(|a, b| registry_order(&a.0, &b.0));
        let mut counts = [0u32; crate::GENERATION_STEPS.len()];
        let mut placement_index = HashMap::new();
        for (id, _) in &structure_order {
            let step = structures.get(id).map(|s: &JigsawStructure| s.step).or_else(|| coded.get(id).map(|s| s.step)).unwrap_or_else(|| other_kinds[id]);
            placement_index.insert(id.clone(), (step, counts[step as usize]));
            counts[step as usize] += 1;
        }
        let known_structure = |id: &str| placement_index.contains_key(id);
        let structure_tags = load_tags(&packs, "tags/worldgen/structure", &mut l.warnings, known_structure);
        let structure_tags = structure_tags.into_iter().map(|(k, v)| (k, v.into_iter().map(Arc::from).collect())).collect();
        let (structure_sets, mut set_order) = load_sets(&packs, &mut l, known_structure);
        set_order.sort_by(|a, b| registry_order(&a.0, &b.0));

        let ids = |names: &[&str]| StructureProcessor::BlockIgnore(names.iter().filter_map(|n| l.blocks.block(n)).collect());
        let builtin = BuiltinProcessors {
            ignore_structure_block: ids(&["minecraft:structure_block"]),
            ignore_structure_and_air: ids(&["minecraft:air", "minecraft:structure_block"]),
            jigsaw_replacement: StructureProcessor::jigsaw_replacement(&l.blocks).unwrap_or(StructureProcessor::Nop),
            gravity: StructureProcessor::Gravity { heightmap: crate::Heightmap::WorldSurfaceWg, offset: -1 },
        };
        let empty: Arc<str> = "minecraft:empty".into();
        StructureData {
            blocks: l.blocks,
            packs,
            templates: l.templates,
            template_index: l.template_index,
            empty_template: StructureTemplate::default(),
            processor_lists: l.processor_lists,
            pools,
            pool_index,
            structures,
            coded,
            structure_sets,
            structure_order,
            placement_index,
            set_order,
            structure_tags,
            builtin,
            feature_jigsaw: JigsawBlockInfo {
                pos: BlockPos::ZERO,
                front: Direction::Down,
                top: Direction::South,
                rollable: true,
                name: None,
                target: empty.clone(),
                pool: empty,
                placement_priority: 0,
                selection_priority: 0,
            },
            warnings: Mutex::new(l.warnings),
        }
    }

    pub fn blocks(&self) -> &BlockTable {
        &self.blocks
    }
    /// 到现在为止的全部警告；模板用到时才读，读不了的那时才加进来。
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn template_ids(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.templates.iter().filter(|t| t.file.is_some()).map(|t| t.id.as_str()).collect();
        v.sort();
        v
    }
    pub fn template(&self, id: &str) -> Option<&StructureTemplate> {
        self.load_template(*self.template_index.get(id)?)
    }
    /// 没有文件、读不了的当 0 大小的空模板（`getOrCreate`）。
    pub(crate) fn template_at(&self, t: TemplateId) -> &StructureTemplate {
        self.load_template(t).unwrap_or(&self.empty_template)
    }
    fn load_template(&self, t: TemplateId) -> Option<&StructureTemplate> {
        let slot = &self.templates[t.0 as usize];
        let load = || {
            let (pack, file) = slot.file.as_ref()?;
            let pack = &self.packs[*pack];
            let warn = |text: String| self.warnings.lock().unwrap_or_else(|e| e.into_inner()).push(text);
            match pack.read(file).and_then(|bytes| StructureTemplate::read(&self.blocks, &bytes)) {
                Ok(t) => {
                    if t.data_version < OLDEST_VERSION {
                        warn(format!("结构模板 {} 是 1.16 以前的（DataVersion {}），改过名的方块会变成空气（{}）", slot.id, t.data_version, pack.describe(file)));
                    }
                    Some(t)
                }
                Err(e) => {
                    warn(format!("结构模板 {} 读不了，当空的（{}）：{e}", slot.id, pack.describe(file)));
                    None
                }
            }
        };
        slot.loaded.get_or_init(load).as_ref()
    }
    pub(crate) fn feature_jigsaw(&self) -> &JigsawBlockInfo {
        &self.feature_jigsaw
    }
    pub fn processor_list(&self, id: &str) -> Option<&StructureProcessorList> {
        self.processor_lists.get(id).map(|p| &**p)
    }
    pub fn processor_list_ids(&self) -> Vec<&str> {
        self.processor_lists.keys().map(String::as_str).collect()
    }
    pub fn pool(&self, id: &str) -> Option<&StructureTemplatePool> {
        self.pool_index.get(id).map(|i| &self.pools[*i])
    }
    pub fn pool_ids(&self) -> Vec<&str> {
        self.pool_index.keys().map(String::as_str).collect()
    }
    pub fn structure(&self, id: &str) -> Option<&JigsawStructure> {
        self.structures.get(id)
    }
    /// 生成得了的结构：拼图式的，和写死在代码里、认识种类的。
    pub fn kind(&self, id: &str) -> Option<StructureKind<'_>> {
        self.structures.get(id).map(StructureKind::Jigsaw).or_else(|| self.coded.get(id).map(StructureKind::Coded))
    }
    /// 命令放搁浅的船要先抽下沉量。按结构配置判断，数据包可以另取名字。
    pub fn is_beached_ship(&self, id: &str) -> bool {
        matches!(self.kind(id), Some(StructureKind::Coded(s)) if matches!(s.kind, crate::CodedKind::Shipwreck { beached: true }))
    }
    /// 拼图式结构的 id，照原版注册表的次序（[`registry_order`]）。
    pub fn structure_ids(&self) -> Vec<&str> {
        self.structure_order.iter().map(|(id, _)| id.as_str()).filter(|id| self.structures.contains_key(*id)).collect()
    }
    /// 全部结构的 id，类型不是 `minecraft:jigsaw` 的（[`StructureData::structure`] 查不到）也在里面，照原版注册表的次序。
    /// 原版按结构在注册表里是第几个给放置时的随机数设种子（`ChunkGenerator.applyBiomeDecoration`），所以不能少。
    pub fn all_structure_ids(&self) -> Vec<&str> {
        self.structure_order.iter().map(|(id, _)| id.as_str()).collect()
    }
    /// 放这个结构时随机数的种子用的两个数：(生成阶段, 在这个阶段的全部结构里是第几个)。数的时候类型不是
    /// `minecraft:jigsaw` 的、没启用的都算（`ChunkGenerator.applyBiomeDecoration` 的 `stepIndex`、`index`）。
    pub fn placement_index(&self, id: &str) -> Option<(u8, u32)> {
        self.placement_index.get(id).copied()
    }
    /// 这个结构生效的那份定义来自 [`StructureData::load`] 的 `packs` 的第几个（后面的包盖前面的）。两种结构都能查。
    pub fn structure_source(&self, id: &str) -> Option<usize> {
        self.structure_order.iter().find(|(s, _)| s == id).map(|(_, pack)| *pack)
    }
    /// 结构标签（`data/<命名空间>/tags/worldgen/structure/`）展开以后的结构 id，次序照文件、去掉重复的；没有这个标签时 `None`。
    /// 里面可能有类型不是 `minecraft:jigsaw` 的结构。
    pub fn structure_tag(&self, id: &str) -> Option<&[Arc<str>]> {
        self.structure_tags.get(id).map(|v| &v[..])
    }
    pub fn structure_tag_ids(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.structure_tags.keys().map(String::as_str).collect();
        v.sort();
        v
    }
    pub fn structure_set(&self, id: &str) -> Option<&StructureSet> {
        self.structure_sets.get(id)
    }
    /// 结构集的 id，照原版注册表的次序（[`registry_order`]）；`ChunkGenerator.createStructures` 按这个次序逐个结构集试。
    pub fn structure_set_ids(&self) -> Vec<&str> {
        self.set_order.iter().map(|(id, _)| id.as_str()).collect()
    }
    /// 这个结构集生效的那份定义来自 `packs` 的第几个。
    pub fn structure_set_source(&self, id: &str) -> Option<usize> {
        self.set_order.iter().find(|(s, _)| s == id).map(|(_, pack)| *pack)
    }
    /// 哪些结构集的条目里有这个结构，照注册表的次序（`ChunkGeneratorStructureState.getPlacementsForStructure`）。
    /// 原版只算"结构的群系里有这个世界可能出现的群系"的条目，这里不知道世界有哪些群系，不筛。
    pub fn sets_placing(&self, structure: &str) -> Vec<&str> {
        let has = |set: &&str| self.structure_sets[*set].structures.iter().any(|(s, _)| &**s == structure);
        self.structure_set_ids().into_iter().filter(has).collect()
    }
}

/// 原版注册表里数据包条目的次序：`ResourceManagerRegistryLoadTask.load` 把读到的条目按文件的 `Identifier` 排序再登记，
/// `Identifier.compareTo` 先比路径、再比命名空间。比的是文件名，路径带着 `.json`（目录前缀都一样，不影响），
/// 所以 `a-b` 排在 `a` 前面（`-` 比 `.` 小），和直接比 id 不一样。
pub fn registry_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn split(id: &str) -> (&str, &str) {
        id.split_once(':').unwrap_or(("minecraft", id))
    }
    let ((a_namespace, a_path), (b_namespace, b_path)) = (split(a), split(b));
    let file = |path: &str| path.bytes().chain(*b".json").collect::<Vec<u8>>();
    file(a_path).cmp(&file(b_path)).then_with(|| a_namespace.cmp(b_namespace))
}

/// 每个 id 最后一个包里的文件。
fn latest<'a>(packs: &'a [Pack], kind: &str, ext: &str) -> BTreeMap<String, (usize, &'a str)> {
    let mut out = BTreeMap::new();
    for (i, pack) in packs.iter().enumerate() {
        out.extend(pack.list(kind, ext).into_iter().map(|(id, file)| (id, (i, file))));
    }
    out
}

/// 读一类 json：(id, 文件位置, 内容, 来自第几个包)。读不了的写警告跳过。
fn json_files(packs: &[Pack], kind: &str, warnings: &mut Vec<String>) -> Vec<(String, String, Value, usize)> {
    let mut out = Vec::new();
    for (id, (pack, file)) in latest(packs, kind, "json") {
        let at = packs[pack].describe(file);
        match read_json(&packs[pack], file) {
            Ok(v) => out.push((id, at, v, pack)),
            Err(e) => warnings.push(format!("{at} 读不了，跳过：{e}")),
        }
    }
    out
}

fn read_json(pack: &Pack, file: &str) -> R<Value> {
    serde_json::from_slice(&pack.read(file)?).map_err(|e| e.to_string())
}

struct TagEntry {
    id: String,
    tag: bool,
    required: bool,
    at: String,
}

fn load_tags(packs: &[Pack], kind: &str, warnings: &mut Vec<String>, exists: impl Fn(&str) -> bool) -> BTreeMap<String, Vec<String>> {
    let mut entries: BTreeMap<String, Vec<TagEntry>> = BTreeMap::new();
    for pack in packs {
        for (name, file) in pack.list(kind, "json") {
            let at = pack.describe(file);
            let parse = || -> R<(bool, Vec<TagEntry>)> {
                let v = read_json(pack, file)?;
                let one = |e: &Value| {
                    let text = text(if e.is_object() { field(e, "id")? } else { e })?;
                    let required = opt(e, "required").and_then(Value::as_bool).unwrap_or(true);
                    Ok(TagEntry { id: id(&Value::from(text.trim_start_matches('#')))?, tag: text.starts_with('#'), required, at: at.clone() })
                };
                Ok((opt(&v, "replace").and_then(Value::as_bool).unwrap_or(false), list(&v, "values")?.iter().map(one).collect::<R<_>>()?))
            };
            match parse() {
                Ok((replace, new)) => {
                    let all = entries.entry(name).or_default();
                    if replace {
                        all.clear();
                    }
                    all.extend(new);
                }
                Err(e) => warnings.push(format!("{at} 读不了，跳过：{e}")),
            }
        }
    }
    let mut done = BTreeMap::new();
    for name in entries.keys() {
        resolve_tag(name, &entries, &exists, &mut done, &mut BTreeSet::new(), warnings);
    }
    done
}

/// 展开一个标签。原版里少一个必需的条目整个标签就没了；这里只丢掉那一条，写警告（design.md D7）。
fn resolve_tag(
    name: &str,
    entries: &BTreeMap<String, Vec<TagEntry>>,
    exists: &impl Fn(&str) -> bool,
    done: &mut BTreeMap<String, Vec<String>>,
    open: &mut BTreeSet<String>,
    warnings: &mut Vec<String>,
) -> bool {
    if done.contains_key(name) {
        return true;
    }
    let Some(list) = entries.get(name) else { return false };
    // 绕了圈，或者套得太深
    if open.len() > 256 || !open.insert(name.to_string()) {
        return false;
    }
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for e in list {
        let ok = if e.tag { resolve_tag(&e.id, entries, exists, done, open, warnings) } else { exists(&e.id) };
        if !ok {
            if e.required {
                warnings.push(format!("标签 {name} 里的 {}{} 不存在，去掉这一条（{}）", if e.tag { "#" } else { "" }, e.id, e.at));
            }
            continue;
        }
        let items = if e.tag { done[&e.id].clone() } else { vec![e.id.clone()] };
        out.extend(items.into_iter().filter(|i| seen.insert(i.clone())));
    }
    open.remove(name);
    done.insert(name.to_string(), out);
    true
}

fn load_pools(packs: &[Pack], l: &mut Loader) -> (Vec<StructureTemplatePool>, BTreeMap<String, usize>) {
    let mut names: Vec<(String, String, usize)> = Vec::new();
    for (id, at, v, _) in json_files(packs, "worldgen/template_pool", &mut l.warnings) {
        match l.parse_pool(&v) {
            Ok(p) => {
                l.pools.push(p);
                names.push((id, at, l.pools.len() - 1));
            }
            Err(e) => l.warnings.push(format!("模板池 {id} 读不了，跳过（{at}）：{e}")),
        }
    }
    let parsed = std::mem::take(&mut l.pools);
    let mut index: BTreeMap<String, usize> = names.iter().map(|(id, _, i)| (id.clone(), *i)).collect();
    // 后备池没了的跟着去掉，去到不再变为止
    let mut bad = vec![false; parsed.len()];
    let target = |index: &BTreeMap<String, usize>, r: &PoolRef| match r {
        PoolRef::Name(n) => index.get(n).copied(),
        PoolRef::Inline(i) => Some(*i),
    };
    loop {
        let mut changed = false;
        for (i, p) in parsed.iter().enumerate() {
            if !bad[i] && target(&index, &p.fallback).is_none_or(|f| bad[f]) {
                (bad[i], changed) = (true, true);
            }
        }
        for (id, at, i) in &names {
            if bad[*i] && index.remove(id).is_some() {
                l.warnings.push(format!("模板池 {id} 的后备池 {:?} 用不了，跳过（{at}）", parsed[*i].fallback));
            }
        }
        if !changed {
            break;
        }
    }
    let pools = parsed.into_iter().enumerate().map(|(i, p)| StructureTemplatePool::new(p.elements, target(&index, &p.fallback).unwrap_or(i))).collect();
    (pools, index)
}

/// 结构集，和留下来的每个结构集来自第几个包（次序没排）。
fn load_sets(packs: &[Pack], l: &mut Loader, known_structure: impl Fn(&str) -> bool) -> (BTreeMap<String, StructureSet>, Vec<(String, usize)>) {
    let mut sets: BTreeMap<String, (StructureSet, String)> = BTreeMap::new();
    let mut sources: HashMap<String, usize> = HashMap::new();
    for (id, at, v, pack) in json_files(packs, "worldgen/structure_set", &mut l.warnings) {
        match StructureSet::parse(&v, &l.tags, &known_structure) {
            Ok(s) => {
                sources.insert(id.clone(), pack);
                sets.insert(id, (s, at));
            }
            Err(e) => l.warnings.push(format!("结构集 {id} 读不了，跳过（{at}）：{e}")),
        }
    }
    // 排斥区引用别的结构集：没有的、绕成圈的（原版会无限递归）去掉
    loop {
        let other = |s: &StructureSet| s.placement.exclusion_zone().map(|(o, _)| o.to_string());
        let bad = sets.iter().find_map(|(id, (set, at))| {
            let mut seen = HashSet::from([id.clone()]);
            let mut next = other(set);
            while let Some(o) = next {
                let Some((s, _)) = sets.get(&o) else { return Some((id.clone(), format!("结构集 {id} 的排斥区引用了没有的 {o}，跳过（{at}）"))) };
                if o == *id {
                    return Some((id.clone(), format!("结构集 {id} 的排斥区绕成了圈，跳过（{at}）")));
                }
                if !seen.insert(o) {
                    break;
                }
                next = other(s);
            }
            None
        });
        let Some((id, warning)) = bad else { break };
        sets.remove(&id);
        l.warnings.push(warning);
    }
    let order = sets.keys().map(|id| (id.clone(), sources[id])).collect();
    (sets.into_iter().map(|(id, (s, _))| (id, s)).collect(), order)
}

