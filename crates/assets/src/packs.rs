//! 资源包（openspec 变更 texture-packs-out，design.md D1、D2）。规则照原版 26.3 的 `FolderRepositorySource`、`PackFormat`、
//! `PackCompatibility`、`OverlayMetadataSection`。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use serde_json::Value;

/// 资源包格式：(大号, 小号)。
pub type Format = (u32, u32);

/// 26.3 的资源包格式（`SharedConstants.RESOURCE_PACK_FORMAT_MAJOR`、`_MINOR`）。
pub const CURRENT: Format = (97, 1);
/// 这个格式以前没有小号（`PackFormat.lastPreMinorVersion`）。
const LAST_PRE_MINOR: u32 = 64;
/// 官方资源（带着各模组的）在选中列表里的编号。
pub const VANILLA: &str = "vanilla";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Compat {
    TooOld,
    TooNew,
    Unknown,
    Compatible,
}

impl Compat {
    /// `PackCompatibility.forVersion`。
    fn of((min, max): (Format, Format)) -> Self {
        if min.0 == i32::MAX as u32 {
            Self::Unknown
        } else if max < CURRENT {
            Self::TooOld
        } else if CURRENT < min {
            Self::TooNew
        } else {
            Self::Compatible
        }
    }

    /// 翻译键 `pack.incompatible.<这个>`；兼容的没有。
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::TooOld => Some("old"),
            Self::TooNew => Some("new"),
            Self::Unknown => Some("unknown"),
            Self::Compatible => None,
        }
    }
}

enum Source {
    Files(Arc<dyn world::PackFiles>),
    Dir(PathBuf),
    /// 第一次读时才打开：只是列在界面里的包不占着文件，用户还能删。
    Zip(PathBuf, Mutex<Option<zip::ZipArchive<std::fs::File>>>),
}

impl Source {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        if name.split(['/', '\\']).any(|p| p.is_empty() || p == "." || p == ".." || p.contains(':')) {
            return None;
        }
        match self {
            Self::Files(files) => files.read(name),
            Self::Dir(root) => std::fs::read(root.join(name)).ok(),
            Self::Zip(path, open) => {
                let mut open = open.lock().unwrap_or_else(|e| e.into_inner());
                if open.is_none() {
                    *open = Some(zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?);
                }
                let mut entry = open.as_mut()?.by_name(name).ok()?;
                let mut out = Vec::new();
                entry.read_to_end(&mut out).ok()?;
                Some(out)
            }
        }
    }
}

pub struct Pack {
    /// `file/<文件名>`。
    pub id: String,
    /// 文件名。
    pub title: String,
    /// `pack.mcmeta` 里的说明（文本组件）。
    pub description: Value,
    pub compat: Compat,
    /// 用得上的叠加层，后面的盖前面的。
    overlays: Vec<String>,
    source: Source,
}

impl std::fmt::Debug for Pack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}（{:?}，叠加层 {:?}）", self.id, self.compat, self.overlays)
    }
}

impl Pack {
    pub fn open_at(at: &world::PackAt) -> Result<Option<Self>, String> {
        match at {
            world::PackAt::Path(path) => Self::open(path),
            world::PackAt::Files(files) => {
                debug_assert!(files.names().is_sorted());
                Self::from_source(files.name().to_owned(), Source::Files(files.clone()))
            }
        }
    }

    /// 打开一个包。`Ok(None)`：不是资源包；`Err`：像是资源包，但是坏了。
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        let Some(title) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return Ok(None) };
        let source = if path.is_dir() {
            if !path.join("pack.mcmeta").is_file() {
                return Ok(None);
            }
            Source::Dir(path.to_path_buf())
        } else if path.is_file() && title.ends_with(".zip") {
            Source::Zip(path.to_path_buf(), Mutex::new(None))
        } else {
            return Ok(None);
        };
        Self::from_source(title, source)
    }

    fn from_source(title: String, source: Source) -> Result<Option<Self>, String> {
        let Some(meta) = source.read("pack.mcmeta") else { return Err("没有 pack.mcmeta，或者打不开".into()) };
        let meta: Value = serde_json::from_slice(modjar::strip_bom(&meta)).map_err(|e| format!("pack.mcmeta 不是 JSON：{e}"))?;
        let section = &meta["pack"];
        let Some(description) = section.get("description").cloned() else { return Err("pack.mcmeta 里没有 pack.description".into()) };
        let compat = match formats(section, "supported_formats", true, false) {
            Ok(r) => Compat::of(r),
            Err(why) => {
                world::log::warn(format!("资源包 {title} 的格式写错了，当成不知道是哪个版本的：{why}"));
                Compat::Unknown
            }
        };
        let overlays = match meta.get("overlays") {
            Some(o) => overlays(o)?,
            None => Vec::new(),
        };
        // 列表里的包不占着文件
        if let Source::Zip(_, open) = &source {
            *open.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        Ok(Some(Self { id: format!("file/{title}"), title, description, compat, overlays, source }))
    }

    /// 包里的文件，`name` 从包的根目录算（`assets/minecraft/…`）；叠加层在根目录上面。
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let overlay = |o: &String| match &self.source {
            Source::Files(files) => files.read_overlay(o, name),
            source => source.read(&format!("{o}/{name}")),
        };
        self.overlays.iter().rev().find_map(overlay).or_else(|| self.source.read(name))
    }

    /// `pack.png`。
    pub fn icon(&self) -> Option<crate::Rgba> {
        crate::decode_png(&self.source.read("pack.png")?).ok()
    }
}

/// 文件夹里的资源包，按编号排。坏了的打一条警告、不列。
pub fn discover(dir: &Path) -> Vec<Arc<Pack>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match Pack::open(&e.path()) {
            Ok(Some(p)) => out.push(Arc::new(p)),
            Ok(None) => {}
            Err(why) => world::log::warn(format!("资源包 {} 读不了：{why}", e.file_name().to_string_lossy())),
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// `Codec.INT`：小数去掉零头。
fn int(v: &Value) -> Result<i64, String> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).ok_or_else(|| format!("{v} 不是数"))
}

/// `PackFormat.BOTTOM_CODEC`、`TOP_CODEC`：一个数，或者 [大号, 小号]。
fn format(v: &Value, minor: u32) -> Result<Format, String> {
    let part = |v: &Value| u32::try_from(int(v)?).map_err(|_| format!("{v} 是负数"));
    match v.as_array().map(Vec::as_slice) {
        None => Ok((part(v)?, minor)),
        Some([a]) => Ok((part(a)?, minor)),
        Some([a, b, ..]) => Ok((part(a)?, part(b)?)),
        Some([]) => Err("格式是空的".into()),
    }
}

/// `InclusiveRange.codec`：一个数、[小, 大]，或者 {min_inclusive, max_inclusive}。
fn range(v: &Value) -> Result<(i64, i64), String> {
    let (a, b) = match v {
        Value::Array(l) if l.len() == 2 => (int(&l[0])?, int(&l[1])?),
        Value::Object(m) => {
            let get = |k: &str| m.get(k).ok_or_else(|| format!("少了 {k}")).and_then(int);
            (get("min_inclusive")?, get("max_inclusive")?)
        }
        _ => (int(v)?, int(v)?),
    };
    if a <= b { Ok((a, b)) } else { Err(format!("范围 {a} 到 {b} 反了")) }
}

/// `PackFormat.IntermediaryFormat.validate`。`old`：旧写法的字段名；`main`：有没有 `pack_format` 字段；`require_old`：旧写法必须在。
fn formats(v: &Value, old: &str, main: bool, require_old: bool) -> Result<(Format, Format), String> {
    let min = v.get("min_format").map(|f| format(f, 0)).transpose()?;
    let max = v.get("max_format").map(|f| format(f, i32::MAX as u32)).transpose()?;
    let supported = v.get(old).map(range).transpose()?;
    let pack_format = if main { v.get("pack_format").map(int).transpose()? } else { None };
    let last = LAST_PRE_MINOR as i64;
    // validatePackFormatForRange
    let inside = |a: i64, b: i64| match pack_format {
        Some(f) if f < a || f > b => Err(format!("pack_format {f} 不在 {a} 到 {b} 里")),
        Some(f) if f < 15 => Err("支持多个版本的包不能低于 15".to_string()),
        _ => Ok(()),
    };
    match (min, max, supported) {
        (Some(_), None, _) | (None, Some(_), _) => Err("min_format 和 max_format 要一起写".into()),
        (_, _, None) if require_old => Err(format!("少了 {old}")),
        (Some(min), Some(max), _) if min > max => Err("min_format 比 max_format 大".into()),
        (Some(min), Some(max), supported) if min.0 > LAST_PRE_MINOR && !require_old => {
            if supported.is_some() {
                return Err(format!("格式 {} 起不再写 {old}", last + 1));
            }
            inside(min.0 as i64, max.0 as i64)?;
            Ok((min, max))
        }
        (Some(min), Some(max), supported) => {
            let (a, b) = supported.ok_or_else(|| format!("格式 {} 要写 {old}", min.0))?;
            if a != min.0 as i64 || (b != max.0 as i64 && b != last) {
                return Err(format!("{old} 和 min_format、max_format 对不上"));
            }
            if main && pack_format.is_none() {
                return Err("少了 pack_format".into());
            }
            inside(min.0 as i64, max.0 as i64)?;
            Ok((min, max))
        }
        (None, None, Some((_, b))) if b > last => Err("少了 min_format 和 max_format".into()),
        (None, None, Some((a, b))) => {
            if main && pack_format.is_none() {
                return Err("少了 pack_format".into());
            }
            inside(a, b)?;
            let f = |n: i64| u32::try_from(n).map(|n| (n, 0)).map_err(|_| format!("{n} 是负数"));
            Ok((f(a)?, f(b)?))
        }
        (None, None, None) => match pack_format {
            Some(f) if f > last => Err("少了 min_format 和 max_format".into()),
            Some(f) => u32::try_from(f).map(|n| ((n, 0), (n, 0))).map_err(|_| format!("{f} 是负数")),
            None => Err("没写是哪个版本的".into()),
        },
    }
}

/// `OverlayMetadataSection.overlaysForVersion`：用得上的叠加层。
fn overlays(v: &Value) -> Result<Vec<String>, String> {
    let entries = v.get("entries").and_then(Value::as_array).ok_or("overlays 里没有 entries")?;
    // effectiveMinMajorVersion 最小的那个
    let mut lowest = i64::MAX;
    for e in entries {
        let min = e.get("min_format").map(|f| format(f, 0)).transpose()?.map(|f| f.0 as i64);
        let old = e.get("formats").map(range).transpose()?.map(|r| r.0);
        lowest = lowest.min(min.unwrap_or(i64::MAX)).min(old.unwrap_or(i64::MAX));
    }
    let mut out = Vec::new();
    for e in entries {
        let dir = e.get("directory").and_then(Value::as_str).ok_or("叠加层少了 directory")?;
        if dir.is_empty() || !dir.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) || dir.chars().all(|c| c == '.') {
            return Err(format!("叠加层的目录名 {dir:?} 不能用"));
        }
        if ["min_format", "max_format", "formats"].iter().all(|k| e.get(k).is_none()) {
            world::log::warn(format!("叠加层 {dir} 没写给哪些版本用，跳过"));
            continue;
        }
        let (min, max) = formats(e, "formats", false, lowest <= LAST_PRE_MINOR as i64).map_err(|why| format!("叠加层 {dir}：{why}"))?;
        if (min..=max).contains(&CURRENT) {
            out.push(dir.to_string());
        }
    }
    Ok(out)
}

/// 选中的包。官方资源（和模组的）夹在中间。
#[derive(Clone, Default, Debug)]
pub struct Selection {
    /// 盖在官方资源上面的，最上面的在最前。
    pub above: Vec<Arc<Pack>>,
    /// 排在官方资源下面的：只有官方没有的文件才轮得到。
    pub below: Vec<Arc<Pack>>,
}

/// 一个文件从哪一层来，小的在上面。
type Layer = usize;

impl Selection {
    /// 照编号排好的次序（最上面的在最前，`vanilla` 是官方资源）从 `found` 里挑。
    pub fn pick(ids: &[String], found: &[Arc<Pack>]) -> Self {
        let at = ids.iter().position(|i| i == VANILLA).unwrap_or(ids.len());
        let take = |ids: &[String]| ids.iter().filter_map(|i| found.iter().find(|p| &p.id == i).cloned()).collect();
        Self { above: take(&ids[..at]), below: take(ids.get(at + 1..).unwrap_or_default()) }
    }

    pub fn is_empty(&self) -> bool {
        self.above.is_empty() && self.below.is_empty()
    }

    /// 各层合并、不是整份替换的文件：这些不从包里读（语言另外合并，见 `lang`）。
    fn merged(name: &str) -> bool {
        let Some((_, path)) = name.strip_prefix("assets/").and_then(|r| r.split_once('/')) else { return true };
        path == "sounds.json" || ["lang/", "font/", "atlases/", "shaders/", "post_effect/"].iter().any(|d| path.starts_with(d))
    }

    /// 读 `name`（`assets/<ns>/…`）：先问上面的包，再问 `base`（官方和模组的），再问下面的包。
    pub fn read(&self, name: &str, mut base: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        if self.is_empty() {
            return base(name);
        }
        let (layer, bytes) = self.find(name, &mut base)?;
        // FallbackResourceManager：.mcmeta 要和它说的文件同一层，或者更靠上
        if let Some(of) = name.strip_suffix(".mcmeta")
            && self.find(of, &mut base).is_some_and(|(l, _)| layer > l)
        {
            return None;
        }
        Some(bytes)
    }

    fn find(&self, name: &str, base: &mut impl FnMut(&str) -> Option<Vec<u8>>) -> Option<(Layer, Vec<u8>)> {
        if Self::merged(name) {
            return base(name).map(|b| (self.above.len(), b));
        }
        let n = self.above.len();
        let up = self.above.iter().enumerate().find_map(|(i, p)| Some((i, p.read(name)?)));
        up.or_else(|| Some((n, base(name)?))).or_else(|| self.below.iter().enumerate().find_map(|(i, p)| Some((n + 1 + i, p.read(name)?))))
    }

    /// 贴图只在包里找（官方的由调用方自己读）。
    pub fn above(&self, name: &str) -> Option<Vec<u8>> {
        if Self::merged(name) { None } else { self.above.iter().find_map(|p| p.read(name)) }
    }

    /// 各包里 `minecraft` 和各模组命名空间的语言文件盖到 `out` 上，靠上的后盖。
    pub fn lang(&self, code: &str, mods: &modjar::Jars, out: &mut std::collections::HashMap<String, String>) {
        let read = |p: &Arc<Pack>| {
            let mut all = std::collections::HashMap::<String, String>::new();
            for ns in std::iter::once("minecraft").chain(mods.jars.iter().map(|m| m.mod_id.as_str())) {
                let Some(b) = p.read(&format!("assets/{ns}/lang/{code}.json")) else { continue };
                match serde_json::from_slice::<std::collections::HashMap<String, String>>(modjar::strip_bom(&b)) {
                    Ok(t) => all.extend(t),
                    Err(e) => world::log::warn(format!("资源包 {} 的语言文件 {ns}/{code} 读不了：{e}", p.title)),
                }
            }
            all
        };
        for t in self.below.iter().map(read) {
            for (k, v) in t {
                out.entry(k).or_insert(v);
            }
        }
        for t in self.above.iter().rev().map(read) {
            out.extend(t);
        }
    }
}

static ACTIVE: LazyLock<RwLock<Arc<Selection>>> = LazyLock::new(Default::default);

/// 现在用的包。
pub fn active() -> Arc<Selection> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 换成这些包。只影响以后读的；已经烘焙好的要重新装载。
pub fn set_active(s: Selection) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(s);
}

#[test]
fn overlays_use_the_source_root() {
    use modjar::finders::{GeneratedPack, JarDir};
    use world::PackAt;

    const META: &[u8] = br#"{"pack":{"description":"test","min_format":97,"max_format":[97,1]},
        "overlays":{"entries":[{"directory":"layer","min_format":97,"max_format":[97,1]}]}}"#;
    let mut jars = modjar::Jars::empty();
    jars.add_bundled("test", &[
        ("packs/a/pack.mcmeta", META),
        ("packs/a/assets/t/a", b"base"),
        ("packs/a/layer/assets/t/a", b"nested"),
        ("layer/assets/t/a", b"root"),
    ]);
    let jar = JarDir::new(jars.jars[0].clone(), "packs/a/");
    let generated = GeneratedPack::new("test").with("pack.mcmeta", META).with("assets/t/a", b"base").with("layer/assets/t/a", b"nested");
    let read = |at| Pack::open_at(&at).unwrap().unwrap().read("assets/t/a").unwrap();
    assert_eq!(read(PackAt::Files(Arc::new(jar))), b"root");
    assert_eq!(read(PackAt::Files(Arc::new(generated))), b"nested");
}
