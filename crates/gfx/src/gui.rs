//! 界面层：一张 2048² 的图集（RGBA8，存原版贴图的 sRGB 数值）+ 每帧一批屏幕像素坐标的四边形。
//! 图集怎么排、画什么由客户端决定（client/src/gui），这里只负责上传和画。
//! 画进和屏幕一样大的 RGBA8_UNORM 图（预乘 alpha），blit 时叠到画面上。

use crate::context::Gpu;
use crate::mem::{Buffer, Image, Location, immediate};
use ash::vk;

pub const ATLAS: [u32; 2] = [4096, 2048];

/// 26.3 TextureTransform.setupGlintTexturing 默认速度 0.5，每毫秒前进 4，先按两个周期的最小公倍数取余。
pub fn glint_ticks() -> f32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    ((START.get_or_init(std::time::Instant::now).elapsed().as_millis() * 4) % 330_000) as f32
}
pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
const VERT_BYTES: u64 = 4 * 1024 * 1024;
/// 图集一帧最多传多少，超过的那几张不传。
pub const GUI_UPLOAD_BYTES: u64 = 8 * 1024 * 1024;
/// 地图图块：边长（像素）、最多同时留在显存里几块（80 MB，开了地图或小地图才分配）、一帧最多上传几块。
pub const MAP_TILE: u32 = 256;
pub const MAP_LAYERS: u32 = 320;
pub const MAP_UPLOADS: usize = 12;
const MAP_BYTES: u64 = (MAP_TILE * MAP_TILE * 4) as u64;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GuiVertex {
    /// 屏幕像素（左上角为原点）。
    pub pos: [f32; 2],
    /// 图集纹素坐标。
    pub uv: [f32; 2],
    /// 乘到贴图上的颜色（sRGB 数值，0..1）。
    pub color: [f32; 4],
    /// 0 = 图集；n = 第 n−1 块地图图块（uv 也是纹素）；−1 = 图集，画的时候只加亮。
    pub layer: f32,
}

/// 往图集里写一块（RGBA8）。
pub struct AtlasUpload {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct GuiDraw {
    /// 三角形列表（每个四边形 6 个顶点）。
    pub verts: Vec<GuiVertex>,
    pub uploads: Vec<AtlasUpload>,
    /// 这一帧新到的地图图块：(第几层, RGBA8)。
    pub map: Vec<(u32, Vec<u8>)>,
    /// 菜单打开时：前这么多个顶点画在菜单背景里（和画面一起模糊），其余画在上面。
    pub behind: u32,
    /// 菜单背景（全景图 / 模糊）；None = 直接叠在画面上。
    pub backdrop: Option<crate::backdrop::Backdrop>,
}

pub struct GuiRenderer {
    atlas: Image,
    map: Image,
    map_staging: Option<Buffer>,
    target: Option<Image>,
    verts: Buffer,
    staging: Buffer,
    uniforms: Buffer,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: [vk::DescriptorSet; 2],
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl GuiRenderer {
    pub fn atlas_view(&self) -> vk::ImageView {
        self.atlas.view
    }

    pub fn new(gpu: &Gpu) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        use vk::ImageUsageFlags as U;
        let atlas = Image::new(gpu, vk::Extent2D { width: ATLAS[0], height: ATLAS[1] }, FORMAT, U::SAMPLED | U::TRANSFER_DST, vk::ImageAspectFlags::COLOR, 1)?;
        immediate(gpu, |cmd| unsafe {
            let range = crate::swapchain::color_range();
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ)
                .image(atlas.handle)
                .subresource_range(range)];
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            dev.cmd_clear_color_image(cmd, atlas.handle, vk::ImageLayout::GENERAL, &vk::ClearColorValue { float32: [0.0; 4] }, &[range]);
        })?;
        let map = map_image(gpu, 1, 1)?;
        let verts = Buffer::new(gpu, VERT_BYTES * 2, vk::BufferUsageFlags::VERTEX_BUFFER, Location::Upload)?;
        let staging = Buffer::new(gpu, GUI_UPLOAD_BYTES * 2, vk::BufferUsageFlags::TRANSFER_SRC, Location::Upload)?;
        let uniforms = Buffer::new(gpu, 512, vk::BufferUsageFlags::UNIFORM_BUFFER, Location::Upload)?;
        unsafe {
            let bindings = [
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(2)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            ];
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let sizes = [
                vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: 2 },
                vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: 4 },
            ];
            let pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(2).pool_sizes(&sizes), None)?;
            let s = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout; 2]))?;
            for (i, &set) in s.iter().enumerate() {
                let ub = [vk::DescriptorBufferInfo { buffer: uniforms.handle, offset: i as u64 * 256, range: 16 }];
                let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: atlas.view, image_layout: vk::ImageLayout::GENERAL }];
                dev.update_descriptor_sets(
                    &[
                        vk::WriteDescriptorSet::default().dst_set(set).dst_binding(0).descriptor_type(vk::DescriptorType::UNIFORM_BUFFER).buffer_info(&ub),
                        vk::WriteDescriptorSet::default().dst_set(set).dst_binding(1).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii),
                    ],
                    &[],
                );
                bind_map(dev, set, &map);
            }
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/gui.spv"))[..])).expect("SPIR-V");
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stages = [
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(c"vs_main"),
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(c"fs_main"),
            ];
            let vb = [vk::VertexInputBindingDescription { binding: 0, stride: std::mem::size_of::<GuiVertex>() as u32, input_rate: vk::VertexInputRate::VERTEX }];
            let va = [
                vk::VertexInputAttributeDescription { location: 0, binding: 0, format: vk::Format::R32G32_SFLOAT, offset: 0 },
                vk::VertexInputAttributeDescription { location: 1, binding: 0, format: vk::Format::R32G32_SFLOAT, offset: 8 },
                vk::VertexInputAttributeDescription { location: 2, binding: 0, format: vk::Format::R32G32B32A32_SFLOAT, offset: 16 },
                vk::VertexInputAttributeDescription { location: 3, binding: 0, format: vk::Format::R32_SFLOAT, offset: 32 },
            ];
            let vi = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&vb).vertex_attribute_descriptions(&va);
            let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
            let rs = vk::PipelineRasterizationStateCreateInfo::default().polygon_mode(vk::PolygonMode::FILL).cull_mode(vk::CullModeFlags::NONE).line_width(1.0);
            let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
            // 预乘 alpha 的“盖上去”。
            let ba = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let bs = vk::PipelineColorBlendStateCreateInfo::default().attachments(&ba);
            let ds = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
            let formats = [FORMAT];
            let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&vi)
                .input_assembly_state(&ia)
                .viewport_state(&vp)
                .rasterization_state(&rs)
                .multisample_state(&ms)
                .color_blend_state(&bs)
                .dynamic_state(&ds)
                .layout(layout)
                .push_next(&mut rendering);
            let pipeline = dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0];
            dev.destroy_shader_module(module, None);
            Ok(Self { atlas, map, map_staging: None, target: None, verts, staging, uniforms, set_layout, pool, sets: [s[0], s[1]], layout, pipeline })
        }
    }

    /// 第一次要画地图时才分配图块的显存。调用前 GPU 必须空闲。
    pub fn enable_map(&mut self, gpu: &Gpu) -> Result<(), vk::Result> {
        if self.map_staging.is_some() {
            return Ok(());
        }
        let image = map_image(gpu, MAP_TILE, MAP_LAYERS)?;
        std::mem::replace(&mut self.map, image).destroy(gpu);
        self.sets.iter().for_each(|&s| bind_map(&gpu.device, s, &self.map));
        self.map_staging = Some(Buffer::new(gpu, MAP_BYTES * MAP_UPLOADS as u64 * 2, vk::BufferUsageFlags::TRANSFER_SRC, Location::Upload)?);
        Ok(())
    }

    pub fn map_enabled(&self) -> bool {
        self.map_staging.is_some()
    }

    /// 屏幕尺寸变了：重建界面层。返回新的视图（给 blit 绑定）。
    pub fn resize(&mut self, gpu: &Gpu, extent: vk::Extent2D) -> Result<vk::ImageView, vk::Result> {
        if let Some(t) = self.target.take() {
            t.destroy(gpu);
        }
        use vk::ImageUsageFlags as U;
        let t = Image::new(gpu, extent, FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, vk::ImageAspectFlags::COLOR, 1)?;
        let view = t.view;
        // 先变成可读的（第一帧之前 blit 也可能读它）。
        immediate(gpu, |cmd| unsafe {
            let range = crate::swapchain::color_range();
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .image(t.handle)
                .subresource_range(range)];
            gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
        })?;
        self.target = Some(t);
        Ok(view)
    }

    /// 录制：图集上传，写好这一帧的顶点。
    pub fn prepare(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, extent: vk::Extent2D, draw: &GuiDraw) {
        unsafe {
            // 图集上传。
            let base = frame as u64 * GUI_UPLOAD_BYTES;
            let mut cursor = 0u64;
            let mut copies = Vec::new();
            for u in &draw.uploads {
                let n = u.rgba.len() as u64;
                if n == 0 || cursor + n > GUI_UPLOAD_BYTES || u.x + u.w > ATLAS[0] || u.y + u.h > ATLAS[1] {
                    continue;
                }
                self.staging.write(base + cursor, &u.rgba);
                copies.push(
                    vk::BufferImageCopy::default()
                        .buffer_offset(base + cursor)
                        .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                        .image_offset(vk::Offset3D { x: u.x as i32, y: u.y as i32, z: 0 })
                        .image_extent(vk::Extent3D { width: u.w, height: u.h, depth: 1 }),
                );
                cursor += n.div_ceil(16) * 16;
            }
            let mut tiles = Vec::new();
            if let Some(st) = &self.map_staging {
                let base = frame as u64 * MAP_BYTES * MAP_UPLOADS as u64;
                for (i, (layer, px)) in draw.map.iter().take(MAP_UPLOADS).enumerate().filter(|(_, t)| t.1.len() as u64 == MAP_BYTES && t.0 < MAP_LAYERS) {
                    let at = base + i as u64 * MAP_BYTES;
                    st.write(at, px);
                    tiles.push(
                        vk::BufferImageCopy::default()
                            .buffer_offset(at)
                            .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).base_array_layer(*layer).layer_count(1))
                            .image_extent(vk::Extent3D { width: MAP_TILE, height: MAP_TILE, depth: 1 }),
                    );
                }
            }
            if !copies.is_empty() || !tiles.is_empty() {
                let b = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                    .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                    .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
                if !copies.is_empty() {
                    dev.cmd_copy_buffer_to_image(cmd, self.staging.handle, self.atlas.handle, vk::ImageLayout::GENERAL, &copies);
                }
                if let (Some(st), false) = (&self.map_staging, tiles.is_empty()) {
                    dev.cmd_copy_buffer_to_image(cmd, st.handle, self.map.handle, vk::ImageLayout::GENERAL, &tiles);
                }
                let b = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                    .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
            }

            let n = (draw.verts.len() as u64 * std::mem::size_of::<GuiVertex>() as u64).min(VERT_BYTES);
            if n > 0 {
                let bytes = std::slice::from_raw_parts(draw.verts.as_ptr().cast::<u8>(), n as usize);
                self.verts.write(frame as u64 * VERT_BYTES, bytes);
            }
            let u = [extent.width as f32, extent.height as f32, glint_ticks(), 0.0];
            let ub: &[u8] = std::slice::from_raw_parts(u.as_ptr().cast(), 16);
            self.uniforms.write(frame as u64 * 256, ub);
        }
    }

    /// 在已经开始的渲染（格式 FORMAT）里画第 first 个顶点起的 count 个。
    pub fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, extent: vk::Extent2D, first: u32, count: u32) {
        let max = (VERT_BYTES / std::mem::size_of::<GuiVertex>() as u64) as u32;
        let count = count.min(max.saturating_sub(first)) / 6 * 6;
        if count == 0 {
            return;
        }
        unsafe {
            dev.cmd_set_viewport(cmd, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 }]);
            dev.cmd_set_scissor(cmd, 0, &[vk::Rect2D { offset: vk::Offset2D::default(), extent }]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.sets[frame]], &[]);
            dev.cmd_bind_vertex_buffers(cmd, 0, &[self.verts.handle], &[frame as u64 * VERT_BYTES]);
            dev.cmd_draw(cmd, count, 1, first, 0);
        }
    }

    /// 录制：清空界面层 → 画四边形 → 变成给 blit 读的布局。
    pub fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, extent: vk::Extent2D, first: u32, count: u32) {
        let Some(t) = &self.target else { return };
        let range = crate::swapchain::color_range();
        unsafe {
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .src_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .src_access_mask(vk::AccessFlags2::NONE)
                .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .image(t.handle)
                .subresource_range(range)];
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
            let c = [vk::RenderingAttachmentInfo::default()
                .image_view(t.view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: [0.0; 4] } })
                .store_op(vk::AttachmentStoreOp::STORE)];
            dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c));
            self.draw(dev, cmd, frame, extent, first, count);
            dev.cmd_end_rendering(cmd);
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .image(t.handle)
                .subresource_range(range)];
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
        }
    }

    pub fn destroy(&mut self, gpu: &Gpu) {
        unsafe {
            let dev = &gpu.device;
            dev.destroy_pipeline(self.pipeline, None);
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
        }
        if let Some(t) = self.target.take() {
            t.destroy(gpu);
        }
        self.atlas.destroy(gpu);
        self.map.destroy(gpu);
        if let Some(b) = self.map_staging.take() {
            b.destroy(gpu);
        }
        self.verts.destroy(gpu);
        self.staging.destroy(gpu);
        self.uniforms.destroy(gpu);
    }
}

fn map_image(gpu: &Gpu, size: u32, layers: u32) -> Result<Image, vk::Result> {
    use vk::ImageUsageFlags as U;
    let img = Image::array(gpu, vk::Extent2D { width: size, height: size }, FORMAT, U::SAMPLED | U::TRANSFER_DST, layers)?;
    immediate(gpu, |cmd| unsafe {
        let range = vk::ImageSubresourceRange { layer_count: layers, ..crate::swapchain::color_range() };
        let b = [vk::ImageMemoryBarrier2::default()
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ)
            .image(img.handle)
            .subresource_range(range)];
        gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
    })?;
    Ok(img)
}

fn bind_map(dev: &ash::Device, set: vk::DescriptorSet, map: &Image) {
    let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: map.view, image_layout: vk::ImageLayout::GENERAL }];
    let w = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(2).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii);
    unsafe { dev.update_descriptor_sets(&[w], &[]) };
}
