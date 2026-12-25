//! 一个光影包的全部管线。只碰设备，不碰队列和引擎的资源，可以在后台线程上建。

use super::build::{self, CRUMBLING, Format, Program, R, Recipe, Vertices};
use super::{ADD, FullPass, PackSource, TRANSLUCENT, compiled, entity, sky, stem};
use ash::vk;
use shaderpack::BlendMode;
use shaderpack::plan::Geometry;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// 画一类几何体的管线。
pub struct Draw {
    pub program: Program,
    pub writes: Vec<u32>,
    /// 传给 alpha 测试的参考值
    pub alpha: f32,
}

pub struct Programs {
    pub(super) passes: Vec<FullPass>,
    /// begin、shadowcomp、prepare、deferred、composite、final 各在 `passes` 里到哪里为止
    pub(super) ends: [usize; 6],
    pub(super) geometry: BTreeMap<Geometry, Draw>,
    /// 和 [`sky::KINDS`] 对应
    pub(super) sky_draws: Vec<Option<Draw>>,
    /// set 0、set 2（引擎的，不归这里销毁）、set 3
    pub(super) layouts: [vk::DescriptorSetLayout; 3],
}

/// 建管线要的，可以交给别的线程。渲染器销毁时等所有的 `Builder` 都丢掉，所以用完要尽快丢。
#[derive(Clone)]
pub struct Builder {
    pub(crate) device: ash::Device,
    pub(crate) terrain: vk::DescriptorSetLayout,
    /// 渲染器要没了，别建了
    pub(crate) closing: Arc<AtomicBool>,
}

const QUAD: [(&str, vk::Format, u32); 2] = [("iris_Position", vk::Format::R32G32B32_SFLOAT, 0), ("iris_UV0", vk::Format::R32G32_SFLOAT, 12)];
const SKY: [(&str, vk::Format, u32); 3] =
    [("iris_Position", vk::Format::R32G32B32_SFLOAT, 0), ("iris_Color", vk::Format::R32G32B32A32_SFLOAT, 12), ("iris_UV0", vk::Format::R32G32_SFLOAT, 28)];

impl Builder {
    /// `saved` 是上次给的缓存内容，没有给空的；返回新的缓存内容。`stop` 变真就尽快停下，给 `None`。
    pub fn build(&self, source: &PackSource, saved: &[u8], threads: usize, stop: &AtomicBool) -> R<Option<(Programs, Vec<u8>)>> {
        use vk::DescriptorType as T;
        let dev = &self.device;
        let set_layout = |list: &[(u32, T)]| {
            let b: Vec<_> = list
                .iter()
                .map(|&(b, t)| vk::DescriptorSetLayoutBinding::default().binding(b).descriptor_type(t).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL_GRAPHICS))
                .collect();
            unsafe { dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&b), None) }
        };
        let layouts = [set_layout(&[(0, T::UNIFORM_BUFFER), (1, T::UNIFORM_BUFFER_DYNAMIC)])?, self.terrain, set_layout(&[(0, T::STORAGE_BUFFER)])?];
        let (list, ends) = recipes(source, layouts);

        let cache = unsafe { dev.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default().initial_data(saved), None)? };
        let made: Vec<OnceLock<R<Program>>> = list.iter().map(|_| OnceLock::new()).collect();
        let next = AtomicUsize::new(0);
        let halted = || stop.load(Ordering::Relaxed) || self.closing.load(Ordering::Relaxed);
        std::thread::scope(|s| {
            for _ in 0..threads.clamp(1, list.len().max(1)) {
                s.spawn(|| {
                    while !halted()
                        && let i = next.fetch_add(1, Ordering::Relaxed)
                        && let Some((_, r)) = list.get(i)
                    {
                        let _ = made[i].set(Program::new(dev, cache, r));
                    }
                });
            }
        });
        let bytes = unsafe { dev.get_pipeline_cache_data(cache) }.unwrap_or_default();
        unsafe { dev.destroy_pipeline_cache(cache, None) };
        let mut failed = None;
        let mut whole = true;
        let mut done = Vec::new();
        for m in made {
            match m.into_inner() {
                Some(Ok(p)) => done.push(p),
                Some(Err(e)) => failed = Some(e),
                None => whole = false,
            }
        }
        let mut out = Programs { passes: Vec::new(), ends, geometry: BTreeMap::new(), sky_draws: sky::KINDS.iter().map(|_| None).collect(), layouts };
        if failed.is_some() || !whole {
            done.iter().for_each(|p| p.destroy(dev));
            out.destroy(dev);
            return failed.map_or(Ok(None), Err);
        }
        for ((what, _), program) in list.into_iter().zip(done) {
            match what {
                What::Pass(pass) => out.passes.push(FullPass { pass, program }),
                What::Geometry(g, writes, alpha) => drop(out.geometry.insert(g, Draw { program, writes, alpha })),
                What::Sky(k, writes, alpha) => out.sky_draws[k] = Some(Draw { program, writes, alpha }),
            }
        }
        Ok(Some((out, bytes)))
    }
}

impl Builder {
    /// 建好了又不用的。
    pub fn discard(&self, p: &Programs) {
        p.destroy(&self.device);
    }
}

enum What {
    Pass(shaderpack::plan::Pass),
    Geometry(Geometry, Vec<u32>, f32),
    Sky(usize, Vec<u32>, f32),
}

/// 要建的全部管线，全屏程序在前、按先后排。
fn recipes(source: &PackSource, layouts: [vk::DescriptorSetLayout; 3]) -> (Vec<(What, Recipe<'_>)>, [usize; 6]) {
    let plan = &source.plan;
    let props = &source.properties;
    let formats: BTreeMap<u32, Format> = plan.targets.iter().map(|(n, t)| (*n, build::format(&t.format))).collect();
    let shadow_formats: BTreeMap<u32, Format> = plan.shadow_targets.iter().map(|(n, t)| (*n, build::format(&t.format))).collect();
    let mut out = Vec::new();
    let mut ends = [0; 6];
    let last: Vec<_> = plan.last.iter().cloned().collect();
    for (k, stage) in [&plan.begin, &plan.shadowcomp, &plan.prepare, &plan.deferred, &plan.composite, &last].into_iter().enumerate() {
        let formats = if k == 1 { &shadow_formats } else { &formats };
        for pass in stage {
            let mut targets: Vec<_> =
                pass.writes.iter().map(|w| (formats[&w.target], pass.buffer_blend.get(&w.target).copied().or(pass.blend).flatten())).collect();
            if k == 5 {
                targets = vec![(build::format("RGBA8"), pass.blend.flatten())];
            }
            let program = compiled(&source.translated, &pass.program);
            let recipe = Recipe { program, vertices: Vertices::Buffer(20, &QUAD), layouts, targets, depth: None, cull: vk::CullModeFlags::NONE };
            out.push((What::Pass(pass.clone()), recipe));
        }
        ends[k] = out.len();
    }

    let blend = |name: &str, n: &u32, default: Option<BlendMode>| {
        props.buffer_blend.get(name).and_then(|e| e.get(n)).copied().unwrap_or_else(|| props.blend.get(name).copied().unwrap_or(default))
    };
    for (&g, path) in &plan.geometry {
        use Geometry::*;
        // 天空在后面；还没接的几何体不建管线
        if matches!(g, SkyBasic | SkyTextured | Clouds | Basic) || g.is_shadow() && !plan.shadow {
            continue;
        }
        let pulled = matches!(g, TerrainSolid | TerrainCutout | Water | ShadowSolid | ShadowCutout | ShadowWater | DhTerrain | DhWater | DhShadow);
        let water = matches!(g, Water | ShadowWater | DhWater);
        let blended = water || matches!(g, BlockTranslucent | EntitiesTranslucent | HandWater | ParticlesTranslucent | Weather | Line);
        let program = compiled(&source.translated, path);
        let vertices = match &program.terrain {
            _ if !pulled => Vertices::Buffer(entity::STRIDE, &entity::LAYOUT),
            Some(Ok(pull)) => Vertices::Pull(pull),
            _ => continue,
        };
        let name = stem(path);
        let writes = source.draw_buffers(path);
        let default = if g == DamagedBlock { Some(CRUMBLING) } else { blended.then_some(TRANSLUCENT) };
        let recipe = Recipe {
            program,
            vertices,
            layouts,
            targets: writes.iter().map(|n| (if g.is_shadow() { shadow_formats[n] } else { formats[n] }, blend(name, n, default))).collect(),
            depth: Some(g != DamagedBlock),
            // 阴影不剔除背面，和 Iris 一样
            cull: if water || !pulled || g.is_shadow() { vk::CullModeFlags::NONE } else { vk::CullModeFlags::BACK },
        };
        let alpha = match g {
            // 参考值取负数，"大于"总成立
            TerrainSolid | ShadowSolid | DhTerrain | DhWater | DhShadow => -1.0,
            TerrainCutout | ShadowCutout => 0.5,
            Water | ShadowWater => 0.0001,
            _ => 0.1,
        };
        out.push((What::Geometry(g, writes, props.alpha_test.get(name).map_or(alpha, |a| a.reference)), recipe));
    }
    // 天空：一个程序按混合方式分几条管线
    for (k, kind) in sky::KINDS.into_iter().enumerate() {
        let (g, default) = match kind {
            sky::Kind::Plain => (Geometry::SkyBasic, None),
            sky::Kind::Sunset => (Geometry::SkyBasic, Some(TRANSLUCENT)),
            sky::Kind::Stars => (Geometry::SkyBasic, Some(ADD)),
            sky::Kind::Celestial => (Geometry::SkyTextured, Some(ADD)),
        };
        let Some(path) = plan.geometry.get(&g) else { continue };
        let name = stem(path);
        let writes = source.draw_buffers(path);
        let recipe = Recipe {
            program: compiled(&source.translated, path),
            vertices: Vertices::Buffer(sky::STRIDE, &SKY),
            layouts,
            targets: writes.iter().map(|n| (formats[n], blend(name, n, default))).collect(),
            depth: None,
            cull: vk::CullModeFlags::NONE,
        };
        out.push((What::Sky(k, writes, props.alpha_test.get(name).map_or(-1.0, |a| a.reference)), recipe));
    }
    (out, ends)
}

impl Programs {
    pub(super) fn all(&self) -> impl Iterator<Item = &Program> {
        self.passes.iter().map(|p| &p.program).chain(self.geometry.values().chain(self.sky_draws.iter().flatten()).map(|g| &g.program))
    }

    /// 没交给 [`super::PackRenderer`] 的要自己销毁。
    pub fn destroy(&self, dev: &ash::Device) {
        self.all().for_each(|p| p.destroy(dev));
        unsafe {
            dev.destroy_descriptor_set_layout(self.layouts[0], None);
            dev.destroy_descriptor_set_layout(self.layouts[2], None);
        }
    }
}
