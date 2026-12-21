//! 文件系统（core.filesystem.FileSystem + MountWrapper + WritableFileMount + JarMount）：
//! 根目录挂电脑自己的硬盘（<世界>/computercraft/computer/<编号>/），"rom" 挂编进程序的只读 ROM。
//! 报错的文字和原版一样（"/路径: No such file" 这种）。

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

include!(concat!(env!("OUT_DIR"), "/rom.rs"));

pub const NO_SUCH_FILE: &str = "No such file";
pub const NOT_A_DIRECTORY: &str = "Not a directory";
pub const NOT_A_FILE: &str = "Not a file";
pub const ACCESS_DENIED: &str = "Access denied";
pub const FILE_EXISTS: &str = "File exists";
pub const CANNOT_WRITE_TO_DIRECTORY: &str = "Cannot write to directory";
pub const OUT_OF_SPACE: &str = "Out of space";
/// MountConstants.MINIMUM_FILE_SIZE：每个文件、目录至少占这么多。
const MIN_SIZE: u64 = 500;
/// 电脑硬盘的容量（Config.computerSpaceLimit）。
pub const CAPACITY: u64 = 1_000_000;

/// ROM 里的文件和目录（JarMount）。
struct Rom {
    files: BTreeMap<&'static str, &'static [u8]>,
    dirs: BTreeSet<String>,
}

static ROM_TREE: std::sync::LazyLock<Rom> = std::sync::LazyLock::new(|| {
    let mut files = BTreeMap::new();
    let mut dirs = BTreeSet::new();
    dirs.insert(String::new());
    for (name, data) in ROM {
        // bios.lua 不在 rom 挂载里（单独读）
        let Some(rel) = name.strip_prefix("rom/") else { continue };
        files.insert(rel, *data);
        let mut d = rel;
        while let Some(i) = d.rfind('/') {
            d = &d[..i];
            dirs.insert(d.to_string());
        }
    }
    Rom { files, dirs }
});

pub fn bios() -> &'static [u8] {
    ROM.iter().find(|(n, _)| *n == "bios.lua").map(|f| f.1).unwrap_or(b"")
}

/// FileSystem.sanitizePath。
pub fn sanitize(path: &str, wildcards: bool) -> String {
    let special: &[char] = if wildcards { &['"', ':', '<', '>', '|'] } else { &['"', '*', ':', '<', '>', '?', '|'] };
    let clean: String = path.replace('\\', "/").chars().filter(|&c| c as u32 >= 32 && !special.contains(&c)).collect();
    let mut out: Vec<String> = Vec::new();
    for part in clean.split('/') {
        let mut part = part.trim().to_string();
        if part.chars().count() > 255 {
            part = part.chars().take(255).collect::<String>().trim().to_string();
        }
        if part == ".." {
            if out.is_empty() || out.last().is_some_and(|l| l == "..") {
                out.push("..".into());
            } else {
                out.pop();
            }
        } else if part.is_empty() || part.starts_with('.') && part.chars().all(|c| c == '.' || c == ' ') {
            continue;
        } else {
            out.push(part);
        }
    }
    out.join("/")
}

pub fn get_dir(path: &str) -> String {
    let path = sanitize(path, true);
    if path.is_empty() {
        return "..".into();
    }
    let last = path.rfind('/');
    if path[last.map_or(0, |i| i + 1)..] == *".." {
        return path + "/..";
    }
    last.map_or(String::new(), |i| path[..i].to_string())
}

pub fn get_name(path: &str) -> String {
    let path = sanitize(path, true);
    if path.is_empty() {
        return "root".into();
    }
    path.rfind('/').map_or(path.clone(), |i| path[i + 1..].to_string())
}

pub fn combine(path: &str, child: &str) -> String {
    let (p, c) = (sanitize(path, true), sanitize(child, true));
    if p.is_empty() {
        c
    } else if c.is_empty() {
        p
    } else {
        sanitize(&format!("{p}/{c}"), true)
    }
}

/// FileSystem.contains（不分大小写）。
fn contains(a: &str, b: &str) -> bool {
    let (a, b) = (sanitize(a, false).to_lowercase(), sanitize(b, false).to_lowercase());
    if b == ".." || b.starts_with("../") {
        false
    } else {
        b == a || a.is_empty() || b.starts_with(&format!("{a}/"))
    }
}

fn err(path: &str, msg: &str) -> String {
    format!("/{path}: {msg}")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Hdd,
    Rom,
}

/// 打开的文件。
pub enum Handle {
    File(std::fs::File),
    Rom(std::io::Cursor<&'static [u8]>),
}

impl Handle {
    pub fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Handle::File(f) => f.read(buf),
            Handle::Rom(c) => c.read(buf),
        }
    }

    pub fn pos(&mut self) -> u64 {
        match self {
            Handle::File(f) => f.stream_position().unwrap_or(0),
            Handle::Rom(c) => c.position(),
        }
    }

    pub fn size(&mut self) -> u64 {
        match self {
            Handle::File(f) => f.metadata().map_or(0, |m| m.len()),
            Handle::Rom(c) => c.get_ref().len() as u64,
        }
    }

    pub fn seek(&mut self, to: i64) -> Result<u64, ()> {
        if to < 0 {
            return Err(());
        }
        match self {
            Handle::File(f) => f.seek(SeekFrom::Start(to as u64)).map_err(|_| ()),
            Handle::Rom(c) => {
                c.set_position(to as u64);
                Ok(to as u64)
            }
        }
    }
}

pub struct Fs {
    root: PathBuf,
    /// 已用空间（WritableFileMount.usedSpace），第一次用时量。
    used: Option<u64>,
}

impl Fs {
    pub fn new(root: PathBuf) -> Self {
        Self { root, used: None }
    }

    fn real(&self, local: &str) -> PathBuf {
        if local.is_empty() { self.root.clone() } else { self.root.join(local) }
    }

    fn measure(p: &std::path::Path) -> u64 {
        let mut n = MIN_SIZE;
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                let m = e.metadata();
                if m.as_ref().is_ok_and(|m| m.is_dir()) {
                    n += Self::measure(&e.path());
                } else {
                    n += m.map_or(0, |m| m.len()).max(MIN_SIZE);
                }
            }
        }
        n
    }

    fn used(&mut self) -> u64 {
        if self.used.is_none() {
            self.used = Some(if self.root.exists() { Self::measure(&self.root) } else { MIN_SIZE });
        }
        self.used.unwrap()
    }

    fn remaining(&mut self) -> u64 {
        (CAPACITY + MIN_SIZE).saturating_sub(self.used())
    }

    /// 写之前记账（WritableFileMount 的 CountingChannel.write）：写到 end 为止，原来 size 大。
    pub fn charge(&mut self, size: u64, end: u64) -> Result<(), &'static str> {
        let extra = end as i64 - size.max(MIN_SIZE) as i64;
        if extra > 0 {
            let now = self.used() + extra as u64;
            if now > CAPACITY + MIN_SIZE {
                return Err(OUT_OF_SPACE);
            }
            self.used = Some(now);
        }
        Ok(())
    }

    /// getMount：路径属于哪个挂载、挂载里的路径。
    fn mount(&self, path: &str) -> Result<(Which, String), String> {
        if contains("rom", path) {
            let p = sanitize(path, false);
            return Ok((Which::Rom, p.get(4..).unwrap_or("").to_string()));
        }
        if contains("", path) {
            return Ok((Which::Hdd, sanitize(path, false)));
        }
        Err(err(&sanitize(path, false), "Invalid Path"))
    }

    fn full(w: Which, local: &str) -> String {
        match w {
            Which::Hdd => local.to_string(),
            Which::Rom if local.is_empty() => "rom".into(),
            Which::Rom => format!("rom/{local}"),
        }
    }

    fn rom_exists(local: &str) -> bool {
        ROM_TREE.files.contains_key(local) || ROM_TREE.dirs.contains(local)
    }

    pub fn exists(&self, path: &str) -> Result<bool, String> {
        let (w, l) = self.mount(path)?;
        Ok(match w {
            Which::Rom => Self::rom_exists(&l),
            Which::Hdd => l.is_empty() || self.real(&l).exists(),
        })
    }

    pub fn is_dir(&self, path: &str) -> Result<bool, String> {
        let (w, l) = self.mount(path)?;
        Ok(match w {
            Which::Rom => ROM_TREE.dirs.contains(&l),
            Which::Hdd => l.is_empty() || self.real(&l).is_dir(),
        })
    }

    pub fn is_read_only(&self, path: &str) -> Result<bool, String> {
        Ok(self.mount(path)?.0 == Which::Rom)
    }

    pub fn drive(&self, path: &str) -> Result<&'static str, String> {
        Ok(match self.mount(path)?.0 {
            Which::Rom => "rom",
            Which::Hdd => "hdd",
        })
    }

    pub fn list(&self, path: &str) -> Result<Vec<String>, String> {
        let path = sanitize(path, false);
        let (w, l) = self.mount(&path)?;
        let mut out = Vec::new();
        match w {
            Which::Rom => {
                if !Self::rom_exists(&l) {
                    return Err(err(&path, NO_SUCH_FILE));
                }
                if !ROM_TREE.dirs.contains(&l) {
                    return Err(err(&path, NOT_A_DIRECTORY));
                }
                let pre = if l.is_empty() { String::new() } else { format!("{l}/") };
                let child = |n: &str| n.strip_prefix(&pre).filter(|r| !r.is_empty() && !r.contains('/')).map(str::to_string);
                out.extend(ROM_TREE.files.keys().filter_map(|n| child(n)));
                out.extend(ROM_TREE.dirs.iter().filter_map(|n| child(n)));
            }
            Which::Hdd => {
                let r = self.real(&l);
                if !l.is_empty() && !r.exists() {
                    return Err(err(&path, NO_SUCH_FILE));
                }
                if !l.is_empty() && !r.is_dir() {
                    return Err(err(&path, NOT_A_DIRECTORY));
                }
                if let Ok(rd) = std::fs::read_dir(&r) {
                    out.extend(rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()));
                }
                // 挂在这里的别的挂载
                if path.is_empty() {
                    out.push("rom".into());
                }
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn size(&self, path: &str) -> Result<u64, String> {
        let (w, l) = self.mount(path)?;
        let full = Self::full(w, &l);
        match w {
            Which::Rom => {
                if let Some(f) = ROM_TREE.files.get(l.as_str()) {
                    Ok(f.len() as u64)
                } else if ROM_TREE.dirs.contains(&l) {
                    Ok(0)
                } else {
                    Err(err(&full, NO_SUCH_FILE))
                }
            }
            Which::Hdd => match std::fs::metadata(self.real(&l)) {
                Ok(m) => Ok(if m.is_dir() { 0 } else { m.len() }),
                Err(_) if l.is_empty() => Ok(0),
                Err(_) => Err(err(&full, NO_SUCH_FILE)),
            },
        }
    }

    /// (修改时间, 创建时间, 大小, 是目录)，毫秒。
    pub fn attributes(&self, path: &str) -> Result<(i64, i64, u64, bool), String> {
        let (w, l) = self.mount(path)?;
        let full = Self::full(w, &l);
        match w {
            Which::Rom => {
                if let Some(f) = ROM_TREE.files.get(l.as_str()) {
                    Ok((0, 0, f.len() as u64, false))
                } else if ROM_TREE.dirs.contains(&l) {
                    Ok((0, 0, 0, true))
                } else {
                    Err(err(&full, NO_SUCH_FILE))
                }
            }
            Which::Hdd => {
                let ms = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
                match std::fs::metadata(self.real(&l)) {
                    Ok(m) => Ok((ms(m.modified()), ms(m.created()), if m.is_dir() { 0 } else { m.len() }, m.is_dir())),
                    Err(_) if l.is_empty() => Ok((0, 0, 0, true)),
                    Err(_) => Err(err(&full, NO_SUCH_FILE)),
                }
            }
        }
    }

    pub fn make_dir(&mut self, path: &str) -> Result<(), String> {
        let (w, l) = self.mount(path)?;
        let full = Self::full(w, &l);
        if w == Which::Rom {
            return Err(err(&full, ACCESS_DENIED));
        }
        let r = self.real(&l);
        if r.exists() {
            return if r.is_dir() { Ok(()) } else { Err(err(&full, FILE_EXISTS)) };
        }
        // 要新建几层
        let mut n = 0;
        let mut p = r.as_path();
        while !p.exists() && p != self.root {
            n += 1;
            match p.parent() {
                Some(q) => p = q,
                None => break,
            }
        }
        if self.remaining() < n * MIN_SIZE {
            return Err(err(&full, OUT_OF_SPACE));
        }
        std::fs::create_dir_all(&r).map_err(|_| err(&full, ACCESS_DENIED))?;
        self.used = Some(self.used() + n * MIN_SIZE);
        Ok(())
    }

    pub fn delete(&mut self, path: &str) -> Result<(), String> {
        let (w, l) = self.mount(path)?;
        let full = Self::full(w, &l);
        if w == Which::Rom || l.is_empty() {
            return Err(err(&full, ACCESS_DENIED));
        }
        let r = self.real(&l);
        if r.exists() {
            let freed = if r.is_dir() { Self::measure(&r) } else { r.metadata().map_or(0, |m| m.len()).max(MIN_SIZE) };
            let res = if r.is_dir() { std::fs::remove_dir_all(&r) } else { std::fs::remove_file(&r) };
            res.map_err(|_| err(&full, ACCESS_DENIED))?;
            self.used = Some(self.used().saturating_sub(freed).max(MIN_SIZE));
        }
        Ok(())
    }

    pub fn move_(&mut self, from: &str, to: &str) -> Result<(), String> {
        let (from, to) = (sanitize(from, false), sanitize(to, false));
        if self.is_read_only(&from)? || self.is_read_only(&to)? {
            return Err(ACCESS_DENIED.into());
        }
        if !self.exists(&from)? {
            return Err(NO_SUCH_FILE.into());
        }
        if self.exists(&to)? {
            return Err(FILE_EXISTS.into());
        }
        if contains(&from, &to) {
            return Err("Can't move a directory inside itself".into());
        }
        // 都在硬盘上（rom 只读，上面已经拦掉）
        let (dst, src) = (self.real(&to), self.real(&from));
        if let Some(p) = dst.parent()
            && !p.exists()
        {
            self.make_dir(&get_dir(&to))?;
        }
        std::fs::rename(&src, &dst).map_err(|_| err(&from, ACCESS_DENIED))
    }

    pub fn copy(&mut self, from: &str, to: &str) -> Result<(), String> {
        let (from, to) = (sanitize(from, false), sanitize(to, false));
        if self.is_read_only(&to)? {
            return Err(err(&to, ACCESS_DENIED));
        }
        if !self.exists(&from)? {
            return Err(err(&from, NO_SUCH_FILE));
        }
        if self.exists(&to)? {
            return Err(err(&to, FILE_EXISTS));
        }
        if contains(&from, &to) {
            return Err(err(&from, "Can't copy a directory inside itself"));
        }
        self.copy_rec(&from, &to, 0)
    }

    fn copy_rec(&mut self, from: &str, to: &str, depth: u32) -> Result<(), String> {
        if !self.exists(from)? {
            return Ok(());
        }
        if depth >= 128 {
            return Err("Too many directories to copy".into());
        }
        if self.is_dir(from)? {
            self.make_dir(to)?;
            for c in self.list(from)? {
                self.copy_rec(&combine(from, &c), &combine(to, &c), depth + 1)?;
            }
            Ok(())
        } else {
            let data = self.read_all(from)?;
            let mut h = self.open_write(to, false, true)?;
            self.write_to(&mut h, to, &data)
        }
    }

    pub fn read_all(&self, path: &str) -> Result<Vec<u8>, String> {
        let mut h = self.open_read(path)?;
        let mut v = Vec::new();
        match &mut h {
            Handle::File(f) => f.read_to_end(&mut v).map_err(|_| err(&sanitize(path, false), ACCESS_DENIED))?,
            Handle::Rom(c) => c.read_to_end(&mut v).unwrap_or(0),
        };
        Ok(v)
    }

    pub fn open_read(&self, path: &str) -> Result<Handle, String> {
        let (w, l) = self.mount(path)?;
        let full = Self::full(w, &l);
        match w {
            Which::Rom => match ROM_TREE.files.get(l.as_str()) {
                Some(f) => Ok(Handle::Rom(std::io::Cursor::new(*f))),
                None if ROM_TREE.dirs.contains(&l) => Err(err(&full, NOT_A_FILE)),
                None => Err(err(&full, NO_SUCH_FILE)),
            },
            Which::Hdd => {
                let r = self.real(&l);
                if l.is_empty() || r.is_dir() {
                    return Err(err(&full, NOT_A_FILE));
                }
                std::fs::File::open(&r).map(Handle::File).map_err(|_| err(&full, if r.exists() { ACCESS_DENIED } else { NO_SUCH_FILE }))
            }
        }
    }

    /// 打开来写：append = 接着写；create = 没有就建（w / a），不然要已经有（r+）；truncate 见 w。
    pub fn open_write(&mut self, path: &str, append: bool, create: bool) -> Result<Handle, String> {
        self.open_write_ext(path, append, create, create && !append, false)
    }

    pub fn open_write_ext(&mut self, path: &str, append: bool, create: bool, truncate: bool, _read: bool) -> Result<Handle, String> {
        let (w, l) = self.mount(path)?;
        let full = Self::full(w, &l);
        if w == Which::Rom {
            return Err(err(&full, ACCESS_DENIED));
        }
        let r = self.real(&l);
        if l.is_empty() || r.is_dir() {
            return Err(err(&full, if create { CANNOT_WRITE_TO_DIRECTORY } else { NOT_A_FILE }));
        }
        if create {
            let dir = get_dir(&l);
            if !dir.is_empty() && !r.exists() {
                self.make_dir(&dir)?;
            }
        }
        let existed = r.exists();
        if !existed {
            if !create {
                return Err(err(&full, NO_SUCH_FILE));
            }
            if self.remaining() < MIN_SIZE {
                return Err(err(&full, OUT_OF_SPACE));
            }
            self.used = Some(self.used() + MIN_SIZE);
        } else if truncate {
            let old = r.metadata().map_or(0, |m| m.len());
            self.used = Some(self.used().saturating_sub(old.max(MIN_SIZE)) + MIN_SIZE);
        }
        if !self.root.exists() {
            let _ = std::fs::create_dir_all(&self.root);
        }
        let f = std::fs::OpenOptions::new().read(true).write(true).create(create).truncate(truncate).open(&r).map_err(|_| err(&full, ACCESS_DENIED))?;
        let mut h = Handle::File(f);
        if append {
            let n = h.size();
            let _ = h.seek(n as i64);
        }
        Ok(h)
    }

    /// 往打开的文件里写（记账）。
    pub fn write_to(&mut self, h: &mut Handle, path: &str, data: &[u8]) -> Result<(), String> {
        let Handle::File(f) = h else { return Err(ACCESS_DENIED.into()) };
        let size = f.metadata().map_or(0, |m| m.len());
        let pos = f.stream_position().unwrap_or(0);
        self.charge(size, pos + data.len() as u64).map_err(|e| if path.is_empty() { e.to_string() } else { err(&sanitize(path, false), e) })?;
        f.write_all(data).map_err(|e| e.to_string())
    }

    pub fn free_space(&mut self, path: &str) -> Result<u64, String> {
        Ok(match self.mount(path)?.0 {
            Which::Rom => 0,
            Which::Hdd => self.remaining(),
        })
    }

    pub fn capacity(&self, path: &str) -> Result<Option<u64>, String> {
        Ok(match self.mount(path)?.0 {
            Which::Rom => None,
            Which::Hdd => Some(CAPACITY),
        })
    }
}
