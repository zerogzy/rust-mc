//! 注册表：内置的只对编号，数据驱动的连内容一起同步。照 `RegistryDataLoader`、`RegistrySynchronization`、
//! `TagNetworkSerialization` 和 NeoForge 的 `RegistrySnapshot`、`RegistryManager`。

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use net::Bytes;
use world::id::Identifier;

/// 编号的上限。编号来自对端，不能照着它分配内存。
const MAX_ID: u32 = 1 << 20;

/// 同步给客户端的数据驱动注册表，照 `RegistryDataLoader.SYNCHRONIZED_REGISTRIES`：名字（都在 `minecraft` 下）、
/// 能不能为空（`RegistryValidator.nonEmpty`）。发送按这个次序。
pub const SYNCHRONIZED_REGISTRIES: [(&str, bool); 32] = [
    ("worldgen/biome", true),
    ("chat_type", true),
    ("trim_pattern", true),
    ("trim_material", true),
    ("wolf_variant", false),
    ("wolf_sound_variant", false),
    ("pig_variant", false),
    ("pig_sound_variant", false),
    ("frog_variant", false),
    ("cat_variant", false),
    ("cat_sound_variant", false),
    ("cow_sound_variant", false),
    ("cow_variant", false),
    ("chicken_sound_variant", false),
    ("chicken_variant", false),
    ("zombie_nautilus_variant", false),
    ("painting_variant", false),
    ("sulfur_cube_archetype", true),
    ("dimension_type", true),
    ("damage_type", true),
    ("banner_pattern", true),
    ("enchantment", true),
    ("jukebox_song", true),
    ("instrument", true),
    ("test_environment", true),
    ("test_instance", true),
    ("dialog", true),
    ("world_clock", true),
    ("timeline", true),
    ("decorated_pot_pattern", true),
    ("block_transformer", true),
    ("worldgen/block_state_provider", true),
];

/// 在 [`SYNCHRONIZED_REGISTRIES`] 里的位置；模组的不在里面。
pub(crate) fn synchronized_index(key: Identifier) -> Option<usize> {
    let vanilla = key.namespace() == world::id::MINECRAFT;
    SYNCHRONIZED_REGISTRIES.iter().position(|(p, _)| vanilla && *p == key.path())
}

/// 一个数据包的名字和版本，照 `KnownPack`。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KnownPack {
    pub namespace: String,
    pub id: String,
    pub version: String,
}

/// 内置注册表的编号对照，照 NeoForge `RegistrySnapshot`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistrySnapshot {
    /// 编号和名字，编号从小到大。
    pub ids: Vec<(u32, Identifier)>,
    /// 旧名字 → 现在的名字。
    pub aliases: Vec<(Identifier, Identifier)>,
}

impl RegistrySnapshot {
    /// 编号就是次序。
    pub fn in_order(names: impl IntoIterator<Item = Identifier>) -> RegistrySnapshot {
        RegistrySnapshot { ids: (0..).zip(names).collect(), aliases: Vec::new() }
    }
}

/// 数据驱动注册表里的一条。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryEntry {
    pub id: Identifier,
    /// 内容对框架是不透明的，由调用方编码。
    pub data: Bytes,
    /// 来自哪个数据包。两端都有这个包时不发内容。
    pub known_pack: Option<KnownPack>,
}

/// 一个注册表：名字和编号的对照、数据驱动的内容、标签。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registry {
    key: Identifier,
    names: Vec<Option<Identifier>>,
    ids: HashMap<Identifier, u32>,
    snapshot: Option<Arc<RegistrySnapshot>>,
    entries: Arc<Vec<RegistryEntry>>,
    tags: Arc<BTreeMap<Identifier, Vec<u32>>>,
}

impl Registry {
    fn built_in(key: Identifier, snapshot: Arc<RegistrySnapshot>) -> Result<Registry, String> {
        let mut r = Registry::empty(key);
        for &(id, name) in &snapshot.ids {
            r.insert(id, name)?;
        }
        r.snapshot = Some(snapshot);
        Ok(r)
    }

    pub(crate) fn dynamic(key: Identifier, entries: Vec<RegistryEntry>) -> Result<Registry, String> {
        let mut r = Registry::empty(key);
        for (i, e) in entries.iter().enumerate() {
            r.insert(i as u32, e.id)?;
        }
        r.entries = Arc::new(entries);
        Ok(r)
    }

    fn empty(key: Identifier) -> Registry {
        Registry {
            key,
            names: Vec::new(),
            ids: HashMap::new(),
            snapshot: None,
            entries: Arc::default(),
            tags: Arc::default(),
        }
    }

    fn insert(&mut self, id: u32, name: Identifier) -> Result<(), String> {
        if id >= MAX_ID {
            return Err(format!("注册表 {} 的编号 {id} 太大", self.key));
        }
        let i = id as usize;
        if self.names.len() <= i {
            self.names.resize(i + 1, None);
        }
        if self.names[i].replace(name).is_some() || self.ids.insert(name, id).is_some() {
            return Err(format!("注册表 {} 里 {name}（编号 {id}）重复", self.key));
        }
        Ok(())
    }

    pub fn key(&self) -> Identifier {
        self.key
    }

    /// 是不是数据驱动的。
    pub fn is_dynamic(&self) -> bool {
        self.snapshot.is_none()
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn by_id(&self, id: u32) -> Option<Identifier> {
        *self.names.get(id as usize)?
    }

    /// 名字的编号；旧名字按别名查。
    pub fn id_of(&self, name: Identifier) -> Option<u32> {
        self.ids.get(&name).copied().or_else(|| {
            let aliases = &self.snapshot.as_ref()?.aliases;
            self.ids.get(&aliases.iter().find(|a| a.0 == name)?.1).copied()
        })
    }

    /// 数据驱动注册表的内容，次序就是编号。
    pub fn entries(&self) -> &[RegistryEntry] {
        &self.entries
    }

    pub fn data(&self, name: Identifier) -> Option<&Bytes> {
        self.entries.get(*self.ids.get(&name)? as usize).map(|e| &e.data)
    }

    pub fn tags(&self) -> &BTreeMap<Identifier, Vec<u32>> {
        &self.tags
    }

    pub fn tag(&self, name: Identifier) -> Option<&[u32]> {
        self.tags.get(&name).map(Vec::as_slice)
    }

    pub(crate) fn snapshot(&self) -> Option<&Arc<RegistrySnapshot>> {
        self.snapshot.as_ref()
    }

    pub(crate) fn tags_arc(&self) -> &Arc<BTreeMap<Identifier, Vec<u32>>> {
        &self.tags
    }

    /// 换掉全部标签。标签里的编号必须都在。
    pub(crate) fn set_tags(&mut self, tags: Arc<BTreeMap<Identifier, Vec<u32>>>) -> Result<(), String> {
        for (tag, ids) in &*tags {
            if let Some(id) = ids.iter().find(|&&id| self.by_id(id).is_none()) {
                return Err(format!("标签 {tag} 里的编号 {id} 不在注册表 {} 里", self.key));
            }
        }
        self.tags = tags;
        Ok(())
    }
}

/// 全部注册表，照 `RegistryAccess`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistryAccess {
    pub(crate) registries: BTreeMap<Identifier, Registry>,
}

impl RegistryAccess {
    pub fn builder() -> RegistryAccessBuilder {
        RegistryAccessBuilder::default()
    }

    pub fn registry(&self, key: Identifier) -> Option<&Registry> {
        self.registries.get(&key)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Registry> {
        self.registries.values()
    }

    /// 加上这一个，同名的换掉。
    pub fn with(mut self, r: Registry) -> RegistryAccess {
        self.registries.insert(r.key, r);
        self
    }

    /// 数据驱动的，按发送的次序。
    pub(crate) fn dynamic_in_order(&self) -> Vec<&Registry> {
        let mut v: Vec<_> = self.iter().filter(|r| r.is_dynamic()).collect();
        v.sort_by_key(|r| synchronized_index(r.key).unwrap_or(usize::MAX));
        v
    }
}

/// 调用方用它给出注册表的内容。
#[derive(Default)]
pub struct RegistryAccessBuilder {
    registries: BTreeMap<Identifier, Registry>,
    tags: BTreeMap<Identifier, BTreeMap<Identifier, Vec<u32>>>,
    error: Option<String>,
}

impl RegistryAccessBuilder {
    /// 内置注册表：两端代码里都有，只对编号。
    pub fn built_in(self, key: Identifier, snapshot: RegistrySnapshot) -> Self {
        self.add(key, Registry::built_in(key, Arc::new(snapshot)))
    }

    /// 数据驱动的注册表：内容也要发。
    pub fn dynamic(self, key: Identifier, entries: Vec<RegistryEntry>) -> Self {
        self.add(key, Registry::dynamic(key, entries))
    }

    /// 一个标签，内容是编号。这里不查编号在不在，客户端收到时查。
    pub fn tag(mut self, registry: Identifier, tag: Identifier, ids: Vec<u32>) -> Self {
        self.tags.entry(registry).or_default().insert(tag, ids);
        self
    }

    fn add(mut self, key: Identifier, r: Result<Registry, String>) -> Self {
        match r {
            Ok(r) => {
                if self.registries.insert(key, r).is_some() {
                    self.error = self.error.or(Some(format!("注册表 {key} 重复")));
                }
            }
            Err(e) => self.error = self.error.or(Some(e)),
        }
        self
    }

    /// 名字或编号重复、标签的注册表不存在时报错。
    pub fn build(mut self) -> Result<RegistryAccess, String> {
        if let Some(e) = self.error {
            return Err(e);
        }
        for (key, tags) in self.tags {
            let r = self.registries.get_mut(&key).ok_or_else(|| format!("有注册表 {key} 的标签，没有这个注册表"))?;
            r.tags = Arc::new(tags);
        }
        Ok(RegistryAccess { registries: self.registries })
    }
}

/// 客户端采用服务端的编号对照，照 `RegistryManager.applySnapshot`。`local` 里没有收到对照的注册表不变。
pub(crate) fn apply_snapshots(
    local: &RegistryAccess,
    received: Vec<(Identifier, Arc<RegistrySnapshot>)>,
) -> Result<RegistryAccess, SnapshotError> {
    let mut out = local.clone();
    let mut missing = Vec::new();
    for (key, snapshot) in received {
        let Some(mine) = local.registry(key) else {
            if snapshot.ids.is_empty() {
                continue;
            }
            return Err(SnapshotError::Failed(format!("没有注册表 {key}")));
        };
        // 照 `ResourceKey.toString`
        missing.extend(snapshot.ids.iter().filter(|(_, n)| !mine.ids.contains_key(n)).map(|(_, n)| format!("ResourceKey[{key} / {n}]")));
        out.registries.insert(key, Registry::built_in(key, snapshot).map_err(SnapshotError::Failed)?);
    }
    if missing.is_empty() { Ok(out) } else { Err(SnapshotError::UnknownKeys(missing)) }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SnapshotError {
    UnknownKeys(Vec<String>),
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Identifier {
        Identifier::parse(s).unwrap()
    }

    #[test]
    fn duplicates_and_huge_ids_are_errors() {
        let build = |ids: Vec<(u32, Identifier)>| {
            RegistryAccess::builder().built_in(id("block"), RegistrySnapshot { ids, aliases: vec![] }).build()
        };
        assert!(build(vec![(0, id("a")), (0, id("b"))]).is_err());
        assert!(build(vec![(0, id("a")), (1, id("a"))]).is_err());
        assert!(build(vec![(u32::MAX, id("a"))]).is_err());
        assert!(build(vec![(5, id("a"))]).is_ok());
    }

    #[test]
    fn aliases_resolve() {
        let snapshot = RegistrySnapshot { ids: vec![(3, id("new"))], aliases: vec![(id("old"), id("new"))] };
        let r = RegistryAccess::builder().built_in(id("block"), snapshot).build().unwrap();
        let r = r.registry(id("block")).unwrap();
        assert_eq!((r.id_of(id("old")), r.id_of(id("new")), r.by_id(3), r.by_id(0)), (Some(3), Some(3), Some(id("new")), None));
    }

    #[test]
    fn unknown_tag_registry_is_an_error() {
        assert!(RegistryAccess::builder().tag(id("nope"), id("t"), vec![]).build().is_err());
    }

    #[test]
    fn dynamic_order_follows_vanilla_then_mods() {
        let mut b = RegistryAccess::builder();
        for k in ["amod:things", "damage_type", "worldgen/biome", "chat_type"] {
            b = b.dynamic(id(k), vec![]);
        }
        let order: Vec<_> = b.build().unwrap().dynamic_in_order().iter().map(|r| r.key().to_string()).collect();
        assert_eq!(order, ["minecraft:worldgen/biome", "minecraft:chat_type", "minecraft:damage_type", "amod:things"]);
    }
}
