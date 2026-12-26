//! 从玩家自己的官方客户端 jar 读取原版资源（不随程序分发）。
//!
//! 启动时直接读 jar，方块模型在 bake.rs 里多线程烘焙。

pub mod bake;
pub mod mip;
pub mod packs;
pub mod resource;
mod model;
mod states;

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Rgba {
    pub width: u32,
    pub height: u32,
    /// sRGB，RGBA8，行优先。
    pub pixels: Vec<u8>,
}

impl Rgba {
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }
}

/// 叠在 jar 上的文件：动物模组的物品外观（tools/生物导出/导出.py 压的）、农夫琐事2 的外观和声音（tools/农夫导出/导出.py）、
/// 枪械模组的模型、动作、贴图、声音（tools/枪械导出/导出.py）、
/// 家具模组的外观和声音（tools/家具导出/导出.py）、精妙背包的外观和文字（tools/背包导出/导出.py）。
/// 排在前面的先放，后放的同名文件盖掉前面的。只放模组的内容，不放替换原版外观的材质包（那些当资源包装）。
static EXTRA: std::sync::LazyLock<std::collections::HashMap<&'static str, &'static [u8]>> = std::sync::LazyLock::new(|| {
    let mut all = std::collections::HashMap::new();
    for mut d in [include_bytes!("../data/extra.bin") as &'static [u8], include_bytes!("../data/farm.bin"), include_bytes!("../data/guns.bin"), include_bytes!("../data/furniture.bin"), include_bytes!("../data/backpack.bin"), include_bytes!("../data/warborn.bin"), include_bytes!("../data/food.bin"), include_bytes!("../data/tech.bin")] {
        let mut take = |n: usize| {
            let (a, b) = d.split_at(n);
            d = b;
            a
        };
        let n = u16::from_le_bytes(take(2).try_into().unwrap());
        for _ in 0..n {
            let k = u16::from_le_bytes(take(2).try_into().unwrap()) as usize;
            let name = std::str::from_utf8(take(k)).expect("叠加包坏了");
            let len = u32::from_le_bytes(take(4).try_into().unwrap()) as usize;
            all.insert(name, take(len));
        }
    }
    all
});

/// 叠加包里所有文件的名字。
pub fn extra_names() -> impl Iterator<Item = &'static str> {
    EXTRA.keys().copied()
}

/// 叠加包里的一个文件（相对 assets/minecraft/）。
pub fn extra(name: &str) -> Option<&'static [u8]> {
    EXTRA.get(name).copied()
}

/// 整个 jar 读进内存共用，多个线程各拿一个读取器。
#[derive(Clone)]
struct Bytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub struct Jar {
    zip: zip::ZipArchive<Cursor<Bytes>>,
    pub path: PathBuf,
    /// 模组命名空间的资源从这里读；None = 全局的 `modjar::get()`（读的时候才取，装模组 jar 表可以晚于打开原版 jar）。
    mods: Option<&'static modjar::Jars>,
    /// 资源包；None = 全局的 `packs::active()`。
    packs: Option<Arc<packs::Selection>>,
}

/// 资源 `name`（`<ns>:<路径>`，没写命名空间的当 `minecraft`）在 jar 里的条目名：`assets/<ns>/<kind>/<路径><ext>`。
pub fn asset_path(kind: &str, name: &str, ext: &str) -> String {
    match name.split_once(':') {
        Some((ns, path)) => format!("assets/{ns}/{kind}/{path}{ext}"),
        None => format!("assets/minecraft/{kind}/{name}{ext}"),
    }
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// 找本机的客户端 jar：先看参数给的路径，再找几个常见位置。
pub fn find_jar(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return p.exists().then(|| p.to_path_buf());
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let mut candidates = vec![home.join("horizon-tools/minecraft-26.3/versions/26.3/26.3.jar")];
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let versions = PathBuf::from(appdata).join(".minecraft/versions");
        if let Ok(rd) = std::fs::read_dir(&versions) {
            for e in rd.flatten() {
                let name = e.file_name();
                candidates.push(e.path().join(format!("{}.jar", name.to_string_lossy())));
            }
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

impl Jar {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let f = std::fs::read(path).map_err(|e| Error(format!("打不开 {}：{e}", path.display())))?;
        let zip = zip::ZipArchive::new(Cursor::new(Bytes(Arc::new(f)))).map_err(|e| Error(format!("{} 不是有效的 jar：{e}", path.display())))?;
        Ok(Self { zip, path: path.to_path_buf(), mods: None, packs: None })
    }

    /// 用这些资源包（默认用全局的 `packs::active()`）。测试和换包时的烘焙用。
    pub fn with_packs(self, packs: Arc<packs::Selection>) -> Self {
        Self { packs: Some(packs), ..self }
    }

    /// 用着的资源包。
    pub fn packs(&self) -> Arc<packs::Selection> {
        self.packs.clone().unwrap_or_else(packs::active)
    }

    /// 模组命名空间的资源从 `mods` 里读（默认用全局的 `modjar::get()`）。测试用自己建的模组 jar 表时调。
    pub fn with_mods(self, mods: &'static modjar::Jars) -> Self {
        Self { mods: Some(mods), ..self }
    }

    /// 模组 jar 表。
    pub fn mods(&self) -> &'static modjar::Jars {
        self.mods.unwrap_or_else(modjar::get)
    }

    /// 同一个 jar 的另一个读取器（给别的线程用）。
    pub fn another(&self) -> Self {
        Self { zip: self.zip.clone(), path: self.path.clone(), mods: self.mods, packs: self.packs.clone() }
    }

    /// 读条目 `name`：先看选中的资源包（`packs.rs`）。没有的，`assets/<ns>/...` 里 `ns` 不是 `minecraft` 的到那个模组的
    /// jar 里读，其余读原版 jar（和叠加包）。
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        let packs = self.packs();
        if packs.is_empty() {
            return self.read_base(name);
        }
        let mut why = None;
        packs.read(name, |n| self.read_base(n).map_err(|e| why = Some(e)).ok()).ok_or_else(|| why.unwrap_or_else(|| Error(format!("没有 {name}"))))
    }

    /// 不算资源包，读官方和模组的。
    fn read_base(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        if let Some(ns) = name.strip_prefix("assets/").and_then(|r| r.split_once('/')).map(|(ns, _)| ns)
            && ns != "minecraft"
        {
            return self.mods().read(ns, name).ok_or_else(|| Error(format!("模组 jar 里没有 {name}")));
        }
        if let Some(b) = name.strip_prefix("assets/minecraft/").and_then(|n| EXTRA.get(n)) {
            return Ok(b.to_vec());
        }
        let mut entry = self.zip.by_name(name).map_err(|e| Error(format!("jar 里没有 {name}：{e}")))?;
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf).map_err(|e| Error(format!("读 {name} 失败：{e}")))?;
        Ok(buf)
    }

    /// 读贴图 `name`（`<ns>:<路径>`，没写命名空间的当 `minecraft`）的 png，统一转成 RGBA8。
    pub fn texture(&mut self, name: &str) -> Result<Rgba, Error> {
        let path = asset_path("textures", name, ".png");
        let bytes = self.read(&path)?;
        decode_png(&bytes).map_err(|e| Error(format!("{path}：{e}")))
    }
}

pub fn decode_png(bytes: &[u8]) -> Result<Rgba, String> {
    let mut dec = png::Decoder::new(bytes);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width, info.height);
    let src = &buf[..info.buffer_size()];
    let n = (w * h) as usize;
    let pixels = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => src.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => src.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => src.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("调色板图片应该已被展开".into()),
    };
    debug_assert_eq!(pixels.len(), n * 4);
    Ok(Rgba { width: w, height: h, pixels })
}

/// 原版 GrassColor.get：按温度和降水在草色图上取色，取不到时用原版默认色。
pub fn grass_color(colormap: &Rgba, temperature: f32, downfall: f32) -> [u8; 3] {
    let t = temperature.clamp(0.0, 1.0);
    let d = downfall.clamp(0.0, 1.0) * t;
    let i = ((1.0 - t) * 255.0) as u32;
    let j = ((1.0 - d) * 255.0) as u32;
    if i < colormap.width && j < colormap.height {
        let p = colormap.get(i, j);
        [p[0], p[1], p[2]]
    } else {
        [0x48, 0xb5, 0x18]
    }
}

/// 写一张 RGBA8 的 png。
pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), Error> {
    let f = std::fs::File::create(path).map_err(|e| Error(format!("写不了 {}：{e}", path.display())))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| Error(e.to_string()))?;
    wr.write_image_data(rgba).map_err(|e| Error(e.to_string()))?;
    Ok(())
}

/// 原版资源索引（assets/indexes/*.json + assets/objects/xx/hash）：声音、语言文件不在 jar 里，在这里。
#[derive(Clone)]
pub struct AssetIndex {
    objects: std::collections::HashMap<String, String>,
    dir: PathBuf,
}

impl AssetIndex {
    /// 读 `minecraft/textures/<name>.png`（有些大图 jar 里只有 1×1 的占位，真的在这里）。
    pub fn texture(&self, name: &str) -> Option<Rgba> {
        if let Some(b) = packs::active().above(&format!("assets/minecraft/textures/{name}.png")) {
            return decode_png(&b).ok();
        }
        if let Some(b) = EXTRA.get(format!("textures/{name}.png").as_str()) {
            return decode_png(b).ok();
        }
        decode_png(&self.read(&format!("minecraft/textures/{name}.png"))?).ok()
    }

    pub fn has(&self, name: &str) -> bool {
        self.objects.contains_key(name)
    }

    /// 在 jar 旁边找：<根>/versions/<v>/<v>.jar → <根>/assets/indexes/ 里最新的索引。
    pub fn find(jar: &Path) -> Option<Self> {
        let root = jar.parent()?.parent()?.parent()?;
        let assets = root.join("assets");
        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        for e in std::fs::read_dir(assets.join("indexes")).ok()?.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") {
                let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                if best.as_ref().is_none_or(|b| t > b.0) {
                    best = Some((t, p));
                }
            }
        }
        let (_, p) = best?;
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p).ok()?).ok()?;
        let mut objects = std::collections::HashMap::new();
        for (k, o) in v.get("objects")?.as_object()? {
            if let Some(h) = o.get("hash").and_then(|h| h.as_str()) {
                objects.insert(k.clone(), h.to_string());
            }
        }
        Some(Self { objects, dir: assets.join("objects") })
    }

    /// 例如 "minecraft/sounds/dig/stone1.ogg"。
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(b) = packs::active().above(&format!("assets/{name}")) {
            return Some(b);
        }
        let h = self.objects.get(name)?;
        std::fs::read(self.dir.join(&h[..2]).join(h)).ok()
    }
}
