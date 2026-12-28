//! 模组目录里的模组文件（Windows 上是 `<id>.dll`，openspec 变更 mod-dll）：先从文件里读说明书（`modapi::plugin::stamp`），
//! 对得上的才装进来。

use modapi::plugin::{ANCHOR, ENGINE, ENTRY, Entry, MAGIC, Plugin, STAMP};
use std::path::{Path, PathBuf};

/// 模组文件的后缀。
pub const EXT: &str = std::env::consts::DLL_EXTENSION;

/// 一个对得上这份引擎的模组文件。
#[derive(Clone, Debug)]
pub struct ModFile {
    pub path: PathBuf,
    pub id: String,
    pub deps: Vec<String>,
    /// 自己的编号。
    build: String,
    /// 直接连着的别的模组文件：（id，编号）。它们也要是同一次编译的。
    links: Vec<(String, String)>,
}

/// 读 `path` 的说明书。不是模组文件、是给别的引擎编的，返回错误。
pub fn read(path: &Path) -> Result<ModFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读不了：{e}"))?;
    let stamp = memchr::memmem::find(&bytes, MAGIC.as_bytes())
        .and_then(|at| bytes[at..].get(..STAMP))
        .and_then(|s| std::str::from_utf8(s.split(|b| *b == 0).next()?).ok())
        .ok_or("不是本游戏的模组文件")?;
    let value = |name: &str| stamp.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).unwrap_or_default();
    let list = |name: &str| value(name).split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let id = value("id").to_owned();
    if value("engine") != ENGINE {
        return Err(format!("模组 {id} 不是和这个游戏同一次编译出来的，换成和游戏同一版的"));
    }
    let links = list("links").iter().filter_map(|l| l.split_once(':')).map(|(id, b)| (id.to_owned(), b.to_owned())).collect();
    Ok(ModFile { path: path.to_owned(), id, deps: list("deps"), build: value("build").to_owned(), links })
}

/// 目录里给这份引擎编的模组文件，按文件名。别的写一条警告，不算。连着的模组文件对不对得上还没比（[`mismatched`]）。
pub fn list(dir: &Path) -> Vec<ModFile> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXT))).collect();
    paths.sort();
    let mut out: Vec<ModFile> = Vec::new();
    for p in paths {
        match read(&p) {
            Ok(m) => match out.iter().find(|o| o.id == m.id) {
                Some(first) => skip(&p, &format!("模组 {} 已经有 {}", m.id, first.path.display())),
                None => out.push(m),
            },
            Err(e) => skip(&p, &e),
        }
    }
    out
}

/// 目录里全部能用的模组文件，按文件名。不能用的写一条警告，不算。
pub fn scan(dir: &Path) -> Vec<ModFile> {
    let mut out = list(dir);
    // 去掉一个以后再看，连着它的由查依赖的去报错
    while let Some((f, id)) = mismatched(&out.iter().collect::<Vec<_>>()) {
        skip(&f.path, &format!("它和 {id}.{EXT} 不是同一次编译出来的，两个都换成和游戏同一版的"));
        let path = f.path.clone();
        out.retain(|o| o.path != path);
    }
    out
}

/// `files` 里连着的模组文件不是同一次编译的：第一个这样的，和它连着的那个的 id。连着的不在这里时不算，由查依赖的去报错。
pub fn mismatched<'a>(files: &[&'a ModFile]) -> Option<(&'a ModFile, &'a str)> {
    files.iter().find_map(|f| {
        let bad = f.links.iter().find(|(id, want)| files.iter().any(|o| o.id == *id && o.build != *want))?;
        Some((*f, bad.0.as_str()))
    })
}

fn skip(p: &Path, why: &str) {
    world::log::warn(format!("模组文件 {} 没有装：{why}", p.display()));
}

/// 装进来，一直留到进程结束：模组的函数和静态数据都在里面。
pub fn open(f: &ModFile) -> Result<Plugin, String> {
    // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR 要绝对路径
    let path = std::path::absolute(&f.path).map_err(|e| e.to_string())?;
    // SAFETY: 说明书对得上，是和这份引擎一起编出来的模组；它装进来时不跑自己的代码
    let lib = unsafe { load(&path) }.map_err(|e| e.to_string())?;
    // SAFETY: 这个名字只由 `modapi::export_mod!` 导出，类型就是 `Entry`；引擎的编号一样，调用约定和布局也一样
    let entry = unsafe { lib.get::<Entry>(ENTRY.as_bytes()) }.map(|f| *f).map_err(|e| e.to_string());
    std::mem::forget(lib);
    let handed = entry?();
    if !std::ptr::eq(handed.anchor, &ANCHOR) {
        return Err("这个程序没有连引擎的动态库，装不了模组文件".into());
    }
    if handed.plugin.def.id != f.id {
        return Err(format!("里面的模组是 {}，不是 {}", handed.plugin.def.id, f.id));
    }
    Ok(handed.plugin)
}

#[cfg(windows)]
unsafe fn load(path: &Path) -> Result<libloading::Library, libloading::Error> {
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library};
    // SAFETY: 由调用方保证
    unsafe { Library::load_with_flags(path, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR) }.map(Into::into)
}

#[cfg(not(windows))]
unsafe fn load(path: &Path) -> Result<libloading::Library, libloading::Error> {
    // SAFETY: 由调用方保证
    unsafe { libloading::Library::new(path) }
}
