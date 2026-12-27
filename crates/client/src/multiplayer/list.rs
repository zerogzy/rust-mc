//! 服务器列表，照 `ServerList`、`ServerData`。存成 `run/servers.json`（design.md D1）。

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

/// 隐藏条目最多几个，照 `ServerList.MAX_HIDDEN_SERVERS`。
pub const MAX_HIDDEN_SERVERS: usize = 16;

/// 这个服务器要装资源包时怎么办，照 `ServerData.ServerPackStatus`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackStatus {
    Enabled,
    Disabled,
    /// 问一句。
    #[default]
    Prompt,
}

impl PackStatus {
    pub fn next(self) -> PackStatus {
        match self {
            PackStatus::Enabled => PackStatus::Disabled,
            PackStatus::Disabled => PackStatus::Prompt,
            PackStatus::Prompt => PackStatus::Enabled,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            PackStatus::Enabled => "manageServer.resourcePack.enabled",
            PackStatus::Disabled => "manageServer.resourcePack.disabled",
            PackStatus::Prompt => "manageServer.resourcePack.prompt",
        }
    }

    fn is_prompt(&self) -> bool {
        *self == PackStatus::Prompt
    }
}

/// 一个服务器里要存的部分，照 `ServerData`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerData {
    pub name: String,
    /// 玩家写的地址，原样存。
    pub ip: String,
    /// 图标，PNG。
    pub icon: Option<Vec<u8>>,
    pub packs: PackStatus,
}

impl ServerData {
    pub fn new(name: impl Into<String>, ip: impl Into<String>) -> ServerData {
        ServerData { name: name.into(), ip: ip.into(), icon: None, packs: PackStatus::Prompt }
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    name: String,
    #[serde(default)]
    ip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(default, skip_serializing_if = "PackStatus::is_prompt")]
    resource_packs: PackStatus,
    #[serde(default)]
    hidden: bool,
}

/// 改了以后要自己调 [`ServerList::save`]，照原版；只有 [`ServerList::swap`] 自己存。
pub struct ServerList {
    path: PathBuf,
    servers: Vec<ServerData>,
    /// 直接连接过、没有加进列表的，新的在前。
    hidden: Vec<ServerData>,
}

impl ServerList {
    /// 没有文件是空的；读不出来也是空的，坏文件改名留着。
    pub fn load(path: PathBuf) -> ServerList {
        let mut list = ServerList { path, servers: Vec::new(), hidden: Vec::new() };
        let text = match std::fs::read(&list.path) {
            Ok(t) => t,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("服务器列表读不了：{e}");
                }
                return list;
            }
        };
        match serde_json::from_slice::<Vec<Saved>>(&text) {
            Ok(all) => {
                for s in all {
                    let icon = s.icon.and_then(|i| STANDARD.decode(i).ok());
                    let to = if s.hidden { &mut list.hidden } else { &mut list.servers };
                    to.push(ServerData { name: s.name, ip: s.ip, icon, packs: s.resource_packs });
                }
                list.hidden.truncate(MAX_HIDDEN_SERVERS);
            }
            Err(e) => {
                let kept = list.path.with_extension("json.bad");
                eprintln!("服务器列表不是合法的 JSON：{e}；原来的文件留在 {}", kept.display());
                if let Err(e) = std::fs::rename(&list.path, &kept) {
                    eprintln!("坏的服务器列表改不了名：{e}");
                }
            }
        }
        list
    }

    pub fn save(&self) {
        let saved = |hidden: bool| {
            move |s: &ServerData| Saved {
                name: s.name.clone(),
                ip: s.ip.clone(),
                icon: s.icon.as_ref().map(|i| STANDARD.encode(i)),
                resource_packs: s.packs,
                hidden,
            }
        };
        let all: Vec<Saved> = self.servers.iter().map(saved(false)).chain(self.hidden.iter().map(saved(true))).collect();
        if let Err(e) = write(&self.path, &all) {
            eprintln!("服务器列表存不了：{e}");
        }
    }

    /// 列表里显示的。
    pub fn servers(&self) -> &[ServerData] {
        &self.servers
    }

    pub fn hidden(&self) -> &[ServerData] {
        &self.hidden
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut ServerData> {
        self.servers.get_mut(index)
    }

    /// 按地址找，先找显示的，再找隐藏的。
    pub fn find(&self, ip: &str) -> Option<&ServerData> {
        self.servers.iter().chain(&self.hidden).find(|s| s.ip == ip)
    }

    pub fn find_mut(&mut self, ip: &str) -> Option<&mut ServerData> {
        self.servers.iter_mut().chain(&mut self.hidden).find(|s| s.ip == ip)
    }

    /// 把隐藏的转成显示的，放在最后。没有这个地址就返回 `None`。
    pub fn unhide(&mut self, ip: &str) -> Option<&mut ServerData> {
        let at = self.hidden.iter().position(|s| s.ip == ip)?;
        let server = self.hidden.remove(at);
        self.servers.push(server);
        self.servers.last_mut()
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.servers.len() {
            self.servers.remove(index);
        }
    }

    pub fn add(&mut self, server: ServerData, hidden: bool) {
        if hidden {
            self.hidden.insert(0, server);
            self.hidden.truncate(MAX_HIDDEN_SERVERS);
        } else {
            self.servers.push(server);
        }
    }

    pub fn swap(&mut self, a: usize, b: usize) {
        self.servers.swap(a, b);
        self.save();
    }
}

fn write(path: &Path, all: &[Saved]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(all)?)?;
    std::fs::rename(&tmp, path)
}
