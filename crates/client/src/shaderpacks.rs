//! 光影包：从 `run/shaderpacks/` 读、翻译、对方块编号，和每帧给它的情况（openspec shaderpack-pipeline）。

use gfx::pack::{BlockIds, Content, CustomTexture, PackSource, Scene};
use shaderpack::values::FrameValues;
use shaderpack::pixels::Pixels;
use shaderpack::{BlockState, CacheStatus, Env, Pack, RenderLayer, Source, Texture, TextureDim};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SendError, TryRecvError, channel};
use std::time::{Duration, Instant};
use crate::painter::Painter;
use world::BlockId;
use world::visual::Look;

/// 没有编号的（-1），渲染类型和自发光是 0。
const NONE: u32 = 0xffff;

/// 放光影包的地方：一个包一个文件夹或 zip。
pub fn dir() -> PathBuf {
    crate::paths::shader_packs()
}

fn cache() -> PathBuf {
    crate::paths::cache().join("shaderpack")
}

/// 现有的包，按名字排。
pub fn list() -> Vec<String> {
    list_in(&dir())
}

/// 带 `shaders` 目录的文件夹和 zip。
fn list_in(dir: &Path) -> Vec<String> {
    let zipped = |p: &Path| {
        let names = std::fs::File::open(p).ok().and_then(|f| zip::ZipArchive::new(std::io::BufReader::new(f)).ok());
        names.is_some_and(|z| z.file_names().any(|n| n.starts_with("shaders/") || n.contains("/shaders/")))
    };
    let ok = |p: &Path| p.join("shaders").is_dir() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && zipped(p);
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| ok(&e.path())).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// 官方 shaderc，程序开着的时候只加载一次。
fn shaderc() -> Option<&'static shaderpack::Shaderc> {
    static LIB: std::sync::OnceLock<Option<shaderpack::Shaderc>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        let every = std::env::var("RMC_SHADERC").is_ok_and(|v| v == "1");
        let lib = match crate::paths::jar() {
            Some(jar) => shaderpack::Shaderc::load(&jar, &crate::paths::cache(), every),
            None => Err("没有找到官方客户端".into()),
        };
        lib.inspect_err(|e| println!("光影包：官方 shaderc 用不了，带几何着色器的程序走回退程序：{e}")).ok()
    })
    .as_ref()
}

/// 选项文件和包放在一起，名字是包名加 .txt（Iris 的写法）。
fn config_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.txt"))
}

/// 读一个包和它的选项文件。
fn read(dir: &Path, name: &str, gpu: &str, distant: bool, storage: bool) -> Result<(Source, Pack), String> {
    let path = dir.join(name);
    if !path.exists() {
        return Err(format!("找不到 {}", path.display()));
    }
    let source = Source::open(&path).map_err(|e| e.0)?;
    let changed = shaderpack::options::read_config(&config_path(dir, name)).unwrap_or_else(|e| {
        println!("光影包 {name}：{e}，选项用默认值");
        BTreeMap::new()
    });
    let env = Env { vendor: gpu.into(), renderer: gpu.trim_start_matches("NVIDIA ").into(), distant_horizons: distant, storage, ..Env::default() };
    let pack = Pack::load(&source, &changed, &env).map_err(|e| e.0)?;
    Ok((source, pack))
}

/// 读一个包、翻译、排好一帧。`screen` 只用来查"几个目标一样大"。后台线程分两步走（见 `build`），这个只有测试用。
#[cfg(test)]
fn load(dir: &Path, name: &str, gpu: &str, geometry: bool, screen: [u32; 2], distant: bool) -> Result<(PackSource, Held), String> {
    let start = Instant::now();
    let (source, pack) = read(dir, name, gpu, distant, true)?;
    finish(name, &source, &pack, geometry, screen, start)
}

/// 读好的包翻译、排好一帧。
fn finish(name: &str, source: &Source, pack: &Pack, geometry: bool, screen: [u32; 2], start: Instant) -> Result<(PackSource, Held), String> {
    let set = pack.dimension("minecraft:overworld").ok_or("包里没有主世界能用的程序")?;
    let (translated, status) = shaderpack::translate_cached(pack, &cache(), if geometry { shaderc() } else { None });
    let plan = shaderpack::plan::plan(pack, set, &translated, screen).map_err(|e| e.0)?;
    for w in pack.warnings.iter().chain(&plan.notes) {
        println!("光影包 {name}：{w}");
    }
    let props = &pack.properties;
    let all = (props.noise_texture.iter().map(|t| (None, "noisetex", t)))
        .chain(props.custom_textures.iter().map(|(n, t)| (None, n.as_str(), t)))
        .chain(props.textures.iter().map(|t| (Some(t.stage), t.sampler.as_str(), &t.texture)));
    let mut textures = Vec::new();
    for (stage, sampler, t) in all {
        match picture(source, t) {
            Ok(content) => textures.push(CustomTexture { stage, sampler: sampler.into(), content }),
            Err(e) => println!("光影包 {name}：贴图 {sampler} 用不了：{e}"),
        }
    }
    let (ids, clashes) = block_ids(pack);
    if clashes > 0 {
        println!("光影包 {name}：{clashes} 个材质、四边形被编号不同的方块共用，取先登记的那个方块的编号");
    }
    let cached = if status == CacheStatus::Hit { "翻译用了缓存" } else { "重新翻译" };
    println!("光影包 {name}：读好了，{cached}，{} 毫秒", start.elapsed().as_millis());
    let held = Held { items: pack.ids.items.clone(), old: pack.properties.flag("oldHandLight", true) };
    let source = PackSource {
        name: name.into(),
        plan,
        values: FrameValues::new(&set.directives, pack.custom_uniforms()),
        directives: set.directives.clone(),
        properties: pack.properties.clone(),
        translated,
        textures,
        ids,
        celestial: vanilla("celestial.png"),
        clouds: vanilla("clouds.png"),
        stars: crate::stars::generate().iter().map(star).collect(),
    };
    Ok((source, held))
}

/// 从官方 jar 里取出来的贴图：尺寸、RGBA。
fn vanilla(file: &str) -> Option<([u32; 2], Vec<u8>)> {
    let bytes = std::fs::read(crate::paths::shaders().join("vanilla").join(file)).ok()?;
    assets::decode_png(&bytes).ok().map(|i| ([i.width, i.height], i.pixels))
}

/// 自定义贴图的内容。
fn picture(source: &Source, t: &Texture) -> Result<Content, String> {
    let read = |path: &str| source.get(path).ok_or_else(|| format!("没有 {path}"));
    Ok(match t {
        Texture::Png { path, blur, clamp } => {
            let i = assets::decode_png(read(path)?).map_err(|e| format!("{path}：{e}"))?;
            let pixels = Pixels { format: "RGBA8", size: [i.width, i.height, 1], bytes: i.pixels };
            Content::Pixels { dim: 2, pixels, blur: *blur, clamp: *clamp, raw: false }
        }
        Texture::Raw { path, dim, blur, clamp, .. } => {
            let dim = match dim {
                TextureDim::D1 => 1,
                TextureDim::D2 => 2,
                TextureDim::D3 => 3,
                TextureDim::Rect => return Err("不支持 TEXTURE_RECTANGLE".into()),
            };
            Content::Pixels { dim, pixels: shaderpack::pixels::raw(t, read(path)?)?, blur: *blur, clamp: *clamp, raw: true }
        }
        Texture::LightMap => Content::LightMap,
        Texture::Resource(n) if n == "minecraft:textures/atlas/blocks.png" => Content::Atlas,
        Texture::Resource(n) => return Err(format!("还不支持游戏里的贴图 {n}")),
    })
}

/// 一颗星的四个角（SkyRenderer.buildStars）。
fn star(s: &crate::stars::Star) -> [[f32; 3]; 4] {
    [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(a, b)| std::array::from_fn(|i| s.center[i] * 100.0 + (s.ex[i] * a + s.ey[i] * b) * s.size))
}

/// 每种材质、每个四边形的编号（design.md D2），和有几个被编号不同的方块共用。
fn block_ids(pack: &Pack) -> (BlockIds, usize) {
    let r = world::blocks::reg();
    let v = world::visual::visuals();
    let mut out = BlockIds { materials: vec![NONE; v.materials.len()], quads: vec![NONE; v.quads.len()], water: NONE, lava: NONE, entities: pack.ids.entities.clone() };
    let mut clashes = std::collections::BTreeSet::new();
    for s in 0..r.states.len() as BlockId {
        let block = r.block(s);
        let state = BlockState {
            name: r.block_ident(s).as_str().into(),
            props: block.props.iter().filter_map(|p| Some((p.name.to_string(), r.get(s, p.name)?.to_string()))).collect(),
        };
        let Some(id) = pack.ids.block(&state, &|tag, _| r.tag(s, tag)) else { continue };
        let kind = match pack.ids.layers.get(&state.name) {
            Some(RenderLayer::Cutout) => 1,
            Some(RenderLayer::CutoutMipped) => 2,
            Some(RenderLayer::Translucent) => 3,
            _ => 0,
        };
        let word = (id as u32 & 0xffff) | kind << 16 | (r.state(s).light as u32) << 24;
        let mut put = |list: &mut Vec<u32>, i: usize, quad: bool| {
            if list[i] == NONE {
                list[i] = word;
            } else if list[i] & 0xffff != word & 0xffff {
                clashes.insert((quad, i));
            }
        };
        match v.look(s) {
            Look::Cube(c) => c.list.iter().flat_map(|x| x.1).for_each(|m| put(&mut out.materials, m as usize, false)),
            Look::Parts { parts, .. } => {
                let models = parts.iter().flat_map(|p| &p.list).map(|x| x.1);
                models.flat_map(|m| &v.models[m as usize]).for_each(|e| put(&mut out.quads, e.quad as usize, true));
            }
            Look::None | Look::Branch => {}
        }
        match block.name {
            "water" if out.water == NONE => out.water = word,
            "lava" if out.lava == NONE => out.lava = word,
            _ => {}
        }
    }
    // 远景的材质：六面一样的方块先登记，草方块底下的泥土才不会算成草
    let mut dh = vec![0; out.materials.len()];
    for same in [true, false] {
        for s in 0..r.states.len() as BlockId {
            let Look::Cube(c) = v.look(s) else { continue };
            for faces in c.list.iter().map(|x| x.1).filter(|f| f.iter().all(|m| *m == f[0]) == same) {
                faces.iter().filter(|m| dh[**m as usize] == 0).copied().collect::<Vec<_>>().into_iter().for_each(|m| dh[m as usize] = distant_material(s));
            }
        }
    }
    (0..r.fluids.len()).for_each(|k| dh[v.far_fluid(k as u8) as usize] = 12);
    out.materials.iter_mut().zip(dh).for_each(|(m, d)| *m |= d << 20);
    (out, clashes.len())
}

/// 方块在远景里算哪种材质，数是 DH_BLOCK_*（Iris StandardMacros.java）。
/// 分类是 Distant Horizons 做的，源码不在手边，规则凭印象写（shaderpack-distant 的 debt.md）。
fn distant_material(s: BlockId) -> u32 {
    let r = world::blocks::reg();
    let block = r.block(s);
    let has = |list: &[&str]| list.iter().any(|w| block.name.contains(w));
    let sound = |list: &[&str]| list.iter().any(|w| block.sounds[0].contains(w));
    if r.tag(s, "minecraft:leaves") || has(&["leaves", "bamboo", "cactus", "chorus_flower", "mushroom"]) {
        1
    } else if block.name == "lava" {
        6
    } else if r.state(s).fluid != 0 {
        12
    } else if sound(&["wood"]) || has(&["root"]) {
        3
    } else if sound(&["metal", "copper"]) {
        4
    } else if has(&["grass_block", "grass_slab"]) {
        13
    } else if has(&["dirt", "gravel", "mud", "podzol", "mycelium"]) {
        5
    } else if sound(&["deepslate"]) || has(&["deepslate"]) {
        7
    } else if has(&["snow"]) {
        8
    } else if has(&["sand"]) {
        9
    } else if has(&["terracotta"]) {
        10
    } else if has(&["netherrack", "nether_brick", "nylium", "basalt", "blackstone"]) {
        11
    } else if has(&["stone", "ore", "granite", "diorite", "andesite", "tuff", "calcite", "bedrock"]) {
        2
    } else if r.state(s).light > 0 {
        15
    } else {
        0
    }
}

/// 本机时间：年月日、时分秒、今年第几秒、今年还剩几秒。
pub fn clock(scene: &mut Scene) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(out: *mut [u16; 8]);
        }
        // SYSTEMTIME：年 月 星期 日 时 分 秒 毫秒
        let mut t = [0u16; 8];
        unsafe { GetLocalTime(&mut t) };
        let [y, m, _, d, h, min, s, _] = t.map(|v| v as i32);
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let days = [31, 28 + leap as i32, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let past = ((days[..(m as usize).clamp(1, 12) - 1].iter().sum::<i32>() + d - 1) * 24 + h) * 3600 + min * 60 + s;
        scene.date = [y, m, d];
        scene.time = [h, min, s];
        scene.year = [past, days.iter().sum::<i32>() * 86400 - past];
    }
}

/// 手里的东西怎么告诉光影包：物品编号表，和要不要把副手更亮的那个算到主手上（`oldHandLight`，默认要）。
#[derive(Default)]
pub struct Held {
    items: BTreeMap<String, i32>,
    old: bool,
}

impl Held {
    /// [主手, 副手] 的（编号, 发光）。没有编号的、空手是 -1（IdMapUniforms.HeldItemSupplier）。
    pub fn values(&self, hands: [Option<(&str, i32)>; 2]) -> [(i32, i32); 2] {
        let mut out = hands.map(|h| h.map_or((-1, 0), |(name, light)| (self.items.get(&format!("minecraft:{name}")).copied().unwrap_or(-1), light)));
        // 主手空着也一样取副手的（applyOldHandLighting）
        if self.old {
            out[0].1 = out[0].1.max(out[1].1);
        }
        out
    }
}

/// 拿着的这个物品发多亮的光：方块照它默认的状态，不是方块的不发光（IrisItemLightProvider）。
pub fn light_of(id: BlockId) -> i32 {
    if id < world::blocks::ITEM_BASE { world::reg().state(id).light as i32 } else { 0 }
}

/// 读好的包（包本身读不进时没有），和翻译、建管线的结果。
type Built = (Option<Arc<Pack>>, Result<(PackSource, gfx::pack::Programs, Held), String>);

struct Job {
    name: String,
    stop: Arc<AtomicBool>,
    rx: Receiver<Option<Built>>,
    device: gfx::pack::Builder,
}

impl Job {
    /// 叫停，等它放开显卡；做好了没人要的销毁掉。
    fn cancel(self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(Some((_, Ok((_, p, _))))) = self.rx.recv() {
            self.device.discard(&p);
        }
    }
}

/// 选项界面用的：正在用的（或者刚才没编过的）那个包，读好的样子。`Loader` 写，菜单读。
static CURRENT: std::sync::RwLock<Option<Arc<Pack>>> = std::sync::RwLock::new(None);

/// 选项界面能调的包；没选包、还没读好时没有。
pub fn current() -> Option<Arc<Pack>> {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn set_current(pack: Option<Arc<Pack>>) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = pack;
}

/// 把攒着的改动并进选项文件（`reset`：全部回默认）。照 Iris.reload 开头那一段。
fn write_options(dir: &Path, name: &str, pack: &Pack, edits: &shaderpack::menu::Edits, reset: bool) -> Result<(), String> {
    let path = config_path(dir, name);
    // 文件可能手改过，重新读，不用读包时的那一份
    let file = shaderpack::options::read_config(&path).unwrap_or_default();
    shaderpack::options::write_config(&path, &pack.options.merged(&file, edits, reset)).map_err(|e| e.0)
}

/// 后台读包、翻译、建管线，好了再换（design.md D6）。
#[derive(Default)]
pub struct Loader {
    /// 想用的，和什么时候选的
    want: Option<(Option<String>, Instant)>,
    job: Option<Job>,
    /// 叫停了还没停下的
    stopping: Vec<std::thread::JoinHandle<()>>,
    /// 正在用的包的
    pub held: Held,
    /// 选的是哪个
    chosen: Option<String>,
    /// 引擎的远景开没开，包的宏要知道
    distant: bool,
    /// 选的包读好的样子，和 [`current`] 是同一份；重编没过时留着上一份
    pack: Option<Arc<Pack>>,
}

/// 选了以后等这么久没再改才开始：设置里是一下一下换的，路过的包不编。
const SETTLE: Duration = Duration::from_millis(600);

impl Loader {
    pub fn choose(&mut self, name: Option<String>) {
        if self.chosen != name {
            self.keep(None);
        }
        self.chosen = name.clone();
        self.want = Some((name, Instant::now()));
    }

    fn keep(&mut self, pack: Option<Arc<Pack>>) {
        self.pack = pack.clone();
        set_current(pack);
    }

    /// 后台交回来的读好的包。包本身读不进时（`None`）留着上一份，选项界面还能打开把值改回去。
    fn took(&mut self, pack: Option<Arc<Pack>>) {
        if pack.is_some() {
            self.keep(pack);
        }
    }

    /// 选项界面点了应用：改动写进选项文件，正在用的包在后台重编，编好之前画面照旧（shaderpack-options 的 design.md D4）。
    pub fn apply_options(&mut self, edits: &shaderpack::menu::Edits, reset: bool) {
        self.apply_options_in(&dir(), edits, reset);
    }

    fn apply_options_in(&mut self, dir: &Path, edits: &shaderpack::menu::Edits, reset: bool) {
        let (Some(name), Some(pack)) = (self.chosen.clone(), self.pack.clone()) else { return };
        if let Err(e) = write_options(dir, &name, &pack, edits, reset) {
            println!("光影包 {name}：{e}");
            return;
        }
        // 不等那 0.6 秒
        let now = Instant::now();
        self.want = Some((Some(name), now.checked_sub(SETTLE).unwrap_or(now)));
    }

    /// 远景开了、关了：正在用的包重编。
    pub fn set_distant(&mut self, on: bool) {
        if std::mem::replace(&mut self.distant, on) != on && self.chosen.is_some() {
            self.choose(self.chosen.clone());
        }
    }

    /// 方块外观要换了（换资源包）：编号是照旧的外观编的，先关掉，在编的也不要了。换完叫 [`Self::resume`]。
    pub fn suspend(&mut self, r: &mut Painter) {
        if let Some(old) = self.job.take() {
            self.stopping.push(std::thread::spawn(move || old.cancel()));
        }
        if r.pack_name().is_some() {
            switch(r, None);
        }
    }

    /// 外观换好了：选着的光影包照新的外观重编。
    pub fn resume(&mut self) {
        if self.chosen.is_some() {
            let now = Instant::now();
            self.want = Some((self.chosen.clone(), now.checked_sub(SETTLE).unwrap_or(now)));
        }
    }

    /// 选了还没换好。
    pub fn busy(&self) -> bool {
        self.want.is_some() || self.job.is_some()
    }

    /// 每帧叫一次。返回真就是换了，网格要重做。`wait`：等它做完（自动测试，截图里必须已经是这个包）。
    pub fn poll(&mut self, r: &mut Painter, wait: bool) -> bool {
        self.stopping.retain(|t| !t.is_finished());
        if let Some((name, _)) = self.want.take_if(|w| wait || w.1.elapsed() >= SETTLE) {
            if let Some(old) = self.job.take() {
                self.stopping.push(std::thread::spawn(move || old.cancel()));
            }
            match name {
                Some(name) => self.job = start(name, r, self.distant),
                None => return r.pack_name().is_some() && switch(r, None),
            }
        }
        let Some(job) = &self.job else { return false };
        let got = if wait {
            job.rx.recv().unwrap_or(None)
        } else {
            match job.rx.try_recv() {
                Err(TryRecvError::Empty) => return false,
                x => x.unwrap_or(None),
            }
        };
        let name = self.job.take().map(|j| j.name).unwrap_or_default();
        let (pack, built) = got.unwrap_or_else(|| (None, Err("后台线程没有给出结果".into())));
        self.took(pack);
        match built {
            Ok((source, programs, held)) => {
                self.held = held;
                switch(r, Some((source, programs)))
            }
            Err(e) => {
                println!("光影包 {name} 用不了，改用内置的画法：{e}");
                r.pack_name().is_some() && switch(r, None)
            }
        }
    }

    /// 退出、换渲染器之前叫：把后台的停掉。
    pub fn close(&mut self) {
        self.want = None;
        self.job.take().into_iter().for_each(Job::cancel);
        for t in self.stopping.drain(..) {
            let _ = t.join();
        }
    }
}

fn switch(r: &mut Painter, new: Option<(PackSource, gfx::pack::Programs)>) -> bool {
    let start = Instant::now();
    let on = match r.set_pack(new) {
        Ok(()) => r.pack_name().is_some(),
        Err(e) => {
            println!("光影包换不上，改用内置的画法：{e}");
            if let Err(e) = r.set_pack(None) {
                println!("内置的画法也换不回来：{e}");
            }
            false
        }
    };
    println!("{}，换上用了 {} 毫秒", r.pack_name().map_or("光影包关了".into(), |n| format!("光影包 {n} 换上了")), start.elapsed().as_millis());
    let changed = world::mesh::split() != on;
    world::mesh::set_split(on);
    changed
}

/// `None`：渲染线程已经停了，客户端马上要退出。
fn start(name: String, r: &mut Painter, distant: bool) -> Option<Job> {
    let device = r.pack_builder().ok()?;
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (gpu, can, size) = (r.info.gpu.clone(), (r.info.geometry, r.info.storage), r.extent());
    let (n, s, d) = (name.clone(), stop.clone(), device.clone());
    // 源码是包给的，解析会递归，栈和翻译的线程给得一样大（只占地址）
    let spawned = std::thread::Builder::new().name("光影包".into()).stack_size(256 << 20).spawn(move || {
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&n, &gpu, can, [size.0, size.1], distant, &d, &s)))
            .unwrap_or_else(|_| Some((None, Err("读包的代码崩了".into()))));
        // 没人收了就自己销毁
        if let Err(SendError(Some((_, Ok((_, p, _)))))) = tx.send(made) {
            d.discard(&p);
        }
    });
    if let Err(e) = spawned {
        println!("光影包 {name}：开不了后台线程：{e}");
    }
    Some(Job { name, stop, rx, device })
}

/// `None` 是中途叫停了。
fn build(name: &str, gpu: &str, (geometry, storage): (bool, bool), screen: [u32; 2], distant: bool, device: &gfx::pack::Builder, stop: &AtomicBool) -> Option<Built> {
    let begin = Instant::now();
    let (files, pack) = match read(&dir(), name, gpu, distant, storage) {
        Ok((s, p)) => (s, Arc::new(p)),
        Err(e) => return Some((None, Err(e))),
    };
    let (source, held) = match finish(name, &files, &pack, geometry, screen, begin) {
        Ok(s) => s,
        Err(e) => return Some((Some(pack), Err(e))),
    };
    let start = Instant::now();
    // 命令行可以给完整路径，只取最后一段
    let last = Path::new(name).file_name().map_or(name.into(), |n| n.to_string_lossy());
    let safe: String = last.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    let file = cache().join(format!("{safe}.vkcache"));
    let old = shaderpack::cache::load_blob(&file);
    // 留一半核给游戏
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2);
    match device.build(&source, &old, threads, stop) {
        Ok(Some((p, new))) => {
            println!("光影包 {name}：管线建好了，{} 毫秒（{}）", start.elapsed().as_millis(), if old.is_empty() { "没有缓存" } else { "有缓存" });
            if new != old
                && let Err(e) = shaderpack::cache::store_blob(&file, &new)
            {
                println!("光影包 {name}：管线缓存没存上：{e}");
            }
            Some((Some(pack), Ok((source, p, held))))
        }
        Ok(None) => None,
        Err(e) => Some((Some(pack), Err(format!("建管线失败：{e}")))),
    }
}

#[cfg(test)]
#[path = "scenario_shaderpack_choose.rs"]
mod scenario_shaderpack_choose;

#[cfg(test)]
#[path = "scenario_shaderpack_options.rs"]
mod scenario_shaderpack_options;
