//! 动物渲染：模型顶点常驻显存，每帧只写骨头矩阵和每只动物的几个数，一种模型一次实例化绘制。

use crate::context::Gpu;
use crate::entity::Skin;
use crate::mem::{Buffer, Location, immediate};
use ash::vk;
use glam::Mat4;

/// 一帧最多多少只（连外层：项圈、羊毛、影子里的都算）、多少根骨头。
pub const MAX_MOBS: usize = 4096;
pub const MAX_BONES: usize = 32_768;
const VERTEX: u32 = 24;

/// 3×4 矩阵，按行存。
pub type Rows = [[f32; 4]; 3];

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MobInstance {
    pub root: Rows,
    /// 皮肤在图集里的左上角（像素）。
    pub uv: [f32; 2],
    /// 天空光、方块光（0..1）。
    pub light: [f32; 2],
    /// rgb 乘的颜色，w = 变红多少。
    pub tint: [f32; 4],
    /// x 第一根骨头，y 1 = 自己发光。
    pub info: [u32; 4],
}

/// 启动时给一次的模型和皮肤。
pub struct MobModels {
    /// 每个顶点 24 字节：坐标 3×f32（像素）、贴图 2×f32（像素）、法线 3×i8、骨头 u8。四个一面。
    pub vertices: Vec<u8>,
    pub skins: Skin,
}

/// 一次绘制：哪些面、哪几只。
#[derive(Clone, Copy, Debug)]
pub struct MobDraw {
    /// 模型名（`cow`、`sheep_wool`），光影包按它查编号；模组的留空。
    pub name: &'static str,
    pub first_quad: u32,
    pub quads: u32,
    pub first: u32,
    pub count: u32,
}

/// 这一帧要画的动物。
#[derive(Default)]
pub struct MobFrame {
    pub bones: Vec<Rows>,
    pub mobs: Vec<MobInstance>,
    pub draws: Vec<MobDraw>,
    /// 进阴影贴图的。
    pub casters: Vec<MobDraw>,
}

pub struct MobRenderer {
    vertices: Buffer,
    mobs: Buffer,
    bones: Buffer,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: [vk::DescriptorSet; 2],
    layout: vk::PipelineLayout,
    color: vk::Pipeline,
    shadow: vk::Pipeline,
    atlas: [f32; 2],
}

fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

impl MobRenderer {
    pub fn new(gpu: &Gpu, m: &MobModels, gui: vk::ImageView) -> Result<Self, vk::Result> {
        use vk::BufferUsageFlags as U;
        use vk::DescriptorType as T;
        let dev = &gpu.device;
        let vertices = Buffer::new(gpu, m.vertices.len() as u64, U::VERTEX_BUFFER | U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let mobs = Buffer::new(gpu, (MAX_MOBS * std::mem::size_of::<MobInstance>() * 2) as u64, U::STORAGE_BUFFER, Location::Upload)?;
        let bones = Buffer::new(gpu, (MAX_BONES * 48 * 2) as u64, U::STORAGE_BUFFER, Location::Upload)?;
        let staging = Buffer::new(gpu, (m.vertices.len() + m.skins.pixels.len()) as u64, U::TRANSFER_SRC, Location::Upload)?;
        staging.write(0, &m.vertices);
        staging.write(m.vertices.len() as u64, &m.skins.pixels);
        let format = vk::Format::R8G8B8A8_SRGB;
        let extent = vk::Extent3D { width: m.skins.width, height: m.skins.height, depth: 1 };
        unsafe {
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(extent)
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC),
                None,
            )?;
            let req = dev.get_image_memory_requirements(image);
            let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
            let ty = (0..props.memory_type_count)
                .find(|&i| req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            dev.bind_image_memory(image, memory, 0)?;
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
            immediate(gpu, |cmd| {
                let turn = |from, to, access| {
                    let b = [vk::ImageMemoryBarrier2::default()
                        .old_layout(from)
                        .new_layout(to)
                        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                        .dst_access_mask(access)
                        .image(image)
                        .subresource_range(range)];
                    dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
                };
                turn(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::AccessFlags2::TRANSFER_WRITE);
                let at = m.vertices.len() as u64;
                dev.cmd_copy_buffer_to_image(
                    cmd,
                    staging.handle,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::BufferImageCopy::default()
                        .buffer_offset(at)
                        .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                        .image_extent(extent)],
                );
                turn(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::AccessFlags2::SHADER_SAMPLED_READ);
                dev.cmd_copy_buffer(cmd, staging.handle, vertices.handle, &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size: at }]);
            })?;
            staging.destroy(gpu);
            let view = dev.create_image_view(&vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_2D).format(format).subresource_range(range), None)?;
            let sampler = dev.create_sampler(&vk::SamplerCreateInfo::default().mag_filter(vk::Filter::NEAREST).min_filter(vk::Filter::NEAREST), None)?;

            let b = |binding: u32, ty: T| vk::DescriptorSetLayoutBinding::default().binding(binding).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL);
            let bindings = [b(0, T::STORAGE_BUFFER), b(1, T::STORAGE_BUFFER), b(2, T::SAMPLED_IMAGE), b(3, T::SAMPLER), b(4, T::SAMPLED_IMAGE)];
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(2).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: T::STORAGE_BUFFER, descriptor_count: 4 },
                    vk::DescriptorPoolSize { ty: T::SAMPLED_IMAGE, descriptor_count: 4 },
                    vk::DescriptorPoolSize { ty: T::SAMPLER, descriptor_count: 2 },
                ]),
                None,
            )?;
            let s = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout, set_layout]))?;
            let sets = [s[0], s[1]];
            for (i, &set) in sets.iter().enumerate() {
                let part = |b: &Buffer, size: usize| [vk::DescriptorBufferInfo { buffer: b.handle, offset: (i * size) as u64, range: size as u64 }];
                let (mi, bi) = (part(&mobs, MAX_MOBS * std::mem::size_of::<MobInstance>()), part(&bones, MAX_BONES * 48));
                let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
                let gi = [vk::DescriptorImageInfo { image_view: gui, image_layout: vk::ImageLayout::GENERAL, ..ii[0] }];
                let si = [vk::DescriptorImageInfo { sampler, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                let w = |binding: u32, ty: T| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(ty);
                dev.update_descriptor_sets(
                    &[w(0, T::STORAGE_BUFFER).buffer_info(&mi), w(1, T::STORAGE_BUFFER).buffer_info(&bi), w(2, T::SAMPLED_IMAGE).image_info(&ii), w(3, T::SAMPLER).image_info(&si), w(4, T::SAMPLED_IMAGE).image_info(&gi)],
                    &[],
                );
            }
            let push = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::VERTEX, offset: 0, size: 80 }];
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]).push_constant_ranges(&push), None)?;
            let color = pipeline(dev, layout, false)?;
            let shadow = pipeline(dev, layout, true)?;
            let atlas = [1.0 / extent.width as f32, 1.0 / extent.height as f32];
            Ok(Self { vertices, mobs, bones, image, memory, view, sampler, set_layout, pool, sets, layout, color, shadow, atlas })
        }
    }

    /// 光影包自己展开用：顶点、实例和骨头的缓冲（后两个带一帧占多少字节）。
    pub fn parts(&self) -> (&Buffer, (&Buffer, u64), (&Buffer, u64)) {
        (&self.vertices, (&self.mobs, (MAX_MOBS * std::mem::size_of::<MobInstance>()) as u64), (&self.bones, (MAX_BONES * 48) as u64))
    }

    /// 皮肤图集和它的边长倒数。
    pub fn skins(&self) -> (vk::Image, [f32; 2]) {
        (self.image, self.atlas)
    }

    /// 写这一帧的骨头和动物。
    pub fn prepare(&self, frame: usize, f: &MobFrame) {
        let (b, m) = (bytes(&f.bones), bytes(&f.mobs));
        debug_assert!(f.bones.len() <= MAX_BONES && f.mobs.len() <= MAX_MOBS);
        self.bones.write((frame * MAX_BONES * 48) as u64, &b[..b.len().min(MAX_BONES * 48)]);
        self.mobs.write((frame * MAX_MOBS * std::mem::size_of::<MobInstance>()) as u64, &m[..m.len().min(MAX_MOBS * std::mem::size_of::<MobInstance>())]);
    }

    /// 在已经开始的渲染里画。
    pub fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, mat: &Mat4, index: vk::Buffer, list: &[MobDraw], shadow: bool) {
        if list.is_empty() {
            return;
        }
        let mut push = [0f32; 20];
        push[..16].copy_from_slice(&mat.to_cols_array());
        push[16..18].copy_from_slice(&self.atlas);
        push[18] = crate::gui::glint_ticks();
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, if shadow { self.shadow } else { self.color });
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.sets[frame]], &[]);
            dev.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::VERTEX, 0, bytes(&push));
            dev.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.handle], &[0]);
            dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
            for d in list {
                dev.cmd_draw_indexed(cmd, d.quads * 6, d.count, d.first_quad * 6, 0, d.first);
            }
        }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            let dev = &gpu.device;
            dev.destroy_pipeline(self.color, None);
            dev.destroy_pipeline(self.shadow, None);
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
            dev.destroy_sampler(self.sampler, None);
            dev.destroy_image_view(self.view, None);
            dev.destroy_image(self.image, None);
            dev.free_memory(self.memory, None);
        }
        for b in [&self.vertices, &self.mobs, &self.bones] {
            b.destroy(gpu);
        }
    }
}

pub(crate) unsafe fn pipeline(dev: &ash::Device, layout: vk::PipelineLayout, shadow: bool) -> Result<vk::Pipeline, vk::Result> {
    let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/mobs.spv"))[..])).expect("SPIR-V");
    unsafe {
        let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
        let stages = [
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(if shadow { c"vs_shadow" } else { c"vs_main" }),
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(c"fs_main"),
        ];
        let vb = [vk::VertexInputBindingDescription { binding: 0, stride: VERTEX, input_rate: vk::VertexInputRate::VERTEX }];
        let a = |location: u32, format: vk::Format, offset: u32| vk::VertexInputAttributeDescription { location, binding: 0, format, offset };
        let va = [a(0, vk::Format::R32G32B32_SFLOAT, 0), a(1, vk::Format::R32G32_SFLOAT, 12), a(2, vk::Format::R8G8B8A8_SNORM, 20), a(3, vk::Format::R8G8B8A8_UINT, 20)];
        let vi = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&vb).vertex_attribute_descriptions(&va);
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .line_width(1.0)
            .depth_bias_enable(shadow)
            .depth_bias_constant_factor(1.0)
            .depth_bias_slope_factor(1.5);
        let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let ds = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(if shadow { vk::CompareOp::LESS } else { vk::CompareOp::GREATER_OR_EQUAL });
        let ba = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA); 3];
        let formats = [crate::terrain::ALBEDO_FORMAT, crate::terrain::NORMAL_FORMAT, crate::terrain::LIGHT_FORMAT];
        let n = if shadow { 0 } else { 3 };
        let bs = vk::PipelineColorBlendStateCreateInfo::default().attachments(&ba[..n]);
        let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats[..n]).depth_attachment_format(crate::terrain::DEPTH_FORMAT);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(if shadow { &stages[..1] } else { &stages })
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
        let p = dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0];
        dev.destroy_shader_module(module, None);
        Ok(p)
    }
}
