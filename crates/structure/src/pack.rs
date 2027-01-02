//! 数据包：zip、jar、目录或包内文件。只当数据读，只看 `data/` 下面。

use crate::block::identifier;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// 不在磁盘上单独成文件的包。名字相对包根目录，用斜杠分开。
/// 交出后文件名和内容保持不变，结构缓存和地形指纹都依赖这一点。
pub trait PackFiles: Send + Sync {
    /// 日志里的名字。
    fn name(&self) -> &str;
    /// 排好序的全部文件名。
    fn names(&self) -> &[String];
    fn read(&self, name: &str) -> Option<Vec<u8>>;
    /// 叠加层里的文件名，按名字排序，相对叠加层根目录。
    fn names_overlay(&self, overlay: &str) -> Vec<String> {
        let prefix = format!("{overlay}/");
        self.names().iter().filter_map(|n| n.strip_prefix(&prefix)).map(str::to_owned).collect()
    }
    fn read_overlay(&self, overlay: &str, name: &str) -> Option<Vec<u8>> {
        self.read(&format!("{overlay}/{name}"))
    }
}

/// 一个包在哪。
#[derive(Clone)]
pub enum PackAt {
    Path(PathBuf),
    Files(Arc<dyn PackFiles>),
}

impl From<PathBuf> for PackAt {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

impl std::fmt::Debug for PackAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(p) => std::fmt::Debug::fmt(p, f),
            Self::Files(files) => f.debug_tuple("Files").field(&files.name()).finish(),
        }
    }
}

impl PartialEq for PackAt {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Path(a), Self::Path(b)) => a == b,
            (Self::Files(a), Self::Files(b)) => {
                // 重新列包时可能拿到另一份相同的文件。先比名字，最后才解压数据。
                Arc::ptr_eq(a, b)
                    || (a.names() == b.names() && a.names().iter().filter(|n| n.starts_with("data/")).all(|n| a.read(n) == b.read(n)))
            }
            _ => false,
        }
    }
}

impl Eq for PackAt {}

/// 单个文件最多读这么大。
const MAX_FILE: u64 = 64 << 20;

pub struct Pack {
    /// `data/` 开头的文件，排好序。
    files: Vec<String>,
    source: Source,
}

enum Source {
    Zip(PathBuf, Mutex<zip::ZipArchive<BufReader<File>>>),
    Dir(PathBuf),
    Files(Arc<dyn PackFiles>),
}

impl Pack {
    pub fn open_at(at: &PackAt) -> Result<Self, String> {
        match at {
            PackAt::Path(path) => Self::open(path),
            PackAt::Files(source) => {
                debug_assert!(source.names().is_sorted());
                let files = source.names().iter().filter(|n| n.starts_with("data/")).cloned().collect();
                Ok(Self { files, source: Source::Files(source.clone()) })
            }
        }
    }

    pub fn open(path: &Path) -> Result<Pack, String> {
        let fail = |e: &dyn std::fmt::Display| format!("打不开数据包 {}：{e}", path.display());
        let (mut files, source) = if path.is_dir() {
            let mut files = Vec::new();
            walk(&path.join("data"), "data", &mut files).map_err(|e| fail(&e))?;
            (files, Source::Dir(path.to_owned()))
        } else {
            let zip = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(|e| fail(&e))?)).map_err(|e| fail(&e))?;
            let files = zip.file_names().filter(|n| n.starts_with("data/") && !n.ends_with('/')).map(String::from).collect();
            (files, Source::Zip(path.to_owned(), Mutex::new(zip)))
        };
        files.sort();
        Ok(Pack { files, source })
    }

    /// `data/<命名空间>/<kind>/<路径>.<ext>` 的全部文件：(id, 文件名)。
    pub(crate) fn list(&self, kind: &str, ext: &str) -> Vec<(String, &str)> {
        let parse = |name: &str| {
            let (ns, rest) = name.strip_prefix("data/")?.split_once('/')?;
            let path = rest.strip_prefix(kind)?.strip_prefix('/')?.strip_suffix(ext)?.strip_suffix('.')?;
            identifier(&format!("{ns}:{path}"))
        };
        self.files.iter().filter_map(|n| Some((parse(n)?, n.as_str()))).collect()
    }

    /// 包里有没有结构集（`worldgen/structure_set`）。只看文件名，不读文件。
    pub fn has_structure_sets(&self) -> bool {
        !self.list("worldgen/structure_set", "json").is_empty()
    }

    pub(crate) fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let n = match &self.source {
            Source::Files(files) => {
                out = files.read(name).ok_or("读不出来")?;
                Ok(out.len())
            }
            Source::Dir(path) => File::open(path.join(name)).map_err(|e| e.to_string())?.take(MAX_FILE + 1).read_to_end(&mut out),
            Source::Zip(_, zip) => {
                let mut zip = zip.lock().unwrap_or_else(|e| e.into_inner());
                zip.by_name(name).map_err(|e| e.to_string())?.take(MAX_FILE + 1).read_to_end(&mut out)
            }
        };
        match n.map_err(|e| e.to_string())? as u64 {
            n if n > MAX_FILE => Err(format!("超过 {} MB", MAX_FILE >> 20)),
            _ => Ok(out),
        }
    }

    /// 警告里写的文件位置。
    pub(crate) fn describe(&self, name: &str) -> String {
        match &self.source {
            Source::Dir(path) | Source::Zip(path, _) => format!("{} 的 {name}", path.display()),
            Source::Files(files) => format!("{} 的 {name}", files.name()),
        }
    }
}

/// 不跟符号链接，不会绕圈。
fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else { continue };
        let name = format!("{prefix}/{name}");
        match entry.file_type()? {
            t if t.is_dir() => walk(&entry.path(), &name, out)?,
            t if t.is_file() => out.push(name),
            _ => {}
        }
    }
    Ok(())
}
