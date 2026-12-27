//! 光影包用的图像、采样器、管线怎么建。

use crate::context::Gpu;
use crate::mem::{Image, immediate};
use ash::vk;
use shaderpack::translate::{BufferBinding, DepthMode, ImageBinding, SamplerBinding, SamplerKind, TranslatedCompute, TranslatedProgram};
use shaderpack::{BlendFactor, BlendMode};

pub type R<T> = Result<T, vk::Result>;

/// 一种格式：Vulkan 的格式、是不是整数、有没有 alpha（没有的读出来是 1）。
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub vk: vk::Format,
    pub kind: SamplerKind,
    pub alpha: bool,
}

/// 显卡大多不能往三个分量的格式里画，换成四个分量的。
pub fn format(name: &str) -> Format {
    use vk::Format as F;
    let vk = match name {
        "R8" => F::R8_UNORM,
        "RG8" => F::R8G8_UNORM,
        "R8_SNORM" => F::R8_SNORM,
        "RG8_SNORM" => F::R8G8_SNORM,
        "RGB8_SNORM" | "RGBA8_SNORM" => F::R8G8B8A8_SNORM,
        "R16" => F::R16_UNORM,
        "RG16" => F::R16G16_UNORM,
        "RGB16" | "RGBA16" => F::R16G16B16A16_UNORM,
        "R16_SNORM" => F::R16_SNORM,
        "RG16_SNORM" => F::R16G16_SNORM,
        "RGB16_SNORM" | "RGBA16_SNORM" => F::R16G16B16A16_SNORM,
        "R16F" => F::R16_SFLOAT,
        "RG16F" => F::R16G16_SFLOAT,
        "RGB16F" | "RGBA16F" | "RGB9_E5" => F::R16G16B16A16_SFLOAT,
        "R32F" => F::R32_SFLOAT,
        "RG32F" => F::R32G32_SFLOAT,
        "RGB32F" | "RGBA32F" => F::R32G32B32A32_SFLOAT,
        "R8I" => F::R8_SINT,
        "RG8I" => F::R8G8_SINT,
        "RGB8I" | "RGBA8I" => F::R8G8B8A8_SINT,
        "R8UI" => F::R8_UINT,
        "RG8UI" => F::R8G8_UINT,
        "RGB8UI" | "RGBA8UI" => F::R8G8B8A8_UINT,
        "R16I" => F::R16_SINT,
        "RG16I" => F::R16G16_SINT,
        "RGB16I" | "RGBA16I" => F::R16G16B16A16_SINT,
        "R16UI" => F::R16_UINT,
        "RG16UI" => F::R16G16_UINT,
        "RGB16UI" | "RGBA16UI" => F::R16G16B16A16_UINT,
        "R32I" => F::R32_SINT,
        "RG32I" => F::R32G32_SINT,
        "RGB32I" | "RGBA32I" => F::R32G32B32A32_SINT,
        "R32UI" => F::R32_UINT,
        "RG32UI" => F::R32G32_UINT,
        "RGB32UI" | "RGBA32UI" => F::R32G32B32A32_UINT,
        "RGB10_A2" => F::A2B10G10R10_UNORM_PACK32,
        "RGB10_A2UI" => F::A2B10G10R10_UINT_PACK32,
        "R11F_G11F_B10F" => F::B10G11R11_UFLOAT_PACK32,
        _ => F::R8G8B8A8_UNORM,
    };
    let kind = if name.ends_with("UI") {
        SamplerKind::Uint
    } else if name.ends_with('I') {
        SamplerKind::Int
    } else {
        SamplerKind::Float
    };
    let alpha = name.starts_with("RGBA") || matches!(name, "RGB10_A2" | "RGB10_A2UI" | "RGB5_A1");
    Format { vk, kind, alpha }
}

/// 一直留在 GENERAL 布局的颜色图。
pub struct Color {
    pub image: Image,
    /// 采样用；没有 alpha 的格式读出来 alpha 是 1
    read: vk::ImageView,
    pub format: Format,
}

impl Color {
    /// `storage`：计算着色器要直接读写它。
    pub fn new(gpu: &Gpu, size: [u32; 2], format: Format, mipmap: bool, storage: bool) -> R<Color> {
        use vk::ImageUsageFlags as U;
        let e = vk::Extent2D { width: size[0], height: size[1] };
        let mips = if mipmap { 32 - size[0].max(size[1]).leading_zeros() } else { 1 };
        let usage = U::COLOR_ATTACHMENT | U::SAMPLED | U::TRANSFER_SRC | U::TRANSFER_DST | if storage { U::STORAGE } else { U::empty() };
        let image = Image::new(gpu, e, format.vk, usage, vk::ImageAspectFlags::COLOR, mips)?;
        let a = if format.alpha { vk::ComponentSwizzle::IDENTITY } else { vk::ComponentSwizzle::ONE };
        let read = unsafe {
            gpu.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image.handle)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format.vk)
                    .components(vk::ComponentMapping { a, ..Default::default() })
                    .subresource_range(range(vk::ImageAspectFlags::COLOR)),
                None,
            )?
        };
        Ok(Color { image, read, format })
    }

    pub fn read(&self) -> vk::ImageView {
        self.read
    }

    /// 画的时候用：第 0 级，不改分量。
    pub fn write(&self) -> vk::ImageView {
        self.image.mip_views.first().copied().unwrap_or(self.image.view)
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe { gpu.device.destroy_image_view(self.read, None) };
        self.image.destroy(gpu);
    }
}

pub fn range(aspect: vk::ImageAspectFlags) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default().aspect_mask(aspect).level_count(vk::REMAINING_MIP_LEVELS).layer_count(vk::REMAINING_ARRAY_LAYERS)
}

/// 换布局，前后都等全部完成。
pub fn transition(dev: &ash::Device, cmd: vk::CommandBuffer, list: &[(vk::Image, vk::ImageAspectFlags, vk::ImageLayout, vk::ImageLayout)]) {
    let all = vk::PipelineStageFlags2::ALL_COMMANDS;
    let (r, w) = (vk::AccessFlags2::MEMORY_READ, vk::AccessFlags2::MEMORY_WRITE);
    let b: Vec<_> = list
        .iter()
        .map(|&(image, aspect, from, to)| {
            vk::ImageMemoryBarrier2::default()
                .old_layout(from)
                .new_layout(to)
                .src_stage_mask(all)
                .src_access_mask(w)
                .dst_stage_mask(all)
                .dst_access_mask(r | w)
                .image(image)
                .subresource_range(range(aspect))
        })
        .collect();
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) };
}

/// 前面写的全部做完，后面才能读写。
pub fn barrier(dev: &ash::Device, cmd: vk::CommandBuffer) {
    let all = vk::PipelineStageFlags2::ALL_COMMANDS;
    let b = [vk::MemoryBarrier2::default()
        .src_stage_mask(all)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(all)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)];
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b)) };
}

/// 一个维度的贴图，`size` 里不用的写 1。内容是一整块，建好后留在 GENERAL。
pub struct Texture {
    image: vk::Image,
    memory: vk::DeviceMemory,
    pub view: vk::ImageView,
}

impl Texture {
    /// `dim` 照 [`SamplerBinding::dim`]：1、2、3，6 是 cube；`bytes` 空着就全是 0。
    pub fn new(gpu: &Gpu, dim: u32, array: bool, size: [u32; 3], format: vk::Format, bytes: &[u8]) -> R<Texture> {
        Self::with(gpu, dim, array, size, format, bytes, vk::ImageUsageFlags::empty())
    }

    /// 着色器直接读写的，一开始全是 0。
    pub fn storage(gpu: &Gpu, dim: u32, size: [u32; 3], format: vk::Format) -> R<Texture> {
        Self::with(gpu, dim, false, size, format, &[], vk::ImageUsageFlags::STORAGE)
    }

    fn with(gpu: &Gpu, dim: u32, array: bool, size: [u32; 3], format: vk::Format, bytes: &[u8], more: vk::ImageUsageFlags) -> R<Texture> {
        use vk::ImageViewType as V;
        let layers = if dim == 6 { 6 } else { 1 };
        let (kind, view) = match (dim, array) {
            (1, false) => (vk::ImageType::TYPE_1D, V::TYPE_1D),
            (1, true) => (vk::ImageType::TYPE_1D, V::TYPE_1D_ARRAY),
            (3, _) => (vk::ImageType::TYPE_3D, V::TYPE_3D),
            (6, false) => (vk::ImageType::TYPE_2D, V::CUBE),
            (6, true) => (vk::ImageType::TYPE_2D, V::CUBE_ARRAY),
            (_, true) => (vk::ImageType::TYPE_2D, V::TYPE_2D_ARRAY),
            _ => (vk::ImageType::TYPE_2D, V::TYPE_2D),
        };
        let extent = vk::Extent3D { width: size[0], height: size[1], depth: size[2] };
        let dev = &gpu.device;
        unsafe {
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .flags(if dim == 6 { vk::ImageCreateFlags::CUBE_COMPATIBLE } else { vk::ImageCreateFlags::empty() })
                    .image_type(kind)
                    .format(format)
                    .extent(extent)
                    .mip_levels(1)
                    .array_layers(layers)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST | more),
                None,
            )?;
            let req = dev.get_image_memory_requirements(image);
            let ty = crate::mem::find_memory(gpu, req.memory_type_bits, &[vk::MemoryPropertyFlags::DEVICE_LOCAL]).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            dev.bind_image_memory(image, memory, 0)?;
            let staging = if bytes.is_empty() {
                None
            } else {
                let b = crate::mem::Buffer::new(gpu, bytes.len() as u64, vk::BufferUsageFlags::TRANSFER_SRC, crate::mem::Location::Upload)?;
                b.write(0, bytes);
                Some(b)
            };
            immediate(gpu, |cmd| {
                let c = vk::ImageAspectFlags::COLOR;
                transition(dev, cmd, &[(image, c, vk::ImageLayout::UNDEFINED, vk::ImageLayout::GENERAL)]);
                match &staging {
                    Some(b) => {
                        let sub = vk::ImageSubresourceLayers::default().aspect_mask(c).layer_count(layers);
                        dev.cmd_copy_buffer_to_image(cmd, b.handle, image, vk::ImageLayout::GENERAL, &[vk::BufferImageCopy::default().image_subresource(sub).image_extent(extent)]);
                    }
                    None => dev.cmd_clear_color_image(cmd, image, vk::ImageLayout::GENERAL, &vk::ClearColorValue::default(), &[range(c)]),
                }
                barrier(dev, cmd);
            })?;
            if let Some(b) = staging {
                b.destroy(gpu);
            }
            let view = dev.create_image_view(&vk::ImageViewCreateInfo::default().image(image).view_type(view).format(format).subresource_range(range(vk::ImageAspectFlags::COLOR)), None)?;
            Ok(Texture { image, memory, view })
        }
    }

    pub fn handle(&self) -> vk::Image {
        self.image
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            gpu.device.destroy_image_view(self.view, None);
            gpu.device.destroy_image(self.image, None);
            gpu.device.free_memory(self.memory, None);
        }
    }
}

/// 采样器种类，建一次共用。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Filter {
    Nearest,
    Linear,
    /// 放大缩小线性，级间线性
    Mipped,
    NearestMipped,
    LinearRepeat,
    NearestRepeat,
    /// 方块图集：像素不插值，级间线性
    Atlas,
    /// `sampler2DShadow`
    Compare,
}

pub fn sampler(gpu: &Gpu, f: Filter) -> R<vk::Sampler> {
    use vk::Filter as F;
    let nearest = matches!(f, Filter::Nearest | Filter::NearestMipped | Filter::NearestRepeat | Filter::Atlas);
    let filter = if nearest { F::NEAREST } else { F::LINEAR };
    let repeat = matches!(f, Filter::LinearRepeat | Filter::NearestRepeat);
    let address = if repeat { vk::SamplerAddressMode::REPEAT } else { vk::SamplerAddressMode::CLAMP_TO_EDGE };
    let mips = matches!(f, Filter::Mipped | Filter::NearestMipped | Filter::Atlas);
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(filter)
        .min_filter(filter)
        .mipmap_mode(if mips { vk::SamplerMipmapMode::LINEAR } else { vk::SamplerMipmapMode::NEAREST })
        .address_mode_u(address)
        .address_mode_v(address)
        .address_mode_w(address)
        .compare_enable(f == Filter::Compare)
        .compare_op(vk::CompareOp::LESS_OR_EQUAL)
        .max_lod(if mips { vk::LOD_CLAMP_NONE } else { 0.0 });
    unsafe { gpu.device.create_sampler(&info, None) }
}

fn factor(f: BlendFactor) -> vk::BlendFactor {
    use vk::BlendFactor as V;
    match f {
        BlendFactor::Zero => V::ZERO,
        BlendFactor::One => V::ONE,
        BlendFactor::SrcColor => V::SRC_COLOR,
        BlendFactor::OneMinusSrcColor => V::ONE_MINUS_SRC_COLOR,
        BlendFactor::DstColor => V::DST_COLOR,
        BlendFactor::OneMinusDstColor => V::ONE_MINUS_DST_COLOR,
        BlendFactor::SrcAlpha => V::SRC_ALPHA,
        BlendFactor::OneMinusSrcAlpha => V::ONE_MINUS_SRC_ALPHA,
        BlendFactor::DstAlpha => V::DST_ALPHA,
        BlendFactor::OneMinusDstAlpha => V::ONE_MINUS_DST_ALPHA,
        BlendFactor::SrcAlphaSaturate => V::SRC_ALPHA_SATURATE,
    }
}

/// 原版半透明的混合。
pub const TRANSLUCENT: BlendMode =
    BlendMode { src: BlendFactor::SrcAlpha, dst: BlendFactor::OneMinusSrcAlpha, src_alpha: BlendFactor::One, dst_alpha: BlendFactor::OneMinusSrcAlpha };

/// 原版 BlendFunction.OVERLAY：太阳、月亮、星星。
pub const ADD: BlendMode = BlendMode { src: BlendFactor::SrcAlpha, dst: BlendFactor::One, src_alpha: BlendFactor::One, dst_alpha: BlendFactor::Zero };

/// 原版 BlendFunction.CRUMBLING：破坏裂纹。
pub const CRUMBLING: BlendMode = BlendMode { src: BlendFactor::DstColor, dst: BlendFactor::SrcColor, src_alpha: BlendFactor::One, dst_alpha: BlendFactor::Zero };

/// 顶点怎么来。
pub enum Vertices<'a> {
    /// 顶点着色器自己取（地形）
    Pull(&'a [u32]),
    /// 顶点缓冲：第 0 个缓冲的步长，属性名 → (格式, 偏移)；别的属性从第 1 个缓冲读常数
    Buffer(u32, &'a [(&'a str, vk::Format, u32)]),
}

/// 第 1 个缓冲的内容：先 16 字节的 1.0，再全是 0。
pub const CONSTANT_BYTES: u64 = 64;

pub struct Recipe<'a> {
    pub program: &'a TranslatedProgram,
    pub vertices: Vertices<'a>,
    /// set 0、set 2、set 3 的布局；set 1 按程序建
    pub layouts: [vk::DescriptorSetLayout; 3],
    pub targets: Vec<(Format, Option<BlendMode>)>,
    /// 深度测试；写不写
    pub depth: Option<bool>,
    pub cull: vk::CullModeFlags,
}

pub struct Program {
    pub pipeline: vk::Pipeline,
    pub layout: vk::PipelineLayout,
    pub set_layout: vk::DescriptorSetLayout,
    pub samplers: Vec<SamplerBinding>,
    pub images: Vec<ImageBinding>,
    pub buffers: Vec<BufferBinding>,
}

/// set 1：采样器，后面接着图像、SSBO。
fn bindings(samplers: &[SamplerBinding], images: &[ImageBinding], buffers: &[BufferBinding], stages: vk::ShaderStageFlags) -> Vec<vk::DescriptorSetLayoutBinding<'static>> {
    use vk::DescriptorType as T;
    let samplers = samplers.iter().flat_map(|s| [(s.binding, T::SAMPLED_IMAGE), (s.binding + 1, T::SAMPLER)]);
    let images = images.iter().map(|i| (i.binding, T::STORAGE_IMAGE));
    let buffers = buffers.iter().map(|b| (b.binding, T::STORAGE_BUFFER));
    let all = samplers.chain(images).chain(buffers);
    all.map(|(b, t)| vk::DescriptorSetLayoutBinding::default().binding(b).descriptor_type(t).descriptor_count(1).stage_flags(stages)).collect()
}

fn attribute_format(ty: &str) -> vk::Format {
    use vk::Format as F;
    match ty {
        "float" => F::R32_SFLOAT,
        "vec2" => F::R32G32_SFLOAT,
        "vec3" => F::R32G32B32_SFLOAT,
        "int" => F::R32_SINT,
        "uint" => F::R32_UINT,
        "ivec2" => F::R32G32_SINT,
        "ivec3" => F::R32G32B32_SINT,
        "ivec4" => F::R32G32B32A32_SINT,
        "uvec2" => F::R32G32_UINT,
        _ => F::R32G32B32A32_SFLOAT,
    }
}

impl Program {
    pub fn new(dev: &ash::Device, cache: vk::PipelineCache, r: &Recipe) -> R<Program> {
        let m = &r.program.manifest;
        let bindings = bindings(&m.samplers, &m.images, &m.buffers, vk::ShaderStageFlags::ALL_GRAPHICS);
        let mut attributes = Vec::new();
        let mut buffers = Vec::new();
        let vertex = match &r.vertices {
            Vertices::Pull(code) => *code,
            Vertices::Buffer(stride, list) => {
                buffers.push(vk::VertexInputBindingDescription { binding: 0, stride: *stride, input_rate: vk::VertexInputRate::VERTEX });
                buffers.push(vk::VertexInputBindingDescription { binding: 1, stride: 0, input_rate: vk::VertexInputRate::VERTEX });
                for i in &m.inputs {
                    let a = vk::VertexInputAttributeDescription::default().location(i.location);
                    attributes.push(match list.iter().find(|x| x.0 == i.name) {
                        Some((_, format, offset)) => a.binding(0).format(*format).offset(*offset),
                        None => a.binding(1).format(attribute_format(&i.ty)).offset(if i.name == "iris_Color" { 0 } else { 16 }),
                    });
                }
                &r.program.vertex
            }
        };
        let blends: Vec<_> = r
            .targets
            .iter()
            .enumerate()
            .map(|(i, (f, blend))| {
                // 没写的输出是没定义的值，不写进去
                let written = m.outputs.iter().any(|o| o.location == i as u32);
                let a = vk::PipelineColorBlendAttachmentState::default().color_write_mask(if written { vk::ColorComponentFlags::RGBA } else { vk::ColorComponentFlags::empty() });
                match blend {
                    Some(b) if f.kind == SamplerKind::Float => a
                        .blend_enable(true)
                        .src_color_blend_factor(factor(b.src))
                        .dst_color_blend_factor(factor(b.dst))
                        .src_alpha_blend_factor(factor(b.src_alpha))
                        .dst_alpha_blend_factor(factor(b.dst_alpha)),
                    _ => a,
                }
            })
            .collect();
        let formats: Vec<_> = r.targets.iter().map(|t| t.0.vk).collect();
        unsafe {
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let push = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::ALL_GRAPHICS, offset: 0, size: super::PUSH_BYTES }];
            let sets = [r.layouts[0], set_layout, r.layouts[1], r.layouts[2]];
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&push), None)?;
            let vs = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(vertex), None)?;
            let fs = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&r.program.fragment), None)?;
            let gs = r.program.geometry.as_ref().map(|code| dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(code), None)).transpose()?;
            let mut stages = vec![
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(vs).name(c"main"),
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(fs).name(c"main"),
            ];
            stages.extend(gs.map(|gs| vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::GEOMETRY).module(gs).name(c"main")));
            let vi = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&buffers).vertex_attribute_descriptions(&attributes);
            let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
            // 画面第 0 行在最下面，所以正面是顺时针
            let rs = vk::PipelineRasterizationStateCreateInfo::default().polygon_mode(vk::PolygonMode::FILL).cull_mode(r.cull).front_face(vk::FrontFace::CLOCKWISE).line_width(1.0);
            let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let near = if m.depth == DepthMode::Forward { vk::CompareOp::LESS_OR_EQUAL } else { vk::CompareOp::GREATER_OR_EQUAL };
            let ds = vk::PipelineDepthStencilStateCreateInfo::default().depth_test_enable(r.depth.is_some()).depth_write_enable(r.depth == Some(true)).depth_compare_op(near);
            let bs = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blends);
            let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
            let mut rendering = vk::PipelineRenderingCreateInfo::default()
                .color_attachment_formats(&formats)
                .depth_attachment_format(if r.depth.is_some() { crate::terrain::DEPTH_FORMAT } else { vk::Format::UNDEFINED });
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&vi)
                .input_assembly_state(&ia)
                .viewport_state(&vp)
                .rasterization_state(&rs)
                .multisample_state(&ms)
                .depth_stencil_state(&ds)
                .color_blend_state(&bs)
                .dynamic_state(&dy)
                .layout(layout)
                .push_next(&mut rendering);
            let made = dev.create_graphics_pipelines(cache, &[info], None).map_err(|(_, e)| e);
            dev.destroy_shader_module(vs, None);
            dev.destroy_shader_module(fs, None);
            if let Some(gs) = gs {
                dev.destroy_shader_module(gs, None);
            }
            Ok(Program { pipeline: made?[0], layout, set_layout, samplers: m.samplers.clone(), images: m.images.clone(), buffers: m.buffers.clone() })
        }
    }

    /// 计算着色器：set 0、set 1 同上。
    pub fn compute(dev: &ash::Device, cache: vk::PipelineCache, frame: vk::DescriptorSetLayout, c: &TranslatedCompute) -> R<Program> {
        let bindings = bindings(&c.samplers, &c.images, &c.buffers, vk::ShaderStageFlags::COMPUTE);
        unsafe {
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let push = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::COMPUTE, offset: 0, size: super::PUSH_BYTES }];
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[frame, set_layout]).push_constant_ranges(&push), None)?;
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&c.code), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(c"main");
            let made = dev.create_compute_pipelines(cache, &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout)], None).map_err(|(_, e)| e);
            dev.destroy_shader_module(module, None);
            Ok(Program { pipeline: made?[0], layout, set_layout, samplers: c.samplers.clone(), images: c.images.clone(), buffers: c.buffers.clone() })
        }
    }

    pub fn destroy(&self, dev: &ash::Device) {
        unsafe {
            dev.destroy_pipeline(self.pipeline, None);
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 着色器里声明的图像格式就是图像实际的格式；对不上在 Vulkan 里是未定义行为。
    #[test]
    fn image_formats_match_what_shaders_declare() {
        use vk::Format as F;
        let same = [
            (F::R8_UNORM, "r8"), (F::R8G8_UNORM, "rg8"), (F::R8G8B8A8_UNORM, "rgba8"), (F::R8_SNORM, "r8_snorm"), (F::R8G8_SNORM, "rg8_snorm"),
            (F::R8G8B8A8_SNORM, "rgba8_snorm"), (F::R16_UNORM, "r16"), (F::R16G16_UNORM, "rg16"), (F::R16G16B16A16_UNORM, "rgba16"),
            (F::R16_SNORM, "r16_snorm"), (F::R16G16_SNORM, "rg16_snorm"), (F::R16G16B16A16_SNORM, "rgba16_snorm"), (F::R16_SFLOAT, "r16f"),
            (F::R16G16_SFLOAT, "rg16f"), (F::R16G16B16A16_SFLOAT, "rgba16f"), (F::R32_SFLOAT, "r32f"), (F::R32G32_SFLOAT, "rg32f"),
            (F::R32G32B32A32_SFLOAT, "rgba32f"), (F::R8_SINT, "r8i"), (F::R8G8_SINT, "rg8i"), (F::R8G8B8A8_SINT, "rgba8i"), (F::R8_UINT, "r8ui"),
            (F::R8G8_UINT, "rg8ui"), (F::R8G8B8A8_UINT, "rgba8ui"), (F::R16_SINT, "r16i"), (F::R16G16_SINT, "rg16i"), (F::R16G16B16A16_SINT, "rgba16i"),
            (F::R16_UINT, "r16ui"), (F::R16G16_UINT, "rg16ui"), (F::R16G16B16A16_UINT, "rgba16ui"), (F::R32_SINT, "r32i"), (F::R32G32_SINT, "rg32i"),
            (F::R32G32B32A32_SINT, "rgba32i"), (F::R32_UINT, "r32ui"), (F::R32G32_UINT, "rg32ui"), (F::R32G32B32A32_UINT, "rgba32ui"),
            (F::A2B10G10R10_UNORM_PACK32, "rgb10_a2"), (F::A2B10G10R10_UINT_PACK32, "rgb10_a2ui"), (F::B10G11R11_UFLOAT_PACK32, "r11f_g11f_b10f"),
        ];
        let mut seen = 0;
        for name in shaderpack::directives::FORMATS.split_whitespace() {
            let (f, (text, kind)) = (format(name), shaderpack::translate::image_format(name));
            assert_eq!(same.iter().find(|s| s.0 == f.vk).map(|s| s.1), Some(text), "{name}");
            assert_eq!(f.kind, kind, "{name}");
            seen += 1;
        }
        assert!(seen > 40);
    }
}
