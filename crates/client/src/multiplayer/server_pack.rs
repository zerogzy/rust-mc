//! 服务器要玩家装的资源包：问、下载、交给游戏换上（openspec 变更 server-resource-pack），照原版 26.3 的
//! `ClientCommonPacketListenerImpl.handleResourcePackPush`、`ServerPackManager`、`DownloadQueue`、`HttpUtil.downloadFile`。
//!
//! 服务器只在配置阶段推一个，所以一条连接上同时只有一个。换贴图在 `packswap.rs`。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use protocol::{GameProfile, ResourcePackPush};
use sha1::{Digest, Sha1};

/// 照 `DownloadedPackSource` 的 `MAX_PACK_SIZE_BYTES`。
const MAX_SIZE: u64 = 262_144_000;
/// 照 `DownloadQueue.MAX_KEPT_PACKS`。
const MAX_KEPT: usize = 20;

pub(super) struct ServerPack {
    pub push: ResourcePackPush,
    pub stage: Stage,
}

pub(super) enum Stage {
    /// 在问玩家。
    Asking,
    Downloading(Download),
    /// 下好了，等游戏换上。
    Loading(PathBuf),
    Loaded(PathBuf),
}

/// 只认 http 和 https。
pub(super) fn valid(url: &str) -> bool {
    let web = url.split_once("://").is_some_and(|(s, _)| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"));
    web && ureq::get(url).request_url().is_ok_and(|u| !u.host().is_empty())
}

#[derive(Default)]
struct Shared {
    got: AtomicU64,
    /// 0 是不知道。
    total: AtomicU64,
    stop: AtomicBool,
}

/// 后台的一次下载，丢掉就停。
pub(super) struct Download {
    shared: Arc<Shared>,
    job: Option<JoinHandle<Result<PathBuf, String>>>,
}

impl Download {
    /// `cache` 是放下载的包的目录，`user` 是谁在下。
    pub fn start(cache: PathBuf, push: &ResourcePackPush, user: &GameProfile) -> Download {
        let shared = Arc::new(Shared::default());
        let (to, push, user) = (shared.clone(), push.clone(), user.clone());
        let job = std::thread::spawn(move || {
            let file = fetch(&cache, &push, &user, &to)?;
            tidy(&cache, &file);
            Ok(file)
        });
        Download { shared, job: Some(job) }
    }

    /// 下了多少字节，一共多少（不知道是 `None`）。
    pub fn progress(&self) -> (u64, Option<u64>) {
        let total = self.shared.total.load(Ordering::Relaxed);
        (self.shared.got.load(Ordering::Relaxed), (total > 0).then_some(total))
    }

    /// 完了没有；结果只给一次。
    pub fn poll(&mut self) -> Option<Result<PathBuf, String>> {
        let job = self.job.take_if(|j| j.is_finished())?;
        Some(job.join().unwrap_or_else(|_| Err("下载的线程崩了".into())))
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn hex(h: Sha1) -> String {
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 缓存里的这个文件还是不是原来的内容。
fn intact(file: &Path, hash: &str) -> bool {
    let read = || -> std::io::Result<String> {
        let (mut f, mut h, mut buf) = (fs::File::open(file)?, Sha1::new(), vec![0; 1 << 16]);
        loop {
            match f.read(&mut buf)? {
                0 => return Ok(hex(h)),
                n => h.update(&buf[..n]),
            }
        }
    };
    read().is_ok_and(|got| got == hash)
}

/// 下到 `<cache>/<UUID>/<SHA-1>.zip`；给了 SHA-1、缓存里又有的不下。
fn fetch(cache: &Path, push: &ResourcePackPush, user: &GameProfile, shared: &Shared) -> Result<PathBuf, String> {
    let dir = cache.join(push.id.to_string());
    let want = Some(push.hash.to_ascii_lowercase()).filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    let place = |hash: &str| dir.join(format!("{hash}.zip"));
    if let Some(file) = want.as_deref().filter(|h| intact(&place(h), h)).map(place) {
        touch(&file);
        return Ok(file);
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(30)).build();
    // 照 `DownloadedPackSource.createDownloadHeaders`；UUID 不带横线（`UndashedUuid`）
    let answer = agent
        .get(&push.url)
        .set("X-Minecraft-Username", &user.name)
        .set("X-Minecraft-UUID", &format!("{:032x}", user.id.0))
        .set("User-Agent", &format!("Minecraft Java/{}", protocol::GAME_VERSION))
        .set("X-Minecraft-Version", protocol::GAME_VERSION)
        .set("X-Minecraft-Version-ID", protocol::GAME_VERSION)
        .set("X-Minecraft-Pack-Format", &format!("{}.{}", assets::packs::CURRENT.0, assets::packs::CURRENT.1))
        .call()
        .map_err(|e| e.to_string())?;
    let total = answer.header("Content-Length").and_then(|n| n.parse::<u64>().ok());
    let big = |n: u64| format!("太大了：{n} 字节，最多 {MAX_SIZE}");
    if let Some(n) = total.filter(|n| *n > MAX_SIZE) {
        return Err(big(n));
    }
    shared.total.store(total.unwrap_or(0), Ordering::Relaxed);
    let io = |e: std::io::Error| e.to_string();
    fs::create_dir_all(&dir).map_err(io)?;
    // 每次下载一个线程，线程号在进程里不重复
    let tmp = Temporary(dir.join(format!("{}-{:?}.tmp", std::process::id(), std::thread::current().id())));
    let got = {
        let (mut out, mut from) = (fs::File::create(&tmp.0).map_err(io)?, answer.into_reader());
        let (mut h, mut buf, mut size) = (Sha1::new(), vec![0; 1 << 16], 0);
        loop {
            let n = from.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            shared.got.store(size, Ordering::Relaxed);
            if size > MAX_SIZE {
                return Err(big(size));
            }
            if shared.stop.load(Ordering::Relaxed) {
                return Err("不要了".into());
            }
            h.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(io)?;
        }
        hex(h)
    };
    if let Some(want) = want.filter(|w| *w != got) {
        return Err(format!("下到的 SHA-1 是 {got}，服务器说的是 {want}"));
    }
    let file = place(&got);
    // 内容一样的可能正被别的客户端开着，换不掉也不用换
    if intact(&file, &got) {
        touch(&file);
    } else {
        fs::rename(&tmp.0, &file).map_err(io)?;
    }
    Ok(file)
}

/// 没下完的文件，丢掉就删。
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        // 已经改名的本来就没有了
        let _ = fs::remove_file(&self.0);
    }
}

/// 刚用过，清理时排在后面。
fn touch(file: &Path) {
    if let Err(e) = fs::File::options().write(true).open(file).and_then(|f| f.set_modified(SystemTime::now())) {
        world::log::warn(format!("{} 的修改时间改不了：{e}", file.display()));
    }
}

/// 只留最近用过的 [`MAX_KEPT`] 个（`DownloadCacheCleaner.vacuumCacheDir`）。只动自己下的：`<UUID>/<SHA-1>.zip`。
fn tidy(cache: &Path, keep: &Path) {
    let list = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ours = |p: &PathBuf| name(p).strip_suffix(".zip").is_some_and(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    let dirs = list(cache).into_iter().filter(|d| name(d).parse::<protocol::Uuid>().is_ok());
    let mut all: Vec<(SystemTime, PathBuf)> = dirs
        .flat_map(|d| list(&d))
        .filter(ours)
        .filter(|p| p != keep)
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    for (_, old) in all.iter().skip(MAX_KEPT - 1) {
        if let Err(e) = fs::remove_file(old) {
            world::log::warn(format!("旧的服务器资源包 {} 删不掉：{e}", old.display()));
        }
        // 还有别的文件就删不掉，正好
        let _ = old.parent().map(fs::remove_dir);
    }
}
