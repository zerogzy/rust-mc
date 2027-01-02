//! 数据包（openspec 变更 vanilla-commands，design.md D6）：世界存档 `datapacks/` 里的目录和 zip、装上的模组 jar 和其他文件来源。
//!
//! 照原版 26.3 `server/packs/{PathPackResources,FilePackResources}`、`packs/repository/FolderRepositorySource`。
//! 改动：不读 overlay。启用、停用的名单在 `sim::commands::packs`。
//! 里面的东西当不可信的数据：只读列出来的名字，不跟符号链接，一个条目最多 [`MAX_FILE`]。

use crate::ModJar;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use world::Identifier;
use world::log::warn;

/// 一个文件解压后最多多大。
pub const MAX_FILE: u64 = 1 << 20;
/// 目录最多往里走几层、一个包最多几个文件。
const MAX_DEPTH: usize = 32;
const MAX_FILES: usize = 100_000;

enum Files {
    Dir(PathBuf),
    Zip(Mutex<zip::ZipArchive<BufReader<File>>>),
    Jar(&'static ModJar),
    Pack(Arc<dyn world::PackFiles>),
}

/// 一个数据包。
pub struct Pack {
    /// 文件名或目录名，日志里用。
    pub name: String,
    files: Files,
    /// 全部文件，相对包的根目录，用 `/` 分开，按名字排序。
    names: Vec<String>,
}

impl Pack {
    pub fn open_at(at: &world::PackAt) -> Result<Self, String> {
        match at {
            world::PackAt::Path(path) => Self::open(path),
            world::PackAt::Files(f) => {
                debug_assert!(f.names().is_sorted());
                Ok(Self { name: f.name().to_owned(), files: Files::Pack(f.clone()), names: f.names().to_vec() })
            }
        }
    }

    /// 打开一个目录或者 zip（jar）。
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (files, mut names) = if path.is_dir() {
            let mut names = Vec::new();
            walk(path, "", 0, &mut names).map_err(|e| format!("数据包 {name} 读不出来：{e}"))?;
            (Files::Dir(path.to_path_buf()), names)
        } else {
            let f = File::open(path).map_err(|e| format!("打不开数据包 {name}：{e}"))?;
            let zip = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| format!("数据包 {name} 不是有效的 zip：{e}"))?;
            let names = zip.file_names().filter(|n| !n.ends_with('/')).map(str::to_string).collect();
            (Files::Zip(Mutex::new(zip)), names)
        };
        names.sort();
        Ok(Self { name, files, names })
    }

    /// 装上的模组 jar。
    pub fn of_mod(jar: &'static ModJar) -> Self {
        Self { name: jar.file_name.clone(), files: Files::Jar(jar), names: jar.list("data/") }
    }

    /// 目录 `dir` 里的全部数据包：(文件名, 路径)，按名字排序；没有 `pack.mcmeta` 的跳过。目录不存在时没有。
    pub fn datapack_paths(dir: &Path) -> Vec<(String, PathBuf)> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir() || p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))).collect();
        paths.sort();
        let mut out = Vec::new();
        for path in paths {
            match Self::open(&path) {
                Ok(p) if p.has("pack.mcmeta") => out.push((p.name, path)),
                Ok(p) => warn(format!("datapacks 里的 {} 没有 pack.mcmeta，跳过", p.name)),
                Err(e) => warn(format!("{e}，跳过")),
            }
        }
        out
    }

    /// 是不是模组 jar（写法是 1.21.1 的）。
    pub fn is_mod(&self) -> bool {
        matches!(self.files, Files::Jar(_))
    }

    /// 包里列出了这个文件。和读失败分开，避免误用低优先级的同名文件。
    pub fn has(&self, name: &str) -> bool {
        self.names.binary_search_by(|n| n.as_str().cmp(name)).is_ok()
    }

    /// 读一个文件；没有这个文件、太大、读不出来是 None。
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        // 只读列出来的名字：不会拼出包外面的路径
        if !self.has(name) {
            return None;
        }
        let load = |r: &mut dyn Read| {
            let mut buf = Vec::new();
            r.take(MAX_FILE + 1).read_to_end(&mut buf).map(|_| buf).map_err(|e| e.to_string())
        };
        let read = match &self.files {
            Files::Dir(d) => File::open(d.join(name)).map_err(|e| e.to_string()).and_then(|mut f| load(&mut f)),
            Files::Zip(z) => {
                let mut z = z.lock().unwrap_or_else(|e| e.into_inner());
                z.by_name(name).map_err(|e| e.to_string()).and_then(|mut f| load(&mut f))
            }
            Files::Jar(j) => j.read(name).ok_or_else(|| "读不出来".to_string()),
            Files::Pack(f) => f.read(name).ok_or_else(|| "读不出来".to_string()),
        };
        match read {
            Ok(b) if b.len() as u64 > MAX_FILE => {
                warn(format!("数据包 {} 的 {name} 超过 {} MiB，不读", self.name, MAX_FILE >> 20));
                None
            }
            Ok(b) => Some(b),
            Err(e) => {
                warn(format!("数据包 {} 的 {name} 读不出来：{e}", self.name));
                None
            }
        }
    }

    /// `data/<命名空间>/<kind>/` 下面扩展名是 `ext` 的文件：(完整 id, 文件名)（`FileToIdConverter.listMatchingResources`）。
    /// 名字不合格的跳过。
    pub fn data<'a>(&'a self, kind: &str, ext: &'a str) -> impl Iterator<Item = (String, String)> + 'a {
        let kind = format!("{kind}/");
        self.names.iter().filter_map(move |name| {
            let (ns, rest) = name.strip_prefix("data/")?.split_once('/')?;
            let path = rest.strip_prefix(&kind)?.strip_suffix(ext)?;
            let id = format!("{ns}:{path}");
            if Identifier::try_parse(&id).is_none() {
                warn(format!("数据包 {} 的文件名 {name} 不合格，跳过", self.name));
                return None;
            }
            Some((id, name.clone()))
        })
    }
}

fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        if depth >= MAX_DEPTH || out.len() >= MAX_FILES {
            return Err(std::io::Error::other("目录太深，或者文件太多"));
        }
        let Ok(name) = e.file_name().into_string() else { continue };
        // file_type 不跟符号链接：链接既不是目录也不是文件，跳过
        let kind = e.file_type()?;
        if kind.is_dir() {
            walk(&e.path(), &format!("{prefix}{name}/"), depth + 1, out)?;
        } else if kind.is_file() {
            out.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}
