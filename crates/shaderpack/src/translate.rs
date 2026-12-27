//! 把一个包的程序全部翻译成 SPIR-V。

use crate::directives::Target;
use crate::glsl::lower::{Family, Gather, ImageUse, Module, SamplerUse, Setup, image_target, lower};
use crate::glsl::parse::parse;
use crate::glsl::print::{self, Link, link, print, std140};
use crate::glsl::types::Scalar;
use crate::glsl::{PUSH, TRANSFORM, VERTEX_INPUTS};
use crate::shaderc::Shaderc;
use crate::{CompareFunc, Pack, Program, ProgramSet, Stage, TextureStage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 绑定布局的约定（design.md D4）。
pub const FRAME_SET: u32 = 0;
pub const FRAME_BINDING: u32 = 0;
pub const TRANSFORM_BINDING: u32 = 1;
pub const SAMPLER_SET: u32 = 1;

/// uniform 块里的一个成员。`ty` 是包看到的类型（`bool` 存成 `int`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub ty: String,
    /// 数组长度，不是数组是 `None`
    pub count: Option<u32>,
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockLayout {
    pub members: Vec<Member>,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SamplerKind {
    Float,
    Int,
    Uint,
    /// `sampler2DShadow`
    Shadow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamplerBinding {
    pub name: String,
    /// 1、2、3 维；`cube` 是 6
    pub dim: u32,
    pub array: bool,
    pub kind: SamplerKind,
    /// set 1 里图像的绑定号，采样器是它加 1
    pub binding: u32,
    pub stages: Vec<Stage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VertexInput {
    /// `iris_Position`、`iris_UV0`、`iris_UV2`、`iris_Color`、`iris_Normal`、`mc_Entity`、`at_tangent` 等
    pub name: String,
    /// 固定表里的位置，见 [`crate::glsl::VERTEX_INPUTS`]
    pub location: u32,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FragmentOutput {
    pub location: u32,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DepthMode {
    /// 主画面：近处 1、远处 0
    Reversed,
    /// 阴影：近处 0、远处 1
    Forward,
}

/// 建管线要知道的。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// 用到的每帧 uniform 的名字；布局是整个包共用的 [`Translated::frame`]
    pub frame_uniforms: Vec<String>,
    /// 用到的变换块（[`transform_layout`]）成员
    pub transform_uniforms: Vec<String>,
    /// 用到的 push constant（[`push_layout`]）成员
    pub push_uniforms: Vec<String>,
    pub samplers: Vec<SamplerBinding>,
    /// 包声明的图像，几个阶段合在一起编号
    pub images: Vec<ImageBinding>,
    pub buffers: Vec<BufferBinding>,
    pub inputs: Vec<VertexInput>,
    pub outputs: Vec<FragmentOutput>,
    pub depth: DepthMode,
    /// 有 alpha 测试时的比较方式；参考值在 push constant 的 `iris_currentAlphaTest` 里
    pub alpha_test: Option<crate::CompareFunc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslatedProgram {
    pub vertex: Vec<u32>,
    pub fragment: Vec<u32>,
    /// 几何着色器，在两个阶段中间；只有 [`Shaderc`] 编得了
    pub geometry: Option<Vec<u32>>,
    /// 画地形用的另一个顶点着色器：自己从 set 2、set 3 取数，没有顶点输入。只有画几何体的程序有；
    /// 编不过时是原因
    pub terrain: Option<Result<Vec<u32>, String>>,
    /// 中间产物：规整过的 Vulkan GLSL，查问题用
    pub vertex_glsl: String,
    pub geometry_glsl: Option<String>,
    pub fragment_glsl: String,
    pub manifest: Manifest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Ok(Box<TranslatedProgram>),
    /// 用到的不支持的功能，例如 `几何着色器`、`SSBO`、`自定义图像`
    Unsupported(Vec<String>),
    Error(String),
}

/// 跑多少组（ComputeProgram.getWorkGroups）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Groups {
    /// `workGroups`
    Fixed([u32; 3]),
    /// `workGroupsRender`：画面的几倍，按一组多大分
    Relative([f32; 2]),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageSource {
    /// `colorimgN`、`shadowcolorimgN`
    Target(Target),
    /// `image.<名字>`
    Custom(String),
}

/// 直接读写的图像。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageBinding {
    pub source: ImageSource,
    /// set 1 里的绑定号，接在采样器后面
    pub binding: u32,
}

/// 用到的 SSBO。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BufferBinding {
    /// `bufferObject.<编号>`
    pub number: u32,
    /// set 1 里的绑定号，接在图像后面
    pub binding: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranslatedCompute {
    pub code: Vec<u32>,
    /// 中间产物，查问题用
    pub glsl: String,
    /// 一组多大
    pub local: [u32; 3],
    pub groups: Groups,
    pub samplers: Vec<SamplerBinding>,
    pub images: Vec<ImageBinding>,
    pub buffers: Vec<BufferBinding>,
}

impl TranslatedCompute {
    /// 画面（阴影阶段是阴影图）这么大时跑几组。
    pub fn dispatch(&self, size: [u32; 2]) -> [u32; 3] {
        match self.groups {
            Groups::Fixed(n) => n,
            Groups::Relative(k) => {
                let [x, y] = [0, 1].map(|i| ((size[i] as f32 * k[i]).ceil().max(0.0) as u32).div_ceil(self.local[i]));
                [x, y, 1]
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Translated {
    /// set 0 binding 0
    pub frame: BlockLayout,
    /// 有片元着色器的。键是 [`crate::Program::path`]；关掉的程序不在里面
    pub programs: BTreeMap<String, Outcome>,
    /// 计算着色器。键是程序的路径加后缀，例如 `world0/deferred4_a`；翻不了的是原因
    pub computes: BTreeMap<String, Result<TranslatedCompute, String>>,
}

/// 一个阶段处理好的，还没有输出。
struct Half {
    module: Module,
}

struct Ready {
    vertex: Half,
    geometry: Option<Half>,
    fragment: Half,
    /// 顶点写的；没有几何着色器时也是片元读的
    links: Vec<Link>,
    /// 几何着色器写的
    emits: Vec<Link>,
    samplers: Vec<SamplerUse>,
    images: Vec<ImageUse>,
    /// SSBO 的编号
    buffers: Vec<u32>,
}

impl Ready {
    fn halves(&self) -> impl Iterator<Item = &Module> {
        [Some(&self.vertex), self.geometry.as_ref(), Some(&self.fragment)].into_iter().flatten().map(|h| &h.module)
    }
}

/// 用全部线程翻译。
pub fn translate(pack: &Pack) -> Translated {
    translate_with(pack, 0, None)
}

/// 工作线程的栈。语法树、naga 的前端都是递归的，层数有上限，栈给够（只占地址，用到才占内存）。
pub(crate) const STACK: usize = 256 << 20;

/// `threads` 是 0 时用全部线程。给了 `shaderc` 就能翻带几何着色器的程序。
pub fn translate_with(pack: &Pack, threads: usize, shaderc: Option<&Shaderc>) -> Translated {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).stack_size(STACK).build();
    match pool {
        Ok(p) => p.install(|| run(pack, shaderc)),
        Err(e) => {
            let programs = raster(pack).map(|(_, p)| (p.path(), Outcome::Error(format!("开不了线程：{e}")))).collect();
            Translated { frame: BlockLayout::default(), programs, computes: BTreeMap::new() }
        }
    }
}

/// 要翻译的程序：没关掉、有片元着色器。
fn raster(pack: &Pack) -> impl Iterator<Item = (&ProgramSet, &Program)> {
    pack.sets.values().flat_map(|s| s.programs.values().filter(|p| p.enabled && p.stages.contains_key(&Stage::Fragment)).map(move |p| (s, p)))
}

fn run(pack: &Pack, shaderc: Option<&Shaderc>) -> Translated {
    let mut custom = BTreeMap::new();
    let known: BTreeSet<String> = pack.custom_uniforms().names().map(str::to_string).collect();
    for c in pack.properties.custom.iter().filter(|c| c.is_uniform && known.contains(&c.name)) {
        custom.insert(c.name.clone(), c.ty.clone());
    }
    let list: Vec<&Program> = raster(pack).map(|p| p.1).collect();
    // 第一遍：处理全部程序，收集用到的每帧 uniform
    let first: Vec<Result<Ready, Outcome>> = list.par_iter().map(|p| guard(|| prepare(pack, p, &custom, shaderc.is_some()))).collect();
    let computes: Vec<(&ProgramSet, &Program, &String)> =
        pack.sets.values().flat_map(|s| s.programs.values().filter(|p| p.enabled).flat_map(move |p| p.compute.keys().map(move |k| (s, p, k)))).collect();
    let modules: Vec<Result<Module, Outcome>> =
        computes.par_iter().map(|(_, p, k)| guard(|| module(pack, p, Stage::Compute, &p.compute[*k], &custom))).collect();
    let mut members: BTreeMap<&str, &str> = BTreeMap::new();
    for m in first.iter().flatten().flat_map(|r| r.halves()).chain(modules.iter().flatten()) {
        members.extend(m.frame.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    }
    let frame = std140(members);
    // 第二遍：按整个包共用的布局输出
    let programs = list
        .par_iter()
        .zip(&first)
        .map(|(p, r)| {
            let out = match r {
                Ok(r) => guard(|| finish(pack, p, r, &frame, shaderc)).map_or_else(|o| o, |t| Outcome::Ok(Box::new(t))),
                Err(o) => o.clone(),
            };
            (p.path(), out)
        })
        .collect();
    let computes = computes
        .par_iter()
        .zip(&modules)
        .map(|((set, p, k), m)| {
            let out = match m {
                Ok(m) => guard(|| finish_compute(pack, set, m, &frame, shaderc)),
                Err(o) => Err(o.clone()),
            };
            let why = |o| match o {
                Outcome::Unsupported(v) => format!("不支持{}", v.join("、")),
                Outcome::Error(e) => e,
                Outcome::Ok(_) => String::new(),
            };
            (format!("{}{k}", p.path()), out.map_err(why))
        })
        .collect();
    Translated { frame, programs, computes }
}

/// 程序里的 bug 或者 naga 的崩溃只坏一个程序。
fn guard<T>(f: impl FnOnce() -> Result<T, Outcome>) -> Result<T, Outcome> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|e| {
        let s = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(Outcome::Error(format!("翻译器崩了：{}", s.unwrap_or_default())))
    })
}

/// 阴影程序：正向深度（CommonTransformer.isShadowPass）。
fn is_shadow(name: &str) -> bool {
    name == "shadow" || name.starts_with("shadow_") || name == "dh_shadow"
}

fn family(name: &str) -> Family {
    if name.starts_with("dh_") {
        Family::Distant
    } else if name.starts_with("gbuffers_") || is_shadow(name) {
        Family::Geometry
    } else {
        Family::Fullscreen
    }
}

/// 程序算在 `texture.<阶段>.…` 的哪个阶段里。
pub fn texture_stage(name: &str) -> TextureStage {
    match crate::programs::numbered(name).map(|n| n.0) {
        Some("setup") => TextureStage::Setup,
        Some("begin") => TextureStage::Begin,
        Some("shadowcomp") => TextureStage::ShadowComp,
        Some("prepare") => TextureStage::Prepare,
        Some("deferred") => TextureStage::Deferred,
        Some(_) => TextureStage::Composite,
        None if name == "final" => TextureStage::Composite,
        None => TextureStage::Gbuffers,
    }
}

/// 一个阶段的源码 → 中间表示。
fn module(pack: &Pack, p: &Program, stage: Stage, text: &Result<crate::include::Text, crate::Error>, custom: &BTreeMap<String, String>) -> Result<Module, Outcome> {
    let text = text.as_ref().map_err(|e| Outcome::Error(e.0.clone()))?;
    let at = texture_stage(&p.name);
    let mut overridden: BTreeSet<String> = pack.properties.custom_textures.keys().cloned().collect();
    overridden.extend(pack.properties.textures.iter().filter(|t| t.stage == at).map(|t| t.sampler.clone()));
    let text = crate::pp::preprocess(text, &pack.defines).map_err(|e| Outcome::Error(e.0))?.text;
    let family = if stage == Stage::Compute { Family::Fullscreen } else { family(&p.name) };
    let buffers = pack.properties.buffer_objects.keys().copied().collect();
    let setup = Setup { stage, family, shadow: is_shadow(&p.name), overridden: &overridden, custom, buffers: &buffers, images: &pack.properties.images };
    parse(&text).and_then(|u| lower(&u, &setup)).map_err(|f| {
        let at = f.pos.and_then(|p| text.lines.get(p as usize)).map(|l| format!("{}:{}: ", l.file, l.line)).unwrap_or_default();
        if f.unsupported { Outcome::Unsupported(vec![format!("{}（{at}用到）", f.message)]) } else { Outcome::Error(format!("{at}{}", f.message)) }
    })
}

/// 颜色目标的格式在着色器里怎么写，是哪种数。和 gfx 的 pack/build.rs 实际建的格式一致，不照包写的：
/// 两边对不上在 Vulkan 里是未定义行为。
pub fn image_format(name: &str) -> (&'static str, SamplerKind) {
    use SamplerKind::*;
    match name {
        "R8" => ("r8", Float),
        "RG8" => ("rg8", Float),
        "R8_SNORM" => ("r8_snorm", Float),
        "RG8_SNORM" => ("rg8_snorm", Float),
        "RGB8_SNORM" | "RGBA8_SNORM" => ("rgba8_snorm", Float),
        "R16" => ("r16", Float),
        "RG16" => ("rg16", Float),
        "RGB16" | "RGBA16" => ("rgba16", Float),
        "R16_SNORM" => ("r16_snorm", Float),
        "RG16_SNORM" => ("rg16_snorm", Float),
        "RGB16_SNORM" | "RGBA16_SNORM" => ("rgba16_snorm", Float),
        "R16F" => ("r16f", Float),
        "RG16F" => ("rg16f", Float),
        "RGB16F" | "RGBA16F" | "RGB9_E5" => ("rgba16f", Float),
        "R32F" => ("r32f", Float),
        "RG32F" => ("rg32f", Float),
        "RGB32F" | "RGBA32F" => ("rgba32f", Float),
        "R8I" => ("r8i", Int),
        "RG8I" => ("rg8i", Int),
        "RGB8I" | "RGBA8I" => ("rgba8i", Int),
        "R8UI" => ("r8ui", Uint),
        "RG8UI" => ("rg8ui", Uint),
        "RGB8UI" | "RGBA8UI" => ("rgba8ui", Uint),
        "R16I" => ("r16i", Int),
        "RG16I" => ("rg16i", Int),
        "RGB16I" | "RGBA16I" => ("rgba16i", Int),
        "R16UI" => ("r16ui", Uint),
        "RG16UI" => ("rg16ui", Uint),
        "RGB16UI" | "RGBA16UI" => ("rgba16ui", Uint),
        "R32I" => ("r32i", Int),
        "RG32I" => ("rg32i", Int),
        "RGB32I" | "RGBA32I" => ("rgba32i", Int),
        "R32UI" => ("r32ui", Uint),
        "RG32UI" => ("rg32ui", Uint),
        "RGB32UI" | "RGBA32UI" => ("rgba32ui", Uint),
        "RGB10_A2" => ("rgb10_a2", Float),
        "RGB10_A2UI" => ("rgb10_a2ui", Uint),
        "R11F_G11F_B10F" => ("r11f_g11f_b10f", Float),
        _ => ("rgba8", Float),
    }
}

/// 图像按实际建的格式写，和声明的种类对一遍。`first` 是第一张的绑定号。
fn bind_images(pack: &Pack, set: &ProgramSet, list: &[ImageUse], first: u32) -> Result<(Vec<(ImageUse, &'static str)>, Vec<ImageBinding>), Outcome> {
    let mut out = (Vec::new(), Vec::new());
    for (i, u) in list.iter().enumerate() {
        let (source, name) = match (pack.properties.images.get(&u.name), image_target(&u.name)) {
            (Some(i), _) => (ImageSource::Custom(u.name.clone()), i.format.clone()),
            (None, Some((true, n))) => (ImageSource::Target(Target::ShadowColor(n)), set.directives.shadow.color_buffers.get(n as usize).cloned().unwrap_or_default().format),
            (None, Some((false, n))) => (ImageSource::Target(Target::Color(n)), set.directives.buffer(n).format),
            (None, None) => return Err(Outcome::Error(format!("图像 {} 没有声明", u.name))),
        };
        let (format, kind) = image_format(&name);
        if kind != sampler_kind(false, u.kind) {
            return Err(Outcome::Error(format!("{} 声明的类型和目标的格式 {name} 对不上", u.name)));
        }
        out.0.push((u.clone(), format));
        out.1.push(ImageBinding { source, binding: first + i as u32 });
    }
    Ok(out)
}

fn buffer_numbers<'a>(m: impl Iterator<Item = &'a Module>) -> Vec<u32> {
    m.flat_map(|m| &m.buffers).map(|b| b.number).collect::<BTreeSet<_>>().into_iter().collect()
}

fn bind_buffers(numbers: &[u32], first: usize) -> Vec<BufferBinding> {
    numbers.iter().enumerate().map(|(i, n)| BufferBinding { number: *n, binding: (first + i) as u32 }).collect()
}

fn finish_compute(pack: &Pack, set: &ProgramSet, m: &Module, frame: &BlockLayout, shaderc: Option<&Shaderc>) -> Result<TranslatedCompute, Outcome> {
    let mut samplers = m.samplers.clone();
    samplers.sort();
    let (formats, images) = bind_images(pack, set, &m.images, samplers.len() as u32 * 2)?;
    let numbers = buffer_numbers([m].into_iter());
    let buffers = bind_buffers(&numbers, samplers.len() * 2 + images.len());
    let nothing = BTreeSet::new();
    let text = |shaderc: bool| {
        let t = print::Target {
            stage: Stage::Compute,
            from: &[],
            to: &[],
            shaderc,
            frame,
            samplers: &samplers,
            images: &formats,
            buffers: &numbers,
            shadow: false,
            outputs: &nothing,
            alpha_test: None,
            raw: false,
            pull: None,
            ring: false,
        };
        print(m, &t)
    };
    let glsl = text(shaderc.is_some_and(|s| s.every));
    let own = if shaderc.is_some_and(|s| s.every) { Err(String::new()) } else { compile(&glsl, Stage::Compute, m) };
    // naga 翻不过的再用官方 shaderc 试
    let (glsl, code) = match (own, shaderc) {
        (Ok(code), _) => (glsl, code),
        (Err(e), None) => return Err(Outcome::Error(format!("翻译出来的 GLSL 编不过：{e}"))),
        (Err(e), Some(s)) => {
            let glsl = text(true);
            let code = s.compile(&glsl, Stage::Compute).map_err(|f| Outcome::Error(format!("翻译出来的 GLSL 编不过：{e}；shaderc：{f}")))?;
            (glsl, code)
        }
    };
    let c = &m.compute;
    let groups = c.fixed.map(Groups::Fixed).unwrap_or(Groups::Relative(c.relative.unwrap_or([1.0; 2])));
    let samplers = samplers.iter().enumerate().map(|(i, s)| sampler_binding(i, s, vec![Stage::Compute])).collect();
    Ok(TranslatedCompute { code, glsl, local: c.local, groups, samplers, images, buffers })
}

fn sampler_kind(shadow: bool, kind: Scalar) -> SamplerKind {
    match (shadow, kind) {
        (true, _) => SamplerKind::Shadow,
        (_, Scalar::Int) => SamplerKind::Int,
        (_, Scalar::Uint) => SamplerKind::Uint,
        _ => SamplerKind::Float,
    }
}

/// `i`：两个阶段合起来排第几个。
fn sampler_binding(i: usize, s: &SamplerUse, stages: Vec<Stage>) -> SamplerBinding {
    SamplerBinding { name: s.name.clone(), dim: s.ty.dim, array: s.ty.array, kind: sampler_kind(s.ty.shadow, s.ty.kind), binding: i as u32 * 2, stages }
}

fn prepare(pack: &Pack, p: &Program, custom: &BTreeMap<String, String>, shaderc: bool) -> Result<Ready, Outcome> {
    let mut missing = Vec::new();
    if p.stages.contains_key(&Stage::Geometry) && !shaderc {
        missing.push("几何着色器".to_string());
    }
    if p.stages.contains_key(&Stage::TessControl) || p.stages.contains_key(&Stage::TessEval) {
        missing.push("曲面细分着色器".into());
    }
    if !missing.is_empty() {
        return Err(Outcome::Unsupported(missing));
    }
    let half = |stage: Stage| -> Result<Half, Outcome> {
        let Some(text) = p.stages.get(&stage) else { return Err(Outcome::Error("没有顶点着色器".into())) };
        Ok(Half { module: module(pack, p, stage, text, custom)? })
    };
    let (vertex, fragment) = (half(Stage::Vertex)?, half(Stage::Fragment)?);
    let geometry = if p.stages.contains_key(&Stage::Geometry) { Some(half(Stage::Geometry)?) } else { None };
    let link = |a: &Half, b: &Half| link(&a.module, &b.module).map_err(|f| if f.unsupported { Outcome::Unsupported(vec![f.message]) } else { Outcome::Error(f.message) });
    let links = link(&vertex, geometry.as_ref().unwrap_or(&fragment))?;
    let emits = geometry.as_ref().map_or(Ok(Vec::new()), |g| link(g, &fragment))?;
    let mut r = Ready { vertex, geometry, fragment, links, emits, samplers: Vec::new(), images: Vec::new(), buffers: Vec::new() };
    let mut samplers: Vec<SamplerUse> = r.halves().flat_map(|m| &m.samplers).cloned().collect();
    samplers.sort();
    samplers.dedup();
    r.samplers = samplers;
    let mut images: Vec<ImageUse> = r.halves().flat_map(|m| &m.images).cloned().collect();
    images.sort_by(|a, b| a.name.cmp(&b.name));
    images.dedup();
    if let Some(w) = images.windows(2).find(|w| w[0].name == w[1].name) {
        return Err(Outcome::Error(format!("图像 {} 在两个阶段里的类型不一样", w[0].name)));
    }
    r.images = images;
    r.buffers = buffer_numbers(r.halves());
    if !shaderc && r.halves().any(|m| m.atomics) {
        return Err(Outcome::Unsupported(vec!["原子操作（要官方 shaderc）".into()]));
    }
    Ok(r)
}

fn finish(pack: &Pack, p: &Program, r: &Ready, frame: &BlockLayout, shaderc: Option<&Shaderc>) -> Result<TranslatedProgram, Outcome> {
    let shadow = is_shadow(&p.name);
    let (v, f) = (&r.vertex.module, &r.fragment.module);
    let target = |i: u32| {
        if p.name == "final" {
            return (i == 0).then_some(Target::Screen);
        }
        let n = *p.directives.draw_buffers.get(i as usize)?;
        Some(if shadow || p.name.starts_with("shadowcomp") { Target::ShadowColor(n) } else { Target::Color(n) })
    };
    let outputs: Vec<FragmentOutput> = f.outputs.keys().filter_map(|i| Some(FragmentOutput { location: *i, target: target(*i)? })).collect();
    let alpha_test = match pack.properties.alpha_test.get(&p.name) {
        _ if family(&p.name) != Family::Geometry || f.alpha.is_none() => None,
        Some(t) => Some(t.func).filter(|f| *f != CompareFunc::Always),
        None => Some(CompareFunc::Greater),
    };
    let kept: BTreeSet<u32> = outputs.iter().map(|o| o.location).collect();
    let raw = r.geometry.is_some();
    let distant = family(&p.name) == Family::Distant;
    if distant && raw {
        return Err(Outcome::Unsupported(vec!["远景程序的几何着色器".into()]));
    }
    // 最后一个位置留给分圈用的
    if distant && r.links.len() > 31 {
        return Err(Outcome::Error(format!("远景程序的阶段之间传的量要 {} 个位置，最多 31", r.links.len())));
    }
    let ring = distant;
    let set = pack.sets.get(&p.dir).ok_or_else(|| Outcome::Error(format!("没有维度目录 {}", p.dir)))?;
    let (formats, images) = bind_images(pack, set, &r.images, r.samplers.len() as u32 * 2)?;
    let buffers = bind_buffers(&r.buffers, r.samplers.len() * 2 + images.len());
    // 开了调试开关时全部阶段都用 shaderc
    let every = shaderc.filter(|s| s.every);
    let text = |m: &Module, stage: Stage, pull: Option<print::Pull>| {
        let (from, to): (&[Link], &[Link]) = match stage {
            Stage::Vertex => (&[], &r.links),
            Stage::Geometry => (&r.links, &r.emits),
            _ => (if raw { &r.emits } else { &r.links }, &[]),
        };
        let shaderc = every.is_some() || stage == Stage::Geometry || m.atomics;
        print(m, &print::Target { stage, from, to, shaderc, frame, samplers: &r.samplers, images: &formats, buffers: &r.buffers, shadow, outputs: &kept, alpha_test, raw, pull, ring: ring && stage == Stage::Fragment })
    };
    let build = |glsl: &str, stage: Stage, m: &Module| match (stage, every, shaderc) {
        (Stage::Geometry, _, Some(s)) | (_, Some(s), _) => s.compile(glsl, stage),
        // naga 的前端没有原子操作
        (_, _, Some(s)) if m.atomics => s.compile(glsl, stage),
        _ => compile(glsl, stage, m),
    };
    let (vertex_glsl, fragment_glsl) = (text(v, Stage::Vertex, None), text(f, Stage::Fragment, None));
    let geometry_glsl = r.geometry.as_ref().map(|g| text(&g.module, Stage::Geometry, None));
    let spirv = |glsl: &str, stage: Stage, m: &Module| {
        let what = match stage {
            Stage::Vertex => "顶点着色器",
            Stage::Geometry => "几何着色器",
            _ => "片元着色器",
        };
        build(glsl, stage, m).map_err(|e| Outcome::Error(format!("{what} 翻译出来的 GLSL 编不过：{e}")))
    };
    let (vertex, fragment) = (spirv(&vertex_glsl, Stage::Vertex, v)?, spirv(&fragment_glsl, Stage::Fragment, f)?);
    let geometry = match (&r.geometry, &geometry_glsl) {
        (Some(g), Some(glsl)) => Some(spirv(glsl, Stage::Geometry, &g.module)?),
        _ => None,
    };
    let terrain = (family(&p.name) != Family::Fullscreen).then(|| {
        let ao_level = pack.sets.get(&p.dir).map_or(1.0, |s| s.directives.ambient_occlusion_level);
        let pull = print::Pull { separate_ao: pack.properties.flag("separateAo", false), ao_level, distant };
        build(&text(v, Stage::Vertex, Some(pull)), Stage::Vertex, v)
    });
    let union = |of: &dyn Fn(&Module) -> Vec<String>| r.halves().flat_map(of).collect::<BTreeSet<_>>();
    let mut push = union(&|m| m.push.iter().cloned().collect());
    if alpha_test.is_some() {
        push.insert("iris_currentAlphaTest".into());
    }
    let manifest = Manifest {
        frame_uniforms: union(&|m| m.frame.keys().cloned().collect()).into_iter().collect(),
        transform_uniforms: union(&|m| m.transform.iter().cloned().collect()).into_iter().collect(),
        push_uniforms: push.into_iter().collect(),
        samplers: r
            .samplers
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let stages = [(Stage::Vertex, Some(v)), (Stage::Geometry, r.geometry.as_ref().map(|g| &g.module)), (Stage::Fragment, Some(f))];
                sampler_binding(i, s, stages.iter().filter(|m| m.1.is_some_and(|m| m.samplers.contains(s))).map(|m| m.0).collect())
            })
            .collect(),
        images,
        buffers,
        inputs: v.inputs.iter().map(|i| VertexInput { name: VERTEX_INPUTS[*i].0.into(), location: *i as u32, ty: VERTEX_INPUTS[*i].1.into() }).collect(),
        outputs,
        depth: if shadow { DepthMode::Forward } else { DepthMode::Reversed },
        alpha_test,
    };
    Ok(TranslatedProgram { vertex, geometry, fragment, terrain, vertex_glsl, geometry_glsl, fragment_glsl, manifest })
}

/// 规整过的 GLSL → SPIR-V 1.3。
fn compile(glsl: &str, stage: Stage, m: &Module) -> Result<Vec<u32>, String> {
    use naga::front::glsl::{Frontend, Options};
    let stage = match stage {
        Stage::Vertex => naga::ShaderStage::Vertex,
        Stage::Compute => naga::ShaderStage::Compute,
        _ => naga::ShaderStage::Fragment,
    };
    let mut ir = Frontend::default().parse(&Options::from(stage), glsl).map_err(|e| {
        let lines: Vec<String> = e.errors.iter().take(4).map(|e| format!("第 {} 行：{}", e.location(glsl).map_or(0, |l| l.line_number), e.kind)).collect();
        lines.join("；")
    })?;
    for (i, g) in m.gathers.iter().enumerate() {
        gather(&mut ir, i, g).ok_or("gather 换不进去")?;
    }
    // noperspective 在 Vulkan 里总是能用的
    let mut caps = naga::valid::Capabilities::IMMEDIATES | naga::valid::Capabilities::LINEAR_INTERPOLATION;
    if stage == naga::ShaderStage::Compute {
        caps |= naga::valid::Capabilities::STORAGE_TEXTURE_16BIT_NORM_FORMATS;
        for (_, f) in ir.functions.iter_mut() {
            let memory = f.name.as_deref() == Some("iris_memory");
            barriers(&mut f.body, memory);
        }
    }
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps).validate(&ir).map_err(|e| {
        let mut s = e.to_string();
        let mut c: Option<&dyn std::error::Error> = std::error::Error::source(e.as_inner());
        while let Some(x) = c {
            s = format!("{s}：{x}");
            c = x.source();
        }
        s
    })?;
    // 不翻 y、不改深度（translate 自己换算过），不加循环上限
    let mut options =
        naga::back::spv::Options { lang_version: (1, 3), flags: naga::back::spv::WriterFlags::empty(), force_loop_bounding: false, ..Default::default() };
    if stage == naga::ShaderStage::Compute {
        // OpenGL 里读到图像外面是 0，Vulkan 里没有定义；shared 的初值本来就没有定义，不清
        options.bounds_check_policies.image_load = naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite;
        options.zero_initialize_workgroup_memory = naga::back::spv::ZeroInitializeWorkgroupMemoryMode::None;
    }
    naga::back::spv::write_vec(&ir, &info, &options, None).map_err(|e| e.to_string())
}

/// naga 的 GLSL 前端把 `barrier()` 做成连 subgroup 也算的，要另外的显卡特性，GLSL 里也没有这个意思，去掉。
/// `memory`：是占 `memoryBarrier()` 位置的，换成只管内存、不等别的线程的。
fn barriers(b: &mut naga::Block, memory: bool) {
    use naga::Statement as S;
    for s in b.iter_mut() {
        match s {
            S::ControlBarrier(flags) => {
                let flags = *flags - naga::Barrier::SUB_GROUP;
                *s = if memory { S::MemoryBarrier(flags) } else { S::ControlBarrier(flags) };
            }
            S::Block(b) => barriers(b, memory),
            S::If { accept, reject, .. } => {
                barriers(accept, memory);
                barriers(reject, memory);
            }
            S::Switch { cases, .. } => cases.iter_mut().for_each(|c| barriers(&mut c.body, memory)),
            S::Loop { body, continuing, .. } => {
                barriers(body, memory);
                barriers(continuing, memory);
            }
            _ => {}
        }
    }
}

/// naga 的 GLSL 前端没有 textureGather，中间表示里有：把占位的函数换成真的。
fn gather(ir: &mut naga::Module, i: usize, g: &Gather) -> Option<()> {
    use naga::{Block, Expression, Literal, Span, Statement, SwizzleComponent};
    let name = format!("iris_gather{i}");
    let f = ir.functions.iter_mut().map(|f| f.1).find(|f| f.name.as_ref() == Some(&name))?;
    let (image, sampler) = f.expressions.iter().find_map(|(_, e)| match e {
        Expression::ImageSample { image, sampler, .. } => Some((f.expressions[*image].clone(), f.expressions[*sampler].clone())),
        _ => None,
    })?;
    let offset = match g.offset {
        Some(o) => {
            let i32_ = ir.types.insert(
                naga::Type { name: None, inner: naga::TypeInner::Vector { size: naga::VectorSize::Bi, scalar: naga::Scalar::I32 } },
                Span::UNDEFINED,
            );
            Some((i32_, o))
        }
        None => None,
    };
    let mut e = naga::Arena::new();
    let mut body = Block::new();
    let image = e.append(image, Span::UNDEFINED);
    let sampler = e.append(sampler, Span::UNDEFINED);
    let coordinate = e.append(Expression::FunctionArgument(0), Span::UNDEFINED);
    let depth_ref = (f.arguments.len() > 1).then(|| e.append(Expression::FunctionArgument(1), Span::UNDEFINED));
    let offset = offset.map(|(ty, o)| {
        let components = o.map(|v| e.append(Expression::Literal(Literal::I32(v)), Span::UNDEFINED)).to_vec();
        e.append(Expression::Compose { ty, components }, Span::UNDEFINED)
    });
    let part = [SwizzleComponent::X, SwizzleComponent::Y, SwizzleComponent::Z, SwizzleComponent::W][g.component as usize];
    let start = e.len();
    let sample = Expression::ImageSample {
        image,
        sampler,
        gather: Some(part),
        coordinate,
        array_index: None,
        offset,
        level: naga::SampleLevel::Zero,
        depth_ref,
        clamp_to_edge: false,
    };
    let value = e.append(sample, Span::UNDEFINED);
    body.push(Statement::Emit(e.range_from(start)), Span::UNDEFINED);
    body.push(Statement::Return { value: Some(value) }, Span::UNDEFINED);
    f.expressions = e;
    f.body = body;
    f.local_variables.clear();
    f.named_expressions.clear();
    Some(())
}

/// 变换块的固定布局：set 0 binding 1。
pub fn transform_layout() -> BlockLayout {
    std140(TRANSFORM.iter().copied())
}

/// push constant 的固定布局。
pub fn push_layout() -> BlockLayout {
    std140(PUSH.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noperspective_varyings_compile() {
        let fsh = "#version 130\nnoperspective in vec2 uv;\nvoid main() { gl_FragData[0] = vec4(uv, 0.0, 1.0); }";
        let vsh = "#version 130\nnoperspective out vec2 uv;\nvoid main() { gl_Position = ftransform(); uv = gl_Vertex.xy; }";
        let files = [("composite.vsh", vsh), ("composite.fsh", fsh)].map(|(n, s)| (n, s.as_bytes().to_vec()));
        let source = crate::Source::from_files("t", files);
        let pack = Pack::load(&source, &BTreeMap::new(), &crate::Env::default()).unwrap();
        match &translate_with(&pack, 1, None).programs["composite"] {
            Outcome::Ok(p) => assert!(p.fragment_glsl.contains("noperspective in vec2")),
            o => panic!("{o:?}"),
        }
    }

    /// 接近层数上限的合法源码走完全程（解析、naga 的前端、校验、输出都是递归的），不爆栈。
    #[test]
    fn deepest_allowed_expression_compiles() {
        let sum = " + uv.x".repeat(1900);
        let fsh = format!("#version 130\nin vec2 uv;\nvoid main() {{ gl_FragData[0] = vec4(uv.y{sum}); }}");
        let vsh = "#version 130\nout vec2 uv;\nvoid main() { gl_Position = ftransform(); uv = gl_Vertex.xy; }";
        let source = crate::Source::from_files("t", [("composite.vsh", vsh.to_string()), ("composite.fsh", fsh)]);
        let pack = Pack::load(&source, &BTreeMap::new(), &crate::Env::default()).unwrap();
        let o = &translate_with(&pack, 1, None).programs["composite"];
        assert!(matches!(o, Outcome::Ok(_)), "{o:?}");
    }
}
