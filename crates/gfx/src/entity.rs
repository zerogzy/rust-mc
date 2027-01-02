//! 实体渲染（现在只有玩家模型）。顶点由 CPU 每帧算好（相对相机的坐标），一次绘制。

use crate::context::Gpu;
use crate::mem::{Buffer, Location, immediate};
use ash::vk;
use glam::{Mat4, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EntityVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub normal: [f32; 3],
    /// 乘到贴图上的颜色（sRGB 数值）。
    pub color: [f32; 4],
    /// 天空光、方块光（等级 / 15）。
    pub light: [f32; 2],
    /// x 贴图（0 皮肤，1 方块贴图数组，2 大图数组，3 界面图集），y 数组层，z 类别（1 实体光照，2 粒子不做明暗，3 方块明暗，6 世界里会动的字：不做明暗，时间抗锯齿不留历史），w 1 = 第一人称手。
    pub info: [u32; 4],
}

impl EntityVertex {
    /// 皮肤上的实体顶点（满光、白色）。
    pub fn skin(pos: [f32; 3], uv: [f32; 2], normal: [f32; 3]) -> Self {
        Self { pos, uv, normal, color: [1.0; 4], light: [1.0, 0.0], info: [0, 0, 1, 0] }
    }
}

/// 皮肤大图的边长：所有玩家的皮肤、披风、鞘翅贴图挤在一张里，谁放在哪由 client 定。
pub const SKIN_SHEET: u32 = 1024;
/// 一帧最多往大图里传多少，多的下一帧接着。
const UPLOAD_BYTES: u64 = 1 << 20;

/// 贴图（RGBA8 sRGB）。
pub struct Skin {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// 皮肤大图里的一块，`at` 是左上角。
pub struct SkinPatch {
    pub at: [u32; 2],
    pub image: Skin,
}

const MAX_VERTICES: u64 = 262_144;
const VERTEX_BYTES: u64 = std::mem::size_of::<EntityVertex>() as u64;
const UNIFORM_STRIDE: u64 = 256;

pub struct EntityRenderer {
    vertices: Buffer,
    uniforms: Buffer,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    sampler: vk::Sampler,
    /// 等着传进大图的，和两帧各自的上传缓冲。
    waiting: Vec<SkinPatch>,
    staging: Buffer,
    /// 大图改过几次，抄了一份去用的（光影包）靠它知道要重抄。
    version: u64,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: [vk::DescriptorSet; 2],
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    glass: vk::Pipeline,
}

impl EntityRenderer {
    pub fn new(gpu: &Gpu, depth_format: vk::Format, (blocks, big): ([vk::ImageView; crate::textures::MAX_PARTS], vk::ImageView), atlas: vk::ImageView) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        let vertices = Buffer::new(gpu, MAX_VERTICES * VERTEX_BYTES * 2, vk::BufferUsageFlags::VERTEX_BUFFER, Location::Upload)?;
        let uniforms = Buffer::new(gpu, UNIFORM_STRIDE * 2, vk::BufferUsageFlags::UNIFORM_BUFFER, Location::Upload)?;

        // 皮肤大图：先是全透明的，内容由 put_skin 送来。
        let staging = Buffer::new(gpu, UPLOAD_BYTES * 2, vk::BufferUsageFlags::TRANSFER_SRC, Location::Upload)?;
        let format = vk::Format::R8G8B8A8_SRGB;
        unsafe {
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: SKIN_SHEET, height: SKIN_SHEET, depth: 1 })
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
                let b = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_stage_mask(vk::PipelineStageFlags2::CLEAR)
                    .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .image(image)
                    .subresource_range(range)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
                dev.cmd_clear_color_image(cmd, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &vk::ClearColorValue { float32: [0.0; 4] }, &[range]);
                let b = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_stage_mask(vk::PipelineStageFlags2::CLEAR)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                    .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                    .image(image)
                    .subresource_range(range)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            })?;
            let view = dev.create_image_view(
                &vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_2D).format(format).subresource_range(range),
                None,
            )?;
            let sampler = dev.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::NEAREST)
                    .min_filter(vk::Filter::NEAREST)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )?;

            let b = |binding: u32, ty: vk::DescriptorType| {
                vk::DescriptorSetLayoutBinding::default().binding(binding).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL)
            };
            let bindings =
                [b(0, vk::DescriptorType::UNIFORM_BUFFER), b(1, vk::DescriptorType::SAMPLED_IMAGE), b(2, vk::DescriptorType::SAMPLER), b(3, vk::DescriptorType::SAMPLED_IMAGE), b(4, vk::DescriptorType::SAMPLED_IMAGE), b(5, vk::DescriptorType::SAMPLED_IMAGE), b(6, vk::DescriptorType::SAMPLED_IMAGE), b(7, vk::DescriptorType::SAMPLED_IMAGE), b(8, vk::DescriptorType::SAMPLED_IMAGE), b(9, vk::DescriptorType::SAMPLED_IMAGE)];
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(2).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: 2 },
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: 16 },
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLER, descriptor_count: 2 },
                ]),
                None,
            )?;
            let s = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout, set_layout]))?;
            let sets = [s[0], s[1]];
            for (i, &set) in sets.iter().enumerate() {
                let ub = [vk::DescriptorBufferInfo { buffer: uniforms.handle, offset: i as u64 * UNIFORM_STRIDE, range: UNIFORM_STRIDE }];
                let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
                let si = [vk::DescriptorImageInfo { sampler, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                let bg = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: big, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
                let [bi, b2, b3, b4] = blocks.map(|v| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: v, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }]);
                let gi = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: atlas, image_layout: vk::ImageLayout::GENERAL }];
                let w = |binding: u32, ty: vk::DescriptorType| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(ty);
                dev.update_descriptor_sets(
                    &[
                        w(0, vk::DescriptorType::UNIFORM_BUFFER).buffer_info(&ub),
                        w(1, vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii),
                        w(2, vk::DescriptorType::SAMPLER).image_info(&si),
                        w(3, vk::DescriptorType::SAMPLED_IMAGE).image_info(&bi),
                        w(4, vk::DescriptorType::SAMPLED_IMAGE).image_info(&bg),
                        w(6, vk::DescriptorType::SAMPLED_IMAGE).image_info(&gi),
                        w(7, vk::DescriptorType::SAMPLED_IMAGE).image_info(&b2),
                        w(8, vk::DescriptorType::SAMPLED_IMAGE).image_info(&b3),
                        w(9, vk::DescriptorType::SAMPLED_IMAGE).image_info(&b4),
                    ],
                    &[],
                );
            }
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;
            let pipeline = create_pipeline(dev, layout, depth_format, false)?;
            let glass = create_pipeline(dev, layout, depth_format, true)?;
            Ok(Self { vertices, uniforms, image, memory, view, sampler, waiting: Vec::new(), staging, version: 0, set_layout, pool, sets, layout, pipeline, glass })
        }
    }

    /// 皮肤大图，和它改过几次。
    pub fn skin(&self) -> (vk::Image, vk::Extent2D, u64) {
        (self.image, vk::Extent2D { width: SKIN_SHEET, height: SKIN_SHEET }, self.version)
    }

    /// 往皮肤大图里放一块，下一次 [`Self::upload_skins`] 时传。
    pub fn put_skin(&mut self, p: SkinPatch) {
        let s = &p.image;
        let fits = p.at[0] + s.width <= SKIN_SHEET && p.at[1] + s.height <= SKIN_SHEET;
        let bytes = s.width as u64 * s.height as u64 * 4;
        assert!(fits && bytes == s.pixels.len() as u64 && bytes <= UPLOAD_BYTES, "皮肤 {}×{} 放不进大图", s.width, s.height);
        self.waiting.push(p);
    }

    /// 把等着的皮肤传进大图。要在这一帧开始画之前。
    pub fn upload_skins(&mut self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize) {
        if self.waiting.is_empty() {
            return;
        }
        let (mut used, mut n, mut copies) = (0, 0, Vec::new());
        let base = frame as u64 * UPLOAD_BYTES;
        for SkinPatch { at, image: s } in &self.waiting {
            let bytes = s.pixels.len() as u64;
            if used + bytes > UPLOAD_BYTES {
                break;
            }
            self.staging.write(base + used, &s.pixels);
            copies.push(
                vk::BufferImageCopy::default()
                    .buffer_offset(base + used)
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                    .image_offset(vk::Offset3D { x: at[0] as i32, y: at[1] as i32, z: 0 })
                    .image_extent(vk::Extent3D { width: s.width, height: s.height, depth: 1 }),
            );
            (used, n) = (used + bytes, n + 1);
        }
        self.waiting.drain(..n);
        self.version += 1;
        let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
        let read = (vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::PipelineStageFlags2::ALL_COMMANDS, vk::AccessFlags2::SHADER_SAMPLED_READ);
        let write = (vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::PipelineStageFlags2::COPY, vk::AccessFlags2::TRANSFER_WRITE);
        let to = |a: (vk::ImageLayout, vk::PipelineStageFlags2, vk::AccessFlags2), b: (vk::ImageLayout, vk::PipelineStageFlags2, vk::AccessFlags2)| {
            let one = [vk::ImageMemoryBarrier2::default()
                .old_layout(a.0)
                .src_stage_mask(a.1)
                .src_access_mask(a.2)
                .new_layout(b.0)
                .dst_stage_mask(b.1)
                .dst_access_mask(b.2)
                .image(self.image)
                .subresource_range(range)];
            unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&one)) };
        };
        to(read, write);
        unsafe { dev.cmd_copy_buffer_to_image(cmd, self.staging.handle, self.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &copies) };
        to(write, read);
    }

    /// 方块贴图换了（换资源包）。
    pub fn set_blocks(&self, dev: &ash::Device, (blocks, big): ([vk::ImageView; crate::textures::MAX_PARTS], vk::ImageView)) {
        let im = |view: vk::ImageView| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
        let ([b1, b2, b3, b4], bg) = (blocks.map(im), im(big));
        for set in self.sets {
            let w = |binding: u32| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE);
            unsafe { dev.update_descriptor_sets(&[w(3).image_info(&b1), w(4).image_info(&bg), w(7).image_info(&b2), w(8).image_info(&b3), w(9).image_info(&b4)], &[]) };
        }
    }

    /// 不透明物体的深度图换了（窗口尺寸变化）。
    pub fn set_depth(&self, dev: &ash::Device, depth: vk::ImageView) {
        let info = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: depth, image_layout: vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL }];
        for set in self.sets {
            unsafe {
                dev.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(5).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&info)],
                    &[],
                );
            }
        }
    }

    /// 写这一帧的顶点（不透明的在前，半透明的在后）和参数。返回 (不透明顶点数, 半透明顶点数)。
    pub fn prepare(&self, frame: usize, view_proj: Mat4, hand_proj: Mat4, jitter: [f32; 2], verts: &[EntityVertex], glass: &[EntityVertex]) -> (u32, u32) {
        let g = (glass.len() as u64).min(MAX_VERTICES / 4) / 3 * 3;
        let n = (verts.len() as u64).min(MAX_VERTICES - g) / 3 * 3;
        let bytes = |v: &[EntityVertex], n: u64| unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), (n * VERTEX_BYTES) as usize) };
        let base = frame as u64 * MAX_VERTICES * VERTEX_BYTES;
        self.vertices.write(base, bytes(verts, n));
        self.vertices.write(base + n * VERTEX_BYTES, bytes(glass, g));

        // 原版 Lighting 的两盏方向光（世界空间）。
        let l0 = Vec3::new(0.2, 1.0, -0.7).normalize();
        let l1 = Vec3::new(-0.2, 1.0, 0.7).normalize();
        let mut u = [0f32; 44];
        u[40] = crate::gui::glint_ticks();
        u[..16].copy_from_slice(&view_proj.to_cols_array());
        u[16..32].copy_from_slice(&hand_proj.to_cols_array());
        u[32..35].copy_from_slice(&l0.to_array());
        u[36..39].copy_from_slice(&l1.to_array());
        (u[35], u[39]) = (jitter[0], jitter[1]);
        let ub: &[u8] = unsafe { std::slice::from_raw_parts(u.as_ptr().cast(), std::mem::size_of_val(&u)) };
        self.uniforms.write(frame as u64 * UNIFORM_STRIDE, ub);
        (n as u32, g as u32)
    }

    fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, pipeline: vk::Pipeline, first: u32, count: u32) {
        let base = frame as u64 * MAX_VERTICES * VERTEX_BYTES;
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.sets[frame]], &[]);
            dev.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.handle], &[base]);
            dev.cmd_draw(cmd, count, 1, first, 0);
        }
    }

    /// 在已经开始的半透明渲染里画半透明的顶点。
    pub fn record_glass(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, first: u32, count: u32) {
        self.draw(dev, cmd, frame, self.glass, first, count);
    }

    /// 在已经开始的渲染里画不透明的顶点。
    pub fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, count: u32) {
        self.draw(dev, cmd, frame, self.pipeline, 0, count);
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            let dev = &gpu.device;
            dev.destroy_pipeline(self.pipeline, None);
            dev.destroy_pipeline(self.glass, None);
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
            dev.destroy_sampler(self.sampler, None);
            dev.destroy_image_view(self.view, None);
            dev.destroy_image(self.image, None);
            dev.free_memory(self.memory, None);
        }
        self.vertices.destroy(gpu);
        self.uniforms.destroy(gpu);
        self.staging.destroy(gpu);
    }
}

/// 不透明实体的渲染：颜色和深度都接着地形画完的结果。
pub fn pass(dev: &ash::Device, cmd: vk::CommandBuffer, color: (vk::ImageView, vk::ImageView, vk::ImageView), depth: vk::ImageView, extent: vk::Extent2D, draw: impl FnOnce()) {
    let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
    let att = |v: vk::ImageView| {
        vk::RenderingAttachmentInfo::default()
            .image_view(v)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)
    };
    let c = [att(color.0), att(color.1), att(color.2)];
    let d = vk::RenderingAttachmentInfo::default()
        .image_view(depth)
        .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
        .load_op(vk::AttachmentLoadOp::LOAD)
        .store_op(vk::AttachmentStoreOp::STORE);
    unsafe {
        dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c).depth_attachment(&d));
        dev.cmd_set_viewport(cmd, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 }]);
        dev.cmd_set_scissor(cmd, 0, &[area]);
        draw();
        dev.cmd_end_rendering(cmd);
    }
}

unsafe fn create_pipeline(dev: &ash::Device, layout: vk::PipelineLayout, depth: vk::Format, glass: bool) -> Result<vk::Pipeline, vk::Result> {
    let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/entity.spv"))[..])).expect("SPIR-V");
    unsafe {
        let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
        let stages = [
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(if glass { c"fs_glass" } else { c"fs_main" }),
        ];
        let bindings = [vk::VertexInputBindingDescription { binding: 0, stride: VERTEX_BYTES as u32, input_rate: vk::VertexInputRate::VERTEX }];
        let attrs = [
            vk::VertexInputAttributeDescription { location: 0, binding: 0, format: vk::Format::R32G32B32_SFLOAT, offset: 0 },
            vk::VertexInputAttributeDescription { location: 1, binding: 0, format: vk::Format::R32G32_SFLOAT, offset: 12 },
            vk::VertexInputAttributeDescription { location: 2, binding: 0, format: vk::Format::R32G32B32_SFLOAT, offset: 20 },
            vk::VertexInputAttributeDescription { location: 3, binding: 0, format: vk::Format::R32G32B32A32_SFLOAT, offset: 32 },
            vk::VertexInputAttributeDescription { location: 4, binding: 0, format: vk::Format::R32G32_SFLOAT, offset: 48 },
            vk::VertexInputAttributeDescription { location: 5, binding: 0, format: vk::Format::R32G32B32A32_UINT, offset: 56 },
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&bindings).vertex_attribute_descriptions(&attrs);
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth_state = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
        let blend_att = if glass { crate::glass::blend() } else { [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA); 3] };
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_att);
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let formats = [if glass { crate::glass::COLOR_FORMAT } else { crate::terrain::ALBEDO_FORMAT }, crate::terrain::NORMAL_FORMAT, crate::terrain::LIGHT_FORMAT];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats).depth_attachment_format(depth);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .depth_stencil_state(&depth_state)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(layout)
            .push_next(&mut rendering);
        let p = dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0];
        dev.destroy_shader_module(module, None);
        Ok(p)
    }
}
