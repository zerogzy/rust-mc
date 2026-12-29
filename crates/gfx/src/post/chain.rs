//! 原版的后处理效果（`PostChain`，资源里的 `post_effect/<id>.json`）：玩家身上有哪些就按次序跑哪些。
//!
//! 引擎的画面先换成 8 位的 sRGB 数值（原版的主画面就是这样），每个效果在上面一步一步算，最后换回来。
//! 着色器是原版自带的那几种，写在 `shaders/post_effect.wgsl`；别的着色器、读深度或贴图的效果整个跳过。

use crate::context::Gpu;
use crate::mem::Image;
use ash::vk;
use serde_json::Value;
use std::collections::BTreeMap;

const MAIN: &str = "minecraft:main";
/// 着色器参数、rotscale 的、旋转角和菜单模糊半径和哪一种，见 `post_effect.wgsl` 的 `Push`。
type Params = [f32; 20];

#[derive(Debug, PartialEq)]
struct Target {
    size: [Option<u32>; 2],
    /// RGBA，0..1
    clear: [f32; 4],
    persistent: bool,
}

#[derive(Debug, PartialEq)]
struct Input {
    target: String,
    bilinear: bool,
}

#[derive(Debug, PartialEq)]
struct Step {
    /// 只有一个输入的着色器两个一样。
    inputs: [Input; 2],
    output: String,
    params: Params,
}

#[derive(Debug, PartialEq)]
struct Effect {
    targets: BTreeMap<String, Target>,
    steps: Vec<Step>,
}

/// 片元着色器：名字、参数块、参数块里有几个数、两个采样器的名字。次序就是着色器里的编号。
const SHADERS: [(&str, &str, usize, [&str; 2]); 6] = [
    ("blit", "BlitConfig", 4, ["In", "In"]),
    ("invert", "InvertConfig", 1, ["In", "In"]),
    ("color_convolve", "ColorConfig", 9, ["In", "In"]),
    ("bits", "BitsConfig", 2, ["In", "In"]),
    ("box_blur", "BlurConfig", 3, ["In", "In"]),
    ("spiderclip", "SpiderConfig", 8, ["In", "Blur"]),
];

fn id(v: &str) -> String {
    if v.contains(':') { v.into() } else { format!("minecraft:{v}") }
}

/// 参数块里的数，按写的次序排成一串（原版也只看次序，不看名字）。
fn floats(step: &Value, block: &str, n: usize) -> Result<Vec<f32>, String> {
    let list = step["uniforms"][block].as_array().ok_or_else(|| format!("缺参数 {block}"))?;
    let mut out = Vec::new();
    for v in list {
        match &v["value"] {
            Value::Array(a) => out.extend(a.iter().filter_map(Value::as_f64).map(|x| x as f32)),
            v => out.extend(v.as_f64().map(|x| x as f32)),
        }
    }
    if out.len() == n { Ok(out) } else { Err(format!("参数 {block} 要 {n} 个数，写了 {} 个", out.len())) }
}

fn parse(v: &Value) -> Result<Effect, String> {
    let mut targets = BTreeMap::new();
    for (k, t) in v["targets"].as_object().into_iter().flatten() {
        let side = |k: &str| t[k].as_u64().map(|n| n.clamp(1, 16384) as u32);
        let argb = t["clear_color"].as_i64().unwrap_or(0) as u32;
        let clear = [16, 8, 0, 24].map(|s| (argb >> s & 255) as f32 / 255.0);
        targets.insert(id(k), Target { size: [side("width"), side("height")], clear, persistent: t["persistent"].as_bool().unwrap_or(false) });
    }
    let known = |t: &Value| -> Result<String, String> {
        let t = id(t.as_str().ok_or("没写画到哪、读哪张")?);
        if t == MAIN || targets.contains_key(&t) { Ok(t) } else { Err(format!("没有画面 {t}")) }
    };
    let mut steps = Vec::new();
    for s in v["passes"].as_array().into_iter().flatten() {
        let name = id(s["fragment_shader"].as_str().unwrap_or(""));
        let at = SHADERS.iter().position(|x| name.strip_prefix("minecraft:post/") == Some(x.0)).ok_or_else(|| format!("没有着色器 {name}"))?;
        let (_, block, n, samplers) = SHADERS[at];
        let mut params = Params::default();
        params[..n].copy_from_slice(&floats(s, block, n)?);
        params[19] = at as f32;
        let turned = match id(s["vertex_shader"].as_str().unwrap_or("")).as_str() {
            "minecraft:core/screenquad" => false,
            "minecraft:post/rotscale" => true,
            v => return Err(format!("没有着色器 {v}")),
        };
        if turned {
            params[12..17].copy_from_slice(&floats(s, "RotScaleConfig", 5)?);
        } else if samplers[1] == "Blur" {
            return Err(format!("{name} 要配 minecraft:post/rotscale"));
        }
        let input = |sampler: &str| -> Result<Input, String> {
            let i = s["inputs"].as_array().into_iter().flatten().find(|i| i["sampler_name"] == sampler).ok_or_else(|| format!("缺输入 {sampler}"))?;
            if i["use_depth_buffer"] == true || !i["location"].is_null() {
                return Err("读深度、读贴图的还不支持".into());
            }
            Ok(Input { target: known(&i["target"])?, bilinear: i["bilinear"].as_bool().unwrap_or(false) })
        };
        let (inputs, output) = ([input(samplers[0])?, input(samplers[1])?], known(&s["output"])?);
        if inputs.iter().any(|i| i.target == output) {
            return Err(format!("一步里又读又写 {output}"));
        }
        steps.push(Step { inputs, output, params });
    }
    Ok(Effect { targets, steps })
}

struct Job {
    set: vk::DescriptorSet,
    size: vk::Extent2D,
    params: Params,
}

/// 按现在的效果和屏幕尺寸配好的。
struct Built {
    main: Image,
    images: Vec<Image>,
    /// 每帧开头要清掉的
    wiped: Vec<(vk::Image, [f32; 4])>,
    pool: vk::DescriptorPool,
    take: [vk::DescriptorSet; 2],
    give: [vk::DescriptorSet; 2],
    jobs: Vec<Job>,
}

pub struct PostChain {
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    /// 取画面、算一步、放回画面
    pipelines: [vk::Pipeline; 3],
    /// 最近点、双线性
    samplers: [vk::Sampler; 2],
    ids: Vec<String>,
    effects: Vec<Effect>,
    /// 引擎的两张画面和尺寸
    hdr: [vk::ImageView; 2],
    extent: vk::Extent2D,
    built: Option<Built>,
    pub menu_blur: f32,
}

impl PostChain {
    pub(super) fn new(gpu: &Gpu) -> Result<Self, vk::Result> {
        use vk::DescriptorType as T;
        let dev = &gpu.device;
        let kinds = [T::SAMPLED_IMAGE, T::SAMPLED_IMAGE, T::SAMPLER, T::SAMPLER, T::STORAGE_IMAGE, T::STORAGE_IMAGE];
        let bindings: Vec<_> = (0..)
            .zip(kinds)
            .map(|(i, ty)| vk::DescriptorSetLayoutBinding::default().binding(i).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::COMPUTE))
            .collect();
        let push = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::COMPUTE, offset: 0, size: size_of::<Params>() as u32 }];
        let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/post_effect.spv"))[..])).expect("SPIR-V");
        unsafe {
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]).push_constant_ranges(&push), None)?;
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let infos = [c"take_main", c"step_main", c"give_main"].map(|name| {
                let stage = vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(name);
                vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout)
            });
            let made = dev.create_compute_pipelines(vk::PipelineCache::null(), &infos, None).map_err(|e| e.1)?;
            dev.destroy_shader_module(module, None);
            let edge = vk::SamplerAddressMode::CLAMP_TO_EDGE;
            let sampler = |f| dev.create_sampler(&vk::SamplerCreateInfo::default().mag_filter(f).min_filter(f).address_mode_u(edge).address_mode_v(edge), None);
            Ok(Self {
                set_layout,
                layout,
                pipelines: [made[0], made[1], made[2]],
                samplers: [sampler(vk::Filter::NEAREST)?, sampler(vk::Filter::LINEAR)?],
                ids: Vec::new(),
                effects: Vec::new(),
                hdr: [vk::ImageView::null(); 2],
                extent: vk::Extent2D::default(),
                built: None,
                menu_blur: 0.0,
            })
        }
    }

    /// 换成这一串效果，没变就什么也不做。`read` 按 `assets/…` 的路径读资源。
    pub fn set(&mut self, gpu: &Gpu, ids: &[String], read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<(), vk::Result> {
        if self.ids == ids {
            return Ok(());
        }
        self.ids = ids.to_vec();
        self.effects.clear();
        for i in ids {
            let Some((space, path)) = i.split_once(':') else { continue };
            // 没有这个效果：原版也不做事
            let Some(bytes) = read(&format!("assets/{space}/post_effect/{path}.json")) else { continue };
            match serde_json::from_slice(&bytes).map_err(|e| e.to_string()).and_then(|v| parse(&v)) {
                Ok(e) => self.effects.push(e),
                Err(e) => eprintln!("后处理效果 {i} 用不了：{e}"),
            }
        }
        unsafe { gpu.device.device_wait_idle()? };
        self.build(gpu)
    }

    /// 资源换了：下次 [`set`](Self::set) 重新读。
    /// 这一帧有没有效果要跑。
    pub fn idle(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn forget(&mut self) {
        // 空的一串本来就不读资源
        self.ids.iter_mut().for_each(String::clear);
    }

    /// 屏幕尺寸变了（调用前 GPU 必须空闲）。
    pub(super) fn set_targets(&mut self, gpu: &Gpu, hdr: [vk::ImageView; 2], extent: vk::Extent2D) -> Result<(), vk::Result> {
        (self.hdr, self.extent) = (hdr, extent);
        self.build(gpu)
    }

    fn build(&mut self, gpu: &Gpu) -> Result<(), vk::Result> {
        self.clear(gpu);
        if self.effects.is_empty() || self.extent.width == 0 {
            return Ok(());
        }
        use vk::{DescriptorType as T, ImageUsageFlags as U};
        let dev = &gpu.device;
        let make = |size| Image::new(gpu, size, vk::Format::R8G8B8A8_UNORM, U::STORAGE | U::SAMPLED | U::TRANSFER_DST, vk::ImageAspectFlags::COLOR, 1);
        let steps: usize = self.effects.iter().map(|e| e.steps.len()).sum();
        let n = steps as u32 + 4;
        let sizes = [(T::SAMPLED_IMAGE, 2 * n), (T::SAMPLER, 2 * n), (T::STORAGE_IMAGE, 2 * n)].map(|(ty, descriptor_count)| vk::DescriptorPoolSize { ty, descriptor_count });
        let pool = unsafe { dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(n).pool_sizes(&sizes), None)? };
        let set = |a: vk::ImageView, b: vk::ImageView, linear: [bool; 2], out: vk::ImageView, hdr: vk::ImageView| -> Result<vk::DescriptorSet, vk::Result> {
            let set = unsafe { dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[self.set_layout]))?[0] };
            let image = |v| [vk::DescriptorImageInfo::default().image_view(v).image_layout(vk::ImageLayout::GENERAL)];
            let sampler = |l: bool| [vk::DescriptorImageInfo::default().sampler(self.samplers[l as usize])];
            let infos = [image(a), image(b), sampler(linear[0]), sampler(linear[1]), image(out), image(hdr)];
            let kinds = [T::SAMPLED_IMAGE, T::SAMPLED_IMAGE, T::SAMPLER, T::SAMPLER, T::STORAGE_IMAGE, T::STORAGE_IMAGE];
            let writes: Vec<_> = (0..).zip(kinds).zip(&infos).map(|((i, ty), info)| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(i).descriptor_type(ty).image_info(info)).collect();
            unsafe { dev.update_descriptor_sets(&writes, &[]) };
            Ok(set)
        };
        let main = make(self.extent)?;
        let mut b = Built { images: Vec::new(), wiped: Vec::new(), pool, take: Default::default(), give: Default::default(), jobs: Vec::new(), main };
        for (d, hdr) in self.hdr.into_iter().enumerate() {
            b.take[d] = set(hdr, hdr, [false; 2], b.main.view, self.hdr[1 - d])?;
            b.give[d] = set(b.main.view, b.main.view, [false; 2], b.main.view, hdr)?;
        }
        let mut fresh = vec![(b.main.handle, [0.0; 4])];
        for e in &self.effects {
            let mut views = BTreeMap::from([(MAIN, (b.main.view, self.extent))]);
            for (k, t) in &e.targets {
                let size = vk::Extent2D { width: t.size[0].unwrap_or(self.extent.width), height: t.size[1].unwrap_or(self.extent.height) };
                let i = make(size)?;
                views.insert(k, (i.view, size));
                fresh.push((i.handle, t.clear));
                if !t.persistent {
                    b.wiped.push((i.handle, t.clear));
                }
                b.images.push(i);
            }
            for s in &e.steps {
                let [x, y] = &s.inputs;
                let (out, size) = views[s.output.as_str()];
                let set = set(views[x.target.as_str()].0, views[y.target.as_str()].0, [x.bilinear, y.bilinear], out, self.hdr[0])?;
                b.jobs.push(Job { set, size, params: s.params });
            }
        }
        super::to_general(gpu, &fresh.iter().map(|f| f.0).collect::<Vec<_>>())?;
        crate::mem::immediate(gpu, |cmd| wipe(dev, cmd, &fresh))?;
        self.built = Some(b);
        Ok(())
    }

    /// 在引擎的第 `at` 张画面上原地跑一遍。
    pub(crate) fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, at: usize) {
        let Some(b) = &self.built else { return };
        use vk::{AccessFlags2 as A, PipelineStageFlags2 as P};
        let barrier = || {
            let all = A::MEMORY_READ | A::MEMORY_WRITE;
            let b = [vk::MemoryBarrier2::default().src_stage_mask(P::ALL_COMMANDS).src_access_mask(A::MEMORY_WRITE).dst_stage_mask(P::ALL_COMMANDS).dst_access_mask(all)];
            unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b)) };
        };
        let run = |pipeline: usize, set: vk::DescriptorSet, size: vk::Extent2D, params: Params| unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipelines[pipeline]);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[set], &[]);
            let bytes: Vec<u8> = params.iter().flat_map(|f| f.to_le_bytes()).collect();
            dev.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::COMPUTE, 0, &bytes);
            dev.cmd_dispatch(cmd, size.width.div_ceil(8), size.height.div_ceil(8), 1);
            barrier();
        };
        barrier();
        wipe(dev, cmd, &b.wiped);
        barrier();
        run(0, b.take[at], self.extent, Params::default());
        for j in &b.jobs {
            let mut p = j.params;
            p[17] = self.menu_blur;
            run(1, j.set, j.size, p);
        }
        run(2, b.give[at], self.extent, Params::default());
    }

    fn clear(&mut self, gpu: &Gpu) {
        let Some(b) = self.built.take() else { return };
        b.images.iter().chain([&b.main]).for_each(|i| i.destroy(gpu));
        unsafe { gpu.device.destroy_descriptor_pool(b.pool, None) };
    }

    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        self.clear(gpu);
        let dev = &gpu.device;
        unsafe {
            self.pipelines.iter().for_each(|&p| dev.destroy_pipeline(p, None));
            self.samplers.iter().for_each(|&s| dev.destroy_sampler(s, None));
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

fn wipe(dev: &ash::Device, cmd: vk::CommandBuffer, images: &[(vk::Image, [f32; 4])]) {
    let all = [vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1)];
    for &(i, float32) in images {
        unsafe { dev.cmd_clear_color_image(cmd, i, vk::ImageLayout::GENERAL, &vk::ClearColorValue { float32 }, &all) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn invert() -> Value {
        json!({
            "targets": { "swap": {} },
            "passes": [
                {
                    "vertex_shader": "minecraft:core/screenquad", "fragment_shader": "minecraft:post/invert",
                    "inputs": [{ "sampler_name": "In", "target": "minecraft:main" }], "output": "swap",
                    "uniforms": { "InvertConfig": [{ "name": "InverseAmount", "type": "float", "value": 0.8 }] }
                },
                {
                    "vertex_shader": "minecraft:core/screenquad", "fragment_shader": "minecraft:post/blit",
                    "inputs": [{ "sampler_name": "In", "target": "swap", "bilinear": true }], "output": "minecraft:main",
                    "uniforms": { "BlitConfig": [{ "name": "ColorModulate", "type": "vec4", "value": [1.0, 0.5, 0.25, 1.0] }] }
                }
            ]
        })
    }

    #[test]
    fn reads_targets_and_steps_in_order() {
        let e = parse(&invert()).unwrap();
        assert_eq!(e.targets.keys().collect::<Vec<_>>(), ["minecraft:swap"], "没写命名空间的画面算 minecraft 的");
        let way: Vec<_> = e.steps.iter().map(|s| (s.inputs[0].target.as_str(), s.inputs[0].bilinear, s.output.as_str(), s.params[19])).collect();
        assert_eq!(way, [("minecraft:main", false, "minecraft:swap", 1.0), ("minecraft:swap", true, "minecraft:main", 0.0)]);
        assert_eq!(e.steps[0].params[0], 0.8);
        assert_eq!(e.steps[1].params[..4], [1.0, 0.5, 0.25, 1.0]);
    }

    #[test]
    fn rotscale_params_go_after_the_shader_params() {
        let v = json!({ "targets": { "a": {}, "b": { "width": 64, "clear_color": 0x80FF0000u32 } }, "passes": [{
            "vertex_shader": "minecraft:post/rotscale", "fragment_shader": "minecraft:post/spiderclip",
            "inputs": [{ "sampler_name": "Blur", "target": "a" }, { "sampler_name": "In", "target": "minecraft:main" }], "output": "b",
            "uniforms": {
                "RotScaleConfig": [{ "value": [2.0, 3.0] }, { "value": [0.5, -0.5] }, { "value": 45.0 }],
                "SpiderConfig": [{ "value": [0.0, 0.1, 0.9, 1.0] }, { "value": [0.2, 0.3, 0.7, 0.8] }]
            }
        }] });
        let e = parse(&v).unwrap();
        let s = &e.steps[0];
        assert_eq!([&s.inputs[0].target, &s.inputs[1].target], ["minecraft:main", "minecraft:a"], "按采样器的名字认，不按次序");
        assert_eq!(s.params[..8], [0.0, 0.1, 0.9, 1.0, 0.2, 0.3, 0.7, 0.8]);
        assert_eq!(s.params[12..17], [2.0, 3.0, 0.5, -0.5, 45.0]);
        let b = &e.targets["minecraft:b"];
        assert_eq!((b.size, b.clear), ([Some(64), None], [1.0, 0.0, 0.0, 128.0 / 255.0]));
    }

    /// 写错的、引擎做不了的整个不用。
    #[test]
    fn unusable_effects_are_refused() {
        let broken = |path: &str, v: Value| {
            let mut e = invert();
            *e.pointer_mut(path).unwrap() = v;
            parse(&e).err()
        };
        assert_eq!(broken("/passes/0/output", json!("swap")), None, "没改时能用");
        let bad = [
            ("/passes/0/fragment_shader", json!("rmc:post/own")),
            ("/passes/0/vertex_shader", json!("rmc:own")),
            ("/passes/0/output", json!("nowhere")),
            ("/passes/0/output", json!("minecraft:main")),
            ("/passes/0/inputs", json!([])),
            ("/passes/0/inputs/0/target", json!("nowhere")),
            ("/passes/0/inputs/0", json!({ "sampler_name": "In", "target": "minecraft:main", "use_depth_buffer": true })),
            ("/passes/0/inputs/0", json!({ "sampler_name": "In", "location": "x", "width": 1, "height": 1 })),
            ("/passes/0/uniforms", json!({})),
            ("/passes/1/uniforms/BlitConfig/0/value", json!([1.0])),
        ];
        for (path, v) in bad {
            assert!(broken(path, v.clone()).is_some(), "{path} 写成 {v} 应该用不了");
        }
    }
}
