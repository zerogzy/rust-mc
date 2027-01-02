// 参考 Horizon 833aa39ae crates/horizon-assets/src/resource_source.rs 的 indexed、subdirectory、stays_inside。
// 参考 NeoForge 26.3 4dfee609 src/main/java/net/neoforged/neoforge/resource/JarContentsPackResources.java。
// 改动：复用 ModJar 和 PackFiles，索引只列相对文件名，叠加层按 26.3 从 jar 根目录读。

use crate::ModJar;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use world::PackFiles;

fn valid(name: &str) -> bool {
    !name.contains([':', '\0', '\\']) && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

// 照 26.3 FileUtil.normalizeResourcePath 规范化包目录，不能退到 jar 根目录之外。
fn normalize_directory(directory: &str) -> Option<String> {
    if directory.starts_with(['/', '\\']) || directory.contains([':', '\0']) {
        return None;
    }
    let mut parts = Vec::new();
    for part in directory.trim_end_matches('/').split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

// 只规范化登记的目录，jar 条目仍按原名检查和读取。
fn entries(jar: &ModJar, prefix: &str) -> Vec<String> {
    let start = jar.names.partition_point(|n| n.as_str() < prefix);
    let mut names = Vec::new();
    for entry in &jar.names[start..] {
        let Some(name) = entry.strip_prefix(prefix) else { break };
        if valid(name) {
            names.push(name.to_owned());
        } else {
            world::log::warn_once(format!("模组 jar {} 的文件名 {entry:?} 不合格，跳过", jar.file_name));
        }
    }
    names
}

/// 模组 jar 里的一个目录。
pub struct JarDir {
    jar: Arc<ModJar>,
    name: String,
    prefix: String,
    names: Vec<String>,
}

impl JarDir {
    pub fn new(jar: Arc<ModJar>, directory: &str) -> Self {
        let Some(dir) = normalize_directory(directory) else {
            world::log::warn(format!("模组 jar {} 的目录 {directory:?} 不合格", jar.file_name));
            return Self { name: format!("{}/{directory}", jar.file_name), jar, prefix: String::new(), names: Vec::new() };
        };
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let name = if dir.is_empty() { jar.file_name.clone() } else { format!("{}/{dir}", jar.file_name) };
        let names = entries(&jar, &prefix);
        Self { jar, name, prefix, names }
    }
}

impl PackFiles for JarDir {
    fn name(&self) -> &str {
        &self.name
    }

    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.names.binary_search_by(|n| n.as_str().cmp(name)).ok()?;
        self.jar.read(&format!("{}{name}", self.prefix))
    }

    fn names_overlay(&self, overlay: &str) -> Vec<String> {
        if !valid(overlay) {
            return Vec::new();
        }
        entries(&self.jar, &format!("{overlay}/"))
    }

    fn read_overlay(&self, overlay: &str, name: &str) -> Option<Vec<u8>> {
        if !valid(overlay) || !valid(name) {
            return None;
        }
        self.jar.read(&format!("{overlay}/{name}"))
    }
}

/// 现场生成的文件，交出去以后只读。
pub struct GeneratedPack {
    name: String,
    files: BTreeMap<String, Vec<u8>>,
    names: OnceLock<Vec<String>>,
}

impl GeneratedPack {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), files: BTreeMap::new(), names: OnceLock::new() }
    }

    pub fn with(mut self, name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        let name = name.into();
        if !valid(&name) {
            world::log::warn(format!("包 {} 的文件名 {name:?} 不合格，跳过", self.name));
            return self;
        }
        self.files.insert(name, bytes.into());
        self.names.take();
        self
    }
}

impl PackFiles for GeneratedPack {
    fn name(&self) -> &str {
        &self.name
    }

    fn names(&self) -> &[String] {
        self.names.get_or_init(|| self.files.keys().cloned().collect())
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.files.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::PackAt;

    #[test]
    fn jar_directory_boundary() {
        let jar = Arc::new(ModJar::bundled("test", &[("packs/ab/b", b"b"), ("packs/a/z", b"z"), ("packs/a/a", b"a")]));
        for dir in ["packs/a", "packs/a/", "packs/a///", "packs//a", "./packs/a", "packs/x/../a", r"packs\a"] {
            let p = JarDir::new(jar.clone(), dir);
            assert_eq!(p.name(), format!("{}/packs/a", jar.file_name));
            assert_eq!(p.names(), ["a", "z"]);
            assert_eq!(p.read("a").unwrap(), b"a");
            assert_eq!(p.read("b"), None);
            assert_eq!(p.read("../ab/b"), None);
        }
        let missing = JarDir::new(jar.clone(), "packs/missing");
        assert!(missing.names().is_empty());
        assert_eq!(missing.read("a"), None);
        assert_eq!(JarDir::new(jar, "").read("packs/ab/b").unwrap(), b"b");
    }

    #[test]
    fn invalid_jar_directory() {
        let log = world::log::Capture::start();
        let jar = Arc::new(ModJar::bundled("bad-dir", &[("a/file", b"x")]));
        for dir in ["../a", "/a", "/", r"\a", "x:/../a", "x\0/../a"] {
            let p = JarDir::new(jar.clone(), dir);
            assert!(p.names().is_empty());
            assert_eq!(p.read("file"), None);
            assert!(log.has(&format!("{} 的目录 {dir:?} 不合格", jar.file_name)));
        }
    }

    #[test]
    fn jar_overlay_names() {
        let log = world::log::Capture::start();
        let jar = Arc::new(ModJar::bundled("overlay", &[
            ("packs/a/layer/local", b"x"), ("packs/a/bad//file", b"x"), ("packs/a/../bad", b"x"),
            ("layer/z", b"z"), ("layer/assets/a", b"a"), ("layer2/b", b"b"), ("layer/./bad", b"x"),
        ]));
        let p = JarDir::new(jar, "packs/a");
        assert_eq!(p.names(), ["layer/local"]);
        assert!(log.has("bad//file"));
        assert!(log.has("../bad"));
        assert_eq!(p.names_overlay("layer"), ["assets/a", "z"]);
        assert!(log.has("layer/./bad"));
        assert_eq!(p.read_overlay("layer", "assets/a").unwrap(), b"a");
        assert_eq!(p.read_overlay("layer", "local"), None);
    }

    #[test]
    fn generated_overlay_names() {
        let p = GeneratedPack::new("test").with("layer/z", b"z").with("layer2/b", b"b").with("layer/assets/a", b"a");
        assert_eq!(p.names_overlay("layer"), ["assets/a", "z"]);
        assert_eq!(p.read_overlay("layer", "assets/a").unwrap(), b"a");
    }

    #[test]
    fn generated_names() {
        let log = world::log::Capture::start();
        let p = GeneratedPack::new("test").with("z", b"z");
        assert_eq!(p.names(), ["z"]);
        let mut p = p.with("a", b"a").with("z", b"new");
        for bad in ["", "/a", "a/", "a//b", "a/./b", "a/../b", "a\\b", "a:b", "a\0b"] {
            p = p.with(bad, b"x");
            assert_eq!(p.read(bad), None);
            assert!(log.has(&format!("包 test 的文件名 {bad:?} 不合格")));
        }
        assert_eq!(p.names(), ["a", "z"]);
        assert_eq!(p.read("z").unwrap(), b"new");
    }

    #[test]
    fn generated_data_file_limit() {
        let limit = crate::pack::MAX_FILE as usize;
        let p = GeneratedPack::new("test").with("data/a", vec![0; limit]).with("data/b", vec![0; limit + 1]);
        let pack = crate::pack::Pack::open_at(&PackAt::Files(Arc::new(p))).unwrap();
        assert_eq!(pack.read("data/a").unwrap().len(), limit);
        assert_eq!(pack.read("data/b"), None);
    }

    #[test]
    fn generated_cache_key() {
        let pack = |name: &str, data: &str| PackAt::Files(Arc::new(GeneratedPack::new("test").with(name, data)));
        let a = pack("data/a", "1");
        assert_eq!(a, pack("data/a", "1"));
        assert_ne!(a, pack("data/b", "1"));
        assert_ne!(a, pack("data/a", "2"));
        assert_eq!(pack("assets/a", "1"), pack("assets/a", "2"));
    }
}
