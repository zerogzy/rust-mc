//! 皮肤、披风、鞘翅贴图：找网址、下载、缓存、处理（account-client 的 design.md D2）。
//! 照 `SkinManager`、`SkinTextureDownloader`、`DefaultPlayerSkin`。

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use protocol::{GameProfile, Uuid};

use crate::login::Server;
use crate::textures::{SignatureState, SkinModel, Texture, Textures};

/// 一张贴图的文件最多多大。
const MAX_FILE: u64 = 2 << 20;
/// 披风、鞘翅贴图最大多宽，高是一半。
const MAX_CAPE_WIDTH: u32 = 512;
const TIMEOUT: Duration = Duration::from_secs(15);
/// 同时最多下几个人的，多的排队。
const MAX_JOBS: usize = 8;
/// 多久没人要就忘掉，照 `SkinManager.skinCache` 的 `expireAfterAccess`。
const KEEP: Duration = Duration::from_secs(15);

/// RGBA8。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// 默认皮肤，照 `DefaultPlayerSkin.DEFAULT_SKINS` 的次序：前 9 个是细手臂。
const NAMES: [&str; 9] = ["alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"];

/// 一个人的外观。
#[derive(Clone, Debug)]
pub struct PlayerSkin {
    /// 空着时用 `fallback`。
    pub body: Option<Arc<Image>>,
    pub model: SkinModel,
    pub cape: Option<Arc<Image>>,
    pub elytra: Option<Arc<Image>>,
    /// 默认皮肤在官方 jar 里的贴图名。
    pub fallback: String,
    /// 属性由账号服务器签过，照 `PlayerSkin.secure`。
    pub secure: bool,
}

/// 照 `DefaultPlayerSkin.get(UUID)`。
pub fn default_skin(id: Uuid) -> PlayerSkin {
    // UUID.hashCode：四段 32 位异或
    let hash = (0..4).fold(0, |h, i| h ^ (id.0 >> (32 * i)) as u32) as i32;
    let i = hash.rem_euclid(2 * NAMES.len() as i32) as usize;
    let (dir, model) = if i < NAMES.len() { ("slim", SkinModel::Slim) } else { ("wide", SkinModel::Wide) };
    PlayerSkin {
        body: None,
        model,
        cape: None,
        elytra: None,
        fallback: format!("entity/player/{dir}/{}", NAMES[i % NAMES.len()]),
        secure: true,
    }
}

/// UUID、账号服务器、属性的内容和签名。知不知道是哪个账号服务器，签名和白名单的结果不一样，所以分开记。
type Key = (Uuid, String, String, Option<String>);

enum State {
    Waiting(GameProfile, Option<Server>),
    Loading(Receiver<PlayerSkin>),
    Ready(PlayerSkin),
}

struct Entry {
    state: State,
    used: Instant,
}

pub struct Skins {
    dir: PathBuf,
    entries: HashMap<Key, Entry>,
}

impl Skins {
    /// `dir` 是缓存目录。
    pub fn new(dir: PathBuf) -> Skins {
        Skins { dir, entries: HashMap::new() }
    }

    /// 一个人现在的外观，马上返回；没下载好时是默认皮肤。`server` 是这份档案来自哪个账号服务器。
    /// `require_secure`：没有有效签名的不用（联机时别人的）。
    pub fn get(&mut self, profile: &GameProfile, server: Option<&Server>, require_secure: bool) -> PlayerSkin {
        let default = || default_skin(profile.id);
        let Some(packed) = Textures::packed(profile) else { return default() };
        let root = server.map_or("", |s| s.0.root()).to_owned();
        let key = (profile.id, root, packed.value.clone(), packed.signature.clone());
        let e = self.entries.entry(key).or_insert_with(|| Entry {
            state: State::Waiting(profile.clone(), server.cloned()),
            used: Instant::now(),
        });
        e.used = Instant::now();
        match &e.state {
            State::Ready(s) if s.secure || !require_secure => s.clone(),
            _ => default(),
        }
    }

    /// 每帧调一次：收下载好的，开始排着队的，忘掉没人要的。
    pub fn poll(&mut self) {
        let mut running = 0;
        for (key, e) in &mut self.entries {
            if let State::Loading(rx) = &e.state {
                match rx.try_recv() {
                    Ok(s) => e.state = State::Ready(s),
                    Err(TryRecvError::Disconnected) => e.state = State::Ready(default_skin(key.0)),
                    Err(TryRecvError::Empty) => running += 1,
                }
            }
        }
        self.entries.retain(|_, e| e.used.elapsed() < KEEP || matches!(e.state, State::Loading(_)));
        for e in self.entries.values_mut() {
            if running >= MAX_JOBS {
                break;
            }
            let State::Waiting(profile, server) = &e.state else { continue };
            let (profile, server, dir) = (profile.clone(), server.clone(), self.dir.clone());
            let (tx, rx) = sync_channel(1);
            let _ = std::thread::Builder::new().name("skin".into()).spawn(move || {
                let _ = tx.send(load(&profile, server.as_ref(), &dir));
            });
            e.state = State::Loading(rx);
            running += 1;
        }
    }

    /// 还有没有在下载或者排队的。
    pub fn busy(&self) -> bool {
        self.entries.values().any(|e| !matches!(e.state, State::Ready(_)))
    }
}

/// 照 `SkinManager.registerTextures`：有一张取不到，整套都用默认的。
fn load(profile: &GameProfile, server: Option<&Server>, dir: &Path) -> PlayerSkin {
    let mut skin = default_skin(profile.id);
    let Some(packed) = Textures::packed(profile) else { return skin };
    let meta = server.map(|s| &s.1);
    let t = Textures::unpack(packed, meta.and_then(|m| m.public_key.as_ref()), meta.map_or(&[][..], |m| &m.skin_domains));
    if t.signature == SignatureState::Invalid {
        eprintln!("{} 的皮肤属性签名不对", profile.name);
    }
    let get = |t: &Option<Texture>, check: fn(Image) -> Result<Image, String>| match t {
        None => Ok(None),
        Some(t) => fetch(t, dir, check).map(|i| Some(Arc::new(i))).map_err(|e| format!("{}：{e}", t.url)),
    };
    let all = || Ok::<_, String>((get(&t.skin, process_skin)?, get(&t.cape, check_cape)?, get(&t.elytra, check_cape)?));
    match all() {
        Ok((body, cape, elytra)) => {
            if body.is_some() {
                skin.model = t.model;
            }
            (skin.body, skin.cape, skin.elytra) = (body, cape, elytra);
            skin.secure = t.signature == SignatureState::Signed;
        }
        Err(e) => eprintln!("{} 的材质用不了，用默认皮肤。{e}", profile.name),
    }
    skin
}

/// 从缓存读，没有就下载。坏的不留在缓存里。
fn fetch(t: &Texture, dir: &Path, check: fn(Image) -> Result<Image, String>) -> Result<Image, String> {
    if t.hash().is_empty() {
        return Err("网址里没有文件名".into());
    }
    let path = cache_path(dir, t.hash());
    if let Ok(bytes) = std::fs::read(&path) {
        match decode(&bytes).and_then(check) {
            Ok(i) => return Ok(i),
            Err(_) => drop(std::fs::remove_file(&path)),
        }
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout(TIMEOUT).redirects(0);
    let answer = agent.user_agent("rust-mc").build().get(&t.url).call().map_err(|e| e.to_string())?;
    if answer.status() != 200 {
        return Err(format!("HTTP {}", answer.status()));
    }
    let mut bytes = Vec::new();
    answer.into_reader().take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("文件太大".into());
    }
    let image = decode(&bytes).and_then(check)?;
    if let Err(e) = store(&path, &bytes) {
        eprintln!("皮肤缓存 {} 写不了：{e}", path.display());
    }
    Ok(image)
}

/// 先写临时文件再改名：两个线程、两个客户端同时下同一张也不会读到半截。
fn store(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().expect("在缓存目录下面"))?;
    let new = path.with_extension(format!("{}-{:?}.tmp", std::process::id(), std::thread::current().id()));
    std::fs::write(&new, bytes)?;
    std::fs::rename(&new, path)
}

/// 照 `SkinManager.TextureCache.registerTexture`：`hashUnencodedChars` 是每个字符两字节，低位在前。
/// 再算一遍摘要，所以哈希里写什么都跑不出缓存目录。
fn cache_path(dir: &Path, hash: &str) -> PathBuf {
    let units: Vec<u8> = hash.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &units);
    let mut name = String::new();
    digest.as_ref().iter().for_each(|b| write!(name, "{b:02x}").expect("写进字符串不会失败"));
    dir.join(&name[..2]).join(&name)
}

/// 先看尺寸再解，坏文件骗不走内存。
fn decode(bytes: &[u8]) -> Result<Image, String> {
    let mut d = png::Decoder::new(bytes);
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let (width, height) = r.info().size();
    if width > MAX_CAPE_WIDTH || height > MAX_CAPE_WIDTH {
        return Err(format!("尺寸 {width}×{height} 太大"));
    }
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let buf = &buf[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgba => buf.to_vec(),
        png::ColorType::Rgb => buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("调色板没有展开".into()),
    };
    Ok(Image { width, height, pixels })
}

fn check_cape(i: Image) -> Result<Image, String> {
    if i.width == i.height * 2 && i.width >= 64 { Ok(i) } else { Err(format!("尺寸 {}×{} 不是披风的", i.width, i.height)) }
}

impl Image {
    fn at(&self, x: u32, y: u32) -> usize {
        (y * self.width + x) as usize * 4
    }

    /// 照 `NativeImage.copyRect` 左右翻转的那种：从 (x, y) 抄一块到 (x + dx, y + dy)。
    fn copy_mirrored(&mut self, [x, y]: [u32; 2], [dx, dy]: [i32; 2], [w, h]: [u32; 2]) {
        for j in 0..h {
            for i in 0..w {
                let from = self.at(x + i, y + j);
                let to = self.at((x as i32 + dx) as u32 + w - 1 - i, (y as i32 + dy) as u32 + j);
                self.pixels.copy_within(from..from + 4, to);
            }
        }
    }

    /// 照 `setNoAlpha`。
    fn opaque(&mut self, [x0, y0, x1, y1]: [u32; 4]) {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = self.at(x, y);
                self.pixels[i + 3] = 255;
            }
        }
    }
}

/// 照 `SkinTextureDownloader.processLegacySkin`。
fn process_skin(mut i: Image) -> Result<Image, String> {
    if i.width != 64 || (i.height != 64 && i.height != 32) {
        return Err(format!("尺寸 {}×{} 不是皮肤的", i.width, i.height));
    }
    let legacy = i.height == 32;
    if legacy {
        i.height = 64;
        i.pixels.resize(64 * 64 * 4, 0);
        for (from, by, size) in [
            // 左腿
            ([4, 16], [16, 32], [4, 4]),
            ([8, 16], [16, 32], [4, 4]),
            ([0, 20], [24, 32], [4, 12]),
            ([4, 20], [16, 32], [4, 12]),
            ([8, 20], [8, 32], [4, 12]),
            ([12, 20], [16, 32], [4, 12]),
            // 左臂
            ([44, 16], [-8, 32], [4, 4]),
            ([48, 16], [-8, 32], [4, 4]),
            ([40, 20], [0, 32], [4, 12]),
            ([44, 20], [-8, 32], [4, 12]),
            ([48, 20], [-16, 32], [4, 12]),
            ([52, 20], [-8, 32], [4, 12]),
        ] {
            i.copy_mirrored(from, by, size);
        }
    }
    i.opaque([0, 0, 32, 16]);
    if legacy {
        hide_solid_hat(&mut i);
    }
    i.opaque([0, 16, 64, 32]);
    i.opaque([16, 48, 48, 64]);
    Ok(i)
}

/// 照 `doNotchTransparencyHack`：旧皮肤的帽子层整块不透明，就是没画帽子，去掉。
fn hide_solid_hat(i: &mut Image) {
    let hat: Vec<usize> = (0..32).flat_map(|y| (32..64).map(move |x| (y * 64 + x) * 4 + 3)).collect();
    if hat.iter().all(|&a| i.pixels[a] >= 128) {
        hat.iter().for_each(|&a| i.pixels[a] = 0);
    }
}
