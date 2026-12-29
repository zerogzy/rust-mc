//! `Loader` 要的类字节从哪来：先嵌进程序的桥，再走桥的模组 jar（design.md D4）。

use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use zip::ZipArchive;

/// `build.rs` 编好的桥的 Java 那一半；编的时候没有 JDK 25 时是空的。
static BRIDGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bridge.zip"));

/// 一个类文件最多多大。
const MAX_CLASS: u64 = 16 << 20;

struct Source {
    bridge: Option<ZipArchive<Cursor<&'static [u8]>>>,
    jars: Vec<ZipArchive<BufReader<File>>>,
}

static SOURCE: Mutex<Source> = Mutex::new(Source { bridge: None, jars: Vec::new() });

/// 程序里带没带桥的 Java 那一半。
pub fn embedded() -> bool {
    !BRIDGE.is_empty()
}

/// 加一个模组 jar。自己开一份文件，不和 `modjar` 抢锁。
pub fn add_jar(path: &Path) -> Result<(), String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let z = ZipArchive::new(BufReader::new(f)).map_err(|e| e.to_string())?;
    SOURCE.lock().unwrap_or_else(|e| e.into_inner()).jars.push(z);
    Ok(())
}

/// 专用服务器上没有的类。只有这两个：桥自己也用别的 `net.minecraft.client` 类登记界面和渲染器，那些两端都要有。
const CLIENT_ONLY: [&str; 2] = ["net.minecraft.client.Minecraft", "com.mojang.blaze3d.systems.RenderSystem"];
static DEDICATED: AtomicBool = AtomicBool::new(false);

/// 是专用服务器。装类之前说。
pub fn set_dedicated(on: bool) {
    DEDICATED.store(on, Ordering::Relaxed);
}

/// 类 `name`（点分隔）的字节。
pub fn bytes(name: &str) -> Option<Vec<u8>> {
    if DEDICATED.load(Ordering::Relaxed) && CLIENT_ONLY.contains(&name) {
        return None;
    }
    let path = format!("{}.class", name.replace('.', "/"));
    let mut s = SOURCE.lock().unwrap_or_else(|e| e.into_inner());
    if s.bridge.is_none() && embedded() {
        s.bridge = Some(ZipArchive::new(Cursor::new(BRIDGE)).expect("嵌进来的 bridge.zip 坏了"));
    }
    if let Some(b) = s.bridge.as_mut().and_then(|z| entry(z, &path)) {
        return Some(b);
    }
    if crate::select::reserved(&path) {
        return None;
    }
    s.jars.iter_mut().find_map(|z| entry(z, &path))
}

/// 各模组 jar 里叫 `name` 的资源（`META-INF/services/…` 这种），每个 jar 里有的各一份，按装的先后（compat-bridge-4：
/// 模组用 `java.util.ServiceLoader` 找自己的实现）。桥自己的类名下面的不给。
pub fn resources(name: &str) -> Vec<Vec<u8>> {
    if crate::select::reserved(name) {
        return Vec::new();
    }
    let mut s = SOURCE.lock().unwrap_or_else(|e| e.into_inner());
    s.jars.iter_mut().filter_map(|z| entry(z, name)).collect()
}

fn entry<R: Read + std::io::Seek>(z: &mut ZipArchive<R>, path: &str) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    z.by_name(path).ok()?.take(MAX_CLASS + 1).read_to_end(&mut b).ok()?;
    (b.len() as u64 <= MAX_CLASS).then_some(b)
}
