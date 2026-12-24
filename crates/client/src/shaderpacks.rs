//! 光影包：从 `run/shaderpacks/` 读、翻译、对方块编号，和每帧给它的情况（openspec shaderpack-pipeline）。

use gfx::pack::{BlockIds, Content, CustomTexture, PackSource, Scene};
use shaderpack::values::FrameValues;
use shaderpack::pixels::Pixels;
use shaderpack::{BlockState, CacheStatus, Env, Pack, RenderLayer, Source, Texture, TextureDim};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;
use world::BlockId;
use world::visual::Look;

/// 没有编号的（-1），渲染类型和自发光是 0。
const NONE: u32 = 0xffff;

/// 放光影包的地方：一个包一个文件夹或 zip。
pub fn dir() -> PathBuf {
    crate::paths::root().join("run").join("shaderpacks")
}

/// 现有的包，按名字排。
pub fn list() -> Vec<String> {
    let ok = |p: &std::path::Path| p.join("shaders").is_dir() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let mut v: Vec<String> = std::fs::read_dir(dir()).into_iter().flatten().flatten().filter(|e| ok(&e.path())).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// 读一个包、翻译、排好一帧。`screen` 只用来查"几个目标一样大"。
pub fn load(name: &str, gpu: &str, screen: [u32; 2]) -> Result<PackSource, String> {
    let start = Instant::now();
    let source = Source::open(&dir().join(name)).map_err(|e| e.0)?;
    // 选项文件和包放在一起，名字是包名加 .txt（Iris 的写法）
    let changed: BTreeMap<String, String> = std::fs::read_to_string(dir().join(format!("{name}.txt")))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    let env = Env { vendor: gpu.into(), renderer: gpu.trim_start_matches("NVIDIA ").into(), distant_horizons: false, ..Env::default() };
    let pack = Pack::load(&source, &changed, &env).map_err(|e| e.0)?;
    let set = pack.dimension("minecraft:overworld").ok_or("包里没有主世界能用的程序")?;
    let (translated, status) = shaderpack::translate_cached(&pack, &crate::paths::root().join("run").join("cache").join("shaderpack"));
    let plan = shaderpack::plan::plan(&pack, set, &translated, screen).map_err(|e| e.0)?;
    for w in pack.warnings.iter().chain(&plan.notes) {
        println!("光影包 {name}：{w}");
    }
    let props = &pack.properties;
    let all = (props.noise_texture.iter().map(|t| (None, "noisetex", t)))
        .chain(props.custom_textures.iter().map(|(n, t)| (None, n.as_str(), t)))
        .chain(props.textures.iter().map(|t| (Some(t.stage), t.sampler.as_str(), &t.texture)));
    let mut textures = Vec::new();
    for (stage, sampler, t) in all {
        match picture(&source, t) {
            Ok(content) => textures.push(CustomTexture { stage, sampler: sampler.into(), content }),
            Err(e) => println!("光影包 {name}：贴图 {sampler} 用不了：{e}"),
        }
    }
    let (ids, clashes) = block_ids(&pack);
    if clashes > 0 {
        println!("光影包 {name}：{clashes} 个材质、四边形被编号不同的方块共用，取先登记的那个方块的编号");
    }
    let cached = if status == CacheStatus::Hit { "翻译用了缓存" } else { "重新翻译" };
    println!("光影包 {name}：读好了，{cached}，{} 毫秒", start.elapsed().as_millis());
    Ok(PackSource {
        name: name.into(),
        plan,
        values: FrameValues::new(&set.directives, pack.custom_uniforms()),
        directives: set.directives.clone(),
        properties: pack.properties.clone(),
        translated,
        textures,
        ids,
        celestial: std::fs::read(crate::paths::shaders().join("vanilla").join("celestial.png")).ok().and_then(|b| assets::decode_png(&b).ok()).map(|i| ([i.width, i.height], i.pixels)),
        stars: crate::stars::generate().iter().map(star).collect(),
    })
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
    let mut out = BlockIds { materials: vec![NONE; v.materials.len()], quads: vec![NONE; v.quads.len()], water: NONE, lava: NONE };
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
    (out, clashes.len())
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
