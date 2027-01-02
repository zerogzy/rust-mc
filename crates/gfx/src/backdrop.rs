//! 菜单背景：标题画面的全景图、暂停时的游戏画面，外加原版的菜单模糊（三轮横竖方框模糊）。
//! 画在两张和屏幕一样大的 RGBA8_UNORM 图上（存 sRGB 数值），最后由 blit 的 fs_menu 拷到屏幕。

use crate::context::Gpu;
use crate::gui::{self, GuiRenderer};
use crate::mem::{Buffer, Image, Location, immediate};
use crate::swapchain::color_range;
use ash::vk;
use glam::Mat3;

#[derive(Clone, Copy, Debug, Default)]
pub struct Backdrop {
    /// 全景图的 (俯仰, 偏航)，度；None = 用游戏画面。
    pub panorama: Option<[f32; 2]>,
    /// 模糊半径（像素），< 1 不模糊。
    pub blur: f32,
}

/// 全景图：6 张同样大小的 RGBA8 方图，顺序 +X −X +Y −Y +Z −Z。
pub struct Panorama {
    pub size: u32,
    pub faces: [Vec<u8>; 6],
}

const SLOT: u64 = 256;
/// 每帧的参数槽：全景 / 场景、横向模糊、竖向模糊。
const SLOTS: u64 = 3;
/// 源：hdr0、hdr1、反照率、A、B。
const SETS: usize = 5;

struct Cube {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
}

impl Cube {
    fn new(gpu: &Gpu, p: &Panorama) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        let bytes = p.size as u64 * p.size as u64 * 4;
        unsafe {
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .flags(vk::ImageCreateFlags::CUBE_COMPATIBLE)
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(gui::FORMAT)
                    .extent(vk::Extent3D { width: p.size, height: p.size, depth: 1 })
                    .mip_levels(1)
                    .array_layers(6)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
                None,
            )?;
            let req = dev.get_image_memory_requirements(image);
            let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
            let ty = (0..props.memory_type_count)
                .find(|&i| req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            dev.bind_image_memory(image, memory, 0)?;
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(6);
            let view = dev.create_image_view(
                &vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::CUBE).format(gui::FORMAT).subresource_range(range),
                None,
            )?;
            let staging = Buffer::new(gpu, bytes * 6, vk::BufferUsageFlags::TRANSFER_SRC, Location::Upload)?;
            for (i, f) in p.faces.iter().enumerate() {
                staging.write(i as u64 * bytes, f);
            }
            immediate(gpu, |cmd| {
                let barrier = |from, to| {
                    let b = [vk::ImageMemoryBarrier2::default()
                        .old_layout(from)
                        .new_layout(to)
                        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                        .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ)
                        .image(image)
                        .subresource_range(range)];
                    dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
                };
                barrier(vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
                let copy = [vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(6))
                    .image_extent(vk::Extent3D { width: p.size, height: p.size, depth: 1 })];
                dev.cmd_copy_buffer_to_image(cmd, staging.handle, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &copy);
                barrier(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            })?;
            staging.destroy(gpu);
            Ok(Self { image, memory, view })
        }
    }

    fn destroy(&self, gpu: &Gpu) {
        unsafe {
            gpu.device.destroy_image_view(self.view, None);
            gpu.device.destroy_image(self.image, None);
            gpu.device.free_memory(self.memory, None);
        }
    }
}

pub struct BackdropRenderer {
    images: Option<[Image; 2]>,
    cube: Cube,
    sampler: vk::Sampler,
    uniforms: Buffer,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: Vec<vk::DescriptorSet>,
    layout: vk::PipelineLayout,
    scene: vk::Pipeline,
    pano: vk::Pipeline,
    blur: vk::Pipeline,
}

impl BackdropRenderer {
    pub fn new(gpu: &Gpu) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        // 真的全景图读好之前先用 1×1 的黑图。
        let black = || vec![0, 0, 0, 255];
        let cube = Cube::new(gpu, &Panorama { size: 1, faces: std::array::from_fn(|_| black()) })?;
        let uniforms = Buffer::new(gpu, SLOT * SLOTS * 2, vk::BufferUsageFlags::UNIFORM_BUFFER, Location::Upload)?;
        unsafe {
            let sampler = dev.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )?;
            let types = [vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, vk::DescriptorType::SAMPLED_IMAGE, vk::DescriptorType::SAMPLED_IMAGE, vk::DescriptorType::SAMPLER, vk::DescriptorType::SAMPLED_IMAGE];
            let bindings: Vec<_> = types
                .iter()
                .enumerate()
                .map(|(i, &t)| vk::DescriptorSetLayoutBinding::default().binding(i as u32).descriptor_type(t).descriptor_count(1).stage_flags(vk::ShaderStageFlags::FRAGMENT))
                .collect();
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let n = SETS as u32;
            let sizes = [
                vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, descriptor_count: n },
                vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: n * 3 },
                vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLER, descriptor_count: n },
            ];
            let pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(n).pool_sizes(&sizes), None)?;
            let sets = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout; SETS]))?;
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/backdrop.spv"))[..])).expect("SPIR-V");
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let make = |fs: &'static std::ffi::CStr| crate::fullscreen_pipeline(gpu, module, fs, layout, gui::FORMAT);
            let (scene, pano, blur) = (make(c"fs_scene")?, make(c"fs_pano")?, make(c"fs_blur")?);
            dev.destroy_shader_module(module, None);
            let s = Self { images: None, cube, sampler, uniforms, set_layout, pool, sets, layout, scene, pano, blur };
            let ub = [vk::DescriptorBufferInfo { buffer: s.uniforms.handle, offset: 0, range: 112 }];
            let si = [vk::DescriptorImageInfo { sampler, ..Default::default() }];
            for &set in &s.sets {
                dev.update_descriptor_sets(
                    &[
                        vk::WriteDescriptorSet::default().dst_set(set).dst_binding(0).descriptor_type(types[0]).buffer_info(&ub),
                        vk::WriteDescriptorSet::default().dst_set(set).dst_binding(3).descriptor_type(types[3]).image_info(&si),
                    ],
                    &[],
                );
            }
            s.bind_cube(gpu);
            Ok(s)
        }
    }

    fn bind_cube(&self, gpu: &Gpu) {
        let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: self.cube.view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
        for &set in &self.sets {
            let w = [vk::WriteDescriptorSet::default().dst_set(set).dst_binding(2).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii)];
            unsafe { gpu.device.update_descriptor_sets(&w, &[]) };
        }
    }

    /// 换上真的全景图。调用前 GPU 必须空闲。
    pub fn set_panorama(&mut self, gpu: &Gpu, p: &Panorama) -> Result<(), vk::Result> {
        let new = Cube::new(gpu, p)?;
        std::mem::replace(&mut self.cube, new).destroy(gpu);
        self.bind_cube(gpu);
        Ok(())
    }

    /// 屏幕尺寸变了。scene = 最终画面的三个可能来源。返回给 blit 读的结果图。
    pub fn resize(&mut self, gpu: &Gpu, extent: vk::Extent2D, scene: [(vk::ImageView, vk::ImageLayout); 3], atlas: vk::ImageView) -> Result<vk::ImageView, vk::Result> {
        for i in self.images.take().into_iter().flatten() {
            i.destroy(gpu);
        }
        use vk::ImageUsageFlags as U;
        let make = || Image::new(gpu, extent, gui::FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, vk::ImageAspectFlags::COLOR, 1);
        let images = [make()?, make()?];
        let ro = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let srcs = [scene[0], scene[1], scene[2], (images[0].view, ro), (images[1].view, ro)];
        for (&set, (view, layout)) in self.sets.iter().zip(srcs) {
            let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: layout }];
            let ai = [vk::DescriptorImageInfo::default().image_view(atlas).image_layout(vk::ImageLayout::GENERAL)];
            let w = [
                vk::WriteDescriptorSet::default().dst_set(set).dst_binding(1).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii),
                vk::WriteDescriptorSet::default().dst_set(set).dst_binding(4).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ai),
            ];
            unsafe { gpu.device.update_descriptor_sets(&w, &[]) };
        }
        let view = images[0].view;
        self.images = Some(images);
        Ok(view)
    }

    /// 录制：背景（全景图或第 scene 个来源）+ 界面的前 behind 个顶点 → 模糊。结果在第一张图里（可读布局）。
    #[allow(clippy::too_many_arguments)]
    pub fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, extent: vk::Extent2D, b: &Backdrop, scene: usize, gui: &GuiRenderer, behind: u32, vignette: [[f32; 4]; 2]) {
        let Some(img) = &self.images else { return };
        let (w, h) = (extent.width as f32, extent.height.max(1) as f32);
        let base = frame as u64 * SLOT * SLOTS;
        let [rx, ry] = b.panorama.unwrap_or_default();
        // CubeMap.render：视图 = Rx(π)·Rx(俯仰)·Ry(偏航)，视野 85°；这里要反过来（视线 → cube）。
        let m = (Mat3::from_rotation_x(std::f32::consts::PI) * Mat3::from_rotation_x(rx.to_radians()) * Mat3::from_rotation_y(ry.to_radians())).transpose();
        // 原版 Options.getMenuBackgroundBlurriness → round(Radius)。
        let radius = b.blur.round();
        for (i, dir) in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into_iter().enumerate() {
            let c = [m.x_axis, m.y_axis, m.z_axis];
            let v = [
                [c[0].x, c[0].y, c[0].z, 0.0],
                [c[1].x, c[1].y, c[1].z, 0.0],
                [c[2].x, c[2].y, c[2].z, 0.0],
                [1.0 / w, 1.0 / h, w / h, (85f32.to_radians() / 2.0).tan()],
                [dir[0], dir[1], radius, 0.0],
                vignette[0],
                vignette[1],
            ];
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), 112) };
            self.uniforms.write(base + i as u64 * SLOT, bytes);
        }
        let pass = |dst: usize, set: usize, slot: u64, pipeline: vk::Pipeline, after: &dyn Fn()| unsafe {
            let image = img[dst].handle;
            let to = |from, fs, fa, to, ts, ta| {
                let b = [vk::ImageMemoryBarrier2::default()
                    .old_layout(from)
                    .src_stage_mask(fs)
                    .src_access_mask(fa)
                    .new_layout(to)
                    .dst_stage_mask(ts)
                    .dst_access_mask(ta)
                    .image(image)
                    .subresource_range(color_range())];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            };
            use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
            to(L::UNDEFINED, S::FRAGMENT_SHADER, A::NONE, L::COLOR_ATTACHMENT_OPTIMAL, S::COLOR_ATTACHMENT_OUTPUT, A::COLOR_ATTACHMENT_WRITE | A::COLOR_ATTACHMENT_READ);
            let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
            let c = [vk::RenderingAttachmentInfo::default()
                .image_view(img[dst].view)
                .image_layout(L::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::DONT_CARE)
                .store_op(vk::AttachmentStoreOp::STORE)];
            dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c));
            dev.cmd_set_viewport(cmd, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: w, height: h, min_depth: 0.0, max_depth: 1.0 }]);
            dev.cmd_set_scissor(cmd, 0, &[area]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.sets[set]], &[(base + slot * SLOT) as u32]);
            dev.cmd_draw(cmd, 3, 1, 0, 0);
            after();
            dev.cmd_end_rendering(cmd);
            to(L::COLOR_ATTACHMENT_OPTIMAL, S::COLOR_ATTACHMENT_OUTPUT, A::COLOR_ATTACHMENT_WRITE, L::SHADER_READ_ONLY_OPTIMAL, S::FRAGMENT_SHADER, A::SHADER_SAMPLED_READ);
        };
        let hud = || gui.draw(dev, cmd, frame, extent, 0, behind);
        match b.panorama {
            Some(_) => pass(0, 0, 0, self.pano, &hud),
            None => pass(0, scene, 0, self.scene, &hud),
        }
        if radius >= 1.0 {
            for _ in 0..3 {
                pass(1, 3, 1, self.blur, &|| ());
                pass(0, 4, 2, self.blur, &|| ());
            }
        }
    }

    pub fn destroy(&mut self, gpu: &Gpu) {
        for i in self.images.take().into_iter().flatten() {
            i.destroy(gpu);
        }
        self.cube.destroy(gpu);
        self.uniforms.destroy(gpu);
        unsafe {
            for p in [self.scene, self.pano, self.blur] {
                gpu.device.destroy_pipeline(p, None);
            }
            gpu.device.destroy_pipeline_layout(self.layout, None);
            gpu.device.destroy_descriptor_pool(self.pool, None);
            gpu.device.destroy_descriptor_set_layout(self.set_layout, None);
            gpu.device.destroy_sampler(self.sampler, None);
        }
    }
}
