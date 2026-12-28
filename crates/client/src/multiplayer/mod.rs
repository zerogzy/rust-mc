//! 多人游戏里不带界面的那些：服务器列表、状态查询、连接（openspec 变更 multiplayer-screens）。界面在 `gui/menu/servers.rs`。

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use net::{FilePins, MemoryPins, Net, NetConfig, ServerAuth};
use protocol::{ClientOptions, Component, GameProfile, Protocols, ResourcePackAction, ResourcePackPush};

use connect::{Connector, Failure, Progress, RemoteSession, Step};
use list::{PackStatus, ServerData, ServerList};
use pinger::{Pinged, Pinger};
use server::lan_ping::Detector;
use server_pack::{Download, ServerPack, Stage};

pub mod connect;
pub mod list;
pub mod pinger;
mod server_pack;

/// 图标最大多少，照 `ServerData.MAX_ICON_SIZE`。
const MAX_ICON_SIZE: u32 = 1024;
/// 局域网的最多列几个，免得有人乱发把列表撑爆。
const MAX_LAN: usize = 64;

/// 连接到了哪一步，连接页、断开页、已连上页照它切换。
pub enum Link {
    None,
    Connecting(Connector, Step),
    /// 进了游戏阶段，等开世界要的那几个包。
    Joined(Box<RemoteSession>),
    Failed(Failure),
}

/// 网络、协议表，第一次用到时才开。
struct Online {
    net: Arc<Net>,
    pins: Arc<FilePins>,
    protocols: Protocols,
}

pub struct Multiplayer {
    /// 放 `servers.json`、`known_servers.txt` 的目录。
    dir: PathBuf,
    online: Option<Online>,
    pub list: ServerList,
    /// 和 `list.servers()` 一一对应：（编号，状态；还在查是 `None`）。
    rows: Vec<(usize, Option<Pinged>)>,
    next: usize,
    pinger: Option<Pinger>,
    /// 局域网里收到过广播的，按收到的先后。
    pub lan: Vec<LanServer>,
    /// 怎么听广播；测试换成回环地址的，空的不听。
    pub listen_lan: Option<ListenLan>,
    detector: Option<Detector>,
    pub link: Link,
    /// 正在服务器的世界里玩；那条连接已经交给游戏了。
    pub playing: bool,
    /// 没登录账号时报给服务器的名字；None = 默认的。同一台电脑上开两个客户端验收时用。
    pub name: Option<String>,
    /// 装着的模组：协议表照它登记消息。
    pub mods: Arc<sim::hooks::Hooks>,
    /// 正在连的、正在玩的服务器在列表里的地址；局域网的、转过来的没有。
    address: Option<String>,
    /// 这次连接用的名字和 UUID。
    user: GameProfile,
    /// 这个服务器要装的资源包。
    pack: Option<ServerPack>,
}

pub type ListenLan = Box<dyn Fn() -> std::io::Result<Detector>>;

/// 局域网里开放着的一个世界（`LanServer`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanServer {
    pub motd: String,
    pub address: SocketAddr,
}

impl Multiplayer {
    pub fn new(dir: PathBuf) -> Multiplayer {
        let list = ServerList::load(dir.join("servers.json"));
        let rows = vec![(0, None); list.servers().len()];
        Multiplayer { dir, online: None, list, rows, next: 0, pinger: None, lan: Vec::new(), listen_lan: None, detector: None, link: Link::None, playing: false, name: None, mods: crate::hooks::shared(), address: None, user: GameProfile::default(), pack: None }
    }

    fn online(&mut self) -> Result<&Online, String> {
        if self.online.is_none() {
            std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
            let registry = server::payloads::client_registry(&self.mods, crate::replica::down)?;
            self.online = Some(Online {
                net: Arc::new(Net::new(NetConfig::default()).map_err(|e| format!("网络起不来：{e}"))?),
                pins: Arc::new(FilePins::open(self.dir.join("known_servers.txt")).map_err(|e| format!("known_servers.txt 读不了：{e}"))?),
                protocols: Protocols::game(registry).map_err(|e| e.to_string())?,
            });
        }
        Ok(self.online.as_ref().expect("刚放进去"))
    }

    // ---- 列表页 ----

    /// 打开列表页，或者按了刷新：重读文件，每个都查一遍。
    pub fn refresh(&mut self) {
        self.list = ServerList::load(self.dir.join("servers.json"));
        self.rows = vec![(0, None); self.list.servers().len()];
        self.lan.clear();
        self.resume();
    }

    /// 回到列表页：查到过的留着，没查完的重新查。
    pub fn resume(&mut self) {
        self.pinger = match self.online() {
            Ok(o) => Some(Pinger::new(o.net.clone(), o.protocols.clone())),
            Err(e) => {
                eprintln!("多人游戏：{e}");
                None
            }
        };
        self.detector = self.listen_lan.as_ref().and_then(|listen| listen().inspect_err(|e| eprintln!("多人游戏：听不了局域网广播：{e}")).ok());
        for i in 0..self.rows.len() {
            if self.rows[i].1.is_none() {
                self.ping(i);
            }
        }
    }

    /// 去连接了，列表页还要回来：没查完的作废，查到过的留着。
    pub fn pause(&mut self) {
        (self.pinger, self.detector) = (None, None);
        self.rows.iter_mut().for_each(|r| r.0 = 0);
    }

    /// 关掉列表页：没查完的作废，查到过的也不留。
    pub fn close(&mut self) {
        (self.pinger, self.detector) = (None, None);
        self.rows.fill((0, None));
        self.lan.clear();
    }

    /// 重新查第 `i` 个。
    fn ping(&mut self, i: usize) {
        self.next += 1;
        self.rows[i] = (self.next, None);
        match &self.pinger {
            Some(p) => p.ping(self.next, &self.list.servers()[i].ip),
            // 网络起不来
            None => self.rows[i].1 = Some(Pinged::Unreachable(Component::translatable("multiplayer.status.cannot_connect"))),
        }
    }

    /// 第 `i` 个查到了什么；还在查是 `None`。
    pub fn status(&self, i: usize) -> Option<&Pinged> {
        self.rows.get(i)?.1.as_ref()
    }

    pub fn add(&mut self, server: ServerData) {
        match self.list.unhide(&server.ip) {
            // 照 `ServerData.copyNameIconFrom`
            Some(s) => *s = server,
            None => self.list.add(server, false),
        }
        self.list.save();
        self.rows.push((0, None));
        self.ping(self.rows.len() - 1);
    }

    pub fn edit(&mut self, i: usize, name: String, ip: String) {
        let Some(s) = self.list.get_mut(i) else { return };
        (s.name, s.ip) = (name, ip);
        self.list.save();
        self.ping(i);
    }

    /// 第 `i` 个服务器要装资源包时怎么办。
    pub fn set_packs(&mut self, i: usize, packs: PackStatus) {
        if let Some(s) = self.list.get_mut(i) {
            s.packs = packs;
            self.list.save();
        }
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.rows.len() {
            self.list.remove(i);
            self.rows.remove(i);
            self.list.save();
        }
    }

    pub fn swap(&mut self, a: usize, b: usize) {
        self.list.swap(a, b);
        self.rows.swap(a, b);
    }

    // ---- 连接 ----

    /// 直接连接：列表里没有的存成隐藏条目。
    pub fn direct(&mut self, name: String, ip: &str, options: ClientOptions) {
        if self.list.find(ip).is_none() {
            self.list.add(ServerData::new(name, ip), true);
            self.list.save();
        }
        self.join(ip, options);
    }

    pub fn join(&mut self, ip: &str, options: ClientOptions) {
        self.start(ip, options, false);
    }

    /// 加入局域网里的第 `i` 个。它的证书每次开放都换，不记指纹（openspec 变更 open-to-lan D2）。
    pub fn join_lan(&mut self, i: usize, options: ClientOptions) {
        if let Some(s) = self.lan.get(i) {
            self.start(&format!("quic://{}", s.address), options, true);
        }
    }

    /// 正在玩的服务器叫换到这里来，照 `handleTransfer`。不进服务器列表。
    pub fn transfer(&mut self, host: &str, port: u16, options: ClientOptions) {
        self.leave();
        self.user = user(&options);
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
        let started = self.online().map_err(|e| Failure::connect(Component::literal(e)));
        let started = started.and_then(|o| {
            Connector::transfer(&o.net, ServerAuth::Pinned(o.pins.clone()), &format!("{host}:{port}"), o.protocols.clone(), options)
        });
        self.link = started.map_or_else(Link::Failed, |c| Link::Connecting(c, Step::Connecting));
    }

    fn start(&mut self, address: &str, options: ClientOptions, any_certificate: bool) {
        self.leave();
        self.user = user(&options);
        let started = self.online().map_err(|e| Failure::connect(Component::literal(e)));
        let started = started.and_then(|o| {
            let auth = if any_certificate { ServerAuth::Pinned(Arc::new(MemoryPins::default())) } else { ServerAuth::Pinned(o.pins.clone()) };
            Connector::start(&o.net, auth, address, o.protocols.clone(), options)
        });
        self.address = (!any_certificate).then(|| address.to_owned());
        self.link = match started {
            Ok(c) => Link::Connecting(c, Step::Connecting),
            Err(f) => Link::Failed(f),
        };
    }

    /// 取消连接，或者离开服务器，或者看完了断开的原因。
    pub fn leave(&mut self) {
        (self.address, self.pack) = (None, None);
        match std::mem::replace(&mut self.link, Link::None) {
            Link::Connecting(c, _) => c.cancel(),
            Link::Joined(mut s) => s.connection.disconnect(Component::translatable("disconnect.quitting")),
            Link::None | Link::Failed(_) => {}
        }
    }

    /// 玩家确认服务器真的换了证书。
    pub fn forget_certificate(&mut self) {
        let Link::Failed(Failure { changed_certificate: Some(host), .. }) = &self.link else { return };
        let host = host.clone();
        if let Ok(o) = self.online()
            && let Err(e) = o.pins.forget(&host)
        {
            eprintln!("多人游戏：known_servers.txt 存不了：{e}");
        }
        self.link = Link::None;
    }

    /// 每帧调一次，不等网络。
    pub fn poll(&mut self) {
        while let Some((id, result)) = self.pinger.as_ref().and_then(Pinger::poll) {
            // 编辑过、删掉的，旧结果不要
            let Some(i) = self.rows.iter().position(|r| r.0 == id) else { continue };
            if let Pinged::Successful { status, .. } | Pinged::Incompatible { status: Some(status), .. } = &result {
                // 没给就留着旧的，给了但是不能用才清掉，照 `ServerStatusPinger`
                if let Some(png) = &status.favicon {
                    let icon = is_icon(png).then(|| png.to_vec());
                    let server = self.list.get_mut(i).expect("和 rows 一一对应");
                    if server.icon != icon {
                        server.icon = icon;
                        self.list.save();
                    }
                }
            }
            self.rows[i].1 = Some(result);
        }
        while let Some((ping, address)) = self.detector.as_ref().and_then(Detector::poll) {
            if self.lan.len() < MAX_LAN && self.lan.iter().all(|s| s.address != address) {
                self.lan.push(LanServer { motd: ping.motd, address });
            }
        }
        match &mut self.link {
            Link::Connecting(c, step) => match c.poll() {
                Progress::Going(s) => *step = s,
                Progress::Joined(mut s) => {
                    s.replica.entities.people.hooks = self.mods.clone();
                    self.link = Link::Joined(s);
                }
                Progress::Failed(f) => self.link = Link::Failed(f),
            },
            Link::Joined(s) => {
                // 世界还没开起来，先收进副本
                crate::replica::deliver(&mut s.connection, &mut s.replica);
                // 叫完换过去就断开的，等 `take_transfer`
                if s.replica.transfer.is_none()
                    && let Some(reason) = s.replica.lost.take()
                {
                    self.link = Link::Failed(Failure::lost(reason));
                }
            }
            Link::None | Link::Failed(_) => {}
        }
        self.poll_pack();
    }

    // ---- 服务器的资源包 ----

    fn poll_pack(&mut self) {
        let Link::Connecting(c, _) = &mut self.link else {
            // 断开了，或者从服务器的世界出来了
            if matches!(self.link, Link::Failed(_)) || (matches!(self.link, Link::None) && !self.playing) {
                self.pack = None;
            }
            return;
        };
        while let Some(push) = c.take_pack() {
            // 上一个还没装好又来一个，换成新的
            if let Some(old) = self.pack.take_if(|p| !matches!(p.stage, Stage::Loaded(_))) {
                c.answer(old.push.id, ResourcePackAction::Discarded);
            }
            if !server_pack::valid(&push.url) {
                c.answer(push.id, ResourcePackAction::InvalidUrl);
                continue;
            }
            let known = self.address.as_deref().and_then(|a| self.list.find(a));
            match known.map_or(PackStatus::Prompt, |s| s.packs) {
                PackStatus::Enabled => {
                    c.answer(push.id, ResourcePackAction::Accepted);
                    let stage = Stage::Downloading(Download::start(self.dir.join("downloads"), &push, &self.user));
                    self.pack = Some(ServerPack { push, stage });
                }
                PackStatus::Disabled if !push.required => c.answer(push.id, ResourcePackAction::Declined),
                _ => self.pack = Some(ServerPack { push, stage: Stage::Asking }),
            }
        }
        let Some(p) = &mut self.pack else { return };
        let Stage::Downloading(d) = &mut p.stage else { return };
        match d.poll() {
            None => {}
            Some(Ok(file)) => {
                c.answer(p.push.id, ResourcePackAction::Downloaded);
                p.stage = Stage::Loading(file);
            }
            Some(Err(e)) => {
                world::log::warn(format!("服务器的资源包 {} 下载不了：{e}", p.push.url));
                c.answer(p.push.id, ResourcePackAction::FailedDownload);
                self.pack = None;
            }
        }
    }

    /// 要问玩家装不装的包。
    pub fn asked_pack(&self) -> Option<&ResourcePackPush> {
        self.pack.as_ref().filter(|p| matches!(p.stage, Stage::Asking)).map(|p| &p.push)
    }

    /// 玩家答了装不装，照 `PackConfirmScreen`：记进服务器列表，下次不问。
    pub fn answer_pack(&mut self, yes: bool) {
        let Some(p) = self.pack.as_mut().filter(|p| matches!(p.stage, Stage::Asking)) else { return };
        let Link::Connecting(c, _) = &self.link else { return };
        let (id, required) = (p.push.id, p.push.required);
        if yes {
            c.answer(id, ResourcePackAction::Accepted);
            p.stage = Stage::Downloading(Download::start(self.dir.join("downloads"), &p.push, &self.user));
        } else {
            self.pack = None;
            if required {
                // 不记：下次还问
                let why = Component::translatable("multiplayer.requiredTexturePrompt.disconnect");
                if let Link::Connecting(c, _) = std::mem::replace(&mut self.link, Link::Failed(Failure::lost(why.clone()))) {
                    c.refuse(why);
                }
                return;
            }
            c.answer(id, ResourcePackAction::Declined);
        }
        if let Some(s) = self.address.as_deref().and_then(|a| self.list.find_mut(a)) {
            s.packs = if yes { PackStatus::Enabled } else { PackStatus::Disabled };
            self.list.save();
        }
    }

    /// 正在下载的包：下了多少字节，一共多少。
    pub fn pack_progress(&self) -> Option<(u64, Option<u64>)> {
        match &self.pack.as_ref()?.stage {
            Stage::Downloading(d) => Some(d.progress()),
            _ => None,
        }
    }

    /// 现在该装着的服务器的包；离开服务器就没有了。
    pub fn wanted_pack(&self) -> Option<&Path> {
        match &self.pack.as_ref()?.stage {
            Stage::Loading(p) | Stage::Loaded(p) => Some(p),
            _ => None,
        }
    }

    /// 游戏把 [`Self::wanted_pack`] 换上了，或者换不上。
    pub fn pack_loaded(&mut self, ok: bool) {
        let Some(p) = &mut self.pack else { return };
        let Stage::Loading(file) = &p.stage else { return };
        let (id, file) = (p.push.id, file.clone());
        if let Link::Connecting(c, _) = &self.link {
            c.answer(id, if ok { ResourcePackAction::SuccessfullyLoaded } else { ResourcePackAction::FailedReload });
        }
        if ok {
            p.stage = Stage::Loaded(file);
        } else {
            self.pack = None;
        }
    }

    /// 世界还没开起来就叫换服务器的（分流用的服务器），调用方接着调 [`Self::transfer`]。
    pub fn take_transfer(&mut self) -> Option<(String, u16)> {
        match &mut self.link {
            Link::Joined(s) => s.replica.transfer.take(),
            _ => None,
        }
    }

    /// 进了游戏阶段，开世界要的也都到了：交给游戏。
    pub fn take_ready(&mut self) -> Option<Box<RemoteSession>> {
        if !matches!(&self.link, Link::Joined(s) if s.replica.ready()) {
            return None;
        }
        self.close();
        self.playing = true;
        match std::mem::replace(&mut self.link, Link::None) {
            Link::Joined(s) => Some(s),
            _ => unreachable!("上面看过"),
        }
    }
}

fn user(o: &ClientOptions) -> GameProfile {
    GameProfile { id: o.id, name: o.name.clone(), properties: Vec::new() }
}

/// 照 `ServerData.validateIcon`：是 PNG，而且不超过 1024×1024。
fn is_icon(png: &[u8]) -> bool {
    let size = |at: usize| png.get(at..at + 4).map(|b| u32::from_be_bytes(b.try_into().expect("四个字节")));
    png.starts_with(b"\x89PNG\r\n\x1a\n") && [16, 20].into_iter().all(|at| size(at).is_some_and(|n| (1..=MAX_ICON_SIZE).contains(&n)))
}

/// 把 `Component` 变成字。
pub fn text(c: &Component, tr: &dyn Fn(&str) -> String) -> String {
    crate::component::text(c, &|key, args| crate::commands::fill(tr(key), args))
}
