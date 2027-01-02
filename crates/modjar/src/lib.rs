//! 模组 jar（兼容桥第 1 层，openspec 变更 mod-registry，design.md D9，`specs/mod-resources`）。
//!
//! - [`Jars::scan`] 扫一个目录里的 `*.jar`：读 `META-INF/neoforge.mods.toml` 的 `[[mods]]` 下的 `modId`、`version`。
//!   不是 zip、没有 `neoforge.mods.toml` 的跳过并写警告；两个 jar 声明同一个 modId 时返回错误（报错里有两个文件名）。
//! - jar 只读 zip 的目录，用到哪个条目解压哪个，不整个读进内存。
//! - 命名空间就是 modId：`<ns>:<路径>` 的资源到 modId 为 `<ns>` 的 jar 里找。模组 jar 里 `assets/minecraft/` 下的文件不读
//!   （Non-Goals），[`Jars::read`] 对 `minecraft` 命名空间总是 None。
//! - 游戏启动时最先建一份装进全局（[`install`]，只能一次），之后用 [`get`] 取；没装过时 [`get`] 是空的。测试用
//!   `rmc-test-*` 临时目录建自己的，不装全局。
//! - 警告都走 `world::log::warn`（测试用 `world::log::Capture` 收）。

pub mod finders;
pub mod pack;

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use world::log::warn;

/// jar 里一个条目解压后最多多大（64 MiB）：模组的贴图、模型、声音都远小于这个。
pub const MAX_ENTRY: u64 = 64 << 20;

/// 模组自带、编进程序的资源（openspec 变更 polymorph-mod，design.md D1）：(名字, 内容)，名字和 jar 里的条目一样。
pub type Files = &'static [(&'static str, &'static [u8])];

/// 条目从哪读。
enum Source {
    /// zip 目录已经读好；条目用到时才解压。读的时候锁住（模组 jar 的条目不多，不按线程分读取器）。
    Zip(Mutex<zip::ZipArchive<BufReader<File>>>),
    Bundled(Files),
}

/// 一个模组 jar，或者一个模组自带的资源（[`Jars::add_bundled`]）。
pub struct ModJar {
    /// 文件名（`mcw-windows-2.4.3-mc26.3neoforge.jar`），报错和警告里用。自带的是 `<id>（自带）`。
    pub file_name: String,
    /// 自带的没有文件，是 `None`。
    pub path: Option<PathBuf>,
    /// `[[mods]]` 下第一个 `modId`。
    pub mod_id: String,
    /// 它自己的全部 `[[mods]]` 的 `modId`，头一个就是 `mod_id`。
    pub mod_ids: Vec<String>,
    /// `[[mods]]` 下第一个 `version`。
    pub version: String,
    source: Source,
    /// 全部条目名，按名字排序（不含目录）。
    names: Vec<String>,
}

impl ModJar {
    /// 打开 `path`，读 zip 目录和 `neoforge.mods.toml`。
    fn open(path: &Path) -> Result<Self, String> {
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let f = File::open(path).map_err(|e| format!("打不开模组 jar {file_name}：{e}"))?;
        let mut zip = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| format!("模组 jar {file_name} 不是有效的 zip：{e}"))?;
        let mut names: Vec<String> = zip.file_names().filter(|n| !n.ends_with('/')).map(str::to_string).collect();
        names.sort();
        let toml = {
            let mut e = zip.by_name("META-INF/neoforge.mods.toml").map_err(|_| format!("模组 jar {file_name} 里没有 META-INF/neoforge.mods.toml"))?;
            // 和 `read` 一样设上限：zip 头里写的大小不当真
            let mut s = String::new();
            (&mut e).take(MAX_ENTRY + 1).read_to_string(&mut s).map_err(|e| format!("模组 jar {file_name} 的 neoforge.mods.toml 读不出来：{e}"))?;
            if s.len() as u64 > MAX_ENTRY {
                return Err(format!("模组 jar {file_name} 的 neoforge.mods.toml 解压后超过 {} MiB", MAX_ENTRY >> 20));
            }
            s
        };
        let mods = parse_mods_toml(&toml);
        let mod_ids: Vec<String> = mods.iter().map(|m| m.0.clone()).collect();
        let Some((mod_id, mut version)) = mods.into_iter().next() else {
            return Err(format!("模组 jar {file_name} 的 neoforge.mods.toml 里没有 [[mods]] 的 modId"));
        };
        // NeoForge 把 `${file.jarVersion}` 换成 MANIFEST.MF 的 Implementation-Version（AppleSkin 就这样写，mod-client-ui）
        if version == "${file.jarVersion}" {
            if let Some(v) = zip.by_name("META-INF/MANIFEST.MF").ok().and_then(|e| {
                let mut s = String::new();
                e.take(MAX_ENTRY).read_to_string(&mut s).ok()?;
                manifest_impl_version(&s)
            }) {
                version = v;
            }
        }
        // 模组 jar 里 assets/minecraft/ 下的文件不读（design.md D9、Non-Goals），有就写一条警告
        let mc = names.partition_point(|n| n.as_str() < "assets/minecraft/");
        if let Some(first) = names.get(mc).filter(|n| n.starts_with("assets/minecraft/")) {
            let n = names[mc..].iter().take_while(|n| n.starts_with("assets/minecraft/")).count();
            warn(format!("模组 jar {file_name} 里有 {n} 个 assets/minecraft/ 下的文件（例如 {first}），不读"));
        }
        Ok(Self { file_name, path: Some(path.to_path_buf()), mod_id, mod_ids, version, source: Source::Zip(Mutex::new(zip)), names })
    }

    /// 这个 jar 带来的全部模组：自己的 [`Self::mod_ids`]，加上 `META-INF/jarjar/` 里带的 jar 的。
    pub fn all_mod_ids(&self) -> Vec<String> {
        let mut out = self.mod_ids.clone();
        for name in self.list(JAR_IN_JAR).iter().filter(|n| n.ends_with(".jar")) {
            if let Some(b) = self.read(name) {
                nested_mod_ids(b, 0, &mut out);
            }
        }
        out
    }

    /// 换成移植版的 id：移植版的名字和 jar 里写的不同时用。
    pub fn rename(&mut self, id: &str) {
        self.mod_id = id.to_owned();
        self.mod_ids[0] = id.to_owned();
    }

    fn bundled(id: &str, files: Files) -> Self {
        let mut names: Vec<String> = files.iter().map(|f| f.0.to_owned()).collect();
        names.sort();
        Self { file_name: format!("{id}（自带）"), path: None, mod_id: id.to_owned(), mod_ids: vec![id.to_owned()], version: String::new(), source: Source::Bundled(files), names }
    }

    /// 读 jar 里的条目 `name`（相对 jar 根目录，例如 `assets/mcwwindows/blockstates/oak_window.json`）；没有这个条目是 None。
    /// 解压后超过 [`MAX_ENTRY`] 的写警告、当作读不出来（jar 是不可信的数据：zip 头里写的大小不当真，防解压炸弹）。
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let zip = match &self.source {
            Source::Zip(z) => z,
            Source::Bundled(files) => return files.iter().find(|f| f.0 == name).map(|f| f.1.to_vec()),
        };
        let mut z = zip.lock().unwrap_or_else(|e| e.into_inner());
        let e = z.by_name(name).ok()?;
        let mut buf = Vec::with_capacity(e.size().min(MAX_ENTRY) as usize);
        match e.take(MAX_ENTRY + 1).read_to_end(&mut buf) {
            Ok(_) if buf.len() as u64 > MAX_ENTRY => {
                warn(format!("模组 jar {} 的 {name} 解压后超过 {} MiB，不读", self.file_name, MAX_ENTRY >> 20));
                None
            }
            Ok(_) => Some(buf),
            Err(err) => {
                warn(format!("模组 jar {} 的 {name} 读不出来：{err}", self.file_name));
                None
            }
        }
    }

    /// jar 里以 `prefix` 开头的全部条目名（不含目录本身），按名字排序。
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let start = self.names.partition_point(|n| n.as_str() < prefix);
        self.names[start..].iter().take_while(|n| n.starts_with(prefix)).cloned().collect()
    }
}

/// jar 里带着的 jar 放在这里（NeoForge 的 Jar-in-Jar）。
const JAR_IN_JAR: &str = "META-INF/jarjar/";

/// 带在别的 jar 里的 jar（内容是 `bytes`）的 modId，加进 `out`；它里面再带的也算，最多往里 4 层。
/// 里面的 jar 很多是普通的库，不是 zip、没有 `neoforge.mods.toml` 的不出声。
fn nested_mod_ids(bytes: Vec<u8>, depth: u32, out: &mut Vec<String>) {
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return };
    fn read(z: &mut zip::ZipArchive<std::io::Cursor<Vec<u8>>>, name: &str) -> Option<Vec<u8>> {
        let mut b = Vec::new();
        z.by_name(name).ok()?.take(MAX_ENTRY + 1).read_to_end(&mut b).ok()?;
        (b.len() as u64 <= MAX_ENTRY).then_some(b)
    }
    if let Some(toml) = read(&mut z, "META-INF/neoforge.mods.toml") {
        out.extend(parse_mods_toml(&String::from_utf8_lossy(&toml)).into_iter().map(|m| m.0));
    }
    if depth >= 3 {
        return;
    }
    let inner: Vec<String> = z.file_names().filter(|n| n.starts_with(JAR_IN_JAR) && n.ends_with(".jar")).map(str::to_owned).collect();
    for name in inner {
        if let Some(b) = read(&mut z, &name) {
            nested_mod_ids(b, depth + 1, out);
        }
    }
}

/// 一个目录里认出来的模组 jar，按文件名排序。
#[derive(Default)]
pub struct Jars {
    pub jars: Vec<Arc<ModJar>>,
}

impl Jars {
    /// 没有 jar。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 扫目录 `dir` 里的 `*.jar`（不进子目录）。目录不存在时当作空目录。坏 jar 跳过并写一条含文件名的警告；
    /// 两个 jar 的 modId 相同时返回错误，报错里含有两个文件名（NeoForge 对重复模组的处理）。
    pub fn scan(dir: &Path) -> Result<Self, String> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Ok(Self::empty()) };
        let mut paths: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jar")))
            .collect();
        paths.sort();
        let mut jars: Vec<Arc<ModJar>> = Vec::new();
        for p in paths {
            match ModJar::open(&p) {
                Ok(j) => {
                    if let Some(other) = jars.iter().find(|o| o.mod_id == j.mod_id) {
                        return Err(format!("模组 {} 有两个 jar：{} 和 {}（只能放一个）", j.mod_id, other.file_name, j.file_name));
                    }
                    jars.push(Arc::new(j));
                }
                Err(e) => warn(format!("{e}，跳过")),
            }
        }
        Ok(Self { jars })
    }

    /// 加进一个模组自带的资源，读法和 jar 一样。已经有这个模组的 jar 时换成自带的（移植是照它写的），写一条警告。
    pub fn add_bundled(&mut self, id: &str, files: Files) {
        self.jars.retain(|j| {
            let other = j.mod_id != id;
            if !other {
                warn(format!("模组 {id} 自带资源，不读 jar {}", j.file_name));
            }
            other
        });
        self.jars.push(Arc::new(ModJar::bundled(id, files)));
    }

    /// modId 为 `id` 的 jar；没有头一个 `modId` 是它的，再找写了几个 `[[mods]]`、里面有它的。
    pub fn by_mod(&self, id: &str) -> Option<&ModJar> {
        let any = || self.jars.iter().find(|j| j.mod_ids.iter().any(|m| m == id));
        self.jars.iter().find(|j| j.mod_id == id).or_else(any).map(Arc::as_ref)
    }

    /// 读命名空间 `ns` 的资源：到 modId 为 `ns` 的 jar 里读条目 `name`（相对 jar 根目录）；那里没有时，再到各模组自带的资源里找
    /// （系统电脑带着 `assets/computercraft/` 下的模型和贴图）。`ns` 是 `minecraft` 时是 None。
    pub fn read(&self, ns: &str, name: &str) -> Option<Vec<u8>> {
        if ns == "minecraft" {
            return None;
        }
        let bundled = || self.jars.iter().filter(|j| matches!(j.source, Source::Bundled(_))).find_map(|j| j.read(name));
        self.by_mod(ns).and_then(|j| j.read(name)).or_else(bundled)
    }

    /// 所有 jar 里 `data/<任意命名空间>/<dir>/` 下的 `.json` 文件，按 jar 的顺序、jar 里按名字排：
    /// (命名空间, `dir` 下面去掉 `.json` 的相对路径, 来自哪个 jar 的文件名, 内容)。例如 `dir` 是 `tags/block` 时，
    /// `data/minecraft/tags/block/mineable/axe.json` 是 (`minecraft`, `mineable/axe`, …)。数据文件不分是不是 `minecraft`
    /// 命名空间都读（只有 `assets/minecraft/` 不读）。
    pub fn data_files(&self, dir: &str) -> Vec<DataFile> {
        let dir = dir.trim_matches('/');
        let mut out = Vec::new();
        for j in &self.jars {
            for name in j.list("data/") {
                let Some((ns, rest)) = name["data/".len()..].split_once('/') else { continue };
                let Some(path) = rest.strip_prefix(dir).and_then(|r| r.strip_prefix('/')).and_then(|r| r.strip_suffix(".json")) else { continue };
                if let Some(bytes) = j.read(&name) {
                    out.push(DataFile { namespace: ns.to_string(), path: path.to_string(), jar: j.file_name.clone(), bytes });
                }
            }
        }
        out
    }

    /// 启动时检查（装好模组列表以后调）：
    /// - modId 不在 `mods`（游戏的模组列表里的 id）里的 jar：不读，写一条含文件名和 modId 的警告（还没有 Rust 实现）；
    /// - `wanted` 里（模组声明要从 jar 读资源：(modId, 移植时对照的版本)）找不到 jar 的：写一条含 modId 和版本的警告；
    /// - jar 的版本和对照的版本不同的：照样读，写一条含两个版本号的警告。
    ///
    /// 不在 `mods` 里的 jar 从表里拿掉，之后 [`Self::read`] 读不到它。
    pub fn check(&mut self, mods: &[&str], wanted: &[(&str, &str)]) {
        self.jars.retain(|j| {
            let ok = j.mod_ids.iter().any(|id| mods.contains(&id.as_str()));
            if !ok {
                warn(format!("模组 jar {} 的模组 {} 还没有移植（不在模组列表里），不读", j.file_name, j.mod_id));
            }
            ok
        });
        self.warn_wanted(wanted);
    }

    /// [`Self::check`] 的后一半：`wanted` 里找不到 jar、版本不同的写警告（不改表）。游戏启动时先用模组列表拿掉没移植的
    /// jar、装进全局，建好注册表知道了各模组对照的版本以后再调它。
    pub fn warn_wanted(&self, wanted: &[(&str, &str)]) {
        for &(id, version) in wanted {
            match self.by_mod(id) {
                None => warn(format!("模组 {id} 要从 jar 读资源，但 run/mods 里没有它的 jar（移植时对照的是 {version} 版）：没有模型、名字、配方、掉落")),
                Some(j) if j.version != version => {
                    warn(format!("模组 {id} 的 jar {} 是 {} 版，移植时对照的是 {version} 版，照样读", j.file_name, j.version))
                }
                Some(_) => {}
            }
        }
    }
}

/// [`Jars::data_files`] 的一项。
pub struct DataFile {
    pub namespace: String,
    pub path: String,
    pub jar: String,
    pub bytes: Vec<u8>,
}

/// MANIFEST.MF 里 `Implementation-Version: ` 的值。
fn manifest_impl_version(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix("Implementation-Version:")).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// 解析 `neoforge.mods.toml`：`[[mods]]` 表里的 (`modId`, `version`)，按出现顺序。只认 `key="value"` 这种写法
/// （手写的最小解析，design.md D9）。
pub fn parse_mods_toml(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // 当前 [[mods]] 表里读到的：(modId, version)
    let mut cur: Option<(Option<String>, Option<String>)> = None;
    let flush = |cur: &mut Option<(Option<String>, Option<String>)>, out: &mut Vec<(String, String)>| {
        if let Some((Some(id), v)) = cur.take() {
            out.push((id, v.unwrap_or_default()));
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            flush(&mut cur, &mut out);
            // 表头后面可以跟 # 注释（Carry On、Waddles 的 jar 写的是 `[[mods]] #mandatory`）
            if line.split('#').next().unwrap_or("").trim() == "[[mods]]" {
                cur = Some((None, None));
            }
            continue;
        }
        let Some(m) = cur.as_mut() else { continue };
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        // 值：双引号或单引号括起来的字符串，后面可以跟 # 注释
        let q = v.chars().next();
        let val = match q {
            Some(c @ ('"' | '\'')) => v[1..].split(c).next().unwrap_or("").to_string(),
            _ => continue,
        };
        match k.trim() {
            "modId" => m.0 = Some(val),
            "version" => m.1 = Some(val),
            _ => {}
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// 去掉 UTF-8 的 BOM（模组 jar 里有的 json 以 BOM 开头，serde_json 不认）。
pub fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)
}

static OFFICIAL: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();

/// 记下官方 jar 在哪，启动时在装模组之前给一次，后面给的不算。模组补的原版内容（vanilla-extra-mobs design.md D3）从里面读数据。
pub fn set_official(jar: Option<std::path::PathBuf>) {
    let _ = OFFICIAL.set(jar);
}

thread_local! {
    /// [`with_official`] 里这个线程打开着的官方 jar：外层是在不在里面，内层是打开了没有。
    static OPEN: RefCell<Option<Option<zip::ZipArchive<BufReader<File>>>>> = const { RefCell::new(None) };
    static OPENED: Cell<usize> = const { Cell::new(0) };
}

/// `f` 里这个线程读官方 jar 只打开一次，用到才打开，做完就关。官方 jar 有三万多个条目，每打开一次都要读一遍目录，
/// 一次要读好几回的（规则表：配方、战利品表、表里的标签）包在这里面。
pub fn with_official<R>(f: impl FnOnce() -> R) -> R {
    /// `f` 恐慌时也关掉。
    struct Close;
    impl Drop for Close {
        fn drop(&mut self) {
            OPEN.set(None);
        }
    }
    if OPEN.with_borrow(Option::is_some) {
        return f();
    }
    OPEN.set(Some(None));
    let _close = Close;
    f()
}

/// 这个线程去打开过几次官方 jar，没打开成的也算（测试看）。
pub fn official_opened() -> usize {
    OPENED.get()
}

/// 拿打开的官方 jar 做一件事。没有官方 jar、打不开时是 None。
fn official<R>(f: impl FnOnce(&mut zip::ZipArchive<BufReader<File>>) -> R) -> Option<R> {
    let open = || {
        OPENED.set(OPENED.get() + 1);
        zip::ZipArchive::new(BufReader::new(File::open(OFFICIAL.get()?.as_ref()?).ok()?)).ok()
    };
    OPEN.with_borrow_mut(|kept| match kept {
        Some(z) => {
            if z.is_none() {
                *z = open();
            }
            z.as_mut().map(f)
        }
        None => open().as_mut().map(f),
    })
}

/// 给没给过官方 jar 在哪（给的是"没有"也算给过）。
pub fn official_given() -> bool {
    OFFICIAL.get().is_some()
}

/// 官方 jar 里的这几个文件，次序和 `names` 一样，没有的是 None。没有官方 jar、打不开时整个是 None。
pub fn read_official(names: &[String]) -> Option<Vec<Option<Vec<u8>>>> {
    official(|z| {
        names
            .iter()
            .map(|n| {
                let mut b = Vec::new();
                z.by_name(n).ok()?.take(MAX_ENTRY + 1).read_to_end(&mut b).ok()?;
                (b.len() as u64 <= MAX_ENTRY).then_some(b)
            })
            .collect()
    })
}

/// 官方 jar 里以 `prefix` 开头的文件，按路径排。没有官方 jar、打不开时是 None。
pub fn list_official(prefix: &str) -> Option<Vec<String>> {
    let mut v: Vec<String> = official(|z| z.file_names().filter(|n| n.starts_with(prefix) && !n.ends_with('/')).map(str::to_string).collect())?;
    v.sort();
    Some(v)
}

static GLOBAL: std::sync::OnceLock<Jars> = std::sync::OnceLock::new();

/// 装上全局的模组 jar 表，只能一次；第二次返回错误。
pub fn install(j: Jars) -> Result<(), String> {
    GLOBAL.set(j).map_err(|_| "模组 jar 表已经装过一次，不能再装".to_string())
}

/// 全局的模组 jar 表；没装过时是空表。
pub fn get() -> &'static Jars {
    static EMPTY: Jars = Jars { jars: Vec::new() };
    GLOBAL.get().unwrap_or(&EMPTY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_reads_first_mods_table() {
        let t = "modLoader=\"javafml\"\nlicense='x'\n[[mods]]\nmodId=\"a_mod\" # 注释\nversion='1.2'\n[[dependencies.a_mod]]\nmodId=\"neoforge\"\nversion=\"[1,)\"\n";
        assert_eq!(parse_mods_toml(t), vec![("a_mod".to_string(), "1.2".to_string())]);
    }

    /// 表头后面带注释的也认（Waddles 0.15.0 的 jar 写的是 `[[mods]] #mandatory`）。
    #[test]
    fn toml_header_with_comment() {
        let t = "[[mods]] #mandatory\nmodId=\"waddles\"\nversion=\"0.15.0\"\n[[dependencies.waddles]] #optional\nmodId=\"neoforge\"\n";
        assert_eq!(parse_mods_toml(t), vec![("waddles".to_string(), "0.15.0".to_string())]);
    }

    /// 表头后面跟注释（Carry On 2.12.4 的写法）照样认；别的表头后面跟注释也照样不算。
    #[test]
    fn toml_header_with_comment_carryon() {
        let t = "modLoader = \"javafml\" #mandatory\n[[mods]] #mandatory\nmodId = \"carryon\" #mandatory\nversion = \"2.12.4\" #mandatory\n[[mixins]] # x\nconfig = \"a.json\"\n[[dependencies.carryon]] #optional\nmodId = \"neoforge\" #mandatory\n";
        assert_eq!(parse_mods_toml(t), vec![("carryon".to_string(), "2.12.4".to_string())]);
    }

    /// `version="${file.jarVersion}"` 换成 MANIFEST.MF 的 Implementation-Version（照 NeoForge）。
    #[test]
    fn jar_version_from_manifest() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rmc-test-modjar-ver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut z = zip::ZipWriter::new(File::create(dir.join("v.jar")).unwrap());
            let opt = zip::write::SimpleFileOptions::default();
            z.start_file("META-INF/neoforge.mods.toml", opt).unwrap();
            z.write_all(b"[[mods]]\nmodId=\"rmc_test_ver\"\nversion=\"${file.jarVersion}\"\n").unwrap();
            z.start_file("META-INF/MANIFEST.MF", opt).unwrap();
            z.write_all(b"Manifest-Version: 1.0\r\nImplementation-Version: 3.0.10+mc26.3\r\n").unwrap();
            z.finish().unwrap();
        }
        let j = Jars::scan(&dir).unwrap();
        assert_eq!(j.by_mod("rmc_test_ver").expect("应认出 jar").version, "3.0.10+mc26.3");
        drop(j);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 解压后超过 MAX_ENTRY 的条目不读（压缩后只有几十 KB 的一串 0，像解压炸弹），别的条目照读。
    #[test]
    fn oversized_entry_is_refused() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rmc-test-modjar-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut z = zip::ZipWriter::new(File::create(dir.join("big.jar")).unwrap());
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            z.start_file("META-INF/neoforge.mods.toml", opt).unwrap();
            z.write_all(b"[[mods]]\nmodId=\"rmc_test_big\"\nversion=\"1\"\n").unwrap();
            z.start_file("small.txt", opt).unwrap();
            z.write_all(b"ok").unwrap();
            z.start_file("big.bin", opt).unwrap();
            let chunk = vec![0u8; 1 << 20];
            for _ in 0..=(MAX_ENTRY >> 20) {
                z.write_all(&chunk).unwrap();
            }
            z.finish().unwrap();
        }
        let log = world::log::Capture::start();
        let j = Jars::scan(&dir).unwrap();
        let jar = j.by_mod("rmc_test_big").expect("应认出 jar");
        assert_eq!(jar.read("small.txt").as_deref(), Some(&b"ok"[..]));
        assert!(jar.read("big.bin").is_none());
        assert!(log.lines().iter().any(|l| l.contains("big.bin") && l.contains("big.jar")), "{:#?}", log.lines());
        drop(j);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `neoforge.mods.toml` 解压后超过 MAX_ENTRY 的 jar 跳过、写警告，不把它整个读进内存（统一审查第 2 轮 A11）。
    #[test]
    fn oversized_mods_toml_is_refused() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rmc-test-modjar-bigtoml-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut z = zip::ZipWriter::new(File::create(dir.join("bigtoml.jar")).unwrap());
            let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            z.start_file("META-INF/neoforge.mods.toml", opt).unwrap();
            z.write_all(b"[[mods]]\nmodId=\"rmc_test_bigtoml\"\nversion=\"1\"\n").unwrap();
            let chunk = vec![b' '; 1 << 20];
            for _ in 0..=(MAX_ENTRY >> 20) {
                z.write_all(&chunk).unwrap();
            }
            z.finish().unwrap();
        }
        let log = world::log::Capture::start();
        let j = Jars::scan(&dir).unwrap();
        assert!(j.by_mod("rmc_test_bigtoml").is_none(), "这个 jar 应跳过");
        assert!(log.lines().iter().any(|l| l.contains("bigtoml.jar") && l.contains("neoforge.mods.toml")), "{:#?}", log.lines());
        drop(j);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// jar 里有 assets/minecraft/ 下的文件：写一条含 jar 名和文件名的警告，`Jars::read` 照旧不读。
    #[test]
    fn minecraft_assets_warned() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rmc-test-modjar-mc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut z = zip::ZipWriter::new(File::create(dir.join("mc.jar")).unwrap());
            let opt = zip::write::SimpleFileOptions::default();
            z.start_file("META-INF/neoforge.mods.toml", opt).unwrap();
            z.write_all(b"[[mods]]\nmodId=\"rmc_test_mc\"\nversion=\"1\"\n").unwrap();
            z.start_file("assets/minecraft/textures/block/stone.png", opt).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        let log = world::log::Capture::start();
        let j = Jars::scan(&dir).unwrap();
        assert!(log.lines().iter().any(|l| l.contains("mc.jar") && l.contains("assets/minecraft/textures/block/stone.png")), "{:#?}", log.lines());
        assert!(j.read("minecraft", "assets/minecraft/textures/block/stone.png").is_none());
        drop(j);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bom_is_stripped() {
        assert_eq!(strip_bom(b"\xEF\xBB\xBF{}"), b"{}");
        assert_eq!(strip_bom(b"{}"), b"{}");
    }
}
