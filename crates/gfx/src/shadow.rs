//! 阴影贴图：4 级，2048²，都以相机为中心（转头不用重画），半径按比例放大。
//!
//! - 要不要画、画多远由光影模块的参数决定（`shadow_distance`）；没有模块要阴影时整个跳过。
//! - 四级分别每 1、2、8、16 帧画一次（错开，单帧最多画 2 级，见 [`due`]）；矩阵记着“画的时候相机在哪”，用的时候换算到当前相机。
//! - 剔除在显卡上做：每级一次计算着色器，只留落在范围里的区段、只画朝光的面。

use crate::context::Gpu;
use crate::entity::EntityVertex;
use crate::mem::{Buffer, Location, immediate};
use crate::terrain::Camera;
use ash::vk;
use glam::{DVec3, Mat4, Vec3, Vec4};

pub const CASCADES: usize = 4;
pub const RES: u32 = 2048;
/// 每级每份（实心 / 镂空）最多多少条绘制命令。
const MAX_DRAWS: u32 = 90_000;
const STRIDE: u64 = 256;
const MAX_ENTITY_VERTS: u64 = 16_384;
/// 沿光线方向，范围之外再多收这么远的遮挡物（格）。
const REACH: f32 = 512.0;

/// 这一帧要的阴影。
#[derive(Clone, Copy, Debug)]
pub struct ShadowRequest {
    /// 指向主光源（太阳或月亮）的单位向量。
    pub light: Vec3,
    /// 最远一级的半径（格）。
    pub distance: f32,
}

/// 给光影模块用的结果。
#[derive(Clone, Copy, Debug)]
pub struct ShadowFrame {
    pub on: bool,
    /// 相对当前相机的位置 → 阴影裁剪空间。
    pub mats: [Mat4; CASCADES],
    pub radius: [f32; CASCADES],
}

impl Default for ShadowFrame {
    fn default() -> Self {
        Self { on: false, mats: [Mat4::IDENTITY; CASCADES], radius: [1.0; CASCADES] }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Uniform {
    mat: [f32; 16],
    cam_block: [i32; 4],
    cam_frac: [f32; 4],
    light: [f32; 4],
    params: [u32; 4],
    radii: [[f32; 4]; 2],
    wind: [f32; 4],
}

/// 第 `level` 级这一帧要不要重画。最近一级每帧都画：走动的人和生物的影子晚一帧，就会落在自己背上。
/// 单数帧带上第 1 级，双数帧轮流带上远的。
fn due(frame: u64, level: usize) -> bool {
    let (period, phase) = [(1u64, 0u64), (2, 1), (8, 2), (16, 4)][level];
    frame % period == phase
}

#[cfg(test)]
mod tests {
    use super::*;

    // builtin-shaders / 走动时身上的影子 / 每帧重画
    #[test]
    fn nearest_level_is_never_stale() {
        let drawn: Vec<Vec<usize>> = (0..16).map(|f| (0..CASCADES).filter(|&i| due(f, i)).collect()).collect();
        assert!(drawn.iter().all(|d| d.contains(&0)), "最近一级每帧都画：{drawn:?}");
        assert!(drawn.iter().all(|d| d.len() <= 2), "一帧最多两级：{drawn:?}");
        for i in 1..CASCADES {
            assert!(drawn.iter().any(|d| d.contains(&i)), "第 {i} 级轮得到");
        }
    }
}

pub struct ShadowMap {
    image: vk::Image,
    memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    layers: [vk::ImageView; CASCADES],
    uniforms: Buffer,
    draws: Buffer,
    counters: Buffer,
    verts: Buffer,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    layout: vk::PipelineLayout,
    cull: vk::Pipeline,
    draw_solid: vk::Pipeline,
    draw_cut: vk::Pipeline,
    draw_entity: vk::Pipeline,
    /// 每级上次画的时候：(矩阵, 相机位置)。
    last: [Option<(Mat4, DVec3)>; CASCADES],
    last_distance: f32,
    frame_no: u64,
}

fn range(base: u32, count: u32) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::DEPTH).level_count(1).base_array_layer(base).layer_count(count)
}

fn cam_pos(c: &Camera) -> DVec3 {
    c.block.as_dvec3() + c.frac.as_dvec3()
}

/// 以相机为中心、半径 r 的正交投影。位移按阴影纹素取整，相机移动时阴影边缘不会游动。
fn cascade_matrix(light: Vec3, cam: DVec3, r: f32) -> Mat4 {
    let right = Vec3::Z.cross(light).normalize_or(Vec3::X);
    let up = light.cross(right).normalize();
    let anchor = (cam / 64.0).floor() * 64.0;
    let local = (cam - anchor).as_vec3();
    let texel = 2.0 * r / RES as f32;
    let snap = |a: Vec3| {
        let v = a.dot(local);
        (v / texel).floor() * texel - v
    };
    let (ox, oy) = (snap(right), snap(up));
    let half = r + REACH;
    // clip.x = (dot(right, p) − ox) / r；z：离光近 = 0。
    Mat4::from_cols(
        Vec4::new(right.x / r, up.x / r, -light.x / (2.0 * half), 0.0),
        Vec4::new(right.y / r, up.y / r, -light.y / (2.0 * half), 0.0),
        Vec4::new(right.z / r, up.z / r, -light.z / (2.0 * half), 0.0),
        Vec4::new(-ox / r, -oy / r, 0.5, 1.0),
    )
}

impl ShadowMap {
    pub fn new(gpu: &Gpu, (faces, metas, cover, bodies): (&Buffer, &Buffer, &Buffer, &Buffer), cut: (&Buffer, &Buffer, ([vk::ImageView; crate::textures::MAX_PARTS], vk::ImageView), vk::Sampler)) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        use vk::BufferUsageFlags as U;
        let uniforms = Buffer::new(gpu, STRIDE * CASCADES as u64 * 2, U::UNIFORM_BUFFER, Location::Upload)?;
        let draws = Buffer::new(gpu, MAX_DRAWS as u64 * 20 * CASCADES as u64 * 2, U::STORAGE_BUFFER | U::INDIRECT_BUFFER, Location::Device)?;
        let counters = Buffer::new(gpu, 4 * CASCADES as u64 * 2, U::STORAGE_BUFFER | U::INDIRECT_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let verts = Buffer::new(gpu, MAX_ENTITY_VERTS * std::mem::size_of::<EntityVertex>() as u64 * 2, U::VERTEX_BUFFER, Location::Upload)?;
        unsafe {
            let format = crate::terrain::DEPTH_FORMAT;
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: RES, height: RES, depth: 1 })
                    .mip_levels(1)
                    .array_layers(CASCADES as u32)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
                None,
            )?;
            let req = dev.get_image_memory_requirements(image);
            let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
            let ty = (0..props.memory_type_count)
                .find(|&i| req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            dev.bind_image_memory(image, memory, 0)?;
            let mk = |t: vk::ImageViewType, r: vk::ImageSubresourceRange| {
                dev.create_image_view(&vk::ImageViewCreateInfo::default().image(image).view_type(t).format(format).subresource_range(r), None)
            };
            let view = mk(vk::ImageViewType::TYPE_2D_ARRAY, range(0, CASCADES as u32))?;
            let mut layers = [vk::ImageView::null(); CASCADES];
            for (i, l) in layers.iter_mut().enumerate() {
                *l = mk(vk::ImageViewType::TYPE_2D, range(i as u32, 1))?;
            }
            // 没画过的时候当“没有遮挡”（深度 1）。
            immediate(gpu, |cmd| {
                barrier(dev, cmd, image, vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL, 0, CASCADES as u32);
                dev.cmd_clear_depth_stencil_image(
                    cmd,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
                    &[range(0, CASCADES as u32)],
                );
                barrier(dev, cmd, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL, 0, CASCADES as u32);
            })?;

            let b = |binding: u32, ty: vk::DescriptorType| {
                vk::DescriptorSetLayoutBinding::default().binding(binding).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL)
            };
            use vk::DescriptorType as T;
            let bindings = [b(0, T::UNIFORM_BUFFER_DYNAMIC), b(1, T::STORAGE_BUFFER), b(2, T::STORAGE_BUFFER), b(3, T::STORAGE_BUFFER), b(4, T::STORAGE_BUFFER), b(5, T::STORAGE_BUFFER), b(6, T::STORAGE_BUFFER), b(7, T::SAMPLED_IMAGE), b(8, T::SAMPLED_IMAGE), b(9, T::SAMPLER), b(10, T::STORAGE_BUFFER), b(11, T::SAMPLED_IMAGE), b(12, T::STORAGE_BUFFER), b(13, T::SAMPLED_IMAGE), b(14, T::SAMPLED_IMAGE)];
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: T::UNIFORM_BUFFER_DYNAMIC, descriptor_count: 1 },
                    vk::DescriptorPoolSize { ty: T::STORAGE_BUFFER, descriptor_count: 8 },
                    vk::DescriptorPoolSize { ty: T::SAMPLED_IMAGE, descriptor_count: 5 },
                    vk::DescriptorPoolSize { ty: T::SAMPLER, descriptor_count: 1 },
                ]),
                None,
            )?;
            let set = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout]))?[0];
            let ub = [vk::DescriptorBufferInfo { buffer: uniforms.handle, offset: 0, range: STRIDE }];
            let sb = |x: &Buffer| [vk::DescriptorBufferInfo { buffer: x.handle, offset: 0, range: vk::WHOLE_SIZE }];
            let (f, m, d, c) = (sb(faces), sb(metas), sb(&draws), sb(&counters));
            let cv = sb(cover);
            let bd = sb(bodies);
            let (q, mt) = (sb(cut.0), sb(cut.1));
            let im = |view: vk::ImageView| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
            let ([t16, t2, t3, t4], t64) = (cut.2.0.map(im), im(cut.2.1));
            let sm = [vk::DescriptorImageInfo { sampler: cut.3, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
            let w = |binding: u32, ty: T| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(ty);
            dev.update_descriptor_sets(
                &[
                    w(0, T::UNIFORM_BUFFER_DYNAMIC).buffer_info(&ub),
                    w(1, T::STORAGE_BUFFER).buffer_info(&f),
                    w(2, T::STORAGE_BUFFER).buffer_info(&m),
                    w(3, T::STORAGE_BUFFER).buffer_info(&d),
                    w(4, T::STORAGE_BUFFER).buffer_info(&c),
                    w(5, T::STORAGE_BUFFER).buffer_info(&q),
                    w(6, T::STORAGE_BUFFER).buffer_info(&mt),
                    w(7, T::SAMPLED_IMAGE).image_info(&t16),
                    w(8, T::SAMPLED_IMAGE).image_info(&t64),
                    w(9, T::SAMPLER).image_info(&sm),
                    w(10, T::STORAGE_BUFFER).buffer_info(&cv),
                    w(11, T::SAMPLED_IMAGE).image_info(&t2),
                    w(13, T::SAMPLED_IMAGE).image_info(&t3),
                    w(14, T::SAMPLED_IMAGE).image_info(&t4),
                    w(12, T::STORAGE_BUFFER).buffer_info(&bd),
                ],
                &[],
            );
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/shadow.spv"))[..])).expect("SPIR-V");
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let cull = dev
                .create_compute_pipelines(
                    vk::PipelineCache::null(),
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(c"cs_cull"))
                        .layout(layout)],
                    None,
                )
                .map_err(|(_, e)| e)?[0];
            let draw_solid = pipeline(dev, layout, module, c"vs_main", None, false)?;
            let draw_cut = pipeline(dev, layout, module, c"vs_main", Some(c"fs_cut"), false)?;
            let draw_entity = pipeline(dev, layout, module, c"vs_entity", None, true)?;
            dev.destroy_shader_module(module, None);
            Ok(Self {
                image,
                memory,
                view,
                layers,
                uniforms,
                draws,
                counters,
                verts,
                set_layout,
                pool,
                set,
                layout,
                cull,
                draw_solid,
                draw_cut,
                draw_entity,
                last: [None; CASCADES],
                last_distance: 0.0,
                frame_no: 0,
            })
        }
    }

    /// 四边形、材质、贴图换了（换资源包）；几级阴影都重画。
    pub fn set_cutout(&mut self, dev: &ash::Device, cut: (&Buffer, &Buffer, ([vk::ImageView; crate::textures::MAX_PARTS], vk::ImageView), vk::Sampler)) {
        use vk::DescriptorType as T;
        let sb = |x: &Buffer| [vk::DescriptorBufferInfo { buffer: x.handle, offset: 0, range: vk::WHOLE_SIZE }];
        let im = |view: vk::ImageView| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
        let (q, mt) = (sb(cut.0), sb(cut.1));
        let ([t16, t2, t3, t4], t64) = (cut.2.0.map(im), im(cut.2.1));
        let sm = [vk::DescriptorImageInfo { sampler: cut.3, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
        let w = |binding: u32, ty: T| vk::WriteDescriptorSet::default().dst_set(self.set).dst_binding(binding).descriptor_type(ty);
        unsafe {
            dev.update_descriptor_sets(
                &[
                    w(5, T::STORAGE_BUFFER).buffer_info(&q),
                    w(6, T::STORAGE_BUFFER).buffer_info(&mt),
                    w(7, T::SAMPLED_IMAGE).image_info(&t16),
                    w(8, T::SAMPLED_IMAGE).image_info(&t64),
                    w(9, T::SAMPLER).image_info(&sm),
                    w(11, T::SAMPLED_IMAGE).image_info(&t2),
                    w(13, T::SAMPLED_IMAGE).image_info(&t3),
                    w(14, T::SAMPLED_IMAGE).image_info(&t4),
                ],
                &[],
            );
        }
        self.last = [None; CASCADES];
    }

    /// 录制这一帧要更新的几级。地形的上传必须已经录制并有屏障。
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        dev: &ash::Device,
        cmd: vk::CommandBuffer,
        frame: usize,
        req: Option<ShadowRequest>,
        wind: [f32; 2],
        camera: &Camera,
        slots: u32,
        lod_levels: u32,
        lod_radii: [f32; 8],
        gaps: bool,
        index: vk::Buffer,
        entities: &[EntityVertex],
        mobs: (&crate::mobs::MobRenderer, &[crate::mobs::MobDraw]),
        models: (&crate::models::ModelRenderer, &[crate::models::ModelDraw]),
    ) -> ShadowFrame {
        let Some(req) = req else {
            self.last = [None; CASCADES];
            return ShadowFrame::default();
        };
        profile::zone!("shadow_record");
        self.frame_no += 1;
        let far = req.distance.max(64.0);
        if far != self.last_distance {
            self.last = [None; CASCADES];
            self.last_distance = far;
        }
        // 最近一级 16 格，最远一级 = 阴影距离，中间等比。
        let radius: [f32; CASCADES] = std::array::from_fn(|i| 16.0 * (far / 16.0).powf(i as f32 / (CASCADES - 1) as f32));
        let cam = cam_pos(camera);
        let todo: Vec<usize> = (0..CASCADES).filter(|&i| self.last[i].is_none() || due(self.frame_no, i)).collect();

        let vb = std::mem::size_of::<EntityVertex>() as u64;
        let ne = (entities.len() as u64).min(MAX_ENTITY_VERTS) / 3 * 3;
        let vbase = frame as u64 * MAX_ENTITY_VERTS * vb;
        if ne > 0 {
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts(entities.as_ptr().cast(), (ne * vb) as usize) };
            self.verts.write(vbase, bytes);
        }

        for &i in &todo {
            let mat = cascade_matrix(req.light, cam, radius[i]);
            self.last[i] = Some((mat, cam));
            let u = Uniform {
                mat: mat.to_cols_array(),
                cam_block: camera.block.extend(0).to_array(),
                cam_frac: camera.frac.extend(0.0).to_array(),
                light: req.light.extend(gaps as u32 as f32).to_array(),
                params: [slots, MAX_DRAWS, lod_levels, i as u32],
                radii: [[lod_radii[0], lod_radii[1], lod_radii[2], lod_radii[3]], [lod_radii[4], lod_radii[5], lod_radii[6], lod_radii[7]]],
                // z：这一帧物体变换从第几个起（位模式），见 terrain.rs 的 MAX_BODIES。
                wind: [wind[0], wind[1], f32::from_bits((frame * crate::terrain::MAX_BODIES) as u32), 0.0],
            };
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts((&u as *const Uniform).cast(), std::mem::size_of::<Uniform>()) };
            self.uniforms.write((frame * CASCADES + i) as u64 * STRIDE, bytes);
        }

        unsafe {
            dev.cmd_fill_buffer(cmd, self.counters.handle, 0, vk::WHOLE_SIZE, 0);
            mem_barrier(dev, cmd, vk::PipelineStageFlags2::ALL_COMMANDS, vk::PipelineStageFlags2::ALL_COMMANDS);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.cull);
            for &i in &todo {
                let off = ((frame * CASCADES + i) as u64 * STRIDE) as u32;
                dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[self.set], &[off]);
                dev.cmd_dispatch(cmd, slots.div_ceil(64).max(1), 1, 1);
            }
            mem_barrier(dev, cmd, vk::PipelineStageFlags2::COMPUTE_SHADER, vk::PipelineStageFlags2::DRAW_INDIRECT | vk::PipelineStageFlags2::VERTEX_SHADER);
            let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: vk::Extent2D { width: RES, height: RES } };
            let vp = vk::Viewport { x: 0.0, y: 0.0, width: RES as f32, height: RES as f32, min_depth: 0.0, max_depth: 1.0 };
            for &i in &todo {
                let off = ((frame * CASCADES + i) as u64 * STRIDE) as u32;
                barrier(dev, cmd, self.image, vk::ImageLayout::UNDEFINED, vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL, i as u32, 1);
                let d = vk::RenderingAttachmentInfo::default()
                    .image_view(self.layers[i])
                    .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .clear_value(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } });
                dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).depth_attachment(&d));
                dev.cmd_set_viewport(cmd, 0, &[vp]);
                dev.cmd_set_scissor(cmd, 0, &[area]);
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.draw_solid);
                dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.set], &[off]);
                dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
                let draw = |k: u64| {
                    dev.cmd_draw_indexed_indirect_count(cmd, self.draws.handle, k * MAX_DRAWS as u64 * 20, self.counters.handle, k * 4, MAX_DRAWS, 20);
                };
                draw(i as u64 * 2);
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.draw_cut);
                draw(i as u64 * 2 + 1);
                if i < 2 && ne > 0 {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.draw_entity);
                    dev.cmd_bind_vertex_buffers(cmd, 0, &[self.verts.handle], &[vbase]);
                    dev.cmd_draw(cmd, ne as u32, 1, 0, 0);
                }
                if i < 2 {
                    mobs.0.draw(dev, cmd, frame, &self.last[i].unwrap().0, index, mobs.1, true);
                    models.0.draw(dev, cmd, frame, &self.last[i].unwrap().0, index, models.1, true);
                }
                dev.cmd_end_rendering(cmd);
                barrier(dev, cmd, self.image, vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL, vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL, i as u32, 1);
            }
        }
        let mats = std::array::from_fn(|i| {
            let (m, p) = self.last[i].unwrap();
            m * Mat4::from_translation((cam - p).as_vec3())
        });
        ShadowFrame { on: true, mats, radius }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            let dev = &gpu.device;
            for p in [self.cull, self.draw_solid, self.draw_cut, self.draw_entity] {
                dev.destroy_pipeline(p, None);
            }
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
            for v in self.layers {
                dev.destroy_image_view(v, None);
            }
            dev.destroy_image_view(self.view, None);
            dev.destroy_image(self.image, None);
            dev.free_memory(self.memory, None);
        }
        for b in [&self.uniforms, &self.draws, &self.counters, &self.verts] {
            b.destroy(gpu);
        }
    }
}

unsafe fn pipeline(
    dev: &ash::Device,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    vs: &std::ffi::CStr,
    fs: Option<&std::ffi::CStr>,
    entity: bool,
) -> Result<vk::Pipeline, vk::Result> {
    unsafe {
        let mut stages = vec![vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(vs)];
        if let Some(f) = fs {
            stages.push(vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(f));
        }
        let vb = [vk::VertexInputBindingDescription { binding: 0, stride: std::mem::size_of::<EntityVertex>() as u32, input_rate: vk::VertexInputRate::VERTEX }];
        let va = [vk::VertexInputAttributeDescription { location: 0, binding: 0, format: vk::Format::R32G32B32_SFLOAT, offset: 0 }];
        let mut vi = vk::PipelineVertexInputStateCreateInfo::default();
        if entity {
            vi = vi.vertex_binding_descriptions(&vb).vertex_attribute_descriptions(&va);
        }
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .line_width(1.0)
            .depth_bias_enable(true)
            .depth_bias_constant_factor(1.0)
            .depth_bias_slope_factor(1.5);
        let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let ds = vk::PipelineDepthStencilStateCreateInfo::default().depth_test_enable(true).depth_write_enable(true).depth_compare_op(vk::CompareOp::LESS);
        let bs = vk::PipelineColorBlendStateCreateInfo::default();
        let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let mut rendering = vk::PipelineRenderingCreateInfo::default().depth_attachment_format(crate::terrain::DEPTH_FORMAT);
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
        Ok(dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0])
    }
}

unsafe fn mem_barrier(dev: &ash::Device, cmd: vk::CommandBuffer, src: vk::PipelineStageFlags2, dst: vk::PipelineStageFlags2) {
    let b = [vk::MemoryBarrier2::default()
        .src_stage_mask(src)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(dst)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)];
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b)) };
}

unsafe fn barrier(dev: &ash::Device, cmd: vk::CommandBuffer, image: vk::Image, old: vk::ImageLayout, new: vk::ImageLayout, layer: u32, count: u32) {
    let b = [vk::ImageMemoryBarrier2::default()
        .old_layout(old)
        .new_layout(new)
        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
        .image(image)
        .subresource_range(range(layer, count))];
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) };
}
