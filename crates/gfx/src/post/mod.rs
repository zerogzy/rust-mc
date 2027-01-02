//! 光影模块系统。
//!
//! - 每个模块是 `shaders/` 目录里的一个 WGSL 文件，开头注释声明参数（见 params.rs），面板据此自动生成。
//! - 文件改了自动重新编译（运行时用 naga 编译成 SPIR-V），出错时保留上一个能用的版本并显示错误。
//! - 模块按列表顺序执行，前一个的输出是后一个的输入（两张 HDR 图来回倒）。
//! - 所有模块共享同一套底层数据（G-buffer、深度、天空查找表、云噪声、云影、曝光……），见 prelude.wgsl。
//! - 一个模块里可以有多个计算入口，按名字决定什么时候跑、跑多大（见 `plan`）。

pub mod chain;
pub mod clouds;
pub mod params;
pub mod usertex;

use crate::context::Gpu;
use crate::mem::{Buffer, Image, Location, immediate};
use ash::vk;
use params::{Header, ParamValue};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

const PRELUDE: &str = include_str!("prelude.wgsl");

/// 程序自带的模块（`shaders/` 里没有对应文件时用它，并且会写一份出去方便修改）。
pub const BUILTIN: &[(&str, &str)] = &[
    ("lighting.wgsl", include_str!("../../../../shaders/lighting.wgsl")),
    ("sky.wgsl", include_str!("../../../../shaders/sky.wgsl")),
    ("clouds.wgsl", include_str!("../../../../shaders/clouds.wgsl")),
    ("tonemap.wgsl", include_str!("../../../../shaders/tonemap.wgsl")),
    ("derivative_dof.wgsl", include_str!("../../../../shaders/derivative_dof.wgsl")),
    ("derivative_grade.wgsl", include_str!("../../../../shaders/derivative_grade.wgsl")),
    ("derivative_final.wgsl", include_str!("../../../../shaders/derivative_final.wgsl")),
    ("iterationt_clouds.wgsl", include_str!("../../../../shaders/iterationt_clouds.wgsl")),
    ("real_light.wgsl", include_str!("../../../../shaders/real_light.wgsl")),
    ("real_fog.wgsl", include_str!("../../../../shaders/real_fog.wgsl")),
    ("real_taa.wgsl", include_str!("../../../../shaders/real_taa.wgsl")),
    ("vanilla_light.wgsl", include_str!("../../../../shaders/vanilla_light.wgsl")),
    ("vanilla_sky.wgsl", include_str!("../../../../shaders/vanilla_sky.wgsl")),
    ("vanilla_clouds.wgsl", include_str!("../../../../shaders/vanilla_clouds.wgsl")),
];

/// 默认模块链：原版预设（照 26.3 的光照、雾、天空、云）。Derivative + iterationT 那套在 presets/Derivative.json。
pub const DEFAULT_CHAIN: &[&str] = &["vanilla_light.wgsl", "vanilla_sky.wgsl", "vanilla_clouds.wgsl"];

pub const MAX_MODULES: usize = 32;
const FRAME_UNIFORM: u64 = 4096;
/// 选中框最多多少条棱。
const MAX_LINES: usize = 96;
/// 原版的云的贴图（tex2d_2）在 `user` 里第几个。
const CLOUD_TEXTURE: usize = 4;
/// 半透明物体用的两个系统模块，见 glass.rs。
const GLASS_RESOLVE: &str = include_str!("glass_resolve.wgsl");
const GLASS_OVER: &str = include_str!("glass_over.wgsl");
/// 光照模块可以自带的入口：半透明物体的还原底色、算光、盖到画面上一遍做完。没有这个入口的照三遍走。
const GLASS_ENTRY: &str = "glass_over";
const PARAMS_PER_FRAME: u64 = 64 * 1024;
const PARAM_ALIGN: u64 = 256;

const TRANS: (u32, u32) = (256, 64);
const MS: (u32, u32) = (32, 32);
const SKYVIEW: (u32, u32) = (192, 108);
const SHAPE: u32 = 128;
const DETAIL: u32 = 32;
const CLOUD_SHADOW: u32 = 512;

pub const HDR_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Freq {
    /// 编译后跑一次（噪声纹理）。
    OnCompile,
    /// 参数变了才跑（大气查找表）。
    OnParams,
    Every,
    /// 不跟着模块跑，由系统单独叫。
    Never,
}

#[derive(Clone, Copy)]
enum Size {
    Full,
    Half,
    Fixed(u32, u32, u32),
    Groups(u32, u32, u32),
    /// 全分辨率右移 n 位（mip 第 n 级）。
    Mip(u32),
    /// 泛光拼图占的那块：左边一半、上面四分之三，多留一点边（模糊和放大会读到拼图外几个像素）。
    Atlas,
    /// 半分辨率多留 8 个像素的边。
    HalfPad,
    /// 宽一半、高不变（棋盘一样隔一个算一个）。
    Checker,
}

/// 入口名 → （执行顺序, 频率, 尺寸）。
fn plan(name: &str) -> (u32, Freq, Size) {
    match name {
        "noise_shape" => (0, Freq::OnCompile, Size::Fixed(SHAPE, SHAPE, SHAPE)),
        "noise_detail" => (1, Freq::OnCompile, Size::Fixed(DETAIL, DETAIL, DETAIL)),
        "transmittance" => (2, Freq::OnParams, Size::Fixed(TRANS.0, TRANS.1, 1)),
        "multiscatter" => (3, Freq::OnParams, Size::Fixed(MS.0, MS.1, 1)),
        "skyview" => (4, Freq::Every, Size::Fixed(SKYVIEW.0, SKYVIEW.1, 1)),
        "ambient" => (5, Freq::Every, Size::Groups(1, 1, 1)),
        "shadow" => (6, Freq::Every, Size::Fixed(CLOUD_SHADOW, CLOUD_SHADOW, 1)),
        "focus" => (7, Freq::Every, Size::Groups(1, 1, 1)),
        "march" => (8, Freq::Every, Size::Half),
        "resolve" => (9, Freq::Every, Size::Half),
        "mip0" => (10, Freq::Every, Size::Mip(0)),
        "mip1" => (11, Freq::Every, Size::Mip(1)),
        "mip2" => (12, Freq::Every, Size::Mip(2)),
        "mip3" => (13, Freq::Every, Size::Mip(3)),
        "mip4" => (14, Freq::Every, Size::Mip(4)),
        "mip5" => (15, Freq::Every, Size::Mip(5)),
        "mip6" => (16, Freq::Every, Size::Mip(6)),
        "mip7" => (17, Freq::Every, Size::Mip(7)),
        "measure" => (18, Freq::Every, Size::Groups(1, 1, 1)),
        "bloom_down" => (19, Freq::Every, Size::Atlas),
        "blur_h" => (20, Freq::Every, Size::Atlas),
        "blur_v" => (21, Freq::Every, Size::Atlas),
        "bloom_up" => (22, Freq::Every, Size::HalfPad),
        "main" => (30, Freq::Every, Size::Full),
        // 光照模块自带的半透明入口：由 record 在天空、云之后单独跑，不跟着模块跑。
        GLASS_ENTRY => (31, Freq::Never, Size::Full),
        // half_*：半分辨率，在 main 之前跑。
        // checker_*：每行隔一个像素算一个。
        n if n.starts_with("checker_") => (24, Freq::Every, Size::Checker),
        n if n.starts_with("half_") => (24, Freq::Every, Size::Half),
        _ => (25, Freq::Every, Size::Full),
    }
}

struct Entry {
    name: String,
    pipeline: vk::Pipeline,
    wg: [u32; 3],
}

pub struct Module {
    pub file: String,
    pub header: Header,
    pub enabled: bool,
    pub values: Vec<ParamValue>,
    /// 上一次测到的 GPU 耗时（毫秒）。
    pub gpu_ms: f32,
    /// 编译错误（有错时仍在用上一个能编译的版本）。
    pub error: Option<String>,
    entries: Vec<Entry>,
    mtime: Option<SystemTime>,
    needs_compile_once: bool,
    last_lut_params: Vec<u8>,
}

impl Module {
    pub fn reset_defaults(&mut self) {
        self.values = self.header.params.iter().map(|p| p.default.clone()).collect();
    }
}

/// 由渲染器提供的屏幕尺寸相关目标。
pub struct Targets {
    pub extent: vk::Extent2D,
    pub albedo: vk::ImageView,
    pub normal: vk::ImageView,
    pub light: vk::ImageView,
    pub depth: vk::ImageView,
    pub hdr: [vk::ImageView; 2],
    pub hdr_images: [vk::Image; 2],
    pub glass: GlassViews,
}

/// 半透明那套图（见 glass.rs）。
#[derive(Clone, Copy)]
pub struct GlassViews {
    pub color: vk::ImageView,
    pub normal: vk::ImageView,
    pub light: vk::ImageView,
    pub depth: vk::ImageView,
    pub albedo: vk::ImageView,
    pub lit: vk::ImageView,
}

/// 每帧传给模块的环境数据。
#[derive(Clone, Copy, Debug, Default)]
pub struct Environment {
    pub sun_dir: [f32; 3],
    pub moon_dir: [f32; 3],
    /// 一天中的时间 0..1（0 = 日出）。
    pub day_fraction: f32,
    pub world_ticks: f64,
    pub real_seconds: f64,
    pub dt: f32,
    pub cam_pos: [f64; 3],
    /// 竖直视野（弧度）。
    pub fov_y: f32,
    /// 眼睛所在的地方（空气、水、岩浆、细雪）的雾色，照原版 `FogRenderer` 算完的，sRGB 数值。空气里的也在 `attrs[1]`。
    pub fog_color: [f32; 3],
    /// 头在水里时的雾从几格开始、几格全是雾。
    pub water_fog: [f32; 2],
    /// 准星下的攻击提示：0 无，1～17 为进度宽度加一，18 为满蓄力。
    pub attack_indicator: u8,
    /// 画不画地平线下的暗盘。
    pub dark_disc: bool,
    /// 原版环境属性（时间线求值后），排列见 prelude.wgsl 的 Frame.env。
    pub attrs: [[f32; 4]; 12],
    pub clouds: clouds::Clouds,
}

struct Shared {
    trans: Image,
    ms: Image,
    skyview: Image,
    shape: Image,
    detail: Image,
    shadow: Image,
    buf: Buffer,
    samp_clamp: vk::Sampler,
    samp_repeat: vk::Sampler,
    /// 阴影比较采样器（硬件 2×2 PCF）。
    samp_shadow: vk::Sampler,
}

pub const SCENE_MIPS: u32 = 8;

/// 和屏幕尺寸有关的共享图。
struct HalfRes {
    cur: Image,
    cur_dist: Image,
    hist: [Image; 2],
    hist_dist: [Image; 2],
    /// 场景图（带 8 级 mip，给泛光、曝光测量用）。
    mips: Image,
    /// 两张全分辨率草稿图（泛光拼图、模糊）。
    scratch: [Image; 2],
    /// 时间抗锯齿的历史画面（两张轮换）。
    taa: [Image; 2],
}

impl HalfRes {
    fn all(&self) -> [&Image; 11] {
        [&self.cur, &self.cur_dist, &self.hist[0], &self.hist[1], &self.hist_dist[0], &self.hist_dist[1], &self.mips, &self.scratch[0], &self.scratch[1], &self.taa[0], &self.taa[1]]
    }
}

pub struct PostSystem {
    pub modules: Vec<Module>,
    pub shader_dir: PathBuf,
    device: ash::Device,
    set_layout0: vk::DescriptorSetLayout,
    set_layout1: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pool: vk::DescriptorPool,
    /// [帧][方向]
    sets0: [[vk::DescriptorSet; 2]; 2],
    /// 半透明：还原底色 [帧]、算光 [帧]、盖到画面上 [帧][方向]
    glass_resolve_sets: [vk::DescriptorSet; 2],
    glass_light_sets: [vk::DescriptorSet; 2],
    glass_over_sets: [[vk::DescriptorSet; 2]; 2],
    /// 这一帧有半透明物体时系统叠加层用的 [帧][方向]：多了半透明物体的底色、算完光的颜色、深度
    overlay_glass_sets: [[vk::DescriptorSet; 2]; 2],
    /// 光照模块自带半透明入口（[`GLASS_ENTRY`]）时用的 [帧][方向]：绑的是半透明那套图，一遍做完上面三步
    glass_one_sets: [[vk::DescriptorSet; 2]; 2],
    glass_resolve: Vec<Entry>,
    glass_over: Vec<Entry>,
    /// 模组的整屏效果（编不过的是空的，不跑），见 [`Self::set_effects`]。
    effects: Vec<Vec<Entry>>,
    /// 原版的后处理效果；装着光影包时渲染器在它画完以后跑。
    pub chain: chain::PostChain,
    /// [奇偶]
    sets1: [vk::DescriptorSet; 2],
    frame_buf: Buffer,
    params_buf: Buffer,
    shared: Shared,
    half: Option<HalfRes>,
    hdr_images: [vk::Image; 2],
    extent: vk::Extent2D,
    frame_count: u64,
    last_poll: Instant,
    retired: Vec<(u64, vk::Pipeline)>,
    /// 系统叠加层（选中框、准星）：模块链之后固定跑，不出现在面板里，见 overlay.wgsl。
    overlay: Vec<Entry>,
    prev_view_proj: Option<(glam::Mat4, [f64; 3])>,
    shadow_view: vk::ImageView,
    /// 时间抗锯齿历史是不是上一帧写的。
    taa_valid: bool,
    /// 本帧实际执行的模块下标（读 GPU 时间用）。
    ran: Vec<usize>,
    uploader: usertex::Uploader,
    /// tex3d_0、tex3d_1、tex2d_0
    user: Vec<usertex::UserTex>,
}

fn image_3d(gpu: &Gpu, size: u32, format: vk::Format) -> Result<Image, vk::Result> {
    unsafe {
        let handle = gpu.device.create_image(
            &vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_3D)
                .format(format)
                .extent(vk::Extent3D { width: size, height: size, depth: size })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::SAMPLED),
            None,
        )?;
        let req = gpu.device.get_image_memory_requirements(handle);
        let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
        let ty = (0..props.memory_type_count)
            .find(|&i| req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
            .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
        let memory = gpu.device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
        gpu.device.bind_image_memory(handle, memory, 0)?;
        let view = gpu.device.create_image_view(
            &vk::ImageViewCreateInfo::default()
                .image(handle)
                .view_type(vk::ImageViewType::TYPE_3D)
                .format(format)
                .subresource_range(vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1)),
            None,
        )?;
        Ok(Image { handle, memory, view, mip_views: Vec::new(), extent: vk::Extent2D { width: size, height: size }, mips: 1 })
    }
}

fn image_2d(gpu: &Gpu, w: u32, h: u32, format: vk::Format) -> Result<Image, vk::Result> {
    Image::new(
        gpu,
        vk::Extent2D { width: w.max(1), height: h.max(1) },
        format,
        vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::SAMPLED,
        vk::ImageAspectFlags::COLOR,
        1,
    )
}

/// 把一批图转成 GENERAL（之后一直保持）。
pub(crate) fn to_general(gpu: &Gpu, images: &[vk::Image]) -> Result<(), vk::Result> {
    immediate(gpu, |cmd| unsafe {
        let b: Vec<_> = images
            .iter()
            .map(|&i| {
                vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
                    .image(i)
                    .subresource_range(vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1))
            })
            .collect();
        gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
    })
}

/// 和 to_general 一样，但包括所有 mip 级。
fn to_general_mips(gpu: &Gpu, images: &[vk::Image]) -> Result<(), vk::Result> {
    immediate(gpu, |cmd| unsafe {
        let b: Vec<_> = images
            .iter()
            .map(|&i| {
                vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
                    .image(i)
                    .subresource_range(
                        vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(vk::REMAINING_MIP_LEVELS).layer_count(1),
                    )
            })
            .collect();
        gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
    })
}

impl PostSystem {
    pub fn new(gpu: &Gpu, shader_dir: PathBuf, shadow_view: vk::ImageView) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        // 第一次运行：把自带模块写到 shaders/ 里，方便直接改。
        let _ = std::fs::create_dir_all(&shader_dir);
        for (name, src) in BUILTIN {
            let p = shader_dir.join(name);
            if !p.exists() {
                let _ = std::fs::write(&p, src);
            }
        }
        let _ = std::fs::write(shader_dir.join("_系统声明（只读参考）.wgsl"), PRELUDE);

        let rgba16 = vk::Format::R16G16B16A16_SFLOAT;
        let shared = Shared {
            trans: image_2d(gpu, TRANS.0, TRANS.1, rgba16)?,
            ms: image_2d(gpu, MS.0, MS.1, rgba16)?,
            skyview: image_2d(gpu, SKYVIEW.0, SKYVIEW.1, rgba16)?,
            shape: image_3d(gpu, SHAPE, vk::Format::R8G8B8A8_UNORM)?,
            detail: image_3d(gpu, DETAIL, vk::Format::R8G8B8A8_UNORM)?,
            shadow: image_2d(gpu, CLOUD_SHADOW, CLOUD_SHADOW, rgba16)?,
            buf: Buffer::new(gpu, 64 * 16, vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST, Location::Device)?,
            samp_clamp: unsafe {
                dev.create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                        .max_lod(vk::LOD_CLAMP_NONE),
                    None,
                )?
            },
            samp_repeat: unsafe {
                dev.create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .address_mode_u(vk::SamplerAddressMode::REPEAT)
                        .address_mode_v(vk::SamplerAddressMode::REPEAT)
                        .address_mode_w(vk::SamplerAddressMode::REPEAT)
                        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                        .max_lod(vk::LOD_CLAMP_NONE),
                    None,
                )?
            },
            samp_shadow: unsafe {
                dev.create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .compare_enable(true)
                        .compare_op(vk::CompareOp::LESS_OR_EQUAL),
                    None,
                )?
            },
        };
        to_general(gpu, &[shared.trans.handle, shared.ms.handle, shared.skyview.handle, shared.shape.handle, shared.detail.handle, shared.shadow.handle])?;
        immediate(gpu, |cmd| unsafe { dev.cmd_fill_buffer(cmd, shared.buf.handle, 0, vk::WHOLE_SIZE, 0) })?;

        let frame_buf = Buffer::new(gpu, FRAME_UNIFORM * 2, vk::BufferUsageFlags::UNIFORM_BUFFER, Location::Upload)?;
        let params_buf = Buffer::new(gpu, PARAMS_PER_FRAME * 2, vk::BufferUsageFlags::UNIFORM_BUFFER, Location::Upload)?;

        unsafe {
            let b = |binding: u32, ty: vk::DescriptorType| {
                vk::DescriptorSetLayoutBinding::default().binding(binding).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL)
            };
            use vk::DescriptorType as T;
            let b0 = [
                b(0, T::UNIFORM_BUFFER),
                b(1, T::UNIFORM_BUFFER_DYNAMIC),
                b(2, T::SAMPLED_IMAGE),
                b(3, T::SAMPLED_IMAGE),
                b(4, T::SAMPLED_IMAGE),
                b(5, T::SAMPLED_IMAGE),
                b(6, T::STORAGE_IMAGE),
                b(7, T::SAMPLED_IMAGE),
                b(8, T::STORAGE_IMAGE),
            ];
            let set_layout0 = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&b0), None)?;
            let mut b1 = Vec::new();
            for i in 0..22u32 {
                let ty = match i {
                    1 | 3 | 5 | 7 | 9 | 11 | 13 | 17 | 19 | 21 => T::STORAGE_IMAGE,
                    _ => T::SAMPLED_IMAGE,
                };
                b1.push(b(i, ty));
            }
            b1.push(b(22, T::STORAGE_BUFFER));
            b1.push(b(23, T::SAMPLER));
            b1.push(b(24, T::SAMPLER));
            b1.push(b(25, T::SAMPLED_IMAGE));
            for i in 0..SCENE_MIPS {
                b1.push(b(26 + i, T::STORAGE_IMAGE));
            }
            b1.push(b(34, T::SAMPLED_IMAGE));
            b1.push(b(35, T::STORAGE_IMAGE));
            b1.push(b(36, T::SAMPLED_IMAGE));
            b1.push(b(37, T::STORAGE_IMAGE));
            for i in 38..44 {
                b1.push(b(i, T::SAMPLED_IMAGE));
            }
            b1.push(b(44, T::SAMPLED_IMAGE));
            b1.push(b(45, T::SAMPLER));
            b1.push(b(46, T::SAMPLED_IMAGE));
            b1.push(b(47, T::STORAGE_IMAGE));
            let set_layout1 = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&b1), None)?;
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout0, set_layout1]), None)?;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(24).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: T::UNIFORM_BUFFER, descriptor_count: 24 },
                    vk::DescriptorPoolSize { ty: T::UNIFORM_BUFFER_DYNAMIC, descriptor_count: 24 },
                    vk::DescriptorPoolSize { ty: T::SAMPLED_IMAGE, descriptor_count: 192 },
                    vk::DescriptorPoolSize { ty: T::STORAGE_IMAGE, descriptor_count: 128 },
                    vk::DescriptorPoolSize { ty: T::STORAGE_BUFFER, descriptor_count: 4 },
                    vk::DescriptorPoolSize { ty: T::SAMPLER, descriptor_count: 8 },
                ]),
                None,
            )?;
            let s0 = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout0; 20]))?;
            let s1 = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout1; 2]))?;
            let sets0 = [[s0[0], s0[1]], [s0[2], s0[3]]];
            let sets1 = [s1[0], s1[1]];

            // 第 0 组里和屏幕无关的部分。
            for f in 0..2 {
                // s0 里的排列：[帧][方向]、还原 [帧]、算光 [帧]、盖上 [帧][方向]、叠加层 [帧][方向]、一遍做完 [帧][方向]。
                for set in [s0[f * 2], s0[f * 2 + 1], s0[4 + f], s0[6 + f], s0[8 + f * 2], s0[9 + f * 2], s0[12 + f * 2], s0[13 + f * 2], s0[16 + f * 2], s0[17 + f * 2]] {
                    let fb = [vk::DescriptorBufferInfo { buffer: frame_buf.handle, offset: f as u64 * FRAME_UNIFORM, range: FRAME_UNIFORM }];
                    let pb = [vk::DescriptorBufferInfo { buffer: params_buf.handle, offset: f as u64 * PARAMS_PER_FRAME, range: 4096 }];
                    dev.update_descriptor_sets(
                        &[
                            vk::WriteDescriptorSet::default().dst_set(set).dst_binding(0).descriptor_type(T::UNIFORM_BUFFER).buffer_info(&fb),
                            vk::WriteDescriptorSet::default().dst_set(set).dst_binding(1).descriptor_type(T::UNIFORM_BUFFER_DYNAMIC).buffer_info(&pb),
                        ],
                        &[],
                    );
                }
            }

            let uploader = usertex::Uploader {
                device: dev.clone(),
                queue: gpu.queue,
                queue_family: gpu.queue_family,
                mem_props: gpu.instance.get_physical_device_memory_properties(gpu.physical),
            };
            let ph = |three_d| uploader.placeholder(three_d).map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED);
            let user = vec![ph(true)?, ph(true)?, ph(false)?, ph(false)?, ph(false)?, ph(false)?];
            let mut s = Self {
                modules: Vec::new(),
                shader_dir,
                device: dev.clone(),
                set_layout0,
                set_layout1,
                layout,
                pool,
                sets0,
                glass_resolve_sets: [s0[4], s0[5]],
                glass_light_sets: [s0[6], s0[7]],
                glass_over_sets: [[s0[8], s0[9]], [s0[10], s0[11]]],
                overlay_glass_sets: [[s0[12], s0[13]], [s0[14], s0[15]]],
                glass_one_sets: [[s0[16], s0[17]], [s0[18], s0[19]]],
                glass_resolve: Vec::new(),
                glass_over: Vec::new(),
                effects: Vec::new(),
                chain: chain::PostChain::new(gpu)?,
                sets1,
                frame_buf,
                params_buf,
                shared,
                half: None,
                hdr_images: [vk::Image::null(); 2],
                extent: vk::Extent2D::default(),
                frame_count: 0,
                last_poll: Instant::now(),
                retired: Vec::new(),
                overlay: Vec::new(),
                prev_view_proj: None,
                shadow_view,
                taa_valid: false,
                ran: Vec::new(),
                uploader,
                user,
            };
            let builtin = |r: Result<(Header, Vec<Entry>), String>| {
                r.map(|v| v.1).map_err(|e| {
                    eprintln!("半透明系统模块编译失败：{e}");
                    vk::Result::ERROR_INITIALIZATION_FAILED
                })
            };
            s.glass_resolve = builtin(s.compile(GLASS_RESOLVE))?;
            s.glass_over = builtin(s.compile(GLASS_OVER))?;
            for f in DEFAULT_CHAIN {
                s.add_module(f);
            }
            Ok(s)
        }
    }

    /// 开着的模块里有没有叫这个名字的参数；有就返回它的值。
    /// 引擎靠它决定要不要画阴影贴图（shadow_distance）、太阳轨迹倾角（sun_tilt）、要不要抖动画面（taa_blend）。
    pub fn engine_param(&self, id: &str) -> Option<f32> {
        self.modules.iter().filter(|m| m.enabled && !m.entries.is_empty()).find_map(|m| {
            let i = m.header.params.iter().position(|p| p.id == id)?;
            match m.values[i] {
                ParamValue::Float(f) => Some(f),
                ParamValue::Int(i) => Some(i as f32),
                ParamValue::Bool(b) => Some(b as u32 as f32),
                _ => None,
            }
        })
    }

    /// 原版云那个模块的参数。
    fn cloud_param(&self, id: &str) -> Option<f32> {
        let m = self.modules.iter().find(|m| m.enabled && m.file == "vanilla_clouds.wgsl")?;
        match m.values.get(m.header.params.iter().position(|p| p.id == id)?)? {
            ParamValue::Float(f) => Some(*f),
            ParamValue::Int(i) => Some(*i as f32),
            _ => None,
        }
    }

    /// `shaders/` 里能用的模块文件（加上自带的）。
    pub fn available(&self) -> Vec<String> {
        let mut v: Vec<String> = BUILTIN.iter().map(|b| b.0.to_string()).collect();
        if let Ok(rd) = std::fs::read_dir(&self.shader_dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.ends_with(".wgsl") && !n.starts_with('_') && !v.contains(&n) {
                    v.push(n);
                }
            }
        }
        v.sort();
        v
    }

    fn read_source(&self, file: &str) -> Option<(String, Option<SystemTime>)> {
        let p = self.shader_dir.join(file);
        if let Ok(s) = std::fs::read_to_string(&p) {
            let m = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            return Some((s, m));
        }
        BUILTIN.iter().find(|b| b.0 == file).map(|b| (b.1.to_string(), None))
    }

    /// 装上模组的整屏效果，启动时调一次；编不过的写错误，那一个不跑。
    pub fn set_effects<'a>(&mut self, list: impl IntoIterator<Item = (&'a str, &'a str)>) {
        for (id, src) in list {
            let e = self.compile(src).map(|v| v.1).unwrap_or_else(|e| {
                eprintln!("整屏效果 {id} 编译失败：{e}");
                Vec::new()
            });
            self.effects.push(e);
        }
    }

    /// 编译一个模块的源码，返回 (声明, 入口)。
    fn compile(&self, src: &str) -> Result<(Header, Vec<Entry>), String> {
        let (header, module, words) = build_spirv(src)?;
        let mut entries = Vec::new();
        unsafe {
            let sm = self.device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None).map_err(|e| e.to_string())?;
            for ep in &module.entry_points {
                if ep.stage != naga::ShaderStage::Compute {
                    continue;
                }
                let name = std::ffi::CString::new(ep.name.clone()).unwrap();
                let info = vk::ComputePipelineCreateInfo::default()
                    .stage(vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(sm).name(&name))
                    .layout(self.layout);
                match self.device.create_compute_pipelines(vk::PipelineCache::null(), &[info], None) {
                    Ok(p) => entries.push(Entry { name: ep.name.clone(), pipeline: p[0], wg: ep.workgroup_size }),
                    Err((_, e)) => {
                        for e in &entries {
                            self.device.destroy_pipeline(e.pipeline, None);
                        }
                        self.device.destroy_shader_module(sm, None);
                        return Err(format!("创建管线失败：{e}"));
                    }
                }
            }
            self.device.destroy_shader_module(sm, None);
        }
        if !entries.iter().any(|e| e.name == "main") {
            for e in &entries {
                unsafe { self.device.destroy_pipeline(e.pipeline, None) };
            }
            return Err("模块必须有一个名为 main 的计算入口（@compute fn main）".into());
        }
        entries.sort_by_key(|e| plan(&e.name).0);
        Ok((header, entries))
    }

    /// 处理 `//! load`：文件没变就不重传。
    fn apply_loads(&mut self, loads: &[params::Load]) -> Result<(), String> {
        for l in loads {
            let slot = match l.target.as_str() {
                "tex3d_0" => 0,
                "tex3d_1" => 1,
                "tex2d_0" => 2,
                "tex2d_1" => 3,
                "tex2d_2" => 4,
                _ => 5,
            };
            let key = format!("{}|{:?}|{}", l.path, l.dims, l.format);
            if self.user[slot].source == key {
                continue;
            }
            let (dims, rgba) = usertex::read_file(&self.shader_dir.join(&l.path), &l.dims, &l.format)?;
            let tex = self.uploader.create(dims, slot < 2, &rgba, key)?;
            unsafe {
                let _ = self.device.device_wait_idle();
            }
            let old = std::mem::replace(&mut self.user[slot], tex);
            self.uploader.destroy(&old);
            let info = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: self.user[slot].view, image_layout: vk::ImageLayout::GENERAL }];
            for &set in &self.sets1 {
                unsafe {
                    self.device.update_descriptor_sets(
                        &[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(38 + slot as u32).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&info)],
                        &[],
                    );
                }
            }
        }
        Ok(())
    }

    pub fn add_module(&mut self, file: &str) {
        if self.modules.len() >= MAX_MODULES {
            return;
        }
        let Some((src, mtime)) = self.read_source(file) else { return };
        let mut m = Module {
            file: file.to_string(),
            header: Header::default(),
            enabled: true,
            values: Vec::new(),
            gpu_ms: 0.0,
            error: None,
            entries: Vec::new(),
            mtime,
            needs_compile_once: true,
            last_lut_params: Vec::new(),
        };
        match self.compile(&src) {
            Ok((h, e)) => {
                if let Err(err) = self.apply_loads(&h.loads) {
                    m.error = Some(err);
                }
                m.values = h.params.iter().map(|p| p.default.clone()).collect();
                m.header = h;
                m.entries = e;
            }
            Err(err) => {
                m.header = params::parse_header(&src).unwrap_or_default();
                m.values = m.header.params.iter().map(|p| p.default.clone()).collect();
                m.error = Some(err);
            }
        }
        self.modules.push(m);
    }

    /// 设置系统叠加层：把准星贴图（RGBA8，sRGB 数值）烘进 overlay.wgsl 再编译。
    pub fn set_overlay(&mut self, cross_w: u32, cross_h: u32, cross: &[u8]) -> Result<(), String> {
        let words: Vec<String> = cross.chunks_exact(4).map(|p| format!("{}u", u32::from_le_bytes([p[0], p[1], p[2], p[3]]))).collect();
        let n = words.len().max(1);
        let data = if words.is_empty() { "0u".to_string() } else { words.join(",") };
        let (_, entries) = self.compile(&overlay_source(cross_w, cross_h, n, &data))?;
        for e in std::mem::replace(&mut self.overlay, entries) {
            self.retired.push((self.frame_count + 3, e.pipeline));
        }
        Ok(())
    }

    pub fn remove_module(&mut self, i: usize) {
        if i < self.modules.len() {
            let m = self.modules.remove(i);
            for e in m.entries {
                self.retired.push((self.frame_count + 3, e.pipeline));
            }
        }
    }

    pub fn move_module(&mut self, i: usize, up: bool) {
        if up && i > 0 {
            self.modules.swap(i, i - 1);
        } else if !up && i + 1 < self.modules.len() {
            self.modules.swap(i, i + 1);
        }
    }

    /// 重新编译某个模块（文件改了或手动重载）。参数按名字保留。
    fn reload(&mut self, i: usize) {
        let file = self.modules[i].file.clone();
        let Some((src, mtime)) = self.read_source(&file) else { return };
        self.modules[i].mtime = mtime;
        match self.compile(&src) {
            Ok((h, e)) => {
                let load_err = self.apply_loads(&h.loads).err();
                let m = &mut self.modules[i];
                let old: Vec<(String, ParamValue)> = m.header.params.iter().map(|p| p.id.clone()).zip(m.values.iter().cloned()).collect();
                m.values = h
                    .params
                    .iter()
                    .map(|p| {
                        old.iter()
                            .find(|(id, v)| *id == p.id && std::mem::discriminant(v) == std::mem::discriminant(&p.default))
                            .map(|(_, v)| v.clone())
                            .unwrap_or_else(|| p.default.clone())
                    })
                    .collect();
                m.header = h;
                let old_entries = std::mem::replace(&mut m.entries, e);
                m.error = load_err;
                m.needs_compile_once = true;
                m.last_lut_params.clear();
                for e in old_entries {
                    self.retired.push((self.frame_count + 3, e.pipeline));
                }
            }
            Err(err) => self.modules[i].error = Some(err),
        }
    }

    pub fn reload_all(&mut self) {
        for i in 0..self.modules.len() {
            self.reload(i);
        }
    }

    /// 每帧调用：每半秒检查一次文件有没有改。
    pub fn poll_changes(&mut self) {
        if self.last_poll.elapsed().as_secs_f32() < 0.5 {
            return;
        }
        self.last_poll = Instant::now();
        for i in 0..self.modules.len() {
            let p = self.shader_dir.join(&self.modules[i].file);
            let m = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            if m.is_some() && m != self.modules[i].mtime {
                self.reload(i);
            }
        }
    }

    /// 屏幕尺寸变了：重建半分辨率的云图，更新描述符（调用前 GPU 必须空闲）。
    pub fn set_targets(&mut self, gpu: &Gpu, t: &Targets) -> Result<(), vk::Result> {
        if let Some(h) = self.half.take() {
            for i in h.all() {
                i.destroy(gpu);
            }
        }
        let (hw, hh) = (t.extent.width.div_ceil(2), t.extent.height.div_ceil(2));
        let rgba16 = vk::Format::R16G16B16A16_SFLOAT;
        let half = HalfRes {
            cur: image_2d(gpu, hw, hh, rgba16)?,
            cur_dist: image_2d(gpu, hw, hh, vk::Format::R32_SFLOAT)?,
            hist: [image_2d(gpu, hw, hh, rgba16)?, image_2d(gpu, hw, hh, rgba16)?],
            hist_dist: [image_2d(gpu, hw, hh, vk::Format::R32_SFLOAT)?, image_2d(gpu, hw, hh, vk::Format::R32_SFLOAT)?],
            mips: Image::new(gpu, t.extent, rgba16, vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::SAMPLED, vk::ImageAspectFlags::COLOR, SCENE_MIPS)?,
            scratch: [image_2d(gpu, t.extent.width, t.extent.height, rgba16)?, image_2d(gpu, t.extent.width, t.extent.height, rgba16)?],
            taa: [image_2d(gpu, t.extent.width, t.extent.height, rgba16)?, image_2d(gpu, t.extent.width, t.extent.height, rgba16)?],
        };
        self.taa_valid = false;
        let handles: Vec<vk::Image> = half.all().iter().map(|i| i.handle).collect();
        to_general_mips(gpu, &handles)?;
        self.extent = t.extent;
        self.hdr_images = t.hdr_images;
        self.chain.set_targets(gpu, t.hdr, t.extent)?;

        use vk::DescriptorType as T;
        let img = |view: vk::ImageView, layout: vk::ImageLayout| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: layout }];
        let g = vk::ImageLayout::GENERAL;
        unsafe {
            let (ro, dro) = (vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL);
            // (反照率, 法线, 深度, 光照, 输入, 输出)
            let fill = |set: vk::DescriptorSet, a: (vk::ImageView, vk::ImageLayout), n: (vk::ImageView, vk::ImageLayout), z: vk::ImageView, li: vk::ImageView, hin: vk::ImageView, hout: vk::ImageView| {
                let (a, n, z, li, hin, hout) = (img(a.0, a.1), img(n.0, n.1), img(z, dro), img(li, ro), img(hin, g), img(hout, g));
                let w = |b: u32, ty: T| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(b).descriptor_type(ty);
                self.device.update_descriptor_sets(
                    &[
                        w(2, T::SAMPLED_IMAGE).image_info(&a),
                        w(3, T::SAMPLED_IMAGE).image_info(&n),
                        w(4, T::SAMPLED_IMAGE).image_info(&z),
                        w(5, T::SAMPLED_IMAGE).image_info(&hin),
                        w(6, T::STORAGE_IMAGE).image_info(&hout),
                        w(7, T::SAMPLED_IMAGE).image_info(&li),
                    ],
                    &[],
                );
            };
            let gl = &t.glass;
            for f in 0..2 {
                fill(self.glass_resolve_sets[f], (gl.color, ro), (gl.normal, ro), gl.depth, gl.light, t.hdr[0], gl.albedo);
                fill(self.glass_light_sets[f], (gl.albedo, g), (gl.normal, ro), gl.depth, gl.light, t.hdr[0], gl.lit);
                for d in 0..2 {
                    fill(self.sets0[f][d], (t.albedo, ro), (t.normal, ro), t.depth, t.light, t.hdr[d], t.hdr[1 - d]);
                    fill(self.glass_over_sets[f][d], (gl.albedo, g), (gl.lit, g), t.depth, t.light, t.hdr[d], t.hdr[1 - d]);
                    let one = self.glass_one_sets[f][d];
                    fill(one, (gl.color, ro), (gl.normal, ro), gl.depth, gl.light, t.hdr[d], t.hdr[1 - d]);
                    let lit = img(gl.lit, g);
                    self.device.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(one).dst_binding(8).descriptor_type(T::STORAGE_IMAGE).image_info(&lit)], &[]);
                    let set = self.overlay_glass_sets[f][d];
                    fill(set, (gl.color, ro), (gl.lit, g), t.depth, t.light, t.hdr[d], t.hdr[1 - d]);
                    // 叠加层只拿光照图的 a 认远景是第几级（深度图的 a 读出来是 1，当近景算），那一格换成半透明物体的深度
                    let z = img(gl.depth, dro);
                    self.device.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(7).descriptor_type(T::SAMPLED_IMAGE).image_info(&z)], &[]);
                }
            }
            let sh = &self.shared;
            for p in 0..2usize {
                let set = self.sets1[p];
                let views: [(u32, vk::ImageView, T); 22] = [
                    (0, sh.trans.view, T::SAMPLED_IMAGE),
                    (1, sh.trans.view, T::STORAGE_IMAGE),
                    (2, sh.ms.view, T::SAMPLED_IMAGE),
                    (3, sh.ms.view, T::STORAGE_IMAGE),
                    (4, sh.skyview.view, T::SAMPLED_IMAGE),
                    (5, sh.skyview.view, T::STORAGE_IMAGE),
                    (6, sh.shape.view, T::SAMPLED_IMAGE),
                    (7, sh.shape.view, T::STORAGE_IMAGE),
                    (8, sh.detail.view, T::SAMPLED_IMAGE),
                    (9, sh.detail.view, T::STORAGE_IMAGE),
                    (10, half.cur.view, T::SAMPLED_IMAGE),
                    (11, half.cur.view, T::STORAGE_IMAGE),
                    (12, half.cur_dist.view, T::SAMPLED_IMAGE),
                    (13, half.cur_dist.view, T::STORAGE_IMAGE),
                    (14, half.hist[1 - p].view, T::SAMPLED_IMAGE),
                    (15, half.hist_dist[1 - p].view, T::SAMPLED_IMAGE),
                    (16, half.hist[p].view, T::SAMPLED_IMAGE),
                    (17, half.hist[p].view, T::STORAGE_IMAGE),
                    (18, half.hist_dist[p].view, T::SAMPLED_IMAGE),
                    (19, half.hist_dist[p].view, T::STORAGE_IMAGE),
                    (20, sh.shadow.view, T::SAMPLED_IMAGE),
                    (21, sh.shadow.view, T::STORAGE_IMAGE),
                ];
                let infos: Vec<[vk::DescriptorImageInfo; 1]> = views.iter().map(|v| img(v.1, g)).collect();
                let mut writes: Vec<vk::WriteDescriptorSet> = views
                    .iter()
                    .zip(&infos)
                    .map(|(v, i)| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(v.0).descriptor_type(v.2).image_info(i))
                    .collect();
                let extra: Vec<(u32, vk::ImageView, T)> = {
                    let mut v = vec![(25, half.mips.view, T::SAMPLED_IMAGE)];
                    for i in 0..SCENE_MIPS {
                        v.push((26 + i, half.mips.mip_views[i as usize], T::STORAGE_IMAGE));
                    }
                    v.push((34, half.scratch[0].view, T::SAMPLED_IMAGE));
                    v.push((35, half.scratch[0].view, T::STORAGE_IMAGE));
                    v.push((36, half.scratch[1].view, T::SAMPLED_IMAGE));
                    v.push((37, half.scratch[1].view, T::STORAGE_IMAGE));
                    v.push((46, half.taa[1 - p].view, T::SAMPLED_IMAGE));
                    v.push((47, half.taa[p].view, T::STORAGE_IMAGE));
                    v
                };
                let extra_infos: Vec<[vk::DescriptorImageInfo; 1]> = extra.iter().map(|v| img(v.1, g)).collect();
                for (v, i) in extra.iter().zip(&extra_infos) {
                    writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(v.0).descriptor_type(v.2).image_info(i));
                }
                let user_infos: Vec<[vk::DescriptorImageInfo; 1]> = self.user.iter().map(|u| img(u.view, g)).collect();
                for (k, i) in user_infos.iter().enumerate() {
                    writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(38 + k as u32).descriptor_type(T::SAMPLED_IMAGE).image_info(i));
                }
                let bi = [vk::DescriptorBufferInfo { buffer: sh.buf.handle, offset: 0, range: vk::WHOLE_SIZE }];
                let s0 = [vk::DescriptorImageInfo { sampler: sh.samp_clamp, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                let s1 = [vk::DescriptorImageInfo { sampler: sh.samp_repeat, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(22).descriptor_type(T::STORAGE_BUFFER).buffer_info(&bi));
                writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(23).descriptor_type(T::SAMPLER).image_info(&s0));
                writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(24).descriptor_type(T::SAMPLER).image_info(&s1));
                let sm = img(self.shadow_view, vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL);
                let s2 = [vk::DescriptorImageInfo { sampler: sh.samp_shadow, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(44).descriptor_type(T::SAMPLED_IMAGE).image_info(&sm));
                writes.push(vk::WriteDescriptorSet::default().dst_set(set).dst_binding(45).descriptor_type(T::SAMPLER).image_info(&s2));
                self.device.update_descriptor_sets(&writes, &[]);
            }
        }
        self.half = Some(half);
        Ok(())
    }

    /// 读回上一轮这组资源的模块耗时（等完 fence 之后调用）。
    pub fn read_timings(&mut self, ms: &[f32]) {
        for (k, &i) in self.ran.iter().enumerate() {
            if let (Some(m), Some(t)) = (self.modules.get_mut(i), ms.get(k)) {
                m.gpu_ms = m.gpu_ms * 0.9 + t * 0.1;
            }
        }
    }

    /// 全分辨率跑 `entries` 里叫 `name` 的入口（系统模块用），后面带屏障。
    fn run_full(&self, cmd: vk::CommandBuffer, entries: &[Entry], name: &str, set: vk::DescriptorSet, parity: usize, params: u32) {
        let dev = &self.device;
        unsafe {
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[set, self.sets1[parity]], &[params]);
            for en in entries.iter().filter(|e| e.name == name) {
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, en.pipeline);
                dev.cmd_dispatch(cmd, self.extent.width.div_ceil(en.wg[0].max(1)), self.extent.height.div_ceil(en.wg[1].max(1)), 1);
                let b = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER | vk::PipelineStageFlags2::FRAGMENT_SHADER)
                    .dst_access_mask(vk::AccessFlags2::SHADER_READ | vk::AccessFlags2::SHADER_WRITE)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
            }
        }
    }

    /// 录制所有模块。`glass` = 这一帧有半透明物体；`outline` = 选中框的棱（相对相机）。返回最终结果在哪张 HDR 图里（None = 一个模块都没跑）。
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        cmd: vk::CommandBuffer,
        frame: usize,
        view_proj: glam::Mat4,
        plain_view_proj: glam::Mat4,
        jitter: [f32; 2],
        shadow: &crate::shadow::ShadowFrame,
        env: &Environment,
        glass: bool,
        outline: &[[[f32; 3]; 2]],
        queries: vk::QueryPool,
        query_base: u32,
    ) -> Option<usize> {
        profile::zone!("post_record");
        self.frame_count += 1;
        // 回收旧管线。
        let now = self.frame_count;
        let dev = self.device.clone();
        self.retired.retain(|(when, p)| {
            if *when <= now {
                unsafe { dev.destroy_pipeline(*p, None) };
                false
            } else {
                true
            }
        });

        let e = self.extent;
        // 上一帧的 view-proj 换算到这一帧相机位置。
        let prev = match self.prev_view_proj {
            Some((vp, p)) => {
                let d = glam::Vec3::new((env.cam_pos[0] - p[0]) as f32, (env.cam_pos[1] - p[1]) as f32, (env.cam_pos[2] - p[2]) as f32);
                vp * glam::Mat4::from_translation(d)
            }
            None => plain_view_proj,
        };
        self.prev_view_proj = Some((plain_view_proj, env.cam_pos));

        let mut u = [0f32; 72 + 48 + 64 + 12 + 4 + MAX_LINES * 8 + 16];
        u[0..16].copy_from_slice(&view_proj.to_cols_array());
        u[16..32].copy_from_slice(&view_proj.inverse().to_cols_array());
        u[32..48].copy_from_slice(&prev.to_cols_array());
        u[48..52].copy_from_slice(&[env.cam_pos[0] as f32, env.cam_pos[1] as f32, env.cam_pos[2] as f32, 0.0]);
        u[52..56].copy_from_slice(&[env.sun_dir[0], env.sun_dir[1], env.sun_dir[2], env.dark_disc as u8 as f32]);
        u[56..60].copy_from_slice(&[env.moon_dir[0], env.moon_dir[1], env.moon_dir[2], 0.0]);
        u[60..64].copy_from_slice(&[e.width as f32, e.height as f32, 1.0 / e.width as f32, 1.0 / e.height as f32]);
        u[64..68].copy_from_slice(&[(env.real_seconds % 100_000.0) as f32, env.day_fraction, (env.world_ticks % 1_000_000.0) as f32, (self.frame_count % 1_000_000) as f32]);
        u[68..72].copy_from_slice(&[env.dt, 1.0 / (env.fov_y * 0.5).tan().max(1e-4), e.width as f32 / e.height.max(1) as f32, 0.05]);
        for (i, a) in env.attrs.iter().enumerate() {
            u[72 + i * 4..76 + i * 4].copy_from_slice(a);
        }
        for (i, m) in shadow.mats.iter().enumerate() {
            u[120 + i * 16..136 + i * 16].copy_from_slice(&m.to_cols_array());
        }
        u[184..188].copy_from_slice(&shadow.radius);
        let taa_on = self.modules.iter().any(|m| m.enabled && m.header.params.iter().any(|p| p.id == "taa_blend"));
        let shadow_on = if shadow.on { 1.0 } else { 0.0 };
        u[188..192].copy_from_slice(&[shadow_on, crate::shadow::RES as f32, if taa_on && self.taa_valid { 1.0 } else { 0.0 }, if taa_on { 1.0 } else { 0.0 }]);
        // 抖动换算成屏幕 uv（y 向下）。
        u[192..196].copy_from_slice(&[jitter[0] * 0.5, -jitter[1] * 0.5, 0.0, 0.0]);
        // 选中框：在这里投影到屏幕上，着色器只对框附近的像素逐条算。
        let mut n = 0;
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let half_w = (2.5f32).max(e.width as f32 / 1920.0 * 2.5) * 0.5;
        for l in outline.iter().take(MAX_LINES) {
            // 往相机缩 1/256，免得和方块面打架（原版的做法）。
            let [mut a, mut b] = l.map(|p| plain_view_proj * (glam::Vec3::from(p) * (1.0 - 1.0 / 256.0)).extend(1.0));
            let near = 0.05;
            if a.w < near && b.w < near {
                continue;
            }
            if a.w < near {
                a = a.lerp(b, (near - a.w) / (b.w - a.w));
            } else if b.w < near {
                b = b.lerp(a, (near - b.w) / (a.w - b.w));
            }
            for (k, c) in [a, b].into_iter().enumerate() {
                let x = (c.x / c.w * 0.5 + 0.5) * e.width as f32;
                let y = (0.5 - c.y / c.w * 0.5) * e.height as f32;
                u[200 + n * 8 + k * 4..204 + n * 8 + k * 4].copy_from_slice(&[x, y, c.z / c.w, 0.0]);
                bounds = [bounds[0].min(x - half_w), bounds[1].min(y - half_w), bounds[2].max(x + half_w), bounds[3].max(y + half_w)];
            }
            n += 1;
        }
        u[194] = n as f32;
        u[195] = half_w;
        u[196..200].copy_from_slice(&bounds);
        // 原版的云：相机在哪一格，和视频设置合起来的样式、距离
        let c = 200 + MAX_LINES * 8;
        let [w, h, _] = self.user[CLOUD_TEXTURE].dims;
        u[c..c + 4].copy_from_slice(&env.clouds.place(env.cam_pos, self.cloud_param("speed").unwrap_or(1.0), [w, h]));
        let (mode, range) = env.clouds.merge(self.cloud_param("mode").unwrap_or(2.0) as u32, self.cloud_param("range").unwrap_or(clouds::MAX_RANGE as f32));
        u[c + 4..c + 8].copy_from_slice(&[mode as f32, range, 0.0, 0.0]);
        u[c + 8..c + 11].copy_from_slice(&env.fog_color);
        u[c + 12..c + 14].copy_from_slice(&env.water_fog);
        u[c + 14] = env.attack_indicator as f32;
        self.taa_valid = taa_on;
        let ub: &[u8] = unsafe { std::slice::from_raw_parts(u.as_ptr().cast(), u.len() * 4) };
        self.frame_buf.write(frame as u64 * FRAME_UNIFORM, ub);

        // 参数：每个模块占一段 256 字节对齐的空间。
        let mut offsets = vec![0u32; self.modules.len()];
        let mut cursor = 0u64;
        let mut packed_all = Vec::with_capacity(self.modules.len());
        for (i, m) in self.modules.iter().enumerate() {
            let bytes = params::pack(&m.header.params, &m.values);
            if cursor + bytes.len() as u64 > PARAMS_PER_FRAME {
                break;
            }
            self.params_buf.write(frame as u64 * PARAMS_PER_FRAME + cursor, &bytes);
            offsets[i] = cursor as u32;
            cursor += (bytes.len() as u64).div_ceil(PARAM_ALIGN) * PARAM_ALIGN;
            packed_all.push(bytes);
        }

        let parity = (self.frame_count % 2) as usize;
        let (fw, fh) = (e.width, e.height);
        let (hw, hh) = (fw.div_ceil(2), fh.div_ceil(2));
        let mut dir = 0usize;
        self.ran.clear();
        // 半透明：跟着最后一个光照模块再算一遍光，在最后一个光照 / 天空 / 云模块之后盖上去。
        let base_of = |m: &Module| matches!(m.header.kind.as_str(), "lighting" | "sky" | "clouds") || m.file.contains("clouds");
        let runs = |m: &Module| m.enabled && !m.entries.is_empty();
        let light_at = if glass { self.modules.iter().rposition(|m| runs(m) && m.header.kind == "lighting") } else { None };
        let over_at = light_at.and_then(|_| self.modules.iter().rposition(|m| runs(m) && base_of(m)));
        // 光照模块自己带了半透明入口：还原底色、算光、盖上去在一遍里做完，中间两张图不用写
        let one = light_at.is_some_and(|i| self.modules[i].entries.iter().any(|e| e.name == GLASS_ENTRY));
        if light_at.is_some() && !one {
            self.run_full(cmd, &self.glass_resolve, "main", self.glass_resolve_sets[frame], parity, 0);
        }
        unsafe {
            for i in 0..self.modules.len() {
                let m = &self.modules[i];
                if !m.enabled || m.entries.is_empty() || i >= packed_all.len() {
                    continue;
                }
                let lut_changed = m.last_lut_params != packed_all[i];
                let k = self.ran.len() as u32;
                if k as usize >= MAX_MODULES {
                    break;
                }
                dev.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::COMPUTE_SHADER, queries, query_base + k * 2);
                dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[self.sets0[frame][dir], self.sets1[parity]], &[offsets[i]]);
                for en in &m.entries {
                    let (_, freq, size) = plan(&en.name);
                    let run = match freq {
                        Freq::Every => true,
                        Freq::OnCompile => m.needs_compile_once,
                        Freq::OnParams => lut_changed || m.needs_compile_once,
                        Freq::Never => false,
                    };
                    if !run {
                        continue;
                    }
                    let wg = [en.wg[0].max(1), en.wg[1].max(1), en.wg[2].max(1)];
                    let groups = match size {
                        Size::Full => [fw.div_ceil(wg[0]), fh.div_ceil(wg[1]), 1],
                        Size::Half => [hw.div_ceil(wg[0]), hh.div_ceil(wg[1]), 1],
                        Size::Fixed(x, y, z) => [x.div_ceil(wg[0]), y.div_ceil(wg[1]), z.div_ceil(wg[2])],
                        Size::Groups(x, y, z) => [x, y, z],
                        Size::Atlas => [(hw + 16).min(fw).div_ceil(wg[0]), (fh * 3 / 4 + 64).min(fh).div_ceil(wg[1]), 1],
                        Size::HalfPad => [(hw + 8).min(fw).div_ceil(wg[0]), (hh + 8).min(fh).div_ceil(wg[1]), 1],
                        Size::Checker => [hw.div_ceil(wg[0]), fh.div_ceil(wg[1]), 1],
                        Size::Mip(l) => [(fw >> l).max(1).div_ceil(wg[0]), (fh >> l).max(1).div_ceil(wg[1]), 1],
                    };
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, en.pipeline);
                    dev.cmd_dispatch(cmd, groups[0], groups[1], groups[2]);
                    let b = [vk::MemoryBarrier2::default()
                        .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                        .src_access_mask(vk::AccessFlags2::SHADER_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER | vk::PipelineStageFlags2::FRAGMENT_SHADER)
                        .dst_access_mask(vk::AccessFlags2::SHADER_READ | vk::AccessFlags2::SHADER_WRITE)];
                    dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
                }
                if light_at == Some(i) && !one {
                    self.run_full(cmd, &self.modules[i].entries, "main", self.glass_light_sets[frame], parity, offsets[i]);
                }
                let mut next = 1 - dir;
                if over_at == Some(i) {
                    match light_at.filter(|_| one) {
                        Some(l) => self.run_full(cmd, &self.modules[l].entries, GLASS_ENTRY, self.glass_one_sets[frame][next], parity, offsets[l]),
                        None => self.run_full(cmd, &self.glass_over, "main", self.glass_over_sets[frame][next], parity, 0),
                    }
                    next = 1 - next;
                }
                dev.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::COMPUTE_SHADER, queries, query_base + k * 2 + 1);
                let m = &mut self.modules[i];
                m.needs_compile_once = false;
                m.last_lut_params = packed_all[i].clone();
                self.ran.push(i);
                dir = next;
            }
        }
        if self.ran.is_empty() {
            return None;
        }
        // 模组的整屏效果：env[11].w 第 8..10 位是第几种（0 不开），第 11..13 位是哪一个；准星画在它上面
        let mut plain = self.chain.idle() && self.ran.last().copied() == over_at;
        let flags = env.attrs[11][3] as u32;
        if flags >> 8 & 7 != 0
            && let Some(e) = self.effects.get((flags >> 11 & 7) as usize).filter(|e| !e.is_empty())
        {
            self.run_full(cmd, e, "main", self.sets0[frame][dir], parity, 0);
            dir = 1 - dir;
            plain = false;
        }
        self.chain.record(&dev, cmd, dir);
        // 系统叠加层（参数是左上角和有没有半透明物体，参数区放在所有模块后面）。
        if !self.overlay.is_empty()
            && cursor + 16 <= PARAMS_PER_FRAME
            && let Some([x0, y0, x1, y1]) = self.overlay_area(env, (n > 0).then_some(bounds))
        {
            // 半透明物体真盖上去了才让叠加层看它那套图
            let glass = if over_at.is_none() { 0.0 } else if plain { 2.0 } else { 1.0 };
            let sets = if over_at.is_none() { &self.sets0 } else { &self.overlay_glass_sets };
            let at: Vec<u8> = [x0 as f32, y0 as f32, glass, 0.0].iter().flat_map(|f: &f32| f.to_le_bytes()).collect();
            self.params_buf.write(frame as u64 * PARAMS_PER_FRAME + cursor, &at);
            // 把那一块拷到另一张图，再从那边读、写回原处：别的地方不用动。
            unsafe {
                use vk::{AccessFlags2 as A, PipelineStageFlags2 as P};
                let barrier = |src: (P, A), dst: (P, A)| {
                    let b = [vk::MemoryBarrier2::default().src_stage_mask(src.0).src_access_mask(src.1).dst_stage_mask(dst.0).dst_access_mask(dst.1)];
                    dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
                };
                let copy = (P::TRANSFER, A::TRANSFER_READ | A::TRANSFER_WRITE);
                let shade = (P::COMPUTE_SHADER, A::SHADER_READ | A::SHADER_WRITE);
                barrier((P::COMPUTE_SHADER, A::SHADER_WRITE), copy);
                let layer = vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 };
                let off = vk::Offset3D { x: x0 as i32, y: y0 as i32, z: 0 };
                // 着色器按 8×8 一组写，右下会多出几个像素，也要拷到
                let (w, h) = ((x1 - x0).next_multiple_of(8).min(fw - x0), (y1 - y0).next_multiple_of(8).min(fh - y0));
                let region = [vk::ImageCopy { src_subresource: layer, src_offset: off, dst_subresource: layer, dst_offset: off, extent: vk::Extent3D { width: w, height: h, depth: 1 } }];
                dev.cmd_copy_image(cmd, self.hdr_images[dir], vk::ImageLayout::GENERAL, self.hdr_images[1 - dir], vk::ImageLayout::GENERAL, &region);
                barrier(copy, shade);
                dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[sets[frame][1 - dir], self.sets1[parity]], &[cursor as u32]);
                for en in &self.overlay {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, en.pipeline);
                    dev.cmd_dispatch(cmd, w.div_ceil(8), h.div_ceil(8), 1);
                }
                barrier((P::COMPUTE_SHADER, A::SHADER_WRITE), (P::COMPUTE_SHADER | P::FRAGMENT_SHADER, A::SHADER_READ | A::SHADER_WRITE));
            }
        }
        Some(dir)
    }

    /// 叠加层要处理屏幕上哪一块（左上右下，像素）：头在水里、调了亮度是整屏，平时只有准星和选中框。
    fn overlay_area(&self, env: &Environment, outline: Option<[f32; 4]>) -> Option<[u32; 4]> {
        let (w, h) = (self.extent.width, self.extent.height);
        let info = env.attrs[11];
        let flags = info[3] as u32;
        if info[0] > 0.5 || flags & 4 != 0 {
            return Some([0, 0, w, h]);
        }
        let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut add = |b: [f32; 4]| r = [r[0].min(b[0]), r[1].min(b[1]), r[2].max(b[2]), r[3].max(b[3])];
        if flags & 2 != 0 {
            // 准星 15×15，按界面缩放放大；多留几个像素
            let s = (flags >> 4 & 15).max(1) as f32 * 10.0;
            let off = env.attrs[5][3] as u32;
            let (cx, cy) = (w as f32 * 0.5 + (off >> 12) as f32 - 2048.0, h as f32 * 0.5 + (off & 4095) as f32 - 2048.0);
            let bottom = if env.attack_indicator == 0 { s } else { s * 2.7 };
            add([cx - s, cy - s, cx + s, cy + bottom]);
        }
        if flags & 8 != 0 {
            // 枪的准星：张开时最远的一头
            let radius = 17.0 + 3.2 * env.attrs[5][3];
            let s = (flags >> 4 & 15).max(1) as f32 * if env.attack_indicator == 0 { radius } else { radius.max(27.0) };
            let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
            add([cx - s, cy - s, cx + s, cy + s]);
        }
        if let Some(b) = outline {
            add(b);
        }
        let at = |v: f32, max: u32| v.clamp(0.0, max as f32) as u32;
        let r = [at(r[0].floor(), w), at(r[1].floor(), h), at(r[2].ceil() + 1.0, w), at(r[3].ceil() + 1.0, h)];
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }

    /// 本帧跑了几个模块（读时间戳用）。
    pub fn ran_count(&self) -> usize {
        self.ran.len()
    }

    // ---------- 预设 ----------

    pub fn to_json(&self) -> Value {
        let modules: Vec<Value> = self
            .modules
            .iter()
            .map(|m| {
                let mut p = serde_json::Map::new();
                for (d, v) in m.header.params.iter().zip(&m.values) {
                    p.insert(d.id.clone(), params::to_json(v));
                }
                json!({ "file": m.file, "enabled": m.enabled, "params": p })
            })
            .collect();
        json!({ "modules": modules })
    }

    fn clear(&mut self) {
        for i in (0..self.modules.len()).rev() {
            self.remove_module(i);
        }
    }

    /// 换回默认的模块链（原版的三个），参数也是默认的。
    pub fn reset(&mut self) {
        self.clear();
        for f in DEFAULT_CHAIN {
            self.add_module(f);
        }
    }

    pub fn load_json(&mut self, v: &Value) {
        let Some(list) = v.get("modules").and_then(|m| m.as_array()) else { return };
        self.clear();
        for item in list {
            let Some(file) = item.get("file").and_then(|f| f.as_str()) else { continue };
            self.add_module(file);
            let Some(m) = self.modules.last_mut() else { continue };
            if m.file != file {
                continue;
            }
            m.enabled = item.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true);
            if let Some(p) = item.get("params").and_then(|p| p.as_object()) {
                for (d, val) in m.header.params.iter().zip(m.values.iter_mut()) {
                    if let Some(j) = p.get(&d.id) {
                        *val = params::from_json(d, j);
                    }
                }
            }
        }
    }

    pub fn destroy(&mut self, gpu: &Gpu) {
        self.chain.destroy(gpu);
        unsafe {
            let dev = &gpu.device;
            for m in &self.modules {
                for e in &m.entries {
                    dev.destroy_pipeline(e.pipeline, None);
                }
            }
            for (_, p) in self.retired.drain(..) {
                dev.destroy_pipeline(p, None);
            }
            for e in self.overlay.iter().chain(&self.glass_resolve).chain(&self.glass_over).chain(self.effects.iter().flatten()) {
                dev.destroy_pipeline(e.pipeline, None);
            }
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout0, None);
            dev.destroy_descriptor_set_layout(self.set_layout1, None);
            dev.destroy_sampler(self.shared.samp_clamp, None);
            dev.destroy_sampler(self.shared.samp_repeat, None);
            dev.destroy_sampler(self.shared.samp_shadow, None);
        }
        let sh = &self.shared;
        for i in [&sh.trans, &sh.ms, &sh.skyview, &sh.shape, &sh.detail, &sh.shadow] {
            i.destroy(gpu);
        }
        sh.buf.destroy(gpu);
        if let Some(h) = self.half.take() {
            for i in h.all() {
                i.destroy(gpu);
            }
        }
        self.frame_buf.destroy(gpu);
        self.params_buf.destroy(gpu);
        for u in &self.user {
            self.uploader.destroy(u);
        }
    }
}

/// 填好准星的 overlay.wgsl。
fn overlay_source(cross_w: u32, cross_h: u32, n: usize, data: &str) -> String {
    include_str!("overlay.wgsl")
        .replace("__CROSS_W__", &format!("{cross_w}u"))
        .replace("__CROSS_H__", &format!("{cross_h}u"))
        .replace("__CROSS_N__", &n.to_string())
        .replace("__CROSS_DATA__", data)
}

/// WGSL（模块源码 + 参数结构体 + 系统声明）→ SPIR-V。
pub fn build_spirv(src: &str) -> Result<(Header, naga::Module, Vec<u32>), String> {
    let header = params::parse_header(src)?;
    let full = format!("{src}\n{}\n{PRELUDE}", params::wgsl_struct(&header.params));
    let module = naga::front::wgsl::parse_str(&full).map_err(|e| e.emit_to_string(&full))?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(&full))?;
    // 组内共享内存不用先清零（模块都是先写后读），省一遍写。
    let options = naga::back::spv::Options {
        lang_version: (1, 3),
        zero_initialize_workgroup_memory: naga::back::spv::ZeroInitializeWorkgroupMemoryMode::None,
        ..Default::default()
    };
    let words = naga::back::spv::write_vec(&module, &info, &options, None).map_err(|e| e.to_string())?;
    Ok((header, module, words))
}

#[cfg(test)]
mod tests {
    #[test]
    fn builtin_modules_compile() {
        let mut bad = Vec::new();
        let overlay = super::overlay_source(0, 0, 1, "0u");
        for (name, src) in super::BUILTIN.iter().copied().chain([("glass_resolve", super::GLASS_RESOLVE), ("glass_over", super::GLASS_OVER), ("overlay", overlay.as_str())]) {
            match super::build_spirv(src) {
                Ok((h, m, _)) => println!("{name}: {} 个参数，入口 {:?}", h.params.len(), m.entry_points.iter().map(|e| e.name.clone()).collect::<Vec<_>>()),
                Err(e) => bad.push(format!("{name}:\n{e}")),
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n\n"));
    }

    /// 默认的光照模块带着半透明入口：没有它画面照样对，只是悄悄退回三遍、变慢。跟着模块跑的入口里不能有它。
    #[test]
    fn 默认光照的半透明一遍做完() {
        let light = super::BUILTIN.iter().find(|b| b.0 == super::DEFAULT_CHAIN[0]).unwrap();
        let (h, m, _) = super::build_spirv(light.1).unwrap();
        assert_eq!(h.kind, "lighting");
        assert!(m.entry_points.iter().any(|e| e.name == super::GLASS_ENTRY), "{} 没有 {} 入口", light.0, super::GLASS_ENTRY);
        assert!(matches!(super::plan(super::GLASS_ENTRY).1, super::Freq::Never));
    }
}

/// 预设文件目录里的预设名。
pub fn list_presets(dir: &Path) -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(s) = n.strip_suffix(".json") {
                v.push(s.to_string());
            }
        }
    }
    v.sort();
    v
}
