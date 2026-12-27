//! 一帧怎么跑：全屏阶段读写哪一张、帧首清除、帧末抄回、几何体用哪个程序。只做计算，不碰显卡。
//! 照 Iris 82c5f0ad net/irisshaders/iris/{pipeline/CompositeRenderer,pipeline/FinalPassRenderer,
//! shadows/ShadowCompositeRenderer,targets/ClearPassCreator,targets/WorldRenderTargets}.java。
//!
//! 每个颜色目标有主、副两张。全屏程序写的是没在读的那一张，写完交换；几何体写正在读的那一张。

use crate::directives::Target;
use crate::programs::{ProgramSet, Stage, numbered};
use crate::translate::{ImageSource, TranslatedCompute};
use crate::{BlendMode, BufferDirectives, Error, Extent, Outcome, Pack, ParticleOrdering, Result, ShaderProperties, Translated};
use std::collections::{BTreeMap, BTreeSet};

/// 目标的编号 → 正在读的是不是副的那一张，只列副的。
pub type Flipped = BTreeSet<u32>;

#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    pub target: u32,
    /// 写副的那一张
    pub alt: bool,
}

/// 一个全屏程序。
#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    /// [`crate::Program::path`]
    pub program: String,
    /// 先依次跑的计算着色器，[`Translated::computes`] 的键
    pub computes: Vec<String>,
    /// 有全屏程序；没有的只跑计算
    pub draw: bool,
    /// 读的时候哪些目标读副的那一张
    pub reads: Flipped,
    /// 这个阶段里前面的程序翻过哪些目标；`texture.<阶段>.<目标>` 给的 PNG 对它们不再顶替
    pub turned: BTreeSet<u32>,
    /// 次序就是片元输出的次序；`final` 写屏幕，是空的
    pub writes: Vec<Write>,
    /// 跑之前要生成 mipmap 的目标，生成在正在读的那一张上
    pub mipmaps: BTreeSet<u32>,
    /// `scale.<程序>`：缩放、x 偏移、y 偏移
    pub viewport: [f32; 3],
    /// 写了 `blend.<程序>` 才有；里面的 `None` 是关掉
    pub blend: Option<Option<BlendMode>>,
    pub buffer_blend: BTreeMap<u32, Option<BlendMode>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clear {
    /// 雾的颜色，不透明
    Fog,
    Color([f32; 4]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorTarget {
    /// 例如 `RGBA16F`
    pub format: String,
    pub size: [Extent; 2],
    /// 每帧开头清成什么，主副两张都清；`None` 是不清
    pub clear: Option<Clear>,
    /// 刚建好时清成什么
    pub first: Clear,
}

impl ColorTarget {
    pub fn pixels(&self, screen: [u32; 2]) -> [u32; 2] {
        std::array::from_fn(|i| match self.size[i] {
            Extent::Relative(k) => (screen[i] as f32 * k) as u32,
            Extent::Pixels(n) => n,
        }.max(1))
    }
}

/// 要画的一类几何体。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Geometry {
    SkyBasic,
    SkyTextured,
    TerrainSolid,
    TerrainCutout,
    Water,
    Block,
    BlockTranslucent,
    Entities,
    EntitiesTranslucent,
    Hand,
    HandWater,
    Particles,
    ParticlesTranslucent,
    Weather,
    Clouds,
    Line,
    Basic,
    DamagedBlock,
    ShadowSolid,
    ShadowCutout,
    ShadowWater,
    ShadowEntities,
    ShadowBlock,
    DhTerrain,
    DhWater,
    DhShadow,
}

impl Geometry {
    pub const ALL: [Geometry; 26] = {
        use Geometry::*;
        [
            SkyBasic, SkyTextured, TerrainSolid, TerrainCutout, Water, Block, BlockTranslucent, Entities, EntitiesTranslucent, Hand, HandWater,
            Particles, ParticlesTranslucent, Weather, Clouds, Line, Basic, DamagedBlock, ShadowSolid, ShadowCutout, ShadowWater, ShadowEntities,
            ShadowBlock, DhTerrain, DhWater, DhShadow,
        ]
    };

    pub fn program(self) -> &'static str {
        use Geometry::*;
        match self {
            SkyBasic => "gbuffers_skybasic",
            SkyTextured => "gbuffers_skytextured",
            TerrainSolid => "gbuffers_terrain_solid",
            TerrainCutout => "gbuffers_terrain_cutout",
            Water => "gbuffers_water",
            Block => "gbuffers_block",
            BlockTranslucent => "gbuffers_block_translucent",
            Entities => "gbuffers_entities",
            EntitiesTranslucent => "gbuffers_entities_translucent",
            Hand => "gbuffers_hand",
            HandWater => "gbuffers_hand_water",
            Particles => "gbuffers_particles",
            ParticlesTranslucent => "gbuffers_particles_translucent",
            Weather => "gbuffers_weather",
            Clouds => "gbuffers_clouds",
            Line => "gbuffers_line",
            Basic => "gbuffers_basic",
            DamagedBlock => "gbuffers_damagedblock",
            ShadowSolid => "shadow_solid",
            ShadowCutout => "shadow_cutout",
            ShadowWater => "shadow_water",
            ShadowEntities => "shadow_entities",
            ShadowBlock => "shadow_block",
            DhTerrain => "dh_terrain",
            DhWater => "dh_water",
            DhShadow => "dh_shadow",
        }
    }

    pub fn is_shadow(self) -> bool {
        self.program().contains("shadow")
    }
}

impl FramePlan {
    /// 画这一类几何体时哪些目标是翻过的；读和写用同一份。
    pub fn flips(&self, g: Geometry) -> &Flipped {
        if self.late.contains(&g) { &self.translucent } else { &self.opaque }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FramePlan {
    /// 只在目标刚建好时跑一次的计算着色器
    pub setup: Vec<Pass>,
    pub begin: Vec<Pass>,
    /// `shadow.csh`：每帧在清 shadowcolorN 之前跑
    pub shadow_first: Vec<Pass>,
    /// 读写的是 shadowcolorN
    pub shadowcomp: Vec<Pass>,
    pub prepare: Vec<Pass>,
    pub deferred: Vec<Pass>,
    pub composite: Vec<Pass>,
    pub last: Option<Pass>,
    /// 没有 `final` 时把 colortex0 直接贴到屏幕，读的是不是副的那一张
    pub copy_alt: bool,
    /// 几何体读写的那一张：不透明的、半透明的
    pub opaque: Flipped,
    pub translucent: Flipped,
    /// 在 `deferred` 之后画的几何体
    pub late: BTreeSet<Geometry>,
    /// 用到的颜色目标
    pub targets: BTreeMap<u32, ColorTarget>,
    /// 用到的 shadowcolorN；边长是阴影图的分辨率
    pub shadow_targets: BTreeMap<u32, ColorTarget>,
    /// 有没有阴影这一遍
    pub shadow: bool,
    /// `prepare` 在阴影之前跑
    pub prepare_first: bool,
    /// 帧末从副的抄回主的
    pub swaps: Vec<u32>,
    pub shadow_swaps: Vec<u32>,
    /// 几何体 → 程序的路径；一个能用的都没有就不在里面
    pub geometry: BTreeMap<Geometry, String>,
    /// 几何体程序的路径 → 依次写哪几个目标（阴影的是 shadowcolorN）
    pub buffers: BTreeMap<String, Vec<u32>>,
    /// shadowcomp 跑完以后哪些 shadowcolorN 读副的那一张
    pub shadow_read: Flipped,
    /// 绕过了哪些程序、为什么，写日志用
    pub notes: Vec<String>,
}

/// 哪些几何体在 `deferred` 之后画（design.md D11）：实体分不分开看 `separateEntityDraws`，
/// 粒子看 `particles.ordering`，没写时照 IrisRenderingPipeline 的默认值。
fn late(props: &ShaderProperties, deferred: bool) -> BTreeSet<Geometry> {
    use Geometry::*;
    let mut v = BTreeSet::from([DhWater, Water, HandWater, Weather, Clouds]);
    let separate = props.flag("separateEntityDraws", false);
    if separate {
        v.extend([EntitiesTranslucent, BlockTranslucent]);
    }
    match props.particles.unwrap_or(if deferred && !separate { ParticleOrdering::After } else { ParticleOrdering::Mixed }) {
        ParticleOrdering::Before => {}
        ParticleOrdering::Mixed => v.extend([ParticlesTranslucent]),
        ParticleOrdering::After => v.extend([Particles, ParticlesTranslucent]),
    }
    v
}

struct Builder<'a> {
    set: &'a ProgramSet,
    props: &'a ShaderProperties,
    done: &'a BTreeMap<String, Outcome>,
    computes: &'a BTreeMap<String, std::result::Result<TranslatedCompute, String>>,
    notes: Vec<String>,
    /// 正在排的阶段里翻过的；`final` 接着 composite 的
    turned: BTreeSet<u32>,
}

/// 屏幕尺寸只影响"一个程序写的几个目标一样大"的检查。
pub fn plan(pack: &Pack, set: &ProgramSet, translated: &Translated, screen: [u32; 2]) -> Result<FramePlan> {
    let props = &pack.properties;
    let mut b = Builder { set, props, done: &translated.programs, computes: &translated.computes, notes: Vec::new(), turned: BTreeSet::new() };
    let mut p = FramePlan::default();

    let mut flip = Flipped::new();
    for n in b.numbered("setup") {
        p.setup.extend(b.only_computes(n)?);
    }
    p.begin = b.stage("begin", &mut flip)?;
    p.prepare = b.stage("prepare", &mut flip)?;
    p.opaque = flip.clone();
    p.deferred = b.stage("deferred", &mut flip)?;
    p.translucent = flip.clone();
    p.composite = b.stage("composite", &mut flip)?;
    if set.get("final").is_some() {
        p.last = b.pass("final", &flip)?.filter(|f| f.draw).map(|mut f| {
            f.writes.clear();
            f
        });
    }
    p.copy_alt = flip.contains(&0);

    for g in Geometry::ALL {
        if let Some(path) = b.geometry(g.program()) {
            p.geometry.insert(g, path);
        }
    }
    // 没有 dh_terrain 的包不画远景（LodRendererEvents.cancelUnsupportedPass）
    if !p.geometry.contains_key(&Geometry::DhTerrain) || !pack.defines.iter().any(|d| d.0 == "DISTANT_HORIZONS") {
        [Geometry::DhTerrain, Geometry::DhWater, Geometry::DhShadow].iter().for_each(|g| drop(p.geometry.remove(g)));
    }
    if !props.flag("dhShadow.enabled", false) {
        p.geometry.remove(&Geometry::DhShadow);
    }
    p.shadow = props.flag("shadow.enabled", true) && p.geometry.contains_key(&Geometry::ShadowSolid);
    p.prepare_first = props.flag("prepareBeforeShadow", false);
    p.late = late(props, !p.deferred.is_empty());
    let mut shadow_flip = Flipped::new();
    if p.shadow {
        p.shadow_first = b.only_computes("shadow")?.into_iter().collect();
        p.shadowcomp = b.stage("shadowcomp", &mut shadow_flip)?;
    }

    // 用到的目标：声明要写的（着色器没赋值的也算）、采样到的
    let mut color = BTreeSet::from([0]);
    let mut shadow_color = BTreeSet::new();
    let fullscreen = [&p.begin, &p.prepare, &p.deferred, &p.composite];
    color.extend(fullscreen.into_iter().flatten().flat_map(|x| &x.writes).map(|w| w.target));
    shadow_color.extend(p.shadowcomp.iter().flat_map(|x| &x.writes).map(|w| w.target));
    for (g, path) in &p.geometry {
        let buffers = set.programs.values().find(|x| x.path() == *path).map(|x| &x.directives.draw_buffers);
        let buffers = buffers.cloned().unwrap_or_default();
        (if g.is_shadow() { &mut shadow_color } else { &mut color }).extend(&buffers);
        p.buffers.insert(path.clone(), buffers);
    }
    let passes = [&p.setup, &p.begin, &p.shadow_first, &p.shadowcomp, &p.prepare, &p.deferred, &p.composite];
    let passes: Vec<&Pass> = passes.into_iter().flatten().chain(&p.last).collect();
    let drawn = passes.iter().filter(|x| x.draw).map(|x| &x.program).chain(p.geometry.values()).filter_map(|path| match b.done.get(path) {
        Some(Outcome::Ok(t)) => Some(&t.manifest.samplers),
        _ => None,
    });
    let computes: Vec<_> = passes.iter().flat_map(|x| &x.computes).filter_map(|k| b.computes.get(k)?.as_ref().ok()).collect();
    for s in drawn.chain(computes.iter().map(|c| &c.samplers)).flatten() {
        if let Some(n) = crate::directives::buffer_index(&s.name) {
            color.insert(n);
        } else if let Some(n) = shadow_index(&s.name) {
            shadow_color.insert(n);
        }
    }
    for i in computes.iter().flat_map(|c| &c.images) {
        match i.source {
            ImageSource::Target(Target::Color(n)) => _ = color.insert(n),
            ImageSource::Target(Target::ShadowColor(n)) => _ = shadow_color.insert(n),
            ImageSource::Target(Target::Screen) | ImageSource::Custom(_) => {}
        }
    }
    let full = [Extent::Relative(1.0); 2];
    for n in color {
        let first = match n {
            0 => Clear::Fog,
            1 => Clear::Color([1.0; 4]),
            _ => Clear::Color([0.0; 4]),
        };
        let size = props.buffer_size.get(&format!("colortex{n}")).copied().unwrap_or(full);
        p.targets.insert(n, target(set.directives.buffer(n), size, first));
    }
    let edge = [Extent::Pixels(set.directives.shadow.resolution); 2];
    for n in shadow_color {
        let d = set.directives.shadow.color_buffers.get(n as usize).cloned().unwrap_or_default();
        p.shadow_targets.insert(n, target(d, edge, Clear::Color([1.0; 4])));
    }

    // 翻过、又不清除的，帧末抄回去，下一帧开头两张的角色才对得上
    let keep = |t: &BTreeMap<u32, ColorTarget>, f: &Flipped| f.iter().copied().filter(|n| t.get(n).is_some_and(|t| t.clear.is_none())).collect();
    p.swaps = keep(&p.targets, &flip);
    p.shadow_swaps = keep(&p.shadow_targets, &shadow_flip);

    for pass in [&p.begin, &p.prepare, &p.deferred, &p.composite].into_iter().flatten() {
        let sizes: Vec<[u32; 2]> = pass.writes.iter().filter_map(|w| p.targets.get(&w.target)).map(|t| t.pixels(screen)).collect();
        if sizes.iter().any(|s| *s != sizes[0]) {
            let list: Vec<String> = pass.writes.iter().zip(&sizes).map(|(w, s)| format!("colortex{} {}×{}", w.target, s[0], s[1])).collect();
            return crate::err(format!("{} 要写的目标尺寸不一样：{}", pass.program, list.join("、")));
        }
    }
    p.shadow_read = shadow_flip;
    p.notes = b.notes;
    Ok(p)
}

fn target(d: BufferDirectives, size: [Extent; 2], default: Clear) -> ColorTarget {
    let first = d.clear_color.map_or(default, Clear::Color);
    ColorTarget { format: d.format, size, clear: d.clear.then_some(first), first }
}

/// `shadowcolor`、`shadowcolor3` → 编号。
pub fn shadow_index(name: &str) -> Option<u32> {
    match name.strip_prefix("shadowcolor")? {
        "" => Some(0),
        n => n.parse().ok().filter(|n| *n < 8),
    }
}

impl<'a> Builder<'a> {
    /// 名字对得上一组带编号的全屏程序，按先后跑；`flip` 是跑完以后的状态。
    fn stage(&mut self, array: &str, flip: &mut Flipped) -> Result<Vec<Pass>> {
        let turn = |flip: &mut Flipped, n: u32| {
            if !flip.remove(&n) {
                flip.insert(n);
            }
        };
        self.turned.clear();
        for (n, on) in self.flips(&format!("{array}_pre")) {
            if on {
                turn(flip, n);
            }
        }
        let mut out = Vec::new();
        for name in self.numbered(array) {
            if self.set.get(name).is_none() {
                continue;
            }
            let Some(pass) = self.pass(name, flip)? else { continue };
            // 只有计算的不翻目标（CompositeRenderer 的 ComputeOnlyPass）
            if !pass.draw {
                out.push(pass);
                continue;
            }
            let explicit = self.flips(name);
            for w in &pass.writes {
                if explicit.get(&w.target).copied().unwrap_or(true) {
                    turn(flip, w.target);
                    self.turned.insert(w.target);
                }
            }
            // 写成 true 的再翻一次：本来就要写的等于没翻，和 Iris 一样
            for (n, on) in explicit {
                if on {
                    turn(flip, n);
                    self.turned.insert(n);
                }
            }
            out.push(pass);
        }
        Ok(out)
    }

    fn flips(&self, program: &str) -> BTreeMap<u32, bool> {
        // shadowcomp 也写 colortexN，指的是同号的 shadowcolorN，和 Iris 一样
        self.props.flip.get(program).into_iter().flatten().filter_map(|(n, on)| Some((crate::directives::buffer_index(n)?, *on))).collect()
    }

    /// 一组带编号的程序的名字，按编号排。
    fn numbered(&self, array: &str) -> Vec<&'a str> {
        let mut names: Vec<(u32, &str)> =
            self.set.programs.keys().filter_map(|n| numbered(n).filter(|(a, _)| *a == array).map(|(_, i)| (i, n.as_str()))).collect();
        names.sort();
        names.into_iter().map(|n| n.1).collect()
    }

    /// 程序的计算着色器；有一个不能用，整个包就不能用（Iris 编译时直接抛错）。
    fn computes(&self, name: &str) -> Result<Vec<String>> {
        let program = &self.set.programs[name];
        let mut out = Vec::new();
        for suffix in program.compute.keys() {
            let key = format!("{}{suffix}", program.path());
            match self.computes.get(&key) {
                Some(Ok(_)) => out.push(key),
                Some(Err(why)) => return Err(Error(format!("计算着色器 {key}：{why}"))),
                None => return Err(Error(format!("计算着色器 {key} 没有翻译"))),
            }
        }
        Ok(out)
    }

    /// 只跑计算的一遍，目标都没翻过。
    fn only_computes(&self, name: &str) -> Result<Option<Pass>> {
        if !self.set.programs.get(name).is_some_and(|p| p.enabled) {
            return Ok(None);
        }
        let computes = self.computes(name)?;
        Ok((!computes.is_empty()).then(|| self.compute_pass(name, computes, Flipped::new(), BTreeSet::new())))
    }

    fn compute_pass(&self, name: &str, computes: Vec<String>, reads: Flipped, turned: BTreeSet<u32>) -> Pass {
        Pass {
            program: self.set.programs[name].path(),
            computes,
            draw: false,
            reads,
            turned,
            writes: Vec::new(),
            mipmaps: BTreeSet::new(),
            viewport: [1.0, 0.0, 0.0],
            blend: None,
            buffer_blend: BTreeMap::new(),
        }
    }

    /// 计算着色器、全屏程序有错的整个包都不能用。
    fn pass(&mut self, name: &str, flip: &Flipped) -> Result<Option<Pass>> {
        let program = &self.set.programs[name];
        let path = program.path();
        let computes = self.computes(name)?;
        if !program.stages.contains_key(&Stage::Fragment) {
            return Ok((!computes.is_empty()).then(|| self.compute_pass(name, computes, flip.clone(), self.turned.clone())));
        }
        match self.done.get(&path) {
            Some(Outcome::Ok(_)) => {}
            Some(Outcome::Unsupported(why)) => return Err(Error(format!("{path} 用到不支持的{}", why.join("、")))),
            Some(Outcome::Error(e)) => return Err(Error(format!("{path}：{e}"))),
            None => return Err(Error(format!("{path} 没有翻译"))),
        }
        let d = &program.directives;
        Ok(Some(Pass {
            computes,
            draw: true,
            reads: flip.clone(),
            turned: self.turned.clone(),
            writes: d.draw_buffers.iter().map(|&target| Write { target, alt: !flip.contains(&target) }).collect(),
            mipmaps: d.mipmapped.clone(),
            viewport: self.props.scale.get(name).copied().unwrap_or([1.0, 0.0, 0.0]),
            blend: self.props.blend.get(name).copied(),
            buffer_blend: self.props.buffer_blend.get(name).cloned().unwrap_or_default(),
            program: path,
        }))
    }

    /// 照回退链找第一个翻译得过的。
    fn geometry(&mut self, name: &str) -> Option<String> {
        let mut name = name;
        loop {
            let p = self.set.resolve(name)?;
            let path = p.path();
            let why = match self.done.get(&path) {
                Some(Outcome::Ok(_)) => return Some(path),
                Some(Outcome::Unsupported(why)) => format!("不支持{}", why.join("、")),
                Some(Outcome::Error(e)) => e.clone(),
                None => "没有翻译".into(),
            };
            let note = format!("不用 {path}：{why}");
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
            name = crate::programs::fallback(&p.name)?;
        }
    }
}
