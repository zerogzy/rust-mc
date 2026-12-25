//! 数据包：zip、jar 或目录。只当数据读，只看 `data/` 下面。

use crate::block::identifier;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 单个文件最多读这么大。
const MAX_FILE: u64 = 64 << 20;

pub struct Pack {
    path: PathBuf,
    /// `data/` 开头的文件，排好序。
    files: Vec<String>,
    source: Source,
}

enum Source {
    Zip(Mutex<zip::ZipArchive<BufReader<File>>>),
    Dir,
}

impl Pack {
    pub fn open(path: &Path) -> Result<Pack, String> {
        let fail = |e: &dyn std::fmt::Display| format!("打不开数据包 {}：{e}", path.display());
        let (mut files, source) = if path.is_dir() {
            let mut files = Vec::new();
            walk(&path.join("data"), "data", &mut files).map_err(|e| fail(&e))?;
            (files, Source::Dir)
        } else {
            let zip = zip::ZipArchive::new(BufReader::new(File::open(path).map_err(|e| fail(&e))?)).map_err(|e| fail(&e))?;
            let files = zip.file_names().filter(|n| n.starts_with("data/") && !n.ends_with('/')).map(String::from).collect();
            (files, Source::Zip(Mutex::new(zip)))
        };
        files.sort();
        Ok(Pack { path: path.to_path_buf(), files, source })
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
            Source::Dir => File::open(self.path.join(name)).map_err(|e| e.to_string())?.take(MAX_FILE + 1).read_to_end(&mut out),
            Source::Zip(zip) => {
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
        format!("{} 的 {name}", self.path.display())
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
