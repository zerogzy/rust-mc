//! 数据包的名单：哪些启用、什么次序、哪些停用（openspec 变更 commands-chat，design.md D4）。
//!
//! 照原版 26.3 `server/packs/repository/PackRepository`、`MinecraftServer.configurePackRepository`、`ReloadCommand.discoverNewPacks`
//! 和 NeoForge 26.3 `resource/ResourcePackLoader`（`mod_data`）。

use modjar::pack::Pack;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const VANILLA: &str = "vanilla";
/// 全部模组 jar 的数据，必须启用。
pub const MOD_DATA: &str = "mod_data";
/// 要特性开关的内置包和它要的特性；引擎里这些特性都没开。
const FEATURE: &[(&str, &str)] = &[
    ("minecart_improvements", "minecraft:minecart_improvements"),
    ("redstone_experiments", "minecraft:redstone_experiments"),
    ("trade_rebalance", "minecraft:trade_rebalance"),
];

/// 存进存档的（`DataPackConfig`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    enabled: Vec<String>,
    disabled: BTreeSet<String>,
}

impl Default for Config {
    /// 新世界：原版的和模组的先启用，`datapacks` 里的接在后面。
    fn default() -> Self {
        Self { enabled: vec![VANILLA.into(), MOD_DATA.into()], disabled: BTreeSet::new() }
    }
}

/// 一个世界的数据包。
#[derive(Clone, Debug, Default)]
pub struct Packs {
    dir: Option<PathBuf>,
    /// 找得到的包，按名字排：`file/…` 的带路径。
    available: BTreeMap<String, Option<PathBuf>>,
    config: Config,
    /// 官方 jar：`vanilla` 包里的数值提供器从这里读，别的内容引擎自带。
    jar: Option<PathBuf>,
}

impl Packs {
    pub fn with_jar(mut self, jar: Option<PathBuf>) -> Self {
        self.jar = jar;
        self
    }

    /// `vanilla` 包启用时的官方 jar。
    pub fn jar(&self) -> Option<&Path> {
        self.jar.as_deref().filter(|_| self.is_enabled(VANILLA))
    }

    /// 打开世界：`dir` 是存档里的 `datapacks` 目录，`saved` 是上次存的名单（没有就当新世界）。
    pub fn open(dir: Option<PathBuf>, saved: Option<&serde_json::Value>) -> Self {
        let config = saved.map_or_else(Config::default, |v| {
            Config::deserialize(v).unwrap_or_else(|e| {
                world::log::warn(format!("存档里数据包的名单读不懂，当作全部启用：{e}"));
                Config::default()
            })
        });
        let mut p = Self { dir, config, ..Self::default() };
        let before = p.config.enabled.clone();
        p.scan();
        for id in before.iter().filter(|id| !p.available.contains_key(*id)) {
            world::log::warn(format!("数据包 {id} 找不到了"));
        }
        p.set(p.with_new());
        p
    }

    /// 存档用。还是一个新世界的样子就不用存，读的时候当作全部启用，结果一样。
    pub fn save(&self) -> Option<serde_json::Value> {
        let new = Self::open(None, None);
        (self.config != new.config).then(|| serde_json::json!(self.config))
    }

    /// 重新看目录里有什么（`PackRepository.reload`）；文件不在了的从启用的里去掉。
    pub fn scan(&mut self) {
        self.available = [VANILLA, MOD_DATA].into_iter().chain(FEATURE.iter().map(|f| f.0)).map(|id| (id.to_string(), None)).collect();
        if let Some(d) = &self.dir {
            self.available.extend(Pack::datapack_paths(d).into_iter().map(|(name, path)| (format!("file/{name}"), Some(path))));
        }
        self.config.enabled = self.rebuild(self.config.enabled.clone());
    }

    /// `/reload`：重新看目录，新放进来的启用。
    pub fn discover(&mut self) {
        self.scan();
        self.set(self.with_new());
    }

    /// 启用的，加上两个名单里都没有的新包（`discoverNewPacks`）。要特性的不自动启用。
    fn with_new(&self) -> Vec<String> {
        let mut out = self.config.enabled.clone();
        out.extend(self.available.keys().filter(|id| missing_feature(id).is_none() && !self.config.disabled.contains(*id) && !self.config.enabled.contains(id)).cloned());
        out
    }

    /// 换成启用这些，别的都算停用（`MinecraftServer.reloadResources` 最后更新 `WorldDataConfiguration`）。
    pub fn set(&mut self, ids: Vec<String>) {
        self.config.enabled = self.rebuild(ids);
        self.config.disabled = self.available.keys().filter(|id| !self.config.enabled.contains(id)).cloned().collect();
    }

    /// `PackRepository.rebuildSelected`：找不到的去掉，必须启用的补在最上面。
    fn rebuild(&self, ids: Vec<String>) -> Vec<String> {
        let mut out: Vec<String> = Vec::with_capacity(ids.len());
        for id in ids {
            if self.available.contains_key(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
        if !out.iter().any(|id| id == MOD_DATA) {
            out.push(MOD_DATA.into());
        }
        out
    }

    /// 启用的，后面的盖掉前面的。
    pub fn enabled(&self) -> &[String] {
        &self.config.enabled
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.config.enabled.iter().any(|e| e == id)
    }

    pub fn exists(&self, id: &str) -> bool {
        self.available.contains_key(id)
    }

    /// 没启用、能启用的，按名字排。
    pub fn unselected(&self) -> impl Iterator<Item = &str> {
        self.available.keys().map(String::as_str).filter(|id| !self.is_enabled(id) && missing_feature(id).is_none())
    }

    /// 放数据包的目录。
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// 启用的包的文件，照启用的次序；`mod_data` 是全部模组 jar。地形读结构用。
    pub fn paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for id in &self.config.enabled {
            if id == MOD_DATA {
                out.extend(modjar::get().jars.iter().filter_map(|j| j.path.clone()));
            }
            out.extend(self.available.get(id).cloned().flatten());
        }
        out
    }

    /// 打开启用的包。
    pub(super) fn load(&self) -> (Vec<Pack>, Option<usize>) {
        let mut out = Vec::new();
        let mut vanilla = None;
        for id in &self.config.enabled {
            if id == VANILLA {
                vanilla = Some(out.len());
            }
            if id == MOD_DATA {
                out.extend(modjar::get().jars.iter().map(Pack::of_mod));
            }
            let Some(Some(path)) = self.available.get(id) else { continue };
            match Pack::open(path) {
                Ok(p) => out.push(p),
                Err(e) => world::log::warn(format!("{e}，跳过")),
            }
        }
        (out, vanilla)
    }
}

/// 这个包要的特性（引擎没开的）。
pub fn missing_feature(id: &str) -> Option<&'static str> {
    FEATURE.iter().find(|f| f.0 == id).map(|f| f.1)
}

/// 包的来源（`PackSource`）的语言键；`mod_data` 不写来源。
pub fn source_key(id: &str) -> Option<&'static str> {
    match id {
        VANILLA => Some("pack.source.builtin"),
        MOD_DATA => None,
        _ if missing_feature(id).is_some() => Some("pack.source.feature"),
        _ => Some("pack.source.world"),
    }
}
