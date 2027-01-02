//! 枪、配件、弹壳、打印机这类“一件一个骨骼模型”的东西，还有它们的特效。
//! 模型和贴图用到才传；每帧只写骨头矩阵。世界里和手上的画进 G-buffer，
//! 特效和界面里的立体模型在光影算完之后直接画到最终画面上。

use crate::context::Gpu;
use crate::mem::{Buffer, Image, Location};
use crate::mobs::{MobInstance, Rows};
use crate::swapchain::color_range;
use ash::vk;
use glam::Mat4;
use std::sync::{Arc, Mutex};

const MAX_QUADS: usize = 110_000;
const MAX_INSTANCES: usize = 1024;
const MAX_BONES: usize = 24_576;
const MAX_FX: usize = 8192;
pub const MAX_TEXTURES: usize = 400;
const VERTEX: usize = 24;

/// 24 字节：坐标（像素）、贴图（0..1）、法线、骨头。四个一面。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ModelVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub normal: [i8; 3],
    pub bone: u8,
}

pub struct ModelTexture {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct ModelDraw {
    pub texture: u32,
    pub first_quad: u32,
    pub quads: u32,
    pub instance: u32,
}

/// 已经投影好的特效顶点，四个一面。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FxVertex {
    pub pos: [f32; 4],
    /// 贴图、遮罩。
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub flags: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct FxDraw {
    pub texture: u32,
    pub mask: u32,
    /// 叠加发光；否则普通半透明。
    pub add: bool,
    pub first_quad: u32,
    pub quads: u32,
}

/// 排队等着传进显存的：新顶点接在上次后面，贴图各有编号（解码好一张排一张）。
#[derive(Default)]
pub struct ModelUploads {
    pub vertices: Vec<ModelVertex>,
    pub textures: Vec<(u32, ModelTexture)>,
}

/// 这一帧要画的。
#[derive(Default)]
pub struct ModelFrame {
    pub uploads: Arc<Mutex<ModelUploads>>,
    pub bones: Vec<Rows>,
    pub instances: Vec<MobInstance>,
    /// 世界里的（相对相机）、手上的（相机空间）、进阴影贴图的。
    pub world: Vec<ModelDraw>,
    pub hands: Vec<ModelDraw>,
    pub casters: Vec<ModelDraw>,
    pub fx_vertices: Vec<FxVertex>,
    pub fx: Vec<FxDraw>,
    /// 界面里的：先画这些底图，再画模型。
    pub panel_back: Vec<FxDraw>,
    pub panel: Vec<ModelDraw>,
    pub panel_mat: Mat4,
}

impl ModelFrame {
    pub fn late(&self) -> bool {
        !self.fx.is_empty() || !self.panel.is_empty() || !self.panel_back.is_empty()
    }
}

struct Texture {
    image: Image,
    sets: [vk::DescriptorSet; 2],
}

pub struct ModelRenderer {
    vertices: Buffer,
    used: u64,
    instances: Buffer,
    bones: Buffer,
    fx: Buffer,
    textures: Vec<Option<Texture>>,
    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    depth_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    depth_set: vk::DescriptorSet,
    layout: vk::PipelineLayout,
    color: vk::Pipeline,
    shadow: vk::Pipeline,
    panel: vk::Pipeline,
    add: vk::Pipeline,
    blend: vk::Pipeline,
    /// 界面模型自己的深度图，第一次用才建。
    depth: Option<Image>,
    staging: [Option<Buffer>; 2],
}

fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

const INSTANCE: usize = std::mem::size_of::<MobInstance>();
const FX_BYTES: usize = std::mem::size_of::<FxVertex>();

impl ModelRenderer {
    pub fn new(gpu: &Gpu) -> Result<Self, vk::Result> {
        use vk::BufferUsageFlags as U;
        use vk::DescriptorType as T;
        let dev = &gpu.device;
        let vertices = Buffer::new(gpu, (MAX_QUADS * 4 * VERTEX) as u64, U::VERTEX_BUFFER | U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let instances = Buffer::new(gpu, (MAX_INSTANCES * INSTANCE * 2) as u64, U::STORAGE_BUFFER, Location::Upload)?;
        let bones = Buffer::new(gpu, (MAX_BONES * 48 * 2) as u64, U::STORAGE_BUFFER, Location::Upload)?;
        let fx = Buffer::new(gpu, (MAX_FX * 4 * FX_BYTES * 2) as u64, U::VERTEX_BUFFER, Location::Upload)?;
        unsafe {
            let sampler = dev.create_sampler(&vk::SamplerCreateInfo::default().mag_filter(vk::Filter::NEAREST).min_filter(vk::Filter::NEAREST), None)?;
            let b = |binding: u32, ty: T| vk::DescriptorSetLayoutBinding::default().binding(binding).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL);
            let bindings = [b(0, T::STORAGE_BUFFER), b(1, T::STORAGE_BUFFER), b(2, T::SAMPLED_IMAGE), b(3, T::SAMPLER), b(4, T::SAMPLED_IMAGE)];
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let depth_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&[b(0, T::SAMPLED_IMAGE)]), None)?;
            let n = MAX_TEXTURES as u32 * 2;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(n + 1).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: T::STORAGE_BUFFER, descriptor_count: n * 2 },
                    vk::DescriptorPoolSize { ty: T::SAMPLED_IMAGE, descriptor_count: 2 * n + 1 },
                    vk::DescriptorPoolSize { ty: T::SAMPLER, descriptor_count: n },
                ]),
                None,
            )?;
            let depth_set = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[depth_layout]))?[0];
            let push = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::VERTEX, offset: 0, size: 80 }];
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout, depth_layout, set_layout]).push_constant_ranges(&push), None)?;
            let color = crate::mobs::pipeline(dev, layout, false)?;
            let shadow = crate::mobs::pipeline(dev, layout, true)?;
            let panel = late(dev, layout, Late::Panel)?;
            let add = late(dev, layout, Late::Add)?;
            let blend = late(dev, layout, Late::Blend)?;
            Ok(Self {
                vertices,
                used: 0,
                instances,
                bones,
                fx,
                textures: (0..MAX_TEXTURES).map(|_| None).collect(),
                sampler,
                set_layout,
                depth_layout,
                pool,
                depth_set,
                layout,
                color,
                shadow,
                panel,
                add,
                blend,
                depth: None,
                staging: [None, None],
            })
        }
    }

    /// 画面大小变了（GPU 空闲时）。
    pub fn set_depth(&mut self, gpu: &Gpu, depth: vk::ImageView) {
        if let Some(d) = self.depth.take() {
            d.destroy(gpu);
        }
        let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: depth, image_layout: vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL }];
        let w = [vk::WriteDescriptorSet::default().dst_set(self.depth_set).dst_binding(0).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii)];
        unsafe { gpu.device.update_descriptor_sets(&w, &[]) };
    }

    /// 光影包自己展开用，见 [`crate::mobs::MobRenderer::parts`]。
    pub fn parts(&self) -> (&Buffer, (&Buffer, u64), (&Buffer, u64)) {
        (&self.vertices, (&self.instances, (MAX_INSTANCES * INSTANCE) as u64), (&self.bones, (MAX_BONES * 48) as u64))
    }

    /// 已经传上去的贴图。
    pub fn texture(&self, id: u32) -> Option<&Image> {
        self.textures.get(id as usize)?.as_ref().map(|t| &t.image)
    }

    /// 传新模型和贴图，写这一帧的矩阵。这一帧的上一轮已经画完了才能调。
    pub fn prepare(&mut self, gpu: &Gpu, cmd: vk::CommandBuffer, frame: usize, f: &ModelFrame) -> Result<(), vk::Result> {
        let put = |b: &Buffer, d: &[u8], max: usize| b.write((frame * max) as u64, &d[..d.len().min(max)]);
        put(&self.bones, bytes(&f.bones), MAX_BONES * 48);
        put(&self.instances, bytes(&f.instances), MAX_INSTANCES * INSTANCE);
        put(&self.fx, bytes(&f.fx_vertices), MAX_FX * 4 * FX_BYTES);
        if let Some(b) = self.staging[frame].take() {
            b.destroy(gpu);
        }
        // 一帧最多传 48 MB，多的下一帧再传
        let new = {
            let mut u = f.uploads.lock().unwrap();
            let mut sum = 0;
            let n = u.textures.iter().take_while(|t| { sum += t.1.pixels.len(); sum <= 48 << 20 }).count();
            ModelUploads { vertices: std::mem::take(&mut u.vertices), textures: u.textures.drain(..n).collect() }
        };
        if new.vertices.is_empty() && new.textures.is_empty() {
            return Ok(());
        }
        let dev = &gpu.device;
        let verts = bytes(&new.vertices);
        let room = ((MAX_QUADS * 4 * VERTEX) as u64 - self.used).min(verts.len() as u64);
        let size = verts.len() + new.textures.iter().map(|t| t.1.pixels.len()).sum::<usize>();
        let staging = Buffer::new(gpu, size as u64, vk::BufferUsageFlags::TRANSFER_SRC, Location::Upload)?;
        staging.write(0, verts);
        unsafe {
            if room > 0 {
                dev.cmd_copy_buffer(cmd, staging.handle, self.vertices.handle, &[vk::BufferCopy { src_offset: 0, dst_offset: self.used, size: room }]);
                let b = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::VERTEX_INPUT | vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(vk::AccessFlags2::VERTEX_ATTRIBUTE_READ | vk::AccessFlags2::SHADER_STORAGE_READ)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
                self.used += room;
            }
            let mut at = verts.len() as u64;
            for (id, t) in &new.textures {
                if *id as usize >= MAX_TEXTURES || self.textures[*id as usize].is_some() {
                    at += t.pixels.len() as u64;
                    continue;
                }
                staging.write(at, &t.pixels);
                let extent = vk::Extent2D { width: t.width, height: t.height };
                let image = Image::new(gpu, extent, vk::Format::R8G8B8A8_SRGB, vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC, vk::ImageAspectFlags::COLOR, 1)?;
                let turn = |from, to, access| {
                    let b = [vk::ImageMemoryBarrier2::default()
                        .old_layout(from)
                        .new_layout(to)
                        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                        .dst_access_mask(access)
                        .image(image.handle)
                        .subresource_range(color_range())];
                    dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
                };
                turn(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::AccessFlags2::TRANSFER_WRITE);
                let region = vk::BufferImageCopy::default()
                    .buffer_offset(at)
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                    .image_extent(vk::Extent3D { width: t.width, height: t.height, depth: 1 });
                dev.cmd_copy_buffer_to_image(cmd, staging.handle, image.handle, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
                turn(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::AccessFlags2::SHADER_SAMPLED_READ);
                at += t.pixels.len() as u64;
                let sets = self.sets(dev, image.view)?;
                self.textures[*id as usize] = Some(Texture { image, sets });
            }
        }
        self.staging[frame] = Some(staging);
        Ok(())
    }

    unsafe fn sets(&self, dev: &ash::Device, view: vk::ImageView) -> Result<[vk::DescriptorSet; 2], vk::Result> {
        use vk::DescriptorType as T;
        unsafe {
            let s = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.pool).set_layouts(&[self.set_layout; 2]))?;
            for (i, &set) in s.iter().enumerate() {
                let part = |b: &Buffer, size: usize| [vk::DescriptorBufferInfo { buffer: b.handle, offset: (i * size) as u64, range: size as u64 }];
                let (mi, bi) = (part(&self.instances, MAX_INSTANCES * INSTANCE), part(&self.bones, MAX_BONES * 48));
                let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
                let si = [vk::DescriptorImageInfo { sampler: self.sampler, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                let w = |binding: u32, ty: T| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(ty);
                dev.update_descriptor_sets(
                    &[w(0, T::STORAGE_BUFFER).buffer_info(&mi), w(1, T::STORAGE_BUFFER).buffer_info(&bi), w(2, T::SAMPLED_IMAGE).image_info(&ii), w(3, T::SAMPLER).image_info(&si), w(4, T::SAMPLED_IMAGE).image_info(&ii)],
                    &[],
                );
            }
            Ok([s[0], s[1]])
        }
    }

    /// 在已经开始的渲染里画（G-buffer 或阴影贴图）。
    pub fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, mat: &Mat4, index: vk::Buffer, list: &[ModelDraw], shadow: bool) {
        self.models(dev, cmd, frame, mat, index, list, if shadow { self.shadow } else { self.color });
    }

    #[allow(clippy::too_many_arguments)]
    fn models(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, mat: &Mat4, index: vk::Buffer, list: &[ModelDraw], pipeline: vk::Pipeline) {
        if list.is_empty() {
            return;
        }
        let mut push = [0f32; 20];
        push[..16].copy_from_slice(&mat.to_cols_array());
        push[16..18].copy_from_slice(&[1.0, 1.0]);
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            dev.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::VERTEX, 0, bytes(&push));
            dev.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.handle], &[0]);
            dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
            let mut bound = u32::MAX;
            for d in list {
                let Some(Some(t)) = self.textures.get(d.texture as usize) else { continue };
                if d.instance as usize >= MAX_INSTANCES {
                    continue;
                }
                if d.texture != bound {
                    bound = d.texture;
                    dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[t.sets[frame]], &[]);
                }
                dev.cmd_draw_indexed(cmd, d.quads * 6, 1, 0, d.first_quad as i32 * 4, d.instance);
            }
        }
    }

    unsafe fn effects(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, index: vk::Buffer, list: &[FxDraw]) {
        unsafe {
            dev.cmd_bind_vertex_buffers(cmd, 0, &[self.fx.handle], &[(frame * MAX_FX * 4 * FX_BYTES) as u64]);
            dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
            for d in list {
                let (Some(Some(t)), Some(Some(m))) = (self.textures.get(d.texture as usize), self.textures.get(d.mask as usize)) else { continue };
                if (d.first_quad + d.quads) as usize > MAX_FX {
                    continue;
                }
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, if d.add { self.add } else { self.blend });
                dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[t.sets[frame], self.depth_set, m.sets[frame]], &[]);
                dev.cmd_draw_indexed(cmd, d.quads * 6, 1, 0, d.first_quad as i32 * 4, 0);
            }
        }
    }

    /// 光影算完之后：特效和界面里的模型画到最终画面上。
    #[allow(clippy::too_many_arguments)]
    pub fn late(&mut self, gpu: &Gpu, cmd: vk::CommandBuffer, frame: usize, extent: vk::Extent2D, (image, view): (vk::Image, vk::ImageView), index: vk::Buffer, f: &ModelFrame) -> Result<(), vk::Result> {
        let dev = &gpu.device;
        let range = |aspect| vk::ImageSubresourceRange::default().aspect_mask(aspect).level_count(1).layer_count(1);
        if self.depth.is_none() && !f.panel.is_empty() {
            self.depth = Some(Image::new(gpu, extent, crate::terrain::DEPTH_FORMAT, vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT, vk::ImageAspectFlags::DEPTH, 1)?);
        }
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
        let around = |before: bool| {
            let all = (vk::PipelineStageFlags2::ALL_COMMANDS, vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE);
            let out = (vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_READ | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE);
            let (a, b) = if before { (all, out) } else { (out, all) };
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::GENERAL)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_stage_mask(a.0)
                .src_access_mask(a.1)
                .dst_stage_mask(b.0)
                .dst_access_mask(b.1)
                .image(image)
                .subresource_range(range(vk::ImageAspectFlags::COLOR))];
            unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) };
        };
        unsafe {
            let color = [vk::RenderingAttachmentInfo::default().image_view(view).image_layout(vk::ImageLayout::GENERAL).load_op(vk::AttachmentLoadOp::LOAD).store_op(vk::AttachmentStoreOp::STORE)];
            let set = || {
                dev.cmd_set_viewport(cmd, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 }]);
                dev.cmd_set_scissor(cmd, 0, &[area]);
            };
            around(true);
            dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&color));
            set();
            self.effects(dev, cmd, frame, index, &f.fx);
            self.effects(dev, cmd, frame, index, &f.panel_back);
            dev.cmd_end_rendering(cmd);
            if let Some(d) = self.depth.as_ref().filter(|_| !f.panel.is_empty()) {
                let b = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                    .src_stage_mask(vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS)
                    .src_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS)
                    .dst_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_READ | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE)
                    .image(d.handle)
                    .subresource_range(range(vk::ImageAspectFlags::DEPTH))];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
                let da = vk::RenderingAttachmentInfo::default()
                    .image_view(d.view)
                    .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .store_op(vk::AttachmentStoreOp::DONT_CARE)
                    .clear_value(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 0.0, stencil: 0 } });
                around(true);
                dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&color).depth_attachment(&da));
                set();
                self.models(dev, cmd, frame, &f.panel_mat, index, &f.panel, self.panel);
                dev.cmd_end_rendering(cmd);
            }
            around(false);
        }
        Ok(())
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            let dev = &gpu.device;
            for p in [self.color, self.shadow, self.panel, self.add, self.blend] {
                dev.destroy_pipeline(p, None);
            }
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
            dev.destroy_descriptor_set_layout(self.depth_layout, None);
            dev.destroy_sampler(self.sampler, None);
        }
        for t in self.textures.iter().flatten() {
            t.image.destroy(gpu);
        }
        if let Some(d) = &self.depth {
            d.destroy(gpu);
        }
        for b in [&self.vertices, &self.instances, &self.bones, &self.fx].into_iter().chain(self.staging.iter().flatten()) {
            b.destroy(gpu);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Late {
    Panel,
    Add,
    Blend,
}

unsafe fn late(dev: &ash::Device, layout: vk::PipelineLayout, kind: Late) -> Result<vk::Pipeline, vk::Result> {
    let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/panel.spv"))[..])).expect("SPIR-V");
    let model = kind == Late::Panel;
    unsafe {
        let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
        let stages = [
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(if model { c"vs_main" } else { c"vs_fx" }),
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(if model { c"fs_main" } else { c"fs_fx" }),
        ];
        let vb = [vk::VertexInputBindingDescription { binding: 0, stride: if model { VERTEX } else { FX_BYTES } as u32, input_rate: vk::VertexInputRate::VERTEX }];
        let a = |location: u32, format: vk::Format, offset: u32| vk::VertexInputAttributeDescription { location, binding: 0, format, offset };
        use vk::Format as F;
        let va = if model {
            [a(0, F::R32G32B32_SFLOAT, 0), a(1, F::R32G32_SFLOAT, 12), a(2, F::R8G8B8A8_SNORM, 20), a(3, F::R8G8B8A8_UINT, 20)]
        } else {
            [a(0, F::R32G32B32A32_SFLOAT, 0), a(1, F::R32G32B32A32_SFLOAT, 16), a(2, F::R32G32B32A32_SFLOAT, 32), a(3, F::R32_UINT, 48)]
        };
        let vi = vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&vb).vertex_attribute_descriptions(&va);
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default().polygon_mode(vk::PolygonMode::FILL).cull_mode(vk::CullModeFlags::NONE).line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let ds = vk::PipelineDepthStencilStateCreateInfo::default().depth_test_enable(model).depth_write_enable(model).depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
        // 颜色已经乘过透明度；alpha 通道留着不动。
        let ba = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::R | vk::ColorComponentFlags::G | vk::ColorComponentFlags::B)
            .blend_enable(!model)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(if kind == Late::Add { vk::BlendFactor::ONE } else { vk::BlendFactor::ONE_MINUS_SRC_ALPHA })];
        let bs = vk::PipelineColorBlendStateCreateInfo::default().attachments(&ba);
        let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let formats = [crate::post::HDR_FORMAT];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        if model {
            rendering = rendering.depth_attachment_format(crate::terrain::DEPTH_FORMAT);
        }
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
        let p = dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0];
        dev.destroy_shader_module(module, None);
        Ok(p)
    }
}
