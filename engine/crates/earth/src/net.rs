//! 下载、硬盘缓存、内存缓存。
//!
//! 生成地形的线程绝不等网络：要的数据不在硬盘上就记一笔下载，这次先放弃，过一会儿再来。

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock};
use std::time::Duration;

/// 同时下载几个文件。
const THREADS: usize = 24;

pub static DOWNLOADED: AtomicUsize = AtomicUsize::new(0);
pub static BYTES: AtomicU64 = AtomicU64::new(0);
/// 上一次下载是不是失败了（没网）。
pub static OFFLINE: AtomicBool = AtomicBool::new(false);

pub fn cache_dir() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("TerrainStudio").join("cache"))
}

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .max_idle_connections_per_host(THREADS)
            .user_agent("terrain-client/1.0")
            .build()
    })
}

/// 取一份数据：先看硬盘，没有再联网（`net = false` 时不联网）。
/// `Ok(None)` = 服务器上就没有（比如大洋上没有地表图）；`Err` = 现在拿不到。
pub fn fetch(url: &str, range: Option<(u64, u64)>, path: &Path, net: bool) -> Result<Option<Vec<u8>>, ()> {
    if let Ok(b) = std::fs::read(path) {
        return Ok(Some(b));
    }
    let none = path.with_extension("none");
    if none.exists() {
        return Ok(None);
    }
    if !net {
        return Err(());
    }
    for attempt in 0..3u64 {
        let mut req = agent().get(url);
        if let Some((a, b)) = range {
            req = req.set("Range", &format!("bytes={a}-{b}"));
        }
        match req.call() {
            Ok(resp) => {
                let want = resp.header("Content-Length").and_then(|s| s.parse::<usize>().ok());
                let mut buf = Vec::new();
                // 断在半路的不算数，免得坏文件进了缓存
                if resp.into_reader().read_to_end(&mut buf).is_ok() && want.is_none_or(|n| n == buf.len()) {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
                    if std::fs::write(&tmp, &buf).is_ok() {
                        let _ = std::fs::rename(&tmp, path);
                    }
                    BYTES.fetch_add(buf.len() as u64, Ordering::Relaxed);
                    DOWNLOADED.fetch_add(1, Ordering::Relaxed);
                    OFFLINE.store(false, Ordering::Relaxed);
                    return Ok(Some(buf));
                }
            }
            Err(ureq::Error::Status(403 | 404, _)) => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&none, b"");
                return Ok(None);
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(400 * (attempt + 1)));
    }
    OFFLINE.store(true, Ordering::Relaxed);
    Err(())
}

// ---------- 下载队列 ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Job {
    /// 陆地高程：级、x、y
    Land(u8, u32, u32),
    /// 海底高程
    Sea(u8, u32, u32),
    /// 地表图的文件头：北纬、东经（左下角）
    Header(i32, i32),
    /// 地表图的一块：北纬、东经、级、块号
    Cover(i32, i32, u8, u32),
    /// 河道线：级、x、y
    Rivers(u8, u32, u32),
}

#[derive(Default)]
struct Queue {
    todo: VecDeque<Job>,
    /// 地图要的：等上面的都下完才轮到，后要的先下（地图已经挪到那边去了）。
    later: VecDeque<Job>,
    /// 排着队或者正在下的。
    busy: HashSet<Job>,
}

static QUEUE: LazyLock<(Mutex<Queue>, Condvar)> = LazyLock::new(Default::default);

thread_local! {
    static LATER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f` 里要的数据都排到后面下（画地图用，不和玩家身边的地形抢）。
pub fn later<T>(f: impl FnOnce() -> T) -> T {
    let old = LATER.replace(true);
    let r = f();
    LATER.set(old);
    r
}

/// 地图最多排这么多，再多就丢掉最早的。
const MAX_LATER: usize = 1500;

/// 记一笔下载（已经在队里就不管）。
pub fn request(jobs: impl IntoIterator<Item = Job>) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        for i in 0..THREADS {
            let _ = std::thread::Builder::new().name(format!("download-{i}")).spawn(|| {
                loop {
                    let (m, c) = &*QUEUE;
                    let job = {
                        let mut q = m.lock().unwrap();
                        loop {
                            if let Some(j) = q.todo.pop_front().or_else(|| q.later.pop_back()) {
                                break j;
                            }
                            q = c.wait(q).unwrap();
                        }
                    };
                    crate::data::load(job);
                    m.lock().unwrap().busy.remove(&job);
                }
            });
        }
    });
    let (m, c) = &*QUEUE;
    let mut q = m.lock().unwrap();
    let later = LATER.get();
    for j in jobs {
        if q.busy.insert(j) {
            if later {
                if q.later.len() >= MAX_LATER
                    && let Some(old) = q.later.pop_front()
                {
                    q.busy.remove(&old);
                }
                q.later.push_back(j);
            } else {
                q.todo.push_back(j);
            }
            c.notify_one();
        } else if !later && let Some(i) = q.later.iter().position(|k| *k == j) {
            q.later.remove(i);
            q.todo.push_back(j);
        }
    }
}

/// 还有多少个文件没下完（地图排队要的不算）。
pub fn pending() -> usize {
    let q = QUEUE.0.lock().unwrap();
    q.busy.len() - q.later.len()
}

/// 换世界时丢掉还没开始下的。
pub fn cancel() {
    let mut q = QUEUE.0.lock().unwrap();
    for j in std::mem::take(&mut q.todo).into_iter().chain(std::mem::take(&mut q.later)) {
        q.busy.remove(&j);
    }
}

// ---------- 内存缓存（分片，满了丢最早的） ----------

pub enum Look<T> {
    Have(T),
    /// 确定没有这份数据。
    Absent,
    /// 还没下下来。
    NotReady,
}

enum Slot<T> {
    Empty,
    Ready(Option<Arc<T>>),
}

struct Shard<K, T> {
    map: HashMap<K, Arc<Mutex<Slot<T>>>>,
    order: VecDeque<K>,
}

pub struct Cache<K, T> {
    shards: Vec<Mutex<Shard<K, T>>>,
    cap: usize,
}

impl<K: Hash + Eq + Clone, T> Cache<K, T> {
    pub fn new(cap: usize) -> Self {
        Self { shards: (0..16).map(|_| Mutex::new(Shard { map: HashMap::new(), order: VecDeque::new() })).collect(), cap: (cap / 16).max(4) }
    }

    /// `load` 返回 `Ok(Some)` 拿到、`Ok(None)` 确定没有、`Err` 暂时拿不到。
    pub fn get(&self, key: &K, load: impl FnOnce() -> Result<Option<T>, ()>) -> Look<Arc<T>> {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let h = BuildHasherDefault::<DefaultHasher>::default().hash_one(key) as usize;
        let slot = {
            let mut sh = self.shards[h % self.shards.len()].lock().unwrap();
            if let Some(s) = sh.map.get(key) {
                s.clone()
            } else {
                let s = Arc::new(Mutex::new(Slot::Empty));
                sh.map.insert(key.clone(), s.clone());
                sh.order.push_back(key.clone());
                while sh.order.len() > self.cap {
                    if let Some(old) = sh.order.pop_front() {
                        sh.map.remove(&old);
                    }
                }
                s
            }
        };
        let mut g = slot.lock().unwrap();
        if let Slot::Empty = *g {
            match load() {
                Ok(v) => *g = Slot::Ready(v.map(Arc::new)),
                Err(()) => return Look::NotReady,
            }
        }
        match &*g {
            Slot::Ready(Some(a)) => Look::Have(a.clone()),
            _ => Look::Absent,
        }
    }
}

/// 每个线程记住最近用过的几块（相邻的点几乎都落在同一块里，省掉全局缓存的锁）。
pub struct Recent<K, T>(Vec<(K, Arc<T>)>);

impl<K: PartialEq + Copy, T> Recent<K, T> {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    pub fn find(&mut self, k: K) -> Option<Arc<T>> {
        let i = self.0.iter().position(|(key, _)| *key == k)?;
        if i != 0 {
            self.0.swap(0, i);
        }
        Some(self.0[0].1.clone())
    }

    pub fn put(&mut self, k: K, v: Arc<T>) {
        if self.0.len() >= 8 {
            self.0.pop();
        }
        self.0.insert(0, (k, v));
    }
}
