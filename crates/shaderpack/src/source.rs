//! 光影包的文件：文件夹、zip、内存三种来源，读进来以后都一样。

use crate::{Result, err};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// 解压和读文件夹的上限（design.md D3）：包是不可信的数据。
const MAX_FILE: u64 = 256 << 20;
const MAX_TOTAL: u64 = 1 << 30;
const MAX_FILES: usize = 20_000;

/// 一个包的全部文件。路径相对 `shaders/`，用 `/` 分隔，例如 `world0/final.fsh`。
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub name: String,
    files: BTreeMap<String, Vec<u8>>,
}

impl Source {
    /// 文件夹（里面有 `shaders/`）或 zip。包名是文件名。
    pub fn open(path: &Path) -> Result<Source> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let files = if path.is_dir() { read_dir(path)? } else { read_zip(path)? };
        Ok(Source { name, files })
    }

    pub fn from_files<S: Into<String>, B: Into<Vec<u8>>>(name: &str, files: impl IntoIterator<Item = (S, B)>) -> Source {
        Source { name: name.into(), files: files.into_iter().map(|(p, b)| (p.into(), b.into())).collect() }
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(|b| b.as_slice())
    }

    /// 按 UTF-8 读，坏字节换成替换符，去掉 BOM，换行统一成 `\n`。
    pub fn text(&self, path: &str) -> Option<String> {
        let b = self.get(path)?;
        Some(String::from_utf8_lossy(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).replace("\r\n", "\n").replace('\r', "\n"))
    }

    /// 按 ISO-8859-1 读（properties 文件，照 Iris）。
    pub fn latin1(&self, path: &str) -> Option<String> {
        Some(self.get(path)?.iter().map(|&b| b as char).collect::<String>().replace("\r\n", "\n").replace('\r', "\n"))
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(|s| s.as_str())
    }

    pub fn has_dir(&self, dir: &str) -> bool {
        let prefix = format!("{dir}/");
        self.files.range(prefix.clone()..).next().is_some_and(|(k, _)| k.starts_with(&prefix))
    }

    /// 内容的哈希：和来源是文件夹还是 zip、包叫什么无关。
    pub fn hash(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        for (p, b) in &self.files {
            h.update((p.len() as u64).to_le_bytes());
            h.update(p);
            h.update((b.len() as u64).to_le_bytes());
            h.update(b);
        }
        h.finalize().into()
    }
}

fn read_dir(path: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let root = path.join("shaders");
    if !root.is_dir() {
        return err(format!("{} 里没有 shaders 目录", path.display()));
    }
    let mut files = BTreeMap::new();
    let mut total = 0;
    let mut todo = vec![(root, String::new())];
    while let Some((dir, prefix)) = todo.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| crate::Error(format!("读不了 {}：{e}", dir.display())))?;
        for e in entries.flatten() {
            // 不跟着链接走：可能指到包外面
            let Ok(ty) = e.file_type() else { continue };
            let rel = format!("{prefix}{}", e.file_name().to_string_lossy());
            if ty.is_dir() {
                todo.push((e.path(), rel + "/"));
            } else if ty.is_file() {
                let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                total += len;
                if len > MAX_FILE || total > MAX_TOTAL || files.len() >= MAX_FILES {
                    return err(format!("{} 太大", path.display()));
                }
                let b = std::fs::read(e.path()).map_err(|x| crate::Error(format!("读不了 {}：{x}", e.path().display())))?;
                files.insert(rel, b);
            }
        }
    }
    Ok(files)
}

fn read_zip(path: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let bad = |e: &dyn std::fmt::Display| crate::Error(format!("读不了 {}：{e}", path.display()));
    let f = std::fs::File::open(path).map_err(|e| bad(&e))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| bad(&e))?;
    if z.len() > MAX_FILES {
        return err(format!("{} 的文件太多", path.display()));
    }
    // 只收安全的相对路径；`shaders` 可以在外面多套几层目录，取最浅的那个
    let safe = |n: &str| -> Option<String> {
        let n = n.replace('\\', "/");
        let ok = !n.starts_with('/') && !n.contains(':') && n.split('/').all(|p| p != ".." && p != ".");
        ok.then_some(n)
    };
    let names: Vec<Option<String>> = (0..z.len()).map(|i| z.name_for_index(i).and_then(safe)).collect();
    let root = names
        .iter()
        .flatten()
        .filter_map(|n| if n.starts_with("shaders/") { Some(0) } else { n.find("/shaders/").map(|i| i + 1) }.map(|i| &n[..i + 8]))
        .min_by_key(|r| (r.matches('/').count(), r.to_string()));
    let Some(root) = root.map(|r| r.to_string()) else {
        return err(format!("{} 里没有 shaders 目录", path.display()));
    };
    let mut files = BTreeMap::new();
    let mut total = 0u64;
    for (i, n) in names.iter().enumerate() {
        let Some(rel) = n.as_deref().and_then(|n| n.strip_prefix(root.as_str())) else { continue };
        if rel.is_empty() || rel.ends_with('/') {
            continue;
        }
        let e = z.by_index(i).map_err(|e| bad(&e))?;
        let mut b = Vec::new();
        // 头里写的大小不可信，按真读出来的算
        e.take(MAX_FILE + 1).read_to_end(&mut b).map_err(|e| bad(&e))?;
        total += b.len() as u64;
        if b.len() as u64 > MAX_FILE || total > MAX_TOTAL {
            return err(format!("{} 太大", path.display()));
        }
        files.insert(rel.to_string(), b);
    }
    Ok(files)
}
